use std::{
    fmt,
    future::Future,
    path::{Path, PathBuf},
};

use rmcp::{
    ErrorData,
    handler::server::common::{AsRequestContext, FromContextPart},
    model::{
        ClientCapabilities, Implementation, ProtocolVersion, RequestId, RequestMetaObject as Meta,
    },
};

use super::{
    domain::{CanonicalRepositoryRoot, WorkspaceDisplayLabel, WorkspaceProvenanceKey},
    git_adapter::{GitAdapterError, RepositoryObservation, inspect_worktree},
};

const TURN_METADATA_KEY: &str = "x-codex-turn-metadata";
const WORKSPACES_KEY: &str = "workspaces";
const MAX_WORKTREE_PATH_BYTES: usize = 16 * 1024;
const PROTOCOL_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT_INFO_KEY: &str = "io.modelcontextprotocol/clientInfo";
#[cfg(test)]
const SUPPORTED_PROTOCOL_VERSION: &str = "2026-07-28";

#[derive(Debug, Clone)]
pub(super) struct CallerMetadata {
    meta: Meta,
    _protocol_version: ProtocolVersion,
    _client_capabilities: ClientCapabilities,
    _client_capabilities_json: serde_json::Value,
    _client_info: Option<Implementation>,
    _client_info_json: Option<serde_json::Value>,
    resolved_workspace: Option<CallerWorkspace>,
    request_context: Option<rmcp::service::RequestContext<rmcp::RoleServer>>,
    #[cfg(test)]
    test_cancellation: Option<RequestCancellation>,
}

impl CallerMetadata {
    fn admit(meta: Meta) -> Result<Self, ErrorData> {
        let protocol_value = meta
            .0
            .get(PROTOCOL_VERSION_KEY)
            .ok_or_else(|| invalid_request_metadata("request _meta is missing protocolVersion"))?;
        let requested = serde_json::from_value::<ProtocolVersion>(protocol_value.clone())
            .map_err(|_| invalid_request_metadata("request protocolVersion must be a string"))?;

        let capabilities_json = meta
            .0
            .get(CLIENT_CAPABILITIES_KEY)
            .ok_or_else(|| invalid_request_metadata("request _meta is missing clientCapabilities"))?
            .clone();
        validate_prefixed_extensions(
            &capabilities_json,
            &[
                "experimental",
                "extensions",
                "roots",
                "sampling",
                "elicitation",
            ],
            "clientCapabilities",
        )?;
        let client_capabilities =
            serde_json::from_value::<ClientCapabilities>(capabilities_json.clone()).map_err(
                |_| invalid_request_metadata("request clientCapabilities must be an MCP object"),
            )?;

        let (client_info, client_info_json) = match meta.0.get(CLIENT_INFO_KEY) {
            Some(value) => {
                validate_implementation(value)?;
                let implementation = serde_json::from_value::<Implementation>(value.clone())
                    .map_err(|_| {
                        invalid_request_metadata("request clientInfo must be an MCP Implementation")
                    })?;
                (Some(implementation), Some(value.clone()))
            }
            None => (None, None),
        };

        if requested != ProtocolVersion::V_2026_07_28 {
            return Err(ErrorData::unsupported_protocol_version(
                requested,
                &[ProtocolVersion::V_2026_07_28],
            ));
        }

        Ok(Self {
            meta,
            _protocol_version: requested,
            _client_capabilities: client_capabilities,
            _client_capabilities_json: capabilities_json,
            _client_info: client_info,
            _client_info_json: client_info_json,
            resolved_workspace: None,
            request_context: None,
            #[cfg(test)]
            test_cancellation: None,
        })
    }

    #[cfg(test)]
    fn standard_meta() -> Meta {
        serde_json::from_value(serde_json::json!({
            PROTOCOL_VERSION_KEY: SUPPORTED_PROTOCOL_VERSION,
            CLIENT_CAPABILITIES_KEY: {}
        }))
        .expect("canonical request metadata")
    }

