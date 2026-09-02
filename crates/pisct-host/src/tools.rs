use std::{borrow::Cow, collections::BTreeMap};

use pisct_core::{
    Command as CoreCommand, CoreHandle, ErrorKind as CoreErrorKind, HostExecutionContext,
    InspectionPageSize, Query as CoreQuery, QueryResult as CoreQueryResult, RoleAttemptPath,
    RoleSubmission, WorkspaceName as CoreWorkspaceName, WorkspaceNamesQuery,
};
use pisct_ledger::{
    Command as LedgerCommand, ErrorKind as LedgerErrorKind, LedgerHandle, PurgeLedger,
    Query as LedgerQuery, QueryResult as LedgerQueryResult, WorkspaceName as LedgerWorkspaceName,
    WorkspacePageQuery, WorkspacePageSize,
};
use pisct_mcp::{Tool, ToolContext, ToolPolicy};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::mutation::{MutationFailure, MutationHandle};

#[derive(Clone)]
pub(crate) struct ToolHost {
    core: CoreHandle,
    ledger: LedgerHandle,
    mutations: MutationHandle,
}

impl ToolHost {
    pub(crate) const fn new(
        core: CoreHandle,
        ledger: LedgerHandle,
        mutations: MutationHandle,
    ) -> Self {
        Self {
            core,
            ledger,
            mutations,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum InspectAction {
    Workspaces,
    WorkspaceProjects,
    PlanningOutline,
    Project,
    DraftDocument,
    DraftClause,
    ProjectInspection,
    PlanningReviewPackage,
    ConfirmationPreview,
    PublishedClause,
    AcceptedPlanning,
    ActionAuthority,
    RoleAttempt,
    Effect,
    FindingResolution,
    Repository,
    RepositoryFileReference,
    RepositoryBlob,
    LedgerWorkspace,
    Ledger,
    Defect,
    LedgerTable,
    PlanningPurgePreview,
    LedgerPurgePreview,
}

impl InspectAction {
    const fn core_tag(self) -> Option<&'static str> {
        match self {
            Self::Workspaces => None,
            Self::WorkspaceProjects => Some("workspace_projects"),
            Self::PlanningOutline => Some("planning_outline"),
            Self::Project => Some("project"),
            Self::DraftDocument => Some("draft_document"),
            Self::DraftClause => Some("draft_clause"),
            Self::ProjectInspection => Some("project_inspection"),
            Self::PlanningReviewPackage => Some("planning_review_package"),
            Self::ConfirmationPreview => Some("confirmation_preview"),
            Self::PublishedClause => Some("published_clause"),
            Self::AcceptedPlanning => Some("accepted_planning"),
            Self::ActionAuthority => Some("action_authority"),
            Self::RoleAttempt => Some("role_attempt"),
            Self::Effect => Some("effect"),
            Self::FindingResolution => Some("finding_resolution"),
            Self::Repository => Some("repository"),
            Self::RepositoryFileReference => Some("repository_file_reference"),
            Self::RepositoryBlob => Some("repository_blob"),
            Self::PlanningPurgePreview => Some("planning_purge_preview"),
            Self::LedgerWorkspace
            | Self::Ledger
            | Self::Defect
            | Self::LedgerTable
            | Self::LedgerPurgePreview => None,
        }
    }

    const fn ledger_tag(self) -> Option<&'static str> {
        match self {
            Self::LedgerWorkspace => Some("workspace"),
            Self::Ledger => Some("ledger"),
            Self::Defect => Some("defect"),
            Self::LedgerTable => Some("table_page"),
            Self::LedgerPurgePreview => Some("purge_preview"),
            _ => None,
        }
    }
}

macro_rules! closed_actions {
    ($input:ident, $success:ident, $action:ident { $($variant:ident),+ $(,)? }) => {
        #[derive(Debug, Deserialize, JsonSchema)]
        #[serde(
            deny_unknown_fields,
            tag = "action",
            content = "request",
            rename_all = "snake_case"
        )]
        enum $input {
            $($variant(ObjectPayload)),+
        }

        impl $input {
            fn into_parts(self) -> ($action, ObjectPayload) {
                match self {
                    $(Self::$variant(request) => ($action::$variant, request)),+
                }
            }
        }

