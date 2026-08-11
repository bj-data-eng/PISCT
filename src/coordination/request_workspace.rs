use std::{
    fmt,
    path::{Path, PathBuf},
};

use rmcp::{
    handler::server::common::{AsRequestContext, FromContextPart},
    model::RequestMetaObject as Meta,
};

use super::{
    domain::{CanonicalRepositoryRoot, WorkspaceDisplayLabel, WorkspaceProvenanceKey},
    git_adapter::{GitAdapterError, RepositoryObservation, inspect_worktree},
};

const TURN_METADATA_KEY: &str = "x-codex-turn-metadata";
const WORKSPACES_KEY: &str = "workspaces";
const MAX_WORKTREE_PATH_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone)]
pub(super) struct CallerMetadata(Meta);

impl CallerMetadata {
    #[cfg(test)]
    pub(super) fn for_worktree(worktree: &Path) -> Self {
        let mut meta = Meta::new();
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
        Self(meta)
    }

    #[cfg(test)]
    pub(super) fn without_turn_metadata() -> Self {
        Self(Meta::new())
    }

    #[cfg(test)]
    pub(super) fn with_workspaces(workspaces: serde_json::Value) -> Self {
        let mut meta = Meta::new();
        meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: workspaces
            }),
        );
        Self(meta)
    }

    pub(super) const fn meta(&self) -> &Meta {
        &self.0
    }
}

impl<C> FromContextPart<C> for CallerMetadata
where
    C: AsRequestContext,
{
    fn from_context_part(context: &mut C) -> Result<Self, rmcp::ErrorData> {
        Ok(Self(context.as_request_context().meta.clone()))
    }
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

    pub(super) async fn resolve_for_role(
        metadata: &CallerMetadata,
    ) -> Result<Option<Self>, CallerWorkspaceError> {
        match Self::resolve(metadata).await {
            Ok(caller) => Ok(Some(caller)),
            Err(
                CallerWorkspaceError::MissingTurnMetadata | CallerWorkspaceError::MissingWorkspaces,
            ) => Ok(None),
            Err(error) => Err(error),
        }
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
        let missing = CallerMetadata(Meta::new());
        assert!(matches!(
            CallerWorkspace::resolve(&missing).await,
            Err(CallerWorkspaceError::MissingTurnMetadata)
        ));

        let mut ambiguous_meta = Meta::new();
        ambiguous_meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    "/tmp/one": {},
                    "/tmp/two": {}
                }
            }),
        );
        let ambiguous = CallerMetadata(ambiguous_meta);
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
        assert_eq!(caller.worktree_root(), root);
        assert_eq!(caller.provenance_key().as_str().len(), 76);
        assert!(caller.provenance_key().as_str().starts_with("repo-sha256:"));
        assert!(caller.display_label().starts_with("surgeist-agent-"));
        assert_eq!(caller.workspace_title(), "surgeist-agent");
    }

    #[tokio::test]
    async fn role_resolution_allows_absent_but_not_ambiguous_workspace_metadata() {
        assert!(
            CallerWorkspace::resolve_for_role(&CallerMetadata::without_turn_metadata())
                .await
                .expect("missing role metadata")
                .is_none()
        );

        let mut ambiguous_meta = Meta::new();
        ambiguous_meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    "/tmp/one": {},
                    "/tmp/two": {}
                }
            }),
        );
        assert!(matches!(
            CallerWorkspace::resolve_for_role(&CallerMetadata(ambiguous_meta)).await,
            Err(CallerWorkspaceError::AmbiguousWorkspaces)
        ));
    }

    #[tokio::test]
    async fn relative_and_non_git_workspace_roots_are_rejected() {
        let mut relative_meta = Meta::new();
        relative_meta.0.insert(
            TURN_METADATA_KEY.into(),
            serde_json::json!({
                WORKSPACES_KEY: {
                    "relative/repository": {}
                }
            }),
        );
        assert!(matches!(
            CallerWorkspace::resolve(&CallerMetadata(relative_meta)).await,
            Err(CallerWorkspaceError::InvalidWorktreePath)
        ));

        let non_git = std::env::temp_dir().join(format!(
            "surgeist-request-workspace-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir(&non_git).expect("non-Git workspace");
        let result = CallerWorkspace::resolve(&CallerMetadata::for_worktree(&non_git)).await;
        std::fs::remove_dir(&non_git).expect("remove non-Git workspace");
        assert!(matches!(result, Err(CallerWorkspaceError::Git(_))));
    }
}