    #[cfg(test)]
    pub(super) fn for_worktree(worktree: &Path) -> Self {
        let mut meta = Self::standard_meta();
        meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    worktree.to_string_lossy(): {
                        "associated_remote_urls": {},
                        "has_changes": false
                    }
                }
            }),
        );
        Self::admit(meta).expect("canonical worktree request metadata")
    }

    #[cfg(test)]
    pub(super) fn without_turn_metadata() -> Self {
        Self::admit(Self::standard_meta()).expect("canonical context-free request metadata")
    }

    #[cfg(test)]
    pub(super) fn with_workspaces(workspaces: serde_json::Value) -> Self {
        let mut meta = Self::standard_meta();
        meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: workspaces
            }),
        );
        Self::admit(meta).expect("canonical workspace request metadata")
    }

    pub(super) const fn meta(&self) -> &Meta {
        &self.meta
    }

    pub(super) fn cache_resolved_workspace(&mut self, workspace: CallerWorkspace) {
        self.resolved_workspace = Some(workspace);
    }

    pub(super) fn request_cancellation(&self) -> RequestCancellation {
        #[cfg(test)]
        if let Some(cancellation) = self.test_cancellation.as_ref() {
            return cancellation.clone();
        }
        RequestCancellation {
            context: self.request_context.clone(),
            #[cfg(test)]
            test_receiver: None,
        }
    }

    #[cfg(test)]
    pub(super) fn with_request_cancellation(mut self, cancellation: RequestCancellation) -> Self {
        self.test_cancellation = Some(cancellation);
        self
    }

    #[cfg(test)]
    fn client_info_json(&self) -> Option<&serde_json::Value> {
        self._client_info_json.as_ref()
    }

    #[cfg(test)]
    fn client_capabilities_json(&self) -> &serde_json::Value {
        &self._client_capabilities_json
    }
}

impl<C> FromContextPart<C> for CallerMetadata
where
    C: AsRequestContext,
{
    fn from_context_part(context: &mut C) -> Result<Self, rmcp::ErrorData> {
        let context = context.as_request_context_mut();
        if let Some(admission) = context.extensions.get::<Self>() {
            return Ok(admission.clone());
        }
        let mut admission = Self::admit(context.meta.clone())?;
        admission.request_context = Some(context.clone());
        Ok(admission)
    }
}

#[derive(Debug, Clone)]
pub(super) struct RequestCancellation {
    context: Option<rmcp::service::RequestContext<rmcp::RoleServer>>,
    #[cfg(test)]
    test_receiver: Option<tokio::sync::watch::Receiver<bool>>,
}

impl RequestCancellation {
    pub(super) const fn pending() -> Self {
        Self {
            context: None,
            #[cfg(test)]
            test_receiver: None,
        }
    }

    #[cfg(test)]
    pub(super) fn controlled() -> (Self, RequestCancellationTrigger) {
        let (sender, receiver) = tokio::sync::watch::channel(false);
        (
            Self {
                context: None,
                test_receiver: Some(receiver),
            },
            RequestCancellationTrigger(sender),
        )
    }