        #[derive(Debug, JsonSchema, Serialize)]
        #[serde(
            deny_unknown_fields,
            tag = "action",
            content = "value",
            rename_all = "snake_case"
        )]
        enum $success {
            $($variant(ObjectResult)),+
        }

        impl $success {
            fn new(action: $action, value: impl Serialize) -> Result<Self, ToolFailure> {
                let value = ObjectResult::from_serializable(value)?;
                Ok(match action {
                    $($action::$variant => Self::$variant(value)),+
                })
            }
        }
    };
}

closed_actions! {
    InspectInput, InspectSuccess, InspectAction {
        Workspaces,
        WorkspaceProjects,
        PlanningOutline,
        Project,
        DraftDocument,
        DraftClause,
        ProjectInspection,
        PlanningReviewPackage,
        ConfirmationPreview,
        PublishedClause,
        AcceptedPlanning,
        ActionAuthority,
        RoleAttempt,
        Effect,
        FindingResolution,
        Repository,
        RepositoryFileReference,
        RepositoryBlob,
        LedgerWorkspace,
        Ledger,
        Defect,
        LedgerTable,
        PlanningPurgePreview,
        LedgerPurgePreview,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum PlanAction {
    CreateProjectDraft,
    StartDraft,
    PatchDraft,
    RebaseDraft,
    AbandonDraft,
    PublishDraft,
    EstablishLifecycleBasis,
    ResolveFinding,
    ConfirmCandidate,
    AbandonCandidate,
    SetProjectArchived,
}

impl PlanAction {
    const fn tag(self) -> &'static str {
        match self {
            Self::CreateProjectDraft => "create_project_draft",
            Self::StartDraft => "start_draft",
            Self::PatchDraft => "patch_draft",
            Self::RebaseDraft => "rebase_draft",
            Self::AbandonDraft => "abandon_draft",
            Self::PublishDraft => "publish_draft",
            Self::EstablishLifecycleBasis => "establish_lifecycle_basis",
            Self::ResolveFinding => "resolve_finding",
            Self::ConfirmCandidate => "confirm_candidate",
            Self::AbandonCandidate => "abandon_candidate",
            Self::SetProjectArchived => "set_project_archived",
        }
    }
}

closed_actions! {
    PlanInput, PlanSuccess, PlanAction {
        CreateProjectDraft,
        StartDraft,
        PatchDraft,
        RebaseDraft,
        AbandonDraft,
        PublishDraft,
        EstablishLifecycleBasis,
        ResolveFinding,
        ConfirmCandidate,
        AbandonCandidate,
        SetProjectArchived,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum RoleAction {
    Checkout,
    Submit,
    Return,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, tag = "action", rename_all = "snake_case")]
enum RoleInput {
    Checkout {
        request: ObjectPayload,
    },
    Submit {
        request: ObjectPayload,
        #[schemars(with = "String")]
        authority: RoleAttemptPath,
    },
    Return {
        request: ObjectPayload,
        #[schemars(with = "String")]
        authority: RoleAttemptPath,
    },
}

#[derive(Debug, JsonSchema, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "action",
    content = "value",
    rename_all = "snake_case"
)]
enum RoleSuccess {
    Checkout(ObjectResult),
    Submit(ObjectResult),
    Return(ObjectResult),
}

