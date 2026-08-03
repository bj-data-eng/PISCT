use super::transaction_boundary::StoreSql as _;

use std::{
    collections::BTreeSet,
    fmt,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use rmcp::{
    ErrorData, Json, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::IntoCallToolResult, wrapper::Parameters},
    model::{
        CallToolResult, ExtensionCapabilities, Implementation, ListResourcesResult, Meta,
        PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResult, Resource,
        ResourceContents, ServerCapabilities, ServerInfo,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::Serialize;
use serde_json::json;
use turso::Value;

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, NormalizedBootstrapImport},
    check_policy::load_accepted_policy,
    command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
    commit_message::validate_commit_message,
    document::NormalizedPublishSnapshot,
    domain::{
        AssignmentId, AuthoredCreateIntent, CommandId, ContentDigest, ContextDigest,
        CoordinationRole, CreateRequestKey, LifecycleStage, NormalizedCommand,
        RepositoryRelativePath, Title, WorkspaceAllocationCursor, WorkspaceDisplayLabel,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    git_publication::{PublicationTarget, RemoteName},
    git_span::AuthorizedWriteSet,
    git_store::{GitCheckoutRequest, ReservationRelease},
    lifecycle::{
        ActionRecord, CoordinatorCreateResolutionRequest, ForeignProjectResolution,
        FrozenAssignmentContext, LifecycleError, StoredActionKind, StoredAssignmentState,
        assignment_authority_context_digest, project_of,
    },
    mcp_support::{
        WIDGET_HTML, WIDGET_MIME_TYPE, WIDGET_URI, inline_tool_router_schemas, read_output_schema,
        widget_meta,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    prompt::compile_prompt,
    read_output::{CompactRead, read_response},
    request_workspace::{CallerMetadata, CallerWorkspace, CallerWorkspaceError},
    role::{
        AdminCorrectionOperation, AdminCorrectionRequest, AdminImportRequest, AdminPurgeRequest,
        AssignmentView, CommitMessageValidationResult, CoordinatorCreateReference,
        CoordinatorCreateRequest, CoordinatorCreateResult, CoordinatorCreationContext,
        CoordinatorEditRequest, CoordinatorGenerateRequest, CoordinatorPromptRequest,
        CoordinatorPromptResult, CoordinatorPublishOperation, CoordinatorPublishRequest,
        CoordinatorStartRequest, CoordinatorSubmitRequest, DashboardInfo, DashboardOpenResult,
        DocumentReadRequest, DocumentSearchInput, DocumentSearchView, DocumentSectionView,
        DocumentView, GenerationMode, GenerationResult, GitEvidenceRequest, GitEvidenceView,
        ImportResult, OpenDashboardRequest, OperationResult, PathRequest, PromptEnvelope,
        PromptRequest, PublicationPreparationView, PublicationTargetInput, PurgePreview,
        StatusRequest, StatusView, SubmissionOutcome, ValidateCommitMessageRequest,
        VerificationBundle, VerifyRequest,
    },
    store::{CoordinationStore, CoordinationStoreError},
    tool_registry::{ToolHelpRequest, ToolHelpView, ToolName},
    verification::{
        VerificationBoundary, VerificationDecision, VerificationError, validate_frozen_assignment,
        verify_assignment,
    },
};

const SERVER_INSTRUCTIONS: &str = concat!(
    "This is a local path-driven coordination plane. Use canonical PISCT paths only. ",
    "The coordinator is the sole state writer; worker and reviewer tools only compile ",
    "frozen prompts or return verification evidence. Prompts and submissions must retain ",
    "the exact generation and context digest. Checks come from the accepted Git tree, ",
    "never the mutable worktree. No tool accepts shell commands."
);

#[derive(Debug, Clone)]
pub struct CoordinationServiceConfig {
    pub dashboard: DashboardInfo,
}

#[derive(Debug)]
pub struct CoordinationServiceOpenError(String);

impl fmt::Display for CoordinationServiceOpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CoordinationServiceOpenError {}

fn validate_dashboard_info(dashboard: &DashboardInfo) -> Result<(), CoordinationServiceOpenError> {
    let address = dashboard
        .binding
        .parse::<SocketAddr>()
        .map_err(|_| CoordinationServiceOpenError("dashboard binding is invalid".into()))?;
    let canonical_binding = address.to_string();
    let canonical_url = format!("http://{canonical_binding}/dashboard");
    if !dashboard.local_only
        || !address.ip().is_loopback()
        || dashboard.binding != canonical_binding
        || dashboard.dashboard_url != canonical_url
    {
        return Err(CoordinationServiceOpenError(
            "dashboard information must be a canonical loopback binding".into(),
        ));
    }
    Ok(())
}

fn finalized_tool_router() -> Result<ToolRouter<CoordinationService>, CoordinationServiceOpenError>
{
    let mut tool_router = CoordinationService::tool_router();
    inline_tool_router_schemas(&mut tool_router);
    if let Some(route) = tool_router.map.get_mut("dashboard_open") {
        let mut meta = Meta::new();
        meta.0
            .insert("ui".into(), json!({ "resourceUri": WIDGET_URI }));
        meta.0
            .insert("openai/outputTemplate".into(), json!(WIDGET_URI));
        route.attr.meta = Some(meta);
    }

    let routed = tool_router
        .map
        .keys()
        .map(|name| name.as_ref())
        .collect::<BTreeSet<_>>();
    let declared = ToolName::ALL
        .iter()
        .map(|name| name.as_str())
        .collect::<BTreeSet<_>>();
    if routed != declared {
        return Err(CoordinationServiceOpenError(format!(
            "MCP tool registry mismatch: declared={declared:?}, routed={routed:?}"
        )));
    }
    Ok(tool_router)
}

fn encode_query_value(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";

    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

fn scoped_dashboard_info(
    dashboard: &DashboardInfo,
    workspace_key: &str,
    project_path: &str,
    focus_path: &str,
) -> DashboardInfo {
    let workspace = encode_query_value(workspace_key);
    let project = encode_query_value(project_path);
    let focus = encode_query_value(focus_path);
    DashboardInfo {
        dashboard_url: format!(
            "{}?workspace={workspace}&project={project}&path={focus}",
            dashboard.dashboard_url
        ),
        binding: dashboard.binding.clone(),
        local_only: dashboard.local_only,
    }
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ToolFailure {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_generation: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct AuthorityToolFailure {
    #[serde(flatten)]
    failure: ToolFailure,
    #[serde(skip_serializing_if = "Option::is_none")]
    actor_workspace: Option<WorkspaceProvenanceKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_workspace: Option<WorkspaceProvenanceKey>,
}

#[derive(Debug)]
pub(super) enum ToolError {
    Domain(ToolFailure),
    Authority(Box<AuthorityToolFailure>),
    Protocol(ErrorData),
}

impl IntoCallToolResult for ToolError {
    fn into_call_tool_result(self) -> Result<CallToolResult, ErrorData> {
        match self {
            Self::Domain(failure) => serde_json::to_value(failure)
                .map(CallToolResult::structured_error)
                .map_err(|error| {
                    ErrorData::internal_error(
                        format!("failed to serialize a tool failure: {error}"),
                        None,
                    )
                }),
            Self::Authority(failure) => serde_json::to_value(failure)
                .map(CallToolResult::structured_error)
                .map_err(|error| {
                    ErrorData::internal_error(
                        format!("failed to serialize an authority failure: {error}"),
                        None,
                    )
                }),
            Self::Protocol(error) => Err(error),
        }
    }
}

impl ToolError {
    pub(super) fn into_failure(self) -> ToolFailure {
        match self {
            Self::Domain(failure) => failure,
            Self::Authority(failure) => failure.failure,
            Self::Protocol(error) => ToolFailure {
                code: "protocol_error",
                message: error.message.into_owned(),
                retryable: false,
                path: None,
                expected_generation: None,
                observed_generation: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreateBoundaryDecision {
    Parentless,
    Child,
    RejectParentlessAuthorization,
    RejectMissingChildAuthorization,
}

impl CreateBoundaryDecision {
    const fn select(
        parent: Option<&HierarchyPath>,
        authorization: Option<&CoordinatorCreateReference>,
    ) -> Self {
        match (parent, authorization) {
            (None, None) => Self::Parentless,
            (Some(_), Some(_)) => Self::Child,
            (None, Some(_)) => Self::RejectParentlessAuthorization,
            (Some(_), None) => Self::RejectMissingChildAuthorization,
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    CreateBoundaryDecision,
    {
        CreateBoundaryDecision::Parentless => (
            "mcp.create_boundary",
            "parentless",
            "coordinator_create",
        ),
        CreateBoundaryDecision::Child => ("mcp.create_boundary", "child", "coordinator_create"),
        CreateBoundaryDecision::RejectParentlessAuthorization => (
            "mcp.create_boundary",
            "reject_parentless_authorization",
            "coordinator_create",
        ),
        CreateBoundaryDecision::RejectMissingChildAuthorization => (
            "mcp.create_boundary",
            "reject_missing_child_authorization",
            "coordinator_create",
        ),
    }
);

#[derive(Debug, Clone, PartialEq, Eq)]
enum StartBoundaryDecision {
    OwnerWorkspace,
    ExplicitWorkspace(String),
}

impl StartBoundaryDecision {
    fn select(execution_workspace: Option<String>) -> Self {
        match execution_workspace {
            None => Self::OwnerWorkspace,
            Some(workspace) => Self::ExplicitWorkspace(workspace),
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    StartBoundaryDecision,
    {
        StartBoundaryDecision::OwnerWorkspace => (
            "mcp.start_boundary",
            "owner_workspace",
            "coordinator_start",
        ),
        StartBoundaryDecision::ExplicitWorkspace(_) => (
            "mcp.start_boundary",
            "explicit_workspace",
            "coordinator_start",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NextReservationDecision {
    RetryReturned,
    KeepCurrent,
}

impl NextReservationDecision {
    const fn select(state: StoredAssignmentState) -> Self {
        match state {
            StoredAssignmentState::Returned => Self::RetryReturned,
            StoredAssignmentState::Pending
            | StoredAssignmentState::CheckedOut
            | StoredAssignmentState::Blocked
            | StoredAssignmentState::Completed
            | StoredAssignmentState::Accepted => Self::KeepCurrent,
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    NextReservationDecision,
    {
        NextReservationDecision::RetryReturned => (
            "mcp.next_reservation",
            "retry_returned",
            "coordinator_next",
        ),
        NextReservationDecision::KeepCurrent => (
            "mcp.next_reservation",
            "keep_current",
            "coordinator_next",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NextCheckoutDecision {
    ResumeBlocked,
    ReturnCurrent,
    CheckoutNew,
}

impl NextCheckoutDecision {
    const fn select(action: &ActionRecord) -> Self {
        match (action.assignment_id.is_some(), action.state) {
            (true, StoredAssignmentState::Blocked) => Self::ResumeBlocked,
            (
                true,
                StoredAssignmentState::Pending
                | StoredAssignmentState::CheckedOut
                | StoredAssignmentState::Completed
                | StoredAssignmentState::Accepted
                | StoredAssignmentState::Returned,
            ) => Self::ReturnCurrent,
            (
                false,
                StoredAssignmentState::Pending
                | StoredAssignmentState::CheckedOut
                | StoredAssignmentState::Blocked
                | StoredAssignmentState::Completed
                | StoredAssignmentState::Accepted
                | StoredAssignmentState::Returned,
            ) => Self::CheckoutNew,
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    NextCheckoutDecision,
    {
        NextCheckoutDecision::ResumeBlocked => (
            "mcp.next_checkout",
            "resume_blocked",
            "coordinator_next",
        ),
        NextCheckoutDecision::ReturnCurrent => (
            "mcp.next_checkout",
            "return_current",
            "coordinator_next",
        ),
        NextCheckoutDecision::CheckoutNew => (
            "mcp.next_checkout",
            "checkout_new",
            "coordinator_next",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GenerationDecision {
    Preview,
    Apply,
}

impl GenerationDecision {
    const fn select(mode: GenerationMode) -> Self {
        match mode {
            GenerationMode::Preview => Self::Preview,
            GenerationMode::Apply => Self::Apply,
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    GenerationDecision,
    {
        GenerationDecision::Preview => (
            "mcp.generation",
            "preview",
            "coordinator_generate.preview",
        ),
        GenerationDecision::Apply => ("mcp.generation", "apply", "coordinator_generate.apply"),
    }
);

#[derive(Debug, Clone, PartialEq, Eq)]
enum PublicationDecision {
    DocumentRevision {
        path: String,
        expected_generation: u64,
    },
    PlanningSnapshot {
        path: String,
        revisions: Vec<String>,
    },
    PreparePush {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
    },
    PrepareFsck {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
    },
    AttestPush {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
        expected_head: String,
        prepared_operation_digest: String,
        one_use_proof: String,
    },
    AttestFsck {
        path: String,
        target: PublicationTargetInput,
        snapshot_digest: String,
        expected_head: String,
        prepared_operation_digest: String,
        one_use_proof: String,
    },
}

impl PublicationDecision {
    fn select(command: CoordinatorPublishOperation) -> Self {
        match command {
            CoordinatorPublishOperation::DocumentRevision {
                path,
                expected_generation,
            } => Self::DocumentRevision {
                path,
                expected_generation,
            },
            CoordinatorPublishOperation::PlanningSnapshot { path, revisions } => {
                Self::PlanningSnapshot { path, revisions }
            }
            CoordinatorPublishOperation::PublicationPrepare {
                path,
                target: target @ PublicationTargetInput::Push { .. },
                snapshot_digest,
            } => Self::PreparePush {
                path,
                target,
                snapshot_digest,
            },
            CoordinatorPublishOperation::PublicationPrepare {
                path,
                target: target @ PublicationTargetInput::Fsck,
                snapshot_digest,
            } => Self::PrepareFsck {
                path,
                target,
                snapshot_digest,
            },
            CoordinatorPublishOperation::PublicationAttestation {
                path,
                target: target @ PublicationTargetInput::Push { .. },
                snapshot_digest,
                expected_head,
                prepared_operation_digest,
                one_use_proof,
            } => Self::AttestPush {
                path,
                target,
                snapshot_digest,
                expected_head,
                prepared_operation_digest,
                one_use_proof,
            },
            CoordinatorPublishOperation::PublicationAttestation {
                path,
                target: target @ PublicationTargetInput::Fsck,
                snapshot_digest,
                expected_head,
                prepared_operation_digest,
                one_use_proof,
            } => Self::AttestFsck {
                path,
                target,
                snapshot_digest,
                expected_head,
                prepared_operation_digest,
                one_use_proof,
            },
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    PublicationDecision,
    {
        PublicationDecision::DocumentRevision { .. } => (
                "mcp.publication",
                "document_revision",
                "coordinator_publish.document_revision",
            ),
        PublicationDecision::PlanningSnapshot { .. } => (
                "mcp.publication",
                "planning_snapshot",
                "coordinator_publish.planning_snapshot",
            ),
        PublicationDecision::PreparePush { .. } => (
                "mcp.publication",
                "prepare_push",
                "coordinator_publish.publication_prepare_push",
            ),
        PublicationDecision::PrepareFsck { .. } => (
                "mcp.publication",
                "prepare_fsck",
                "coordinator_publish.publication_prepare_fsck",
            ),
        PublicationDecision::AttestPush { .. } => (
                "mcp.publication",
                "attest_push",
                "coordinator_publish.publication_attestation_push",
            ),
        PublicationDecision::AttestFsck { .. } => (
                "mcp.publication",
                "attest_fsck",
                "coordinator_publish.publication_attestation_fsck",
            ),
    }
);

#[derive(Debug, Clone, PartialEq, Eq)]
enum CorrectionDecision {
    ReturnAssignment {
        path: String,
        generation: u64,
        context_digest: String,
        reason: String,
    },
    ReopenAccepted {
        path: String,
        generation: u64,
        context_digest: String,
        reason: String,
    },
    ResolveFinding {
        path: String,
        generation: u64,
        context_digest: String,
        finding_id: String,
        reason: String,
    },
    ReleaseReservation {
        path: String,
        generation: u64,
        reason: String,
    },
}

impl CorrectionDecision {
    fn select(correction: AdminCorrectionOperation) -> Self {
        match correction {
            AdminCorrectionOperation::ReturnAssignment {
                path,
                generation,
                context_digest,
                reason,
            } => Self::ReturnAssignment {
                path,
                generation,
                context_digest,
                reason,
            },
            AdminCorrectionOperation::ReopenAccepted {
                path,
                generation,
                context_digest,
                reason,
            } => Self::ReopenAccepted {
                path,
                generation,
                context_digest,
                reason,
            },
            AdminCorrectionOperation::ResolveFinding {
                path,
                generation,
                context_digest,
                finding_id,
                reason,
            } => Self::ResolveFinding {
                path,
                generation,
                context_digest,
                finding_id,
                reason,
            },
            AdminCorrectionOperation::ReleaseReservation {
                path,
                generation,
                reason,
            } => Self::ReleaseReservation {
                path,
                generation,
                reason,
            },
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    CorrectionDecision,
    {
        CorrectionDecision::ReturnAssignment { .. } => (
                "mcp.correction",
                "return_assignment",
                "admin_correct.return_assignment",
            ),
        CorrectionDecision::ReopenAccepted { .. } => (
                "mcp.correction",
                "reopen_accepted",
                "admin_correct.reopen_accepted",
            ),
        CorrectionDecision::ResolveFinding { .. } => (
                "mcp.correction",
                "resolve_finding",
                "admin_correct.resolve_finding",
            ),
        CorrectionDecision::ReleaseReservation { .. } => (
                "mcp.correction",
                "release_reservation",
                "admin_correct.release_reservation",
            ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubmissionMutationDecision {
    Block,
    ReturnPlanningReview,
    ReturnAndRelease,
    CompleteWorkerGit,
    CompleteGeneratedPlanning,
    CompletePublication,
    CompleteAndRelease,
    Accept,
}

impl SubmissionMutationDecision {
    const fn select(
        outcome: SubmissionOutcome,
        role: CoordinationRole,
        stage: LifecycleStage,
    ) -> Self {
        match outcome {
            SubmissionOutcome::Blocked => Self::Block,
            SubmissionOutcome::Accepted => Self::Accept,
            SubmissionOutcome::Returned => match stage {
                LifecycleStage::PlanningReview => Self::ReturnPlanningReview,
                LifecycleStage::Directive
                | LifecycleStage::AuthoredPlanning
                | LifecycleStage::Implementation
                | LifecycleStage::TaskReview
                | LifecycleStage::HolisticCycleReview
                | LifecycleStage::InitiativeSprawlReview
                | LifecycleStage::SemverClassification
                | LifecycleStage::GeneratedPlanningSnapshot
                | LifecycleStage::AuthorizedPublication
                | LifecycleStage::Complete => Self::ReturnAndRelease,
            },
            SubmissionOutcome::Completed => match role {
                CoordinationRole::Worker => Self::CompleteWorkerGit,
                CoordinationRole::Coordinator | CoordinationRole::Reviewer => match stage {
                    LifecycleStage::GeneratedPlanningSnapshot => Self::CompleteGeneratedPlanning,
                    LifecycleStage::AuthorizedPublication => Self::CompletePublication,
                    LifecycleStage::Directive
                    | LifecycleStage::AuthoredPlanning
                    | LifecycleStage::PlanningReview
                    | LifecycleStage::Implementation
                    | LifecycleStage::TaskReview
                    | LifecycleStage::HolisticCycleReview
                    | LifecycleStage::InitiativeSprawlReview
                    | LifecycleStage::SemverClassification
                    | LifecycleStage::Complete => Self::CompleteAndRelease,
                },
            },
        }
    }

    const fn outcome(self) -> SubmissionOutcome {
        match self {
            Self::Block => SubmissionOutcome::Blocked,
            Self::ReturnPlanningReview | Self::ReturnAndRelease => SubmissionOutcome::Returned,
            Self::CompleteWorkerGit
            | Self::CompleteGeneratedPlanning
            | Self::CompletePublication
            | Self::CompleteAndRelease => SubmissionOutcome::Completed,
            Self::Accept => SubmissionOutcome::Accepted,
        }
    }

    const fn requires_verification(self) -> bool {
        matches!(
            self,
            Self::CompleteWorkerGit
                | Self::CompleteGeneratedPlanning
                | Self::CompletePublication
                | Self::CompleteAndRelease
                | Self::Accept
        )
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    SubmissionMutationDecision,
    {
        SubmissionMutationDecision::Block => (
            "mcp.submission_mutation",
            "block",
            "coordinator_submit.blocked",
        ),
        SubmissionMutationDecision::ReturnPlanningReview => (
            "mcp.submission_mutation",
            "return_planning_review",
            "coordinator_submit.returned",
        ),
        SubmissionMutationDecision::ReturnAndRelease => (
            "mcp.submission_mutation",
            "return_and_release",
            "coordinator_submit.returned",
        ),
        SubmissionMutationDecision::CompleteWorkerGit => (
            "mcp.submission_mutation",
            "complete_worker_git",
            "coordinator_submit.completed",
        ),
        SubmissionMutationDecision::CompleteGeneratedPlanning => (
            "mcp.submission_mutation",
            "complete_generated_planning",
            "coordinator_submit.completed",
        ),
        SubmissionMutationDecision::CompletePublication => (
            "mcp.submission_mutation",
            "complete_publication",
            "coordinator_submit.completed",
        ),
        SubmissionMutationDecision::CompleteAndRelease => (
            "mcp.submission_mutation",
            "complete_and_release",
            "coordinator_submit.completed",
        ),
        SubmissionMutationDecision::Accept => (
            "mcp.submission_mutation",
            "accept",
            "coordinator_submit.accepted",
        ),
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PurgeDecision {
    Preview,
    Execute,
}

impl PurgeDecision {
    const fn select(confirmation: &Option<String>) -> Self {
        match confirmation {
            None => Self::Preview,
            Some(_) => Self::Execute,
        }
    }
}

#[cfg(test)]
define_stateful_decision_catalog!(
    PurgeDecision,
    {
        PurgeDecision::Preview => ("mcp.purge", "preview", "admin_purge"),
        PurgeDecision::Execute => ("mcp.purge", "execute", "admin_purge"),
    }
);

#[derive(Debug, Clone)]
pub struct CoordinationService {
    store: CoordinationStore,
    dashboard: DashboardInfo,
    tool_router: ToolRouter<Self>,
}

#[tool_router(router = tool_router)]
impl CoordinationService {
    /// Opens the coordination role service with an in-memory exact coordination database.
    ///
    /// # Errors
    ///
    /// Returns an error when the dashboard configuration is invalid.
    pub async fn open_memory(
        config: CoordinationServiceConfig,
    ) -> Result<Self, CoordinationServiceOpenError> {
        let store = CoordinationStore::open_memory()
            .await
            .map_err(|error| CoordinationServiceOpenError(error.to_string()))?;
        Self::from_store(store, config)
    }

    pub(super) fn from_store(
        store: CoordinationStore,
        config: CoordinationServiceConfig,
    ) -> Result<Self, CoordinationServiceOpenError> {
        validate_dashboard_info(&config.dashboard)?;
        let tool_router = finalized_tool_router()?;
        Ok(Self {
            store,
            dashboard: config.dashboard,
            tool_router,
        })
    }

    #[must_use]
    pub fn declared_tool_names() -> Vec<&'static str> {
        ToolName::ALL.iter().map(|name| name.as_str()).collect()
    }

    /// Returns the exact finalized MCP descriptor for one registered operation.
    ///
    /// This is a pure registry read and does not open Turso or start the dashboard.
    ///
    /// # Errors
    ///
    /// Returns an error if the compiled tool registry is internally inconsistent.
    pub fn describe_tool(tool: ToolName) -> Result<ToolHelpView, CoordinationServiceOpenError> {
        let tool_router = finalized_tool_router()?;
        let route = tool_router.map.get(tool.as_str()).ok_or_else(|| {
            CoordinationServiceOpenError(format!(
                "declared MCP operation '{}' is not registered",
                tool.as_str()
            ))
        })?;
        Ok(ToolHelpView::new(tool, route.attr.clone()))
    }

    #[must_use]
    pub fn routed_tool_names(&self) -> Vec<String> {
        let mut names = self
            .tool_router
            .map
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[tool(
        description = "Owner-select an optional active execution workspace and atomically start the project with a replayable frozen execution binding; policy and Git checkout remain deferred.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_start(
        &self,
        Parameters(request): Parameters<CoordinatorStartRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<OperationResult>, ToolError> {
        let CoordinatorStartRequest {
            path,
            execution_workspace,
        } = request;
        let decision = StartBoundaryDecision::select(execution_workspace);
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let project = parse_project(&path)?;
        let actor_provenance = caller.provenance_key().clone();
        let owner = self
            .store
            .workspace_for_identity(caller.provenance_key(), caller.repository_directory())
            .await
            .map_err(|error| {
                authority_error(
                    error,
                    Some(project.to_string()),
                    Some(actor_provenance.clone()),
                    None,
                )
            })?
            .ok_or_else(|| {
                create_failure(
                    "authorization_denied",
                    "start caller does not own the submitted project",
                    false,
                    Some(&project),
                    None,
                    None,
                    (Some(actor_provenance.clone()), None),
                )
            })?;
        if !self
            .store
            .workspace_owns_project(owner.workspace_id(), &project)
            .await
            .map_err(|error| {
                authority_error(
                    error,
                    Some(project.to_string()),
                    Some(actor_provenance.clone()),
                    None,
                )
            })?
        {
            return Err(create_failure(
                "authorization_denied",
                "start caller does not own the submitted project",
                false,
                Some(&project),
                None,
                None,
                (Some(actor_provenance), None),
            ));
        }
        let target_provenance = owner.provenance_key().clone();
        let execution_provenance = match decision {
            StartBoundaryDecision::OwnerWorkspace => target_provenance.clone(),
            StartBoundaryDecision::ExplicitWorkspace(workspace) => {
                WorkspaceProvenanceKey::parse(workspace).map_err(|error| {
                    create_failure(
                        "invalid_input",
                        error,
                        false,
                        Some(&project),
                        None,
                        None,
                        (None, Some(target_provenance.clone())),
                    )
                })?
            }
        };
        self.store
            .start_project_lifecycle_in(owner.workspace_id(), &project, &execution_provenance)
            .await
            .map_err(|error| start_lifecycle_error(error, &project, target_provenance.clone()))?;
        let cursor = self
            .store
            .workspace_cursor(owner.workspace_id())
            .await
            .map_err(tool_error)?;
        Ok(Json(OperationResult {
            path: project.to_string(),
            operation: "coordinator_start".into(),
            workspace_cursor: cursor,
            context_digest: None,
            detail: "accepted".into(),
            publication_preparation: None,
        }))
    }

    #[tool(
        description = "Return the existing checkout or atomically reserve and check out one deterministic dependency-eligible next action in canonical precedence and numeric path order.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_next(
        &self,
        Parameters(request): Parameters<PathRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<AssignmentView>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let scope = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(&caller, &scope).await?;
        let _planning_transition = self.store.planning_transition_guard().await;
        let action = self
            .store
            .next_action(&workspace_id, &scope)
            .await
            .map_err(tool_error)?;
        let action = match NextReservationDecision::select(action.state) {
            NextReservationDecision::RetryReturned => self
                .store
                .retry_returned(&action)
                .await
                .map_err(tool_error)?,
            NextReservationDecision::KeepCurrent => action,
        };
        match NextCheckoutDecision::select(&action) {
            NextCheckoutDecision::ResumeBlocked => {
                let current = self
                    .store
                    .assignment_view_for_action(&action)
                    .await
                    .map_err(tool_error)?;
                require_repository_basis_worktree(&current.repository, &caller)?;
                self.store
                    .resume_blocked_assignment(action.clone())
                    .await
                    .map_err(tool_error)?;
                let resumed = self
                    .store
                    .next_action(&workspace_id, &action.target_path)
                    .await
                    .map_err(tool_error)?;
                let view = self
                    .store
                    .assignment_view_for_action(&resumed)
                    .await
                    .map_err(tool_error)?;
                require_repository_basis_worktree(&view.repository, &caller)?;
                Ok(Json(view))
            }
            NextCheckoutDecision::ReturnCurrent => {
                let current = self
                    .store
                    .assignment_view_for_action(&action)
                    .await
                    .map_err(tool_error)?;
                require_repository_basis_worktree(&current.repository, &caller)?;
                Ok(Json(current))
            }
            NextCheckoutDecision::CheckoutNew => {
                self.checkout_action(action, &caller).await.map(Json)
            }
        }
    }

    #[tool(
        description = "Read the byte-stable frozen coordinator prompt and atomically refresh its live server-owned creation context when the current assignment is eligible.",
        output_schema = read_output_schema::<CoordinatorPromptResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_prompt(
        &self,
        Parameters(request): Parameters<CoordinatorPromptRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let path = parse_path(&request.path)?;
        let target = self.resolve_workspace_runtime(&caller, &path).await?;
        let error_target = (target.provenance_key() != caller.provenance_key())
            .then(|| target.provenance_key().clone());
        let snapshot = self
            .store
            .coordinator_prompt_snapshot(
                caller.provenance_key(),
                caller.repository_directory(),
                caller.observation().worktree_root(),
                target.workspace_id(),
                &path,
            )
            .await
            .map_err(|error| {
                authority_error(
                    error,
                    Some(path.to_string()),
                    Some(caller.provenance_key().clone()),
                    error_target.clone(),
                )
            })?;
        let prompt: PromptEnvelope =
            serde_json::from_str(&snapshot.frozen.prompt_json).map_err(|error| {
                authority_error(
                    LifecycleError::Corrupt(format!(
                        "stored coordinator prompt is malformed: {error}"
                    )),
                    Some(path.to_string()),
                    Some(caller.provenance_key().clone()),
                    error_target.clone(),
                )
            })?;
        if prompt.path != path.to_string()
            || prompt.role != super::role::RoleInput::Coordinator
            || prompt.context_digest != snapshot.frozen.context_digest.as_str()
            || prompt.return_contract.exact_context_digest != prompt.context_digest
        {
            return Err(authority_error(
                LifecycleError::Corrupt(
                    "stored coordinator prompt does not match its frozen authority".into(),
                ),
                Some(path.to_string()),
                Some(caller.provenance_key().clone()),
                error_target,
            ));
        }
        let creation_context =
            snapshot
                .creation_authorization
                .map(|authorization| CoordinatorCreationContext {
                    authorization: CoordinatorCreateReference {
                        path: authorization.frozen.assignment_path.to_string(),
                        generation: authorization.frozen.generation,
                        context_digest: authorization.context_digest.as_str().to_owned(),
                    },
                    target_workspace: authorization.frozen.target.provenance_key,
                    expected_workspace_cursor: authorization.expected_cursor.get(),
                });
        read_response(
            request.format,
            &CoordinatorPromptResult {
                prompt,
                creation_context,
            },
        )
        .map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Consume one closed CoordinatorCreateRequest and atomically allocate one server-owned canonical path, returning the exact five-field CoordinatorCreateResult.",
        output_schema = read_output_schema::<CoordinatorCreateResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_create(
        &self,
        Parameters(request): Parameters<CoordinatorCreateRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<CoordinatorCreateResult>, ToolError> {
        let parent = request
            .parent
            .as_deref()
            .map(HierarchyPath::parse)
            .transpose()
            .map_err(|error| create_invalid(error, None, None, None))?;
        let title = Title::normalize(request.title)
            .map_err(|error| create_invalid(error, parent.as_ref(), None, None))?;
        let expected_cursor = WorkspaceAllocationCursor::new(request.expected_workspace_cursor)
            .map_err(|error| create_invalid(error, parent.as_ref(), None, None))?;
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(|error| create_caller_workspace_error(error, parent.as_ref()))?;
        let actor_provenance = caller.provenance_key().clone();

        let create_decision =
            CreateBoundaryDecision::select(parent.as_ref(), request.authorization.as_ref());
        match create_decision {
            CreateBoundaryDecision::RejectParentlessAuthorization => {
                return Err(create_invalid(
                    "parentless project creation forbids authorization",
                    None,
                    Some(actor_provenance),
                    None,
                ));
            }
            CreateBoundaryDecision::RejectMissingChildAuthorization => {
                let Some(parent) = parent.as_ref() else {
                    return Err(create_invalid(
                        "create authorization shape changed after classification",
                        None,
                        Some(actor_provenance),
                        None,
                    ));
                };
                return Err(create_invalid(
                    "child creation requires a complete non-null authorization",
                    Some(parent),
                    Some(actor_provenance),
                    None,
                ));
            }
            CreateBoundaryDecision::Parentless | CreateBoundaryDecision::Child => {}
        }
        if let Some(parent) = &parent
            && parent.child_with_code(1).is_err()
        {
            return Err(create_invalid(
                "submitted parent kind cannot own a child",
                Some(parent),
                Some(actor_provenance),
                None,
            ));
        }

        let reference = request
            .authorization
            .map(|reference| {
                let path = HierarchyPath::parse(&reference.path).map_err(|error| {
                    create_invalid(error, parent.as_ref(), Some(actor_provenance.clone()), None)
                })?;
                let context = ContextDigest::parse(reference.context_digest).map_err(|error| {
                    create_invalid(error, parent.as_ref(), Some(actor_provenance.clone()), None)
                })?;
                Ok::<_, ToolError>((path, reference.generation, context))
            })
            .transpose()?;
        let supplied_reference = reference
            .as_ref()
            .map(|(path, generation, context)| (path, *generation, context));
        let request_key = CreateRequestKey::derive(
            caller.repository_directory(),
            parent.as_ref(),
            &title,
            expected_cursor,
            supplied_reference,
        )
        .map_err(|error| {
            create_failure(
                "corrupt_ledger",
                error,
                false,
                parent.as_ref(),
                None,
                None,
                (Some(actor_provenance.clone()), None),
            )
        })?;

        let _planning_transition = self.store.planning_transition_guard().await;
        if let Some(result) = self
            .store
            .create_receipt(
                &actor_provenance,
                caller.repository_directory(),
                &request_key,
            )
            .await
            .map_err(|error| {
                create_store_error(
                    error,
                    parent.as_ref(),
                    Some(actor_provenance.clone()),
                    parent.is_none().then(|| actor_provenance.clone()),
                )
            })?
        {
            return Ok(Json(result));
        }

        let resolved_target = if let Some(parent) = parent.as_ref() {
            Some(self.resolve_workspace_runtime(&caller, parent).await?)
        } else {
            None
        };
        let authorization = match (
            parent.as_ref(),
            reference.as_ref(),
            resolved_target.as_ref(),
        ) {
            (Some(parent), Some((reference_path, generation, context)), Some(target)) => {
                let resolved = self
                    .store
                    .resolve_coordinator_create_authorization(CoordinatorCreateResolutionRequest {
                        actor_provenance: &actor_provenance,
                        actor_repository: caller.repository_directory(),
                        actor_worktree: caller.observation().worktree_root(),
                        target_workspace_id: target.workspace_id(),
                        reference_path,
                        reference_generation: *generation,
                        reference_context: context,
                        parent,
                        expected_cursor,
                    })
                    .await;
                match resolved {
                    Ok(authorization) => Some(authorization),
                    Err(error) => {
                        let target_provenance =
                            (matches!(&error, LifecycleError::StaleGeneration { .. })
                                || target.provenance_key() != &actor_provenance)
                                .then(|| target.provenance_key().clone());
                        return Err(create_lifecycle_error(
                            error,
                            Some(parent),
                            Some(actor_provenance.clone()),
                            target_provenance,
                        ));
                    }
                }
            }
            (None, None, None) => None,
            _ => {
                return Err(create_invalid(
                    "create authorization shape changed after validation",
                    parent.as_ref(),
                    Some(actor_provenance),
                    None,
                ));
            }
        };
        let target_provenance = authorization
            .as_ref()
            .map(|authorization| authorization.frozen.target.provenance_key.clone())
            .or_else(|| parent.is_none().then(|| actor_provenance.clone()));
        let authored = AuthoredCreateIntent {
            request_key,
            parent: parent.clone(),
            title,
            expected_cursor,
            actor_provenance: actor_provenance.clone(),
            actor_repository: caller.repository_directory().clone(),
            workspace_title: Title::normalize(caller.workspace_title()).map_err(|error| {
                create_failure(
                    "corrupt_ledger",
                    error,
                    false,
                    parent.as_ref(),
                    None,
                    None,
                    (Some(actor_provenance.clone()), target_provenance.clone()),
                )
            })?,
            display_label: WorkspaceDisplayLabel::parse(caller.display_label()).map_err(
                |error| {
                    create_failure(
                        "corrupt_ledger",
                        error,
                        false,
                        parent.as_ref(),
                        None,
                        None,
                        (Some(actor_provenance.clone()), target_provenance.clone()),
                    )
                },
            )?,
            authorization,
        };
        self.store
            .create(authored)
            .await
            .map(Json)
            .map_err(|error| {
                create_store_error(
                    error,
                    parent.as_ref(),
                    Some(actor_provenance),
                    target_provenance,
                )
            })
    }

    #[tool(
        description = "Apply one generation-checked batch of typed document section edits and recorded dependency operations to an existing entity.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn coordinator_edit(
        &self,
        Parameters(request): Parameters<CoordinatorEditRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<OperationResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(&caller, &path).await?;
        CoordinationCommandBoundary::new(self.store.clone())
            .edit_in_workspace(&workspace_id, request)
            .await
            .map(Json)
    }

    #[tool(
        description = "Publish an immutable document revision or planning snapshot, or prepare and attest an exact one-use publication operation.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn coordinator_publish(
        &self,
        Parameters(request): Parameters<CoordinatorPublishRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<OperationResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.publish(request, &caller).await.map(Json)
    }

    #[tool(
        description = "Run the assignment's accepted-tree typed checks and persist completed required-gate evidence through the coordinator command boundary.",
        output_schema = read_output_schema::<VerificationBundle>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_verify(
        &self,
        Parameters(request): Parameters<VerifyRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(&caller, &path).await?;
        let _planning_transition = self.store.planning_transition_guard().await;
        let context = parse_context(&request.context_digest)?;
        let (action, frozen) = self
            .store
            .current_action_for_request(&workspace_id, &path, request.generation, &context)
            .await
            .map_err(tool_error)?;
        require_same_worktree(&frozen, &caller)?;
        self.store
            .require_action_mutation_allowed(&action)
            .await
            .map_err(tool_error)?;
        let bundle = verify_assignment(
            &self.store,
            &workspace_id,
            &path,
            None,
            request.generation,
            &context,
            request.check_ids.as_deref(),
        )
        .await
        .map_err(tool_error)?;
        let decision =
            VerificationDecision::select(VerificationBoundary::Coordinator, bundle.required_gate);
        if decision.persists() {
            let git_observation = caller.observation();
            self.store
                .record_verification_bundle(
                    &workspace_id,
                    &action,
                    &frozen,
                    &bundle,
                    git_observation,
                )
                .await
                .map_err(tool_error)?;
        }
        read_response(request.format, &bundle).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Record one exact blocked, returned, completed, or accepted result; derive and persist the owned Git span automatically where the action changes source.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn coordinator_submit(
        &self,
        Parameters(request): Parameters<CoordinatorSubmitRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<OperationResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.submit(request, &caller).await.map(Json)
    }

    #[tool(
        description = "Read non-creating caller-workspace discovery when path is omitted, or bounded lifecycle, planning, assignment, finding, verification, Git, and recovery state for one canonical scope.",
        output_schema = read_output_schema::<StatusView>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_status(
        &self,
        Parameters(request): Parameters<StatusRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let format = request.format;
        let status = if let Some(path) = request.path.as_deref() {
            let path = parse_path(path)?;
            let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
            CoordinationCommandBoundary::new(self.store.clone())
                .status(runtime.workspace_key(), None, request)
                .await?
        } else {
            CoordinationCommandBoundary::new(self.store.clone())
                .status(
                    caller.workspace_key(),
                    Some(caller.repository_directory().as_str()),
                    request,
                )
                .await?
        };
        read_response(format, &status).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Preview deterministic generated-plan drift or apply the exact journaled candidate for the current generation action.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn coordinator_generate(
        &self,
        Parameters(request): Parameters<CoordinatorGenerateRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<GenerationResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.generate(request, &caller).await.map(Json)
    }

    #[tool(
        description = "Read the frozen worker prompt using its canonical P/I/S/C/T assignment path; a metadata-less subagent resolves only one unique active worker assignment, and Vxx document revisions are rejected.",
        output_schema = read_output_schema::<PromptEnvelope>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn worker_prompt(
        &self,
        Parameters(request): Parameters<PromptRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve_for_role(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_prompt(request, CoordinationRole::Worker, caller.as_ref())
            .await
    }

    #[tool(
        description = "Run accepted-tree checks for the exact worker assignment; a metadata-less subagent resolves it by path, generation, and context digest, and no identity, evidence, or state is persisted.",
        output_schema = read_output_schema::<VerificationBundle>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn worker_verify(
        &self,
        Parameters(request): Parameters<VerifyRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve_for_role(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_verify(request, CoordinationRole::Worker, caller.as_ref())
            .await
    }

    #[tool(
        description = "Read the frozen reviewer prompt using its canonical P/I/S/C/T assignment path; a metadata-less subagent resolves only one unique active reviewer assignment, and Vxx document revisions are rejected.",
        output_schema = read_output_schema::<PromptEnvelope>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn reviewer_prompt(
        &self,
        Parameters(request): Parameters<PromptRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve_for_role(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_prompt(request, CoordinationRole::Reviewer, caller.as_ref())
            .await
    }

    #[tool(
        description = "Run accepted-tree checks for the exact reviewer assignment; a metadata-less subagent resolves it by path, generation, and context digest, and no identity, evidence, or state is persisted.",
        output_schema = read_output_schema::<VerificationBundle>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn reviewer_verify(
        &self,
        Parameters(request): Parameters<VerifyRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve_for_role(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_verify(request, CoordinationRole::Reviewer, caller.as_ref())
            .await
    }

    #[tool(
        description = "Read one bounded draft or immutable revision; compact output is default and format json returns the complete typed view.",
        output_schema = read_output_schema::<DocumentView>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn document_read(
        &self,
        Parameters(request): Parameters<DocumentReadRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let format = request.format;
        let (document_path, _) = parse_document_address(&request.path)?;
        let runtime = self
            .resolve_workspace_runtime(&caller, &document_path)
            .await?;
        let view = CoordinationCommandBoundary::new(self.store.clone())
            .read_document(runtime.workspace_key(), request)
            .await?;
        read_response(format, &view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Search bounded headings and bodies under the smallest canonical scope; compact output is default and format json is complete.",
        output_schema = read_output_schema::<DocumentSearchView>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn document_search(
        &self,
        Parameters(request): Parameters<DocumentSearchInput>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let format = request.format;
        let path = parse_path(&request.path)?;
        let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
        let view = CoordinationCommandBoundary::new(self.store.clone())
            .search(runtime.workspace_key(), request)
            .await?;
        read_response(format, &view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Read bounded current Git evidence for one canonical P/I/S/C/T path, with direct and recursive producer spans distinguished explicitly.",
        output_schema = read_output_schema::<GitEvidenceView>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn git_evidence(
        &self,
        Parameters(request): Parameters<GitEvidenceRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let format = request.format;
        let path = parse_path(&request.path)?;
        let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
        let view = CoordinationCommandBoundary::new(self.store.clone())
            .git_evidence(runtime.canonical_repository().as_str(), request)
            .await?;
        read_response(format, &view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Validate a Surgeist commit message statelessly under the final coordination API.",
        output_schema = read_output_schema::<CommitMessageValidationResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn commit_validate(
        &self,
        Parameters(request): Parameters<ValidateCommitMessageRequest>,
    ) -> Result<CallToolResult, ToolError> {
        let result = validate_commit_message(&request.message);
        read_response(request.format, &result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Return the loopback coordination dashboard information supplied at service construction.",
        output_schema = read_output_schema::<DashboardOpenResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn dashboard_open(
        &self,
        Parameters(request): Parameters<OpenDashboardRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let format = request.format;
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let snapshot = self.store.snapshot().await.map_err(tool_error)?;
        let parsed_path = request.path.as_deref().map(parse_path).transpose()?;
        let runtime = match parsed_path.as_ref() {
            Some(path) => Some(self.resolve_workspace_runtime(&caller, path).await?),
            None => self
                .store
                .workspace_for_repository(caller.repository_directory().as_str())
                .await
                .map_err(tool_error)?,
        };
        let workspace = runtime.as_ref().and_then(|runtime| {
            snapshot
                .workspaces()
                .iter()
                .find(|workspace| workspace.workspace_id() == runtime.workspace_id())
        });
        let focus = match parsed_path {
            Some(path) => {
                let runtime = runtime
                    .as_ref()
                    .ok_or_else(|| invalid("workspace is not registered"))?;
                let workspace = workspace.ok_or_else(|| {
                    tool_error(LifecycleError::Corrupt(
                        "registered workspace is absent from the current projection".into(),
                    ))
                })?;
                let project_path = project_of(&path);
                if !workspace
                    .projects()
                    .iter()
                    .any(|project| project.path() == &project_path)
                {
                    return Err(invalid("canonical project path is not registered"));
                }
                if path != project_path {
                    let connection = self.store.database.connect().map_err(tool_error)?;
                    let mut rows = connection
                        .sql_query(
                            "SELECT 1 FROM coordination_entity_projection
                             WHERE workspace_id = ? AND canonical_path = ? LIMIT 1",
                            vec![
                                Value::Text(runtime.workspace_id().to_string()),
                                Value::Text(path.to_string()),
                            ],
                        )
                        .await
                        .map_err(tool_error)?;
                    if rows.next().await.map_err(tool_error)?.is_none() {
                        return Err(invalid("dashboard focus path is not registered"));
                    }
                }
                Some((
                    runtime.workspace_key().to_owned(),
                    project_path.to_string(),
                    path.to_string(),
                ))
            }
            None => match workspace.map(|workspace| workspace.projects()) {
                None | Some([]) => None,
                Some([project]) => Some((
                    runtime
                        .as_ref()
                        .map_or(caller.workspace_key(), |runtime| runtime.workspace_key())
                        .to_owned(),
                    project.path().to_string(),
                    project.path().to_string(),
                )),
                Some(_) => {
                    return Err(invalid(
                        "dashboard path is required when the caller workspace has multiple projects",
                    ));
                }
            },
        };
        let project_path = focus
            .as_ref()
            .map(|(_, project_path, _)| project_path.clone());
        let result = DashboardOpenResult {
            dashboard: focus.as_ref().map_or_else(
                || self.dashboard.clone(),
                |(workspace_key, project_path, focus_path)| {
                    scoped_dashboard_info(&self.dashboard, workspace_key, project_path, focus_path)
                },
            ),
            project_path,
        };
        read_response(format, &result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Describe one registered MCP operation from the exact finalized router. The default is concise text; format json returns the complete descriptor used by tools/list.",
        output_schema = read_output_schema::<ToolHelpView>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn tool_help(
        &self,
        Parameters(request): Parameters<ToolHelpRequest>,
    ) -> Result<CallToolResult, ToolError> {
        let route = self
            .tool_router
            .map
            .get(request.tool.as_str())
            .ok_or_else(|| invalid("requested MCP operation is not registered"))?;
        let view = ToolHelpView::new(request.tool, route.attr.clone());
        read_response(request.format, &view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Apply one modeled recovery transition with exact path, generation, and context guards; no raw SQL or arbitrary transition is exposed.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn admin_correct(
        &self,
        Parameters(request): Parameters<AdminCorrectionRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<OperationResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.correct(request, &caller).await.map(Json)
    }

    #[tool(
        description = "Idempotently validate and apply one strict manifest-v2 packet plus retired allocation evidence in one atomic transaction, using the exact caller workspace allocation cursor.",
        output_schema = read_output_schema::<ImportResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn admin_import(
        &self,
        Parameters(request): Parameters<AdminImportRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<ImportResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let project_folder =
            canonical_project_folder(caller.worktree_root(), &request.project_folder)?;
        let packet = BootstrapPacket::read(&project_folder).map_err(import_packet_error)?;
        let expected_workspace_cursor =
            WorkspaceAllocationCursor::new(request.expected_workspace_cursor).map_err(invalid)?;
        let title = Title::normalize(caller.workspace_title()).map_err(invalid)?;
        let display_label =
            WorkspaceDisplayLabel::parse(caller.display_label()).map_err(invalid)?;
        let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_caller(
            CommandId::generate(),
            expected_workspace_cursor,
            packet,
            title,
            display_label,
            caller.provenance_key().clone(),
            caller.repository_directory().clone(),
        ));
        let result = self
            .store
            .execute(&command)
            .await
            .map_err(import_store_error)?;
        result.import_result().cloned().map(Json).ok_or_else(|| {
            store_error(CoordinationStoreError::CorruptLedger {
                sequence: result.event().workspace_sequence(),
                reason: "bootstrap import command returned no import result".into(),
            })
        })
    }

    #[tool(
        description = "Preview or execute only a whole-workspace purge bound to the exact current incarnation and cursor confirmation.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn admin_purge(
        &self,
        Parameters(request): Parameters<AdminPurgeRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<PurgePreview>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.purge(request, &caller).await.map(Json)
    }

    async fn role_prompt(
        &self,
        request: PromptRequest,
        role: CoordinationRole,
        caller: Option<&CallerWorkspace>,
    ) -> Result<CallToolResult, ToolError> {
        let path = parse_path(&request.path)?;
        let (action, frozen) = match caller {
            Some(caller) => {
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                let current = self
                    .store
                    .current_action_for_role(&workspace_id, &path, role)
                    .await
                    .map_err(tool_error)?;
                require_same_worktree(&current.1, caller)?;
                current
            }
            None => self
                .store
                .current_action_for_role_unscoped(&path, role)
                .await
                .map_err(tool_error)?,
        };
        let validated = validate_frozen_assignment(
            &self.store,
            &action.workspace_id,
            &path,
            Some(role),
            action.generation,
            &frozen.context_digest,
        )
        .await
        .map_err(tool_error)?;
        let prompt: PromptEnvelope =
            serde_json::from_str(&validated.frozen.prompt_json).map_err(tool_error)?;
        read_response(request.format, &prompt).map_err(ToolError::Protocol)
    }

    async fn role_verify(
        &self,
        request: VerifyRequest,
        role: CoordinationRole,
        caller: Option<&CallerWorkspace>,
    ) -> Result<CallToolResult, ToolError> {
        let path = parse_path(&request.path)?;
        let context = parse_context(&request.context_digest)?;
        let workspace_id = match caller {
            Some(caller) => {
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                self.require_assignment_worktree(
                    &workspace_id,
                    &path,
                    request.generation,
                    &context,
                    caller,
                )
                .await?;
                workspace_id
            }
            None => {
                let (action, _) = self
                    .store
                    .current_action_for_request_unscoped(&path, request.generation, &context)
                    .await
                    .map_err(tool_error)?;
                if action.role != role {
                    return Err(tool_error(LifecycleError::WrongRole {
                        expected: role,
                        observed: action.role,
                    }));
                }
                action.workspace_id
            }
        };
        let bundle = verify_assignment(
            &self.store,
            &workspace_id,
            &path,
            Some(role),
            request.generation,
            &context,
            request.check_ids.as_deref(),
        )
        .await
        .map_err(tool_error)?;
        let boundary = match role {
            CoordinationRole::Worker => VerificationBoundary::Worker,
            CoordinationRole::Reviewer => VerificationBoundary::Reviewer,
            CoordinationRole::Coordinator => VerificationBoundary::Coordinator,
        };
        let decision = VerificationDecision::select(boundary, bundle.required_gate);
        debug_assert!(
            !decision.persists(),
            "worker and reviewer verification never persists evidence"
        );
        read_response(request.format, &bundle).map_err(ToolError::Protocol)
    }

    async fn require_assignment_worktree(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context: &ContextDigest,
        caller: &CallerWorkspace,
    ) -> Result<(), ToolError> {
        let (_, frozen) = self
            .store
            .current_action_for_request(workspace_id, path, generation, context)
            .await
            .map_err(tool_error)?;
        require_same_worktree(&frozen, caller)
    }

    #[cfg(test)]
    async fn create_test_project(
        &self,
        caller: &CallerWorkspace,
    ) -> Result<WorkspaceId, ToolError> {
        self.coordinator_create(
            Parameters(CoordinatorCreateRequest {
                parent: None,
                title: "Test project".to_owned(),
                expected_workspace_cursor: 0,
                authorization: None,
            }),
            CallerMetadata::for_worktree(Path::new(caller.observation().worktree_root().as_str())),
        )
        .await?;
        self.store
            .workspace_for_provenance(caller.provenance_key())
            .await
            .map_err(lifecycle_error)?
            .map(|runtime| runtime.workspace_id().clone())
            .ok_or_else(|| tool_error("canonical create did not bind its caller workspace"))
    }

    async fn resolve_workspace(
        &self,
        caller: &CallerWorkspace,
        path: &HierarchyPath,
    ) -> Result<WorkspaceId, ToolError> {
        self.resolve_workspace_runtime(caller, path)
            .await
            .map(|runtime| runtime.workspace_id().clone())
    }

    async fn resolve_workspace_runtime(
        &self,
        caller: &CallerWorkspace,
        path: &HierarchyPath,
    ) -> Result<super::lifecycle::WorkspaceRuntime, ToolError> {
        match self
            .store
            .foreign_project_resolution(caller.provenance_key(), &project_of(path))
            .await
            .map_err(|error| {
                authority_error(
                    error,
                    Some(path.to_string()),
                    Some(caller.provenance_key().clone()),
                    None,
                )
            })? {
            ForeignProjectResolution::Exact(target) => {
                return Ok(target);
            }
            ForeignProjectResolution::Stale { target } => {
                return Err(create_failure(
                    "stale_workspace",
                    "foreign execution binding no longer matches the active caller incarnation",
                    true,
                    Some(path),
                    None,
                    None,
                    (Some(caller.provenance_key().clone()), target),
                ));
            }
            ForeignProjectResolution::Ambiguous => {
                return Err(create_failure(
                    "authorization_denied",
                    "project path has more than one foreign execution binding",
                    false,
                    Some(path),
                    None,
                    None,
                    (Some(caller.provenance_key().clone()), None),
                ));
            }
            ForeignProjectResolution::None => {}
        }
        let runtime = self
            .store
            .workspace_for_identity(caller.provenance_key(), caller.repository_directory())
            .await
            .map_err(|error| {
                authority_error(
                    error,
                    Some(path.to_string()),
                    Some(caller.provenance_key().clone()),
                    None,
                )
            })?
            .ok_or_else(|| {
                create_failure(
                    "stale_workspace",
                    "caller repository has no active workspace mapping",
                    true,
                    Some(path),
                    None,
                    None,
                    (Some(caller.provenance_key().clone()), None),
                )
            })?;
        let workspace_id = runtime.workspace_id();
        let connection = self.store.database.connect().map_err(tool_error)?;
        let mut rows = connection
            .sql_query(
                "SELECT 1 FROM coordination_entity_projection
                 WHERE workspace_id = ? AND canonical_path = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project_of(path).to_string()),
                ],
            )
            .await
            .map_err(tool_error)?;
        if rows.next().await.map_err(tool_error)?.is_none() {
            return Err(create_failure(
                "coordination_rejected",
                "canonical project path is not registered",
                false,
                Some(path),
                None,
                None,
                (Some(caller.provenance_key().clone()), None),
            ));
        }
        Ok(runtime)
    }

    async fn checkout_action(
        &self,
        action: ActionRecord,
        caller: &CallerWorkspace,
    ) -> Result<AssignmentView, ToolError> {
        let observation = caller.observation();
        let policy =
            load_accepted_policy(caller.worktree_root(), observation.head_commit().clone())
                .await
                .map_err(tool_error)?;
        let assignment_id = AssignmentId::generate();
        let placeholder = ContextDigest::parse(super::sha256::digest_hex(
            format!(
                "surgeist-agent:coordination:checkout-placeholder:v1:{}:{}",
                action.target_path, action.generation
            )
            .as_bytes(),
        ))
        .map_err(tool_error)?;
        let write_set = default_write_set()?;
        let checkout = self
            .store
            .register_and_checkout_git_assignment(GitCheckoutRequest {
                assignment_id: assignment_id.clone(),
                workspace_id: action.workspace_id.clone(),
                project_path: action.project_path.clone(),
                target_path: action.target_path.clone(),
                generation: action.generation,
                role: action.role,
                action: action.action.git_action(),
                context_digest: placeholder,
                planning_snapshot_id: action
                    .planning_snapshot_id
                    .clone()
                    .ok_or_else(|| invalid("action has no planning snapshot basis"))?,
                worktree_root: caller.worktree_root().to_path_buf(),
                check_policy_digest: policy.digest().clone(),
                authorized_write_set: write_set,
            })
            .await
            .map_err(tool_error)?;
        let compiled = compile_prompt(
            &self.store,
            &action.workspace_id,
            &action,
            checkout.basis(),
            &policy,
            None,
        )
        .await
        .map_err(tool_error)?;
        let mut prompt = compiled.envelope;
        let prompt_basis_digest = parse_context(&prompt.context_digest)?;
        let authority = self
            .store
            .freeze_assignment_authority(
                &action,
                &assignment_id,
                &prompt.repository_basis,
                &prompt_basis_digest,
            )
            .await
            .map_err(tool_error)?;
        let context_digest = assignment_authority_context_digest(&authority).map_err(tool_error)?;
        prompt.context_digest = context_digest.as_str().to_owned();
        prompt.return_contract.exact_context_digest = context_digest.as_str().to_owned();
        self.store
            .set_assignment_context_digest(&assignment_id, &context_digest)
            .await
            .map_err(tool_error)?;
        let snapshot_digest = action
            .planning_snapshot_digest
            .clone()
            .ok_or_else(|| invalid("action has no snapshot digest"))?;
        let frozen = FrozenAssignmentContext {
            assignment_id,
            context_digest,
            policy_blob_id: policy.blob_id().as_str().to_owned(),
            policy_digest: policy.digest().clone(),
            snapshot_digest,
            planning_context_digest: compiled.planning_context_digest,
            prompt_json: serde_json::to_string(&prompt).map_err(tool_error)?,
            repository_basis: prompt.repository_basis.clone(),
        };
        self.store
            .record_assignment_checkout(action.clone(), frozen, authority)
            .await
            .map_err(tool_error)?;
        let checked_out = self
            .store
            .next_action(&action.workspace_id, &action.target_path)
            .await
            .map_err(tool_error)?;
        self.store
            .assignment_view_for_action(&checked_out)
            .await
            .map_err(tool_error)
    }

    async fn submit(
        &self,
        request: CoordinatorSubmitRequest,
        caller: &CallerWorkspace,
    ) -> Result<OperationResult, ToolError> {
        let CoordinatorSubmitRequest {
            path,
            generation,
            context_digest,
            outcome,
            summary,
        } = request;
        let path = parse_path(&path)?;
        let workspace_id = self.resolve_workspace(caller, &path).await?;
        let _planning_transition = self.store.planning_transition_guard().await;
        let context = parse_context(&context_digest)?;
        let validated = validate_frozen_assignment(
            &self.store,
            &workspace_id,
            &path,
            None,
            generation,
            &context,
        )
        .await
        .map_err(|error| assignment_validation_error(error, &path))?;
        require_same_worktree(&validated.frozen, caller)?;
        let action = validated.action;
        self.store
            .require_action_mutation_allowed(&action)
            .await
            .map_err(tool_error)?;
        let decision = SubmissionMutationDecision::select(outcome, action.role, action.stage);
        let verification_observation = if decision.requires_verification() {
            self.store
                .require_terminal_verification_gate(&action, &validated.frozen)
                .await
                .map_err(tool_error)?
        } else {
            None
        };
        match decision {
            SubmissionMutationDecision::CompleteWorkerGit => {
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("assignment has no reservation"))?;
                self.store
                    .submit_git_assignment(assignment_id, verification_observation.as_ref())
                    .await
                    .map_err(tool_error)?;
            }
            SubmissionMutationDecision::CompleteGeneratedPlanning => {
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("assignment has no reservation"))?;
                self.store
                    .require_recorded_generated_operation(assignment_id)
                    .await
                    .map_err(tool_error)?;
            }
            SubmissionMutationDecision::CompletePublication => {
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("assignment has no reservation"))?;
                self.store
                    .require_recorded_publication_operation(assignment_id)
                    .await
                    .map_err(tool_error)?;
                self.store
                    .release_git_reservation(assignment_id, ReservationRelease::Completion)
                    .await
                    .map_err(tool_error)?;
            }
            SubmissionMutationDecision::CompleteAndRelease => {
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("assignment has no reservation"))?;
                self.store
                    .release_git_reservation(assignment_id, ReservationRelease::Completion)
                    .await
                    .map_err(tool_error)?;
            }
            SubmissionMutationDecision::ReturnAndRelease => {
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("assignment has no reservation"))?;
                self.store
                    .release_git_reservation(assignment_id, ReservationRelease::CheckIn)
                    .await
                    .map_err(tool_error)?;
            }
            SubmissionMutationDecision::Block
            | SubmissionMutationDecision::ReturnPlanningReview
            | SubmissionMutationDecision::Accept => {}
        }
        self.store
            .transition_assignment(
                &workspace_id,
                &path,
                generation,
                &context,
                decision.outcome(),
            )
            .await
            .map_err(tool_error)?;
        let cursor = self
            .store
            .workspace_cursor(&workspace_id)
            .await
            .map_err(tool_error)?;
        Ok(OperationResult {
            path: path.to_string(),
            operation: "coordinator_submit".into(),
            workspace_cursor: cursor,
            context_digest: Some(context.as_str().to_owned()),
            detail: summary.unwrap_or_else(|| format!("{:?}", decision.outcome())),
            publication_preparation: None,
        })
    }

    async fn generate(
        &self,
        request: CoordinatorGenerateRequest,
        caller: &CallerWorkspace,
    ) -> Result<GenerationResult, ToolError> {
        let decision = GenerationDecision::select(request.mode);
        let project = parse_project(&request.path)?;
        let workspace_id = self.resolve_workspace(caller, &project).await?;
        let (action, frozen) = self
            .store
            .current_action_for_role(&workspace_id, &project, CoordinationRole::Coordinator)
            .await
            .map_err(tool_error)?;
        require_same_worktree(&frozen, caller)?;
        let candidate = self
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .map_err(tool_error)?;
        let project_folder = caller.worktree_root().join(candidate.project_folder());
        let drift = candidate
            .preview_drift(Some(&project_folder))
            .map_err(tool_error)?;
        let mut changed_paths = drift
            .added()
            .iter()
            .chain(drift.removed())
            .chain(drift.changed())
            .chain(drift.unexpected())
            .map(|entry| entry.path().to_owned())
            .collect::<Vec<_>>();
        changed_paths.sort();
        let mut resulting_commit = None;
        match decision {
            GenerationDecision::Preview => {}
            GenerationDecision::Apply => {
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("generation assignment is not checked out"))?;
                let operation = self
                    .store
                    .prepare_generated_operation(assignment_id, &candidate)
                    .await
                    .map_err(tool_error)?;
                resulting_commit = Some(
                    self.store
                        .reconcile_generated_operation(operation.id())
                        .await
                        .map_err(tool_error)?
                        .commit()
                        .as_str()
                        .to_owned(),
                );
            }
        }
        Ok(GenerationResult {
            path: project.to_string(),
            mode: request.mode,
            snapshot_digest: candidate.snapshot_digest().as_str().to_owned(),
            candidate_digest: candidate.digest().as_str().to_owned(),
            clean: drift.is_clean(),
            changed_paths,
            resulting_commit,
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one closed typed publication boundary dispatches four non-overlapping operations"
    )]
    async fn publish(
        &self,
        request: CoordinatorPublishRequest,
        caller: &CallerWorkspace,
    ) -> Result<OperationResult, ToolError> {
        let decision = PublicationDecision::select(request.command);
        match decision {
            PublicationDecision::DocumentRevision {
                path,
                expected_generation,
            } => {
                let document_path = parse_path(&path)?;
                let workspace_id = self.resolve_workspace(caller, &document_path).await?;
                CoordinationCommandBoundary::new(self.store.clone())
                    .publish_revision_in_workspace(
                        &workspace_id,
                        PublishDocumentRevision::new(path, expected_generation),
                    )
                    .await
            }
            PublicationDecision::PlanningSnapshot { path, revisions } => {
                let path = parse_path(&path)?;
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                let revisions = revisions
                    .iter()
                    .map(|revision| RevisionPath::parse(revision).map_err(tool_error))
                    .collect::<Result<Vec<_>, _>>()?;
                let cursor = self
                    .store
                    .core_workspace_cursor(&workspace_id)
                    .await
                    .map_err(tool_error)?;
                let command = NormalizedCommand::PublishSnapshot(
                    NormalizedPublishSnapshot::new(
                        CommandId::generate(),
                        workspace_id.clone(),
                        cursor,
                        path.clone(),
                        revisions,
                    )
                    .map_err(tool_error)?,
                );
                let NormalizedCommand::PublishSnapshot(command) = command else {
                    return Err(invalid("planning snapshot command changed kind"));
                };
                self.store
                    .publish_planning_snapshot(command)
                    .await
                    .map_err(tool_error)?;
                let cursor = self
                    .store
                    .workspace_cursor(&workspace_id)
                    .await
                    .map_err(tool_error)?;
                Ok(operation_result(&path, "planning_snapshot", cursor))
            }
            PublicationDecision::PreparePush {
                path,
                target,
                snapshot_digest,
            }
            | PublicationDecision::PrepareFsck {
                path,
                target,
                snapshot_digest,
            } => {
                let project = parse_project(&path)?;
                let workspace_id = self.resolve_workspace(caller, &project).await?;
                let (action, frozen) = self
                    .store
                    .current_action_for_role(&workspace_id, &project, CoordinationRole::Coordinator)
                    .await
                    .map_err(tool_error)?;
                require_same_worktree(&frozen, caller)?;
                if action.stage != LifecycleStage::AuthorizedPublication
                    || action.action != StoredActionKind::Publish
                {
                    return Err(invalid(
                        "publication prepare requires the checked-out authorized-publication action",
                    ));
                }
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("publication assignment is not checked out"))?;
                let snapshot_digest = ContentDigest::parse(snapshot_digest).map_err(tool_error)?;
                if snapshot_digest.as_str() != frozen.snapshot_digest.as_str() {
                    return Err(invalid(
                        "publication snapshot digest does not match the frozen assignment",
                    ));
                }
                let prepared = self
                    .store
                    .prepare_publication_operation(
                        assignment_id,
                        &project,
                        snapshot_digest,
                        publication_target(target)?,
                    )
                    .await
                    .map_err(tool_error)?;
                Ok(OperationResult {
                    path: project.to_string(),
                    operation: "publication_prepare".into(),
                    workspace_cursor: self
                        .store
                        .workspace_cursor(&workspace_id)
                        .await
                        .map_err(tool_error)?,
                    context_digest: Some(frozen.context_digest.as_str().to_owned()),
                    detail: "publication operation prepared".into(),
                    publication_preparation: Some(PublicationPreparationView {
                        prepared_operation_digest: prepared.prepared_digest().as_str().to_owned(),
                        expected_head: prepared.expected_head().as_str().to_owned(),
                    }),
                })
            }
            PublicationDecision::AttestPush {
                path,
                target,
                snapshot_digest,
                expected_head,
                prepared_operation_digest,
                one_use_proof,
            }
            | PublicationDecision::AttestFsck {
                path,
                target,
                snapshot_digest,
                expected_head,
                prepared_operation_digest,
                one_use_proof,
            } => {
                let project = parse_project(&path)?;
                let workspace_id = self.resolve_workspace(caller, &project).await?;
                let (action, frozen) = self
                    .store
                    .current_action_for_role(&workspace_id, &project, CoordinationRole::Coordinator)
                    .await
                    .map_err(tool_error)?;
                require_same_worktree(&frozen, caller)?;
                if action.stage != LifecycleStage::AuthorizedPublication
                    || action.action != StoredActionKind::Publish
                {
                    return Err(invalid(
                        "publication attestation requires the checked-out authorized-publication action",
                    ));
                }
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("publication assignment is not checked out"))?;
                let target = publication_target(target)?;
                let snapshot_digest = ContentDigest::parse(snapshot_digest).map_err(tool_error)?;
                if snapshot_digest.as_str() != frozen.snapshot_digest.as_str() {
                    return Err(invalid(
                        "publication snapshot digest does not match the frozen assignment",
                    ));
                }
                let prepared = self
                    .store
                    .prepare_publication_operation(assignment_id, &project, snapshot_digest, target)
                    .await
                    .map_err(tool_error)?;
                if prepared.prepared_digest().as_str() != prepared_operation_digest {
                    return Err(invalid("prepared operation digest does not match"));
                }
                if prepared.expected_head().as_str() != expected_head {
                    return Err(invalid(
                        "expected HEAD does not match the prepared operation",
                    ));
                }
                let attestation = prepared.attest(one_use_proof).map_err(tool_error)?;
                self.store
                    .register_publication_attestation(prepared.operation_id(), &attestation)
                    .await
                    .map_err(tool_error)?;
                self.store
                    .execute_publication(prepared.operation_id(), Some(&attestation))
                    .await
                    .map_err(tool_error)?;
                Ok(OperationResult {
                    path: project.to_string(),
                    operation: "authorized_publication".into(),
                    workspace_cursor: self
                        .store
                        .workspace_cursor(&workspace_id)
                        .await
                        .map_err(tool_error)?,
                    context_digest: Some(frozen.context_digest.as_str().to_owned()),
                    detail: "publication recorded".into(),
                    publication_preparation: None,
                })
            }
        }
    }

    async fn correct(
        &self,
        request: AdminCorrectionRequest,
        caller: &CallerWorkspace,
    ) -> Result<OperationResult, ToolError> {
        let decision = CorrectionDecision::select(request.correction);
        match decision {
            CorrectionDecision::ReturnAssignment {
                path,
                generation,
                context_digest,
                reason,
            } => {
                let path = parse_path(&path)?;
                let context = parse_context(&context_digest)?;
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                let _planning_transition = self.store.planning_transition_guard().await;
                let validated = validate_frozen_assignment(
                    &self.store,
                    &workspace_id,
                    &path,
                    None,
                    generation,
                    &context,
                )
                .await
                .map_err(|error| assignment_validation_error(error, &path))?;
                require_same_worktree(&validated.frozen, caller)?;
                self.store
                    .require_action_mutation_allowed(&validated.action)
                    .await
                    .map_err(tool_error)?;
                if validated.action.stage == LifecycleStage::PlanningReview {
                    self.store
                        .return_planning_review_assignment_for_retry(
                            &workspace_id,
                            &path,
                            generation,
                            &context,
                        )
                        .await
                        .map_err(tool_error)?;
                    return Ok(OperationResult {
                        path: path.to_string(),
                        operation: "admin_correct".into(),
                        workspace_cursor: self
                            .store
                            .workspace_cursor(&workspace_id)
                            .await
                            .map_err(tool_error)?,
                        context_digest: Some(context.as_str().to_owned()),
                        detail: reason,
                        publication_preparation: None,
                    });
                }
                drop(_planning_transition);
                self.submit(
                    CoordinatorSubmitRequest {
                        path: path.to_string(),
                        generation,
                        context_digest: context.as_str().to_owned(),
                        outcome: SubmissionOutcome::Returned,
                        summary: Some(reason),
                    },
                    caller,
                )
                .await
            }
            CorrectionDecision::ReleaseReservation {
                path,
                generation,
                reason,
            } => {
                let path = parse_path(&path)?;
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                let (_, frozen) = self
                    .store
                    .current_action_any_role(&workspace_id, &path)
                    .await
                    .map_err(tool_error)?;
                let context = frozen.context_digest;
                let submit = CoordinatorSubmitRequest {
                    path: path.to_string(),
                    generation,
                    context_digest: context.as_str().to_owned(),
                    outcome: SubmissionOutcome::Returned,
                    summary: Some(reason),
                };
                self.submit(submit, caller).await
            }
            CorrectionDecision::ReopenAccepted {
                path,
                generation,
                context_digest,
                reason,
            } => {
                let path = parse_path(&path)?;
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                let context = parse_context(&context_digest)?;
                self.require_recovery_worktree(&workspace_id, &path, generation, &context, caller)
                    .await?;
                self.store
                    .reopen_accepted(&workspace_id, &path, generation, reason)
                    .await
                    .map_err(tool_error)?;
                let cursor = self
                    .store
                    .workspace_cursor(&workspace_id)
                    .await
                    .map_err(tool_error)?;
                Ok(operation_result(&path, "accepted_work_reopened", cursor))
            }
            CorrectionDecision::ResolveFinding {
                path,
                generation,
                context_digest,
                finding_id,
                reason,
            } => {
                let path = parse_path(&path)?;
                let workspace_id = self.resolve_workspace(caller, &path).await?;
                let context = parse_context(&context_digest)?;
                self.require_recovery_worktree(&workspace_id, &path, generation, &context, caller)
                    .await?;
                self.store
                    .resolve_finding(
                        &workspace_id,
                        &path,
                        generation,
                        &context,
                        finding_id,
                        reason,
                    )
                    .await
                    .map_err(tool_error)?;
                let cursor = self
                    .store
                    .workspace_cursor(&workspace_id)
                    .await
                    .map_err(tool_error)?;
                Ok(operation_result(&path, "finding_resolved", cursor))
            }
        }
    }

    async fn require_recovery_worktree(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context: &ContextDigest,
        caller: &CallerWorkspace,
    ) -> Result<(), ToolError> {
        let (_, frozen) = self
            .store
            .recovery_action_for_request(workspace_id, path, generation, context)
            .await
            .map_err(tool_error)?;
        require_same_worktree(&frozen, caller)
    }

    async fn purge(
        &self,
        request: AdminPurgeRequest,
        caller: &CallerWorkspace,
    ) -> Result<PurgePreview, ToolError> {
        let decision = PurgeDecision::select(&request.confirmation);
        let path = parse_project(&request.path)?;
        let runtime = self
            .store
            .workspace_for_repository(caller.repository_directory().as_str())
            .await
            .map_err(tool_error)?
            .ok_or_else(|| invalid("workspace does not exist"))?;
        let workspace_id = runtime.workspace_id();
        let incarnation = runtime.incarnation().to_owned();
        let cursor = self
            .store
            .workspace_cursor(workspace_id)
            .await
            .map_err(tool_error)?;
        let snapshot = self.store.snapshot().await.map_err(tool_error)?;
        let workspace = snapshot
            .workspaces()
            .iter()
            .find(|workspace| workspace.workspace_id() == workspace_id)
            .ok_or_else(|| invalid("workspace projection does not exist"))?;
        if !workspace
            .projects()
            .iter()
            .any(|project| project.path() == &path)
        {
            return Err(invalid("purge path is not a project in this workspace"));
        }
        let project_paths = workspace
            .projects()
            .iter()
            .map(|project| project.path().to_string())
            .collect::<Vec<_>>();
        let confirmation = format!(
            "purge:{}#{}@{}",
            runtime.workspace_key(),
            incarnation,
            cursor
        );
        match (decision, request.confirmation) {
            (PurgeDecision::Execute, Some(supplied)) => {
                if supplied != confirmation {
                    return Err(invalid("purge confirmation is stale or mismatched"));
                }
                self.store
                    .purge_workspace(workspace_id)
                    .await
                    .map_err(tool_error)?;
                Ok(PurgePreview {
                    workspace: runtime.workspace_key().to_owned(),
                    incarnation,
                    cursor,
                    project_paths,
                    confirmation,
                    purged: true,
                })
            }
            (PurgeDecision::Preview, None) => Ok(PurgePreview {
                workspace: runtime.workspace_key().to_owned(),
                incarnation,
                cursor,
                project_paths,
                confirmation,
                purged: false,
            }),
            (PurgeDecision::Execute, None) | (PurgeDecision::Preview, Some(_)) => {
                Err(invalid("purge decision changed after classification"))
            }
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for CoordinationService {
    fn get_info(&self) -> ServerInfo {
        let mut extensions = ExtensionCapabilities::new();
        extensions.insert(
            "io.modelcontextprotocol/ui".into(),
            rmcp::object!({ "mimeTypes": [WIDGET_MIME_TYPE] }),
        );
        ServerInfo::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_extensions_with(extensions)
                .build(),
        )
        .with_server_info(
            Implementation::new("surgeist-agent-coordination", env!("CARGO_PKG_VERSION"))
                .with_title("Surgeist Coordination Plane")
                .with_description("Local path-driven role coordination and verification"),
        )
        .with_instructions(SERVER_INSTRUCTIONS)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resource = Resource::new(WIDGET_URI, "surgeist-coordination-dashboard-launcher")
            .with_title("Surgeist coordination dashboard")
            .with_description("Launches the local coordination coordination dashboard")
            .with_mime_type(WIDGET_MIME_TYPE)
            .with_size(WIDGET_HTML.len().try_into().unwrap_or(u64::MAX))
            .with_meta(widget_meta());
        Ok(ListResourcesResult::with_all_items(vec![resource]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, ErrorData> {
        if request.uri != WIDGET_URI {
            return Err(ErrorData::resource_not_found(
                format!("resource '{}' was not found", request.uri),
                None,
            ));
        }
        let contents = ResourceContents::text(WIDGET_HTML, WIDGET_URI)
            .with_mime_type(WIDGET_MIME_TYPE)
            .with_meta(widget_meta());
        Ok(ReadResourceResult::new(vec![contents]))
    }
}

fn require_same_worktree(
    frozen: &FrozenAssignmentContext,
    caller: &CallerWorkspace,
) -> Result<(), ToolError> {
    require_repository_basis_worktree(&frozen.repository_basis, caller)
}

fn require_repository_basis_worktree(
    basis: &super::role::RepositoryBasisView,
    caller: &CallerWorkspace,
) -> Result<(), ToolError> {
    if basis.repository_root != caller.repository_directory().as_str() {
        return Err(invalid(
            "assignment repository does not match the caller repository",
        ));
    }
    if basis.worktree_root != caller.worktree_root().to_string_lossy() {
        return Err(invalid(
            "assignment is reserved to a different canonical worktree",
        ));
    }
    Ok(())
}

fn canonical_project_folder(worktree_root: &Path, authored: &str) -> Result<PathBuf, ToolError> {
    const MAX_PROJECT_FOLDER_BYTES: usize = 4_096;

    if authored.is_empty()
        || authored.len() > MAX_PROJECT_FOLDER_BYTES
        || authored.chars().any(char::is_control)
        || authored.contains('\\')
    {
        return Err(invalid("bootstrap project folder is invalid"));
    }
    let authored_path = Path::new(authored);
    if authored_path.is_absolute() {
        return Err(invalid(
            "bootstrap project folder must be a direct child of caller plans/",
        ));
    }
    let mut components = authored_path.components();
    let Some(std::path::Component::Normal(plans_component)) = components.next() else {
        return Err(invalid(
            "bootstrap project folder must be a direct child of caller plans/",
        ));
    };
    let Some(std::path::Component::Normal(folder_component)) = components.next() else {
        return Err(invalid(
            "bootstrap project folder must be a direct child of caller plans/",
        ));
    };
    if plans_component != "plans" || components.next().is_some() {
        return Err(invalid(
            "bootstrap project folder must be a direct child of caller plans/",
        ));
    }
    let folder = folder_component
        .to_str()
        .ok_or_else(|| invalid("bootstrap project folder is not UTF-8"))?;
    if authored != format!("plans/{folder}") {
        return Err(invalid(
            "bootstrap project folder must be lexically normalized",
        ));
    }

    let plans = worktree_root.join("plans");
    let plans_metadata = std::fs::symlink_metadata(&plans).map_err(import_io_error)?;
    if plans_metadata.file_type().is_symlink() || !plans_metadata.is_dir() {
        return Err(invalid("caller plans/ must be a real directory"));
    }
    let candidate = plans.join(folder_component);
    let metadata = std::fs::symlink_metadata(&candidate).map_err(import_io_error)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(invalid("bootstrap project folder must be a real directory"));
    }
    Ok(candidate)
}

pub(super) fn parse_path(value: &str) -> Result<HierarchyPath, ToolError> {
    if let Ok(revision) = RevisionPath::parse(value) {
        return Err(invalid(format!(
            "assignment and lifecycle paths omit document revisions: use '{}' with role tools; use '{}' only with document_read",
            revision.document(),
            revision
        )));
    }
    HierarchyPath::parse(value).map_err(invalid)
}

fn parse_project(value: &str) -> Result<HierarchyPath, ToolError> {
    let path = parse_path(value)?;
    if path.kind() != EntityKind::Project {
        return Err(invalid("a canonical project path is required"));
    }
    Ok(path)
}

fn parse_context(value: &str) -> Result<ContextDigest, ToolError> {
    ContextDigest::parse(value.to_owned()).map_err(invalid)
}

pub(super) fn parse_document_address(
    value: &str,
) -> Result<(HierarchyPath, Option<RevisionPath>), ToolError> {
    if value
        .rsplit('/')
        .next()
        .is_some_and(|part| part.starts_with('V'))
    {
        let revision = RevisionPath::parse(value).map_err(invalid)?;
        Ok((revision.document().clone(), Some(revision)))
    } else {
        Ok((parse_path(value)?, None))
    }
}

pub(super) fn document_view(
    read: &super::document::DocumentRead,
) -> Result<DocumentView, ToolError> {
    Ok(DocumentView {
        path: read.path().to_string(),
        revision_path: read.revision_path().map(ToString::to_string),
        title: read.title().as_str().to_owned(),
        generation: read.generation(),
        total_sections: u32::try_from(read.total_sections())
            .map_err(|_| invalid("document section count is too large"))?,
        sections: read
            .sections()
            .iter()
            .map(|section| DocumentSectionView {
                section_id: section.section_id().to_string(),
                parent_section_id: section.parent_section_id().map(ToString::to_string),
                number: section.display_number().cloned(),
                heading: section.heading().as_str().to_owned(),
                body: section.body().as_str().to_owned(),
                kind: section.kind().into(),
                archived: section.archived(),
            })
            .collect(),
        planning: None,
    })
}

fn publication_target(input: PublicationTargetInput) -> Result<PublicationTarget, ToolError> {
    match input {
        PublicationTargetInput::Push {
            remote,
            destination,
        } => PublicationTarget::push(RemoteName::new(remote).map_err(tool_error)?, destination)
            .map_err(tool_error),
        PublicationTargetInput::Fsck => Ok(PublicationTarget::Fsck),
    }
}

fn default_write_set() -> Result<AuthorizedWriteSet, ToolError> {
    [
        "src",
        "tests",
        ".surgeist",
        "plans",
        "assets",
        ".codex",
        ".codex-plugin",
        "Cargo.toml",
        "Cargo.lock",
        "README.md",
        "AGENTS.md",
        ".mcp.json",
    ]
    .into_iter()
    .map(|path| RepositoryRelativePath::normalize(path.to_owned()).map_err(invalid))
    .collect::<Result<Vec<_>, _>>()
    .and_then(|paths| AuthorizedWriteSet::new(paths).map_err(invalid))
}

fn operation_result(path: &HierarchyPath, operation: &str, cursor: u64) -> OperationResult {
    OperationResult {
        path: path.to_string(),
        operation: operation.to_owned(),
        workspace_cursor: cursor,
        context_digest: None,
        detail: "accepted".into(),
        publication_preparation: None,
    }
}

fn create_failure(
    code: &'static str,
    error: impl ToString,
    retryable: bool,
    path: Option<&HierarchyPath>,
    expected_generation: Option<u64>,
    observed_generation: Option<u64>,
    workspace_provenance: (
        Option<WorkspaceProvenanceKey>,
        Option<WorkspaceProvenanceKey>,
    ),
) -> ToolError {
    let (actor_workspace, target_workspace) = workspace_provenance;
    ToolError::Authority(Box::new(AuthorityToolFailure {
        failure: ToolFailure {
            code,
            message: error.to_string(),
            retryable,
            path: path.map(ToString::to_string),
            expected_generation,
            observed_generation,
        },
        actor_workspace,
        target_workspace,
    }))
}

fn create_invalid(
    error: impl ToString,
    path: Option<&HierarchyPath>,
    actor_workspace: Option<WorkspaceProvenanceKey>,
    target_workspace: Option<WorkspaceProvenanceKey>,
) -> ToolError {
    create_failure(
        "invalid_input",
        error,
        false,
        path,
        None,
        None,
        (actor_workspace, target_workspace),
    )
}

fn create_caller_workspace_error(
    error: CallerWorkspaceError,
    path: Option<&HierarchyPath>,
) -> ToolError {
    let class = error.failure_class();
    create_failure(
        class.code(),
        error,
        class.retryable(),
        path,
        None,
        None,
        (None, None),
    )
}

fn start_lifecycle_error(
    error: LifecycleError,
    path: &HierarchyPath,
    target_workspace: WorkspaceProvenanceKey,
) -> ToolError {
    match error {
        error @ LifecycleError::ExecutionWorkspaceUnavailable(_) => create_failure(
            "stale_workspace",
            error,
            true,
            Some(path),
            None,
            None,
            (None, Some(target_workspace)),
        ),
        LifecycleError::ExecutionWorkspaceChanged { requested, active } => create_failure(
            "coordination_rejected",
            "project lifecycle is already bound to a different execution workspace",
            false,
            Some(path),
            None,
            None,
            (active.then_some(requested), Some(target_workspace)),
        ),
        LifecycleError::ExecutionWorkspaceStale(provenance) => create_failure(
            "stale_workspace",
            "execution workspace no longer matches the frozen project binding",
            true,
            Some(path),
            None,
            None,
            (Some(provenance), Some(target_workspace)),
        ),
        error @ (LifecycleError::Backend(_)
        | LifecycleError::Store(CoordinationStoreError::Backend(_))) => create_failure(
            "backend_error",
            error,
            true,
            Some(path),
            None,
            None,
            (None, Some(target_workspace)),
        ),
        error @ (LifecycleError::Corrupt(_)
        | LifecycleError::Serialize(_)
        | LifecycleError::Model(_)
        | LifecycleError::Store(
            CoordinationStoreError::Serialize(_)
            | CoordinationStoreError::Model(_)
            | CoordinationStoreError::CorruptLedger { .. }
            | CoordinationStoreError::CorruptPlanningData(_)
            | CoordinationStoreError::ProjectionMismatch { .. },
        )) => create_failure(
            "corrupt_ledger",
            error,
            false,
            Some(path),
            None,
            None,
            (None, Some(target_workspace)),
        ),
        error => create_failure(
            "coordination_rejected",
            error,
            false,
            Some(path),
            None,
            None,
            (None, Some(target_workspace)),
        ),
    }
}

fn create_lifecycle_error(
    error: LifecycleError,
    path: Option<&HierarchyPath>,
    actor_workspace: Option<WorkspaceProvenanceKey>,
    target_workspace: Option<WorkspaceProvenanceKey>,
) -> ToolError {
    match error {
        LifecycleError::StaleGeneration { expected, observed } => create_failure(
            "stale_generation",
            format!("target workspace cursor is stale: expected {expected}, observed {observed}"),
            true,
            path,
            Some(expected),
            Some(observed),
            (actor_workspace, target_workspace),
        ),
        LifecycleError::AuthorizationDenied(reason)
            if path.is_some_and(|parent| {
                reason == format!("authorized scope '{parent}' is not active")
            }) =>
        {
            create_failure(
                "coordination_rejected",
                reason,
                false,
                path,
                None,
                None,
                (actor_workspace, target_workspace),
            )
        }
        LifecycleError::Store(error) => {
            create_store_error(error, path, actor_workspace, target_workspace)
        }
        error @ (LifecycleError::Backend(_)
        | LifecycleError::Git(_)
        | LifecycleError::Prompt(_)) => create_failure(
            "backend_error",
            error,
            true,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error @ (LifecycleError::Corrupt(_)
        | LifecycleError::Serialize(_)
        | LifecycleError::Model(_)) => create_failure(
            "corrupt_ledger",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error => create_failure(
            "authorization_denied",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
    }
}

fn create_store_error(
    error: CoordinationStoreError,
    path: Option<&HierarchyPath>,
    actor_workspace: Option<WorkspaceProvenanceKey>,
    target_workspace: Option<WorkspaceProvenanceKey>,
) -> ToolError {
    match error {
        error @ CoordinationStoreError::CreateWorkspaceMissing { .. } => create_failure(
            "stale_workspace",
            error,
            true,
            path,
            None,
            None,
            (actor_workspace, None),
        ),
        error @ CoordinationStoreError::CreateCursorMismatch { expected, actual } => {
            create_failure(
                "stale_generation",
                error,
                true,
                path,
                Some(expected.get()),
                Some(actual.get()),
                (actor_workspace, target_workspace),
            )
        }
        CoordinationStoreError::CreateCodeExhausted { parent, cursor } => create_failure(
            "code_exhausted",
            parent.as_ref().map_or_else(
                || "project code space for the workspace is exhausted".to_owned(),
                |parent| format!("child code space for '{parent}' is exhausted"),
            ),
            false,
            parent.as_ref().or(path),
            Some(cursor.get()),
            Some(cursor.get()),
            (actor_workspace, target_workspace),
        ),
        error @ CoordinationStoreError::CreateAuthorizationDenied => create_failure(
            "authorization_denied",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error @ CoordinationStoreError::CreateTargetWorkspaceStale { .. } => create_failure(
            "stale_workspace",
            error,
            true,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error @ CoordinationStoreError::Model(
            super::domain::ModelError::WorkspaceCursorExhausted,
        ) => create_failure(
            "cursor_exhausted",
            error,
            false,
            path,
            Some(WorkspaceAllocationCursor::MAX),
            Some(WorkspaceAllocationCursor::MAX),
            (actor_workspace, target_workspace),
        ),
        error @ CoordinationStoreError::StaleWorkspace {
            expected, actual, ..
        } => create_failure(
            "stale_workspace",
            error,
            true,
            path,
            Some(expected),
            Some(actual),
            (actor_workspace, target_workspace),
        ),
        error @ CoordinationStoreError::UnknownEntity(_) => create_failure(
            "coordination_rejected",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error @ CoordinationStoreError::Backend(_) => create_failure(
            "backend_error",
            error,
            true,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error @ (CoordinationStoreError::Serialize(_)
        | CoordinationStoreError::Model(_)
        | CoordinationStoreError::CorruptLedger { .. }
        | CoordinationStoreError::CorruptPlanningData(_)
        | CoordinationStoreError::ProjectionMismatch { .. }) => create_failure(
            "corrupt_ledger",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error => create_failure(
            "coordination_rejected",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "owned adapter supports direct map_err use for heterogeneous errors"
)]
pub(super) fn tool_error(error: impl ToString) -> ToolError {
    ToolError::Domain(ToolFailure {
        code: "coordination_rejected",
        message: error.to_string(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn assignment_validation_error(error: VerificationError, path: &HierarchyPath) -> ToolError {
    match error {
        VerificationError::Lifecycle(
            error @ LifecycleError::StaleGeneration { expected, observed },
        ) => create_failure(
            "stale_generation",
            error,
            true,
            Some(path),
            Some(expected),
            Some(observed),
            (None, None),
        ),
        error => tool_error(error),
    }
}

pub(super) fn caller_workspace_error(error: CallerWorkspaceError) -> ToolError {
    let class = error.failure_class();
    ToolError::Domain(ToolFailure {
        code: class.code(),
        message: error.to_string(),
        retryable: class.retryable(),
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

pub(super) fn authority_error(
    error: LifecycleError,
    path: Option<String>,
    actor_workspace: Option<WorkspaceProvenanceKey>,
    target_workspace: Option<WorkspaceProvenanceKey>,
) -> ToolError {
    let (code, retryable) = match &error {
        LifecycleError::Backend(_) | LifecycleError::Store(CoordinationStoreError::Backend(_)) => {
            ("backend_error", true)
        }
        LifecycleError::Corrupt(_)
        | LifecycleError::Serialize(_)
        | LifecycleError::Model(_)
        | LifecycleError::Store(
            CoordinationStoreError::Serialize(_)
            | CoordinationStoreError::Model(_)
            | CoordinationStoreError::CorruptLedger { .. }
            | CoordinationStoreError::CorruptPlanningData(_)
            | CoordinationStoreError::ProjectionMismatch { .. },
        ) => ("corrupt_ledger", false),
        _ => ("authorization_denied", false),
    };
    ToolError::Authority(Box::new(AuthorityToolFailure {
        failure: ToolFailure {
            code,
            message: error.to_string(),
            retryable,
            path,
            expected_generation: None,
            observed_generation: None,
        },
        actor_workspace,
        target_workspace,
    }))
}

pub(super) fn lifecycle_error(error: LifecycleError) -> ToolError {
    if matches!(
        &error,
        LifecycleError::AuthorizationDenied(_)
            | LifecycleError::Backend(_)
            | LifecycleError::Corrupt(_)
            | LifecycleError::Serialize(_)
            | LifecycleError::Model(_)
            | LifecycleError::Store(
                CoordinationStoreError::Backend(_)
                    | CoordinationStoreError::Serialize(_)
                    | CoordinationStoreError::Model(_)
                    | CoordinationStoreError::CorruptLedger { .. }
                    | CoordinationStoreError::CorruptPlanningData(_)
                    | CoordinationStoreError::ProjectionMismatch { .. }
            )
    ) {
        authority_error(error, None, None, None)
    } else {
        tool_error(error)
    }
}

pub(super) fn dependency_edit_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        LifecycleError::StaleGeneration { expected, observed } => create_failure(
            "stale_generation",
            format!("assignment generation is stale: requested {observed}, current {expected}"),
            true,
            Some(path),
            Some(observed),
            Some(expected),
            (None, None),
        ),
        LifecycleError::Store(error) => create_store_error(error, Some(path), None, None),
        error @ LifecycleError::Backend(_) => create_failure(
            "backend_error",
            error,
            true,
            Some(path),
            None,
            None,
            (None, None),
        ),
        error @ (LifecycleError::Corrupt(_)
        | LifecycleError::Serialize(_)
        | LifecycleError::Model(_)) => create_failure(
            "corrupt_ledger",
            error,
            false,
            Some(path),
            None,
            None,
            (None, None),
        ),
        error => create_failure(
            "coordination_rejected",
            error,
            false,
            Some(path),
            None,
            None,
            (None, None),
        ),
    }
}

pub(super) fn store_error(error: CoordinationStoreError) -> ToolError {
    match error {
        error @ CoordinationStoreError::Backend(_) => ToolError::Domain(ToolFailure {
            code: "backend_error",
            message: error.to_string(),
            retryable: true,
            path: None,
            expected_generation: None,
            observed_generation: None,
        }),
        error @ (CoordinationStoreError::Serialize(_)
        | CoordinationStoreError::Model(_)
        | CoordinationStoreError::CorruptLedger { .. }
        | CoordinationStoreError::CorruptPlanningData(_)
        | CoordinationStoreError::ProjectionMismatch { .. }) => ToolError::Domain(ToolFailure {
            code: "corrupt_ledger",
            message: error.to_string(),
            retryable: false,
            path: None,
            expected_generation: None,
            observed_generation: None,
        }),
        error => tool_error(error),
    }
}

pub(super) fn command_error(error: CoordinationStoreError) -> ToolError {
    if let CoordinationStoreError::Document(super::document::DocumentError::GenerationMismatch {
        expected,
        actual,
    }) = &error
    {
        return ToolError::Domain(ToolFailure {
            code: "stale_generation",
            message: error.to_string(),
            retryable: true,
            path: None,
            expected_generation: Some(*expected),
            observed_generation: Some(*actual),
        });
    }
    store_error(error)
}

fn import_packet_error(error: BootstrapError) -> ToolError {
    match error {
        BootstrapError::Read { .. } => backend_tool_error(error),
        error => invalid(error),
    }
}

fn import_store_error(error: CoordinationStoreError) -> ToolError {
    match error {
        error @ CoordinationStoreError::ImportWorkspaceMissing { .. } => {
            ToolError::Domain(ToolFailure {
                code: "stale_workspace",
                message: error.to_string(),
                retryable: true,
                path: None,
                expected_generation: None,
                observed_generation: None,
            })
        }
        error @ CoordinationStoreError::ImportCursorMismatch {
            expected, actual, ..
        } => ToolError::Domain(ToolFailure {
            code: "stale_generation",
            message: error.to_string(),
            retryable: true,
            path: None,
            expected_generation: Some(expected.get()),
            observed_generation: Some(actual.get()),
        }),
        error @ CoordinationStoreError::StaleWorkspace {
            expected, actual, ..
        } => ToolError::Domain(ToolFailure {
            code: "stale_workspace",
            message: error.to_string(),
            retryable: true,
            path: None,
            expected_generation: Some(expected),
            observed_generation: Some(actual),
        }),
        error @ CoordinationStoreError::Model(
            super::domain::ModelError::WorkspaceCursorExhausted,
        ) => ToolError::Domain(ToolFailure {
            code: "cursor_exhausted",
            message: error.to_string(),
            retryable: false,
            path: None,
            expected_generation: Some(WorkspaceAllocationCursor::MAX),
            observed_generation: Some(WorkspaceAllocationCursor::MAX),
        }),
        CoordinationStoreError::Bootstrap(error) => invalid(error),
        error @ (CoordinationStoreError::Document(_)
        | CoordinationStoreError::SnapshotOutsideScope(_)
        | CoordinationStoreError::DuplicateSnapshotEntity(_)
        | CoordinationStoreError::ProjectSnapshotRequired(_)
        | CoordinationStoreError::MissingSnapshotRevision(_)
        | CoordinationStoreError::SnapshotDigestMismatch { .. }
        | CoordinationStoreError::RevisionDigestMismatch { .. }) => invalid(error),
        error @ (CoordinationStoreError::DuplicateEntityPath(_)
        | CoordinationStoreError::ImportCollision(_)) => tool_error(error),
        error => store_error(error),
    }
}

fn import_io_error(error: std::io::Error) -> ToolError {
    backend_tool_error(error)
}

fn backend_tool_error(error: impl ToString) -> ToolError {
    ToolError::Domain(ToolFailure {
        code: "backend_error",
        message: error.to_string(),
        retryable: true,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "owned adapter accepts both literals and constructed validation errors"
)]
pub(super) fn invalid(error: impl ToString) -> ToolError {
    ToolError::Domain(ToolFailure {
        code: "invalid_input",
        message: error.to_string(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

impl CompactRead for DashboardOpenResult {
    fn compact(&self) -> String {
        format!(
            "[Open coordination dashboard]({})\nlocal_only={} project={}\n",
            self.dashboard.dashboard_url,
            self.dashboard.local_only,
            self.project_path.as_deref().unwrap_or("-")
        )
    }
}

#[cfg(test)]
fn p04_c02_t05_stateful_decision_mappings() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut mappings = CorrectionDecision::CATALOG_MAPPINGS
        .iter()
        .chain(CreateBoundaryDecision::CATALOG_MAPPINGS)
        .chain(GenerationDecision::CATALOG_MAPPINGS)
        .chain(NextCheckoutDecision::CATALOG_MAPPINGS)
        .chain(NextReservationDecision::CATALOG_MAPPINGS)
        .chain(PublicationDecision::CATALOG_MAPPINGS)
        .chain(PurgeDecision::CATALOG_MAPPINGS)
        .chain(StartBoundaryDecision::CATALOG_MAPPINGS)
        .chain(SubmissionMutationDecision::CATALOG_MAPPINGS)
        .copied()
        .collect::<Vec<_>>();
    mappings.extend(super::command_boundary::p04_c02_t05_stateful_decision_mappings());
    mappings.extend(super::git_operation::p04_c02_t05_stateful_decision_mappings());
    mappings.extend(super::git_publication::p04_c02_t05_stateful_decision_mappings());
    mappings.extend(super::lifecycle::p04_c02_t05_stateful_decision_mappings());
    mappings.extend(super::verification::p04_c02_t05_stateful_decision_mappings());
    mappings.sort_unstable();
    mappings
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        net::{IpAddr, Ipv4Addr, SocketAddr},
        process::Command,
        sync::Arc,
    };

    use super::*;

    fn validate_stateful_source_catalog_exact(
        source_mappings: &[crate::coordination::StatefulDecisionCatalogMapping],
        catalog: &serde_json::Value,
    ) -> Result<(), String> {
        let mut source_counts = BTreeMap::new();
        for mapping in source_mappings {
            *source_counts.entry(*mapping).or_insert(0_usize) += 1;
        }
        let catalog_mappings = catalog["decisions"]
            .as_array()
            .expect("stateful decision rows")
            .iter()
            .map(|row| {
                (
                    row["boundary"].as_str().expect("decision boundary"),
                    row["decision"].as_str().expect("decision name"),
                    row["operation_id"].as_str().expect("operation ID"),
                )
            })
            .collect::<Vec<_>>();
        let mut catalog_counts = BTreeMap::new();
        for mapping in catalog_mappings {
            *catalog_counts.entry(mapping).or_insert(0_usize) += 1;
        }
        let mut source_only = Vec::new();
        for (mapping, source_count) in &source_counts {
            let catalog_count = catalog_counts.get(mapping).copied().unwrap_or(0);
            if *source_count > catalog_count {
                let (boundary, decision, operation) = *mapping;
                source_only.push(format!(
                    "{boundary}.{decision} -> {operation} x{}",
                    *source_count - catalog_count
                ));
            }
        }
        let mut catalog_only = Vec::new();
        for (mapping, catalog_count) in &catalog_counts {
            let source_count = source_counts.get(mapping).copied().unwrap_or(0);
            if *catalog_count > source_count {
                let (boundary, decision, operation) = *mapping;
                catalog_only.push(format!(
                    "{boundary}.{decision} -> {operation} x{}",
                    *catalog_count - source_count
                ));
            }
        }
        if source_only.is_empty() && catalog_only.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "stateful decision inventory drift; source-only: {source_only:?}; \
                 catalog-only: {catalog_only:?}"
            ))
        }
    }

    #[test]
    fn p04_c02_t05_source_decisions_have_exhaustive_catalog_mappings() {
        let mappings = p04_c02_t05_stateful_decision_mappings();
        let catalog: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/conformance/catalog/stateful-decisions.json"
        ))
        .expect("stateful decision catalog JSON");
        validate_stateful_source_catalog_exact(&mappings, &catalog)
            .expect("private source variants and independent catalog rows must be exact");
    }

    #[test]
    fn p04_c02_t05_generated_source_inventory_is_unique_stable_and_exact() {
        let first = p04_c02_t05_stateful_decision_mappings();
        let second = p04_c02_t05_stateful_decision_mappings();
        assert_eq!(first, second, "generated source order must be stable");
        assert_eq!(
            first.len(),
            70,
            "the frozen T05 source inventory has 70 rows"
        );
        assert!(
            first.windows(2).all(|pair| pair[0] < pair[1]),
            "generated source inventory must be sorted and unique"
        );
    }

    #[test]
    fn p04_c02_t05_independent_catalog_corruption_fails_both_directions() {
        let source = p04_c02_t05_stateful_decision_mappings();
        let catalog: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/conformance/catalog/stateful-decisions.json"
        ))
        .expect("stateful decision catalog JSON");

        let mut omitted = catalog.clone();
        omitted["decisions"]
            .as_array_mut()
            .expect("stateful decision rows")
            .remove(0);
        let omission = validate_stateful_source_catalog_exact(&source, &omitted)
            .expect_err("catalog omission must expose a source-only row");
        assert!(omission.contains("source-only: [\""));
        assert!(omission.contains("catalog-only: []"));

        let mut added = catalog.clone();
        added["decisions"]
            .as_array_mut()
            .expect("stateful decision rows")
            .push(serde_json::json!({
                "boundary": "test_only",
                "decision": "catalog_addition",
                "operation_id": "coordinator_status"
            }));
        let addition = validate_stateful_source_catalog_exact(&source, &added)
            .expect_err("catalog addition must expose a catalog-only row");
        assert!(addition.contains("source-only: []"));
        assert!(addition.contains("catalog-only: [\""));

        let mut corrupted = catalog;
        corrupted["decisions"][0]["operation_id"] =
            serde_json::Value::String("coordinator_status".to_owned());
        let corruption = validate_stateful_source_catalog_exact(&source, &corrupted)
            .expect_err("catalog corruption must expose both directional differences");
        assert!(corruption.contains("source-only: [\""));
        assert!(corruption.contains("catalog-only: [\""));
    }

    #[test]
    fn p04_c02_t05_selected_decisions_own_every_mutation_dispatch() {
        let mcp_source = include_str!("mcp.rs");
        let command_boundary_source = include_str!("command_boundary.rs");
        let mut failures = Vec::new();
        for (source, discarded) in [
            (mcp_source, ["let _", "decision ="].concat()),
            (
                command_boundary_source,
                ["let _document_", "decisions ="].concat(),
            ),
            (
                command_boundary_source,
                ["let _dependency_", "decisions ="].concat(),
            ),
        ] {
            if source.contains(&discarded) {
                failures.push(format!("discarded decision remains: {discarded}"));
            }
        }
        for (source, raw_dispatch) in [
            (mcp_source, ["match request.", "command"].concat()),
            (mcp_source, ["match request.", "correction"].concat()),
            (mcp_source, ["if request.", "outcome"].concat()),
            (
                command_boundary_source,
                [
                    "match operation {\n                ",
                    "DependencyEditInput::",
                ]
                .concat(),
            ),
        ] {
            if source.contains(&raw_dispatch) {
                failures.push(format!("raw request still drives mutation: {raw_dispatch}"));
            }
        }
        if !mcp_source.contains(&["enum Submission", "MutationDecision"].concat()) {
            failures.push("submission mutation has no closed decision".to_owned());
        }
        assert!(
            failures.is_empty(),
            "stateful dispatch ownership violations:\n{}",
            failures.join("\n")
        );
    }

    #[tokio::test]
    async fn p04_c02_t05_start_decisions_preserve_wire_result_and_execution_binding() {
        for explicit in [false, true] {
            let owner_repository = SubmitRepository::new();
            owner_repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
            owner_repository.commit_all("owner workspace");
            let service = p04_c01_t03_service().await;
            let owner = caller_workspace(&owner_repository.canonical_path()).await;
            let owner_workspace = service
                .create_test_project(&owner)
                .await
                .expect("owner project");

            let execution_repository = explicit.then(|| {
                let repository = SubmitRepository::new();
                repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
                repository.commit_all("execution workspace");
                repository
            });
            let execution = match execution_repository.as_ref() {
                Some(repository) => {
                    let caller = caller_workspace(&repository.canonical_path()).await;
                    service
                        .create_test_project(&caller)
                        .await
                        .expect("explicit execution workspace");
                    caller
                }
                None => owner.clone(),
            };

            if explicit {
                let events_before = service.store.event_count().await.expect("events before");
                let rejected = match service
                    .coordinator_start(
                        Parameters(CoordinatorStartRequest {
                            path: "P01".into(),
                            execution_workspace: Some("not-a-provenance-key".into()),
                        }),
                        caller_metadata(&owner_repository.canonical_path()),
                    )
                    .await
                {
                    Ok(_) => panic!("malformed explicit execution workspace was accepted"),
                    Err(error) => error,
                };
                let failure = p04_c01_t06_failure_json(rejected);
                assert_eq!(failure["code"], "invalid_input");
                assert_eq!(failure["retryable"], false);
                assert_eq!(
                    service.store.event_count().await.expect("events after"),
                    events_before,
                    "rejected explicit selection mutated lifecycle state"
                );
            }

            let result = service
                .coordinator_start(
                    Parameters(CoordinatorStartRequest {
                        path: "P01".into(),
                        execution_workspace: explicit
                            .then(|| execution.provenance_key().as_str().to_owned()),
                    }),
                    caller_metadata(&owner_repository.canonical_path()),
                )
                .await
                .expect("selected execution workspace starts project")
                .0;
            assert_eq!(result.path, "P01");
            assert_eq!(result.operation, "coordinator_start");
            assert_eq!(result.workspace_cursor, 1);
            assert_eq!(result.detail, "accepted");

            let connection = service.store.database.connect().expect("connection");
            let mut rows = connection
                .sql_query(
                    "SELECT project_repository.execution_provenance_key
                     FROM coordination_entity_projection entity
                     JOIN coordination_project_repository_projection project_repository
                       ON project_repository.project_entity_id = entity.entity_id
                     WHERE entity.workspace_id = ? AND entity.canonical_path = 'P01'",
                    vec![Value::Text(owner_workspace.to_string())],
                )
                .await
                .expect("execution binding query");
            assert_eq!(
                rows.next()
                    .await
                    .expect("execution binding row")
                    .expect("execution binding")
                    .get::<String>(0)
                    .expect("execution provenance"),
                execution.provenance_key().as_str()
            );
            assert!(rows.next().await.expect("one execution binding").is_none());
        }
    }

    use crate::coordination::dashboard::DashboardServer;
    use crate::coordination::document::NormalizedRecordFinding;
    use crate::coordination::domain::{
        Body, CanonicalRepositoryRoot, FindingSeverity, ModelError, SectionId,
        WorkspaceAllocationCursor,
    };
    use crate::coordination::git_store::GitStoreError;
    use crate::coordination::lifecycle::StoredActionKind;
    use crate::coordination::role::{
        CoordinatorCreateKind, DocumentEditInput, LifecycleStageInput, ReadFormat, RoleInput,
        SectionKindInput,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        sync::Barrier,
    };

    #[test]
    fn role_path_rejects_document_revision_with_actionable_guidance() {
        let error = parse_path("P02/I02/S01/C01/V01").expect_err("revision is not an action path");

        assert_eq!(
            error.into_failure().message,
            "assignment and lifecycle paths omit document revisions: use \
             'P02/I02/S01/C01' with role tools; use 'P02/I02/S01/C01/V01' only with \
             document_read"
        );
    }

    fn caller_metadata(worktree_root: &Path) -> CallerMetadata {
        CallerMetadata::for_worktree(worktree_root)
    }

    fn role_metadata_without_workspace() -> CallerMetadata {
        CallerMetadata::without_turn_metadata()
    }

    async fn caller_workspace(worktree_root: &Path) -> CallerWorkspace {
        CallerWorkspace::resolve(&caller_metadata(worktree_root))
            .await
            .expect("caller workspace")
    }

    async fn p04_c01_t03_service() -> CoordinationService {
        CoordinationService::open_memory(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        })
        .await
        .expect("coordination service")
    }

    #[tokio::test]
    async fn p04_c01_t06_router_inventory_exposes_only_the_canonical_creation_tool() {
        let service = p04_c01_t03_service().await;
        let expected = BTreeSet::from([
            "admin_correct",
            "admin_import",
            "admin_purge",
            "commit_validate",
            "coordinator_create",
            "coordinator_edit",
            "coordinator_generate",
            "coordinator_next",
            "coordinator_prompt",
            "coordinator_publish",
            "coordinator_start",
            "coordinator_status",
            "coordinator_submit",
            "coordinator_verify",
            "dashboard_open",
            "document_read",
            "document_search",
            "git_evidence",
            "reviewer_prompt",
            "reviewer_verify",
            "tool_help",
            "worker_prompt",
            "worker_verify",
        ]);

        assert_eq!(
            service
                .routed_tool_names()
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            expected
        );
        assert_eq!(
            CoordinationService::declared_tool_names()
                .into_iter()
                .collect::<BTreeSet<_>>(),
            expected
        );
    }

    #[test]
    fn p04_c01_t06_source_has_no_legacy_creation_models_or_lint_masks() {
        let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let output = Command::new("git")
            .current_dir(repository_root)
            .args([
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                "src/coordination",
            ])
            .output()
            .expect("coordination source inventory");
        assert!(
            output.status.success(),
            "coordination source inventory failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let sources = String::from_utf8(output.stdout)
            .expect("UTF-8 coordination source inventory")
            .split_terminator('\0')
            .filter(|path| path.ends_with(".rs"))
            .map(|path| {
                fs::read_to_string(repository_root.join(path))
                    .unwrap_or_else(|error| panic!("read {path}: {error}"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let tokens = sources
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .collect::<BTreeSet<_>>();
        let mut failures = Vec::new();
        for removed in [
            ["Authored", "Create", "Workspace"].concat(),
            ["Authored", "Register", "Project"].concat(),
            ["Normalized", "Create", "Workspace"].concat(),
            ["Normalized", "Register", "Project"].concat(),
            ["Normalized", "Create", "Entity"].concat(),
            ["Create", "Workspace"].concat(),
            ["Register", "Project"].concat(),
            ["Create", "Entity"].concat(),
            ["seed", "test", "workspace"].join("_"),
            ["bind", "test", "project", "repository"].join("_"),
        ] {
            if tokens.contains(removed.as_str()) {
                failures.push(format!(
                    "removed creation model or escape {removed} remains"
                ));
            }
        }

        let coordination_module = include_str!("mod.rs");
        let stale_lint = ["unfulfilled", "lint", "expectations"].join("_");
        if coordination_module.contains(&stale_lint) {
            failures.push("module-level lint mask remains".to_owned());
        }
        let lifecycle = include_str!("lifecycle.rs");
        let stale_expectation = ["dead", "code"].join("_");
        if lifecycle.contains(&stale_expectation) {
            failures.push("stale lifecycle lint expectation remains".to_owned());
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn p04_c01_t06_checked_consumers_match_the_exact_no_alias_contract() {
        let expected = [
            "coordinator_start",
            "coordinator_next",
            "coordinator_prompt",
            "coordinator_create",
            "coordinator_edit",
            "coordinator_publish",
            "coordinator_verify",
            "coordinator_submit",
            "coordinator_status",
            "coordinator_generate",
            "worker_prompt",
            "worker_verify",
            "reviewer_prompt",
            "reviewer_verify",
            "document_read",
            "document_search",
            "git_evidence",
            "commit_validate",
            "dashboard_open",
            "tool_help",
            "admin_correct",
            "admin_import",
            "admin_purge",
        ];
        let reference = include_str!("../../docs/mcp-reference.md");
        let documented = reference
            .lines()
            .filter_map(|line| {
                line.strip_prefix("| `")
                    .and_then(|line| line.split_once("` |"))
                    .map(|(tool, _)| tool)
            })
            .collect::<Vec<_>>();
        let mut failures = Vec::new();
        if documented != expected {
            failures.push(format!(
                "documented tools differ: expected {expected:?}, observed {documented:?}"
            ));
        }

        let conformance = include_str!("../../docs/conformance.md");
        let expected_inventory = format!(
            "The fast tier independently fixes the {}-tool and one-resource inventory,",
            expected.len()
        );
        let observed_inventories = conformance
            .lines()
            .filter(|line| line.contains("-tool and one-resource inventory"))
            .collect::<Vec<_>>();
        if observed_inventories != [expected_inventory.as_str()] {
            failures.push(format!(
                "conformance inventory differs: expected {expected_inventory:?}, \
                 observed {observed_inventories:?}"
            ));
        }

        let coordination_skill = include_str!("../../skills/coordination/SKILL.md");
        if !coordination_skill.contains("coordinator_create") {
            failures.push("coordination skill omits coordinator_create".to_owned());
        }
        let removed_edit_create = ["coordinator", "edit", "create"].join("_");
        if coordination_skill.contains(&removed_edit_create) {
            failures.push("skill retains the removed edit-create input".to_owned());
        }

        for (name, source) in [
            (
                "coordination-dashboard-fixture.mjs",
                include_str!("../../tests/coordination-dashboard-fixture.mjs"),
            ),
            (
                "shared-runtime.test.mjs",
                include_str!("../../tests/shared-runtime.test.mjs"),
            ),
        ] {
            if source.contains("length, 22") {
                failures.push(format!("{name} retains the old tool count"));
            }
            for suffix in source.split("coordinator_start").skip(1) {
                let request = suffix
                    .split_once('}')
                    .map_or(suffix, |(request, _)| request);
                if request.contains("title") {
                    failures.push(format!("{name} retains the removed direct-start title"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[tokio::test]
    async fn p04_c01_t06_create_schema_result_annotations_and_help_are_exact() {
        let service = p04_c01_t03_service().await;
        let route = service
            .tool_router
            .map
            .get("coordinator_create")
            .expect("canonical coordinator_create route");
        let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
        let output = serde_json::Value::Object(
            route
                .attr
                .output_schema
                .as_ref()
                .expect("create output schema")
                .as_ref()
                .clone(),
        );

        assert!(!contains_schema_key(&input, "$ref"));
        assert!(!contains_schema_key(&input, "$defs"));
        assert!(!contains_schema_key(&output, "$ref"));
        assert!(!contains_schema_key(&output, "$defs"));
        assert_eq!(
            input.get("additionalProperties"),
            Some(&serde_json::Value::Bool(false))
        );
        assert_eq!(
            output.get("additionalProperties"),
            Some(&serde_json::Value::Bool(false))
        );
        assert_eq!(
            object_property_names(&input),
            BTreeSet::from([
                "authorization",
                "expected_workspace_cursor",
                "parent",
                "title",
            ])
        );
        assert_eq!(
            required_property_names(&input),
            BTreeSet::from(["expected_workspace_cursor", "title"])
        );
        let cursor = input
            .pointer("/properties/expected_workspace_cursor")
            .expect("create cursor schema");
        assert_eq!(cursor.get("type"), Some(&serde_json::json!("integer")));
        assert_eq!(cursor.get("minimum"), Some(&serde_json::json!(0)));
        assert_eq!(
            cursor.get("maximum"),
            Some(&serde_json::json!(9_223_372_036_854_775_807_u64))
        );
        let authorization = object_schema_with_property(
            input
                .pointer("/properties/authorization")
                .expect("authorization schema"),
            "context_digest",
        )
        .expect("closed authorization object");
        assert_eq!(
            authorization.get("additionalProperties"),
            Some(&serde_json::Value::Bool(false))
        );
        assert_eq!(
            object_property_names(authorization),
            BTreeSet::from(["context_digest", "generation", "path"])
        );
        assert_eq!(
            required_property_names(authorization),
            BTreeSet::from(["context_digest", "generation", "path"])
        );
        assert_eq!(
            object_property_names(&output),
            BTreeSet::from([
                "actor_workspace",
                "kind",
                "path",
                "target_workspace",
                "workspace_cursor",
            ])
        );
        assert_eq!(
            required_property_names(&output),
            BTreeSet::from([
                "actor_workspace",
                "kind",
                "path",
                "target_workspace",
                "workspace_cursor",
            ])
        );
        assert_eq!(
            output
                .pointer("/properties/kind/enum")
                .and_then(serde_json::Value::as_array)
                .expect("closed kind enum")
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["cycle", "initiative", "project", "sequence", "task"])
        );
        assert_eq!(
            output.pointer("/properties/workspace_cursor/maximum"),
            Some(&serde_json::json!(9_223_372_036_854_775_807_u64))
        );

        let annotations = route.attr.annotations.as_ref().expect("create annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(false));

        let create_tool = "coordinator_create"
            .parse::<ToolName>()
            .expect("canonical create tool name");
        let compact = ToolHelpView::new(create_tool, route.attr.clone()).compact();
        assert!(compact.contains("CoordinatorCreateRequest"));
        assert!(compact.contains("CoordinatorCreateResult"));
        assert!(compact.contains("server-owned"));
        assert!(compact.contains(r#"{"parent":"P01","title":"Initiative""#));
        let complete = serde_json::to_value(ToolHelpView::new(create_tool, route.attr.clone()))
            .expect("JSON create help");
        assert_eq!(complete["name"], "coordinator_create");
        assert_eq!(complete["inputSchema"], input);
        assert_eq!(complete["outputSchema"], output);
    }

    #[tokio::test]
    async fn p04_c01_t08_start_schema_exposes_optional_execution_workspace() {
        let service = p04_c01_t03_service().await;
        let start = service
            .tool_router
            .map
            .get("coordinator_start")
            .expect("start route");
        let start = serde_json::Value::Object(start.attr.input_schema.as_ref().clone());
        assert_eq!(
            object_property_names(&start),
            BTreeSet::from(["execution_workspace", "path"])
        );
        assert_eq!(required_property_names(&start), BTreeSet::from(["path"]));
        assert!(
            serde_json::from_value::<CoordinatorStartRequest>(serde_json::json!({
                "path": "P01",
                "execution_workspace": "not-canonical-yet"
            }))
            .is_ok(),
            "a string must reach domain validation instead of becoming a protocol error"
        );
        assert!(
            serde_json::from_value::<CoordinatorStartRequest>(serde_json::json!({
                "path": "P01",
                "execution_workspace": 7
            }))
            .is_err(),
            "a non-string execution workspace must remain a protocol error"
        );
    }

    #[tokio::test]
    async fn p04_c01_t06_edit_schema_removes_the_create_entity_alias() {
        let service = p04_c01_t03_service().await;
        let edit = service
            .tool_router
            .map
            .get("coordinator_edit")
            .expect("edit route");
        let edit = serde_json::Value::Object(edit.attr.input_schema.as_ref().clone());
        assert_eq!(
            object_property_names(&edit),
            BTreeSet::from([
                "dependency_operations",
                "document_operations",
                "expected_generation",
                "path",
            ])
        );
        assert!(edit.pointer("/properties/create").is_none());
        let removed_type = ["Create", "Entity", "Input"].concat();
        assert!(!format!("{edit:?}").contains(&removed_type));
    }

    async fn p04_c01_t06_create(
        service: &CoordinationService,
        repository: &SubmitRepository,
        parent: Option<&str>,
        title: &str,
        expected_workspace_cursor: u64,
        authorization: Option<CoordinatorCreateReference>,
    ) -> Result<CoordinatorCreateResult, ToolError> {
        service
            .coordinator_create(
                Parameters(CoordinatorCreateRequest {
                    parent: parent.map(str::to_owned),
                    title: title.to_owned(),
                    expected_workspace_cursor,
                    authorization,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .map(|result| result.0)
    }

    fn p04_c01_t06_failure_json(error: ToolError) -> serde_json::Value {
        match error {
            ToolError::Domain(failure) => {
                serde_json::to_value(failure).expect("domain failure JSON")
            }
            ToolError::Authority(failure) => {
                serde_json::to_value(failure).expect("authority failure JSON")
            }
            ToolError::Protocol(error) => panic!("unexpected protocol failure: {error:?}"),
        }
    }

    async fn p04_c01_t06_authoring_context(
        service: &CoordinationService,
        repository: &SubmitRepository,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> (AssignmentView, CoordinatorCreationContext) {
        let caller = caller_workspace(&repository.canonical_path()).await;
        let action =
            return_imported_candidate_for_authoring(service, workspace_id, project, &caller).await;
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("coordinator authoring checkout");
        let prompt = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("coordinator authoring prompt")
            .structured_content
            .expect("coordinator authoring prompt JSON");
        let creation = prompt["creation_context"]
            .as_object()
            .expect("eligible creation context");
        let authorization =
            serde_json::from_value::<CoordinatorCreateReference>(creation["authorization"].clone())
                .expect("typed creation authorization");
        let target_workspace = WorkspaceProvenanceKey::parse(
            creation["target_workspace"]
                .as_str()
                .expect("target workspace provenance"),
        )
        .expect("typed target workspace provenance");
        let expected_workspace_cursor = creation["expected_workspace_cursor"]
            .as_u64()
            .expect("target allocation cursor");
        (
            assignment,
            CoordinatorCreationContext {
                authorization,
                target_workspace,
                expected_workspace_cursor,
            },
        )
    }

    #[tokio::test]
    async fn p04_c01_t06_parentless_p01_p02_retry_and_changed_intent_are_atomic() {
        let repository = SubmitRepository::new();
        repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        repository.commit_all("canonical parentless create");
        let service = p04_c01_t03_service().await;

        let first = p04_c01_t06_create(&service, &repository, None, "First", 0, None)
            .await
            .expect("P01 create");
        assert_eq!(
            serde_json::to_value(&first).expect("P01 result"),
            serde_json::json!({
                "kind": "project",
                "path": "P01",
                "workspace_cursor": 1,
                "actor_workspace": first.actor_workspace,
                "target_workspace": first.actor_workspace,
            })
        );

        let second = p04_c01_t06_create(&service, &repository, None, "Second", 1, None)
            .await
            .expect("P02 create");
        assert_eq!(second.kind, CoordinatorCreateKind::Project);
        assert_eq!(second.path, "P02");
        assert_eq!(second.workspace_cursor, 2);
        assert_eq!(second.actor_workspace, first.actor_workspace);
        assert_eq!(second.target_workspace, first.target_workspace);

        let retry = p04_c01_t06_create(&service, &repository, None, "First", 0, None)
            .await
            .expect("exact P01 retry after assignment advance");
        assert_eq!(
            serde_json::to_vec(&retry).expect("retry bytes"),
            serde_json::to_vec(&first).expect("original bytes")
        );

        let changed = p04_c01_t06_create(&service, &repository, None, "Changed", 0, None)
            .await
            .expect_err("changed stale intent");
        let changed = p04_c01_t06_failure_json(changed);
        assert_eq!(changed["code"], "stale_generation");
        assert_eq!(changed["retryable"], true);
        assert_eq!(changed["expected_generation"], 0);
        assert_eq!(changed["observed_generation"], 2);
        assert_eq!(changed["actor_workspace"], first.actor_workspace.as_str());
        assert_eq!(changed["target_workspace"], first.target_workspace.as_str());

        let connection = service.store.database.connect().expect("state connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_workspace_runtime),
                    (SELECT COUNT(*) FROM coordination_events),
                    (SELECT COUNT(*) FROM coordination_create_receipts),
                    (SELECT COUNT(*) FROM coordination_allocation_history)",
                Vec::<Value>::new(),
            )
            .await
            .expect("creation state query");
        let row = rows
            .next()
            .await
            .expect("creation state row")
            .expect("creation state");
        assert_eq!(
            (0..4)
                .map(|index| row.get::<i64>(index).expect("creation count"))
                .collect::<Vec<_>>(),
            [1, 2, 2, 2]
        );
    }

    #[tokio::test]
    async fn p04_c01_t06_child_kind_contiguous_allocation_and_authorization_errors_are_exact() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let (_assignment, creation) =
            p04_c01_t06_authoring_context(&service, &repository, &workspace_id, &project).await;
        let authorization = creation.authorization;
        let cursor = creation.expected_workspace_cursor;

        let missing = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Missing Authorization",
            cursor,
            None,
        )
        .await
        .expect_err("child authorization is required");
        let missing = p04_c01_t06_failure_json(missing);
        assert_eq!(missing["code"], "invalid_input");
        assert_eq!(missing["path"], "P02");
        assert_eq!(missing["actor_workspace"], caller.workspace_key());

        let forbidden = p04_c01_t06_create(
            &service,
            &repository,
            None,
            "Forbidden Authorization",
            cursor,
            Some(authorization.clone()),
        )
        .await
        .expect_err("parentless authorization is forbidden");
        let forbidden = p04_c01_t06_failure_json(forbidden);
        assert_eq!(forbidden["code"], "invalid_input");
        assert!(forbidden.get("path").is_none());
        assert_eq!(forbidden["actor_workspace"], caller.workspace_key());

        let malformed = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Malformed Authorization",
            cursor,
            Some(CoordinatorCreateReference {
                path: "P2".into(),
                generation: authorization.generation,
                context_digest: authorization.context_digest.clone(),
            }),
        )
        .await
        .expect_err("malformed authorization");
        assert_eq!(p04_c01_t06_failure_json(malformed)["code"], "invalid_input");

        let denied =
            p04_c01_t06_create(
                &service,
                &repository,
                Some("P02"),
                "Denied Authorization",
                cursor,
                Some(CoordinatorCreateReference {
                    path: authorization.path.clone(),
                    generation: authorization.generation,
                    context_digest:
                        "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                            .into(),
                }),
            )
            .await
            .expect_err("well-formed unauthorized reference");
        assert_eq!(
            p04_c01_t06_failure_json(denied)["code"],
            "authorization_denied"
        );

        let stale = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Stale Cursor",
            cursor - 1,
            Some(authorization.clone()),
        )
        .await
        .expect_err("stale target cursor");
        let stale = p04_c01_t06_failure_json(stale);
        assert_eq!(stale["code"], "stale_generation");
        assert_eq!(stale["expected_generation"], cursor - 1);
        assert_eq!(stale["observed_generation"], cursor);
        assert_eq!(stale["actor_workspace"], caller.workspace_key());
        assert_eq!(stale["target_workspace"], caller.workspace_key());

        let unknown_parent = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02/I99"),
            "Unknown Parent",
            cursor,
            Some(authorization.clone()),
        )
        .await
        .expect_err("unknown in-scope parent");
        let unknown_parent = p04_c01_t06_failure_json(unknown_parent);
        assert_eq!(unknown_parent["code"], "coordination_rejected");
        assert_eq!(unknown_parent["retryable"], false);
        assert_eq!(unknown_parent["path"], "P02/I99");
        assert_eq!(unknown_parent["actor_workspace"], caller.workspace_key());

        let initiative = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Second Initiative",
            cursor,
            Some(authorization.clone()),
        )
        .await
        .expect("I02 allocation");
        assert_eq!(initiative.kind, CoordinatorCreateKind::Initiative);
        assert_eq!(initiative.path, "P02/I02");

        let next_initiative = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Third Initiative",
            cursor + 1,
            Some(authorization.clone()),
        )
        .await
        .expect("I03 allocation");
        assert_eq!(next_initiative.path, "P02/I03");

        let sequence = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02/I02"),
            "First Sequence",
            cursor + 2,
            Some(authorization.clone()),
        )
        .await
        .expect("S01 allocation");
        assert_eq!(sequence.kind, CoordinatorCreateKind::Sequence);
        assert_eq!(sequence.path, "P02/I02/S01");

        let cycle = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02/I02/S01"),
            "First Cycle",
            cursor + 3,
            Some(authorization.clone()),
        )
        .await
        .expect("C01 allocation");
        assert_eq!(cycle.kind, CoordinatorCreateKind::Cycle);
        assert_eq!(cycle.path, "P02/I02/S01/C01");

        let task = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02/I02/S01/C01"),
            "First Task",
            cursor + 4,
            Some(authorization.clone()),
        )
        .await
        .expect("T01 allocation");
        assert_eq!(task.kind, CoordinatorCreateKind::Task);
        assert_eq!(task.path, "P02/I02/S01/C01/T01");

        let invalid_parent = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02/I02/S01/C01/T01"),
            "Impossible Child",
            cursor + 5,
            Some(authorization),
        )
        .await
        .expect_err("task cannot own a child");
        assert_eq!(
            p04_c01_t06_failure_json(invalid_parent)["code"],
            "invalid_input"
        );
    }

    #[tokio::test]
    async fn p04_c01_t06_cross_workspace_result_and_retry_survive_assignment_advancement() {
        let (actor_repository, service, _actor_workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let actor_worktree = actor_repository.add_worktree();
        let actor = caller_workspace(&actor_worktree).await;

        let target_repository = SubmitRepository::new();
        target_repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        target_repository.commit_all("cross-workspace target");
        let target = caller_workspace(&target_repository.canonical_path()).await;
        let target_workspace_id = service
            .create_test_project(&target)
            .await
            .expect("target workspace");
        import_submit_project_with_entries(
            &service,
            &target_workspace_id,
            &project,
            bootstrap_entries(),
            &actor,
        )
        .await;
        service
            .store
            .start_project_lifecycle_in(&target_workspace_id, &project, actor.provenance_key())
            .await
            .expect("target lifecycle");
        let action = return_imported_candidate_for_authoring(
            &service,
            &target_workspace_id,
            &project,
            &actor,
        )
        .await;
        let assignment = service
            .checkout_action(action, &actor)
            .await
            .expect("cross-workspace checkout");
        let prompt = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&actor_worktree),
            )
            .await
            .expect("cross-workspace prompt")
            .structured_content
            .expect("cross-workspace prompt JSON");
        let authorization = serde_json::from_value::<CoordinatorCreateReference>(
            prompt["creation_context"]["authorization"].clone(),
        )
        .expect("cross-workspace authorization");
        let cursor = prompt["creation_context"]["expected_workspace_cursor"]
            .as_u64()
            .expect("cross-workspace cursor");

        let request = CoordinatorCreateRequest {
            parent: Some("P02".into()),
            title: "Cross Workspace Initiative".into(),
            expected_workspace_cursor: cursor,
            authorization: Some(authorization),
        };
        let original = service
            .coordinator_create(
                Parameters(request.clone()),
                CallerMetadata::for_worktree(&actor_worktree),
            )
            .await
            .expect("cross-workspace create")
            .0;
        assert_eq!(original.actor_workspace, actor.provenance_key().clone());
        assert_eq!(original.target_workspace, target.provenance_key().clone());
        assert_ne!(original.actor_workspace, original.target_workspace);
        assert_eq!(original.path, "P02/I02");

        service
            .store
            .transition_assignment(
                &target_workspace_id,
                &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                assignment.generation,
                &ContextDigest::parse(assignment.context_digest)
                    .expect("assignment context digest"),
                SubmissionOutcome::Blocked,
            )
            .await
            .expect("advance cross-workspace assignment");
        let events_after_original = service.store.event_count().await.expect("event count");
        let changed = match service
            .coordinator_create(
                Parameters(CoordinatorCreateRequest {
                    parent: request.parent.clone(),
                    title: "Changed After Assignment Advance".into(),
                    expected_workspace_cursor: original.workspace_cursor,
                    authorization: request.authorization.clone(),
                }),
                CallerMetadata::for_worktree(&actor_worktree),
            )
            .await
        {
            Ok(_) => panic!("changed intent must revalidate current assignment"),
            Err(error) => error,
        };
        assert_eq!(
            p04_c01_t06_failure_json(changed)["code"],
            "authorization_denied"
        );
        assert_eq!(
            service.store.event_count().await.expect("event count"),
            events_after_original
        );
        let retry = service
            .coordinator_create(
                Parameters(request),
                CallerMetadata::for_worktree(&actor_worktree),
            )
            .await
            .expect("cross-workspace exact retry")
            .0;
        assert_eq!(
            serde_json::to_vec(&retry).expect("retry bytes"),
            serde_json::to_vec(&original).expect("original bytes")
        );
        actor_repository.remove_worktree(&actor_worktree);
    }

    #[tokio::test]
    async fn p04_c01_t06_rollback_code_and_cursor_exhaustion_have_no_effect() {
        let repository = SubmitRepository::new();
        repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        repository.commit_all("creation failure atomicity");
        let service = p04_c01_t03_service().await;
        let first = p04_c01_t06_create(&service, &repository, None, "First", 0, None)
            .await
            .expect("P01 create");
        let before = service
            .store
            .snapshot()
            .await
            .expect("projection before failure")
            .canonical_bytes()
            .expect("projection bytes");
        let events_before = service.store.event_count().await.expect("event count");

        service
            .store
            .execute_test_sql(
                "CREATE TRIGGER p04_c01_t06_fail_create_receipt
                 BEFORE INSERT ON coordination_create_receipts
                 BEGIN
                     SELECT RAISE(ABORT, 'forced create receipt failure');
                 END;",
            )
            .await
            .expect("failure trigger");
        let rollback = p04_c01_t06_create(&service, &repository, None, "Second", 1, None)
            .await
            .expect_err("forced receipt rollback");
        assert_eq!(p04_c01_t06_failure_json(rollback)["code"], "backend_error");
        assert_eq!(
            service
                .store
                .event_count()
                .await
                .expect("events after failure"),
            events_before
        );
        assert_eq!(
            service
                .store
                .snapshot()
                .await
                .expect("projection after failure")
                .canonical_bytes()
                .expect("projection bytes"),
            before
        );
        service
            .store
            .execute_test_sql("DROP TRIGGER p04_c01_t06_fail_create_receipt;")
            .await
            .expect("drop failure trigger");
        let second = p04_c01_t06_create(&service, &repository, None, "Second", 1, None)
            .await
            .expect("retry after rollback");
        assert_eq!(second.path, "P02");

        service
            .store
            .execute_test_sql(
                "DROP TRIGGER coordination_allocation_history_no_update;
                 UPDATE coordination_allocation_history
                 SET numeric_code = 4294967295,
                     canonical_path = 'P4294967295'
                 WHERE canonical_path = 'P02';",
            )
            .await
            .expect("seed code exhaustion");
        let code_projection_before = service
            .store
            .snapshot()
            .await
            .expect("projection before code exhaustion")
            .canonical_bytes()
            .expect("projection bytes before code exhaustion");
        let code_events_before = service.store.event_count().await.expect("event count");
        let code_status_before = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("public status before code exhaustion")
            .structured_content
            .expect("public status JSON before code exhaustion");
        assert_eq!(code_status_before["workspace"]["cursor"], 2);
        let code_exhausted = p04_c01_t06_create(&service, &repository, None, "Exhausted", 2, None)
            .await
            .expect_err("project code exhaustion");
        let code_exhausted = p04_c01_t06_failure_json(code_exhausted);
        assert_eq!(
            code_exhausted
                .as_object()
                .expect("code exhaustion object")
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "actor_workspace",
                "code",
                "expected_generation",
                "message",
                "observed_generation",
                "retryable",
                "target_workspace",
            ])
        );
        assert_eq!(code_exhausted["code"], "code_exhausted");
        assert_eq!(code_exhausted["retryable"], false);
        assert!(
            code_exhausted["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
        assert!(code_exhausted.get("path").is_none());
        assert_eq!(code_exhausted["expected_generation"], 2);
        assert_eq!(code_exhausted["observed_generation"], 2);
        assert_eq!(
            code_exhausted["actor_workspace"],
            first.actor_workspace.as_str()
        );
        assert_eq!(
            code_exhausted["target_workspace"],
            first.target_workspace.as_str()
        );
        assert_eq!(
            service.store.event_count().await.expect("event count"),
            code_events_before,
            "code exhaustion appended an event"
        );
        assert_eq!(
            service
                .store
                .snapshot()
                .await
                .expect("projection after code exhaustion")
                .canonical_bytes()
                .expect("projection bytes after code exhaustion"),
            code_projection_before,
            "code exhaustion changed the projection"
        );
        let code_status_after = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("public status after code exhaustion")
            .structured_content
            .expect("public status JSON after code exhaustion");
        assert_eq!(
            code_status_after, code_status_before,
            "code exhaustion changed public state or cursor"
        );

        service
            .store
            .execute_test_sql(&format!(
                "UPDATE coordination_workspace_cursor
                 SET cursor = {}
                 WHERE cursor = 2;",
                WorkspaceAllocationCursor::MAX
            ))
            .await
            .expect("seed cursor exhaustion");
        let cursor_projection_before = service
            .store
            .snapshot()
            .await
            .expect("projection before cursor exhaustion")
            .canonical_bytes()
            .expect("projection bytes before cursor exhaustion");
        let cursor_events_before = service.store.event_count().await.expect("event count");
        let cursor_status_before = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("public status before cursor exhaustion")
            .structured_content
            .expect("public status JSON before cursor exhaustion");
        assert_eq!(
            cursor_status_before["workspace"]["cursor"],
            WorkspaceAllocationCursor::MAX
        );
        let cursor_exhausted = p04_c01_t06_create(
            &service,
            &repository,
            None,
            "Cursor Exhausted",
            WorkspaceAllocationCursor::MAX,
            None,
        )
        .await
        .expect_err("cursor exhaustion");
        let cursor_exhausted = p04_c01_t06_failure_json(cursor_exhausted);
        assert_eq!(
            cursor_exhausted
                .as_object()
                .expect("cursor exhaustion object")
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "actor_workspace",
                "code",
                "expected_generation",
                "message",
                "observed_generation",
                "retryable",
                "target_workspace",
            ])
        );
        assert_eq!(cursor_exhausted["code"], "cursor_exhausted");
        assert_eq!(cursor_exhausted["retryable"], false);
        assert!(
            cursor_exhausted["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
        assert!(cursor_exhausted.get("path").is_none());
        assert_eq!(
            cursor_exhausted["expected_generation"],
            WorkspaceAllocationCursor::MAX
        );
        assert_eq!(
            cursor_exhausted["observed_generation"],
            WorkspaceAllocationCursor::MAX
        );
        assert_eq!(
            cursor_exhausted["actor_workspace"],
            first.actor_workspace.as_str()
        );
        assert_eq!(
            cursor_exhausted["target_workspace"],
            first.target_workspace.as_str()
        );
        assert_eq!(
            service.store.event_count().await.expect("event count"),
            cursor_events_before,
            "cursor exhaustion appended an event"
        );
        assert_eq!(
            service
                .store
                .snapshot()
                .await
                .expect("projection after cursor exhaustion")
                .canonical_bytes()
                .expect("projection bytes after cursor exhaustion"),
            cursor_projection_before,
            "cursor exhaustion changed the projection"
        );
        let cursor_status_after = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("public status after cursor exhaustion")
            .structured_content
            .expect("public status JSON after cursor exhaustion");
        assert_eq!(
            cursor_status_after, cursor_status_before,
            "cursor exhaustion changed public state or cursor"
        );
    }

    #[tokio::test]
    async fn p04_c01_t06_request_bounds_and_start_existing_only_are_enforced() {
        assert!(
            serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
                "parent": null,
                "title": "Bounded",
                "expected_workspace_cursor": 9_223_372_036_854_775_807_u64,
                "authorization": null
            }))
            .is_ok()
        );
        assert!(
            serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
                "parent": null,
                "title": "Unbounded",
                "expected_workspace_cursor": 9_223_372_036_854_775_808_u64,
                "authorization": null
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
                "parent": null,
                "title": "Missing Cursor",
                "authorization": null
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
                "parent": null,
                "title": "Unknown Field",
                "expected_workspace_cursor": 0,
                "authorization": null,
                "path": "P99"
            }))
            .is_err()
        );

        let repository = SubmitRepository::new();
        repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        repository.commit_all("start existing only");
        let service = p04_c01_t03_service().await;
        let stale_workspace = p04_c01_t06_create(
            &service,
            &repository,
            None,
            "Cannot Skip Bootstrap",
            1,
            None,
        )
        .await
        .expect_err("missing workspace requires bootstrap cursor zero");
        let stale_workspace = p04_c01_t06_failure_json(stale_workspace);
        assert_eq!(stale_workspace["code"], "stale_workspace");
        assert_eq!(stale_workspace["retryable"], true);
        assert!(stale_workspace.get("expected_generation").is_none());
        assert!(stale_workspace.get("observed_generation").is_none());
        assert!(stale_workspace.get("actor_workspace").is_some());
        assert!(stale_workspace.get("target_workspace").is_none());
        let before = service
            .store
            .event_count()
            .await
            .expect("events before start");
        let missing = match service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
        {
            Ok(_) => panic!("start must not create a project"),
            Err(error) => error,
        };
        assert_eq!(missing.into_failure().code, "authorization_denied");
        assert_eq!(
            service
                .store
                .event_count()
                .await
                .expect("events after start"),
            before
        );

        p04_c01_t06_create(&service, &repository, None, "Existing Project", 0, None)
            .await
            .expect("create existing project");
        let started = service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("start existing project")
            .0;
        assert_eq!(started.path, "P01");
        assert_eq!(started.operation, "coordinator_start");
    }

    fn object_property_names(value: &serde_json::Value) -> BTreeSet<&str> {
        value
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("object schema properties")
            .keys()
            .map(String::as_str)
            .collect()
    }

    fn required_property_names(value: &serde_json::Value) -> BTreeSet<&str> {
        value
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("object schema required fields")
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect()
    }

    fn contains_schema_key(value: &serde_json::Value, expected: &str) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                object.contains_key(expected)
                    || object
                        .values()
                        .any(|nested| contains_schema_key(nested, expected))
            }
            serde_json::Value::Array(array) => array
                .iter()
                .any(|nested| contains_schema_key(nested, expected)),
            _ => false,
        }
    }

    #[tokio::test]
    async fn p04_c01_t04_public_admin_import_contract_is_exact_closed_and_inlined() {
        let service = p04_c01_t03_service().await;
        let request = serde_json::from_value::<AdminImportRequest>(serde_json::json!({
            "project_folder": "plans/P01-strict-import",
            "expected_workspace_cursor": 0
        }));
        assert!(
            request.is_ok(),
            "the final request must require the bounded expected cursor: {request:?}"
        );
        assert!(
            serde_json::from_value::<AdminImportRequest>(serde_json::json!({
                "project_folder": "plans/P01-strict-import",
                "expected_workspace_cursor": 0,
                "legacy": true
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<AdminImportRequest>(serde_json::json!({
                "project_folder": "plans/P01-strict-import"
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<AdminImportRequest>(serde_json::json!({
                "project_folder": "plans/P01-strict-import",
                "expected_workspace_cursor": 9_223_372_036_854_775_808_u64
            }))
            .is_err()
        );

        let route = service
            .tool_router
            .map
            .get("admin_import")
            .expect("admin_import route");
        let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
        let output = serde_json::Value::Object(
            route
                .attr
                .output_schema
                .as_ref()
                .expect("admin_import output schema")
                .as_ref()
                .clone(),
        );
        assert_closed_schema(&input, "admin_import input");
        assert_closed_schema(&output, "admin_import output");
        assert_eq!(
            input["required"],
            serde_json::json!(["project_folder", "expected_workspace_cursor"])
        );
        assert_eq!(input["additionalProperties"], false);
        assert_eq!(
            input["properties"]["expected_workspace_cursor"]["minimum"],
            0
        );
        assert_eq!(
            input["properties"]["expected_workspace_cursor"]["maximum"],
            9_223_372_036_854_775_807_u64
        );
        assert_eq!(
            output["required"],
            serde_json::json!([
                "workspace",
                "project_path",
                "packet_digest",
                "workspace_cursor",
                "document_count",
                "retired_allocation_count"
            ])
        );
        assert_eq!(output["additionalProperties"], false);
        assert_eq!(
            output["properties"]
                .as_object()
                .expect("output properties")
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "document_count".to_owned(),
                "packet_digest".to_owned(),
                "project_path".to_owned(),
                "retired_allocation_count".to_owned(),
                "workspace".to_owned(),
                "workspace_cursor".to_owned(),
            ])
        );
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(false));

        let compact = ToolHelpView::new(ToolName::AdminImport, route.attr.clone()).compact();
        assert!(compact.contains("expected_workspace_cursor"));
        assert!(compact.contains("retired"));
        assert!(compact.contains("one atomic"));
        assert!(compact.contains("idempotent: yes"));
        let provenance = WorkspaceProvenanceKey::for_repository(
            &CanonicalRepositoryRoot::normalize("/tmp/public-import-contract")
                .expect("canonical repository"),
        );
        assert!(
            serde_json::from_value::<ImportResult>(serde_json::json!({
                "workspace": provenance,
                "project_path": "P01",
                "packet_digest": format!("sha256:{}", "0".repeat(64)),
                "workspace_cursor": 1,
                "document_count": 1,
                "retired_allocation_count": 0,
                "legacy": true
            }))
            .is_err()
        );
        fn public_type<T>() {}
        public_type::<crate::AdminImportRequest>();
        public_type::<crate::ImportResult>();
    }

    #[test]
    fn p04_c01_t06_missing_workspace_import_error_omits_unpaired_generation_fields() {
        let repository =
            CanonicalRepositoryRoot::normalize("/tmp/import-error-contract").expect("repository");
        let provenance = WorkspaceProvenanceKey::for_repository(&repository);
        let missing = p04_c01_t06_failure_json(import_store_error(
            CoordinationStoreError::ImportWorkspaceMissing {
                provenance_key: provenance.clone(),
                expected: WorkspaceAllocationCursor::new(1).expect("cursor one"),
            },
        ));

        assert_eq!(
            missing,
            json!({
                "code": "stale_workspace",
                "message": format!(
                    "workspace '{provenance}' is missing at expected allocation cursor 1"
                ),
                "retryable": true
            })
        );
    }

    #[test]
    fn p04_c01_t04_public_import_error_classes_are_exact_and_closed() {
        let repository =
            CanonicalRepositoryRoot::normalize("/tmp/import-error-contract").expect("repository");
        let provenance = WorkspaceProvenanceKey::for_repository(&repository);
        let zero = WorkspaceAllocationCursor::ZERO;
        let one = WorkspaceAllocationCursor::new(1).expect("cursor one");

        let invalid = import_store_error(CoordinationStoreError::Bootstrap(
            BootstrapError::AllocationContinuity("gap".into()),
        ))
        .into_failure();
        assert_eq!((invalid.code, invalid.retryable), ("invalid_input", false));

        let collision = import_store_error(CoordinationStoreError::DuplicateEntityPath(
            HierarchyPath::parse("P01").expect("path"),
        ))
        .into_failure();
        assert_eq!(
            (collision.code, collision.retryable),
            ("coordination_rejected", false)
        );

        let missing = import_store_error(CoordinationStoreError::ImportWorkspaceMissing {
            provenance_key: provenance.clone(),
            expected: one,
        })
        .into_failure();
        assert_eq!((missing.code, missing.retryable), ("stale_workspace", true));
        assert_eq!(
            (missing.expected_generation, missing.observed_generation),
            (None, None)
        );

        let stale = import_store_error(CoordinationStoreError::ImportCursorMismatch {
            provenance_key: provenance,
            expected: zero,
            actual: one,
        })
        .into_failure();
        assert_eq!((stale.code, stale.retryable), ("stale_generation", true));
        assert_eq!(stale.expected_generation, Some(0));
        assert_eq!(stale.observed_generation, Some(1));

        let exhausted = import_store_error(CoordinationStoreError::Model(
            ModelError::WorkspaceCursorExhausted,
        ))
        .into_failure();
        assert_eq!(
            (exhausted.code, exhausted.retryable),
            ("cursor_exhausted", false)
        );
        assert_eq!(
            (exhausted.expected_generation, exhausted.observed_generation),
            (
                Some(WorkspaceAllocationCursor::MAX),
                Some(WorkspaceAllocationCursor::MAX)
            )
        );

        let backend =
            import_io_error(std::io::Error::other("precommit unavailable")).into_failure();
        assert_eq!((backend.code, backend.retryable), ("backend_error", true));
        for failure in [invalid, collision, missing, stale, exhausted, backend] {
            assert!(failure.path.is_none());
        }
    }

    #[tokio::test]
    async fn p04_c01_t04_invalid_packet_does_not_register_a_missing_workspace() {
        let repository = SubmitRepository::new();
        repository.write_project_entries(
            "P01-strict-import",
            vec![
                super::super::bootstrap_tests::project_entry("P01"),
                ("manifest.json".into(), b"{}".to_vec()),
            ],
        );
        repository.commit_all("invalid strict packet");
        let service = p04_c01_t03_service().await;

        let result = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await;
        let failure = match result {
            Err(error) => error.into_failure(),
            Ok(_) => panic!("invalid manifest must fail before transaction"),
        };
        assert_eq!((failure.code, failure.retryable), ("invalid_input", false));
        assert_eq!(
            service.store.event_count().await.expect("event count"),
            0,
            "packet failure must precede workspace registration"
        );
        assert!(
            service
                .store
                .workspace_for_repository(
                    caller_workspace(&repository.canonical_path())
                        .await
                        .repository_directory()
                        .as_str()
                )
                .await
                .expect("workspace lookup")
                .is_none()
        );
    }

    #[tokio::test]
    async fn p04_c01_t04_missing_workspace_gap_rolls_back_every_private_bootstrap_effect() {
        let repository = SubmitRepository::new();
        repository.write_project_entries(
            "P02-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P02",
                vec![super::super::bootstrap_tests::project_entry("P02")],
                Vec::new(),
            ),
        );
        repository.commit_all("normalized packet with an allocation gap");
        let service = p04_c01_t03_service().await;
        let caller = caller_workspace(&repository.canonical_path()).await;

        let failure = match service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P02-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
        {
            Err(error) => error.into_failure(),
            Ok(_) => panic!("missing P01 evidence must reject the transaction"),
        };
        assert_eq!((failure.code, failure.retryable), ("invalid_input", false));
        assert!(
            service
                .store
                .workspace_for_repository(caller.repository_directory().as_str())
                .await
                .expect("workspace lookup")
                .is_none()
        );

        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_workspace_runtime),
                    (SELECT COUNT(*) FROM coordination_workspace_cursor),
                    (SELECT COUNT(*) FROM coordination_allocation_history),
                    (SELECT COUNT(*) FROM coordination_entity_projection),
                    (SELECT COUNT(*) FROM coordination_document_projection),
                    (SELECT COUNT(*) FROM coordination_document_revisions),
                    (SELECT COUNT(*) FROM coordination_planning_snapshots),
                    (SELECT COUNT(*) FROM coordination_events),
                    (SELECT COUNT(*) FROM coordination_import_receipts)",
                Vec::<Value>::new(),
            )
            .await
            .expect("rollback state query");
        let row = rows
            .next()
            .await
            .expect("rollback state row")
            .expect("rollback state");
        for index in 0..9 {
            assert_eq!(
                row.get::<i64>(index).expect("rollback count"),
                0,
                "failed import left state in count column {index}"
            );
        }
    }

    #[tokio::test]
    async fn p04_c01_t04_missing_workspace_import_is_one_atomic_cursor_one_effect() {
        let repository = SubmitRepository::new();
        repository.write_project_entries(
            "P01-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P01",
                vec![super::super::bootstrap_tests::project_entry("P01")],
                Vec::new(),
            ),
        );
        repository.commit_all("strict import packet");
        let service = p04_c01_t03_service().await;
        let caller = caller_workspace(&repository.canonical_path()).await;

        let result = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("missing-workspace import")
            .0;
        assert_eq!(result.workspace, caller.provenance_key().clone());
        assert_eq!(result.workspace_cursor, 1);
        assert_eq!(result.project_path, "P01");
        assert!(result.packet_digest.starts_with("sha256:"));
        assert_eq!(result.document_count, 1);
        assert_eq!(result.retired_allocation_count, 0);
        assert_eq!(
            service.store.event_count().await.expect("event count"),
            1,
            "workspace bootstrap and packet must share one BootstrapImported event"
        );
        let runtime = service
            .store
            .workspace_for_repository(caller.repository_directory().as_str())
            .await
            .expect("workspace lookup")
            .expect("workspace runtime");
        assert_eq!(runtime.workspace_key(), caller.workspace_key());

        let collision = match service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 1,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
        {
            Err(error) => error.into_failure(),
            Ok(_) => panic!("a new intent cannot replace the committed project"),
        };
        assert_eq!(
            (collision.code, collision.retryable),
            ("coordination_rejected", false)
        );
        assert_eq!(service.store.event_count().await.expect("events"), 1);

        repository.write_project_entries(
            "P02-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P02",
                vec![super::super::bootstrap_tests::project_entry("P02")],
                Vec::new(),
            ),
        );
        repository.commit_all("second strict import packet");
        let second = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P02-strict-import".into(),
                    expected_workspace_cursor: 1,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("active-workspace import")
            .0;
        assert_eq!(second.workspace_cursor, 2);
        assert_eq!(second.project_path, "P02");

        let stale = match service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P02-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
        {
            Err(error) => error.into_failure(),
            Ok(_) => panic!("new intent with stale cursor"),
        };
        assert_eq!((stale.code, stale.retryable), ("stale_generation", true));
        assert_eq!(stale.expected_generation, Some(0));
        assert_eq!(stale.observed_generation, Some(2));

        let retry = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("exact retry after later import")
            .0;
        assert_eq!(
            serde_json::to_vec(&retry).expect("retry bytes"),
            serde_json::to_vec(&result).expect("original bytes")
        );
        assert_eq!(service.store.event_count().await.expect("events"), 2);

        service
            .store
            .rebuild_projections()
            .await
            .expect("single-event bootstrap and import receipt replay");
        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT cursor FROM coordination_workspace_cursor LIMIT 1),
                    (SELECT COUNT(*) FROM coordination_allocation_history),
                    (SELECT COUNT(*) FROM coordination_document_revisions
                     WHERE revision_path LIKE '%/V01'),
                    (SELECT COUNT(*) FROM coordination_planning_snapshots),
                    (SELECT COUNT(*) FROM coordination_action_projection),
                    (SELECT COUNT(*) FROM coordination_import_receipts),
                    (SELECT COUNT(*) FROM coordination_events)",
                Vec::<Value>::new(),
            )
            .await
            .expect("atomic import state query");
        let row = rows
            .next()
            .await
            .expect("atomic import state row")
            .expect("atomic import state");
        assert_eq!(
            (0..7)
                .map(|index| row.get::<i64>(index).expect("state count"))
                .collect::<Vec<_>>(),
            [2, 2, 2, 2, 0, 2, 2]
        );
    }

    #[tokio::test]
    async fn p04_c01_t05_imported_candidate_start_seeds_only_review_and_replays_stably() {
        let repository = SubmitRepository::new();
        repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        repository.write_project_entries(
            "P01-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P01",
                vec![super::super::bootstrap_tests::project_entry("P01")],
                Vec::new(),
            ),
        );
        repository.commit_all("strict import candidate");
        let service = p04_c01_t03_service().await;
        let caller = caller_workspace(&repository.canonical_path()).await;

        service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("strict candidate import");
        assert_eq!(
            action_projection_count(&service.store).await,
            0,
            "admin_import must not create lifecycle actions"
        );

        let start = service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("start imported candidate")
            .0;
        let workspace_id = service
            .store
            .workspace_for_provenance(caller.provenance_key())
            .await
            .expect("workspace lookup")
            .expect("imported workspace")
            .workspace_id()
            .clone();
        let project = HierarchyPath::parse("P01").expect("project");
        let before = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("initial imported review");
        let projection_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before restart");

        let replay = service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("replayed imported start")
            .0;
        assert_eq!(replay.workspace_cursor, start.workspace_cursor);
        assert_eq!(
            action_projection_count(&service.store).await,
            1,
            "replayed start must not duplicate the initial action"
        );
        service
            .store
            .rebuild_projections()
            .await
            .expect("restart imported lifecycle");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after restart"),
            projection_before
        );
        assert_eq!(
            service
                .store
                .next_action(&workspace_id, &project)
                .await
                .expect("initial review after restart"),
            before
        );
        assert_eq!(before.role, CoordinationRole::Reviewer);
        assert_eq!(before.action, StoredActionKind::Review);
        assert_eq!(before.stage, LifecycleStage::PlanningReview);
    }

    #[tokio::test]
    async fn p04_c01_t05_rejected_imported_planning_preserves_paths_and_allocation_history() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("initial imported planning review");
        assert_eq!(review.role, CoordinationRole::Reviewer);
        assert_eq!(review.action, StoredActionKind::Review);
        assert_eq!(review.stage, LifecycleStage::PlanningReview);

        let task = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("imported task");
        let durable_before =
            imported_path_and_allocation_counts(&service.store, &workspace_id, &task).await;
        assert_eq!(durable_before, (1, 1));
        let assignment = service
            .checkout_action(review, &caller)
            .await
            .expect("imported planning review checkout");
        submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
            .await
            .expect("reject imported planning");

        let status = service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status after planning rejection");
        assert_eq!(
            status
                .scope
                .expect("scoped status after planning rejection")
                .lifecycle_stage,
            LifecycleStageInput::AuthoredPlanning
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            (None, None, None)
        );
        let replacement = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("replacement planning author");
        assert_eq!(replacement.role, CoordinationRole::Coordinator);
        assert_eq!(replacement.action, StoredActionKind::Author);
        assert_eq!(replacement.stage, LifecycleStage::AuthoredPlanning);
        assert!(
            !active_action_exists(
                &service.store,
                &workspace_id,
                "P02/I01/S01/C01/T01",
                "implement",
            )
            .await
        );
        assert_eq!(
            imported_path_and_allocation_counts(&service.store, &workspace_id, &task).await,
            durable_before
        );

        let before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("rejected planning projection");
        service
            .store
            .rebuild_projections()
            .await
            .expect("rebuild rejected planning");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("rebuilt rejected planning projection"),
            before_rebuild
        );
        assert_eq!(
            service
                .store
                .next_action(&workspace_id, &project)
                .await
                .expect("replacement author after restart"),
            replacement
        );
        assert_eq!(
            imported_path_and_allocation_counts(&service.store, &workspace_id, &task).await,
            durable_before
        );
        let assignment = service
            .checkout_action(replacement, &caller)
            .await
            .expect("replacement author checkout after restart");
        let prompt = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("replacement author prompt after restart")
            .structured_content
            .expect("replacement author prompt JSON");
        assert!(
            prompt["creation_context"].is_object(),
            "resumed planning author must retain creation authority"
        );
    }

    #[tokio::test]
    async fn p04_c01_t04_projection_backend_failure_rolls_back_every_import_effect() {
        let repository = SubmitRepository::new();
        repository.write_project_entries(
            "P01-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P01",
                vec![super::super::bootstrap_tests::project_entry("P01")],
                Vec::new(),
            ),
        );
        repository.commit_all("strict import rollback packet");
        let service = p04_c01_t03_service().await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute_batch(
                "CREATE TRIGGER p04_c01_t04_force_import_projection_failure
                 BEFORE INSERT ON coordination_entity_projection
                 BEGIN
                     SELECT RAISE(ABORT, 'forced import projection failure');
                 END;",
            )
            .await
            .expect("forced projection failure trigger");

        let failure = match service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
        {
            Err(error) => error.into_failure(),
            Ok(_) => panic!("forced projection failure must reject the import"),
        };
        connection
            .sql_execute_batch("DROP TRIGGER p04_c01_t04_force_import_projection_failure;")
            .await
            .expect("remove forced projection failure trigger");
        assert_eq!((failure.code, failure.retryable), ("backend_error", true));

        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_workspace_runtime),
                    (SELECT COUNT(*) FROM coordination_workspace_cursor),
                    (SELECT COUNT(*) FROM coordination_allocation_history),
                    (SELECT COUNT(*) FROM coordination_workspace_projection),
                    (SELECT COUNT(*) FROM coordination_repository_projection),
                    (SELECT COUNT(*) FROM coordination_entity_projection),
                    (SELECT COUNT(*) FROM coordination_document_projection),
                    (SELECT COUNT(*) FROM coordination_document_revisions),
                    (SELECT COUNT(*) FROM coordination_planning_snapshots),
                    (SELECT COUNT(*) FROM coordination_bootstrap_packets),
                    (SELECT COUNT(*) FROM coordination_events),
                    (SELECT COUNT(*) FROM coordination_import_receipts)",
                Vec::<Value>::new(),
            )
            .await
            .expect("forced rollback state query");
        let row = rows
            .next()
            .await
            .expect("forced rollback state row")
            .expect("forced rollback state");
        for index in 0..12 {
            assert_eq!(
                row.get::<i64>(index).expect("forced rollback count"),
                0,
                "forced import failure left state in count column {index}"
            );
        }
    }

    #[tokio::test]
    async fn p04_c01_t04_concurrent_identical_imports_share_one_receipt_event_and_result() {
        let repository = SubmitRepository::new();
        repository.write_project_entries(
            "P01-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P01",
                vec![super::super::bootstrap_tests::project_entry("P01")],
                Vec::new(),
            ),
        );
        repository.commit_all("concurrent strict import packet");
        let service = p04_c01_t03_service().await;
        let repository_path = repository.canonical_path();
        let barrier = Arc::new(Barrier::new(2));
        let first_service = service.clone();
        let first_path = repository_path.clone();
        let first_barrier = Arc::clone(&barrier);
        let second_service = service.clone();
        let second_path = repository_path;
        let second_barrier = Arc::clone(&barrier);

        let (first, second) = tokio::join!(
            async move {
                first_barrier.wait().await;
                first_service
                    .admin_import(
                        Parameters(AdminImportRequest {
                            project_folder: "plans/P01-strict-import".into(),
                            expected_workspace_cursor: 0,
                        }),
                        caller_metadata(&first_path),
                    )
                    .await
                    .map(|result| result.0)
            },
            async move {
                second_barrier.wait().await;
                second_service
                    .admin_import(
                        Parameters(AdminImportRequest {
                            project_folder: "plans/P01-strict-import".into(),
                            expected_workspace_cursor: 0,
                        }),
                        caller_metadata(&second_path),
                    )
                    .await
                    .map(|result| result.0)
            }
        );
        let first = first.expect("first identical import");
        let second = second.expect("second identical import");
        assert_eq!(
            serde_json::to_vec(&first).expect("first result bytes"),
            serde_json::to_vec(&second).expect("second result bytes")
        );

        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_events),
                    (SELECT COUNT(*) FROM coordination_import_receipts),
                    (SELECT COUNT(*) FROM coordination_workspace_runtime),
                    (SELECT cursor FROM coordination_workspace_cursor LIMIT 1)",
                Vec::<Value>::new(),
            )
            .await
            .expect("concurrent import state query");
        let row = rows
            .next()
            .await
            .expect("concurrent import state row")
            .expect("concurrent import state");
        assert_eq!(
            (0..4)
                .map(|index| row.get::<i64>(index).expect("concurrent state value"))
                .collect::<Vec<_>>(),
            [1, 1, 1, 1]
        );
    }

    async fn import_receipt_identity(
        store: &CoordinationStore,
        provenance: &WorkspaceProvenanceKey,
    ) -> Option<(String, String, String, String)> {
        let connection = store.database.connect().expect("receipt connection");
        let mut rows = connection
            .sql_query(
                "SELECT workspace_id, incarnation, event_id, result_json
                 FROM coordination_import_receipts
                 WHERE provenance_key = ?
                 LIMIT 1",
                vec![Value::Text(provenance.as_str().to_owned())],
            )
            .await
            .expect("receipt identity query");
        rows.next().await.expect("receipt identity row").map(|row| {
            (
                row.get::<String>(0).expect("receipt workspace"),
                row.get::<String>(1).expect("receipt incarnation"),
                row.get::<String>(2).expect("receipt event"),
                row.get::<String>(3).expect("receipt result"),
            )
        })
    }

    #[tokio::test]
    async fn p04_c01_t04_purge_invalidates_old_import_receipt_and_preserves_other_workspace() {
        let first_repository = SubmitRepository::new();
        first_repository.write_project_entries(
            "P01-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P01",
                vec![super::super::bootstrap_tests::project_entry("P01")],
                Vec::new(),
            ),
        );
        first_repository.commit_all("first isolated strict import packet");
        let second_repository = SubmitRepository::new();
        second_repository.write_project_entries(
            "P01-strict-import",
            super::super::bootstrap_tests::strict_entries(
                "P01",
                vec![super::super::bootstrap_tests::project_entry("P01")],
                Vec::new(),
            ),
        );
        second_repository.commit_all("second isolated strict import packet");
        let service = p04_c01_t03_service().await;

        let first_result = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&first_repository.canonical_path()),
            )
            .await
            .expect("first isolated import")
            .0;
        let second_result = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&second_repository.canonical_path()),
            )
            .await
            .expect("second isolated import")
            .0;
        let first_receipt_before = import_receipt_identity(&service.store, &first_result.workspace)
            .await
            .expect("first import receipt");
        let second_receipt_before =
            import_receipt_identity(&service.store, &second_result.workspace)
                .await
                .expect("second import receipt");
        let second_runtime_before = service
            .store
            .workspace_for_repository(
                caller_workspace(&second_repository.canonical_path())
                    .await
                    .repository_directory()
                    .as_str(),
            )
            .await
            .expect("second runtime lookup")
            .expect("second runtime");

        let preview = service
            .admin_purge(
                Parameters(AdminPurgeRequest {
                    path: "P01".into(),
                    confirmation: None,
                }),
                caller_metadata(&first_repository.canonical_path()),
            )
            .await
            .expect("purge preview")
            .0;
        assert!(!preview.purged);
        let purge = service
            .admin_purge(
                Parameters(AdminPurgeRequest {
                    path: "P01".into(),
                    confirmation: Some(preview.confirmation),
                }),
                caller_metadata(&first_repository.canonical_path()),
            )
            .await
            .expect("confirmed purge")
            .0;
        assert!(purge.purged);
        assert!(
            import_receipt_identity(&service.store, &first_result.workspace)
                .await
                .is_none(),
            "purge must invalidate the old incarnation's import receipt"
        );
        assert_eq!(
            import_receipt_identity(&service.store, &second_result.workspace).await,
            Some(second_receipt_before.clone()),
            "purge must preserve the unrelated workspace receipt"
        );
        let second_runtime_after_purge = service
            .store
            .workspace_for_repository(
                caller_workspace(&second_repository.canonical_path())
                    .await
                    .repository_directory()
                    .as_str(),
            )
            .await
            .expect("second runtime lookup after purge")
            .expect("second runtime after purge");
        assert_eq!(
            (
                second_runtime_after_purge.workspace_id(),
                second_runtime_after_purge.incarnation()
            ),
            (
                second_runtime_before.workspace_id(),
                second_runtime_before.incarnation()
            )
        );

        let first_retry = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&first_repository.canonical_path()),
            )
            .await
            .expect("import after purge")
            .0;
        assert_eq!(
            serde_json::to_vec(&first_retry).expect("replacement result bytes"),
            serde_json::to_vec(&first_result).expect("original result bytes")
        );
        let first_receipt_after = import_receipt_identity(&service.store, &first_retry.workspace)
            .await
            .expect("replacement import receipt");
        assert_ne!(
            first_receipt_after.0, first_receipt_before.0,
            "replacement incarnation must own a new workspace identity"
        );
        assert_ne!(
            first_receipt_after.1, first_receipt_before.1,
            "replacement import must use a new incarnation"
        );
        assert_ne!(
            first_receipt_after.2, first_receipt_before.2,
            "replacement import must use a new event and receipt"
        );

        let second_retry = service
            .admin_import(
                Parameters(AdminImportRequest {
                    project_folder: "plans/P01-strict-import".into(),
                    expected_workspace_cursor: 0,
                }),
                caller_metadata(&second_repository.canonical_path()),
            )
            .await
            .expect("unrelated workspace exact retry")
            .0;
        assert_eq!(
            serde_json::to_vec(&second_retry).expect("second retry bytes"),
            serde_json::to_vec(&second_result).expect("second original bytes")
        );
        assert_eq!(
            import_receipt_identity(&service.store, &second_result.workspace).await,
            Some(second_receipt_before)
        );

        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_workspace_runtime),
                    (SELECT COUNT(*) FROM coordination_events),
                    (SELECT COUNT(*) FROM coordination_import_receipts)",
                Vec::<Value>::new(),
            )
            .await
            .expect("isolated purge state query");
        let row = rows
            .next()
            .await
            .expect("isolated purge state row")
            .expect("isolated purge state");
        assert_eq!(
            (0..3)
                .map(|index| row.get::<i64>(index).expect("isolated state count"))
                .collect::<Vec<_>>(),
            [2, 2, 2]
        );
    }

    async fn p04_c01_t03_prompt(
        service: &CoordinationService,
        repository: &SubmitRepository,
        path: &str,
        format: ReadFormat,
    ) -> CallToolResult {
        service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: path.to_owned(),
                    format: Some(format),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("coordinator prompt")
    }

    async fn p04_c01_t03_caller_failure(
        service: &CoordinationService,
        metadata: CallerMetadata,
    ) -> ToolFailure {
        let before = service.store.event_count().await.expect("events before");
        let failure = match service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: None,
                }),
                metadata,
            )
            .await
        {
            Ok(_) => panic!("caller resolution must fail"),
            Err(error) => error.into_failure(),
        };
        assert_eq!(
            service.store.event_count().await.expect("events after"),
            before,
            "caller-resolution failure mutated coordination state"
        );
        failure
    }

    #[tokio::test]
    async fn p04_c01_t03_linked_worktrees_share_full_provenance_and_repositories_do_not() {
        let first = SubmitRepository::new();
        first.write_policy(include_bytes!("../../.surgeist/checks.json"));
        first.commit_all("first repository");
        let linked = first.add_worktree();
        let second = SubmitRepository::new();
        second.write_policy(include_bytes!("../../.surgeist/checks.json"));
        second.commit_all("second repository");

        let primary = caller_workspace(&first.canonical_path()).await;
        let linked_caller = caller_workspace(&linked).await;
        let distinct = caller_workspace(&second.canonical_path()).await;

        assert_eq!(primary.workspace_key(), linked_caller.workspace_key());
        assert_ne!(primary.workspace_key(), distinct.workspace_key());
        assert_eq!(primary.workspace_key().len(), 76);
        assert!(
            primary
                .workspace_key()
                .strip_prefix("repo-sha256:")
                .is_some_and(|hex| hex.len() == 64
                    && hex
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
        );

        first.remove_worktree(&linked);
    }

    #[tokio::test]
    async fn p04_c01_t03_full_key_collision_is_corrupt_and_display_label_is_not_authority() {
        let (repository, service, _workspace_id, _project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let events_before = service.store.event_count().await.expect("events before");

        assert_ne!(caller.display_label(), caller.workspace_key());
        assert!(matches!(
            service
                .store
                .workspace_for_key(caller.display_label())
                .await,
            Err(LifecycleError::Model(_))
        ));
        let status = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("workspace status")
            .structured_content
            .expect("structured workspace status");
        let serialized = serde_json::to_string(&status).expect("status JSON");
        assert_eq!(status["workspace"]["workspace_key"], caller.workspace_key());
        assert!(!serialized.contains(caller.display_label()));

        let colliding_repository = SubmitRepository::new();
        colliding_repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        colliding_repository.commit_all("colliding identity");
        let colliding_caller = caller_workspace(&colliding_repository.canonical_path()).await;
        let connection = service
            .store
            .database
            .connect()
            .expect("collision connection");
        connection
            .sql_execute(
                "UPDATE coordination_workspace_runtime
                 SET canonical_repository = ?
                 WHERE provenance_key = ?",
                vec![
                    Value::Text(colliding_caller.repository_directory().as_str().to_owned()),
                    Value::Text(caller.workspace_key().to_owned()),
                ],
            )
            .await
            .expect("seed same-key/different-identity corruption");
        assert!(matches!(
            service
                .store
                .workspace_for_repository(caller.repository_directory().as_str())
                .await,
            Err(LifecycleError::Corrupt(_))
        ));
        assert_eq!(
            service.store.event_count().await.expect("events after"),
            events_before,
            "authority reads must not append events"
        );
    }

    #[tokio::test]
    async fn p04_c01_t03_caller_failures_are_stable_and_have_no_state_effect() {
        let service = p04_c01_t03_service().await;
        let missing =
            p04_c01_t03_caller_failure(&service, CallerMetadata::without_turn_metadata()).await;
        assert_eq!(
            (missing.code, missing.retryable),
            ("workspace_unavailable", true)
        );

        let empty =
            p04_c01_t03_caller_failure(&service, CallerMetadata::with_workspaces(json!({}))).await;
        assert_eq!(
            (empty.code, empty.retryable),
            ("workspace_unavailable", true)
        );

        let ambiguous = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::with_workspaces(json!({
                "/tmp/one": {},
                "/tmp/two": {}
            })),
        )
        .await;
        assert_eq!(
            (ambiguous.code, ambiguous.retryable),
            ("workspace_ambiguous", true)
        );

        let malformed = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::with_workspaces(json!({
                "/tmp/not-details": false
            })),
        )
        .await;
        assert_eq!(
            (malformed.code, malformed.retryable),
            ("workspace_untrusted", false)
        );

        let relative = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::with_workspaces(json!({
                "relative/worktree": {}
            })),
        )
        .await;
        assert_eq!(
            (relative.code, relative.retryable),
            ("workspace_untrusted", false)
        );

        let non_git = std::env::temp_dir().join(format!(
            "surgeist-agent-non-git-worktree-{}",
            uuid::Uuid::now_v7()
        ));
        fs::create_dir(&non_git).expect("non-Git worktree");
        let non_git_failure = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::for_worktree(
                &non_git.canonicalize().expect("canonical non-Git worktree"),
            ),
        )
        .await;
        fs::remove_dir_all(&non_git).expect("remove non-Git worktree");
        assert_eq!(
            (non_git_failure.code, non_git_failure.retryable),
            ("workspace_untrusted", false)
        );

        let bare = std::env::temp_dir().join(format!(
            "surgeist-agent-bare-worktree-{}",
            uuid::Uuid::now_v7()
        ));
        let bare_output = Command::new("git")
            .args(["init", "--bare"])
            .arg(&bare)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("initialize bare repository");
        assert!(bare_output.status.success());
        let bare_failure = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::for_worktree(&bare.canonicalize().expect("canonical bare repository")),
        )
        .await;
        fs::remove_dir_all(&bare).expect("remove bare repository");
        assert_eq!(
            (bare_failure.code, bare_failure.retryable),
            ("workspace_untrusted", false)
        );

        let detached_repository = SubmitRepository::new();
        detached_repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        detached_repository.commit_all("detached caller");
        git(&detached_repository.root, &["checkout", "--detach"]);
        let detached = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::for_worktree(&detached_repository.canonical_path()),
        )
        .await;
        assert_eq!(
            (detached.code, detached.retryable),
            ("workspace_untrusted", false)
        );

        let missing_head_repository = SubmitRepository::new();
        let missing_head = p04_c01_t03_caller_failure(
            &service,
            CallerMetadata::for_worktree(&missing_head_repository.canonical_path()),
        )
        .await;
        assert_eq!(
            (missing_head.code, missing_head.retryable),
            ("workspace_untrusted", false)
        );

        let unavailable_path = std::env::temp_dir().join(format!(
            "surgeist-agent-missing-worktree-{}",
            uuid::Uuid::now_v7()
        ));
        let transient =
            p04_c01_t03_caller_failure(&service, CallerMetadata::for_worktree(&unavailable_path))
                .await;
        assert_eq!(
            (transient.code, transient.retryable),
            ("backend_error", true)
        );

        for failure in [
            missing,
            empty,
            ambiguous,
            malformed,
            relative,
            non_git_failure,
            bare_failure,
            detached,
            missing_head,
            transient,
        ] {
            let value = serde_json::to_value(failure).expect("failure JSON");
            assert!(value.get("path").is_none());
            assert!(value.get("expected_generation").is_none());
            assert!(value.get("observed_generation").is_none());
            assert!(value.get("actor_workspace").is_none());
            assert!(value.get("target_workspace").is_none());
        }
    }

    #[tokio::test]
    async fn p04_c01_t03_coordinator_prompt_wraps_creation_context_and_status_cursor() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let action =
            return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller)
                .await;
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("coordinator checkout");

        let prompt = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("coordinator prompt")
            .structured_content
            .expect("prompt JSON");
        assert!(prompt.get("prompt").is_some());
        let creation = prompt
            .get("creation_context")
            .and_then(serde_json::Value::as_object)
            .expect("eligible coordinator creation context");
        assert_eq!(
            creation
                .get("target_workspace")
                .and_then(serde_json::Value::as_str),
            Some(caller.workspace_key())
        );

        let expected_cursor = {
            let connection = service.store.database.connect().expect("cursor connection");
            let mut rows = connection
                .sql_query(
                    "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                    vec![Value::Text(workspace_id.to_string())],
                )
                .await
                .expect("cursor query");
            u64::try_from(
                rows.next()
                    .await
                    .expect("cursor row")
                    .expect("active cursor")
                    .get::<i64>(0)
                    .expect("cursor value"),
            )
            .expect("nonnegative cursor")
        };
        assert_eq!(
            creation
                .get("expected_workspace_cursor")
                .and_then(serde_json::Value::as_u64),
            Some(expected_cursor)
        );

        let status = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("parentless status")
            .structured_content
            .expect("status JSON");
        assert_eq!(status["workspace"]["cursor"], expected_cursor);
        assert_eq!(status["workspace"]["workspace_key"], caller.workspace_key());
        assert!(status["workspace"].get("workspace_id").is_none());
        assert!(status["workspace"].get("incarnation").is_none());

        let unmapped = p04_c01_t03_service().await;
        let unmapped_json = unmapped
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("unmapped parentless status")
            .structured_content
            .expect("unmapped status JSON");
        assert_eq!(unmapped_json["workspace"]["registered"], false);
        assert!(unmapped_json["workspace"]["cursor"].is_null());
        assert_eq!(
            unmapped_json["workspace"]["workspace_key"],
            caller.workspace_key()
        );
        let unmapped_compact = unmapped
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Summary),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("compact unmapped status")
            .content[0]
            .as_text()
            .expect("compact status text")
            .text
            .clone();
        assert!(unmapped_compact.contains("registered=false cursor=-"));
        assert!(unmapped_compact.contains(caller.workspace_key()));
        assert_eq!(
            unmapped.store.event_count().await.expect("unmapped events"),
            0
        );
    }

    #[tokio::test]
    async fn p04_c01_t03_high_cardinality_prompt_filters_unrelated_authorities_before_bound() {
        let service = p04_c01_t03_service().await;
        let project = HierarchyPath::parse("P02").expect("project");
        let mut repositories = Vec::with_capacity(257);
        let mut authority_keys = BTreeSet::new();
        let mut authorized_assignment = None;
        let mut authorized_workspace_id = None;
        let mut authorized_provenance = None;

        for index in 0..257 {
            let repository = SubmitRepository::new();
            repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
            repository.commit_all("accepted policy");
            let caller = caller_workspace(&repository.canonical_path()).await;
            assert!(
                authority_keys.insert(caller.workspace_key().to_owned()),
                "repository authority must be distinct"
            );
            let workspace_id = service
                .create_test_project(&caller)
                .await
                .expect("workspace");
            import_submit_project_with_entries(
                &service,
                &workspace_id,
                &project,
                bootstrap_entries(),
                &caller,
            )
            .await;
            service
                .store
                .register_git_worktree(&workspace_id, &project, repository.canonical_path())
                .await
                .expect("Git worktree");
            service
                .store
                .start_project_lifecycle(&workspace_id, &project)
                .await
                .expect("lifecycle");
            let action =
                return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller)
                    .await;
            let assignment = service
                .checkout_action(action, &caller)
                .await
                .expect("coordinator checkout");

            if index == 256 {
                authorized_assignment = Some(assignment);
                authorized_workspace_id = Some(workspace_id);
                authorized_provenance = Some(caller.provenance_key().clone());
            }
            repositories.push(repository);
        }
        assert_eq!(authority_keys.len(), 257);

        let assignment = authorized_assignment.expect("authorized assignment");
        let workspace_id = authorized_workspace_id.expect("authorized workspace");
        let provenance = authorized_provenance.expect("authorized provenance");
        let repository = repositories.last().expect("authorized repository");
        let caller = caller_workspace(&repository.canonical_path()).await;
        assert_eq!(caller.provenance_key(), &provenance);
        let expected_cursor = {
            let connection = service.store.database.connect().expect("cursor connection");
            let mut rows = connection
                .sql_query(
                    "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                    vec![Value::Text(workspace_id.to_string())],
                )
                .await
                .expect("cursor query");
            rows.next()
                .await
                .expect("cursor row")
                .expect("cursor exists")
                .get::<i64>(0)
                .expect("cursor value")
        };

        let prompt = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(caller.worktree_root()),
            )
            .await
            .expect("authorized high-cardinality prompt")
            .structured_content
            .expect("prompt JSON");

        assert_eq!(
            prompt["prompt"]["path"].as_str(),
            Some(assignment.path.as_str())
        );
        assert_eq!(
            prompt["prompt"]["context_digest"].as_str(),
            Some(assignment.context_digest.as_str())
        );
        assert_eq!(
            prompt["prompt"]["repository_basis"]["repository_root"].as_str(),
            Some(caller.repository_directory().as_str())
        );
        assert_eq!(
            prompt["prompt"]["repository_basis"]["worktree_root"].as_str(),
            Some(caller.observation().worktree_root().as_str())
        );
        assert_eq!(
            prompt["creation_context"]["authorization"]["path"].as_str(),
            Some(assignment.path.as_str())
        );
        assert_eq!(
            prompt["creation_context"]["authorization"]["generation"].as_u64(),
            Some(assignment.generation)
        );
        assert_eq!(
            prompt["creation_context"]["authorization"]["context_digest"].as_str(),
            Some(assignment.context_digest.as_str())
        );
        assert_eq!(
            prompt["creation_context"]["target_workspace"].as_str(),
            Some(provenance.as_str())
        );
        assert_eq!(
            prompt["creation_context"]["expected_workspace_cursor"].as_i64(),
            Some(expected_cursor)
        );
    }

    #[tokio::test]
    async fn p04_c01_t03_live_cursor_refresh_preserves_authorization_and_stale_prompt_fails() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let action =
            return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller)
                .await;
        let action_id = action.action_id.clone();
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("coordinator checkout");

        let first = p04_c01_t03_prompt(&service, &repository, &assignment.path, ReadFormat::Json)
            .await
            .structured_content
            .expect("first prompt JSON");
        let first_context = first["creation_context"].clone();
        let authorization = first_context["authorization"].clone();
        let first_cursor = first_context["expected_workspace_cursor"]
            .as_u64()
            .expect("first target cursor");
        let reference_path =
            HierarchyPath::parse(&assignment.path).expect("authorization reference path");
        let reference_context = ContextDigest::parse(
            authorization["context_digest"]
                .as_str()
                .expect("authorization context"),
        )
        .expect("canonical authorization context");
        let descendant_parent =
            HierarchyPath::parse("P02/I01").expect("authorized descendant parent");
        let resolved = service
            .store
            .resolve_coordinator_create_authorization(
                crate::coordination::lifecycle::CoordinatorCreateResolutionRequest {
                    actor_provenance: caller.provenance_key(),
                    actor_repository: caller.repository_directory(),
                    actor_worktree: caller.observation().worktree_root(),
                    target_workspace_id: &workspace_id,
                    reference_path: &reference_path,
                    reference_generation: authorization["generation"]
                        .as_u64()
                        .expect("authorization generation"),
                    reference_context: &reference_context,
                    parent: &descendant_parent,
                    expected_cursor: WorkspaceAllocationCursor::new(first_cursor)
                        .expect("first cursor"),
                },
            )
            .await
            .expect("descendant creation authority");
        assert_eq!(resolved.parent_path, descendant_parent);
        assert_ne!(
            resolved.parent_entity_id,
            resolved.frozen.authorized_scope_id
        );
        assert_eq!(
            resolved.actor().workspace_id,
            resolved.target().workspace_id
        );

        p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Cursor Refresh",
            first_cursor,
            Some(CoordinatorCreateReference {
                path: authorization["path"]
                    .as_str()
                    .expect("authorization path")
                    .to_owned(),
                generation: authorization["generation"]
                    .as_u64()
                    .expect("authorization generation"),
                context_digest: authorization["context_digest"]
                    .as_str()
                    .expect("authorization context")
                    .to_owned(),
            }),
        )
        .await
        .expect("advance allocation cursor");
        assert!(matches!(
            service
                .store
                .resolve_coordinator_create_authorization(
                    crate::coordination::lifecycle::CoordinatorCreateResolutionRequest {
                        actor_provenance: caller.provenance_key(),
                        actor_repository: caller.repository_directory(),
                        actor_worktree: caller.observation().worktree_root(),
                        target_workspace_id: &workspace_id,
                        reference_path: &reference_path,
                        reference_generation: authorization["generation"]
                            .as_u64()
                            .expect("authorization generation"),
                        reference_context: &reference_context,
                        parent: &resolved.parent_path,
                        expected_cursor: WorkspaceAllocationCursor::new(first_cursor)
                            .expect("stale cursor"),
                    },
                )
                .await,
            Err(LifecycleError::StaleGeneration {
                expected,
                observed
            }) if expected == first_cursor && observed == first_cursor + 1
        ));

        let second = p04_c01_t03_prompt(&service, &repository, &assignment.path, ReadFormat::Json)
            .await
            .structured_content
            .expect("second prompt JSON");
        assert_eq!(second["creation_context"]["authorization"], authorization);
        assert_eq!(
            second["prompt"]["context_digest"],
            first["prompt"]["context_digest"]
        );
        assert_eq!(
            second["creation_context"]["expected_workspace_cursor"],
            first_cursor + 1
        );

        let compact =
            p04_c01_t03_prompt(&service, &repository, &assignment.path, ReadFormat::Summary)
                .await
                .content[0]
                .as_text()
                .expect("compact prompt")
                .text
                .clone();
        assert!(compact.contains(&format!(
            "- authorization.path: {}",
            authorization["path"].as_str().expect("authorization path")
        )));
        assert!(compact.contains(&format!(
            "- authorization.context_digest: {}",
            authorization["context_digest"]
                .as_str()
                .expect("authorization digest")
        )));
        assert!(compact.contains(&format!("- target_workspace: {}", caller.workspace_key())));
        assert!(compact.contains(&format!(
            "- expected_workspace_cursor: {}",
            first_cursor + 1
        )));

        service
            .submit(
                CoordinatorSubmitRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    outcome: SubmissionOutcome::Blocked,
                    summary: Some("waiting".into()),
                },
                &caller,
            )
            .await
            .expect("block coordinator assignment");
        let blocked = p04_c01_t03_prompt(&service, &repository, &assignment.path, ReadFormat::Json)
            .await
            .structured_content
            .expect("blocked prompt JSON");
        assert!(blocked["creation_context"].is_null());

        let connection = service.store.database.connect().expect("stale connection");
        connection
            .sql_execute(
                "UPDATE coordination_action_projection
                 SET invalidated_sequence = 999
                 WHERE action_id = ?",
                vec![Value::Text(action_id)],
            )
            .await
            .expect("invalidate assignment");
        let events_before = service
            .store
            .event_count()
            .await
            .expect("events before stale read");
        let error = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("stale coordinator prompt");
        match error {
            ToolError::Authority(failure) => {
                assert_eq!(failure.failure.code, "authorization_denied");
                assert_eq!(
                    failure.failure.path.as_deref(),
                    Some(assignment.path.as_str())
                );
                assert_eq!(
                    failure.actor_workspace.as_ref(),
                    Some(caller.provenance_key())
                );
                assert!(failure.target_workspace.is_none());
            }
            other => panic!("unexpected stale-prompt error: {other:?}"),
        }
        assert_eq!(
            service
                .store
                .event_count()
                .await
                .expect("events after stale read"),
            events_before
        );
    }

    #[tokio::test]
    async fn p04_c01_t03_same_and_cross_workspace_authority_are_exact_and_ambiguity_is_denied() {
        let (actor_repository, service, actor_workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let actor = caller_workspace(&actor_repository.canonical_path()).await;
        let same_action = return_imported_candidate_for_authoring(
            &service,
            &actor_workspace_id,
            &project,
            &actor,
        )
        .await;
        let same_assignment = service
            .checkout_action(same_action, &actor)
            .await
            .expect("same-workspace checkout");
        let same_snapshot = service
            .store
            .coordinator_prompt_snapshot(
                actor.provenance_key(),
                actor.repository_directory(),
                actor.observation().worktree_root(),
                &actor_workspace_id,
                &project,
            )
            .await
            .expect("same-workspace prompt snapshot");
        let same_authorization = same_snapshot
            .creation_authorization
            .expect("same-workspace creation authority");
        assert_eq!(
            same_authorization.actor().workspace_id,
            same_authorization.target().workspace_id
        );
        assert_eq!(
            same_authorization.actor().incarnation,
            same_authorization.target().incarnation
        );
        assert_eq!(
            same_authorization.actor().provenance_key,
            same_authorization.target().provenance_key
        );

        let target_repository = SubmitRepository::new();
        target_repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        target_repository.commit_all("target repository");
        let target = caller_workspace(&target_repository.canonical_path()).await;
        let target_workspace_id = service
            .create_test_project(&target)
            .await
            .expect("target workspace");
        let linked_actor_worktree = actor_repository.add_worktree();
        let cross_actor = caller_workspace(&linked_actor_worktree).await;
        import_submit_project_with_entries(
            &service,
            &target_workspace_id,
            &project,
            bootstrap_entries(),
            &cross_actor,
        )
        .await;
        service
            .store
            .start_project_lifecycle_in(
                &target_workspace_id,
                &project,
                cross_actor.provenance_key(),
            )
            .await
            .expect("target lifecycle");
        let cross_action = return_imported_candidate_for_authoring(
            &service,
            &target_workspace_id,
            &project,
            &cross_actor,
        )
        .await;
        let cross_assignment = service
            .checkout_action(cross_action, &cross_actor)
            .await
            .expect("cross-workspace checkout");

        let ambiguous_target_repository = SubmitRepository::new();
        ambiguous_target_repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        ambiguous_target_repository.commit_all("ambiguous target repository");
        let ambiguous_target =
            caller_workspace(&ambiguous_target_repository.canonical_path()).await;
        let ambiguous_workspace_id = service
            .create_test_project(&ambiguous_target)
            .await
            .expect("ambiguous target workspace");
        import_submit_project_with_entries(
            &service,
            &ambiguous_workspace_id,
            &project,
            bootstrap_entries(),
            &cross_actor,
        )
        .await;
        let connection = service
            .store
            .database
            .connect()
            .expect("worktree transfer connection");
        connection
            .sql_execute(
                "DELETE FROM coordination_git_worktrees WHERE workspace_id = ?",
                vec![Value::Text(target_workspace_id.to_string())],
            )
            .await
            .expect("release synthetic cross-workspace registration");
        service
            .store
            .start_project_lifecycle_in(
                &ambiguous_workspace_id,
                &project,
                cross_actor.provenance_key(),
            )
            .await
            .expect("ambiguous target lifecycle");
        let ambiguous_action = return_imported_candidate_for_authoring(
            &service,
            &ambiguous_workspace_id,
            &project,
            &cross_actor,
        )
        .await;
        service
            .checkout_action(ambiguous_action, &cross_actor)
            .await
            .expect("ambiguous cross-workspace checkout");

        let ambiguous = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: project.to_string(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&linked_actor_worktree),
            )
            .await
            .expect_err("ambiguous actor assignments");
        assert_eq!(
            ambiguous.into_failure().code,
            "authorization_denied",
            "multiple matching frozen assignments must not be selected by order"
        );

        service
            .store
            .purge_workspace(&ambiguous_workspace_id)
            .await
            .expect("remove ambiguous foreign binding");
        let cross_snapshot = service
            .store
            .coordinator_prompt_snapshot(
                cross_actor.provenance_key(),
                cross_actor.repository_directory(),
                cross_actor.observation().worktree_root(),
                &target_workspace_id,
                &project,
            )
            .await
            .expect("cross-workspace prompt snapshot");
        let cross_authorization = cross_snapshot
            .creation_authorization
            .expect("cross-workspace creation authority");
        assert_ne!(
            cross_authorization.actor().workspace_id,
            cross_authorization.target().workspace_id
        );
        assert_ne!(
            cross_authorization.actor().incarnation,
            cross_authorization.target().incarnation
        );
        assert_eq!(
            cross_authorization.actor().provenance_key,
            cross_actor.provenance_key().clone()
        );
        assert_eq!(
            cross_authorization.target().provenance_key,
            target.provenance_key().clone()
        );

        let public = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: cross_assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&linked_actor_worktree),
            )
            .await
            .expect("public cross-workspace prompt")
            .structured_content
            .expect("cross-workspace prompt JSON");
        assert_eq!(
            public["creation_context"]["target_workspace"],
            target.workspace_key()
        );
        assert_eq!(
            public["prompt"]["repository_basis"]["repository_root"],
            cross_actor.repository_directory().as_str()
        );
        let public_json = serde_json::to_string(&public).expect("public cross-workspace JSON");
        assert!(!public_json.contains(target.display_label()));
        assert!(!public_json.contains(cross_actor.display_label()));
        assert_ne!(
            same_assignment.context_digest,
            cross_assignment.context_digest
        );
        actor_repository.remove_worktree(&linked_actor_worktree);
    }

    #[tokio::test]
    async fn p04_c01_t03_frozen_authority_digest_mismatch_is_corrupt_ledger() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let action =
            return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller)
                .await;
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("coordinator checkout");
        let connection = service.store.database.connect().expect("frozen connection");
        let mut rows = connection
            .sql_query(
                "SELECT context.assignment_id, context.repository_basis_json
                 FROM coordination_role_assignment_context context
                 JOIN coordination_action_projection action
                   ON action.assignment_id = context.assignment_id
                 WHERE context.target_path = ?
                   AND action.lifecycle_stage = 'authored_planning'
                   AND action.invalidated_sequence IS NULL",
                vec![Value::Text(assignment.path.clone())],
            )
            .await
            .expect("frozen context query");
        let row = rows
            .next()
            .await
            .expect("frozen row")
            .expect("stored frozen context");
        let assignment_id = row.get::<String>(0).expect("assignment ID");
        let mut stored: serde_json::Value =
            serde_json::from_str(&row.get::<String>(1).expect("stored authority JSON"))
                .expect("stored authority object");
        stored["authority"]["generation"] = json!(assignment.generation + 1);
        connection
            .sql_execute(
                "UPDATE coordination_role_assignment_context
                 SET repository_basis_json = ?
                 WHERE assignment_id = ?",
                vec![
                    Value::Text(serde_json::to_string(&stored).expect("tampered authority JSON")),
                    Value::Text(assignment_id),
                ],
            )
            .await
            .expect("tamper frozen authority");
        let error = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("tampered frozen authority");
        match error {
            ToolError::Authority(failure) => {
                assert_eq!(failure.failure.code, "corrupt_ledger");
                assert!(!failure.failure.retryable);
                assert_eq!(
                    failure.actor_workspace.as_ref(),
                    Some(caller.provenance_key())
                );
            }
            other => panic!("unexpected frozen-authority error: {other:?}"),
        }
    }

    #[test]
    fn p04_c01_t03_public_reexports_help_and_inline_closed_schemas_are_final() {
        fn assert_public_type<T>() {}
        fn has_cursor_bounds(schema: &serde_json::Value) -> bool {
            match schema {
                serde_json::Value::Object(object) => {
                    (object.get("minimum").and_then(serde_json::Value::as_u64) == Some(0)
                        && object.get("maximum").and_then(serde_json::Value::as_u64)
                            == Some(9_223_372_036_854_775_807))
                        || object.values().any(has_cursor_bounds)
                }
                serde_json::Value::Array(values) => values.iter().any(has_cursor_bounds),
                _ => false,
            }
        }
        fn assert_every_object_is_closed(schema: &serde_json::Value) {
            match schema {
                serde_json::Value::Object(object) => {
                    if object.get("type").and_then(serde_json::Value::as_str) == Some("object")
                        && object.contains_key("properties")
                    {
                        assert_eq!(
                            object.get("additionalProperties"),
                            Some(&serde_json::Value::Bool(false)),
                            "open object schema: {schema}"
                        );
                    }
                    for value in object.values() {
                        assert_every_object_is_closed(value);
                    }
                }
                serde_json::Value::Array(values) => {
                    for value in values {
                        assert_every_object_is_closed(value);
                    }
                }
                _ => {}
            }
        }

        assert_public_type::<crate::CoordinatorPromptRequest>();
        assert_public_type::<crate::CoordinatorPromptResult>();
        assert_public_type::<crate::CoordinatorCreationContext>();
        assert_public_type::<crate::CoordinatorCreateReference>();
        assert_public_type::<crate::WorkspaceProvenanceKey>();
        assert_public_type::<crate::WorkspaceDisplayLabel>();

        let provenance =
            crate::WorkspaceProvenanceKey::parse(format!("repo-sha256:{}", "a".repeat(64)))
                .expect("public provenance parser");
        assert_eq!(provenance.as_str().len(), 76);
        assert!(crate::WorkspaceProvenanceKey::parse("example-123456789abc").is_err());

        let prompt_help = CoordinationService::describe_tool(ToolName::CoordinatorPrompt)
            .expect("coordinator prompt descriptor");
        let prompt_tool = prompt_help.tool();
        assert!(prompt_help.compact().contains("byte-stable"));
        assert!(prompt_help.compact().contains("expected_workspace_cursor"));
        assert!(
            prompt_tool
                .description
                .as_deref()
                .is_some_and(|description| description.contains("creation context"))
        );

        let input = serde_json::Value::Object(prompt_tool.input_schema.as_ref().clone());
        assert_closed_schema(&input, "coordinator_prompt input");
        assert_eq!(input["additionalProperties"], false);
        assert_eq!(
            input["properties"]
                .as_object()
                .expect("prompt input properties")
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["format".into(), "path".into()])
        );

        let output = serde_json::Value::Object(
            prompt_tool
                .output_schema
                .as_ref()
                .expect("coordinator prompt output schema")
                .as_ref()
                .clone(),
        );
        assert_closed_schema(&output, "coordinator_prompt output");
        assert_every_object_is_closed(&output);
        assert_eq!(output["additionalProperties"], false);
        assert_eq!(
            output["required"]
                .as_array()
                .expect("prompt required fields")
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["creation_context", "prompt"])
        );
        let creation =
            object_schema_with_property(&output["properties"]["creation_context"], "authorization")
                .expect("creation context object");
        assert_eq!(creation["additionalProperties"], false);
        let reference =
            object_schema_with_property(&creation["properties"]["authorization"], "path")
                .expect("authorization reference object");
        assert_eq!(reference["additionalProperties"], false);
        assert!(has_cursor_bounds(
            &creation["properties"]["expected_workspace_cursor"]
        ));
        let target = &creation["properties"]["target_workspace"];
        assert_eq!(
            target.get("pattern").and_then(serde_json::Value::as_str),
            Some("^repo-sha256:[0-9a-f]{64}$")
        );

        let status_help = CoordinationService::describe_tool(ToolName::CoordinatorStatus)
            .expect("coordinator status descriptor");
        assert!(
            status_help
                .compact()
                .contains("project-creation allocation cursor")
        );
        let status_output = serde_json::Value::Object(
            status_help
                .tool()
                .output_schema
                .as_ref()
                .expect("status output schema")
                .as_ref()
                .clone(),
        );
        assert_every_object_is_closed(&status_output);
        assert!(has_cursor_bounds(
            &status_output["properties"]["workspace"]["properties"]["cursor"]
        ));
    }

    fn required_git_policy(ids: &[&str], roles: &[&str], stages: &[&str]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema": 1,
            "checks": ids
                .iter()
                .map(|id| serde_json::json!({
                    "id": id,
                    "provider": {
                        "kind": "git_integrity",
                        "operation": "ancestry"
                    },
                    "roles": roles,
                    "stages": stages,
                    "disposition": "required",
                    "working_directory": {
                        "kind": "repository_root"
                    },
                    "timeout_ms": 1000,
                    "output_limit_bytes": 1024
                }))
                .collect::<Vec<_>>()
        }))
        .expect("required Git policy")
    }

    fn failing_required_policy() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema": 1,
            "checks": [{
                "id": "required-cargo-test",
                "provider": {
                    "kind": "cargo",
                    "operation": "test",
                    "target": {
                        "kind": "library"
                    },
                    "profile": "dev",
                    "offline": true,
                    "locked": true,
                    "deny_warnings": false,
                    "forbid_unsafe": false,
                    "lint_levels": []
                },
                "roles": ["worker"],
                "stages": ["implementation"],
                "disposition": "required",
                "working_directory": {
                    "kind": "repository_root"
                },
                "timeout_ms": 1000,
                "output_limit_bytes": 4096
            }]
        }))
        .expect("failing required policy")
    }

    async fn register_dashboard_workspace(
        store: &CoordinationStore,
        workspace_key: &str,
        project_path: &str,
        worktree_root: &Path,
    ) -> WorkspaceId {
        let canonical_repository =
            CanonicalRepositoryRoot::normalize(worktree_root.to_string_lossy())
                .expect("canonical dashboard repository");
        let mut retired = Vec::new();
        if project_path == "P02" {
            retired.push(("P01", "archived"));
        }
        let packet = crate::coordination::bootstrap_tests::strict_packet(
            project_path,
            vec![
                crate::coordination::bootstrap_tests::project_entry(project_path),
                (
                    format!("initiatives/{project_path}-I01-dashboard.md"),
                    format!(
                        "# {project_path}/I01 Dashboard\n\n## 01. Objective\n\n\
                         Exercise dashboard focus.\n"
                    )
                    .into_bytes(),
                ),
            ],
            retired,
        );
        let command = NormalizedBootstrapImport::for_caller(
            CommandId::generate(),
            WorkspaceAllocationCursor::ZERO,
            packet,
            Title::normalize(format!("Workspace {workspace_key}")).expect("workspace title"),
            WorkspaceDisplayLabel::parse(workspace_key).expect("workspace display label"),
            WorkspaceProvenanceKey::for_repository(&canonical_repository),
            canonical_repository,
        );
        let workspace_id = command.workspace_id().clone();
        store
            .execute(&NormalizedCommand::BootstrapImport(command))
            .await
            .expect("dashboard workspace import");
        workspace_id
    }

    async fn register_dashboard_project(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project_path: &str,
        worktree_root: &Path,
    ) {
        let cursor = store
            .core_workspace_cursor(workspace_id)
            .await
            .expect("workspace cursor");
        let canonical_repository =
            CanonicalRepositoryRoot::normalize(worktree_root.to_string_lossy())
                .expect("canonical dashboard repository");
        store
            .execute(&NormalizedCommand::BootstrapImport(
                NormalizedBootstrapImport::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    cursor,
                    crate::coordination::bootstrap_tests::strict_packet(
                        project_path,
                        vec![crate::coordination::bootstrap_tests::project_entry(
                            project_path,
                        )],
                        Vec::new(),
                    ),
                    canonical_repository,
                ),
            ))
            .await
            .expect("dashboard project import");
    }

    #[tokio::test]
    async fn concurrent_repository_initialization_returns_one_bound_workspace() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let service = CoordinationService::from_store(
            store.clone(),
            CoordinationServiceConfig {
                dashboard: DashboardInfo {
                    dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                    binding: "127.0.0.1:1".into(),
                    local_only: true,
                },
            },
        )
        .expect("coordination service");
        let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical worktree");
        let caller = caller_workspace(&worktree_root).await;

        let barrier = Arc::new(Barrier::new(18));
        let mut initializers = Vec::new();
        for _ in 0..17 {
            let service = service.clone();
            let caller = caller.clone();
            let barrier = Arc::clone(&barrier);
            initializers.push(tokio::spawn(async move {
                barrier.wait().await;
                service.create_test_project(&caller).await
            }));
        }
        barrier.wait().await;
        let mut workspace_ids = Vec::new();
        for initializer in initializers {
            workspace_ids.push(
                initializer
                    .await
                    .expect("initializer join")
                    .expect("workspace initialization"),
            );
        }

        assert!(workspace_ids.windows(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(
            store.snapshot().await.expect("snapshot").workspaces().len(),
            1
        );
        assert_eq!(store.event_count().await.expect("event count"), 1);
        let runtime = store
            .workspace_for_repository(caller.repository_directory().as_str())
            .await
            .expect("runtime read")
            .expect("runtime binding");
        assert_eq!(runtime.workspace_id(), &workspace_ids[0]);
    }

    #[tokio::test]
    async fn dashboard_open_scopes_widget_url_to_configured_non_first_workspace() {
        const WORKSPACE_KEY: &str = "target +/%?&=ß";

        let store = CoordinationStore::open_memory().await.expect("store");
        let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical worktree");
        let alternate_root = worktree_root
            .join("src")
            .canonicalize()
            .expect("alternate root");
        register_dashboard_workspace(&store, "alpha", "P01", &alternate_root).await;
        let caller = caller_workspace(&worktree_root).await;
        register_dashboard_workspace(
            &store,
            WORKSPACE_KEY,
            "P02",
            Path::new(caller.repository_directory().as_str()),
        )
        .await;
        let server = DashboardServer::bind(
            store.clone(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        )
        .await
        .expect("dashboard");
        let dashboard = server.info();
        let service = CoordinationService::from_store(
            store.clone(),
            CoordinationServiceConfig {
                dashboard: dashboard.clone(),
            },
        )
        .expect("coordination service");
        let expected_url = format!(
            "{}?workspace={}&project=P02&path=P02",
            dashboard.dashboard_url,
            encode_query_value(caller.workspace_key())
        );

        let structured = service
            .dashboard_open(
                Parameters(OpenDashboardRequest {
                    path: None,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect("structured dashboard output");
        assert!(structured.content.is_empty());
        assert_eq!(
            structured.structured_content,
            Some(json!({
                "dashboard": {
                    "dashboard_url": expected_url,
                    "binding": dashboard.binding,
                    "local_only": dashboard.local_only,
                },
                "project_path": "P02",
            }))
        );

        let summary = service
            .dashboard_open(
                Parameters(OpenDashboardRequest {
                    path: None,
                    format: Some(crate::ReadFormat::Summary),
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect("summary dashboard output");
        assert_eq!(
            summary.content[0].as_text().expect("summary text").text,
            format!("[Open coordination dashboard]({expected_url})\nlocal_only=true project=P02\n")
        );

        let snapshot = CoordinationCommandBoundary::new(store)
            .snapshot()
            .await
            .expect("dashboard snapshot");
        assert!(
            snapshot
                .workspaces
                .iter()
                .all(|workspace| { workspace.workspace_key.starts_with("repo-sha256:") })
        );
        let restored_workspace = snapshot
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_key == caller.workspace_key())
            .expect("scoped workspace");
        assert_eq!(restored_workspace.projects[0].path, "P02");
        assert_eq!(
            expected_url.rsplit_once("path=").map(|(_, path)| path),
            Some("P02")
        );
    }

    #[tokio::test]
    async fn dashboard_open_requires_unambiguous_exact_focus() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical worktree");
        let caller = caller_workspace(&worktree_root).await;
        let workspace_id = register_dashboard_workspace(
            &store,
            "multi-project",
            "P02",
            Path::new(caller.repository_directory().as_str()),
        )
        .await;
        register_dashboard_project(
            &store,
            &workspace_id,
            "P03",
            Path::new(caller.repository_directory().as_str()),
        )
        .await;
        let dashboard = DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        };
        let service = CoordinationService::from_store(
            store,
            CoordinationServiceConfig {
                dashboard: dashboard.clone(),
            },
        )
        .expect("coordination service");

        let error = service
            .dashboard_open(
                Parameters(OpenDashboardRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect_err("multiple projects require focus");
        assert_eq!(
            error.into_failure().message,
            "dashboard path is required when the caller workspace has multiple projects"
        );

        let opened = service
            .dashboard_open(
                Parameters(OpenDashboardRequest {
                    path: Some("P02/I01".into()),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect("focused dashboard");
        let expected_url = format!(
            "{}?workspace={}&project=P02&path=P02%2FI01",
            dashboard.dashboard_url,
            encode_query_value(caller.workspace_key())
        );
        assert_eq!(
            opened.structured_content,
            Some(json!({
                "dashboard": {
                    "dashboard_url": expected_url,
                    "binding": dashboard.binding,
                    "local_only": true,
                },
                "project_path": "P02",
            }))
        );

        let error = service
            .dashboard_open(
                Parameters(OpenDashboardRequest {
                    path: Some("P99".into()),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect_err("unknown focus");
        assert_eq!(
            error.into_failure().message,
            "canonical project path is not registered"
        );
    }

    #[tokio::test]
    async fn dashboard_open_preserves_bare_loopback_url_for_empty_plane() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let server = DashboardServer::bind(
            store.clone(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        )
        .await
        .expect("dashboard");
        let dashboard = server.info();
        let service = CoordinationService::from_store(
            store,
            CoordinationServiceConfig {
                dashboard: dashboard.clone(),
            },
        )
        .expect("coordination service");

        let opened = service
            .dashboard_open(
                Parameters(OpenDashboardRequest {
                    path: None,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(Path::new(env!("CARGO_MANIFEST_DIR"))),
            )
            .await
            .expect("dashboard output");
        assert_eq!(
            opened.structured_content,
            Some(json!({
                "dashboard": dashboard,
                "project_path": null,
            }))
        );
    }

    #[tokio::test]
    async fn coordinator_status_without_path_never_registers_the_caller_workspace() {
        let store = CoordinationStore::open_memory().await.expect("store");
        let service = CoordinationService::from_store(
            store.clone(),
            CoordinationServiceConfig {
                dashboard: DashboardInfo {
                    dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                    binding: "127.0.0.1:1".into(),
                    local_only: true,
                },
            },
        )
        .expect("coordination service");
        let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical worktree");
        let caller = caller_workspace(&worktree_root).await;
        let before_events = store.event_count().await.expect("event count");

        let compact = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: None,
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect("compact workspace discovery")
            .content
            .first()
            .and_then(|content| content.as_text())
            .expect("compact workspace discovery text")
            .text
            .clone();
        assert!(compact.contains("registered=false cursor=-"));

        let result = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&worktree_root),
            )
            .await
            .expect("workspace discovery")
            .structured_content
            .expect("structured workspace discovery");
        assert_eq!(result["workspace"]["registered"], false);
        assert_eq!(result["workspace"]["workspace_key"], caller.workspace_key());
        assert_eq!(result["workspace"]["project_paths"], json!([]));
        assert!(result["scope"].is_null());
        assert_eq!(
            store.event_count().await.expect("event count after read"),
            before_events
        );
        assert_eq!(
            table_count(&store, "coordination_workspace_runtime").await,
            0
        );
    }

    #[tokio::test]
    async fn service_rejects_non_loopback_dashboard_url() {
        let error = CoordinationService::open_memory(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://example.com/dashboard".into(),
                binding: "127.0.0.1:4317".into(),
                local_only: true,
            },
        })
        .await
        .expect_err("non-loopback dashboard URL must be rejected");
        assert_eq!(
            error.to_string(),
            "dashboard information must be a canonical loopback binding"
        );
    }

    #[test]
    fn bootstrap_project_folder_is_confined_to_caller_plans() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical repository");
        let accepted = canonical_project_folder(&root, "plans/P02-coordination-plane")
            .expect("committed project folder");
        assert_eq!(accepted.parent(), Some(root.join("plans").as_path()));

        let outside = std::env::temp_dir().join(format!(
            "surgeist-bootstrap-outside-{}",
            uuid::Uuid::now_v7()
        ));
        fs::create_dir(&outside).expect("outside folder");
        let rejected = canonical_project_folder(&root, &outside.to_string_lossy())
            .expect_err("outside project folder");
        fs::remove_dir(&outside).expect("remove outside folder");
        assert_eq!(
            rejected.into_failure().message,
            "bootstrap project folder must be a direct child of caller plans/"
        );
    }

    async fn publication_service() -> (CoordinationService, CallerWorkspace) {
        let store = CoordinationStore::open_memory().await.expect("store");
        let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .expect("canonical worktree");
        let caller = caller_workspace(&worktree_root).await;
        let workspace_id = store
            .import_test_packet(
                crate::coordination::bootstrap_tests::strict_packet(
                    "P02",
                    vec![crate::coordination::bootstrap_tests::project_entry("P02")],
                    vec![("P01", "archived")],
                ),
                caller.repository_directory().clone(),
            )
            .await
            .expect("publication project import");
        let project = HierarchyPath::parse("P02").expect("project");
        store
            .start_project_lifecycle(&workspace_id, &project)
            .await
            .expect("lifecycle");
        CoordinationCommandBoundary::new(store.clone())
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: "P02".into(),
                    expected_generation: 0,
                    document_operations: vec![DocumentEditInput::Insert {
                        parent_section_id: None,
                        ordinal: 1,
                        heading: "Purpose".into(),
                        body: "Publication parity".into(),
                        section_kind: SectionKindInput::Purpose,
                    }],
                    dependency_operations: Vec::new(),
                },
            )
            .await
            .expect("document edit");
        let service = CoordinationService::from_store(
            store,
            CoordinationServiceConfig {
                dashboard: DashboardInfo {
                    dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                    binding: "127.0.0.1:1".into(),
                    local_only: true,
                },
            },
        )
        .expect("coordination service");
        (service, caller)
    }

    #[tokio::test]
    async fn unpublished_project_author_action_compiles_before_first_revision() {
        let repository = SubmitRepository::new();
        repository.write_policy(include_bytes!("../../.surgeist/checks.json"));
        repository.commit_all("accepted policy");
        let repository_path = repository.canonical_path();
        let service = CoordinationService::open_memory(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        })
        .await
        .expect("service");
        let created =
            p04_c01_t06_create(&service, &repository, None, "Unpublished project", 0, None)
                .await
                .expect("project creation");
        assert_eq!(created.path, "P01");
        service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: None,
                }),
                caller_metadata(&repository_path),
            )
            .await
            .expect("project start");
        let caller = caller_workspace(&repository_path).await;
        let project = HierarchyPath::parse("P01").expect("project");
        let workspace_id = service
            .resolve_workspace(&caller, &project)
            .await
            .expect("workspace");
        let action = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("author action");

        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("unpublished author checkout");

        assert_eq!(assignment.path, "P01");
        assert_eq!(assignment.stage, LifecycleStageInput::AuthoredPlanning);
        assert_eq!(assignment.role, CoordinationRole::Coordinator.into());
    }

    async fn dashboard_publication(
        service: &CoordinationService,
        workspace_key: &str,
        expected_generation: u64,
    ) -> String {
        let server = DashboardServer::bind(
            service.store.clone(),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        )
        .await
        .expect("dashboard");
        let address: SocketAddr = server.info().binding.parse().expect("dashboard address");
        let body = serde_json::json!({
            "path": "P02",
            "expected_generation": expected_generation
        })
        .to_string();
        let raw = format!(
            "POST /api/coordinator/publish-revision?workspace={}&project=P02 HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            workspace_key,
            body.len()
        );
        let mut stream = TcpStream::connect(address).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("request");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.expect("response");
        String::from_utf8(response).expect("UTF-8 response")
    }

    #[tokio::test]
    async fn mcp_and_http_document_publication_have_exact_success_parity() {
        let (mcp_service, mcp_caller) = publication_service().await;
        let mcp_result = mcp_service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::DocumentRevision {
                        path: "P02".into(),
                        expected_generation: 1,
                    },
                },
                &mcp_caller,
            )
            .await
            .expect("MCP publication");
        let (http_service, http_caller) = publication_service().await;
        let response = dashboard_publication(&http_service, http_caller.workspace_key(), 1).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
        let body = response.split_once("\r\n\r\n").expect("HTTP response").1;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(body).expect("HTTP result"),
            serde_json::to_value(mcp_result).expect("MCP result")
        );
    }

    #[tokio::test]
    async fn mcp_and_http_document_publication_have_exact_stale_generation_parity() {
        let (mcp_service, mcp_caller) = publication_service().await;
        let mcp_failure = mcp_service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::DocumentRevision {
                        path: "P02".into(),
                        expected_generation: 0,
                    },
                },
                &mcp_caller,
            )
            .await
            .expect_err("stale MCP publication")
            .into_failure();
        let (http_service, http_caller) = publication_service().await;
        let response = dashboard_publication(&http_service, http_caller.workspace_key(), 0).await;
        assert!(response.starts_with("HTTP/1.1 409 Conflict\r\n"));
        let body = response.split_once("\r\n\r\n").expect("HTTP response").1;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(body).expect("HTTP failure"),
            serde_json::to_value(mcp_failure).expect("MCP failure")
        );
    }

    #[tokio::test]
    async fn router_schemas_are_inlined_closed_and_truthfully_annotated() {
        let service = CoordinationService::open_memory(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        })
        .await
        .expect("coordination service");
        assert_eq!(service.routed_tool_names(), {
            let mut names = ToolName::ALL
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            names.sort();
            names
        });
        for (name, route) in &service.tool_router.map {
            let name_text: &str = name.as_ref();
            assert_closed_schema(
                &serde_json::Value::Object(route.attr.input_schema.as_ref().clone()),
                name_text,
            );
            if let Some(output) = &route.attr.output_schema {
                assert_closed_schema(
                    &serde_json::Value::Object(output.as_ref().clone()),
                    name_text,
                );
            }
            let annotations = route.attr.annotations.as_ref().expect("annotations");
            let role_read = matches!(
                name_text,
                "coordinator_prompt"
                    | "coordinator_status"
                    | "worker_prompt"
                    | "worker_verify"
                    | "reviewer_prompt"
                    | "reviewer_verify"
                    | "document_read"
                    | "document_search"
                    | "git_evidence"
                    | "commit_validate"
                    | "dashboard_open"
                    | "tool_help"
            );
            assert_eq!(annotations.read_only_hint, Some(role_read), "{name_text}");
            assert_eq!(
                annotations.open_world_hint,
                Some(name_text == "coordinator_publish")
            );
            assert_eq!(
                annotations.destructive_hint,
                Some(matches!(
                    name_text,
                    "coordinator_publish"
                        | "coordinator_generate"
                        | "admin_correct"
                        | "admin_purge"
                )),
                "{name_text}"
            );
        }

        let route = service
            .tool_router
            .map
            .get("coordinator_edit")
            .expect("coordinator_edit route");
        let schema = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
        assert!(schema.pointer("/properties/create").is_none());
        assert_eq!(
            object_property_names(&schema),
            BTreeSet::from([
                "dependency_operations",
                "document_operations",
                "expected_generation",
                "path",
            ])
        );

        let publish = service
            .tool_router
            .map
            .get("coordinator_publish")
            .expect("coordinator_publish route");
        let publish_schema = serde_json::Value::Object(publish.attr.input_schema.as_ref().clone());
        assert_eq!(
            discriminator_values(&publish_schema, "operation"),
            BTreeSet::from([
                "document_revision",
                "planning_snapshot",
                "publication_attestation",
                "publication_prepare",
            ])
        );
    }

    #[tokio::test]
    async fn tool_help_reads_the_exact_finalized_router_descriptor() {
        let service = CoordinationService::open_memory(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        })
        .await
        .expect("coordination service");
        let expected = service
            .tool_router
            .map
            .get(ToolName::CoordinatorPublish.as_str())
            .expect("registered route")
            .attr
            .clone();

        let complete = service
            .tool_help(Parameters(ToolHelpRequest {
                tool: ToolName::CoordinatorPublish,
                format: Some(ReadFormat::Json),
            }))
            .await
            .expect("complete help");
        assert_eq!(
            complete.structured_content,
            Some(serde_json::to_value(&expected).expect("serialized route"))
        );
        assert!(complete.content.is_empty());

        let compact = service
            .tool_help(Parameters(ToolHelpRequest {
                tool: ToolName::CoordinatorPublish,
                format: None,
            }))
            .await
            .expect("compact help");
        assert!(compact.structured_content.is_none());
        let compact = compact
            .content
            .first()
            .and_then(|content| content.as_text())
            .expect("compact text");
        assert!(compact.text.contains("coordinator_publish"));
        assert!(compact.text.contains("expected_generation"));
        assert!(compact.text.contains("publication_attestation"));
    }

    #[tokio::test]
    async fn newer_planning_snapshot_rejects_submit_before_role_or_git_mutation() {
        let (_repository, service, workspace_id, project, assignment) =
            stale_submit_fixture().await;
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before stale submit");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        let spans_before = table_count(&service.store, "coordination_git_spans").await;
        publish_duplicate_snapshot(&service.store, &workspace_id, &project).await;
        let result = submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await;
        assert!(result.is_err(), "stale assignment was submitted");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after stale submit"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            spans_before
        );
        assert_eq!(
            service
                .store
                .current_action_for_request(
                    &workspace_id,
                    &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                    assignment.generation,
                    &ContextDigest::parse(assignment.context_digest.clone()).expect("context"),
                )
                .await
                .expect("assignment remains current")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
    }

    #[tokio::test]
    async fn p04_c01_t05_promotion_restarts_only_changed_assignment_and_dependency_closure() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;

        let first = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("first implementation");
        assert_eq!(first.target_path.to_string(), "P02/I01/S01/C01/T01");
        let first_assignment = service
            .checkout_action(first, &caller)
            .await
            .expect("first checkout");
        repository.commit_source_change();
        submit_outcome(&service, &first_assignment, SubmissionOutcome::Completed)
            .await
            .expect("first completion");
        let first_review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("first task review");
        let first_review_assignment = service
            .checkout_action(first_review, &caller)
            .await
            .expect("first review checkout");
        submit_outcome(
            &service,
            &first_review_assignment,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("first review completion");
        submit_outcome(
            &service,
            &first_review_assignment,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("first review acceptance");

        let second = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("second implementation");
        let second_before = second.action_id.clone();
        let accepted_snapshot = second
            .planning_snapshot_id
            .as_ref()
            .expect("accepted planning basis")
            .to_string();
        let second_assignment = service
            .checkout_action(second, &caller)
            .await
            .expect("second checkout");
        let accepted_render = service
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .expect("accepted project render");
        assert!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("second reservation")
                .is_some()
        );
        let accepted_first_before =
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await;
        let snapshot = revise_document_and_publish_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
            "Revised second task objective.",
        )
        .await;
        assert_eq!(
            service
                .store
                .render_project_candidate(&workspace_id, &project)
                .await
                .expect("candidate does not replace accepted render"),
            accepted_render
        );

        assert_eq!(
            service
                .store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("interrupted status")
                .scope
                .expect("scoped status")
                .lifecycle_stage,
            LifecycleStageInput::PlanningReview
        );
        assert_eq!(
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await,
            accepted_first_before
        );
        assert!(!action_is_invalidated(&service.store, &second_before).await);
        assert!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("preserved second reservation")
                .is_some()
        );
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: second_assignment.path.clone(),
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("candidate review freezes the accepted-basis worker prompt");
        let second_during_review = active_action(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await;
        assert_eq!(second_during_review.0, 1);
        assert_eq!(second_during_review.1, "checked_out");
        assert_eq!(
            second_during_review.2.as_deref(),
            Some(accepted_snapshot.as_str())
        );

        let planning_review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("replacement planning review");
        assert_eq!(planning_review.stage, LifecycleStage::PlanningReview);
        assert_eq!(planning_review.generation, 2);
        let review_worktree = repository.add_worktree();
        service
            .store
            .register_git_worktree(&workspace_id, &project, &review_worktree)
            .await
            .expect("review worktree registration");
        let review_caller = caller_workspace(&review_worktree).await;
        let planning_assignment = service
            .checkout_action(planning_review, &review_caller)
            .await
            .expect("replacement planning checkout");
        submit_outcome(&service, &planning_assignment, SubmissionOutcome::Completed)
            .await
            .expect("replacement planning completion");
        submit_outcome(&service, &planning_assignment, SubmissionOutcome::Accepted)
            .await
            .expect("replacement planning acceptance");
        assert!(action_is_invalidated(&service.store, &second_before).await);
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("released second reservation"),
            None
        );
        assert!(
            service
                .worker_prompt(
                    Parameters(PromptRequest {
                        path: second_assignment.path,
                        format: Some(crate::ReadFormat::Json),
                    }),
                    CallerMetadata::without_turn_metadata(),
                )
                .await
                .is_err()
        );
        let second_after = active_action(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await;
        assert_eq!(second_after.0, 2);
        assert_eq!(second_after.1, "pending");
        assert_eq!(second_after.2.as_deref(), Some(snapshot.as_str()));
        assert_ne!(
            service
                .store
                .render_project_candidate(&workspace_id, &project)
                .await
                .expect("promoted project render"),
            accepted_render
        );
        let resumed = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("resumed implementation");
        assert_eq!(resumed.target_path.to_string(), "P02/I01/S01/C01/T02");
        assert_eq!(resumed.generation, 2);

        let before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before rebuild");
        service
            .store
            .rebuild_projections()
            .await
            .expect("rebuild projections");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after rebuild"),
            before_rebuild
        );
        repository.remove_worktree(&review_worktree);
    }

    #[tokio::test]
    async fn p04_c01_t05_new_candidate_child_waits_for_clean_replacement_promotion() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let (author, creation) =
            p04_c01_t06_authoring_context(&service, &repository, &workspace_id, &project).await;

        let snapshot = create_task_and_publish_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
            "Added Task",
            creation,
        )
        .await;

        assert!(
            !active_action_exists(
                &service.store,
                &workspace_id,
                "P02/I01/S01/C01/T02",
                "implement",
            )
            .await
        );
        submit_outcome(&service, &author, SubmissionOutcome::Completed)
            .await
            .expect("author completion");
        submit_outcome(&service, &author, SubmissionOutcome::Accepted)
            .await
            .expect("author acceptance");

        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("new snapshot review");
        assert_eq!(review.stage, LifecycleStage::PlanningReview);
        let assignment = service
            .checkout_action(review, &caller)
            .await
            .expect("new snapshot review checkout");
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("new snapshot review completion");
        submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
            .await
            .expect("new snapshot review acceptance");
        let added = active_action(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await;
        assert_eq!(added.0, 1);
        assert_eq!(added.1, "pending");
        assert_eq!(added.2.as_deref(), Some(snapshot.as_str()));
        let resumed = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("first existing task remains next");
        assert_eq!(resumed.target_path.to_string(), "P02/I01/S01/C01/T01");
        let role_before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before post-candidate replay");
        service
            .store
            .rebuild_projections()
            .await
            .expect("post-candidate authoring replay");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after post-candidate replay"),
            role_before_rebuild
        );
        assert!(
            !active_action_exists(
                &service.store,
                &workspace_id,
                "P02/I01/S01/C01/T03",
                "implement",
            )
            .await
        );
    }

    #[tokio::test]
    async fn revised_snapshot_rolls_back_core_role_and_reservation_together() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("implementation");
        let action_id = worker.action_id.clone();
        let assignment = service
            .checkout_action(worker, &caller)
            .await
            .expect("implementation checkout");
        let revisions = prepare_revised_document_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
            "A replacement objective that must roll back.",
        )
        .await;
        let prior_snapshot = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("prior snapshot")
            .snapshot_id()
            .to_string();
        let prior_role = service
            .store
            .role_projection_bytes()
            .await
            .expect("prior role projection");
        let prior_cursor = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("prior core cursor");
        let prior_reservation = service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("prior reservation");
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute_batch(
                "CREATE TRIGGER fail_planning_proposal
                 BEFORE INSERT ON coordination_role_events
                 WHEN NEW.command_kind = 'planning_snapshot_proposed'
                 BEGIN
                     SELECT RAISE(ABORT, 'forced planning proposal failure');
                 END;",
            )
            .await
            .expect("failure trigger");

        let result = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions: revisions.clone(),
                    },
                },
                &caller,
            )
            .await;
        assert!(
            result.is_err(),
            "forced planning proposal unexpectedly succeeded"
        );
        connection
            .sql_execute_batch("DROP TRIGGER fail_planning_proposal;")
            .await
            .expect("drop failure trigger");
        assert_eq!(
            service
                .store
                .latest_snapshot(&workspace_id, &project)
                .await
                .expect("snapshot after rollback")
                .snapshot_id()
                .to_string(),
            prior_snapshot
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after rollback"),
            prior_role
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("core cursor after rollback"),
            prior_cursor
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("reservation after rollback"),
            prior_reservation
        );
        assert!(!action_is_invalidated(&service.store, &action_id).await);
        assert!(
            service
                .worker_prompt(
                    Parameters(PromptRequest {
                        path: assignment.path,
                        format: Some(crate::ReadFormat::Json),
                    }),
                    CallerMetadata::without_turn_metadata(),
                )
                .await
                .is_ok()
        );

        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions,
                    },
                },
                &caller,
            )
            .await
            .expect("retry after rollback");
    }

    #[tokio::test]
    async fn project_start_replay_rejects_a_foreign_candidate_basis() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (_repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
        let foreign_snapshot_id = super::super::domain::PlanningSnapshotId::generate();
        let foreign_digest = super::super::sha256::digest_hex(b"foreign project snapshot");
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES (?, ?, 'P99', ?, 99999)",
                vec![
                    Value::Text(foreign_snapshot_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(foreign_digest.clone()),
                ],
            )
            .await
            .expect("foreign project snapshot");
        let assignments_before = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments before foreign start replay");
        let basis_before = planning_basis(&service.store, &workspace_id, &project).await;
        tamper_role_event_payload(&service.store, "project_started", |payload| {
            payload["candidate_snapshot"] = serde_json::json!({
                "id": foreign_snapshot_id.to_string(),
                "digest": foreign_digest,
            });
            payload["actions"][0]["planning_snapshot_id"] =
                serde_json::json!(foreign_snapshot_id.to_string());
            payload["actions"][0]["planning_snapshot_digest"] =
                payload["candidate_snapshot"]["digest"].clone();
        })
        .await;

        let replay_error = service
            .store
            .rebuild_projections()
            .await
            .expect_err("foreign project candidate must fail start replay");
        assert!(
            replay_error.to_string().contains("unknown snapshot basis"),
            "unexpected foreign candidate error: {replay_error}"
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignments after foreign start replay"),
            assignments_before
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before
        );
    }

    #[tokio::test]
    async fn authored_planning_rejects_a_distinct_nested_candidate() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let initial_basis = planning_basis(&service.store, &workspace_id, &project).await;
        let initial_snapshot = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("initial snapshot");
        let initial_revisions = initial_snapshot
            .revisions()
            .iter()
            .map(|(_, revision)| revision.to_string())
            .collect::<Vec<_>>();

        let retry = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions: initial_revisions,
                    },
                },
                &caller,
            )
            .await
            .expect_err("an active candidate rejects even an identical proposal")
            .into_failure();
        assert!(retry.message.contains("planning candidate under review"));
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            initial_basis
        );

        let replacement_revisions = prepare_revised_document_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
            "A distinct candidate cannot replace authored planning.",
        )
        .await;
        let core_before = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor before nested candidate");
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before nested candidate");
        let nested = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions: replacement_revisions.clone(),
                    },
                },
                &caller,
            )
            .await
            .expect_err("distinct authored candidate must be rejected");
        assert!(
            nested
                .into_failure()
                .message
                .contains("already has a planning candidate")
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("core cursor after nested candidate"),
            core_before
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after nested candidate"),
            role_before
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            initial_basis
        );

        let cursor = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("nested replay snapshot cursor");
        service
            .store
            .execute(&NormalizedCommand::PublishSnapshot(
                NormalizedPublishSnapshot::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    cursor,
                    project.clone(),
                    replacement_revisions
                        .iter()
                        .map(|revision| RevisionPath::parse(revision).expect("revision path"))
                        .collect(),
                )
                .expect("nested replay snapshot command"),
            ))
            .await
            .expect("stored nested replay snapshot");
        let nested_snapshot = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("stored nested replay snapshot");
        append_role_event_payload(
            &service.store,
            &workspace_id,
            "planning_snapshot_proposed",
            &project,
            serde_json::json!({
                "event": "planning_snapshot_proposed",
                "project_path": project.to_string(),
                "accepted_snapshot": null,
                "candidate_snapshot": {
                    "id": nested_snapshot.snapshot_id().to_string(),
                    "digest": nested_snapshot.digest().as_str(),
                },
                "interrupted_stage": "authored_planning",
                "planning_review": null,
                "lifecycle_advance": null,
            }),
        )
        .await;
        let assignments_before_replay = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments before nested replay");
        let basis_before_replay = planning_basis(&service.store, &workspace_id, &project).await;
        let replay_error = service
            .store
            .rebuild_projections()
            .await
            .expect_err("nested authored candidate must fail replay");
        assert!(
            replay_error
                .to_string()
                .contains("planning candidate proposal is nested"),
            "unexpected nested replay error: {replay_error}"
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignments after nested replay"),
            assignments_before_replay
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before_replay
        );
    }

    #[tokio::test]
    async fn returned_candidate_preserves_accepted_execution_and_rejects_nested_publication() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, three_independent_task_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let first_worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("accepted-basis implementation");
        let first_assignment = service
            .checkout_action(first_worker, &caller)
            .await
            .expect("first implementation checkout");
        repository.commit_source_change();
        submit_outcome(&service, &first_assignment, SubmissionOutcome::Completed)
            .await
            .expect("first implementation completion");
        let first_review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("first task review");
        let first_review_assignment = service
            .checkout_action(first_review, &caller)
            .await
            .expect("first task review checkout");
        submit_outcome(
            &service,
            &first_review_assignment,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("first task review completion");
        submit_outcome(
            &service,
            &first_review_assignment,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("first task review acceptance");

        let worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("second accepted-basis implementation");
        let worker_action_id = worker.action_id.clone();
        let worker_assignment = service
            .checkout_action(worker, &caller)
            .await
            .expect("second implementation checkout");
        let worker_reservation = service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation")
            .expect("active worker reservation");
        let accepted_before = planning_basis(&service.store, &workspace_id, &project).await;
        let finding_id = record_planning_finding(
            &service.store,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
        )
        .await;
        let protected_evidence_before =
            protected_evidence_bytes(&service.store, &workspace_id).await;
        let revisions = prepare_revised_document_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
            "Candidate objective that will be returned.",
        )
        .await;
        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions,
                    },
                },
                &caller,
            )
            .await
            .expect("candidate proposal");
        let proposed = planning_basis(&service.store, &workspace_id, &project).await;
        assert_eq!(proposed.0, accepted_before.0);
        assert!(proposed.1.is_some());
        assert_eq!(proposed.2.as_deref(), Some("implementation"));
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("preserved worker reservation"),
            Some(worker_reservation.clone())
        );
        let review_before_rebuild = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate review before rebuild");
        assert_eq!(review_before_rebuild.stage, LifecycleStage::PlanningReview);
        let role_before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("active candidate projection before rebuild");
        service
            .store
            .rebuild_projections()
            .await
            .expect("active candidate replay");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("active candidate projection after rebuild"),
            role_before_rebuild
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            proposed
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after active candidate replay"),
            Some(worker_reservation.clone())
        );
        assert_eq!(
            service
                .store
                .next_action(&workspace_id, &project)
                .await
                .expect("candidate review after rebuild"),
            review_before_rebuild
        );
        let frozen_role = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before frozen worker submissions");
        let verification_count =
            table_count(&service.store, "coordination_verification_runs").await;
        for outcome in [SubmissionOutcome::Returned, SubmissionOutcome::Completed] {
            let failure = submit_outcome(&service, &worker_assignment, outcome)
                .await
                .expect_err("accepted-basis submission must freeze during candidate review")
                .into_failure();
            assert!(
                failure.message.contains("planning candidate under review"),
                "unexpected frozen-submission failure: {}",
                failure.message
            );
        }
        let verification_failure = service
            .coordinator_verify(
                Parameters(VerifyRequest {
                    path: worker_assignment.path.clone(),
                    generation: worker_assignment.generation,
                    context_digest: worker_assignment.context_digest.clone(),
                    check_ids: None,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("persisted worker verification must freeze during candidate review")
            .into_failure();
        assert!(
            verification_failure
                .message
                .contains("planning candidate under review"),
            "unexpected frozen-verification failure: {}",
            verification_failure.message
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after frozen worker submissions"),
            frozen_role
        );
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            verification_count
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after frozen submissions"),
            Some(worker_reservation.clone())
        );
        assert_eq!(
            protected_evidence_bytes(&service.store, &workspace_id).await,
            protected_evidence_before
        );
        let accepted_before_guards =
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01").await;
        let third_dependencies_before =
            action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03").await;
        let role_before_guards = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before candidate mutation guards");
        let dependency_error = service
            .store
            .edit_action_dependencies(
                &workspace_id,
                &HierarchyPath::parse("P02/I01/S01/C01/T03").expect("third task path"),
                1,
                vec![HierarchyPath::parse("P02/I01/S01/C01/T01").expect("dependency task path")],
                Vec::new(),
            )
            .await
            .expect_err("candidate review must freeze dependency edits");
        assert!(matches!(
            dependency_error,
            LifecycleError::PlanningCandidateActive(_)
        ));
        let reopen_error = service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ReopenAccepted {
                        path: first_review_assignment.path.clone(),
                        generation: first_review_assignment.generation,
                        context_digest: first_review_assignment.context_digest.clone(),
                        reason: "candidate review must freeze accepted correction".into(),
                    },
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .err()
            .expect("candidate review must freeze accepted reopening")
            .into_failure();
        assert!(
            reopen_error.message.contains("planning candidate"),
            "unexpected candidate correction failure: {}",
            reopen_error.message
        );
        let finding_error = service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ResolveFinding {
                        path: worker_assignment.path.clone(),
                        generation: worker_assignment.generation,
                        context_digest: worker_assignment.context_digest.clone(),
                        finding_id: finding_id.clone(),
                        reason: "candidate review must freeze accepted finding resolution".into(),
                    },
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .err()
            .expect("candidate review must freeze accepted finding resolution")
            .into_failure();
        assert!(
            finding_error.message.contains("planning candidate"),
            "unexpected candidate finding failure: {}",
            finding_error.message
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after candidate mutation guards"),
            role_before_guards
        );
        assert_eq!(
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01",).await,
            accepted_before_guards
        );
        assert_eq!(
            action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03",).await,
            third_dependencies_before
        );

        let nested_revisions = prepare_revised_document_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T02",
            "A second candidate must not replace the active candidate.",
        )
        .await;
        let core_before_nested = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor before nested proposal");
        let role_before_nested = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before nested proposal");
        let nested = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions: nested_revisions,
                    },
                },
                &caller,
            )
            .await
            .expect_err("nested planning candidate must be rejected");
        let nested = nested.into_failure();
        assert!(
            nested.message.contains("already has a planning candidate"),
            "unexpected nested-candidate failure: {}",
            nested.message
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("core cursor after nested proposal"),
            core_before_nested
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after nested proposal"),
            role_before_nested
        );

        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate review");
        let review_worktree = repository.add_worktree();
        service
            .store
            .register_git_worktree(&workspace_id, &project, &review_worktree)
            .await
            .expect("candidate review worktree");
        let review_caller = caller_workspace(&review_worktree).await;
        let review_assignment = service
            .checkout_action(review, &review_caller)
            .await
            .expect("candidate review checkout");
        let review_reservation = service
            .store
            .active_git_reservation(&workspace_id, &review_worktree)
            .await
            .expect("review reservation")
            .expect("active review reservation");
        let role_before_return_failure = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before return failure");
        let basis_before_return_failure =
            planning_basis(&service.store, &workspace_id, &project).await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute_batch(
                "CREATE TRIGGER fail_planning_return
                 BEFORE INSERT ON coordination_role_events
                 WHEN NEW.command_kind = 'planning_snapshot_returned'
                 BEGIN
                     SELECT RAISE(ABORT, 'forced planning return failure');
                 END;",
            )
            .await
            .expect("return failure trigger");
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect_err("forced planning return must fail");
        connection
            .sql_execute_batch("DROP TRIGGER fail_planning_return;")
            .await
            .expect("drop return failure trigger");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after return failure"),
            role_before_return_failure
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before_return_failure
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("review reservation after return failure"),
            Some(review_reservation)
        );
        let review_path = HierarchyPath::parse(&review_assignment.path).expect("review path");
        let review_context =
            ContextDigest::parse(review_assignment.context_digest.clone()).expect("review context");
        assert_eq!(
            service
                .store
                .current_action_for_request(
                    &workspace_id,
                    &review_path,
                    review_assignment.generation,
                    &review_context,
                )
                .await
                .expect("review remains current after return failure")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect("candidate review return");
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("review reservation after return"),
            None
        );

        assert_eq!(
            service
                .store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("resumed lifecycle")
                .scope
                .expect("scoped status")
                .lifecycle_stage,
            LifecycleStageInput::AuthoredPlanning
        );
        let returned = planning_basis(&service.store, &workspace_id, &project).await;
        assert_eq!(returned.0, accepted_before.0);
        assert_eq!(returned.1, None);
        assert_eq!(returned.2, None);
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert_eq!(
            active_action(
                &service.store,
                &workspace_id,
                "P02/I01/S01/C01/T02",
                "implement",
            )
            .await
            .1,
            "checked_out"
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after return"),
            Some(worker_reservation)
        );
        assert_eq!(
            protected_evidence_bytes(&service.store, &workspace_id).await,
            protected_evidence_before
        );
        assert!(finding_is_current(&service.store, &finding_id).await);
        assert_eq!(
            accepted_action_ids(&service.store, &workspace_id, "P02/I01/S01/C01/T01",).await,
            accepted_before_guards
        );
        assert_eq!(
            action_dependencies(&service.store, &workspace_id, "P02/I01/S01/C01/T03",).await,
            third_dependencies_before
        );
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: worker_assignment.path,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("accepted-basis worker is interrupted during authored correction");
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect_err("returned candidate result must be stale");

        let before_rebuild = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before returned replay");
        service
            .store
            .rebuild_projections()
            .await
            .expect("returned candidate replay");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after returned replay"),
            before_rebuild
        );
        let assignments_before_corrupt_rebuild = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments before corrupt return replay");
        let basis_before_corrupt_rebuild =
            planning_basis(&service.store, &workspace_id, &project).await;
        tamper_role_event_payload(&service.store, "planning_snapshot_returned", |payload| {
            payload["discarded_action_ids"]
                .as_array_mut()
                .expect("discarded action array")
                .push(serde_json::json!(worker_action_id));
        })
        .await;
        let replay_error = service
            .store
            .rebuild_projections()
            .await
            .expect_err("tampered return closure must fail replay");
        assert!(
            replay_error
                .to_string()
                .contains("returned planning candidate discard set is invalid"),
            "unexpected corrupt-return replay error: {replay_error}"
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignments after corrupt return replay"),
            assignments_before_corrupt_rebuild
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before_corrupt_rebuild
        );
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        repository.remove_worktree(&review_worktree);
    }

    #[tokio::test]
    async fn p04_c05_t05_admin_planning_review_return_is_atomic_and_replays_deterministically() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("accepted-basis implementation");
        let worker_action_id = worker.action_id.clone();
        let _worker_assignment = service
            .checkout_action(worker, &caller)
            .await
            .expect("accepted-basis implementation checkout");
        let worker_reservation = service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation")
            .expect("active worker reservation");
        revise_document_and_publish_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
            "Candidate objective for an administrative review retry.",
        )
        .await;
        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate planning review");
        let review_worktree = repository.add_worktree();
        service
            .store
            .register_git_worktree(&workspace_id, &project, &review_worktree)
            .await
            .expect("candidate review worktree");
        let review_caller = caller_workspace(&review_worktree).await;
        let review_assignment = service
            .checkout_action(review, &review_caller)
            .await
            .expect("candidate review checkout");
        let review_reservation = service
            .store
            .active_git_reservation(&workspace_id, &review_worktree)
            .await
            .expect("review reservation")
            .expect("active review reservation");

        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before failed administrative return");
        let assignments_before = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignment projection before failed administrative return");
        let basis_before = planning_basis(&service.store, &workspace_id, &project).await;
        let lifecycle_cursor_before = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("lifecycle cursor before failed administrative return");
        let allocation_cursor_before = service
            .store
            .workspace_cursor(&workspace_id)
            .await
            .expect("allocation cursor before failed administrative return");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute_batch(
                "CREATE TRIGGER fail_admin_planning_review_return
                 BEFORE INSERT ON coordination_role_events
                 WHEN NEW.command_kind = 'assignment_transitioned'
                 BEGIN
                     SELECT RAISE(ABORT, 'forced administrative planning review return failure');
                 END;",
            )
            .await
            .expect("administrative return failure trigger");

        service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ReturnAssignment {
                        path: review_assignment.path.clone(),
                        generation: review_assignment.generation,
                        context_digest: review_assignment.context_digest.clone(),
                        reason: "retry only the candidate reviewer".into(),
                    },
                }),
                caller_metadata(&review_worktree),
            )
            .await
            .err()
            .expect("forced administrative planning review return must fail");
        connection
            .sql_execute_batch("DROP TRIGGER fail_admin_planning_review_return;")
            .await
            .expect("drop administrative return failure trigger");

        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after failed administrative return"),
            role_before
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignment projection after failed administrative return"),
            assignments_before
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("lifecycle cursor after failed administrative return"),
            lifecycle_cursor_before
        );
        assert_eq!(
            service
                .store
                .workspace_cursor(&workspace_id)
                .await
                .expect("allocation cursor after failed administrative return"),
            allocation_cursor_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("review reservation after failed administrative return"),
            Some(review_reservation.clone())
        );
        let review_path = HierarchyPath::parse(&review_assignment.path).expect("review path");
        let review_context =
            ContextDigest::parse(&review_assignment.context_digest).expect("review context digest");
        assert_eq!(
            service
                .store
                .current_action_for_request(
                    &workspace_id,
                    &review_path,
                    review_assignment.generation,
                    &review_context,
                )
                .await
                .expect("checked-out review after failed administrative return")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after failed administrative return"),
            Some(worker_reservation.clone())
        );

        service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ReturnAssignment {
                        path: review_assignment.path.clone(),
                        generation: review_assignment.generation,
                        context_digest: review_assignment.context_digest.clone(),
                        reason: "retry only the candidate reviewer".into(),
                    },
                }),
                caller_metadata(&review_worktree),
            )
            .await
            .expect("atomic administrative planning review return");
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("released review reservation"),
            None
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before
        );
        assert_eq!(
            service
                .store
                .workspace_cursor(&workspace_id)
                .await
                .expect("allocation cursor after successful administrative return"),
            allocation_cursor_before
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("lifecycle cursor after successful administrative return"),
            lifecycle_cursor_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before + 1
        );
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after successful administrative return"),
            Some(worker_reservation)
        );
        assert!(
            !active_action_exists(
                &service.store,
                &workspace_id,
                &project.to_string(),
                "author"
            )
            .await
        );

        let retry = service
            .coordinator_next(
                Parameters(PathRequest {
                    path: project.to_string(),
                }),
                caller_metadata(&review_worktree),
            )
            .await
            .expect("deterministic reviewer retry")
            .0;
        assert_eq!(retry.role, RoleInput::Reviewer);
        assert_eq!(retry.stage, LifecycleStageInput::PlanningReview);
        assert_eq!(retry.generation, review_assignment.generation + 1);
        assert_eq!(retry.path, review_assignment.path);
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before
        );
        let retry_reservation = service
            .store
            .active_git_reservation(&workspace_id, &review_worktree)
            .await
            .expect("reviewer retry reservation")
            .expect("active reviewer retry reservation");
        let role_committed = service
            .store
            .role_projection_bytes()
            .await
            .expect("committed administrative return role projection");
        let assignments_committed = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("committed administrative return assignment projection");
        service
            .store
            .rebuild_projections()
            .await
            .expect("replay administrative return and reviewer retry");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("replayed administrative return role projection"),
            role_committed
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("replayed administrative return assignment projection"),
            assignments_committed
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &review_worktree)
                .await
                .expect("reviewer retry reservation after replay"),
            Some(retry_reservation)
        );
        repository.remove_worktree(&review_worktree);
    }

    #[tokio::test]
    async fn candidate_acceptance_rolls_back_invalidation_and_reservation_together() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("implementation");
        let worker_action_id = worker.action_id.clone();
        let worker_assignment = service
            .checkout_action(worker, &caller)
            .await
            .expect("implementation checkout");
        let worker_reservation = service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("worker reservation")
            .expect("active worker reservation");
        let finding_id = record_planning_finding(
            &service.store,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
        )
        .await;
        revise_document_and_publish_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
            "Candidate objective for atomic promotion.",
        )
        .await;
        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("candidate review");
        let review_worktree = repository.add_worktree();
        service
            .store
            .register_git_worktree(&workspace_id, &project, &review_worktree)
            .await
            .expect("review worktree");
        let review_caller = caller_workspace(&review_worktree).await;
        let review_assignment = service
            .checkout_action(review, &review_caller)
            .await
            .expect("candidate review checkout");
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Completed)
            .await
            .expect("candidate review completion");

        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before promotion failure");
        let basis_before = planning_basis(&service.store, &workspace_id, &project).await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute_batch(
                "CREATE TRIGGER fail_planning_promotion
                 BEFORE INSERT ON coordination_role_events
                 WHEN NEW.command_kind = 'planning_snapshot_accepted'
                 BEGIN
                     SELECT RAISE(ABORT, 'forced planning promotion failure');
                 END;",
            )
            .await
            .expect("promotion failure trigger");
        submit_outcome(&service, &review_assignment, SubmissionOutcome::Accepted)
            .await
            .expect_err("forced planning promotion must fail");
        connection
            .sql_execute_batch("DROP TRIGGER fail_planning_promotion;")
            .await
            .expect("drop promotion failure trigger");

        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after promotion failure"),
            role_before
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before
        );
        assert!(!action_is_invalidated(&service.store, &worker_action_id).await);
        assert!(finding_is_current(&service.store, &finding_id).await);
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("worker reservation after failed promotion"),
            Some(worker_reservation)
        );
        assert_eq!(
            service
                .store
                .current_action_for_request(
                    &workspace_id,
                    &project,
                    review_assignment.generation,
                    &ContextDigest::parse(review_assignment.context_digest.clone())
                        .expect("review context"),
                )
                .await
                .expect("review remains completed")
                .0
                .state,
            StoredAssignmentState::Completed
        );
        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: worker_assignment.path,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect_err("candidate freeze remains active after failed promotion");

        submit_outcome(&service, &review_assignment, SubmissionOutcome::Accepted)
            .await
            .expect("promotion retry");
        assert!(action_is_invalidated(&service.store, &worker_action_id).await);
        assert!(!finding_is_current(&service.store, &finding_id).await);
        let assignments_before_corrupt_rebuild = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments before corrupt promotion replay");
        let basis_before_corrupt_rebuild =
            planning_basis(&service.store, &workspace_id, &project).await;
        tamper_role_event_payload(&service.store, "planning_snapshot_accepted", |payload| {
            payload["invalidated_action_ids"] = serde_json::Value::Array(Vec::new());
        })
        .await;
        let replay_error = service
            .store
            .rebuild_projections()
            .await
            .expect_err("tampered promotion closure must fail replay");
        assert!(
            replay_error
                .to_string()
                .contains("planning promotion does not match its derived reconciliation"),
            "unexpected corrupt-promotion replay error: {replay_error}"
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignments after corrupt promotion replay"),
            assignments_before_corrupt_rebuild
        );
        assert_eq!(
            planning_basis(&service.store, &workspace_id, &project).await,
            basis_before_corrupt_rebuild
        );
        assert!(action_is_invalidated(&service.store, &worker_action_id).await);
        assert!(!finding_is_current(&service.store, &finding_id).await);
        repository.remove_worktree(&review_worktree);
    }

    #[tokio::test]
    async fn accepted_candidate_invalidates_ancestor_and_dependency_closures() {
        let policy = required_git_policy(
            &["later-holistic-check"],
            &["reviewer"],
            &["holistic_cycle_review"],
        );
        let (ancestor_repository, ancestor_service, ancestor_workspace, ancestor_project) =
            submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
        let ancestor_caller = caller_workspace(&ancestor_repository.canonical_path()).await;
        accept_planning_actions(
            &ancestor_service,
            &ancestor_workspace,
            &ancestor_project,
            &ancestor_caller,
        )
        .await;
        let ancestor_first = active_action_identifier(
            &ancestor_service.store,
            &ancestor_workspace,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await;
        let ancestor_second = active_action_identifier(
            &ancestor_service.store,
            &ancestor_workspace,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await;
        revise_document_and_publish_snapshot(
            &ancestor_service,
            &ancestor_caller,
            &ancestor_workspace,
            &ancestor_project,
            "P02/I01/S01/C01",
            "Revised cycle objective.",
        )
        .await;
        accept_current_planning_review(
            &ancestor_service,
            &ancestor_workspace,
            &ancestor_project,
            &ancestor_caller,
        )
        .await;
        assert!(action_is_invalidated(&ancestor_service.store, &ancestor_first).await);
        assert!(action_is_invalidated(&ancestor_service.store, &ancestor_second).await);
        assert_eq!(
            active_action(
                &ancestor_service.store,
                &ancestor_workspace,
                "P02/I01/S01/C01/T01",
                "implement",
            )
            .await
            .0,
            2
        );
        assert_eq!(
            active_action(
                &ancestor_service.store,
                &ancestor_workspace,
                "P02/I01/S01/C01/T02",
                "implement",
            )
            .await
            .0,
            2
        );

        let (dependency_repository, dependency_service, dependency_workspace, dependency_project) =
            submit_project_fixture_with_entries(&policy, dependency_prompt_entries()).await;
        let dependency_caller = caller_workspace(&dependency_repository.canonical_path()).await;
        accept_planning_actions(
            &dependency_service,
            &dependency_workspace,
            &dependency_project,
            &dependency_caller,
        )
        .await;
        let dependency_source = active_action_identifier(
            &dependency_service.store,
            &dependency_workspace,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await;
        let dependency_target = active_action_identifier(
            &dependency_service.store,
            &dependency_workspace,
            "P02/I01/S01/C01/T02",
            "implement",
        )
        .await;
        revise_document_and_publish_snapshot(
            &dependency_service,
            &dependency_caller,
            &dependency_workspace,
            &dependency_project,
            "P02/I01/S01/C01/T01",
            "Revised dependency objective.",
        )
        .await;
        accept_current_planning_review(
            &dependency_service,
            &dependency_workspace,
            &dependency_project,
            &dependency_caller,
        )
        .await;
        assert!(action_is_invalidated(&dependency_service.store, &dependency_source).await);
        assert!(action_is_invalidated(&dependency_service.store, &dependency_target).await);
    }

    #[tokio::test]
    async fn authored_planning_accepts_the_snapshot_published_by_its_own_checkout() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let author =
            return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller)
                .await;
        let assignment = service
            .checkout_action(author, &caller)
            .await
            .expect("author checkout");
        let boundary = CoordinationCommandBoundary::new(service.store.clone());
        let prompt = service
            .coordinator_prompt(
                Parameters(CoordinatorPromptRequest {
                    path: assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("authoring creation context")
            .structured_content
            .expect("authoring prompt JSON");
        let authorization = serde_json::from_value::<CoordinatorCreateReference>(
            prompt["creation_context"]["authorization"].clone(),
        )
        .expect("authoring authorization");
        let expected_cursor = prompt["creation_context"]["expected_workspace_cursor"]
            .as_u64()
            .expect("authoring target cursor");
        let created = p04_c01_t06_create(
            &service,
            &repository,
            Some("P02"),
            "Shared Codex Runtime",
            expected_cursor,
            Some(authorization),
        )
        .await
        .expect("initiative creation");
        assert_eq!(created.path, "P02/I02");
        boundary
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: "P02/I02".into(),
                    expected_generation: 0,
                    document_operations: vec![DocumentEditInput::Insert {
                        parent_section_id: None,
                        ordinal: 1,
                        heading: "Objective".into(),
                        body: "One Codex-started runtime owns the database.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                },
            )
            .await
            .expect("initiative authoring");
        boundary
            .publish_revision(
                caller.workspace_key(),
                PublishDocumentRevision::new("P02/I02".into(), 1),
            )
            .await
            .expect("initiative revision");

        let prior = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("prior snapshot");
        let mut revisions = prior
            .revisions()
            .iter()
            .map(|(_, revision)| revision.clone())
            .collect::<Vec<_>>();
        revisions.push(RevisionPath::parse("P02/I02/V01").expect("initiative revision path"));
        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions: revisions.iter().map(ToString::to_string).collect(),
                    },
                },
                &caller,
            )
            .await
            .expect("new planning snapshot");

        submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("author completion");
        submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
            .await
            .expect("author acceptance");
        assert_eq!(
            service
                .store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("planning review status")
                .scope
                .expect("scoped status")
                .lifecycle_stage,
            LifecycleStageInput::PlanningReview
        );
    }

    #[tokio::test]
    async fn worker_completion_without_required_gate_is_rejected_before_role_or_git_mutation() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before ungated submit");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        let spans_before = table_count(&service.store, "coordination_git_spans").await;

        let result = submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await;

        assert_required_gate_error(result);
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after ungated submit"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            spans_before
        );
        assert_eq!(
            service
                .store
                .current_action_for_request(
                    &workspace_id,
                    &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                    assignment.generation,
                    &ContextDigest::parse(assignment.context_digest.clone()).expect("context"),
                )
                .await
                .expect("assignment remains current")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
    }

    #[tokio::test]
    async fn direct_state_writer_rejects_worker_completion_without_required_gate() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (_repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
        let context =
            ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before direct transition");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;

        assert!(matches!(
            service
                .store
                .transition_assignment(
                    &workspace_id,
                    &path,
                    assignment.generation,
                    &context,
                    SubmissionOutcome::Completed,
                )
                .await,
            Err(LifecycleError::IncompleteVerificationGate)
        ));
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after direct transition"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            service
                .store
                .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
                .await
                .expect("assignment remains current")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
    }

    #[tokio::test]
    async fn prompt_includes_only_direct_dependency_sections_and_frozen_revision() {
        let policy = required_git_policy(&["future-review"], &["worker"], &["task_review"]);
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, dependency_prompt_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let snapshot = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("planning snapshot");
        let document = service
            .document_read(
                Parameters(DocumentReadRequest {
                    path: "P02/I01/S01/C01/T02".into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("planning readback")
            .structured_content
            .expect("structured planning readback");
        assert_eq!(
            document["planning"]["selected_snapshot"]["snapshot_digest"],
            snapshot.digest().as_str()
        );
        assert_eq!(
            document["planning"]["dependencies"],
            json!([{
                "path": "P02/I01/S01/C01/T02",
                "depends_on": "P02/I01/S01/C01/T01",
            }])
        );
        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT action_id FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text("P02/I01/S01/C01/T02".into()),
                ],
            )
            .await
            .expect("target action query");
        let action_id = rows
            .next()
            .await
            .expect("target action row")
            .expect("target action")
            .get::<String>(0)
            .expect("target action identity");
        let target = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("target");
        let direct = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("direct dependency");
        let action = ActionRecord {
            action_id,
            workspace_id: workspace_id.clone(),
            project_path: project.clone(),
            target_path: target.clone(),
            generation: 1,
            role: CoordinationRole::Worker,
            action: super::super::lifecycle::StoredActionKind::Implement,
            stage: LifecycleStage::Implementation,
            state: StoredAssignmentState::Pending,
            precedence: 4,
            assignment_id: None,
            planning_snapshot_id: Some(snapshot.snapshot_id().clone()),
            planning_snapshot_digest: Some(snapshot.digest().clone()),
            dependencies: vec![direct],
        };
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("target checkout");
        let context =
            ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
        let (_, frozen) = service
            .store
            .current_action_for_request(&workspace_id, &target, assignment.generation, &context)
            .await
            .expect("frozen target");
        let prompt: PromptEnvelope =
            serde_json::from_str(&frozen.prompt_json).expect("frozen prompt");
        assert_direct_dependency_prompt(&prompt);

        let repeated: PromptEnvelope =
            serde_json::from_str(&frozen.prompt_json).expect("repeated frozen prompt");
        assert_eq!(repeated, prompt);

        assert_unaccepted_snapshots_preserve_frozen_prompt(
            &service,
            &workspace_id,
            &project,
            &assignment,
            &prompt,
            snapshot.snapshot_id().as_str(),
        )
        .await;
        drop(repository);
    }

    #[tokio::test]
    async fn p04_c05_t03_fresh_checkout_accepts_publicly_edited_dependency_basis() {
        let policy = required_git_policy(&["future-review"], &["worker"], &["task_review"]);
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, independent_task_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let target = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("target");
        let prerequisite = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("prerequisite");
        service
            .store
            .edit_action_dependencies(
                &workspace_id,
                &target,
                1,
                vec![prerequisite.clone()],
                Vec::new(),
            )
            .await
            .expect("public dependency edit");
        let snapshot = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("accepted snapshot");
        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT action_id FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(target.to_string()),
                ],
            )
            .await
            .expect("target action query");
        let action_id = rows
            .next()
            .await
            .expect("target action row")
            .expect("target action")
            .get::<String>(0)
            .expect("target action identity");
        let action = ActionRecord {
            action_id,
            workspace_id: workspace_id.clone(),
            project_path: project.clone(),
            target_path: target.clone(),
            generation: 1,
            role: CoordinationRole::Worker,
            action: StoredActionKind::Implement,
            stage: LifecycleStage::Implementation,
            state: StoredAssignmentState::Pending,
            precedence: 4,
            assignment_id: None,
            planning_snapshot_id: Some(snapshot.snapshot_id().clone()),
            planning_snapshot_digest: Some(snapshot.digest().clone()),
            dependencies: vec![prerequisite.clone()],
        };
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("fresh edited-dependency checkout");

        service
            .role_prompt(
                PromptRequest {
                    path: target.to_string(),
                    format: Some(ReadFormat::Json),
                },
                CoordinationRole::Worker,
                Some(&caller),
            )
            .await
            .expect("fresh checkout prompt keeps its edited dependency authority");
        let context = ContextDigest::parse(assignment.context_digest).expect("assignment context");
        let (current, frozen) = service
            .store
            .current_action_for_request(&workspace_id, &target, 1, &context)
            .await
            .expect("current edited-dependency assignment");
        assert_eq!(current.dependencies, [prerequisite]);
        service
            .store
            .validate_frozen_planning_basis(&current, &frozen)
            .await
            .expect("runtime dependency edit remains a valid frozen basis");
        drop(repository);
    }

    #[tokio::test]
    async fn planning_review_prompt_includes_the_complete_snapshot_subtree() {
        let policy = required_git_policy(&["future-review"], &["worker"], &["task_review"]);
        let (repository, service, workspace_id, project) =
            submit_project_fixture_with_entries(&policy, planning_review_prompt_entries()).await;
        let caller = caller_workspace(&repository.canonical_path()).await;

        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("planning review action");
        assert_eq!(review.stage, LifecycleStage::PlanningReview);
        let review_assignment = service
            .checkout_action(review, &caller)
            .await
            .expect("planning review checkout");
        let context = ContextDigest::parse(review_assignment.context_digest.clone())
            .expect("planning review context");
        let (_, frozen) = service
            .store
            .current_action_for_request(
                &workspace_id,
                &project,
                review_assignment.generation,
                &context,
            )
            .await
            .expect("frozen planning review");
        let prompt: PromptEnvelope =
            serde_json::from_str(&frozen.prompt_json).expect("planning review prompt");
        assert_eq!(
            prompt
                .relevant_sections
                .iter()
                .map(|section| section.document_path.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "P02",
                "P02/I01",
                "P02/I01/S01",
                "P02/I01/S01/C01",
                "P02/I01/S01/C01/T01",
            ])
        );
        assert!(prompt.relevant_sections.iter().any(|section| {
            section.kind == SectionKindInput::Narrative && section.body == "PLANNING_NARRATIVE"
        }));

        submit_outcome(&service, &review_assignment, SubmissionOutcome::Returned)
            .await
            .expect("planning review return");
        let retry_assignment = service
            .coordinator_next(
                Parameters(PathRequest {
                    path: project.to_string(),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("planning review retry")
            .0;
        assert_eq!(retry_assignment.generation, 1);
        assert_eq!(retry_assignment.role, RoleInput::Coordinator);
        assert_eq!(
            retry_assignment.stage,
            LifecycleStageInput::AuthoredPlanning
        );
        assert_ne!(
            retry_assignment.context_digest,
            review_assignment.context_digest
        );
        assert!(
            !active_action_exists(
                &service.store,
                &workspace_id,
                "P02/I01/S01/C01/T01",
                "implement",
            )
            .await
        );

        revise_document_and_publish_snapshot(
            &service,
            &caller,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
            "Changed descendant task objective.",
        )
        .await;
        submit_outcome(&service, &retry_assignment, SubmissionOutcome::Completed)
            .await
            .expect("replacement author completion");
        submit_outcome(&service, &retry_assignment, SubmissionOutcome::Accepted)
            .await
            .expect("replacement author acceptance");
        let replacement_review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("replacement planning review");
        assert_eq!(replacement_review.stage, LifecycleStage::PlanningReview);
        assert_eq!(
            replacement_review.generation,
            review_assignment.generation + 1
        );
        let replacement_assignment = service
            .checkout_action(replacement_review, &caller)
            .await
            .expect("replacement review checkout");
        let replacement_prompt = service
            .reviewer_prompt(
                Parameters(PromptRequest {
                    path: replacement_assignment.path,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("replacement planning review prompt")
            .structured_content
            .expect("structured replacement prompt");
        let replacement_prompt: PromptEnvelope =
            serde_json::from_value(replacement_prompt).expect("replacement prompt");
        assert!(
            replacement_prompt
                .relevant_sections
                .iter()
                .any(|section| { section.body == "Changed descendant task objective." })
        );
    }

    #[tokio::test]
    async fn unaccepted_ancestor_revision_does_not_invalidate_frozen_prompt() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, workspace_id, project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        let snapshot = service
            .store
            .latest_snapshot(&workspace_id, &project)
            .await
            .expect("planning snapshot");

        publish_changed_selection_snapshot(
            &service.store,
            &workspace_id,
            &project,
            snapshot.snapshot_id().as_str(),
            SnapshotReplacement {
                entity_path: "P02/I01/S01/C01",
                prior_revision_path: "P02/I01/S01/C01/V01",
                replacement_revision_path: "P02/I01/S01/C01/V02",
                replacement_objective: "Changed cycle ancestor objective.",
            },
        )
        .await;

        service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("unaccepted ancestor revision must preserve the frozen prompt");
    }

    #[tokio::test]
    async fn assignment_prompt_rejects_another_linked_worktree_without_mutation() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        let linked = repository.add_worktree();
        let before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role state before mismatch");
        let error = service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(&linked),
            )
            .await
            .expect_err("another linked worktree must not receive the frozen assignment");
        assert_eq!(
            error.into_failure().message,
            "assignment is reserved to a different canonical worktree"
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role state after mismatch"),
            before
        );
        repository.remove_worktree(&linked);
    }

    #[tokio::test]
    async fn metadata_less_role_calls_resolve_one_exact_active_assignment() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (_repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;

        let prompt = service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path.clone(),
                    format: Some(crate::ReadFormat::Json),
                }),
                role_metadata_without_workspace(),
            )
            .await
            .expect("metadata-less worker prompt")
            .structured_content
            .expect("structured worker prompt");
        assert_eq!(prompt["path"], assignment.path);

        let verification = service
            .worker_verify(
                Parameters(VerifyRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest,
                    check_ids: None,
                    format: Some(crate::ReadFormat::Json),
                }),
                role_metadata_without_workspace(),
            )
            .await
            .expect("metadata-less worker verification")
            .structured_content
            .expect("structured worker verification");
        assert_eq!(verification["required_gate"], "passed");
    }

    #[tokio::test]
    async fn metadata_less_role_prompt_rejects_cross_workspace_path_ambiguity() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (_repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        let path = assignment.path;
        let action = service
            .store
            .current_action_any_role(
                &workspace_id,
                &HierarchyPath::parse(&path).expect("assignment path"),
            )
            .await
            .expect("active action")
            .0;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_action_projection (
                    action_id, workspace_id, project_path, target_path, generation, role,
                    action_kind, lifecycle_stage, state, precedence, assignment_id,
                    planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                    last_sequence
                 )
                 SELECT ?, ?, project_path, target_path, generation, role, action_kind,
                    lifecycle_stage, state, precedence, assignment_id, planning_snapshot_id,
                    planning_snapshot_digest, invalidated_sequence, last_sequence
                 FROM coordination_action_projection WHERE action_id = ?",
                vec![
                    Value::Text(uuid::Uuid::now_v7().to_string()),
                    Value::Text(WorkspaceId::generate().to_string()),
                    Value::Text(action.action_id),
                ],
            )
            .await
            .expect("duplicate active path fixture");

        let error = service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: path.clone(),
                    format: Some(crate::ReadFormat::Json),
                }),
                role_metadata_without_workspace(),
            )
            .await
            .expect_err("ambiguous metadata-less role prompt");
        assert_eq!(
            error.into_failure().message,
            format!(
                "assignment path '{path}' is active for role Worker in more than one workspace"
            )
        );
    }

    #[tokio::test]
    async fn recovery_rejects_another_linked_worktree_without_mutation() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        let linked = repository.add_worktree();
        let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
        let (_, frozen) = service
            .store
            .current_action_any_role(&workspace_id, &path)
            .await
            .expect("frozen assignment");
        let before_role = service
            .store
            .role_projection_bytes()
            .await
            .expect("role state before recovery mismatch");
        let before_assignments = service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignment state before recovery mismatch");
        let before_cursor = service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("cursor before recovery mismatch");
        let before_reservation = service
            .store
            .active_git_reservation(&workspace_id, &repository.canonical_path())
            .await
            .expect("reservation before recovery mismatch");
        assert_eq!(before_reservation, Some(frozen.assignment_id));

        let corrections = [
            AdminCorrectionOperation::ReturnAssignment {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
                reason: "recover returned assignment".into(),
            },
            AdminCorrectionOperation::ReleaseReservation {
                path: assignment.path,
                generation: assignment.generation,
                reason: "recover reservation".into(),
            },
        ];
        for correction in corrections {
            let error = service
                .admin_correct(
                    Parameters(AdminCorrectionRequest { correction }),
                    caller_metadata(&linked),
                )
                .await
                .err()
                .expect("another linked worktree must not recover the assignment");
            assert_eq!(
                error.into_failure().message,
                "assignment is reserved to a different canonical worktree"
            );
            assert_eq!(
                service
                    .store
                    .role_projection_bytes()
                    .await
                    .expect("role state after recovery mismatch"),
                before_role
            );
            assert_eq!(
                service
                    .store
                    .assignment_projection_bytes()
                    .await
                    .expect("assignment state after recovery mismatch"),
                before_assignments
            );
            assert_eq!(
                service
                    .store
                    .core_workspace_cursor(&workspace_id)
                    .await
                    .expect("cursor after recovery mismatch"),
                before_cursor
            );
            assert_eq!(
                service
                    .store
                    .active_git_reservation(&workspace_id, &repository.canonical_path())
                    .await
                    .expect("reservation after recovery mismatch"),
                before_reservation
            );
        }
        repository.remove_worktree(&linked);
    }

    #[tokio::test]
    async fn accepted_and_finding_recovery_require_the_frozen_worktree() {
        let fixture = accepted_recovery_fixture().await;
        let linked = fixture.repository.add_worktree();
        let before = recovery_projection(&fixture).await;
        for correction in guarded_recovery_operations(&fixture) {
            assert_recovery_rejected(&fixture, &linked, correction, &before).await;
        }

        fixture
            .service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ResolveFinding {
                        path: fixture.assignment.path.clone(),
                        generation: fixture.assignment.generation,
                        context_digest: fixture.assignment.context_digest.clone(),
                        finding_id: fixture.finding_id.clone(),
                        reason: "resolve from frozen worktree".into(),
                    },
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect("frozen worktree resolves finding");
        assert_eq!(
            finding_disposition(&fixture.service.store, &fixture.finding_id).await,
            "resolved"
        );
        let assignment_path =
            HierarchyPath::parse(&fixture.assignment.path).expect("assignment path");
        assert_eq!(
            fixture
                .service
                .store
                .review_git_evidence(&fixture.workspace_id, &assignment_path, false)
                .await
                .expect("accepted Git evidence")
                .commits()
                .len(),
            1
        );
        fixture
            .service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ReopenAccepted {
                        path: fixture.assignment.path.clone(),
                        generation: fixture.assignment.generation,
                        context_digest: fixture.assignment.context_digest.clone(),
                        reason: "reopen from frozen worktree".into(),
                    },
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect("frozen worktree reopens accepted action");
        assert_reopened_projection(&fixture).await;
        assert!(
            fixture
                .service
                .store
                .review_git_evidence(&fixture.workspace_id, &assignment_path, false)
                .await
                .expect("invalidated Git evidence")
                .commits()
                .is_empty()
        );
        let current = fixture
            .service
            .store
            .git_evidence(&fixture.workspace_id, &assignment_path)
            .await
            .expect("typed invalidated evidence");
        assert!(current.direct.commits.is_empty());
        assert_eq!(
            table_count(&fixture.service.store, "coordination_git_spans").await,
            1
        );
        fixture.repository.remove_worktree(&linked);
    }

    #[tokio::test]
    async fn task_reviewer_prompt_and_git_read_use_typed_direct_and_recursive_evidence() {
        let policy = required_git_policy(
            &["required-ancestry"],
            &["worker", "reviewer"],
            &["implementation", "task_review"],
        );
        let (repository, service, workspace_id, project, worker_assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &worker_assignment, None).await["required_gate"],
            "passed"
        );
        submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
            .await
            .expect("worker completion");

        let reviewer = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("task review action");
        let reviewer_assignment = service
            .checkout_action(
                reviewer,
                &caller_workspace(&repository.canonical_path()).await,
            )
            .await
            .expect("task review checkout");
        let prompt = service
            .reviewer_prompt(
                Parameters(PromptRequest {
                    path: reviewer_assignment.path.clone(),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("reviewer prompt")
            .structured_content
            .expect("structured reviewer prompt");
        assert_eq!(prompt["git_evidence"]["aggregation"], "direct");
        assert_eq!(
            prompt["git_evidence"]["spans"][0]["path"],
            reviewer_assignment.path
        );
        assert_eq!(
            prompt["git_evidence"]["commits"]
                .as_array()
                .expect("review commits")
                .len(),
            1
        );
        assert_eq!(
            prompt["git_evidence"]["commits"][0]["changed_paths"],
            json!(["src/lib.rs"])
        );
        assert_eq!(
            prompt["git_evidence"]["spans"][0]["repository_basis"]["worktree_root"],
            repository
                .canonical_path()
                .to_str()
                .expect("UTF-8 repository")
        );

        for scope in ["P02/I01/S01/C01", "P02/I01/S01", "P02/I01", "P02"] {
            let evidence = service
                .git_evidence(
                    Parameters(GitEvidenceRequest {
                        path: scope.into(),
                        format: Some(ReadFormat::Json),
                    }),
                    caller_metadata(&repository.canonical_path()),
                )
                .await
                .expect("aggregate evidence")
                .structured_content
                .expect("structured aggregate evidence");
            assert_eq!(
                evidence["direct"]["commits"]
                    .as_array()
                    .expect("aggregate direct commits")
                    .len(),
                0,
                "{scope}"
            );
            assert_eq!(
                evidence["recursive"]["commits"]
                    .as_array()
                    .expect("aggregate recursive commits")
                    .len(),
                1,
                "{scope}"
            );
        }
    }

    #[tokio::test]
    async fn git_evidence_rejects_a_workspace_key_collision_from_an_unregistered_repository() {
        let (_repository, service, workspace_id, _, assignment) = stale_submit_fixture().await;
        let unregistered = SubmitRepository::new();
        unregistered.write_policy(include_bytes!("../../.surgeist/checks.json"));
        unregistered.commit_all("unregistered caller");
        let unregistered_caller = caller_workspace(&unregistered.canonical_path()).await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute(
                "UPDATE coordination_workspace_runtime
                 SET display_label = ? WHERE workspace_id = ?",
                vec![
                    Value::Text(unregistered_caller.workspace_key().to_owned()),
                    Value::Text(workspace_id.to_string()),
                ],
            )
            .await
            .expect("seed shortened-key collision");

        let error = service
            .git_evidence(
                Parameters(GitEvidenceRequest {
                    path: assignment.path,
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&unregistered.canonical_path()),
            )
            .await
            .expect_err("unregistered repository must not inherit colliding workspace evidence");
        let failure = error.into_failure();
        assert_eq!(failure.code, "stale_workspace");
        assert_eq!(
            failure.message,
            "caller repository has no active workspace mapping"
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            0
        );
    }

    #[tokio::test]
    async fn scoped_status_exposes_recovery_state_without_full_hierarchy_reads() {
        let fixture = accepted_recovery_fixture().await;
        let read_status = || async {
            fixture
                .service
                .coordinator_status(
                    Parameters(StatusRequest {
                        path: Some(fixture.assignment.path.clone()),
                        format: Some(ReadFormat::Json),
                    }),
                    caller_metadata(&fixture.repository.canonical_path()),
                )
                .await
                .expect("scoped status")
                .structured_content
                .expect("structured status")
        };

        let before = read_status().await;
        let compact = fixture
            .service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: Some(fixture.assignment.path.clone()),
                    format: None,
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect("compact status")
            .content
            .first()
            .and_then(|content| content.as_text())
            .expect("compact status text")
            .text
            .clone();
        let complete_size = serde_json::to_vec(&before).expect("status JSON").len();
        assert!(
            compact.len().saturating_mul(2) < complete_size,
            "compact status is {} bytes and complete JSON is {complete_size} bytes",
            compact.len()
        );
        assert!(
            compact.contains(
                before["workspace"]["workspace_key"]
                    .as_str()
                    .expect("registered workspace provenance")
            )
        );
        assert_eq!(before["workspace"]["registered"], true);
        assert!(before["scope"]["planning"]["accepted"].is_object());
        assert_eq!(
            before["scope"]["findings"][0]["finding_id"],
            fixture.finding_id
        );
        assert_eq!(before["scope"]["findings"][0]["disposition"], "open");
        assert_eq!(
            before["scope"]["git_evidence"]["direct"]["commits"]
                .as_array()
                .expect("direct commits")
                .len(),
            1
        );
        let actions = before["scope"]["actions"]
            .as_array()
            .expect("status actions");
        assert!(actions.iter().all(|action| {
            action["reservation"]["active"] == false
                && action["persisted_gate"]["bundle_digest"].is_string()
        }));

        resolve_fixture_finding(&fixture, &fixture.finding_id)
            .await
            .expect("resolve finding");
        let after = read_status().await;
        assert_eq!(after["scope"]["findings"][0]["disposition"], "resolved");
        assert_eq!(
            after["scope"]["findings"][0]["finding_id"],
            fixture.finding_id
        );
    }

    #[tokio::test]
    async fn status_and_planning_reject_action_overflow_before_building_views() {
        let fixture = accepted_recovery_fixture().await;
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        seed_action_overflow(&connection, &fixture.workspace_id, &fixture.assignment.path).await;

        assert_observability_bound(&fixture, "scope exceeds the 256-action observability bound")
            .await;
    }

    #[tokio::test]
    async fn status_and_planning_reject_dependency_overflow_before_building_views() {
        let fixture = accepted_recovery_fixture().await;
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_action_projection (
                     action_id, workspace_id, project_path, target_path, generation,
                     role, action_kind, lifecycle_stage, state, precedence, assignment_id,
                     planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                     last_sequence
                 ) VALUES (
                     'observability-dependency-action', ?, 'P02', ?, 10000,
                     'reviewer', 'review', 'task_review', 'pending', 4, NULL,
                     NULL, NULL, NULL, 1
                 )",
                vec![
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.assignment.path.clone()),
                ],
            )
            .await
            .expect("seed dependency action");
        seed_dependency_overflow(&connection).await;

        assert_observability_bound(
            &fixture,
            "scope exceeds the 1024-dependency observability bound",
        )
        .await;
    }

    #[tokio::test]
    async fn workspace_and_scoped_status_reject_project_overflow_before_building_views() {
        let fixture = accepted_recovery_fixture().await;
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        seed_project_overflow(&connection, &fixture.workspace_id).await;
        let expected = "coordination lifecycle projection is corrupt: workspace exceeds the \
                        99-project observability bound";

        for path in [None, Some(fixture.assignment.path.clone())] {
            let error = fixture
                .service
                .coordinator_status(
                    Parameters(StatusRequest {
                        path,
                        format: Some(ReadFormat::Json),
                    }),
                    caller_metadata(&fixture.repository.canonical_path()),
                )
                .await
                .expect_err("project overflow must fail before status construction");
            assert_eq!(error.into_failure().message, expected);
        }
    }

    #[tokio::test]
    async fn scoped_status_maps_generation_and_publication_recovery_states() {
        let fixture = accepted_recovery_fixture().await;
        let generated_operation = insert_status_operation(
            &fixture,
            "generated_plans",
            "git_committed",
            Some(r#"{"candidate_digest":"internal"}"#),
        )
        .await;
        let publication_operation = insert_status_operation(
            &fixture,
            "publication",
            "prepared",
            Some(r#"{"target":"fsck"}"#),
        )
        .await;

        let status = status_json(&fixture).await;
        assert_eq!(status["scope"]["generated_operation"]["recovery"], "resume");
        assert!(status["scope"]["generated_operation"]["target"].is_null());
        assert_eq!(
            status["scope"]["publication"]["recovery"],
            "await_attestation"
        );
        assert_eq!(
            status["scope"]["publication"]["target"],
            json!({"target": "fsck"})
        );

        insert_status_attestation(&fixture, &publication_operation, "available").await;
        let status = status_json(&fixture).await;
        assert_eq!(status["scope"]["publication"]["recovery"], "resume");
        assert_eq!(
            status["scope"]["publication"]["attestation_state"],
            "available"
        );

        update_status_operation(&fixture, &generated_operation, "recorded", None).await;
        update_status_operation(
            &fixture,
            &publication_operation,
            "recorded",
            Some("consumed"),
        )
        .await;
        let status = status_json(&fixture).await;
        assert_eq!(
            status["scope"]["generated_operation"]["recovery"],
            "complete"
        );
        assert_eq!(status["scope"]["publication"]["recovery"], "complete");
        assert_eq!(
            status["scope"]["publication"]["attestation_state"],
            "consumed"
        );
    }

    #[tokio::test]
    async fn direct_publication_attestation_rejects_a_non_frozen_snapshot_without_writing() {
        let policy = include_bytes!("../../.surgeist/checks.json");
        let (repository, service, workspace_id, project) = submit_project_fixture(policy).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute(
                "UPDATE coordination_action_projection
                 SET state = CASE WHEN action_kind = 'publish' THEN 'pending' ELSE 'accepted' END,
                     assignment_id = NULL
                 WHERE workspace_id = ? AND invalidated_sequence IS NULL",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .expect("seed publication prerequisites");
        connection
            .sql_execute(
                "INSERT INTO coordination_lifecycle_decisions (
                     decision_id, workspace_id, project_path, from_stage, to_stage,
                     basis_digest, recorded_sequence
                 ) VALUES (
                     'publication-attestation-stage', ?, ?, 'generated_planning_snapshot',
                     'authorized_publication', ?, 10000
                 )",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project.to_string()),
                    Value::Text(format!("sha256:{}", "a".repeat(64))),
                ],
            )
            .await
            .expect("seed publication lifecycle stage");
        let publication = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("publication action");
        assert_eq!(publication.action, StoredActionKind::Publish);
        let assignment = service
            .checkout_action(publication, &caller)
            .await
            .expect("publication checkout");
        let wrong_snapshot = format!("sha256:{}", "b".repeat(64));
        assert_ne!(wrong_snapshot, assignment.planning_snapshot_digest);
        let before = table_count(&service.store, "coordination_git_operations").await;

        let error = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PublicationAttestation {
                        path: project.to_string(),
                        target: PublicationTargetInput::Fsck,
                        snapshot_digest: wrong_snapshot,
                        expected_head: repository.head(),
                        prepared_operation_digest: format!("sha256:{}", "c".repeat(64)),
                        one_use_proof: "proof-must-not-be-consumed".into(),
                    },
                },
                &caller,
            )
            .await
            .expect_err("non-frozen publication snapshot must fail");
        assert_eq!(
            error.into_failure().message,
            "publication snapshot digest does not match the frozen assignment"
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_operations").await,
            before
        );
    }

    #[tokio::test]
    async fn finding_recovery_is_path_scoped_for_planning_and_implementation() {
        let fixture = accepted_recovery_fixture().await;
        let planning_in_scope = format!("finding-{}", uuid::Uuid::now_v7());
        let planning_out_of_scope = format!("finding-{}", uuid::Uuid::now_v7());
        let implementation_out_of_scope = format!("finding-{}", uuid::Uuid::now_v7());
        insert_planning_finding(
            &fixture.service.store,
            &fixture.workspace_id,
            &fixture.assignment.path,
            &planning_in_scope,
        )
        .await;
        insert_planning_finding(
            &fixture.service.store,
            &fixture.workspace_id,
            "P02",
            &planning_out_of_scope,
        )
        .await;
        insert_out_of_scope_implementation_finding(
            &fixture.service.store,
            &fixture.workspace_id,
            &fixture.assignment.path,
            &implementation_out_of_scope,
        )
        .await;

        for finding_id in [&planning_out_of_scope, &implementation_out_of_scope] {
            let error = resolve_fixture_finding(&fixture, finding_id)
                .await
                .err()
                .expect("out-of-scope finding must be rejected");
            assert_eq!(
                error.into_failure().message,
                format!("finding '{finding_id}' does not exist or is closed")
            );
            assert_eq!(
                finding_disposition(&fixture.service.store, finding_id).await,
                "open"
            );
        }

        for finding_id in [&planning_in_scope, &fixture.finding_id] {
            resolve_fixture_finding(&fixture, finding_id)
                .await
                .expect("in-scope finding must resolve");
            assert_eq!(
                finding_disposition(&fixture.service.store, finding_id).await,
                "resolved"
            );
        }
    }

    struct AcceptedRecoveryFixture {
        repository: SubmitRepository,
        service: CoordinationService,
        workspace_id: WorkspaceId,
        assignment_id: AssignmentId,
        assignment: AssignmentView,
        finding_id: String,
    }

    #[derive(Debug, PartialEq, Eq)]
    struct RecoveryProjection {
        role: Vec<u8>,
        assignments: Vec<u8>,
        cursor: u64,
        reservation: Option<AssignmentId>,
    }

    async fn accepted_recovery_fixture() -> AcceptedRecoveryFixture {
        let policy = required_git_policy(
            &["required-ancestry"],
            &["worker", "reviewer"],
            &["implementation", "task_review"],
        );
        let (repository, service, workspace_id, project, worker_assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &worker_assignment, None).await["required_gate"],
            "passed"
        );
        submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
            .await
            .expect("worker completion");

        let reviewer = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("review action");
        let assignment = service
            .checkout_action(
                reviewer,
                &caller_workspace(&repository.canonical_path()).await,
            )
            .await
            .expect("review checkout");
        assert_eq!(
            verify_outcome(&service, &assignment, None).await["required_gate"],
            "passed"
        );
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("review completion");
        submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
            .await
            .expect("review acceptance");

        let path = HierarchyPath::parse(&assignment.path).expect("review path");
        let context =
            ContextDigest::parse(assignment.context_digest.clone()).expect("review context");
        let (_, frozen) = service
            .store
            .recovery_action_for_request(&workspace_id, &path, assignment.generation, &context)
            .await
            .expect("accepted recovery action");
        let finding_id = format!("finding-{}", uuid::Uuid::now_v7());
        insert_implementation_finding(&service.store, &workspace_id, &frozen, &finding_id).await;
        AcceptedRecoveryFixture {
            repository,
            service,
            workspace_id,
            assignment_id: frozen.assignment_id,
            assignment,
            finding_id,
        }
    }

    #[tokio::test]
    async fn p04_c04_t02_resolving_reserved_planning_finding_requests_authored_correction() {
        let (repository, service, workspace_id, project) =
            submit_project_fixture(include_bytes!("../../.surgeist/checks.json")).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("initial planning review");
        let assignment = service
            .checkout_action(review, &caller)
            .await
            .expect("planning review checkout");
        let finding_id = record_planning_finding(
            &service.store,
            &workspace_id,
            &project,
            "P02/I01/S01/C01/T01",
        )
        .await;

        service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ResolveFinding {
                        path: assignment.path.clone(),
                        generation: assignment.generation,
                        context_digest: assignment.context_digest.clone(),
                        finding_id: finding_id.clone(),
                        reason: "request authored correction".into(),
                    },
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("resolve planning finding");

        let status = service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: Some(project.to_string()),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("correction status")
            .structured_content
            .expect("structured correction status");
        assert_eq!(status["scope"]["lifecycle_stage"], "authored_planning");
        assert_eq!(status["scope"]["findings"][0]["finding_id"], finding_id);
        assert_eq!(status["scope"]["findings"][0]["disposition"], "resolved");
        assert!(
            status["scope"]["actions"]
                .as_array()
                .is_some_and(|actions| {
                    actions.iter().any(|action| {
                        action["path"] == project.to_string()
                            && action["role"] == "coordinator"
                            && action["action"] == "author"
                            && action["stage"] == "authored_planning"
                            && action["state"] == "pending"
                    })
                })
        );
        let committed = service
            .store
            .role_projection_bytes()
            .await
            .expect("committed correction projection");
        service
            .store
            .rebuild_projections()
            .await
            .expect("replay correction projection");
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("replayed correction projection"),
            committed
        );
    }

    async fn status_json(fixture: &AcceptedRecoveryFixture) -> serde_json::Value {
        fixture
            .service
            .coordinator_status(
                Parameters(StatusRequest {
                    path: Some(fixture.assignment.path.clone()),
                    format: Some(ReadFormat::Json),
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect("scoped operation status")
            .structured_content
            .expect("structured operation status")
    }

    async fn assert_observability_bound(fixture: &AcceptedRecoveryFixture, expected: &str) {
        let path = HierarchyPath::parse(&fixture.assignment.path).expect("assignment path");
        let expected = format!("coordination lifecycle projection is corrupt: {expected}");
        let status_error = fixture
            .service
            .store
            .lifecycle_status(&fixture.workspace_id, &path)
            .await
            .expect_err("status must fail closed at its observability bound");
        assert_eq!(status_error.to_string(), expected);

        let planning_error = fixture
            .service
            .store
            .planning_readback(&fixture.workspace_id, &path)
            .await
            .expect_err("planning readback must fail closed at its observability bound");
        assert_eq!(planning_error.to_string(), expected);
    }

    async fn seed_action_overflow(
        connection: &turso::Connection,
        workspace_id: &WorkspaceId,
        path: &str,
    ) {
        let rows = (1..=257)
            .map(|value| {
                format!(
                    "('observability-overflow-action-{value}', ?, 'P02', ?, {}, \
                     'reviewer', 'review', 'task_review', 'pending', 4, NULL, NULL, \
                     NULL, NULL, 1)",
                    10_000 + value
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let values = (1..=257)
            .flat_map(|_| {
                [
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                ]
            })
            .collect::<Vec<_>>();
        connection
            .sql_execute(
                &format!(
                    "INSERT INTO coordination_action_projection (
                         action_id, workspace_id, project_path, target_path, generation,
                         role, action_kind, lifecycle_stage, state, precedence, assignment_id,
                         planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                         last_sequence
                     ) VALUES {rows}"
                ),
                values,
            )
            .await
            .expect("seed action overflow");
    }

    async fn seed_dependency_overflow(connection: &turso::Connection) {
        for start in (1..=1_025).step_by(400) {
            let end = (start + 399).min(1_025);
            let rows = (start..=end)
                .map(|value| {
                    let initiative = ((value - 1) / 99) + 1;
                    let sequence = ((value - 1) % 99) + 1;
                    format!(
                        "('observability-dependency-action', \
                         'P02/I{initiative:02}/S{sequence:02}')"
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            connection
                .sql_execute(
                    &format!(
                        "INSERT INTO coordination_action_dependencies (
                             action_id, dependency_path
                         ) VALUES {rows}"
                    ),
                    Vec::<Value>::new(),
                )
                .await
                .expect("seed dependency overflow");
        }
    }

    async fn seed_project_overflow(connection: &turso::Connection, workspace_id: &WorkspaceId) {
        let rows = (1..=99)
            .map(|value| {
                format!(
                    "('observability-overflow-project-{value}', ?, 'project', NULL, 'workspace', \
                     'overflow-project-{value}', {}, 'Overflow Project', 0, 1)",
                    1_000 + value
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        connection
            .sql_execute(
                &format!(
                    "INSERT INTO coordination_entity_projection (
                         entity_id, workspace_id, kind, parent_entity_id, owner_key,
                         canonical_path, numeric_code, title, archived, last_sequence
                     ) VALUES {rows}"
                ),
                (1..=99)
                    .map(|_| Value::Text(workspace_id.to_string()))
                    .collect::<Vec<_>>(),
            )
            .await
            .expect("seed project overflow");
    }

    async fn insert_status_operation(
        fixture: &AcceptedRecoveryFixture,
        kind: &str,
        state: &str,
        target_json: Option<&str>,
    ) -> String {
        let operation_id = format!("operation-{}", uuid::Uuid::now_v7());
        let project = HierarchyPath::parse(&fixture.assignment.path)
            .expect("assignment path")
            .parent()
            .and_then(|path| path.parent())
            .and_then(|path| path.parent())
            .and_then(|path| path.parent())
            .expect("project path");
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_git_operations (
                    operation_id, workspace_id, assignment_id, project_path, operation_kind,
                    state, prepared_digest, expected_head, resulting_commit, worktree_root,
                    git_directory, head_reference, snapshot_digest, project_folder,
                    target_json, failure
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'refs/heads/main', ?, NULL, ?, NULL)",
                vec![
                    Value::Text(operation_id.clone()),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.assignment_id.to_string()),
                    Value::Text(project.to_string()),
                    Value::Text(kind.to_owned()),
                    Value::Text(state.to_owned()),
                    Value::Text(format!("sha256:{}", "a".repeat(64))),
                    Value::Text(fixture.repository.head()),
                    Value::Null,
                    Value::Text(
                        fixture
                            .repository
                            .canonical_path()
                            .to_string_lossy()
                            .into_owned(),
                    ),
                    Value::Text(
                        fixture
                            .repository
                            .canonical_path()
                            .join(".git")
                            .to_string_lossy()
                            .into_owned(),
                    ),
                    Value::Text(fixture.assignment.planning_snapshot_digest.clone()),
                    target_json.map_or(Value::Null, |target| Value::Text(target.to_owned())),
                ],
            )
            .await
            .expect("status operation");
        operation_id
    }

    async fn insert_status_attestation(
        fixture: &AcceptedRecoveryFixture,
        operation_id: &str,
        state: &str,
    ) {
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_publication_attestations (
                    attestation_digest, operation_id, project_path, publication_kind,
                    target_json, snapshot_digest, expected_head, prepared_operation_digest, state
                 ) VALUES (?, ?, 'P02', 'fsck', '{\"target\":\"fsck\"}', ?, ?, ?, ?)",
                vec![
                    Value::Text(format!("sha256:{}", "b".repeat(64))),
                    Value::Text(operation_id.to_owned()),
                    Value::Text(fixture.assignment.planning_snapshot_digest.clone()),
                    Value::Text(fixture.repository.head()),
                    Value::Text(format!("sha256:{}", "a".repeat(64))),
                    Value::Text(state.to_owned()),
                ],
            )
            .await
            .expect("status attestation");
    }

    async fn update_status_operation(
        fixture: &AcceptedRecoveryFixture,
        operation_id: &str,
        state: &str,
        attestation_state: Option<&str>,
    ) {
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        connection
            .sql_execute(
                "UPDATE coordination_git_operations SET state = ? WHERE operation_id = ?",
                vec![
                    Value::Text(state.to_owned()),
                    Value::Text(operation_id.to_owned()),
                ],
            )
            .await
            .expect("update status operation");
        if let Some(attestation_state) = attestation_state {
            connection
                .sql_execute(
                    "UPDATE coordination_publication_attestations
                     SET state = ? WHERE operation_id = ?",
                    vec![
                        Value::Text(attestation_state.to_owned()),
                        Value::Text(operation_id.to_owned()),
                    ],
                )
                .await
                .expect("update status attestation");
        }
    }

    async fn insert_implementation_finding(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        frozen: &FrozenAssignmentContext,
        finding_id: &str,
    ) {
        let connection = store.database.connect().expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high',
                           'review finding', 'review detail', 'open', 1, NULL)",
                vec![
                    Value::Text(finding_id.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(frozen.assignment_id.to_string()),
                ],
            )
            .await
            .expect("implementation finding");
    }

    async fn insert_planning_finding(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        entity_path: &str,
        finding_id: &str,
    ) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT revision.revision_id, section.section_id, selection.snapshot_id
                 FROM coordination_document_revisions revision
                 JOIN coordination_revision_sections section
                   ON section.revision_id = revision.revision_id
                 JOIN coordination_snapshot_revisions selection
                   ON selection.revision_id = revision.revision_id
                 WHERE revision.workspace_id = ? AND revision.entity_path = ?
                 ORDER BY revision.revision_number DESC, section.ordinal
                 LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(entity_path.to_owned()),
                ],
            )
            .await
            .expect("planning finding revision query");
        let row = rows
            .next()
            .await
            .expect("planning finding revision row")
            .expect("planning finding revision exists");
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, 'planning', ?, ?, ?, NULL, 'high',
                           'planning finding', 'planning detail', 'open', 1, NULL)",
                vec![
                    Value::Text(finding_id.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(row.get::<String>(2).expect("planning snapshot")),
                    Value::Text(row.get::<String>(0).expect("planning revision")),
                    Value::Text(row.get::<String>(1).expect("planning section")),
                ],
            )
            .await
            .expect("planning finding");
    }

    async fn insert_out_of_scope_implementation_finding(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        guarded_path: &str,
        finding_id: &str,
    ) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT assignment_id FROM coordination_assignments
                 WHERE workspace_id = ? AND target_path <> ?
                   AND target_path NOT LIKE ? || '/%'
                 ORDER BY target_path, generation, assignment_id LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(guarded_path.to_owned()),
                    Value::Text(guarded_path.to_owned()),
                ],
            )
            .await
            .expect("out-of-scope assignment query");
        let assignment_id = rows
            .next()
            .await
            .expect("out-of-scope assignment row")
            .expect("out-of-scope assignment exists")
            .get::<String>(0)
            .expect("out-of-scope assignment ID");
        insert_implementation_finding_by_assignment(
            store,
            workspace_id,
            &assignment_id,
            finding_id,
        )
        .await;
    }

    async fn insert_implementation_finding_by_assignment(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        assignment_id: &str,
        finding_id: &str,
    ) {
        let connection = store.database.connect().expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (?, ?, 'implementation', NULL, NULL, NULL, ?, 'high',
                           'review finding', 'review detail', 'open', 1, NULL)",
                vec![
                    Value::Text(finding_id.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(assignment_id.to_owned()),
                ],
            )
            .await
            .expect("implementation finding by assignment");
    }

    async fn resolve_fixture_finding(
        fixture: &AcceptedRecoveryFixture,
        finding_id: &str,
    ) -> Result<Json<OperationResult>, ToolError> {
        fixture
            .service
            .admin_correct(
                Parameters(AdminCorrectionRequest {
                    correction: AdminCorrectionOperation::ResolveFinding {
                        path: fixture.assignment.path.clone(),
                        generation: fixture.assignment.generation,
                        context_digest: fixture.assignment.context_digest.clone(),
                        finding_id: finding_id.to_owned(),
                        reason: "resolve scoped finding".into(),
                    },
                }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
    }

    fn guarded_recovery_operations(
        fixture: &AcceptedRecoveryFixture,
    ) -> [AdminCorrectionOperation; 2] {
        [
            AdminCorrectionOperation::ReopenAccepted {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                reason: "reopen accepted review".into(),
            },
            AdminCorrectionOperation::ResolveFinding {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                finding_id: fixture.finding_id.clone(),
                reason: "resolve review finding".into(),
            },
        ]
    }

    async fn recovery_projection(fixture: &AcceptedRecoveryFixture) -> RecoveryProjection {
        RecoveryProjection {
            role: fixture
                .service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection"),
            assignments: fixture
                .service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignment projection"),
            cursor: fixture
                .service
                .store
                .core_workspace_cursor(&fixture.workspace_id)
                .await
                .expect("workspace cursor"),
            reservation: fixture
                .service
                .store
                .active_git_reservation(&fixture.workspace_id, &fixture.repository.canonical_path())
                .await
                .expect("active reservation"),
        }
    }

    async fn assert_recovery_rejected(
        fixture: &AcceptedRecoveryFixture,
        linked: &Path,
        correction: AdminCorrectionOperation,
        before: &RecoveryProjection,
    ) {
        let error = fixture
            .service
            .admin_correct(
                Parameters(AdminCorrectionRequest { correction }),
                caller_metadata(linked),
            )
            .await
            .err()
            .expect("another linked worktree must not apply accepted recovery");
        assert_eq!(
            error.into_failure().message,
            "assignment is reserved to a different canonical worktree"
        );
        assert_eq!(&recovery_projection(fixture).await, before);
        assert_eq!(
            finding_disposition(&fixture.service.store, &fixture.finding_id).await,
            "open"
        );
    }

    async fn assert_reopened_projection(fixture: &AcceptedRecoveryFixture) {
        let connection = fixture
            .service
            .store
            .database
            .connect()
            .expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT generation, state, action_kind, lifecycle_stage
                 FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ?
                   AND invalidated_sequence IS NULL
                 ORDER BY generation DESC, precedence, action_id LIMIT 1",
                vec![
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.assignment.path.clone()),
                ],
            )
            .await
            .expect("reopened action query");
        let row = rows
            .next()
            .await
            .expect("reopened action row")
            .expect("reopened action exists");
        let generation = u64::try_from(row.get::<i64>(0).expect("reopened generation"))
            .expect("nonnegative generation");
        assert_eq!(
            generation,
            fixture
                .assignment
                .generation
                .checked_add(1)
                .expect("next generation")
        );
        assert_eq!(row.get::<String>(1).expect("reopened state"), "pending");
        assert_eq!(
            row.get::<String>(2).expect("reopened action kind"),
            "implement"
        );
        assert_eq!(
            row.get::<String>(3).expect("reopened lifecycle stage"),
            "implementation"
        );
        let project = HierarchyPath::parse("P02").expect("project path");
        assert_eq!(
            fixture
                .service
                .store
                .lifecycle_status(&fixture.workspace_id, &project)
                .await
                .expect("reopened lifecycle")
                .scope
                .expect("scoped status")
                .lifecycle_stage,
            LifecycleStageInput::Implementation
        );
        let next = fixture
            .service
            .store
            .next_action(&fixture.workspace_id, &project)
            .await
            .expect("reopened implementation is eligible");
        assert_eq!(next.action, StoredActionKind::Implement);
        assert_eq!(next.target_path.to_string(), fixture.assignment.path);
    }

    #[tokio::test]
    async fn complete_passed_required_bundle_advances_worker_completion_and_replays() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, workspace_id, project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();

        let verification = verify_outcome(&service, &assignment, None).await;
        assert_eq!(verification["required_gate"], "passed");
        assert_eq!(verification["required_check_count"], 1);
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("gated worker completion");

        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before replay");
        let status_before = service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status before replay");
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            1
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            1
        );

        service
            .store
            .rebuild_projections()
            .await
            .expect("gated completion replay");

        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after replay"),
            role_before
        );
        assert_eq!(
            service
                .store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("status after replay"),
            status_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            1
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            1
        );
    }

    #[tokio::test]
    async fn passed_verification_rejects_committed_source_change_before_submission() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &assignment, None).await["required_gate"],
            "passed"
        );
        repository.commit_followup_source_change();
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before changed submission");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        let spans_before = table_count(&service.store, "coordination_git_spans").await;

        assert_required_gate_error(
            submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
        );

        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after changed submission"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            spans_before
        );
        let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
        let context =
            ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
        assert_eq!(
            service
                .store
                .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
                .await
                .expect("assignment remains checked out")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
    }

    #[tokio::test]
    async fn passed_verification_rejects_uncommitted_source_change_before_submission() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &assignment, None).await["required_gate"],
            "passed"
        );
        repository.write_followup_source_change();
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before dirty submission");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        let spans_before = table_count(&service.store, "coordination_git_spans").await;

        assert_required_gate_error(
            submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
        );

        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after dirty submission"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_spans").await,
            spans_before
        );
    }

    #[tokio::test]
    async fn partial_required_bundle_rejects_worker_completion() {
        let policy = required_git_policy(
            &["required-ancestry-one", "required-ancestry-two"],
            &["worker"],
            &["implementation"],
        );
        let (repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();

        let verification = verify_outcome(
            &service,
            &assignment,
            Some(vec!["required-ancestry-one".into()]),
        )
        .await;
        assert_eq!(verification["required_gate"], "incomplete");
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            0
        );

        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before partial submit");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        assert_required_gate_error(
            submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after partial submit"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
    }

    #[tokio::test]
    async fn failed_required_bundle_rejects_worker_completion() {
        let policy = failing_required_policy();
        let (repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();

        let verification = verify_outcome(&service, &assignment, None).await;
        assert_eq!(verification["required_gate"], "failed");
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            1
        );

        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before failed submit");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        assert_required_gate_error(
            submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after failed submit"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
    }

    #[tokio::test]
    async fn stale_persisted_bundle_rejects_worker_completion() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &assignment, None).await["required_gate"],
            "passed"
        );
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute(
                "UPDATE coordination_verification_runs SET context_digest = ?",
                vec![Value::Text("stale-context".into())],
            )
            .await
            .expect("stale verification projection");

        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection before stale evidence submit");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        assert_required_gate_error(
            submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role projection after stale evidence submit"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
    }

    #[tokio::test]
    async fn frozen_git_basis_rejects_advertised_write_scope_drift() {
        let (_repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture().await;
        let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
        let context = ContextDigest::parse(assignment.context_digest).expect("assignment context");
        let (action, frozen) = service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context)
            .await
            .expect("frozen assignment");
        let assignment_id = action.assignment_id.expect("assignment Git basis");
        service
            .store
            .validate_frozen_git_basis(&assignment_id, &frozen.repository_basis)
            .await
            .expect("unchanged frozen basis");

        let mut drifted = frozen.repository_basis;
        drifted.authorized_write_paths = vec!["src".into()];
        let error = service
            .store
            .validate_frozen_git_basis(&assignment_id, &drifted)
            .await
            .expect_err("write-scope drift must fail");
        assert!(matches!(
            error,
            GitStoreError::WorktreeIdentityMismatch("frozen assignment basis")
        ));
    }

    #[tokio::test]
    async fn direct_state_writer_rejects_every_wrong_verification_binding() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (_repository, service, workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        assert_eq!(
            verify_outcome(&service, &assignment, None).await["required_gate"],
            "passed"
        );
        let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
        let context =
            ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT bundle_json FROM coordination_verification_runs",
                Vec::<Value>::new(),
            )
            .await
            .expect("verification row query");
        let original: VerificationBundle = serde_json::from_str(
            &rows
                .next()
                .await
                .expect("verification row")
                .expect("verification exists")
                .get::<String>(0)
                .expect("verification JSON"),
        )
        .expect("verification bundle");
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before wrong bindings");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;

        for wrong in 0..7 {
            let mut bundle = original.clone();
            match wrong {
                0 => bundle.workspace_id = "wrong-workspace".into(),
                1 => bundle.path = "P02/I01/S01/C01/T99".into(),
                2 => bundle.generation += 1,
                3 => bundle.context_digest = "sha256:wrong-context".into(),
                4 => bundle.policy_blob = "wrong-policy-blob".into(),
                5 => bundle.policy_digest = "sha256:wrong-policy".into(),
                6 => bundle.repository_basis.base_commit = "wrong-git-basis".into(),
                _ => unreachable!("bounded wrong binding"),
            }
            bundle.bundle_digest = super::super::verification::verification_bundle_digest(&bundle)
                .expect("wrong bundle digest");
            connection
                .sql_execute(
                    "UPDATE coordination_verification_runs
                     SET bundle_digest = ?, bundle_json = ?",
                    vec![
                        Value::Text(bundle.bundle_digest.clone()),
                        Value::Text(serde_json::to_string(&bundle).expect("wrong bundle JSON")),
                    ],
                )
                .await
                .expect("seed wrong verification binding");
            assert!(matches!(
                service
                    .store
                    .transition_assignment(
                        &workspace_id,
                        &path,
                        assignment.generation,
                        &context,
                        SubmissionOutcome::Completed,
                    )
                    .await,
                Err(LifecycleError::IncompleteVerificationGate)
            ));
        }

        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after wrong bindings"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        assert_eq!(
            service
                .store
                .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
                .await
                .expect("assignment remains checked out")
                .0
                .state,
            StoredAssignmentState::CheckedOut
        );
    }

    #[tokio::test]
    async fn zero_required_stage_advances_without_verification_evidence() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        let action = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("imported planning review action");
        assert_eq!(action.role, CoordinationRole::Reviewer);
        let assignment = service
            .checkout_action(action, &caller)
            .await
            .expect("imported planning review checkout");

        submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("zero-required completion");
        submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
            .await
            .expect("zero-required acceptance");

        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            0
        );
        assert_eq!(
            service
                .store
                .lifecycle_status(&workspace_id, &project)
                .await
                .expect("planning-review status")
                .scope
                .expect("scoped status")
                .lifecycle_stage,
            LifecycleStageInput::Implementation
        );
    }

    #[tokio::test]
    async fn blocked_and_returned_outcomes_do_not_require_verification_evidence() {
        let policy = required_git_policy(&["required-ancestry"], &["worker"], &["implementation"]);
        let (repository, service, _workspace_id, _project, assignment) =
            stale_submit_fixture_with_policy(&policy).await;

        submit_outcome(&service, &assignment, SubmissionOutcome::Blocked)
            .await
            .expect("ungated blocked outcome");
        submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
            .await
            .expect("ungated returned outcome");

        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            0
        );
        let retry = service
            .coordinator_next(
                Parameters(PathRequest {
                    path: assignment.path.clone(),
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("returned assignment retry")
            .0;
        assert_eq!(retry.generation, assignment.generation + 1);
        assert_ne!(retry.context_digest, assignment.context_digest);
        assert_eq!(retry.state, crate::AssignmentStateInput::CheckedOut);
    }

    #[tokio::test]
    async fn reviewer_acceptance_requires_its_own_applicable_passed_bundle() {
        let policy = required_git_policy(
            &["required-ancestry"],
            &["worker", "reviewer"],
            &["implementation", "task_review"],
        );
        let (repository, service, workspace_id, project, worker_assignment) =
            stale_submit_fixture_with_policy(&policy).await;
        repository.commit_source_change();
        assert_eq!(
            verify_outcome(&service, &worker_assignment, None).await["required_gate"],
            "passed"
        );
        submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
            .await
            .expect("worker completion");

        let reviewer = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("review action");
        assert_eq!(reviewer.role, CoordinationRole::Reviewer);
        let reviewer_assignment = service
            .checkout_action(
                reviewer.clone(),
                &caller_workspace(&repository.canonical_path()).await,
            )
            .await
            .expect("review checkout");
        let reviewer_context =
            ContextDigest::parse(reviewer_assignment.context_digest.clone()).expect("context");
        let connection = service.store.database.connect().expect("connection");
        connection
            .sql_execute(
                "UPDATE coordination_action_projection SET state = 'completed' WHERE action_id = ?",
                vec![Value::Text(reviewer.action_id.clone())],
            )
            .await
            .expect("seed completed reviewer fixture");
        let role_before = service
            .store
            .role_projection_bytes()
            .await
            .expect("role events before direct acceptance");
        let git_events_before = table_count(&service.store, "coordination_git_events").await;
        assert!(matches!(
            service
                .store
                .transition_assignment(
                    &workspace_id,
                    &reviewer.target_path,
                    reviewer.generation,
                    &reviewer_context,
                    SubmissionOutcome::Accepted,
                )
                .await,
            Err(LifecycleError::IncompleteVerificationGate)
        ));
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role events after direct acceptance"),
            role_before
        );
        assert_eq!(
            table_count(&service.store, "coordination_git_events").await,
            git_events_before
        );
        connection
            .sql_execute(
                "UPDATE coordination_action_projection SET state = 'checked_out' WHERE action_id = ?",
                vec![Value::Text(reviewer.action_id.clone())],
            )
            .await
            .expect("restore checked-out reviewer fixture");

        assert_eq!(
            verify_outcome(&service, &reviewer_assignment, None).await["required_gate"],
            "passed"
        );
        submit_outcome(&service, &reviewer_assignment, SubmissionOutcome::Completed)
            .await
            .expect("gated reviewer completion");
        let completed_reviewer = service
            .store
            .current_action_for_request(
                &workspace_id,
                &reviewer.target_path,
                reviewer.generation,
                &reviewer_context,
            )
            .await
            .expect("completed review action")
            .0;
        assert_eq!(completed_reviewer.state, StoredAssignmentState::Completed);
        submit_outcome(&service, &reviewer_assignment, SubmissionOutcome::Accepted)
            .await
            .expect("gated reviewer acceptance");
    }

    async fn stale_submit_fixture() -> (
        SubmitRepository,
        CoordinationService,
        WorkspaceId,
        HierarchyPath,
        AssignmentView,
    ) {
        stale_submit_fixture_with_policy(include_bytes!("../../.surgeist/checks.json")).await
    }

    async fn stale_submit_fixture_with_policy(
        policy: &[u8],
    ) -> (
        SubmitRepository,
        CoordinationService,
        WorkspaceId,
        HierarchyPath,
        AssignmentView,
    ) {
        let (repository, service, workspace_id, project) = submit_project_fixture(policy).await;
        let caller = caller_workspace(&repository.canonical_path()).await;
        accept_planning_actions(&service, &workspace_id, &project, &caller).await;
        let worker = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("worker action");
        assert_eq!(worker.role, CoordinationRole::Worker);
        let assignment = service
            .checkout_action(worker, &caller)
            .await
            .expect("worker checkout");
        (repository, service, workspace_id, project, assignment)
    }

    async fn submit_project_fixture(
        policy: &[u8],
    ) -> (
        SubmitRepository,
        CoordinationService,
        WorkspaceId,
        HierarchyPath,
    ) {
        submit_project_fixture_with_entries(policy, bootstrap_entries()).await
    }

    async fn submit_project_fixture_with_entries(
        policy: &[u8],
        entries: Vec<(String, Vec<u8>)>,
    ) -> (
        SubmitRepository,
        CoordinationService,
        WorkspaceId,
        HierarchyPath,
    ) {
        let repository = SubmitRepository::new();
        repository.write_policy(policy);
        repository.commit_all("accepted policy");
        let service = CoordinationService::open_memory(CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        })
        .await
        .expect("coordination service");
        let project = HierarchyPath::parse("P02").expect("project");
        let caller = caller_workspace(&repository.canonical_path()).await;
        let workspace_id = service
            .create_test_project(&caller)
            .await
            .expect("workspace");
        import_submit_project_with_entries(&service, &workspace_id, &project, entries, &caller)
            .await;
        service
            .store
            .start_project_lifecycle(&workspace_id, &project)
            .await
            .expect("lifecycle");
        (repository, service, workspace_id, project)
    }

    async fn import_submit_project_with_entries(
        service: &CoordinationService,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        entries: Vec<(String, Vec<u8>)>,
        caller: &CallerWorkspace,
    ) {
        let packet = BootstrapPacket::from_entries(
            "P02-coordination-plane".into(),
            project.clone(),
            entries,
        )
        .expect("bootstrap packet");
        service
            .store
            .execute(&NormalizedCommand::BootstrapImport(
                super::super::bootstrap::NormalizedBootstrapImport::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    1,
                    packet,
                    caller.repository_directory().clone(),
                ),
            ))
            .await
            .expect("bootstrap import");
    }

    async fn accept_planning_actions(
        service: &CoordinationService,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        caller: &CallerWorkspace,
    ) {
        let action = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("initial imported planning review");
        assert_eq!(action.role, CoordinationRole::Reviewer);
        assert_eq!(action.stage, LifecycleStage::PlanningReview);
        let assignment = service
            .checkout_action(action, caller)
            .await
            .expect("planning review checkout");
        let verification = service
            .coordinator_verify(
                Parameters(VerifyRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    check_ids: None,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(caller.worktree_root()),
            )
            .await
            .expect("not-applicable verification output");
        assert_eq!(
            verification
                .structured_content
                .expect("structured verification")["required_gate"],
            "not_applicable"
        );
        submit_outcome(service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("planning review completion");
        submit_outcome(service, &assignment, SubmissionOutcome::Accepted)
            .await
            .expect("planning review acceptance");
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            0,
            "stages without required checks must advance without persisted gate evidence"
        );
    }

    async fn return_imported_candidate_for_authoring(
        service: &CoordinationService,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        caller: &CallerWorkspace,
    ) -> ActionRecord {
        let review = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("initial imported planning review");
        assert_eq!(review.role, CoordinationRole::Reviewer);
        assert_eq!(review.action, StoredActionKind::Review);
        assert_eq!(review.stage, LifecycleStage::PlanningReview);
        let assignment = service
            .checkout_action(review, caller)
            .await
            .expect("initial imported planning review checkout");
        let assignment_path =
            HierarchyPath::parse(&assignment.path).expect("planning review assignment path");
        let assignment_context =
            ContextDigest::parse(&assignment.context_digest).expect("planning review context");
        service
            .store
            .transition_assignment(
                workspace_id,
                &assignment_path,
                assignment.generation,
                &assignment_context,
                SubmissionOutcome::Returned,
            )
            .await
            .expect("return imported planning for authoring");
        let author = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("replacement planning author");
        assert_eq!(author.role, CoordinationRole::Coordinator);
        assert_eq!(author.action, StoredActionKind::Author);
        assert_eq!(author.stage, LifecycleStage::AuthoredPlanning);
        author
    }

    async fn publish_duplicate_snapshot(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) {
        let snapshot = store
            .latest_snapshot(workspace_id, project)
            .await
            .expect("current snapshot");
        let revisions = snapshot
            .revisions()
            .iter()
            .map(|(_, revision)| revision.clone())
            .collect::<Vec<_>>();
        let cursor = store
            .core_workspace_cursor(workspace_id)
            .await
            .expect("core cursor");
        store
            .execute(&NormalizedCommand::PublishSnapshot(
                NormalizedPublishSnapshot::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    cursor,
                    project.clone(),
                    revisions,
                )
                .expect("new snapshot command"),
            ))
            .await
            .expect("new snapshot");
    }

    async fn revise_document_and_publish_snapshot(
        service: &CoordinationService,
        caller: &CallerWorkspace,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        path: &str,
        objective: &str,
    ) -> String {
        let revisions = prepare_revised_document_snapshot(
            service,
            caller,
            workspace_id,
            project,
            path,
            objective,
        )
        .await;
        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions,
                    },
                },
                caller,
            )
            .await
            .expect("publish reconciled snapshot");
        service
            .store
            .latest_snapshot(workspace_id, project)
            .await
            .expect("replacement planning snapshot")
            .snapshot_id()
            .to_string()
    }

    async fn prepare_revised_document_snapshot(
        service: &CoordinationService,
        caller: &CallerWorkspace,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        path: &str,
        objective: &str,
    ) -> Vec<String> {
        let boundary = CoordinationCommandBoundary::new(service.store.clone());
        let document = boundary
            .read_document(
                caller.workspace_key(),
                DocumentReadRequest {
                    path: path.into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                    format: Some(crate::ReadFormat::Json),
                },
            )
            .await
            .expect("draft document");
        let objective_section = document
            .sections
            .iter()
            .find(|section| section.kind == SectionKindInput::Objective)
            .expect("objective section");
        let generation = document.generation.expect("draft generation");
        boundary
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: path.into(),
                    expected_generation: generation,
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: objective_section.section_id.clone(),
                        heading: objective_section.heading.clone(),
                        body: objective.into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                },
            )
            .await
            .expect("replace objective");
        boundary
            .publish_revision(
                caller.workspace_key(),
                PublishDocumentRevision::new(
                    path.into(),
                    generation.checked_add(1).expect("next draft generation"),
                ),
            )
            .await
            .expect("publish replacement revision");
        let connection = service.store.database.connect().expect("connection");
        let mut revision_rows = connection
            .sql_query(
                "SELECT revision_path
                 FROM coordination_document_revisions
                 WHERE workspace_id = ? AND entity_path = ?
                 ORDER BY revision_number DESC
                 LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                ],
            )
            .await
            .expect("latest revision query");
        let replacement_revision = RevisionPath::parse(
            &revision_rows
                .next()
                .await
                .expect("latest revision row")
                .expect("published replacement revision")
                .get::<String>(0)
                .expect("replacement revision path"),
        )
        .expect("replacement revision");
        let prior = service
            .store
            .latest_snapshot(workspace_id, project)
            .await
            .expect("prior planning snapshot");
        let mut revisions = prior
            .revisions()
            .iter()
            .map(|(entity, revision)| {
                if entity.to_string() == path {
                    replacement_revision.clone()
                } else {
                    revision.clone()
                }
            })
            .collect::<Vec<_>>();
        revisions.sort();
        revisions.iter().map(ToString::to_string).collect()
    }

    async fn create_task_and_publish_snapshot(
        service: &CoordinationService,
        caller: &CallerWorkspace,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        path: &str,
        title: &str,
        creation: CoordinatorCreationContext,
    ) -> String {
        create_task_revision(service, caller, path, title, creation).await;
        let prior = service
            .store
            .latest_snapshot(workspace_id, project)
            .await
            .expect("prior planning snapshot");
        let mut revisions = prior
            .revisions()
            .iter()
            .map(|(_, revision)| revision.clone())
            .collect::<Vec<_>>();
        revisions.push(RevisionPath::parse(&format!("{path}/V01")).expect("new task revision"));
        revisions.sort();
        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        revisions: revisions.iter().map(ToString::to_string).collect(),
                    },
                },
                caller,
            )
            .await
            .expect("publish snapshot with new task");
        service
            .store
            .latest_snapshot(workspace_id, project)
            .await
            .expect("snapshot with new task")
            .snapshot_id()
            .to_string()
    }

    async fn create_task_revision(
        service: &CoordinationService,
        caller: &CallerWorkspace,
        path: &str,
        title: &str,
        creation: CoordinatorCreationContext,
    ) {
        let path = HierarchyPath::parse(path).expect("canonical task path");
        let created = service
            .coordinator_create(
                Parameters(CoordinatorCreateRequest {
                    parent: path.parent().map(|parent| parent.to_string()),
                    title: title.to_owned(),
                    expected_workspace_cursor: creation.expected_workspace_cursor,
                    authorization: Some(creation.authorization),
                }),
                CallerMetadata::for_worktree(Path::new(
                    caller.observation().worktree_root().as_str(),
                )),
            )
            .await
            .expect("canonical task creation")
            .0;
        assert_eq!(created.path, path.to_string());
        let boundary = CoordinationCommandBoundary::new(service.store.clone());
        boundary
            .edit(
                caller.workspace_key(),
                CoordinatorEditRequest {
                    path: path.to_string(),
                    expected_generation: 0,
                    document_operations: vec![DocumentEditInput::Insert {
                        parent_section_id: None,
                        ordinal: 1,
                        heading: "Objective".into(),
                        body: "Implement the newly planned task.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                },
            )
            .await
            .expect("author task");
        boundary
            .publish_revision(
                caller.workspace_key(),
                PublishDocumentRevision::new(path.to_string(), 1),
            )
            .await
            .expect("publish task revision");
    }

    async fn active_action_identifier(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        path: &str,
        action_kind: &str,
    ) -> String {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT action_id FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
                   AND invalidated_sequence IS NULL
                 ORDER BY generation DESC LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                    Value::Text(action_kind.to_owned()),
                ],
            )
            .await
            .expect("active action identifier query");
        rows.next()
            .await
            .expect("active action identifier row")
            .expect("active action identifier exists")
            .get::<String>(0)
            .expect("active action identifier")
    }

    async fn active_action(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        path: &str,
        action_kind: &str,
    ) -> (u64, String, Option<String>) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT generation, state, planning_snapshot_id
                 FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
                   AND invalidated_sequence IS NULL
                 ORDER BY generation DESC LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                    Value::Text(action_kind.to_owned()),
                ],
            )
            .await
            .expect("active action query");
        let row = rows
            .next()
            .await
            .expect("active action row")
            .expect("active action exists");
        (
            u64::try_from(row.get::<i64>(0).expect("generation")).expect("nonnegative generation"),
            row.get::<String>(1).expect("state"),
            row.get::<Option<String>>(2).expect("snapshot"),
        )
    }

    async fn active_action_exists(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        path: &str,
        action_kind: &str,
    ) -> bool {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT 1 FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
                   AND invalidated_sequence IS NULL LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                    Value::Text(action_kind.to_owned()),
                ],
            )
            .await
            .expect("active action existence query");
        rows.next()
            .await
            .expect("active action existence row")
            .is_some()
    }

    async fn planning_basis(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> (Option<String>, Option<String>, Option<String>) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT accepted_snapshot_id, candidate_snapshot_id, interrupted_stage
                 FROM coordination_project_planning_projection
                 WHERE workspace_id = ? AND project_path = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project.to_string()),
                ],
            )
            .await
            .expect("planning basis query");
        let row = rows
            .next()
            .await
            .expect("planning basis row")
            .expect("planning basis exists");
        (
            row.get::<Option<String>>(0).expect("accepted basis"),
            row.get::<Option<String>>(1).expect("candidate basis"),
            row.get::<Option<String>>(2).expect("interrupted stage"),
        )
    }

    async fn accept_current_planning_review(
        service: &CoordinationService,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        caller: &CallerWorkspace,
    ) {
        let review = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("planning review");
        assert_eq!(review.stage, LifecycleStage::PlanningReview);
        let assignment = service
            .checkout_action(review, caller)
            .await
            .expect("planning review checkout");
        submit_outcome(service, &assignment, SubmissionOutcome::Completed)
            .await
            .expect("planning review completion");
        submit_outcome(service, &assignment, SubmissionOutcome::Accepted)
            .await
            .expect("planning review acceptance");
    }

    async fn protected_evidence_bytes(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
    ) -> Vec<u8> {
        let connection = store.database.connect().expect("connection");
        let mut evidence = Vec::new();
        for (tag, query) in [
            (
                "findings",
                "SELECT json_array(
                    finding_id, snapshot_id, revision_id, section_id, assignment_id,
                    severity, summary, detail, disposition, recorded_sequence,
                    invalidated_sequence
                 ) FROM coordination_findings
                 WHERE workspace_id = ? ORDER BY finding_id",
            ),
            (
                "git_spans",
                "SELECT json_array(
                    git_span_id, git_basis_id, assignment_id, target_path, head_commit
                 ) FROM coordination_git_spans
                 WHERE workspace_id = ? ORDER BY git_span_id",
            ),
            (
                "git_commits",
                "SELECT json_array(
                    span.git_span_id, span_commit.ordinal, span_commit.commit_id,
                    span_commit.tree_id, span_commit.parents_json,
                    span_commit.changed_paths_json
                 ) FROM coordination_git_spans span
                 JOIN coordination_git_span_commits span_commit
                   ON span_commit.git_span_id = span.git_span_id
                 WHERE span.workspace_id = ?
                 ORDER BY span.git_span_id, span_commit.ordinal",
            ),
        ] {
            let mut rows = connection
                .sql_query(query, vec![Value::Text(workspace_id.to_string())])
                .await
                .expect("protected evidence query");
            while let Some(row) = rows.next().await.expect("protected evidence row") {
                evidence.push((tag, row.get::<String>(0).expect("protected evidence")));
            }
        }
        serde_json::to_vec(&evidence).expect("protected evidence serialization")
    }

    async fn tamper_role_event_payload(
        store: &CoordinationStore,
        command_kind: &str,
        mutate: impl FnOnce(&mut serde_json::Value),
    ) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT sequence, payload_json FROM coordination_role_events
                 WHERE command_kind = ? ORDER BY sequence DESC LIMIT 1",
                vec![Value::Text(command_kind.to_owned())],
            )
            .await
            .expect("role event query");
        let row = rows
            .next()
            .await
            .expect("role event row")
            .expect("role event exists");
        let sequence = row.get::<i64>(0).expect("role event sequence");
        let mut payload =
            serde_json::from_str::<serde_json::Value>(&row.get::<String>(1).expect("role payload"))
                .expect("role payload JSON");
        mutate(&mut payload);
        let payload_json = serde_json::to_string(&payload).expect("tampered role payload JSON");
        let command_digest = super::super::sha256::digest_hex(payload_json.as_bytes());
        connection
            .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
            .await
            .expect("drop role event update guard");
        connection
            .sql_execute(
                "UPDATE coordination_role_events
                 SET command_json = ?, payload_json = ?, command_digest = ?
                 WHERE sequence = ?",
                vec![
                    Value::Text(payload_json.clone()),
                    Value::Text(payload_json),
                    Value::Text(command_digest),
                    Value::Integer(sequence),
                ],
            )
            .await
            .expect("tamper role event");
    }

    async fn append_role_event_payload(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        command_kind: &str,
        subject: &HierarchyPath,
        payload: serde_json::Value,
    ) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COALESCE(MAX(sequence), 0) + 1
                     FROM coordination_role_events),
                    (SELECT COALESCE(MAX(workspace_sequence), 0) + 1
                     FROM coordination_role_events WHERE workspace_id = ?)",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .expect("next role event sequence query");
        let row = rows
            .next()
            .await
            .expect("next role event sequence row")
            .expect("next role event sequences");
        let sequence = row.get::<i64>(0).expect("next role event sequence");
        let workspace_sequence = row.get::<i64>(1).expect("next workspace role sequence");
        let payload_json = serde_json::to_string(&payload).expect("role payload JSON");
        let command_digest = super::super::sha256::digest_hex(payload_json.as_bytes());
        connection
            .sql_execute(
                "INSERT INTO coordination_role_events (
                    sequence, event_id, workspace_sequence, workspace_id, command_digest,
                    command_kind, subject_path, command_json, payload_json
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Integer(sequence),
                    Value::Text(uuid::Uuid::now_v7().to_string()),
                    Value::Integer(workspace_sequence),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(command_digest),
                    Value::Text(command_kind.to_owned()),
                    Value::Text(subject.to_string()),
                    Value::Text(payload_json.clone()),
                    Value::Text(payload_json),
                ],
            )
            .await
            .expect("append role event payload");
    }

    async fn action_dependencies(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        path: &str,
    ) -> Vec<String> {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT dependency_path
                 FROM coordination_action_dependencies
                 WHERE action_id = (
                    SELECT action_id FROM coordination_action_projection
                    WHERE workspace_id = ? AND target_path = ?
                      AND invalidated_sequence IS NULL
                    ORDER BY generation DESC LIMIT 1
                 )
                 ORDER BY dependency_path",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                ],
            )
            .await
            .expect("action dependency query");
        let mut dependencies = Vec::new();
        while let Some(row) = rows.next().await.expect("action dependency row") {
            dependencies.push(row.get::<String>(0).expect("dependency path"));
        }
        dependencies
    }

    async fn record_planning_finding(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        target: &str,
    ) -> String {
        let snapshot = store
            .latest_snapshot(workspace_id, project)
            .await
            .expect("planning snapshot for finding");
        let revision = snapshot
            .revisions()
            .iter()
            .find_map(|(path, revision)| (path.to_string() == target).then_some(revision.clone()))
            .expect("target revision for finding");
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT section.section_id
                 FROM coordination_document_revisions revision
                 JOIN coordination_revision_sections section
                   ON section.revision_id = revision.revision_id
                 WHERE revision.workspace_id = ? AND revision.revision_path = ?
                   AND section.archived = 0
                 ORDER BY section.ordinal, section.section_id LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(revision.to_string()),
                ],
            )
            .await
            .expect("finding section query");
        let section_id = SectionId::parse(
            rows.next()
                .await
                .expect("finding section row")
                .expect("finding section exists")
                .get::<String>(0)
                .expect("finding section"),
        )
        .expect("finding section identity");
        let cursor = store
            .core_workspace_cursor(workspace_id)
            .await
            .expect("finding cursor");
        store
            .execute(&NormalizedCommand::RecordFinding(
                NormalizedRecordFinding::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    cursor,
                    snapshot.snapshot_id().clone(),
                    revision,
                    section_id.clone(),
                    FindingSeverity::Medium,
                    Title::normalize("Candidate isolation finding").expect("finding summary"),
                    Body::normalize("Must survive an unaccepted planning candidate.")
                        .expect("finding detail"),
                ),
            ))
            .await
            .expect("record planning finding");
        let connection = store.database.connect().expect("finding read connection");
        let mut rows = connection
            .sql_query(
                "SELECT finding_id FROM coordination_findings
                 WHERE workspace_id = ? AND section_id = ?
                 ORDER BY recorded_sequence DESC LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(section_id.to_string()),
                ],
            )
            .await
            .expect("recorded finding query");
        rows.next()
            .await
            .expect("recorded finding row")
            .expect("recorded finding exists")
            .get::<String>(0)
            .expect("recorded finding identity")
    }

    async fn finding_is_current(store: &CoordinationStore, finding_id: &str) -> bool {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT invalidated_sequence IS NULL FROM coordination_findings
                 WHERE finding_id = ? LIMIT 1",
                vec![Value::Text(finding_id.to_owned())],
            )
            .await
            .expect("finding state query");
        rows.next()
            .await
            .expect("finding state row")
            .expect("finding exists")
            .get::<i64>(0)
            .expect("finding state")
            != 0
    }

    async fn accepted_action_ids(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        path: &str,
    ) -> Vec<String> {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT action_id FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND state = 'accepted'
                   AND invalidated_sequence IS NULL
                 ORDER BY action_kind, action_id",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_owned()),
                ],
            )
            .await
            .expect("accepted actions query");
        let mut ids = Vec::new();
        while let Some(row) = rows.next().await.expect("accepted action row") {
            ids.push(row.get::<String>(0).expect("accepted action id"));
        }
        ids
    }

    async fn action_is_invalidated(store: &CoordinationStore, action_id: &str) -> bool {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT invalidated_sequence IS NOT NULL FROM coordination_action_projection
                 WHERE action_id = ? LIMIT 1",
                vec![Value::Text(action_id.to_owned())],
            )
            .await
            .expect("invalidated action query");
        rows.next()
            .await
            .expect("invalidated action row")
            .expect("invalidated action exists")
            .get::<i64>(0)
            .expect("invalidation flag")
            != 0
    }

    struct SnapshotReplacement<'a> {
        entity_path: &'a str,
        prior_revision_path: &'a str,
        replacement_revision_path: &'a str,
        replacement_objective: &'a str,
    }

    async fn assert_unaccepted_snapshots_preserve_frozen_prompt(
        service: &CoordinationService,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        assignment: &AssignmentView,
        prompt: &PromptEnvelope,
        snapshot_id: &str,
    ) {
        let sibling_snapshot_id = publish_changed_selection_snapshot(
            &service.store,
            workspace_id,
            project,
            snapshot_id,
            SnapshotReplacement {
                entity_path: "P02/I01/S01/C01/T03",
                prior_revision_path: "P02/I01/S01/C01/T03/V01",
                replacement_revision_path: "P02/I01/S01/C01/T03/V02",
                replacement_objective: "Changed unrelated sibling objective.",
            },
        )
        .await;
        let still_valid = service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path.clone(),
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(Path::new(&assignment.repository.worktree_root)),
            )
            .await
            .expect("unrelated sibling revision must not invalidate the frozen prompt")
            .structured_content
            .expect("structured prompt");
        assert_eq!(
            serde_json::from_value::<PromptEnvelope>(still_valid).expect("current prompt"),
            *prompt
        );

        publish_changed_selection_snapshot(
            &service.store,
            workspace_id,
            project,
            &sibling_snapshot_id,
            SnapshotReplacement {
                entity_path: "P02/I01/S01/C01/T01",
                prior_revision_path: "P02/I01/S01/C01/T01/V01",
                replacement_revision_path: "P02/I01/S01/C01/T01/V02",
                replacement_objective: "Changed direct dependency objective.",
            },
        )
        .await;
        let unchanged = service
            .worker_prompt(
                Parameters(PromptRequest {
                    path: assignment.path.clone(),
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(Path::new(&assignment.repository.worktree_root)),
            )
            .await
            .expect("unaccepted dependency revision must preserve the frozen prompt")
            .structured_content
            .expect("structured prompt");
        assert_eq!(
            serde_json::from_value::<PromptEnvelope>(unchanged).expect("current prompt"),
            *prompt
        );
    }

    async fn publish_changed_selection_snapshot(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
        prior_snapshot_id: &str,
        replacement: SnapshotReplacement<'_>,
    ) -> String {
        let revision_id = super::super::domain::DocumentRevisionId::generate().to_string();
        let snapshot_id = super::super::domain::PlanningSnapshotId::generate().to_string();
        let revision_digest = super::super::sha256::digest_hex(
            format!(
                "changed revision:{}:{}",
                replacement.entity_path, replacement.replacement_revision_path
            )
            .as_bytes(),
        );
        let snapshot_digest = super::super::sha256::digest_hex(
            format!(
                "changed snapshot:{prior_snapshot_id}:{}",
                replacement.replacement_revision_path
            )
            .as_bytes(),
        );
        let connection = store.database.connect().expect("connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_document_revisions (
                    revision_id, workspace_id, document_id, revision_number, revision_path,
                    entity_path, title, content_digest, published_sequence
                 )
                 SELECT ?, workspace_id, document_id, 2, ?, entity_path, title, ?, 10000
                 FROM coordination_document_revisions
                 WHERE workspace_id = ? AND revision_path = ?",
                vec![
                    Value::Text(revision_id.clone()),
                    Value::Text(replacement.replacement_revision_path.to_owned()),
                    Value::Text(revision_digest),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(replacement.prior_revision_path.to_owned()),
                ],
            )
            .await
            .expect("changed selected revision");
        connection
            .sql_execute(
                "INSERT INTO coordination_revision_sections (
                    revision_id, section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived
                 )
                 SELECT ?, section_id, parent_section_id, ordinal, heading,
                        CASE WHEN section_kind = 'objective' THEN ?
                             ELSE body END,
                        section_kind, archived
                 FROM coordination_revision_sections
                 WHERE revision_id = (
                    SELECT revision_id FROM coordination_document_revisions
                    WHERE workspace_id = ? AND revision_path = ?
                 )",
                vec![
                    Value::Text(revision_id.clone()),
                    Value::Text(replacement.replacement_objective.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(replacement.prior_revision_path.to_owned()),
                ],
            )
            .await
            .expect("changed selected sections");
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 )
                 SELECT ?, ?, ?, ?, COALESCE(MAX(published_sequence), 0) + 1
                 FROM coordination_planning_snapshots",
                vec![
                    Value::Text(snapshot_id.clone()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project.to_string()),
                    Value::Text(snapshot_digest),
                ],
            )
            .await
            .expect("changed dependency snapshot");
        connection
            .sql_execute(
                "INSERT INTO coordination_snapshot_revisions (snapshot_id, revision_id, entity_path)
                 SELECT ?, CASE WHEN entity_path = ? THEN ? ELSE revision_id END, entity_path
                 FROM coordination_snapshot_revisions WHERE snapshot_id = ?",
                vec![
                    Value::Text(snapshot_id.clone()),
                    Value::Text(replacement.entity_path.to_owned()),
                    Value::Text(revision_id),
                    Value::Text(prior_snapshot_id.to_owned()),
                ],
            )
            .await
            .expect("changed snapshot selections");
        snapshot_id
    }

    async fn submit_outcome(
        service: &CoordinationService,
        assignment: &AssignmentView,
        outcome: SubmissionOutcome,
    ) -> Result<OperationResult, ToolError> {
        let caller = caller_workspace(Path::new(&assignment.repository.worktree_root)).await;
        service
            .submit(
                CoordinatorSubmitRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    outcome,
                    summary: None,
                },
                &caller,
            )
            .await
    }

    async fn verify_outcome(
        service: &CoordinationService,
        assignment: &AssignmentView,
        check_ids: Option<Vec<String>>,
    ) -> serde_json::Value {
        service
            .coordinator_verify(
                Parameters(VerifyRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    check_ids,
                    format: Some(crate::ReadFormat::Json),
                }),
                caller_metadata(Path::new(&assignment.repository.worktree_root)),
            )
            .await
            .expect("verification")
            .structured_content
            .expect("structured verification")
    }

    fn assert_required_gate_error(result: Result<OperationResult, ToolError>) {
        let error = result.expect_err("ungated terminal outcome was submitted");
        match error {
            ToolError::Domain(failure) => assert_eq!(
                failure.message,
                "assignment has no complete passing required verification gate"
            ),
            ToolError::Authority(failure) => {
                panic!("unexpected authority error: {}", failure.failure.message)
            }
            ToolError::Protocol(error) => panic!("unexpected protocol error: {error}"),
        }
    }

    async fn table_count(store: &CoordinationStore, table: &str) -> u64 {
        assert!(matches!(
            table,
            "coordination_git_events"
                | "coordination_git_spans"
                | "coordination_git_operations"
                | "coordination_verification_runs"
                | "coordination_workspace_runtime"
        ));
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                &format!("SELECT COUNT(*) FROM {table}"),
                Vec::<Value>::new(),
            )
            .await
            .expect("count query");
        u64::try_from(
            rows.next()
                .await
                .expect("count row")
                .expect("count exists")
                .get::<i64>(0)
                .expect("count value"),
        )
        .expect("nonnegative count")
    }

    async fn action_projection_count(store: &CoordinationStore) -> u64 {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT COUNT(*) FROM coordination_action_projection",
                Vec::<Value>::new(),
            )
            .await
            .expect("action projection count query");
        u64::try_from(
            rows.next()
                .await
                .expect("action projection count row")
                .expect("action projection count")
                .get::<i64>(0)
                .expect("action projection count value"),
        )
        .expect("nonnegative action projection count")
    }

    async fn imported_path_and_allocation_counts(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
    ) -> (u64, u64) {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_entity_projection
                     WHERE workspace_id = ? AND canonical_path = ?),
                    (SELECT COUNT(*) FROM coordination_allocation_history
                     WHERE workspace_id = ? AND canonical_path = ?)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await
            .expect("imported durability query");
        let row = rows
            .next()
            .await
            .expect("imported durability row")
            .expect("imported durability counts");
        (
            u64::try_from(row.get::<i64>(0).expect("entity count"))
                .expect("nonnegative entity count"),
            u64::try_from(row.get::<i64>(1).expect("allocation count"))
                .expect("nonnegative allocation count"),
        )
    }

    async fn finding_disposition(store: &CoordinationStore, finding_id: &str) -> String {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT disposition FROM coordination_findings WHERE finding_id = ? LIMIT 1",
                vec![Value::Text(finding_id.to_owned())],
            )
            .await
            .expect("finding query");
        rows.next()
            .await
            .expect("finding row")
            .expect("finding exists")
            .get::<String>(0)
            .expect("finding disposition")
    }

    fn bootstrap_entries() -> Vec<(String, Vec<u8>)> {
        [
            (
                "P02-coordination-plane-directive.md",
                "P02",
                "Coordination Plane",
            ),
            (
                "initiatives/P02-I01-path-driven.md",
                "P02/I01",
                "Path Driven",
            ),
            (
                "sequences/P02-I01-S01-replacement.md",
                "P02/I01/S01",
                "Replacement",
            ),
            (
                "cycles/P02-I01-S01-C01-replacement.md",
                "P02/I01/S01/C01",
                "Replacement",
            ),
            (
                "tasks/P02-I01-S01-C01-T01-role-operations.md",
                "P02/I01/S01/C01/T01",
                "Role Operations",
            ),
        ]
        .into_iter()
        .map(|(relative, path, title)| {
            (
                relative.into(),
                format!("# {path} {title}\n\n## 01. Objective\n\nComplete {path}.\n").into_bytes(),
            )
        })
        .collect()
    }

    fn independent_task_entries() -> Vec<(String, Vec<u8>)> {
        let mut entries = bootstrap_entries();
        entries.push((
            "tasks/P02-I01-S01-C01-T02-second.md".into(),
            b"# P02/I01/S01/C01/T02 Second\n\n## 01. Objective\n\nComplete the second task.\n"
                .to_vec(),
        ));
        entries
    }

    fn three_independent_task_entries() -> Vec<(String, Vec<u8>)> {
        let mut entries = independent_task_entries();
        entries.push((
            "tasks/P02-I01-S01-C01-T03-third.md".into(),
            b"# P02/I01/S01/C01/T03 Third\n\n## 01. Objective\n\nComplete the third task.\n"
                .to_vec(),
        ));
        entries
    }

    fn dependency_prompt_entries() -> Vec<(String, Vec<u8>)> {
        [
            (
                "P02-coordination-plane-directive.md",
                "# P02 Coordination Plane\n\n## 01. Objective\n\nProject objective.\n",
            ),
            (
                "initiatives/P02-I01-path-driven.md",
                "# P02/I01 Path Driven\n\n## 01. Objective\n\nInitiative objective.\n",
            ),
            (
                "sequences/P02-I01-S01-replacement.md",
                "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nSequence objective.\n\n## 02. Dependencies\n\nT03 -> T01 -> T02\n",
            ),
            (
                "cycles/P02-I01-S01-C01-replacement.md",
                "# P02/I01/S01/C01 Replacement\n\n## 01. Objective\n\nCycle objective.\n",
            ),
            (
                "tasks/P02-I01-S01-C01-T01-direct-dependency.md",
                concat!(
                    "# P02/I01/S01/C01/T01 Direct Dependency\n\n",
                    "## 01. Objective\n\nDirect dependency objective.\n\n",
                    "## 02. Constraints\n\nDirect dependency constraint.\n\n",
                    "## 03. Acceptance\n\nDirect dependency acceptance.\n\n",
                    "## 04. Return Contract\n\nDirect dependency return.\n\n",
                    "## 05. Dependencies\n\nT03 -> T01 TRANSITIVE_DEPENDENCY\n",
                ),
            ),
            (
                "tasks/P02-I01-S01-C01-T02-target.md",
                concat!(
                    "# P02/I01/S01/C01/T02 Target\n\n",
                    "## 01. Objective\n\nTarget objective.\n\n",
                    "## 02. Acceptance\n\nTarget acceptance.\n",
                ),
            ),
            (
                "tasks/P02-I01-S01-C01-T03-unrelated.md",
                "# P02/I01/S01/C01/T03 Unrelated\n\n## 01. Objective\n\nUNRELATED_SIBLING\n",
            ),
        ]
        .into_iter()
        .map(|(path, body)| (path.into(), body.as_bytes().to_vec()))
        .collect()
    }

    fn planning_review_prompt_entries() -> Vec<(String, Vec<u8>)> {
        [
            (
                "P02-coordination-plane-directive.md",
                concat!(
                    "# P02 Coordination Plane\n\n",
                    "## 01. Purpose\n\nProject purpose.\n\n",
                    "## 02. Design\n\nPLANNING_NARRATIVE\n\n",
                    "## 03. Acceptance\n\nProject acceptance.\n",
                ),
            ),
            (
                "initiatives/P02-I01-path-driven.md",
                "# P02/I01 Path Driven\n\n## 01. Objective\n\nInitiative objective.\n",
            ),
            (
                "sequences/P02-I01-S01-replacement.md",
                "# P02/I01/S01 Replacement\n\n## 01. Objective\n\nSequence objective.\n",
            ),
            (
                "cycles/P02-I01-S01-C01-replacement.md",
                "# P02/I01/S01/C01 Replacement\n\n## 01. Objective\n\nCycle objective.\n",
            ),
            (
                "tasks/P02-I01-S01-C01-T01-implementation.md",
                "# P02/I01/S01/C01/T01 Implementation\n\n## 01. Objective\n\nTask objective.\n",
            ),
        ]
        .into_iter()
        .map(|(path, body)| (path.into(), body.as_bytes().to_vec()))
        .collect()
    }

    fn assert_direct_dependency_prompt(prompt: &PromptEnvelope) {
        assert_eq!(
            prompt.dependencies,
            ["P02/I01/S01/C01/T01 @ P02/I01/S01/C01/T01/V01"]
        );
        let direct_sections = prompt
            .relevant_sections
            .iter()
            .filter(|section| section.document_path == "P02/I01/S01/C01/T01")
            .collect::<Vec<_>>();
        assert_eq!(
            direct_sections
                .iter()
                .map(|section| section.revision_path.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["P02/I01/S01/C01/T01/V01"])
        );
        assert_eq!(
            direct_sections
                .iter()
                .map(|section| section.kind)
                .collect::<Vec<_>>(),
            [
                SectionKindInput::Objective,
                SectionKindInput::Constraint,
                SectionKindInput::Acceptance,
                SectionKindInput::ReturnContract,
            ]
        );
        let serialized = serde_json::to_string(prompt).expect("serialized prompt");
        assert!(!serialized.contains("UNRELATED_SIBLING"));
        assert!(!serialized.contains("TRANSITIVE_DEPENDENCY"));
        assert!(!serialized.contains("T03"));
    }

    struct SubmitRepository {
        root: PathBuf,
    }

    impl SubmitRepository {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "surgeist-agent-t04-submit-{}",
                uuid::Uuid::now_v7()
            ));
            fs::create_dir_all(root.join(".surgeist")).expect("repository");
            git(&root, &["init", "-b", "main"]);
            git(&root, &["config", "user.name", "Surgeist Test"]);
            git(&root, &["config", "user.email", "surgeist@example.invalid"]);
            Self { root }
        }

        fn canonical_path(&self) -> PathBuf {
            self.root.canonicalize().expect("canonical repository")
        }

        fn head(&self) -> String {
            git(&self.root, &["rev-parse", "HEAD"])
        }

        fn write_policy(&self, bytes: &[u8]) {
            fs::write(self.root.join(".surgeist/checks.json"), bytes).expect("policy");
        }

        fn write_project_entries(&self, project_folder: &str, entries: Vec<(String, Vec<u8>)>) {
            let root = self.root.join("plans").join(project_folder);
            for (relative, bytes) in entries {
                let target = root.join(relative);
                fs::create_dir_all(target.parent().expect("project entry parent"))
                    .expect("project entry directory");
                fs::write(target, bytes).expect("project entry");
            }
        }

        fn commit_all(&self, message: &str) {
            git(&self.root, &["add", "--all"]);
            git(&self.root, &["commit", "-m", message]);
        }

        fn commit_source_change(&self) {
            fs::create_dir_all(self.root.join("src")).expect("source directory");
            fs::write(self.root.join("src/lib.rs"), "pub fn implemented() {}\n")
                .expect("source change");
            self.commit_all("implement assignment");
        }

        fn write_followup_source_change(&self) {
            fs::write(
                self.root.join("src/lib.rs"),
                "pub fn implemented() {}\npub fn changed_after_verify() {}\n",
            )
            .expect("follow-up source change");
        }

        fn commit_followup_source_change(&self) {
            self.write_followup_source_change();
            self.commit_all("change assignment after verification");
        }

        fn add_worktree(&self) -> PathBuf {
            let linked = std::env::temp_dir().join(format!(
                "surgeist-agent-linked-submit-{}",
                uuid::Uuid::now_v7()
            ));
            let output = Command::new("git")
                .args(["worktree", "add", "-b"])
                .arg(format!("linked-{}", uuid::Uuid::now_v7()))
                .arg(&linked)
                .current_dir(&self.root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .expect("add linked worktree");
            assert!(
                output.status.success(),
                "git worktree add: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            linked.canonicalize().expect("canonical linked worktree")
        }

        fn remove_worktree(&self, linked: &Path) {
            let output = Command::new("git")
                .args(["worktree", "remove", "--force"])
                .arg(linked)
                .current_dir(&self.root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .expect("remove linked worktree");
            assert!(
                output.status.success(),
                "git worktree remove: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    impl Drop for SubmitRepository {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn git(root: &Path, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run Git");
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("Git UTF-8")
            .trim()
            .into()
    }

    fn assert_closed_schema(value: &serde_json::Value, tool: &str) {
        match value {
            serde_json::Value::Object(object) => {
                assert!(
                    !object.contains_key("$ref"),
                    "{tool} contains a schema reference"
                );
                if object.get("type").and_then(serde_json::Value::as_str) == Some("array") {
                    assert!(
                        object.contains_key("items") || object.contains_key("prefixItems"),
                        "{tool} contains an unconstrained array"
                    );
                }
                for nested in object.values() {
                    assert_closed_schema(nested, tool);
                }
            }
            serde_json::Value::Array(values) => {
                for nested in values {
                    assert_closed_schema(nested, tool);
                }
            }
            _ => {}
        }
    }

    fn object_schema_with_property<'a>(
        value: &'a serde_json::Value,
        property: &str,
    ) -> Option<&'a serde_json::Value> {
        if value.get("type").and_then(serde_json::Value::as_str) == Some("object")
            && value
                .get("properties")
                .and_then(serde_json::Value::as_object)
                .is_some_and(|properties| properties.contains_key(property))
        {
            return Some(value);
        }
        match value {
            serde_json::Value::Object(object) => object
                .values()
                .find_map(|nested| object_schema_with_property(nested, property)),
            serde_json::Value::Array(values) => values
                .iter()
                .find_map(|nested| object_schema_with_property(nested, property)),
            _ => None,
        }
    }

    fn discriminator_values<'a>(
        value: &'a serde_json::Value,
        discriminator: &str,
    ) -> BTreeSet<&'a str> {
        let mut values = BTreeSet::new();
        collect_discriminator_values(value, discriminator, &mut values);
        values
    }

    fn collect_discriminator_values<'a>(
        value: &'a serde_json::Value,
        discriminator: &str,
        values: &mut BTreeSet<&'a str>,
    ) {
        match value {
            serde_json::Value::Object(object) => {
                if let Some(value) = object
                    .get("properties")
                    .and_then(|properties| properties.get(discriminator))
                    .and_then(|property| property.get("const"))
                    .and_then(serde_json::Value::as_str)
                {
                    values.insert(value);
                }
                for nested in object.values() {
                    collect_discriminator_values(nested, discriminator, values);
                }
            }
            serde_json::Value::Array(nested) => {
                for value in nested {
                    collect_discriminator_values(value, discriminator, values);
                }
            }
            _ => {}
        }
    }
}