    pub(super) async fn cancelled(self) {
        if let Some(context) = self.context {
            context.ct.cancelled().await;
            return;
        }
        #[cfg(test)]
        if let Some(mut receiver) = self.test_receiver {
            while !*receiver.borrow_and_update() {
                if receiver.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
            return;
        }
        std::future::pending().await
    }

    pub(super) fn is_cancelled(&self) -> bool {
        if self
            .context
            .as_ref()
            .is_some_and(|context| context.ct.is_cancelled())
        {
            return true;
        }
        #[cfg(test)]
        if self
            .test_receiver
            .as_ref()
            .is_some_and(|receiver| *receiver.borrow())
        {
            return true;
        }
        false
    }

    pub(super) async fn wait_for<F>(&self, future: F) -> Result<F::Output, RequestCancelled>
    where
        F: Future,
    {
        tokio::pin!(future);
        tokio::select! {
            biased;
            () = self.clone().cancelled() => Err(RequestCancelled),
            output = &mut future => Ok(output),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RequestCancelled;

impl fmt::Display for RequestCancelled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("request was cancelled")
    }
}

impl std::error::Error for RequestCancelled {}

#[cfg(test)]
#[derive(Debug, Clone)]
pub(super) struct RequestCancellationTrigger(tokio::sync::watch::Sender<bool>);

#[cfg(test)]
impl RequestCancellationTrigger {
    pub(super) fn cancel(&self) {
        self.0.send_replace(true);
    }
}

pub(super) fn admit_request_context(
    context: &rmcp::service::RequestContext<rmcp::RoleServer>,
) -> Result<CallerMetadata, ErrorData> {
    let mut admission = CallerMetadata::admit(context.meta.clone())?;
    admission.request_context = Some(context.clone());
    Ok(admission)
}

pub(super) fn admit_request_meta_value(
    meta: &serde_json::Value,
) -> Result<CallerMetadata, ErrorData> {
    let meta = serde_json::from_value::<Meta>(meta.clone())
        .map_err(|_| invalid_request_metadata("request _meta must be an object"))?;
    CallerMetadata::admit(meta)
}

pub(super) fn validate_cancelled_notification_params(
    params: &serde_json::Value,
) -> Result<(), ErrorData> {
    let params = params.as_object().ok_or_else(|| {
        ErrorData::invalid_params("notifications/cancelled params must be an object", None)
    })?;
    if params
        .keys()
        .any(|key| !matches!(key.as_str(), "requestId" | "reason" | "_meta"))
    {
        return Err(ErrorData::invalid_params(
            "notifications/cancelled params contain an unsupported field",
            None,
        ));
    }
    let request_id = params.get("requestId").ok_or_else(|| {
        ErrorData::invalid_params("notifications/cancelled requires requestId", None)
    })?;
    serde_json::from_value::<RequestId>(request_id.clone()).map_err(|_| {
        ErrorData::invalid_params("notifications/cancelled requestId is malformed", None)
    })?;
    if params
        .get("reason")
        .is_some_and(|reason| !reason.is_string())
    {
        return Err(ErrorData::invalid_params(
            "notifications/cancelled reason must be a string",
            None,
        ));
    }
    if let Some(meta) = params.get("_meta") {
        let meta = meta.as_object().ok_or_else(|| {
            ErrorData::invalid_params(
                "notifications/cancelled _meta must be a notification metadata object",
                None,
            )
        })?;
        if [
            PROTOCOL_VERSION_KEY,
            CLIENT_CAPABILITIES_KEY,
            CLIENT_INFO_KEY,
            TURN_METADATA_KEY,
        ]
        .iter()
        .any(|key| meta.contains_key(*key))
        {
            return Err(ErrorData::invalid_params(
                "notifications/cancelled _meta cannot carry request authority",
                None,
            ));
        }
    }
    Ok(())
}

fn invalid_request_metadata(message: &'static str) -> ErrorData {
    ErrorData::invalid_params(message, None)
}

fn validate_implementation(value: &serde_json::Value) -> Result<(), ErrorData> {
    validate_prefixed_extensions(
        value,
        &[
            "name",
            "title",
            "version",
            "description",
            "icons",
            "websiteUrl",
        ],
        "clientInfo",
    )?;
    if let Some(icons) = value.as_object().and_then(|object| object.get("icons")) {
        let icons = icons
            .as_array()
            .ok_or_else(|| invalid_request_metadata("request clientInfo icons must be an array"))?;
        for icon in icons {
            validate_prefixed_extensions(
                icon,
                &["src", "mimeType", "sizes", "theme"],
                "clientInfo icon",
            )?;
        }
    }
    Ok(())
}

fn validate_prefixed_extensions(
    value: &serde_json::Value,
    standard_fields: &[&str],
    label: &'static str,
) -> Result<(), ErrorData> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid_request_metadata("request metadata member must be an object"))?;
    if let Some(field) = object
        .keys()
        .find(|field| !standard_fields.contains(&field.as_str()) && !is_prefixed_extension(field))
    {
        return Err(ErrorData::invalid_params(
            format!("request {label} field '{field}' is not a prefixed MCP extension"),
            None,
        ));
    }
    Ok(())
}