impl RoleSuccess {
    fn new(action: RoleAction, value: impl Serialize) -> Result<Self, ToolFailure> {
        let value = ObjectResult::from_serializable(value)?;
        Ok(match action {
            RoleAction::Checkout => Self::Checkout(value),
            RoleAction::Submit => Self::Submit(value),
            RoleAction::Return => Self::Return(value),
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum LedgerAction {
    Create,
    ApplyBatch,
}

closed_actions! {
    LedgerInput, LedgerSuccess, LedgerAction {
        Create,
        ApplyBatch,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum RepositoryAction {
    Preview,
    Confirm,
}

closed_actions! {
    RepositoryInput, RepositorySuccess, RepositoryAction {
        Preview,
        Confirm,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum PurgeAction {
    Planning,
    Ledger,
}

closed_actions! {
    PurgeInput, PurgeSuccess, PurgeAction {
        Planning,
        Ledger,
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(transparent)]
struct ObjectPayload(BTreeMap<String, Value>);

impl ObjectPayload {
    fn into_value(self) -> Value {
        Value::Object(self.0.into_iter().collect())
    }
}

/// Preserves a closed tagged-union wire shape while making MCP's required
/// object-root contract explicit in the generated schema.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
struct ObjectInput<T>(T);

impl<T> JsonSchema for ObjectInput<T>
where
    T: JsonSchema,
{
    fn schema_name() -> Cow<'static, str> {
        format!("ObjectInput_{}", T::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!("{}::ObjectInput<{}>", module_path!(), T::schema_id()).into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut schema = T::json_schema(generator);
        schema
            .as_object_mut()
            .expect("derived closed input schema is an object")
            .insert("type".to_owned(), Value::String("object".to_owned()));
        schema
    }
}

#[derive(Debug, JsonSchema, Serialize)]
#[serde(transparent)]
struct ObjectResult(BTreeMap<String, Value>);

impl ObjectResult {
    fn from_serializable(value: impl Serialize) -> Result<Self, ToolFailure> {
        match serde_json::to_value(value).map_err(|error| ToolFailure {
            domain: FailureDomain::Host,
            kind: FailureKind::Internal,
            message: format!("host result serialization failed: {error}"),
            retryable: false,
        })? {
            Value::Object(value) => Ok(Self(value.into_iter().collect())),
            _ => Err(ToolFailure {
                domain: FailureDomain::Host,
                kind: FailureKind::Internal,
                message: "domain result did not serialize as a structured object".to_owned(),
                retryable: false,
            }),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceCursor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    core_after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ledger_after: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspacesRequest {
    #[serde(default)]
    cursor: Option<WorkspaceCursor>,
    limit: u16,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceEntry {
    name: String,
    planning: bool,
    ledger: bool,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkspacesPage {
    workspaces: Vec<WorkspaceEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<WorkspaceCursor>,
}

#[derive(Clone, Copy, Debug, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum FailureDomain {
    Host,
    Core,
    Ledger,
}

#[derive(Clone, Copy, Debug, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum FailureKind {
    InvalidInput,
    NotFound,
    Conflict,
    Stale,
    InvalidTransition,
    ResourceLimit,
    Unavailable,
    CorruptState,
    Persistence,
    CommitOutcomeUnknown,
    Cancelled,
    Shutdown,
    Internal,
}

#[derive(Debug, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
struct ToolFailure {
    domain: FailureDomain,
    kind: FailureKind,
    message: String,
    retryable: bool,
}

impl ToolFailure {
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            domain: FailureDomain::Host,
            kind: FailureKind::InvalidInput,
            message: message.into(),
            retryable: false,
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            domain: FailureDomain::Host,
            kind: FailureKind::Internal,
            message: message.into(),
            retryable: false,
        }
    }

    fn core(error: pisct_core::CoreError) -> Self {
        let kind = match error.kind() {
            CoreErrorKind::InvalidConfiguration | CoreErrorKind::InvalidInput => {
                FailureKind::InvalidInput
            }
            CoreErrorKind::NotFound => FailureKind::NotFound,
            CoreErrorKind::Conflict => FailureKind::Conflict,
            CoreErrorKind::Stale => FailureKind::Stale,
            CoreErrorKind::InvalidTransition => FailureKind::InvalidTransition,
            CoreErrorKind::ResourceLimit => FailureKind::ResourceLimit,
            CoreErrorKind::Unavailable | CoreErrorKind::Repository => FailureKind::Unavailable,
            CoreErrorKind::CorruptState => FailureKind::CorruptState,
            CoreErrorKind::Persistence => FailureKind::Persistence,
            CoreErrorKind::CommitOutcomeUnknown => FailureKind::CommitOutcomeUnknown,
            CoreErrorKind::Cancelled => FailureKind::Cancelled,
            CoreErrorKind::Shutdown => FailureKind::Shutdown,
            CoreErrorKind::Unsupported | CoreErrorKind::Panic => FailureKind::Internal,
            _ => FailureKind::Internal,
        };
        Self {
            domain: FailureDomain::Core,
            kind,
            message: error.to_string(),
            retryable: matches!(
                kind,
                FailureKind::Unavailable | FailureKind::CommitOutcomeUnknown
            ),
        }
    }

    fn ledger(error: pisct_ledger::LedgerError) -> Self {
        let kind = match error.kind() {
            LedgerErrorKind::InvalidConfiguration | LedgerErrorKind::InvalidInput => {
                FailureKind::InvalidInput
            }
            LedgerErrorKind::NotFound => FailureKind::NotFound,
            LedgerErrorKind::Stale => FailureKind::Stale,
            LedgerErrorKind::Conflict => FailureKind::Conflict,
            LedgerErrorKind::ResourceLimit => FailureKind::ResourceLimit,
            LedgerErrorKind::InvalidTransition => FailureKind::InvalidTransition,
            LedgerErrorKind::CorruptState => FailureKind::CorruptState,
            LedgerErrorKind::Persistence => FailureKind::Persistence,
            LedgerErrorKind::CommitOutcomeUnknown => FailureKind::CommitOutcomeUnknown,
            LedgerErrorKind::Shutdown => FailureKind::Shutdown,
            LedgerErrorKind::Panic => FailureKind::Internal,
            _ => FailureKind::Internal,
        };
        Self {
            domain: FailureDomain::Ledger,
            kind,
            message: error.to_string(),
            retryable: matches!(kind, FailureKind::CommitOutcomeUnknown),
        }
    }

    fn mutation(error: MutationFailure) -> Self {
        match error {
            MutationFailure::Core(error) => Self::core(error),
            MutationFailure::Ledger(error) => Self::ledger(error),
            MutationFailure::Invalid(message) => Self::invalid(message),
            MutationFailure::NotQuiescent => Self {
                domain: FailureDomain::Core,
                kind: FailureKind::InvalidTransition,
                message: "workspace has live role attempts or checked-out effects".to_owned(),
                retryable: false,
            },
            MutationFailure::MalformedQuiescence => Self {
                domain: FailureDomain::Core,
                kind: FailureKind::CorruptState,
                message: "core returned a malformed workspace-quiescence projection".to_owned(),
                retryable: false,
            },
            MutationFailure::Shutdown => Self {
                domain: FailureDomain::Host,
                kind: FailureKind::Shutdown,
                message: "host mutation admission is closed".to_owned(),
                retryable: false,
            },
            MutationFailure::Unavailable => Self {
                domain: FailureDomain::Host,
                kind: FailureKind::Unavailable,
                message: "host mutation owner is unavailable".to_owned(),
                retryable: true,
            },
        }
    }
}

struct Inspect;
struct Plan;
struct Role;
struct Ledger;
struct Repository;
struct Purge;

impl Tool<ToolHost> for Inspect {
    const NAME: &'static str = "inspect";
    const DESCRIPTION: &'static str =
        "Read one bounded PISCT planning, role, repository, or ledger projection";
    const POLICY: ToolPolicy = ToolPolicy::READ_ONLY.open_world();
    type Input = ObjectInput<InspectInput>;
    type Success = InspectSuccess;
    type Failure = ToolFailure;

    async fn invoke(
        host: &ToolHost,
        input: Self::Input,
        _context: ToolContext,
    ) -> Result<Self::Success, Self::Failure> {
        let (action, request) = input.0.into_parts();
        if action == InspectAction::Workspaces {
            let result = inspect_workspaces(host, request).await?;
            InspectSuccess::new(action, result)
        } else if let Some(tag) = action.core_tag() {
            let query = core_query(tag, request)?;
            let result = host.core.query(query).await.map_err(ToolFailure::core)?;
            InspectSuccess::new(action, result)
        } else if let Some(tag) = action.ledger_tag() {
            let query = ledger_query(tag, request)?;
            let result = host
                .ledger
                .query(query)
                .await
                .map_err(ToolFailure::ledger)?;
            InspectSuccess::new(action, result)
        } else {
            Err(ToolFailure::invalid("unsupported inspect action"))
        }
    }
}

impl Tool<ToolHost> for Plan {
    const NAME: &'static str = "plan";
    const DESCRIPTION: &'static str = "Apply one coordinator-authorized planning transition";
    const POLICY: ToolPolicy = ToolPolicy::MUTATING.non_destructive().closed_world();
    type Input = ObjectInput<PlanInput>;
    type Success = PlanSuccess;
    type Failure = ToolFailure;

    async fn invoke(
        host: &ToolHost,
        input: Self::Input,
        _context: ToolContext,
    ) -> Result<Self::Success, Self::Failure> {
        let (action, request) = input.0.into_parts();
        let tag = action.tag();
        let command = core_command(tag, request)?;
        let result = host
            .mutations
            .core(HostExecutionContext::Coordinator, command)
            .await
            .map_err(ToolFailure::mutation)?;
        PlanSuccess::new(action, result)
    }
}

impl Tool<ToolHost> for Role {
    const NAME: &'static str = "role";
    const DESCRIPTION: &'static str =
        "Check out, submit, or return one exact worker or reviewer attempt";
    const POLICY: ToolPolicy = ToolPolicy::MUTATING.non_destructive().closed_world();
    type Input = ObjectInput<RoleInput>;
    type Success = RoleSuccess;
    type Failure = ToolFailure;

    async fn invoke(
        host: &ToolHost,
        input: Self::Input,
        _context: ToolContext,
    ) -> Result<Self::Success, Self::Failure> {
        let (action, context, command) = role_command(input.0)?;
        let result = host
            .mutations
            .core(context, command)
            .await
            .map_err(ToolFailure::mutation)?;
        RoleSuccess::new(action, result)
    }
}

impl Tool<ToolHost> for Ledger {
    const NAME: &'static str = "ledger";
    const DESCRIPTION: &'static str =
        "Create a typed workspace ledger or apply one atomic defect batch";
    const POLICY: ToolPolicy = ToolPolicy::MUTATING.non_destructive().closed_world();
    type Input = ObjectInput<LedgerInput>;
    type Success = LedgerSuccess;
    type Failure = ToolFailure;

    async fn invoke(
        host: &ToolHost,
        input: Self::Input,
        _context: ToolContext,
    ) -> Result<Self::Success, Self::Failure> {
        let (action, request) = input.0.into_parts();
        let command = match action {
            LedgerAction::Create => LedgerCommand::CreateLedger(decode(request)?),
            LedgerAction::ApplyBatch => LedgerCommand::ApplyLedgerBatch(decode(request)?),
        };
        let result = host
            .mutations
            .ledger(command)
            .await
            .map_err(ToolFailure::mutation)?;
        LedgerSuccess::new(action, result)
    }
}

impl Tool<ToolHost> for Repository {
    const NAME: &'static str = "repository";
    const DESCRIPTION: &'static str =
        "Preview or confirm one passive repository attachment transition";
    const POLICY: ToolPolicy = ToolPolicy::MUTATING.non_destructive().open_world();
    type Input = ObjectInput<RepositoryInput>;
    type Success = RepositorySuccess;
    type Failure = ToolFailure;

    async fn invoke(
        host: &ToolHost,
        input: Self::Input,
        _context: ToolContext,
    ) -> Result<Self::Success, Self::Failure> {
        let (action, request) = input.0.into_parts();
        match action {
            RepositoryAction::Preview => {
                let result = host
                    .core
                    .query(core_query("repository_preview", request)?)
                    .await
                    .map_err(ToolFailure::core)?;
                RepositorySuccess::new(RepositoryAction::Preview, result)
            }
            RepositoryAction::Confirm => {
                let command = core_command("confirm_repository", request)?;
                let result = host
                    .mutations
                    .core(HostExecutionContext::Coordinator, command)
                    .await
                    .map_err(ToolFailure::mutation)?;
                RepositorySuccess::new(RepositoryAction::Confirm, result)
            }
        }
    }
}

impl Tool<ToolHost> for Purge {
    const NAME: &'static str = "purge";
    const DESCRIPTION: &'static str = "Confirm one previewed planning or ledger subtree purge";
    const POLICY: ToolPolicy = ToolPolicy::MUTATING
        .destructive()
        .idempotent()
        .closed_world();
    type Input = ObjectInput<PurgeInput>;
    type Success = PurgeSuccess;
    type Failure = ToolFailure;

    async fn invoke(
        host: &ToolHost,
        input: Self::Input,
        _context: ToolContext,
    ) -> Result<Self::Success, Self::Failure> {
        let (action, request) = input.0.into_parts();
        match action {
            PurgeAction::Planning => {
                let command = core_command("purge_planning_path", request)?;
                let result = host
                    .mutations
                    .core(HostExecutionContext::Coordinator, command)
                    .await
                    .map_err(ToolFailure::mutation)?;
                PurgeSuccess::new(PurgeAction::Planning, result)
            }
            PurgeAction::Ledger => {
                let request: PurgeLedger = decode(request)?;
                let workspace = request.target().workspace().as_str().to_owned();
                let result = host
                    .mutations
                    .ledger_purge(workspace, LedgerCommand::Purge(request))
                    .await
                    .map_err(ToolFailure::mutation)?;
                PurgeSuccess::new(PurgeAction::Ledger, result)
            }
        }
    }
}

async fn inspect_workspaces(
    host: &ToolHost,
    request: ObjectPayload,
) -> Result<WorkspacesPage, ToolFailure> {
    let request: WorkspacesRequest = decode(request)?;
    let core_limit = InspectionPageSize::new(request.limit)
        .map_err(|error| ToolFailure::invalid(error.to_string()))?;
    let ledger_limit = WorkspacePageSize::new(request.limit)
        .ok_or_else(|| ToolFailure::invalid("workspace page limit must be between 1 and 256"))?;
    let cursor = request.cursor.unwrap_or_default();
    let core_after = cursor
        .core_after
        .as_deref()
        .map(CoreWorkspaceName::new)
        .transpose()
        .map_err(|error| ToolFailure::invalid(format!("invalid core workspace cursor: {error}")))?;
    let ledger_after = cursor
        .ledger_after
        .as_deref()
        .map(LedgerWorkspaceName::new)
        .transpose()
        .map_err(|error| {
            ToolFailure::invalid(format!("invalid ledger workspace cursor: {error}"))
        })?;

    let (core_result, ledger_result) = tokio::join!(
        host.core
            .query(CoreQuery::WorkspaceNames(WorkspaceNamesQuery::new(
                core_after, core_limit,
            ))),
        host.ledger
            .query(LedgerQuery::WorkspacePage(WorkspacePageQuery::new(
                ledger_after,
                ledger_limit,
            ))),
    );
    let CoreQueryResult::WorkspaceNames(core_page) = core_result.map_err(ToolFailure::core)? else {
        return Err(ToolFailure::internal(
            "core returned the wrong workspace projection",
        ));
    };
    let LedgerQueryResult::WorkspacePage(ledger_page) =
        ledger_result.map_err(ToolFailure::ledger)?
    else {
        return Err(ToolFailure::internal(
            "ledger returned the wrong workspace projection",
        ));
    };

    let core_names = core_page
        .workspaces()
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect::<Vec<_>>();
    let ledger_names = ledger_page
        .workspaces()
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect::<Vec<_>>();
    Ok(merge_workspace_pages(
        core_names,
        core_page.next().is_some(),
        ledger_names,
        ledger_page.next_after().is_some(),
        cursor,
        usize::from(request.limit),
    ))
}

fn merge_workspace_pages(
    core: Vec<String>,
    core_has_more: bool,
    ledger: Vec<String>,
    ledger_has_more: bool,
    mut cursor: WorkspaceCursor,
    limit: usize,
) -> WorkspacesPage {
    let mut workspaces = Vec::with_capacity(limit);
    let (mut core_index, mut ledger_index) = (0, 0);
    while workspaces.len() < limit && (core_index < core.len() || ledger_index < ledger.len()) {
        match (core.get(core_index), ledger.get(ledger_index)) {
            (Some(core_name), Some(ledger_name)) if core_name == ledger_name => {
                workspaces.push(WorkspaceEntry {
                    name: core_name.clone(),
                    planning: true,
                    ledger: true,
                });
                cursor.core_after = Some(core_name.clone());
                cursor.ledger_after = Some(ledger_name.clone());
                core_index += 1;
                ledger_index += 1;
            }
            (Some(core_name), Some(ledger_name)) if core_name < ledger_name => {
                workspaces.push(WorkspaceEntry {
                    name: core_name.clone(),
                    planning: true,
                    ledger: false,
                });
                cursor.core_after = Some(core_name.clone());
                core_index += 1;
            }
            (Some(_), Some(ledger_name)) | (None, Some(ledger_name)) => {
                workspaces.push(WorkspaceEntry {
                    name: ledger_name.clone(),
                    planning: false,
                    ledger: true,
                });
                cursor.ledger_after = Some(ledger_name.clone());
                ledger_index += 1;
            }
            (Some(core_name), None) => {
                workspaces.push(WorkspaceEntry {
                    name: core_name.clone(),
                    planning: true,
                    ledger: false,
                });
                cursor.core_after = Some(core_name.clone());
                core_index += 1;
            }
            (None, None) => break,
        }
    }
    let more =
        core_index < core.len() || ledger_index < ledger.len() || core_has_more || ledger_has_more;
    WorkspacesPage {
        workspaces,
        next: more.then_some(cursor),
    }
}

fn role_command(
    input: RoleInput,
) -> Result<(RoleAction, HostExecutionContext, CoreCommand), ToolFailure> {
    match input {
        RoleInput::Checkout { request } => {
            let request = decode(request)?;
            Ok((
                RoleAction::Checkout,
                HostExecutionContext::Coordinator,
                CoreCommand::CheckoutRole(request),
            ))
        }
        RoleInput::Submit { request, authority } => {
            let request: pisct_core::SubmitRole = decode(request)?;
            let returned = matches!(request.submission(), RoleSubmission::Returned(_));
            if returned {
                return Err(ToolFailure::invalid(
                    "returned attempts must use the return action",
                ));
            }
            let context = HostExecutionContext::role(request.project().clone(), authority)
                .map_err(ToolFailure::core)?;
            Ok((
                RoleAction::Submit,
                context,
                CoreCommand::SubmitRole(request),
            ))
        }
        RoleInput::Return { request, authority } => {
            let request: pisct_core::SubmitRole = decode(request)?;
            if !matches!(request.submission(), RoleSubmission::Returned(_)) {
                return Err(ToolFailure::invalid(
                    "the return action requires a returned role submission",
                ));
            }
            let context = HostExecutionContext::role(request.project().clone(), authority)
                .map_err(ToolFailure::core)?;
            Ok((
                RoleAction::Return,
                context,
                CoreCommand::SubmitRole(request),
            ))
        }
    }
}

fn core_command(tag: &str, request: ObjectPayload) -> Result<CoreCommand, ToolFailure> {
    decode(json!({ "command": tag, "request": request.into_value() }))
}

fn core_query(tag: &str, request: ObjectPayload) -> Result<CoreQuery, ToolFailure> {
    decode(json!({ "query": tag, "request": request.into_value() }))
}

fn ledger_query(tag: &str, request: ObjectPayload) -> Result<LedgerQuery, ToolFailure> {
    let request = request.into_value();
    if tag == "workspace" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct WorkspaceRequest {
            workspace: pisct_ledger::WorkspaceName,
        }
        let request: WorkspaceRequest = decode(request)?;
        decode(json!({ "query": tag, "input": request.workspace }))
    } else {
        decode(json!({ "query": tag, "input": request }))
    }
}

fn decode<T: DeserializeOwned>(value: impl IntoDecodeValue) -> Result<T, ToolFailure> {
    serde_json::from_value(value.into_decode_value())
        .map_err(|error| ToolFailure::invalid(format!("invalid action request: {error}")))
}

trait IntoDecodeValue {
    fn into_decode_value(self) -> Value;
}

impl IntoDecodeValue for Value {
    fn into_decode_value(self) -> Value {
        self
    }
}

impl IntoDecodeValue for ObjectPayload {
    fn into_decode_value(self) -> Value {
        self.into_value()
    }
}

pisct_mcp::tool_catalog! {
    pub(crate) catalog PisctCatalog for ToolHost {
        Inspect,
        Plan,
        Role,
        Ledger,
        Repository,
        Purge,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pisct_ledger::{
        ApplyLedgerBatch, Cell, CellValue, ColumnKey, DefectMutation, DefectRow, LedgerCode,
        LedgerPath, LedgerRevisionPath, LogicalRevision, WorkspaceGuard, WorkspaceName,
        WorkspaceRevision,
    };

    #[test]
    fn catalog_exposes_only_the_six_initial_tools() {
        let names = [
            <Inspect as Tool<ToolHost>>::NAME,
            <Plan as Tool<ToolHost>>::NAME,
            <Role as Tool<ToolHost>>::NAME,
            <Ledger as Tool<ToolHost>>::NAME,
            <Repository as Tool<ToolHost>>::NAME,
            <Purge as Tool<ToolHost>>::NAME,
        ];

        assert_eq!(
            names,
            ["inspect", "plan", "role", "ledger", "repository", "purge"]
        );
        assert!(!names.contains(&"verify"));
        assert!(!names.contains(&"effect"));
    }

    #[test]
    fn closed_actions_reject_reserved_operational_tools() {
        let verify = serde_json::from_value::<InspectInput>(json!({
            "action": "verify",
            "request": {}
        }));
        let effect = serde_json::from_value::<PlanInput>(json!({
            "action": "effect",
            "request": {}
        }));

        assert!(verify.is_err());
        assert!(effect.is_err());
    }

    #[test]
    fn action_requests_reject_unknown_envelope_fields() {
        let result = serde_json::from_value::<LedgerInput>(json!({
            "action": "create",
            "request": {},
            "raw_sql": "select 1"
        }));

        assert!(result.is_err());
    }

    #[test]
    fn host_frame_admits_a_large_388_row_parity_batch() {
        let workspace = WorkspaceName::new("parity").expect("workspace");
        let guard = WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::new(1));
        let ledger = LedgerRevisionPath::new(
            LedgerPath::new(workspace, LedgerCode::INITIAL),
            LogicalRevision::INITIAL,
        );
        let key = ColumnKey::new("detail").expect("column key");
        let mutations = (0..388)
            .map(|_| {
                let row = DefectRow::new(vec![Cell::new(
                    key.clone(),
                    CellValue::Text("x".repeat(8 * 1024)),
                )])
                .expect("canonical row");
                DefectMutation::Create { row }
            })
            .collect();
        let batch = ApplyLedgerBatch::new(guard, ledger, None, mutations).expect("large batch");
        let frame = serde_json::to_vec(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "ledger",
                "arguments": {
                    "action": "apply_batch",
                    "request": serde_json::to_value(batch).expect("batch JSON")
                }
            }
        }))
        .expect("frame JSON");

        assert!(frame.len() > 2 * 1024 * 1024);
        assert!(frame.len() < crate::HOST_MAX_FRAME_BYTES);
    }

    #[test]
    fn object_payloads_reject_scalars_and_arrays_before_invocation() {
        for request in [json!(null), json!("raw"), json!(["raw"])] {
            let result = serde_json::from_value::<InspectInput>(json!({
                "action": "project",
                "request": request
            }));
            assert!(result.is_err());
        }
    }

    #[test]
    fn role_authority_is_structurally_required_and_canonical() {
        let missing = serde_json::from_value::<RoleInput>(json!({
            "action": "submit",
            "request": {}
        }));
        let malformed = serde_json::from_value::<RoleInput>(json!({
            "action": "submit",
            "request": {},
            "authority": "not-an-attempt"
        }));
        let checkout_with_authority = serde_json::from_value::<RoleInput>(json!({
            "action": "checkout",
            "request": {},
            "authority": "P01/I01/S01/C01/T01/V01/W01"
        }));
        let return_missing = serde_json::from_value::<RoleInput>(json!({
            "action": "return",
            "request": {}
        }));
        let canonical = serde_json::from_value::<RoleInput>(json!({
            "action": "submit",
            "request": {},
            "authority": "P01/I01/S01/C01/T01/V01/W01"
        }));
        let canonical_return = serde_json::from_value::<RoleInput>(json!({
            "action": "return",
            "request": {},
            "authority": "P01/I01/S01/C01/T01/V01/W01"
        }));

        assert!(missing.is_err());
        assert!(malformed.is_err());
        assert!(checkout_with_authority.is_err());
        assert!(return_missing.is_err());
        assert!(canonical.is_ok());
        assert!(canonical_return.is_ok());
    }

    #[test]
    fn success_union_preserves_the_exact_action_variant() {
        let success = InspectSuccess::new(InspectAction::Project, json!({"project": "P01"}))
            .expect("object result");
        let encoded = serde_json::to_value(success).expect("success JSON");

        assert_eq!(
            encoded,
            json!({"action": "project", "value": {"project": "P01"}})
        );
    }

    #[test]
    fn merged_workspace_page_deduplicates_and_retains_source_cursors() {
        let first = merge_workspace_pages(
            vec!["alpha".to_owned(), "common".to_owned()],
            true,
            vec!["common".to_owned(), "ledger.only".to_owned()],
            false,
            WorkspaceCursor::default(),
            2,
        );

        assert_eq!(
            first.workspaces,
            vec![
                WorkspaceEntry {
                    name: "alpha".to_owned(),
                    planning: true,
                    ledger: false,
                },
                WorkspaceEntry {
                    name: "common".to_owned(),
                    planning: true,
                    ledger: true,
                },
            ]
        );
        assert_eq!(
            first.next,
            Some(WorkspaceCursor {
                core_after: Some("common".to_owned()),
                ledger_after: Some("common".to_owned()),
            })
        );
    }

    #[test]
    fn core_purge_adapter_uses_the_stable_closed_wire_tags() {
        let project = json!({"workspace": "alpha", "project": "P01"});
        let preview = core_query(
            "planning_purge_preview",
            decode(json!({
                "project": project,
                "target": "P01/I01"
            }))
            .expect("object payload"),
        )
        .expect("preview query");
        let quiescence = core_query(
            "workspace_quiescence",
            decode(json!({"workspace": "alpha"})).expect("object payload"),
        )
        .expect("quiescence query");
        let purge = core_command(
            "purge_planning_path",
            decode(json!({
                "project": {"workspace": "alpha", "project": "P01"},
                "target": "P01/I01",
                "guard": {"project_epoch": 1, "workspace_epoch": 1}
            }))
            .expect("object payload"),
        )
        .expect("purge command");

        assert!(matches!(preview, CoreQuery::PlanningPurgePreview(_)));
        assert!(matches!(quiescence, CoreQuery::WorkspaceQuiescence(_)));
        assert!(matches!(purge, CoreCommand::PurgePlanningPath(_)));
    }
}