fn is_prefixed_extension(field: &str) -> bool {
    let Some((prefix, name)) = field.split_once('/') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.contains('.')
        && !name.is_empty()
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

#[derive(Debug, Clone)]
pub(super) struct CallerWorkspace {
    observation: RepositoryObservation,
    workspace_title: String,
    provenance_key: WorkspaceProvenanceKey,
    display_label: WorkspaceDisplayLabel,
}

impl CallerWorkspace {
    pub(super) async fn resolve(metadata: &CallerMetadata) -> Result<Self, CallerWorkspaceError> {
        if let Some(workspace) = &metadata.resolved_workspace {
            return Ok(workspace.clone());
        }
        Self::resolve_fresh(metadata).await
    }

    pub(super) async fn resolve_fresh(
        metadata: &CallerMetadata,
    ) -> Result<Self, CallerWorkspaceError> {
        let worktree = worktree_from_meta(metadata.meta())?;
        let observation = inspect_worktree(&worktree)
            .await
            .map_err(CallerWorkspaceError::Git)?;
        let workspace_title = workspace_title(&observation)?;
        let provenance_key =
            WorkspaceProvenanceKey::for_repository(observation.repository_directory());
        let display_label = WorkspaceDisplayLabel::for_repository(
            &workspace_title,
            observation.repository_directory(),
        )
        .map_err(|_| CallerWorkspaceError::InvalidWorkspaceTitle)?;
        Ok(Self {
            observation,
            workspace_title,
            provenance_key,
            display_label,
        })
    }

    pub(super) const fn observation(&self) -> &RepositoryObservation {
        &self.observation
    }

    pub(super) fn worktree_root(&self) -> &Path {
        Path::new(self.observation.worktree_root().as_str())
    }

    pub(super) const fn repository_directory(&self) -> &CanonicalRepositoryRoot {
        self.observation.repository_directory()
    }

    pub(super) const fn provenance_key(&self) -> &WorkspaceProvenanceKey {
        &self.provenance_key
    }

    pub(super) fn workspace_key(&self) -> &str {
        self.provenance_key.as_str()
    }

    pub(super) fn display_label(&self) -> &str {
        self.display_label.as_str()
    }

    pub(super) fn workspace_title(&self) -> &str {
        &self.workspace_title
    }
}

#[derive(Debug)]
pub(super) enum CallerWorkspaceError {
    MissingTurnMetadata,
    MissingWorkspaces,
    AmbiguousWorkspaces,
    InvalidTurnMetadata,
    InvalidWorkspaceDetails,
    InvalidWorktreePath,
    InvalidWorkspaceTitle,
    Git(GitAdapterError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CallerWorkspaceFailureClass {
    Unavailable,
    Ambiguous,
    Untrusted,
    Backend,
}

impl CallerWorkspaceFailureClass {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "workspace_unavailable",
            Self::Ambiguous => "workspace_ambiguous",
            Self::Untrusted => "workspace_untrusted",
            Self::Backend => "backend_error",
        }
    }

    pub(super) const fn retryable(self) -> bool {
        matches!(self, Self::Unavailable | Self::Ambiguous | Self::Backend)
    }
}

impl CallerWorkspaceError {
    pub(super) const fn failure_class(&self) -> CallerWorkspaceFailureClass {
        match self {
            Self::MissingTurnMetadata | Self::MissingWorkspaces => {
                CallerWorkspaceFailureClass::Unavailable
            }
            Self::AmbiguousWorkspaces => CallerWorkspaceFailureClass::Ambiguous,
            Self::InvalidTurnMetadata
            | Self::InvalidWorkspaceDetails
            | Self::InvalidWorktreePath
            | Self::InvalidWorkspaceTitle => CallerWorkspaceFailureClass::Untrusted,
            Self::Git(
                GitAdapterError::Join(_)
                | GitAdapterError::Canonicalize { .. }
                | GitAdapterError::Status(_),
            ) => CallerWorkspaceFailureClass::Backend,
            Self::Git(
                GitAdapterError::NonUtf8Path(_)
                | GitAdapterError::Open(_)
                | GitAdapterError::BareRepository
                | GitAdapterError::DetachedHead
                | GitAdapterError::MissingHead
                | GitAdapterError::MissingExecutable(_)
                | GitAdapterError::InvalidExecutable { .. }
                | GitAdapterError::Model(_),
            ) => CallerWorkspaceFailureClass::Untrusted,
        }
    }
}

impl fmt::Display for CallerWorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTurnMetadata => {
                formatter.write_str("request is missing Codex turn workspace metadata")
            }
            Self::MissingWorkspaces => formatter.write_str("request has no active Codex workspace"),
            Self::AmbiguousWorkspaces => {
                formatter.write_str("request has more than one active Codex workspace")
            }
            Self::InvalidTurnMetadata => {
                formatter.write_str("request turn workspace metadata is malformed")
            }
            Self::InvalidWorkspaceDetails => {
                formatter.write_str("request workspace details are malformed")
            }
            Self::InvalidWorktreePath => formatter.write_str("request workspace path is invalid"),
            Self::InvalidWorkspaceTitle => {
                formatter.write_str("caller repository has no valid workspace title")
            }
            Self::Git(error) => write!(
                formatter,
                "request workspace is not a trusted Git worktree: {error}"
            ),
        }
    }
}

impl std::error::Error for CallerWorkspaceError {}

fn worktree_from_meta(meta: &Meta) -> Result<PathBuf, CallerWorkspaceError> {
    let turn = meta
        .0
        .get(TURN_METADATA_KEY)
        .ok_or(CallerWorkspaceError::MissingTurnMetadata)?
        .as_object()
        .ok_or(CallerWorkspaceError::InvalidTurnMetadata)?;
    let workspaces = turn
        .get(WORKSPACES_KEY)
        .ok_or(CallerWorkspaceError::MissingWorkspaces)?
        .as_object()
        .ok_or(CallerWorkspaceError::InvalidWorkspaceDetails)?;
    if workspaces.is_empty() {
        return Err(CallerWorkspaceError::MissingWorkspaces);
    }
    if workspaces.len() != 1 {
        return Err(CallerWorkspaceError::AmbiguousWorkspaces);
    }
    let (path, details) = workspaces
        .iter()
        .next()
        .ok_or(CallerWorkspaceError::MissingWorkspaces)?;
    if !details.is_object()
        || path.is_empty()
        || path.len() > MAX_WORKTREE_PATH_BYTES
        || path.chars().any(char::is_control)
        || !Path::new(path).is_absolute()
    {
        return Err(if details.is_object() {
            CallerWorkspaceError::InvalidWorktreePath
        } else {
            CallerWorkspaceError::InvalidWorkspaceDetails
        });
    }
    Ok(PathBuf::from(path))
}

fn workspace_title(observation: &RepositoryObservation) -> Result<String, CallerWorkspaceError> {
    let common_directory = Path::new(observation.repository_directory().as_str());
    let repository_root = common_directory
        .parent()
        .ok_or(CallerWorkspaceError::InvalidWorkspaceTitle)?;
    let title = repository_root
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(CallerWorkspaceError::InvalidWorkspaceTitle)?;
    if title.is_empty() || title.chars().any(char::is_control) {
        return Err(CallerWorkspaceError::InvalidWorkspaceTitle);
    }
    Ok(title.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_and_ambiguous_metadata_fail_before_git_inspection() {
        let missing = CallerMetadata::without_turn_metadata();
        assert!(matches!(
            CallerWorkspace::resolve(&missing).await,
            Err(CallerWorkspaceError::MissingTurnMetadata)
        ));

        let ambiguous = CallerMetadata::with_workspaces(serde_json::json!({
            "/tmp/one": {},
            "/tmp/two": {}
        }));
        assert!(matches!(
            CallerWorkspace::resolve(&ambiguous).await,
            Err(CallerWorkspaceError::AmbiguousWorkspaces)
        ));
    }

    #[tokio::test]
    async fn repository_workspace_is_derived_from_request_metadata() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical repository");
        let caller = CallerWorkspace::resolve(&CallerMetadata::for_worktree(&root))
            .await
            .expect("caller workspace");
        let repository_title = root
            .file_name()
            .and_then(|name| name.to_str())
            .expect("repository title");
        assert_eq!(caller.worktree_root(), root);
        assert_eq!(caller.provenance_key().as_str().len(), 76);
        assert!(caller.provenance_key().as_str().starts_with("repo-sha256:"));
        assert!(
            caller
                .display_label()
                .starts_with(&format!("{repository_title}-"))
        );
        assert_eq!(caller.workspace_title(), repository_title);
    }

    #[tokio::test]
    async fn role_resolution_requires_exactly_one_workspace() {
        assert!(matches!(
            CallerWorkspace::resolve(&CallerMetadata::without_turn_metadata()).await,
            Err(CallerWorkspaceError::MissingTurnMetadata)
        ));

        assert!(matches!(
            CallerWorkspace::resolve(&CallerMetadata::with_workspaces(serde_json::json!({
                "/tmp/one": {},
                "/tmp/two": {}
            })))
            .await,
            Err(CallerWorkspaceError::AmbiguousWorkspaces)
        ));
    }

    #[tokio::test]
    async fn relative_and_non_git_workspace_roots_are_rejected() {
        assert!(matches!(
            CallerWorkspace::resolve(&CallerMetadata::with_workspaces(serde_json::json!({
                "relative/repository": {}
            })))
            .await,
            Err(CallerWorkspaceError::InvalidWorktreePath)
        ));

        let non_git =
            std::env::temp_dir().join(format!("pisct-request-workspace-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&non_git).expect("non-Git workspace");
        let result = CallerWorkspace::resolve(&CallerMetadata::for_worktree(&non_git)).await;
        std::fs::remove_dir(&non_git).expect("remove non-Git workspace");
        assert!(matches!(result, Err(CallerWorkspaceError::Git(_))));
    }

    #[test]
    fn request_admission_preserves_typed_open_client_metadata() {
        let mut meta = CallerMetadata::standard_meta();
        meta.0.insert(
            CLIENT_CAPABILITIES_KEY.into(),
            serde_json::json!({
                "extensions": {"io.modelcontextprotocol/ui": {}},
                "io.modelcontextprotocol/futureCapability": {"enabled": true}
            }),
        );
        let client_info = serde_json::json!({
            "name": "test-client",
            "version": "1.0.0",
            "title": "Test client",
            "io.modelcontextprotocol/clientLabel": {"value": "preserved"}
        });
        meta.0.insert(CLIENT_INFO_KEY.into(), client_info.clone());

        let admitted = CallerMetadata::admit(meta).expect("valid request admission");
        assert_eq!(admitted.client_info_json(), Some(&client_info));
        assert_eq!(
            admitted.client_capabilities_json()["io.modelcontextprotocol/futureCapability"],
            serde_json::json!({"enabled": true})
        );
    }

    #[test]
    fn cancellation_uses_notification_metadata_without_request_authority() {
        validate_cancelled_notification_params(&serde_json::json!({
            "requestId": "request-1",
            "reason": "caller stopped",
            "_meta": {"io.example/trace": "value"}
        }))
        .expect("valid cancellation notification");

        for invalid in [
            serde_json::json!({"reason": "missing request id"}),
            serde_json::json!({
                "requestId": "request-1",
                "_meta": {(PROTOCOL_VERSION_KEY): SUPPORTED_PROTOCOL_VERSION}
            }),
            serde_json::json!({
                "requestId": "request-1",
                "_meta": {(TURN_METADATA_KEY): {(WORKSPACES_KEY): {}}}
            }),
        ] {
            assert!(validate_cancelled_notification_params(&invalid).is_err());
        }
    }
}
