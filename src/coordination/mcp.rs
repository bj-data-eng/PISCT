use super::transaction_boundary::StoreSql as _;

use std::{
    borrow::Cow,
    collections::BTreeSet,
    convert::Infallible,
    fmt,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use rmcp::{
    ErrorData, Json, RoleServer, ServerHandler,
    handler::server::{
        router::tool::ToolRouter,
        tool::{IntoCallToolResult, ToolCallContext},
        wrapper::Parameters,
    },
    model::{
        CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
        DiscoverResult, ExtensionCapabilities, Implementation, InitializeRequestParams,
        InitializeResult, InitializeResultMethod, ListPromptsResult, ListResourcesResult,
        ListToolsResult, MetaObject, PaginatedRequestParams, ProtocolVersion,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
        ResourceContents, ResourcesCapability, ServerCapabilities, ServerInfo, ToolsCapability,
    },
    service::{RequestContext, RunningService},
    tool, tool_handler, tool_router,
};
use serde::Serialize;
use serde_json::json;
use turso::Value;

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, NormalizedBootstrapImport},
    check_policy::load_accepted_policy,
    closure::{AcceptedPlanningReference, ResolutionTarget, ResolutionTargetKind, SprawlVerdict},
    command_boundary::{
        CoordinationCommandBoundary, PublishDocumentRevision, document_read_anchor,
    },
    commit_message::{ValidateCommitMessageRequest, validate_commit_message},
    control_contracts::{NormalizedCheckoutRequest, NormalizedSubmissionOutcome},
    document::NormalizedPublishSnapshot,
    domain::{
        AssignmentId, AuthoredCreateIntent, CommandId, ContentDigest, ContextDigest,
        CoordinationRole, CreateRequestKey, LifecycleStage, NormalizedCommand,
        RepositoryRelativePath, Title, WorkspaceAllocationCursor, WorkspaceDisplayLabel,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    git_adapter::inspect_worktree,
    git_operation::GitOperationError,
    git_publication::{PublicationTarget, RemoteName},
    git_span::{AssignmentGitBasis, AuthorizedWriteSet},
    git_store::{GitCheckoutRequest, ReservationRelease},
    issue_mutation::IssueReferenceAuthority,
    issue_status::{IssueReadError, IssueSearchError},
    issues::{
        IssueId, IssueModelError, NormalizedFinalIssueRead, NormalizedIssueCreate,
        NormalizedIssueSearch, NormalizedIssueUpdate,
    },
    lifecycle::sequence_materialization::AuthoredCycleMaterialization,
    lifecycle::{
        ActionRecord, BoundaryReviewFindingInput as LifecycleBoundaryFindingInput,
        CheckoutEligibilityContext, CheckoutMutation, CheckoutReceiptRequest,
        ForeignProjectResolution, FrozenAssignmentContext, LegalWorkInspection, LifecycleError,
        PreparedAssignmentCheckout, StoredActionKind, StoredAssignmentState,
        assignment_authority_context_digest, checkout_eligibility_digest, project_of,
    },
    mcp_support::{
        WIDGET_HTML, WIDGET_MIME_TYPE, WIDGET_URI, closed_structured_response,
        inline_tool_router_schemas, read_output_schema, widget_meta,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    planning_review::NormalizedPlanningReviewReport,
    prompt::compile_prompt,
    protocol_transport::StatelessIoTransport,
    read_output::{concise_response, generation_preview_text},
    renderer::GenerationPreview,
    request_workspace::{
        CallerMetadata, CallerWorkspace, CallerWorkspaceError, RequestCancellation,
        admit_request_context,
    },
    review_graph::{ReviewDisposition, ReviewFindingSeverity},
    review_graph_storage,
    role::issue_contract::{
        IssueCreateRequest, IssueCreateResult, IssueReadRequest as FinalIssueReadRequest,
        IssueReadResult as FinalIssueReadResult, IssueSearchRequest, IssueUpdateRequest,
        IssueUpdateResult,
    },
    role::{
        ActionInput, AdminCorrectionOperation, AdminCorrectionRequest, AdminImportRequest,
        AdminPurgeRequest, AssignmentStateInput, AssignmentView, CoordinatorCreateReference,
        CoordinatorCreateRequest as AllocationRequest,
        CoordinatorCreateResult as AllocatedCreateResult, CoordinatorCreationContext,
        CoordinatorEditRequest, CoordinatorEditResult, CoordinatorGenerateRequest,
        CoordinatorPromptRequest, CoordinatorPromptResult, CoordinatorPublishOperation,
        CoordinatorPublishRequest, CoordinatorPublishResult, CoordinatorStartRequest,
        CoordinatorSubmitRequest, DashboardInfo, DashboardOpenResult, DocumentReadInput,
        DocumentSearchInput, DocumentSectionView, DocumentView, GenerationApplyBasis,
        GenerationMode, GenerationResult, GitEvidenceRequest, ImportResult, OpenDashboardRequest,
        OperationResult, PromptEnvelope, PromptRequest, PublicationPreparationView,
        PublicationTargetInput, PurgePreview, RepositoryBasisView, RoleInput, StatusRequest,
        SubmissionOutcome, VerifyRequest, WorkspaceStatusView,
        control_contract::{
            AllocationReceipt, AssignmentStateView, AssignmentSummaryView, AvailableCycleView,
            BoundaryChangesReportInput, ChangesRequestedReviewReportInput, CheckoutAffordanceView,
            CheckoutDisposition, CheckoutMode, CheckoutRequestView, CheckoutResultAuthority,
            CheckoutSelectionInput, CleanReviewReportInput, CoordinatorCreateRequest,
            CoordinatorCreateResult, CoordinatorNextOutcome, CoordinatorNextRequest,
            CoordinatorNextResult, CoordinatorStatusRequest, CoordinatorStatusResult,
            CoordinatorSubmitRequest as FinalCoordinatorSubmitRequest, CoordinatorSubmitResult,
            CycleCleanupResultInput, CycleMaterializedReceipt, InvalidatedReviewView,
            MAX_ASSIGNMENT_EXCERPT_BYTES, MAX_INVENTORY_ITEMS, MAX_PUBLIC_PAYLOAD_BYTES,
            MaterializeCycleOperation, MaterializeCycleRequestView, PendingState,
            PlanningSessionSubmissionReceipt, PlanningSessionSubmitOutcome,
            PredecessorPublicationInput, PromptRequestGuard, ReseededActionView,
            ReviewReceiptDisposition, ReviewReceiptKind, ReviewReceiptView, SprawlVerdictInput,
            SubmissionDisposition, SubmissionOutcomeInput, SubmissionReceipt, SubmittedOperation,
            VerificationReceipt,
        },
        direct_reopen_contract::{CoordinatorReopenRequest, CoordinatorReopenResult},
    },
    store::{CoordinationStore, CoordinationStoreError},
    tool_registry::{ToolHelpRequest, ToolHelpView, ToolName},
    verification::{
        VerificationBoundary, VerificationDecision, VerificationError, VerificationProcessOwners,
        VerificationRequest, validate_frozen_assignment, verification_receipt, verification_state,
        verify_assignment, verify_validated_assignment,
    },
    workflow::{EnginePrimitive, ReviewKind, SubmissionPolicy, active_workflow},
};

const SERVER_INSTRUCTIONS: &str = concat!(
    "This is a local path-driven coordination plane. Use canonical PISCT paths only. ",
    "The coordinator is the sole state writer; worker and reviewer tools only compile ",
    "frozen prompts or return verification evidence. Prompts and submissions must retain ",
    "the exact generation and context digest. Checks come from the accepted Git tree, ",
    "never the mutable worktree. No tool accepts shell commands."
);

const DISCOVERY_INSTRUCTIONS: &str = concat!(
    "Use tools/list for operation schemas. Stateful coordination requires one trusted Codex ",
    "workspace; carry returned guards across calls."
);

fn server_capabilities() -> ServerCapabilities {
    let mut capabilities = ServerCapabilities::default();
    capabilities.tools = Some(ToolsCapability::default());
    capabilities
        .tools
        .as_mut()
        .expect("tools capability was inserted")
        .list_changed = Some(false);
    capabilities.resources = Some(ResourcesCapability::default());
    let resources = capabilities
        .resources
        .as_mut()
        .expect("resources capability was inserted");
    resources.subscribe = Some(false);
    resources.list_changed = Some(false);
    let mut extensions = ExtensionCapabilities::new();
    extensions.insert(
        "io.modelcontextprotocol/ui".into(),
        rmcp::object!({ "mimeTypes": [WIDGET_MIME_TYPE] }),
    );
    capabilities.extensions = Some(extensions);
    capabilities
}

fn server_implementation() -> Implementation {
    Implementation::new("pisct-coordination", env!("CARGO_PKG_VERSION"))
        .with_title("PISCT Coordination Plane")
        .with_description("Local path-driven role coordination and verification")
}

fn discovery_result() -> DiscoverResult {
    let mut result =
        DiscoverResult::new(vec![ProtocolVersion::V_2026_07_28], server_capabilities())
            .with_server_info(server_implementation())
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private);
    result.instructions = Some(DISCOVERY_INSTRUCTIONS.into());
    result
}

#[derive(Debug, Clone)]
pub(super) struct CoordinationServiceConfig {
    pub(super) dashboard: DashboardInfo,
}

#[derive(Debug)]
/// Opaque failure returned while constructing or inspecting the coordination service.
///
/// [`std::fmt::Display`] renders the concise diagnostic intended for an agent or
/// MCP boundary. [`std::error::Error::source`] returns an originating dependency
/// error when one exists; locally detected registry or configuration failures
/// have no source.
pub struct CoordinationServiceOpenError {
    message: String,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

impl CoordinationServiceOpenError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    #[cfg(test)]
    fn from_source(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self {
            message: source.to_string(),
            source: Some(Box::new(source)),
        }
    }

    fn with_source(
        message: impl Into<String>,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            message: message.into(),
            source: Some(Box::new(source)),
        }
    }
}

impl fmt::Display for CoordinationServiceOpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CoordinationServiceOpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn std::error::Error + 'static))
    }
}

fn validate_dashboard_info(dashboard: &DashboardInfo) -> Result<(), CoordinationServiceOpenError> {
    let address = dashboard.binding.parse::<SocketAddr>().map_err(|source| {
        CoordinationServiceOpenError::with_source("dashboard binding is invalid", source)
    })?;
    let canonical_binding = address.to_string();
    let canonical_url = format!("http://{canonical_binding}/dashboard");
    if !dashboard.local_only
        || !address.ip().is_loopback()
        || dashboard.binding != canonical_binding
        || dashboard.dashboard_url != canonical_url
    {
        return Err(CoordinationServiceOpenError::new(
            "dashboard information must be a canonical loopback binding",
        ));
    }
    Ok(())
}

fn validate_active_workflow_definition() -> Result<(), CoordinationServiceOpenError> {
    active_workflow().map(|_| ()).map_err(|source| {
        CoordinationServiceOpenError::with_source(
            "active workflow definition is invalid",
            source.clone(),
        )
    })
}

fn finalized_tool_router() -> Result<ToolRouter<CoordinationService>, CoordinationServiceOpenError>
{
    validate_active_workflow_definition()?;
    let mut tool_router = CoordinationService::tool_router();
    inline_tool_router_schemas(&mut tool_router);
    if let Some(route) = tool_router.map.get_mut("dashboard_open") {
        let mut meta = MetaObject::new();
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
        return Err(CoordinationServiceOpenError::new(format!(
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
    requested_cursor: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_cursor: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    actor_workspace: Option<WorkspaceProvenanceKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_workspace: Option<WorkspaceProvenanceKey>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct IssueToolFailure {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mutation_guard: Option<IssueFailureGuard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct StatusToolFailure {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ControlToolFailure {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IssueFailureGuard {
    pub expected_issue_cursor: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

#[derive(Debug)]
pub(super) enum ToolError {
    Domain(ToolFailure),
    Authority(Box<AuthorityToolFailure>),
    Control(Box<ControlToolFailure>),
    Issue(Box<IssueToolFailure>),
    Status(Box<StatusToolFailure>),
    Protocol(ErrorData),
}

impl IntoCallToolResult for ToolError {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        ToolError::into_call_tool_result(self).map(Into::into)
    }
}

impl ToolError {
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
            Self::Control(failure) => serde_json::to_value(failure)
                .map(closed_structured_error)
                .map_err(|error| {
                    ErrorData::internal_error(
                        format!("failed to serialize a control tool failure: {error}"),
                        None,
                    )
                }),
            Self::Issue(failure) => serde_json::to_value(failure)
                .map(closed_structured_error)
                .map_err(|error| {
                    ErrorData::internal_error(
                        format!("failed to serialize an issue tool failure: {error}"),
                        None,
                    )
                }),
            Self::Status(failure) => serde_json::to_value(failure)
                .map(closed_structured_error)
                .map_err(|error| {
                    ErrorData::internal_error(
                        format!("failed to serialize a status tool failure: {error}"),
                        None,
                    )
                }),
            Self::Protocol(error) => Err(error),
        }
    }

    pub(super) fn into_failure(self) -> ToolFailure {
        match self {
            Self::Domain(failure) => failure,
            Self::Authority(failure) => failure.failure,
            Self::Control(failure) => ToolFailure {
                code: failure.code,
                message: failure.message,
                retryable: failure.retryable,
                path: failure.path,
                expected_generation: None,
                observed_generation: None,
            },
            Self::Issue(failure) => ToolFailure {
                code: failure.code,
                message: failure.message,
                retryable: failure.retryable,
                path: None,
                expected_generation: None,
                observed_generation: None,
            },
            Self::Status(failure) => ToolFailure {
                code: failure.code,
                message: failure.message,
                retryable: failure.retryable,
                path: failure.path,
                expected_generation: None,
                observed_generation: None,
            },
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

fn closed_structured_error(value: serde_json::Value) -> CallToolResult {
    let mut response = CallToolResult::structured_error(value);
    response.content.clear();
    response
}

fn status_invalid_input(error: impl ToString) -> ToolError {
    ToolError::Status(Box::new(StatusToolFailure {
        code: "invalid_input",
        message: error.to_string(),
        retryable: false,
        path: None,
        recovery: None,
    }))
}

pub(super) fn status_invalid_input_response(
    error: impl ToString,
) -> Result<CallToolResult, ErrorData> {
    status_invalid_input(error).into_call_tool_result()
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GenerationDecision {
    Preview,
    Apply,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GenerationResponse {
    Preview(GenerationPreview),
    Apply(serde_json::Value),
}

impl GenerationDecision {
    const fn select(mode: GenerationMode) -> Self {
        match mode {
            GenerationMode::Preview => Self::Preview,
            GenerationMode::Apply => Self::Apply,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PublicationDecision {
    DocumentRevision {
        path: String,
        expected_generation: u64,
    },
    PlanningSnapshot {
        path: String,
        session_id: String,
        generation: u64,
        context_digest: String,
        repository_basis_digest: String,
        revisions: Vec<String>,
    },
    PlanningResolution {
        path: String,
        link_id: String,
        planning: AcceptedPlanningReference,
        source_evidence_id: String,
        source_evidence_digest: String,
        targets: Vec<ResolutionTarget>,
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
            CoordinatorPublishOperation::PlanningSnapshot {
                path,
                session_id,
                generation,
                context_digest,
                repository_basis_digest,
                revisions,
            } => Self::PlanningSnapshot {
                path,
                session_id,
                generation,
                context_digest,
                repository_basis_digest,
                revisions,
            },
            CoordinatorPublishOperation::PlanningResolution {
                path,
                link_id,
                planning,
                source_evidence_id,
                source_evidence_digest,
                targets,
            } => Self::PlanningResolution {
                path,
                link_id,
                planning: AcceptedPlanningReference {
                    project_path: planning.project_path,
                    project_generation: planning.project_generation,
                    snapshot_id: planning.snapshot_id,
                    snapshot_digest: planning.snapshot_digest,
                    review_receipt_id: planning.review_receipt_id,
                    review_receipt_digest: planning.review_receipt_digest,
                },
                source_evidence_id,
                source_evidence_digest,
                targets: targets
                    .into_iter()
                    .map(|target| ResolutionTarget {
                        path: target.path,
                        generation: target.generation,
                        target_kind: match target.target_kind {
                            super::role::PlanningResolutionTargetKindInput::New => {
                                ResolutionTargetKind::New
                            }
                            super::role::PlanningResolutionTargetKindInput::Changed => {
                                ResolutionTargetKind::Changed
                            }
                        },
                    })
                    .collect(),
            },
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

struct PreparedChildVerification {
    action: ActionRecord,
    frozen: FrozenAssignmentContext,
    bundle: super::role::VerificationBundle,
    disposition: SubmissionDisposition,
}

struct ChildTerminalVerificationRequest<'a> {
    workspace_id: &'a WorkspaceId,
    path: &'a HierarchyPath,
    generation: u64,
    context: &'a ContextDigest,
    disposition: SubmissionDisposition,
    caller: &'a CallerWorkspace,
    cancellation: RequestCancellation,
}

fn workflow_review_kind(stage: LifecycleStage) -> Option<ReviewKind> {
    active_workflow()
        .ok()
        .and_then(|workflow| workflow.stage(stage))
        .map(|stage| stage.review_kind)
}

impl SubmissionMutationDecision {
    fn select(outcome: SubmissionOutcome, stage: LifecycleStage) -> Self {
        let policy = active_workflow()
            .expect("service startup validates the active workflow")
            .stage(stage)
            .expect("validated lifecycle stage is registered")
            .submission_policy;
        match outcome {
            SubmissionOutcome::Blocked => Self::Block,
            SubmissionOutcome::Accepted => Self::Accept,
            SubmissionOutcome::Returned => match policy {
                SubmissionPolicy::PlanningReviewReturn => Self::ReturnPlanningReview,
                SubmissionPolicy::NormalRelease
                | SubmissionPolicy::WorkerGitCompletion
                | SubmissionPolicy::GeneratedPlanningCompletion
                | SubmissionPolicy::PublicationCompletion
                | SubmissionPolicy::CleanupResult
                | SubmissionPolicy::SprawlDecision
                | SubmissionPolicy::FinalizationGitCompletion
                | SubmissionPolicy::Terminal => Self::ReturnAndRelease,
            },
            SubmissionOutcome::Completed => match policy {
                SubmissionPolicy::WorkerGitCompletion => Self::CompleteWorkerGit,
                SubmissionPolicy::GeneratedPlanningCompletion => Self::CompleteGeneratedPlanning,
                SubmissionPolicy::PublicationCompletion => Self::CompletePublication,
                SubmissionPolicy::FinalizationGitCompletion => Self::CompleteWorkerGit,
                SubmissionPolicy::NormalRelease
                | SubmissionPolicy::PlanningReviewReturn
                | SubmissionPolicy::CleanupResult
                | SubmissionPolicy::SprawlDecision
                | SubmissionPolicy::Terminal => Self::CompleteAndRelease,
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

#[derive(Debug, Clone)]
/// Local MCP coordination service and its compiled operation registry.
///
/// Runtime ownership and service construction remain with
/// [`crate::CoordinationRuntime`]. The public associated functions provide pure
/// discovery of the operations compiled into the service without opening local
/// storage or starting the dashboard.
pub struct CoordinationService {
    store: CoordinationStore,
    dashboard: DashboardInfo,
    tool_router: ToolRouter<Self>,
    verification_process_owners: VerificationProcessOwners,
}

#[cfg(test)]
#[derive(Clone)]
pub(super) struct PlanningTransitionCheckpoint {
    reached: std::sync::Arc<tokio::sync::Notify>,
    resume: std::sync::Arc<tokio::sync::Notify>,
}

#[cfg(test)]
impl PlanningTransitionCheckpoint {
    pub(super) fn new() -> Self {
        Self {
            reached: std::sync::Arc::new(tokio::sync::Notify::new()),
            resume: std::sync::Arc::new(tokio::sync::Notify::new()),
        }
    }

    pub(super) async fn reached(&self) {
        self.reached.notified().await;
    }

    pub(super) fn resume(&self) {
        self.resume.notify_one();
    }
}

#[cfg(test)]
tokio::task_local! {
    static PLANNING_TRANSITION_CHECKPOINT: PlanningTransitionCheckpoint;
}

#[cfg(test)]
pub(super) async fn with_planning_transition_checkpoint<F>(
    checkpoint: PlanningTransitionCheckpoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    PLANNING_TRANSITION_CHECKPOINT
        .scope(checkpoint, future)
        .await
}

#[cfg(test)]
async fn pause_after_edit_planning_transition_for_test() {
    let checkpoint = PLANNING_TRANSITION_CHECKPOINT.try_with(Clone::clone).ok();
    if let Some(checkpoint) = checkpoint {
        checkpoint.reached.notify_one();
        checkpoint.resume.notified().await;
    }
}

#[cfg(not(test))]
async fn pause_after_edit_planning_transition_for_test() {}

#[cfg(test)]
#[derive(Clone)]
pub(super) struct VerificationPersistenceCheckpoint {
    reached: std::sync::Arc<tokio::sync::Notify>,
    resume: std::sync::Arc<tokio::sync::Notify>,
}

#[cfg(test)]
impl VerificationPersistenceCheckpoint {
    pub(super) fn new() -> Self {
        Self {
            reached: std::sync::Arc::new(tokio::sync::Notify::new()),
            resume: std::sync::Arc::new(tokio::sync::Notify::new()),
        }
    }

    pub(super) async fn reached(&self) {
        self.reached.notified().await;
    }

    pub(super) fn resume(&self) {
        self.resume.notify_one();
    }
}

#[cfg(test)]
tokio::task_local! {
    static VERIFICATION_PERSISTENCE_CHECKPOINT: VerificationPersistenceCheckpoint;
}

#[cfg(test)]
pub(super) async fn with_verification_persistence_checkpoint<F>(
    checkpoint: VerificationPersistenceCheckpoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    VERIFICATION_PERSISTENCE_CHECKPOINT
        .scope(checkpoint, future)
        .await
}

#[cfg(test)]
async fn pause_before_verification_persistence_for_test() {
    let checkpoint = VERIFICATION_PERSISTENCE_CHECKPOINT
        .try_with(Clone::clone)
        .ok();
    if let Some(checkpoint) = checkpoint {
        checkpoint.reached.notify_one();
        checkpoint.resume.notified().await;
    }
}

#[cfg(not(test))]
async fn pause_before_verification_persistence_for_test() {}

#[tool_router(router = tool_router)]
impl CoordinationService {
    pub(super) async fn serve<R, W>(
        self,
        (read, write): (R, W),
    ) -> Result<RunningService<RoleServer, Self>, Infallible>
    where
        R: tokio::io::AsyncRead + Send + Unpin + 'static,
        W: tokio::io::AsyncWrite + Send + Unpin + 'static,
    {
        Ok(rmcp::service::serve_directly(
            self,
            StatelessIoTransport::new(read, write),
            None,
        ))
    }

    /// Opens the coordination role service with an in-memory exact coordination database.
    ///
    /// # Errors
    ///
    /// Returns an error when the dashboard configuration is invalid.
    #[cfg(test)]
    pub(super) async fn open_memory_isolated(
        config: CoordinationServiceConfig,
    ) -> Result<Self, CoordinationServiceOpenError> {
        validate_active_workflow_definition()?;
        let store = CoordinationStore::open_memory_isolated()
            .await
            .map_err(CoordinationServiceOpenError::from_source)?;
        Self::from_store(store, config)
    }

    pub(super) fn from_store(
        store: CoordinationStore,
        config: CoordinationServiceConfig,
    ) -> Result<Self, CoordinationServiceOpenError> {
        validate_active_workflow_definition()?;
        validate_dashboard_info(&config.dashboard)?;
        let tool_router = finalized_tool_router()?;
        Ok(Self {
            store,
            dashboard: config.dashboard,
            tool_router,
            verification_process_owners: VerificationProcessOwners::default(),
        })
    }

    pub(super) const fn repository_mutation_registry(
        &self,
    ) -> &std::sync::Arc<super::store::RepositoryMutationAdmissionRegistry> {
        self.store.repository_mutation_registry()
    }

    pub(super) const fn verification_process_owners(&self) -> &VerificationProcessOwners {
        &self.verification_process_owners
    }

    #[cfg(test)]
    pub(super) const fn store_for_test(&self) -> &CoordinationStore {
        &self.store
    }

    #[must_use]
    /// Returns every declared MCP operation name in canonical registry order.
    ///
    /// The result contains one name for each member of [`ToolName::ALL`] and does
    /// not open local storage or start the dashboard.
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
    /// This locally detected failure has no underlying error source.
    pub fn describe_tool(tool: ToolName) -> Result<ToolHelpView, CoordinationServiceOpenError> {
        let tool_router = finalized_tool_router()?;
        let route = tool_router.map.get(tool.as_str()).ok_or_else(|| {
            CoordinationServiceOpenError::new(format!(
                "declared MCP operation '{}' is not registered",
                tool.as_str()
            ))
        })?;
        Ok(ToolHelpView::new(tool, route.attr.clone()))
    }

    #[must_use]
    #[cfg(test)]
    pub(super) fn routed_tool_names(&self) -> Vec<String> {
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
            review_report: None,
            publication_preparation: None,
        }))
    }

    #[tool(
        description = "Inspect every legal task and ready-cycle affordance without mutation, or checkout one exact inspected action after revalidating its complete point-in-time basis.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn coordinator_next(
        &self,
        Parameters(request): Parameters<CoordinatorNextRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<CoordinatorNextResult>, ToolError> {
        let (scope_text, selection) = match request {
            CoordinatorNextRequest::Inspect { scope } => (scope, None),
            CoordinatorNextRequest::Checkout { scope, selection } => (scope, Some(selection)),
        };
        let normalized_checkout = selection
            .as_ref()
            .map(|selection| {
                NormalizedCheckoutRequest::normalize(scope_text.clone(), selection.clone())
                    .map_err(invalid)
            })
            .transpose()?;
        let scope = parse_path(&scope_text)?;
        let _planning_transition = self.store.planning_transition_guard().await;
        let caller = if selection.is_some() {
            CallerWorkspace::resolve_fresh(&metadata)
                .await
                .map_err(caller_workspace_error)?
        } else {
            CallerWorkspace::resolve(&metadata)
                .await
                .map_err(caller_workspace_error)?
        };
        let workspace = self.resolve_workspace_runtime(&caller, &scope).await?;
        let workspace_id = workspace.workspace_id().clone();
        let checkout_receipt_request = normalized_checkout.map(|request| {
            CheckoutReceiptRequest::new(
                caller.provenance_key().clone(),
                caller.repository_directory().clone(),
                caller.observation().worktree_root().clone(),
                workspace.workspace_id().clone(),
                workspace.incarnation_id().clone(),
                request,
            )
        });
        if let Some(request) = checkout_receipt_request.as_ref()
            && let Some(result) = self
                .store
                .checkout_receipt(request)
                .await
                .map_err(tool_error)?
        {
            preflight_next_result(&result, &scope, None)?;
            return Ok(Json(result));
        }
        let inventory = self
            .next_inventory(&workspace_id, &scope, &caller, None)
            .await?;
        let active_assignment = match inventory.inspection.active_assignment.as_ref() {
            Some(action) => Some(self.assignment_summary(action).await?),
            None => None,
        };
        let Some(selection) = selection else {
            let result = inventory.result(CoordinatorNextOutcome::Inspected {
                assignment: active_assignment,
            });
            preflight_next_result(&result, &scope, inventory.narrowing_candidate().as_ref())?;
            return Ok(Json(result));
        };

        let selected = inventory.revalidate_selection(&selection, &scope)?;
        match selected.state {
            StoredAssignmentState::CheckedOut => {
                let view = self
                    .store
                    .assignment_view_for_action(&selected)
                    .await
                    .map_err(tool_error)?;
                require_repository_basis_worktree(&view.repository, &caller)?;
                let assignment = self.assignment_summary_from_view(&selected, view).await?;
                let (result, authority) = inventory.checkout_result(
                    &scope,
                    &caller,
                    &selected,
                    assignment,
                    CheckoutDisposition::Existing,
                    0,
                )?;
                preflight_next_result(&result, &scope, inventory.narrowing_candidate().as_ref())?;
                self.complete_checkout(
                    checkout_receipt_request
                        .expect("checkout request has normalized receipt identity"),
                    result,
                    CheckoutMutation::Existing { action: selected },
                    authority,
                    &scope,
                    &inventory,
                )
                .await
            }
            StoredAssignmentState::Blocked => {
                if selected.stage == LifecycleStage::CycleCleanup {
                    return Err(tool_error(LifecycleError::InvalidReviewDecision(
                        "blocked cycle cleanup requires an administrative return before a fresh attempt generation"
                            .into(),
                    )));
                }
                let current = self
                    .store
                    .assignment_view_for_action(&selected)
                    .await
                    .map_err(tool_error)?;
                require_repository_basis_worktree(&current.repository, &caller)?;
                let preflight_assignment = self
                    .assignment_summary_from_view(&selected, current.clone())
                    .await?;
                let (result, authority) = inventory.checkout_result(
                    &scope,
                    &caller,
                    &selected,
                    preflight_assignment,
                    CheckoutDisposition::Resumed,
                    1,
                )?;
                self.complete_checkout(
                    checkout_receipt_request
                        .expect("checkout request has normalized receipt identity"),
                    result,
                    CheckoutMutation::Resume { action: selected },
                    authority,
                    &scope,
                    &inventory,
                )
                .await
            }
            StoredAssignmentState::Pending | StoredAssignmentState::Returned => {
                let returned_action =
                    (selected.state == StoredAssignmentState::Returned).then(|| selected.clone());
                let action = if returned_action.is_some() {
                    CoordinationStore::prepare_returned_retry(&selected).map_err(tool_error)?
                } else {
                    selected
                };
                let prepared = self
                    .prepare_checkout_action(action, &caller, returned_action)
                    .await?;
                #[cfg(test)]
                run_checkout_pre_transaction_interleaving(
                    &self.store,
                    &workspace_id,
                    &prepared.action,
                )
                .await
                .map_err(tool_error)?;
                let cursor_advance = match &prepared.mutation {
                    CheckoutMutation::RetryAndReserve { .. } => 2,
                    _ => 1,
                };
                let (result, authority) = inventory.checkout_result(
                    &scope,
                    &caller,
                    &prepared.action,
                    prepared.assignment,
                    CheckoutDisposition::Reserved,
                    cursor_advance,
                )?;
                self.complete_checkout(
                    checkout_receipt_request
                        .expect("checkout request has normalized receipt identity"),
                    result,
                    prepared.mutation,
                    authority,
                    &scope,
                    &inventory,
                )
                .await
            }
            StoredAssignmentState::Completed | StoredAssignmentState::Accepted => {
                Err(control_failure(
                    "action_unavailable",
                    "selected action is no longer available",
                    true,
                    Some(&scope),
                    Some(inspect_recovery(&scope)),
                ))
            }
        }
    }

    #[tool(
        description = "In planning mode, open or resume the initial, active replacement, or direct-reopen project planning session with live creation authority; in assignment mode, read one byte-stable frozen checked-out coordinator prompt and its eligible creation context.",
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
        let (path_text, assignment_guard) = match request {
            CoordinatorPromptRequest::Assignment {
                path,
                generation,
                context_digest,
            } => (path, Some((generation, context_digest))),
            CoordinatorPromptRequest::Planning { path } => (path, None),
        };
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let path = parse_path(&path_text)?;
        let target = self.resolve_workspace_runtime(&caller, &path).await?;
        if assignment_guard.is_none() {
            let project = parse_project(&path_text)?;
            let session = self
                .store
                .open_planning_session(
                    target.workspace_id(),
                    &project,
                    caller.repository_directory(),
                    caller.observation().worktree_root(),
                )
                .await
                .map_err(|error| planning_prompt_error(error, &project))?;
            let cursor = self
                .store
                .workspace_cursor(target.workspace_id())
                .await
                .map_err(tool_error)?;
            let creation_authority = CoordinatorCreationContext {
                authorization: CoordinatorCreateReference {
                    session_id: session.session_id.clone(),
                    project_path: session.project_path.clone(),
                    generation: session.generation,
                    context_digest: session.context_digest.clone(),
                },
                target_workspace: target.provenance_key().clone(),
                expected_workspace_cursor: cursor,
            };
            return concise_response(&CoordinatorPromptResult::Planning {
                lifecycle_state: session.opened_stage,
                blockers: self
                    .store
                    .planning_publication_blockers(target.workspace_id(), &project)
                    .await
                    .map_err(tool_error)?,
                workspace: Box::new(WorkspaceStatusView {
                    registered: true,
                    workspace_key: target.provenance_key().clone(),
                    cursor: Some(cursor),
                    project_paths: vec![project.to_string()],
                }),
                session: Box::new(session),
                creation_authority: Box::new(creation_authority),
            })
            .map_err(ToolError::Protocol);
        }
        let (request_generation, request_context_digest) =
            assignment_guard.expect("assignment prompt has its guard");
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
                        session_id: authorization.frozen.assignment_id.to_string(),
                        project_path: authorization.frozen.assignment_path.to_string(),
                        generation: authorization.frozen.generation,
                        context_digest: authorization.context_digest.as_str().to_owned(),
                    },
                    target_workspace: authorization.frozen.target.provenance_key,
                    expected_workspace_cursor: authorization.expected_cursor.get(),
                });
        if request_generation != prompt.return_contract.exact_generation
            || request_context_digest != prompt.context_digest
        {
            return Err(control_failure(
                "stale_generation",
                "prompt guard does not match the current frozen assignment",
                true,
                Some(&path),
                Some(serde_json::json!({
                    "path": prompt.path,
                    "generation": prompt.return_contract.exact_generation,
                    "context_digest": prompt.context_digest,
                })),
            ));
        }
        concise_response(&CoordinatorPromptResult::Assignment {
            prompt: Box::new(prompt),
            creation_context,
        })
        .map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Consume one closed CoordinatorCreateRequest to allocate an ordinary hierarchy item or materialize one exact reviewed cycle affordance atomically and exactly once.",
        output_schema = read_output_schema::<CoordinatorCreateResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    pub(super) async fn coordinator_create(
        &self,
        Parameters(request): Parameters<CoordinatorCreateRequest>,
        metadata: CallerMetadata,
    ) -> Result<Json<CoordinatorCreateResult>, ToolError> {
        match request {
            CoordinatorCreateRequest::Allocate {
                parent,
                title,
                expected_workspace_cursor,
                authorization,
            } => self
                .coordinator_allocate(
                    AllocationRequest {
                        parent,
                        title,
                        expected_workspace_cursor,
                        authorization,
                    },
                    metadata,
                )
                .await
                .map(|result| {
                    Json(CoordinatorCreateResult::Allocated(AllocationReceipt {
                        kind: result.kind,
                        path: result.path,
                        workspace_cursor: result.workspace_cursor,
                        actor_workspace: result.actor_workspace,
                        target_workspace: result.target_workspace,
                    }))
                }),
            CoordinatorCreateRequest::MaterializeCycle {
                path,
                expected_workspace_cursor,
                authorization,
                sequence_path,
                sequence_generation,
                sequence_digest,
                predecessor_publications,
                availability_digest,
            } => self
                .coordinator_materialize_cycle(
                    path,
                    expected_workspace_cursor,
                    authorization,
                    sequence_path,
                    sequence_generation,
                    sequence_digest,
                    predecessor_publications,
                    availability_digest,
                    metadata,
                )
                .await
                .map(|result| Json(CoordinatorCreateResult::CycleMaterialized(result))),
        }
    }

    async fn coordinator_allocate(
        &self,
        request: AllocationRequest,
        metadata: CallerMetadata,
    ) -> Result<AllocatedCreateResult, ToolError> {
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
        if parent
            .as_ref()
            .is_some_and(|parent| parent.kind() == EntityKind::Sequence)
        {
            return Err(create_invalid(
                "ordinary coordinator_create cannot allocate a cycle child; consume the exact reviewed materialize_cycle affordance",
                parent.as_ref(),
                Some(actor_provenance),
                None,
            ));
        }

        let reference = request
            .authorization
            .map(|reference| {
                let project_path =
                    HierarchyPath::parse(&reference.project_path).map_err(|error| {
                        create_invalid(error, parent.as_ref(), Some(actor_provenance.clone()), None)
                    })?;
                if project_path.kind() != EntityKind::Project {
                    return Err(create_invalid(
                        "planning creation authority must name its project",
                        parent.as_ref(),
                        Some(actor_provenance.clone()),
                        None,
                    ));
                }
                let context = ContextDigest::parse(reference.context_digest).map_err(|error| {
                    create_invalid(error, parent.as_ref(), Some(actor_provenance.clone()), None)
                })?;
                Ok::<_, ToolError>((
                    reference.session_id,
                    project_path,
                    reference.generation,
                    context,
                ))
            })
            .transpose()?;
        let supplied_reference = reference
            .as_ref()
            .map(|(_, project_path, generation, context)| (project_path, *generation, context));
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
            return Ok(result);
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
            (Some(parent), Some((session_id, project_path, generation, context)), Some(target)) => {
                let resolved = self
                    .store
                    .resolve_planning_create_authorization(
                        &actor_provenance,
                        caller.repository_directory(),
                        caller.observation().worktree_root(),
                        target.workspace_id(),
                        session_id,
                        project_path,
                        *generation,
                        context,
                        parent,
                        expected_cursor,
                    )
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
        self.store.create(authored).await.map_err(|error| {
            create_store_error(
                error,
                parent.as_ref(),
                Some(actor_provenance),
                target_provenance,
            )
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the closed materialization request retains its complete reviewed basis"
    )]
    async fn coordinator_materialize_cycle(
        &self,
        path: String,
        expected_workspace_cursor: u64,
        authorization: CoordinatorCreateReference,
        sequence_path: String,
        sequence_generation: u64,
        sequence_digest: String,
        predecessor_publications: Vec<PredecessorPublicationInput>,
        availability_digest: String,
        metadata: CallerMetadata,
    ) -> Result<CycleMaterializedReceipt, ToolError> {
        let path =
            HierarchyPath::parse(&path).map_err(|error| create_invalid(error, None, None, None))?;
        let sequence_path = HierarchyPath::parse(&sequence_path)
            .map_err(|error| create_invalid(error, Some(&path), None, None))?;
        let expected_cursor = WorkspaceAllocationCursor::new(expected_workspace_cursor)
            .map_err(|error| create_invalid(error, Some(&path), None, None))?;
        let reference_path = HierarchyPath::parse(&authorization.project_path)
            .map_err(|error| create_invalid(error, Some(&path), None, None))?;
        ContextDigest::parse(authorization.context_digest.clone())
            .map_err(|error| create_invalid(error, Some(&path), None, None))?;
        if path.kind() != EntityKind::Cycle
            || sequence_path.kind() != EntityKind::Sequence
            || path.parent().as_ref() != Some(&sequence_path)
            || reference_path != sequence_path
            || authorization.generation != sequence_generation
            || authorization.context_digest != sequence_digest
        {
            return Err(create_invalid(
                "materialize_cycle must reproduce one exact reviewed sequence affordance",
                Some(&path),
                None,
                None,
            ));
        }
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(|error| create_caller_workspace_error(error, Some(&path)))?;
        let actor_provenance = caller.provenance_key().clone();
        let target = self
            .resolve_workspace_runtime(&caller, &sequence_path)
            .await?;
        let target_provenance = target.provenance_key().clone();
        let actor = self
            .store
            .workspace_for_provenance(&actor_provenance)
            .await
            .map_err(|error| {
                create_lifecycle_error(
                    error,
                    Some(&path),
                    Some(actor_provenance.clone()),
                    Some(target_provenance.clone()),
                )
            })?
            .ok_or_else(|| {
                create_failure(
                    "stale_workspace",
                    "materialization actor workspace is no longer active",
                    true,
                    Some(&path),
                    None,
                    None,
                    (
                        Some(actor_provenance.clone()),
                        Some(target_provenance.clone()),
                    ),
                )
            })?;
        if actor.canonical_repository() != caller.repository_directory() {
            return Err(create_failure(
                "stale_workspace",
                "materialization actor repository binding has changed",
                true,
                Some(&path),
                None,
                None,
                (
                    Some(actor_provenance.clone()),
                    Some(target_provenance.clone()),
                ),
            ));
        }
        let command = AuthoredCycleMaterialization {
            actor_workspace: actor_provenance.clone(),
            path: path.clone(),
            expected_workspace_cursor: expected_cursor,
            authorization,
            sequence_path: sequence_path.clone(),
            sequence_generation,
            sequence_digest,
            predecessor_publications,
            availability_digest,
        };
        self.store
            .materialize_cycle(command, actor.frozen_authority(), target.frozen_authority())
            .await
            .map_err(|error| {
                materialize_cycle_error(
                    error,
                    &path,
                    &sequence_path,
                    Some(actor_provenance),
                    Some(target_provenance),
                )
            })
    }

    #[tool(
        description = "Directly reopen one closed P/I/S/C/T generation, preserve unaffected siblings, and return the complete selective reconciliation receipt.",
        output_schema = read_output_schema::<CoordinatorReopenResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    pub(super) async fn coordinator_reopen(
        &self,
        Parameters(request): Parameters<CoordinatorReopenRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let command = super::reopen_contracts::NormalizedReopenCommand::normalize(request.clone())
            .map_err(|error| direct_reopen_error(error.into(), None))?;
        let path = command.path().clone();
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
        let result = self
            .store
            .direct_reopen(caller.provenance_key(), runtime.workspace_id(), request)
            .await
            .map_err(|error| direct_reopen_error(error, Some(&path)))?;
        closed_structured_response(&result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Create one bounded ordered issue batch atomically after request-local authority, complete request, and complete structured receipt preflight.",
        output_schema = read_output_schema::<IssueCreateResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn issue_create(
        &self,
        Parameters(request): Parameters<IssueCreateRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(issue_caller_workspace_error)?;
        let create = NormalizedIssueCreate::try_from(request).map_err(issue_invalid)?;
        let runtime = self
            .resolve_issue_create_authority(&caller, &create)
            .await?;
        let reference_authority = IssueReferenceAuthority::from_observation(caller.observation());
        let result = self
            .store
            .create_issues(&runtime, &reference_authority, create)
            .await
            .map_err(issue_mutation_error)?;
        closed_structured_response(&result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Search complete current issue meaning under one authorized P/I/S/C/T scope as one deterministic concise page with a copyable empty-page retry or continuation.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn issue_search(
        &self,
        Parameters(request): Parameters<IssueSearchRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(issue_caller_workspace_error)?;
        let search = NormalizedIssueSearch::try_from(request).map_err(issue_invalid)?;
        let runtime = self
            .resolve_issue_path_authority(&caller, search.scope())
            .await?;
        let output = self
            .store
            .search_issues(&runtime, search)
            .await
            .map_err(issue_search_error)?;
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Read one authorized issue's complete current content, exact mutation guard, and ascending bounded immutable activity as one closed structured result.",
        output_schema = read_output_schema::<FinalIssueReadResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn issue_read(
        &self,
        Parameters(request): Parameters<FinalIssueReadRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(issue_caller_workspace_error)?;
        let read = NormalizedFinalIssueRead::try_from(request).map_err(issue_invalid)?;
        let runtime = self
            .resolve_issue_identity_authority(&caller, read.issue_id())
            .await?;
        let result = self
            .store
            .read_complete_issue(&runtime, read)
            .await
            .map_err(issue_read_error)?;
        closed_structured_response(&result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Apply one bounded ordered issue update batch atomically after request-local authority, complete request, and complete structured receipt preflight.",
        output_schema = read_output_schema::<IssueUpdateResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn issue_update(
        &self,
        Parameters(request): Parameters<IssueUpdateRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(issue_caller_workspace_error)?;
        let update = NormalizedIssueUpdate::try_from(request).map_err(issue_invalid)?;
        let runtime = self
            .resolve_issue_update_authority(&caller, &update)
            .await?;
        let reference_authority = IssueReferenceAuthority::from_observation(caller.observation());
        let result = self
            .store
            .update_issues(&runtime, &reference_authority, update)
            .await
            .map_err(issue_mutation_error)?;
        closed_structured_response(&result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Apply one generation-checked atomic batch: document and sequence operations for sequence authoring, or document and legacy task-only dependency operations; dependency operations remain task-only and are inapplicable with sequence operations.",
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
    ) -> Result<Json<CoordinatorEditResult>, ToolError> {
        let cancellation = metadata.request_cancellation();
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(&caller, &path).await?;
        let project = project_of(&path);
        let _planning_transition = cancellation
            .wait_for(self.store.planning_transition_guard())
            .await
            .map_err(|error| request_cancelled_error(error, &path))?;
        pause_after_edit_planning_transition_for_test().await;
        let current_session = cancellation
            .wait_for(self.store.planning_session_view(&workspace_id, &project))
            .await
            .map_err(|error| request_cancelled_error(error, &path))?
            .map_err(tool_error)?;
        if let Some(current) = current_session {
            let supplied = request.planning_session.as_ref().ok_or_else(|| {
                invalid("planning-session edit requires the current planning session guard")
            })?;
            if supplied.session_id != current.session_id
                || supplied.project_path != current.project_path
                || supplied.generation != current.generation
                || supplied.context_digest != current.context_digest
                || current.state != crate::coordination::role::PlanningSessionStateInput::Drafting
            {
                return Err(invalid(
                    "planning-session edit guard is stale or candidate review is immutable",
                ));
            }
            cancellation
                .wait_for(self.store.validate_planning_session_edit_authority(
                    &workspace_id,
                    &project,
                    &path,
                    &supplied.session_id,
                    supplied.generation,
                    &parse_context(&supplied.context_digest)?,
                ))
                .await
                .map_err(|error| request_cancelled_error(error, &path))?
                .map_err(tool_error)?;
        } else {
            if request.planning_session.is_some() {
                return Err(invalid("planning-session edit guard is no longer current"));
            }
        }
        CoordinationCommandBoundary::new(self.store.clone())
            .edit_in_workspace_under_planning_transition(&workspace_id, request, &cancellation)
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
    ) -> Result<Json<CoordinatorPublishResult>, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.publish(request, &caller).await.map(Json)
    }

    #[tool(
        description = "Run the assignment's accepted-tree typed checks and persist completed required-gate evidence through the coordinator command boundary.",
        output_schema = read_output_schema::<VerificationReceipt>(),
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
        preflight_control_request(&request, None)?;
        let cancellation = metadata.request_cancellation();
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(&caller, &path).await?;
        let context = parse_context(&request.context_digest)?;
        let validated = {
            let _planning_transition = cancellation
                .wait_for(self.store.planning_transition_guard())
                .await
                .map_err(|error| request_cancelled_error(error, &path))?;
            let validated = cancellation
                .wait_for(validate_frozen_assignment(
                    &self.store,
                    &workspace_id,
                    &path,
                    Some(VerificationBoundary::Coordinator.required_role()),
                    request.generation,
                    &context,
                ))
                .await
                .map_err(|error| request_cancelled_error(error, &path))?
                .map_err(|error| coordinator_verification_error(error, &path))?;
            require_same_worktree(&validated.frozen, &caller)?;
            cancellation
                .wait_for(
                    self.store
                        .require_action_mutation_allowed(&validated.action),
                )
                .await
                .map_err(|error| request_cancelled_error(error, &path))?
                .map_err(tool_error)?;
            validated
        };
        let bundle = verify_validated_assignment(
            &self.store,
            &workspace_id,
            &validated,
            VerificationRequest::new(
                VerificationBoundary::Coordinator.required_role(),
                request.generation,
                &context,
                request.check_ids.as_deref(),
                cancellation.clone(),
                &self.verification_process_owners,
            ),
        )
        .await
        .map_err(|error| coordinator_verification_error(error, &path))?;
        let decision = VerificationDecision::select(
            VerificationBoundary::Coordinator,
            verification_state(&bundle),
        );
        let receipt = verification_receipt(&bundle);
        preflight_control_result(&receipt, &path)?;
        let _planning_transition = cancellation
            .wait_for(self.store.planning_transition_guard())
            .await
            .map_err(|error| request_cancelled_error(error, &path))?;
        let revalidated = cancellation
            .wait_for(validate_frozen_assignment(
                &self.store,
                &workspace_id,
                &path,
                Some(VerificationBoundary::Coordinator.required_role()),
                request.generation,
                &context,
            ))
            .await
            .map_err(|error| request_cancelled_error(error, &path))?
            .map_err(|error| coordinator_verification_error(error, &path))?;
        if revalidated.action != validated.action
            || revalidated.frozen != validated.frozen
            || revalidated.policy != validated.policy
        {
            return Err(stale_verification_authority(&path));
        }
        require_same_worktree(&revalidated.frozen, &caller)?;
        cancellation
            .wait_for(
                self.store
                    .require_action_mutation_allowed(&revalidated.action),
            )
            .await
            .map_err(|error| request_cancelled_error(error, &path))?
            .map_err(tool_error)?;
        if revalidated.observation != validated.observation {
            return Err(stale_verification_authority(&path));
        }
        if decision.persists() {
            pause_before_verification_persistence_for_test().await;
            Box::pin(self.store.record_verification_bundle_cancellable(
                &workspace_id,
                &revalidated.action,
                &revalidated.frozen,
                &bundle,
                &revalidated.observation,
                &cancellation,
            ))
            .await
            .map_err(|error| coordinator_verification_persistence_error(error, &path))?;
        }
        closed_structured_response(&receipt).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Atomically record one exact assignment outcome or withdraw/return one exact guarded project planning session and return its complete retry-stable receipt.",
        output_schema = read_output_schema::<CoordinatorSubmitResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn coordinator_submit(
        &self,
        Parameters(request): Parameters<FinalCoordinatorSubmitRequest>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        preflight_control_request(&request, None)?;
        let cancellation = metadata.request_cancellation();
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        if let SubmissionOutcomeInput::PlanningSession(outcome) = &request.outcome {
            let session_id = request
                .session_id
                .as_deref()
                .ok_or_else(|| invalid("planning-session submit requires session_id"))?;
            let result = self
                .submit_planning_session(
                    &request.path,
                    session_id,
                    request.generation,
                    &request.context_digest,
                    *outcome,
                    &caller,
                )
                .await?;
            return closed_structured_response(&CoordinatorSubmitResult::PlanningSession(result))
                .map_err(ToolError::Protocol);
        }
        let result = self
            .submit_closed_cancellable(request, &caller, cancellation)
            .await?;
        closed_structured_response(&CoordinatorSubmitResult::Assignment(Box::new(result)))
            .map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Read exactly one bounded concern: concise workspace registration, concise scoped coordination, concise cursor-pinned review records, or structured interrupted-operation recovery.",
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
        let request_bytes = serde_json::to_vec(&request).map_err(tool_error)?.len();
        if request_bytes > MAX_PUBLIC_PAYLOAD_BYTES {
            return Err(ToolError::Status(Box::new(StatusToolFailure {
                code: "request_too_large",
                message: format!("status request is {request_bytes} bytes; maximum is one MiB"),
                retryable: false,
                path: None,
                recovery: None,
            })));
        }
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let status = match &request {
            CoordinatorStatusRequest::Workspace(_) => {
                CoordinationCommandBoundary::new(self.store.clone())
                    .status(
                        caller.workspace_key(),
                        Some(caller.repository_directory().as_str()),
                        request,
                    )
                    .await?
            }
            CoordinatorStatusRequest::Scope(value) => {
                let path = parse_path(&value.path)?;
                let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
                CoordinationCommandBoundary::new(self.store.clone())
                    .status(runtime.workspace_key(), None, request)
                    .await?
            }
            CoordinatorStatusRequest::ReviewRecords(value) => {
                let path = parse_path(&value.path)?;
                let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
                CoordinationCommandBoundary::new(self.store.clone())
                    .status(runtime.workspace_key(), None, request)
                    .await?
            }
            CoordinatorStatusRequest::Recovery(value) => {
                let path = parse_path(&value.path)?;
                let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
                CoordinationCommandBoundary::new(self.store.clone())
                    .status(runtime.workspace_key(), None, request)
                    .await?
            }
        };
        match status {
            CoordinatorStatusResult::Workspace(value)
            | CoordinatorStatusResult::Scope(value)
            | CoordinatorStatusResult::ReviewRecords(value) => {
                Ok(CallToolResult::success(vec![ContentBlock::text(
                    value.as_str().to_owned(),
                )]))
            }
            CoordinatorStatusResult::Recovery(value) => {
                closed_structured_response(&value).map_err(ToolError::Protocol)
            }
        }
    }

    #[tool(
        description = "Preview deterministic generated-plan drift or apply the exact journaled candidate for the current generation action.",
        output_schema = read_output_schema::<GenerationResult>(),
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
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        match self.generate(request, &caller).await? {
            GenerationResponse::Preview(preview) => generation_preview_response(&preview),
            GenerationResponse::Apply(value) => {
                let mut response = CallToolResult::structured(value);
                response.content.clear();
                Ok(response)
            }
        }
    }

    #[tool(
        description = "Read the frozen worker prompt using its canonical P/I/S/C/T assignment path and the one current request workspace; Vxx document revisions are rejected.",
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
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_prompt(request, CoordinationRole::Worker, Some(&caller))
            .await
    }

    #[tool(
        description = "Run accepted-tree checks for the exact worker assignment in the one current request workspace; no identity, evidence, or state is persisted.",
        output_schema = read_output_schema::<VerificationReceipt>(),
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
        let cancellation = metadata.request_cancellation();
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_verify(request, CoordinationRole::Worker, &caller, cancellation)
            .await
    }

    #[tool(
        description = "Read the frozen reviewer prompt using its canonical P/I/S/C/T assignment path and the one current request workspace; Vxx document revisions are rejected.",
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
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_prompt(request, CoordinationRole::Reviewer, Some(&caller))
            .await
    }

    #[tool(
        description = "Run accepted-tree checks for the exact reviewer assignment in the one current request workspace; no identity, evidence, or state is persisted.",
        output_schema = read_output_schema::<VerificationReceipt>(),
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
        preflight_control_request(&request, None)?;
        let cancellation = metadata.request_cancellation();
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        self.role_verify(request, CoordinationRole::Reviewer, &caller, cancellation)
            .await
    }

    #[tool(
        description = "Read a copied outline or ordered section selection as exact concise rows or body frames.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn document_read(
        &self,
        Parameters(request): Parameters<DocumentReadInput>,
        metadata: CallerMetadata,
    ) -> Result<CallToolResult, ToolError> {
        let caller = CallerWorkspace::resolve(&metadata)
            .await
            .map_err(caller_workspace_error)?;
        let document_path = document_read_anchor(&request)?;
        let runtime = self
            .resolve_workspace_runtime(&caller, &document_path)
            .await?;
        let view = CoordinationCommandBoundary::new(self.store.clone())
            .read_document_concise(runtime.workspace_key(), request)
            .await?;
        concise_response(&view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Search bounded headings and bodies under the smallest canonical scope as one concise result.",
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
        let path = parse_path(&request.scope)?;
        let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
        let view = CoordinationCommandBoundary::new(self.store.clone())
            .search(runtime.workspace_key(), request)
            .await?;
        concise_response(&view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Read one selected direct or recursive captured Git aggregation as one concise result.",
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
        let path = parse_path(&request.path)?;
        let runtime = self.resolve_workspace_runtime(&caller, &path).await?;
        let view = CoordinationCommandBoundary::new(self.store.clone())
            .git_evidence(runtime.canonical_repository().as_str(), request)
            .await?;
        concise_response(&view).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Validate a PISCT commit message statelessly as one concise result.",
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
        concise_response(&result).map_err(ToolError::Protocol)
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
        closed_structured_response(&result).map_err(ToolError::Protocol)
    }

    #[tool(
        description = "Describe one registered MCP operation from the exact finalized router as one concise text result.",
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
        concise_response(&view).map_err(ToolError::Protocol)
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
        description = "Idempotently load and apply one bounded strict manifest-v3 packet plus retired allocation evidence in one atomic transaction, using the exact caller workspace allocation cursor. Missing, malformed, wrong-kind, and unreadable sources are nonretryable input errors; transient runtime or resource failures are retryable.",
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
        let worktree_root = caller.worktree_root().to_path_buf();
        let project_folder = request.project_folder.clone();
        let packet = tokio::task::spawn_blocking(move || {
            read_import_packet(&worktree_root, &project_folder)
        })
        .await
        .map_err(import_runtime_error)?
        .map_err(import_source_error)?;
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
        preflight_control_request(&request, None)?;
        let _unscoped_lookup = CoordinationStore::current_action_for_role_unscoped;
        let caller = caller
            .ok_or_else(|| caller_workspace_error(CallerWorkspaceError::MissingTurnMetadata))?;
        let path = parse_path(&request.path)?;
        let workspace_id = self.resolve_workspace(caller, &path).await?;
        let context = parse_context(&request.context_digest)?;
        let (action, frozen) = self
            .store
            .current_action_for_request(&workspace_id, &path, request.generation, &context)
            .await
            .map_err(tool_error)?;
        if action.role != role {
            return Err(tool_error(LifecycleError::WrongRole {
                expected: role,
                observed: action.role,
            }));
        }
        require_same_worktree(&frozen, caller)?;
        let validated = validate_frozen_assignment(
            &self.store,
            &action.workspace_id,
            &path,
            Some(role),
            request.generation,
            &context,
        )
        .await
        .map_err(tool_error)?;
        let prompt: PromptEnvelope =
            serde_json::from_str(&validated.frozen.prompt_json).map_err(tool_error)?;
        concise_response(&prompt).map_err(ToolError::Protocol)
    }

    async fn role_verify(
        &self,
        request: VerifyRequest,
        role: CoordinationRole,
        caller: &CallerWorkspace,
        cancellation: super::request_workspace::RequestCancellation,
    ) -> Result<CallToolResult, ToolError> {
        preflight_control_request(&request, None)?;
        let _unscoped_lookup = CoordinationStore::current_action_for_request_unscoped;
        let path = parse_path(&request.path)?;
        let context = parse_context(&request.context_digest)?;
        let workspace_id = self.resolve_workspace(caller, &path).await?;
        self.require_assignment_worktree(
            &workspace_id,
            &path,
            request.generation,
            &context,
            caller,
        )
        .await?;
        let boundary = match role {
            CoordinationRole::Worker => VerificationBoundary::Worker,
            CoordinationRole::Reviewer => VerificationBoundary::Reviewer,
            CoordinationRole::Coordinator => VerificationBoundary::Coordinator,
        };
        let bundle = verify_assignment(
            &self.store,
            &workspace_id,
            &path,
            VerificationRequest::new(
                boundary.required_role(),
                request.generation,
                &context,
                request.check_ids.as_deref(),
                cancellation,
                &self.verification_process_owners,
            ),
        )
        .await
        .map_err(tool_error)?;
        let decision = VerificationDecision::select(boundary, verification_state(&bundle));
        debug_assert!(
            !decision.persists(),
            "worker and reviewer verification never persists evidence"
        );
        let receipt = verification_receipt(&bundle);
        preflight_control_result(&receipt, &path)?;
        closed_structured_response(&receipt).map_err(ToolError::Protocol)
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
            Parameters(CoordinatorCreateRequest::Allocate {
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
        let foreign = self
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
            })?;
        match foreign {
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

    async fn resolve_issue_path_authority(
        &self,
        caller: &CallerWorkspace,
        path: &HierarchyPath,
    ) -> Result<super::lifecycle::WorkspaceRuntime, ToolError> {
        if self
            .store
            .workspace_for_identity(caller.provenance_key(), caller.repository_directory())
            .await
            .map_err(issue_lifecycle_error)?
            .is_none()
        {
            return Err(issue_failure(
                "stale_workspace",
                "caller repository has no active issue workspace mapping",
                true,
                None,
                None,
            ));
        }
        let runtime = self
            .resolve_workspace_runtime(caller, path)
            .await
            .map_err(issue_scope_authority_error)?;
        let connection = self
            .store
            .database
            .connect()
            .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?;
        let attachment =
            super::issue_storage::resolve_attachment(&connection, runtime.workspace_id(), path)
                .await
                .map_err(issue_lifecycle_error)?;
        let repository = super::issue_storage::resolve_attachment_repository(
            &connection,
            runtime.workspace_id(),
            &attachment.canonical_path,
        )
        .await
        .map_err(issue_lifecycle_error)?;
        if &repository != caller.repository_directory() {
            return Err(issue_not_found());
        }
        Ok(runtime)
    }

    async fn resolve_issue_create_authority(
        &self,
        caller: &CallerWorkspace,
        create: &NormalizedIssueCreate,
    ) -> Result<super::lifecycle::WorkspaceRuntime, ToolError> {
        let mut selected = None;
        for row in create.rows() {
            let runtime = self
                .resolve_issue_path_authority(caller, row.path())
                .await?;
            require_same_issue_runtime(selected.as_ref(), &runtime)?;
            selected.get_or_insert(runtime);
        }
        selected.ok_or_else(|| issue_invalid("issue create batch is empty"))
    }

    async fn resolve_issue_update_authority(
        &self,
        caller: &CallerWorkspace,
        update: &NormalizedIssueUpdate,
    ) -> Result<super::lifecycle::WorkspaceRuntime, ToolError> {
        let mut selected = None;
        for row in update.rows() {
            let runtime = self
                .resolve_issue_identity_authority(caller, row.issue_id())
                .await?;
            require_same_issue_runtime(selected.as_ref(), &runtime)?;
            selected.get_or_insert(runtime);
        }
        selected.ok_or_else(|| issue_invalid("issue update batch is empty"))
    }

    async fn resolve_issue_identity_authority(
        &self,
        caller: &CallerWorkspace,
        issue_id: &IssueId,
    ) -> Result<super::lifecycle::WorkspaceRuntime, ToolError> {
        let connection = self
            .store
            .database
            .connect()
            .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?;
        let mut rows = connection
            .sql_query(
                "SELECT workspace_id, canonical_path
                 FROM coordination_issue_current
                 WHERE issue_id = ? LIMIT 2",
                vec![Value::Text(issue_id.as_str().to_owned())],
            )
            .await
            .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?;
        let Some(row) = rows
            .next()
            .await
            .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?
        else {
            return Err(issue_not_found());
        };
        let workspace_id = WorkspaceId::parse(
            row.get::<String>(0)
                .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?,
        )
        .map_err(|error| issue_lifecycle_error(LifecycleError::Model(error)))?;
        let path = HierarchyPath::parse(
            &row.get::<String>(1)
                .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?,
        )
        .map_err(|error| issue_lifecycle_error(LifecycleError::Issue(error.into())))?;
        if rows
            .next()
            .await
            .map_err(|error| issue_lifecycle_error(LifecycleError::Backend(error)))?
            .is_some()
        {
            return Err(issue_corrupt("issue identity is not unique"));
        }
        let runtime = self.resolve_issue_path_authority(caller, &path).await?;
        if runtime.workspace_id() != &workspace_id {
            return Err(issue_not_found());
        }
        Ok(runtime)
    }

    async fn next_inventory(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
        caller: &CallerWorkspace,
        cursor_override: Option<u64>,
    ) -> Result<NextInventory, ToolError> {
        let inspection = self
            .store
            .inspect_legal_work(workspace_id, scope)
            .await
            .map_err(tool_error)?;
        let affordance_cursor = cursor_override.unwrap_or(inspection.affordance_cursor);
        if inspection.eligible_tasks.len() > MAX_INVENTORY_ITEMS {
            return Err(next_response_too_large(
                scope,
                inspection
                    .eligible_tasks
                    .first()
                    .map(|action| &action.target_path),
                "eligible task inventory exceeds 256 rows",
            ));
        }
        let scope_action = inspection.scope_action.as_ref().map(|action| {
            checkout_affordance(action, workspace_id, scope, caller, affordance_cursor)
        });
        let eligible_tasks = inspection
            .eligible_tasks
            .iter()
            .map(|action| {
                (
                    action.clone(),
                    checkout_affordance(action, workspace_id, scope, caller, affordance_cursor),
                )
            })
            .collect::<Vec<_>>();
        let available = inspection.available_cycles.clone();
        if available.len() > MAX_INVENTORY_ITEMS {
            let candidate = available
                .first()
                .and_then(|cycle| HierarchyPath::parse(&cycle.declaration.path).ok());
            return Err(next_response_too_large(
                scope,
                candidate.as_ref(),
                "available cycle inventory exceeds 256 rows",
            ));
        }
        let workspace_cursor = inspection.workspace_cursor;
        let available_cycles = available
            .into_iter()
            .map(|cycle| available_cycle_view(cycle, workspace_cursor))
            .collect::<Vec<_>>();
        Ok(NextInventory {
            inspection,
            affordance_cursor,
            scope_action,
            eligible_tasks,
            available_cycles,
        })
    }

    async fn complete_checkout(
        &self,
        request: CheckoutReceiptRequest,
        result: CoordinatorNextResult,
        mutation: CheckoutMutation,
        result_authority: CheckoutResultAuthority,
        scope: &HierarchyPath,
        inventory: &NextInventory,
    ) -> Result<Json<CoordinatorNextResult>, ToolError> {
        preflight_next_result(&result, scope, inventory.narrowing_candidate().as_ref())?;
        self.store
            .commit_checkout(
                request,
                mutation,
                inventory.inspection.clone(),
                result_authority,
                &result,
            )
            .await
            .map_err(|error| match error {
                LifecycleError::CheckoutAffordanceChanged { .. } => stale_affordance(scope),
                error => tool_error(error),
            })?;
        Ok(Json(result))
    }

    async fn assignment_summary(
        &self,
        action: &ActionRecord,
    ) -> Result<AssignmentSummaryView, ToolError> {
        let view = self
            .store
            .assignment_view_for_action(action)
            .await
            .map_err(tool_error)?;
        self.assignment_summary_from_view(action, view).await
    }

    async fn assignment_summary_from_view(
        &self,
        action: &ActionRecord,
        view: AssignmentView,
    ) -> Result<AssignmentSummaryView, ToolError> {
        let (title, objective) = self
            .store
            .action_title_and_objective(action)
            .await
            .map_err(tool_error)?;
        Ok(AssignmentSummaryView {
            path: view.path,
            title,
            objective_excerpt: assignment_excerpt(&objective),
            generation: view.generation,
            role: view.role,
            action: view.action,
            stage: view.stage,
            state: view.state,
            context_digest: view.context_digest,
            planning_snapshot_digest: view.planning_snapshot_digest,
            repository_basis: view.repository,
        })
    }

    async fn prepare_checkout_action(
        &self,
        action: ActionRecord,
        caller: &CallerWorkspace,
        returned_action: Option<ActionRecord>,
    ) -> Result<PreparedCheckout, ToolError> {
        let observation = inspect_worktree(caller.worktree_root())
            .await
            .map_err(tool_error)?;
        if observation.repository_directory() != caller.observation().repository_directory()
            || observation.worktree_root() != caller.observation().worktree_root()
        {
            return Err(invalid(
                "checkout worktree identity changed during preflight",
            ));
        }
        let policy =
            load_accepted_policy(caller.worktree_root(), observation.head_commit().clone())
                .await
                .map_err(tool_error)?;
        let assignment_id = AssignmentId::generate();
        let write_set = default_write_set()?;
        let git_basis =
            AssignmentGitBasis::capture(&observation, policy.digest().clone(), write_set.clone())
                .map_err(tool_error)?;
        let compiled = compile_prompt(
            &self.store,
            &action.workspace_id,
            &action,
            &git_basis,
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
        let snapshot_digest = action
            .planning_snapshot_digest
            .clone()
            .ok_or_else(|| invalid("action has no snapshot digest"))?;
        let frozen = FrozenAssignmentContext {
            assignment_id: assignment_id.clone(),
            context_digest: context_digest.clone(),
            policy_blob_id: policy.blob_id().as_str().to_owned(),
            policy_digest: policy.digest().clone(),
            snapshot_digest,
            planning_context_digest: compiled.planning_context_digest,
            prompt_json: serde_json::to_string(&prompt).map_err(tool_error)?,
            repository_basis: prompt.repository_basis.clone(),
        };
        let git_request = GitCheckoutRequest {
            assignment_id,
            workspace_id: action.workspace_id.clone(),
            project_path: action.project_path.clone(),
            target_path: action.target_path.clone(),
            generation: action.generation,
            role: action.role,
            action: action.action.git_action(),
            context_digest,
            planning_snapshot_id: action
                .planning_snapshot_id
                .clone()
                .ok_or_else(|| invalid("action has no planning snapshot basis"))?,
            worktree_root: caller.worktree_root().to_path_buf(),
            check_policy_digest: policy.digest().clone(),
            authorized_write_set: write_set,
        };
        let assignment = self
            .assignment_summary_from_view(
                &action,
                AssignmentView {
                    path: action.target_path.to_string(),
                    generation: action.generation,
                    role: action.role.into(),
                    action: action.action.into(),
                    stage: action.stage.into(),
                    state: AssignmentStateInput::CheckedOut,
                    context_digest: frozen.context_digest.as_str().to_owned(),
                    planning_snapshot_digest: frozen.snapshot_digest.as_str().to_owned(),
                    sequence_candidates: Vec::new(),
                    check_policy_blob: frozen.policy_blob_id.clone(),
                    check_policy_digest: frozen.policy_digest.as_str().to_owned(),
                    repository: frozen.repository_basis.clone(),
                },
            )
            .await?;
        let mutation = match returned_action {
            None => CheckoutMutation::Reserve(Box::new(PreparedAssignmentCheckout {
                action: action.clone(),
                git_request,
                git_basis,
                context: frozen,
                authority,
            })),
            Some(returned_action) => CheckoutMutation::RetryAndReserve {
                returned_action,
                checkout: Box::new(PreparedAssignmentCheckout {
                    action: action.clone(),
                    git_request,
                    git_basis,
                    context: frozen,
                    authority,
                }),
            },
        };
        Ok(PreparedCheckout {
            mutation,
            action,
            assignment,
        })
    }

    #[cfg(test)]
    fn checkout_action<'a>(
        &'a self,
        action: ActionRecord,
        caller: &'a CallerWorkspace,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AssignmentView, ToolError>> + 'a>>
    {
        Box::pin(async move {
            let prepared = self
                .prepare_checkout_action(action.clone(), caller, None)
                .await?;
            let CheckoutMutation::Reserve(checkout) = prepared.mutation else {
                unreachable!("test checkout helper always prepares pending work")
            };
            self.store
                .register_and_checkout_git_assignment(checkout.git_request)
                .await
                .map_err(tool_error)?;
            self.store
                .record_assignment_checkout(action.clone(), checkout.context, checkout.authority)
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
        })
    }

    #[cfg(test)]
    fn submit_closed<'a>(
        &'a self,
        request: FinalCoordinatorSubmitRequest,
        caller: &'a CallerWorkspace,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<SubmissionReceipt, ToolError>> + 'a>,
    > {
        Box::pin(self.submit_closed_cancellable(request, caller, RequestCancellation::pending()))
    }

    async fn submit_closed_cancellable(
        &self,
        request: FinalCoordinatorSubmitRequest,
        caller: &CallerWorkspace,
        cancellation: RequestCancellation,
    ) -> Result<SubmissionReceipt, ToolError> {
        self.submit_closed_with_max_response_bytes_cancellable(
            request,
            caller,
            MAX_PUBLIC_PAYLOAD_BYTES,
            cancellation,
        )
        .await
    }

    async fn submit_planning_session(
        &self,
        path: &str,
        session_id: &str,
        generation: u64,
        context_digest: &str,
        outcome: PlanningSessionSubmitOutcome,
        caller: &CallerWorkspace,
    ) -> Result<PlanningSessionSubmissionReceipt, ToolError> {
        let project = parse_project(path)?;
        let workspace_id = self.resolve_workspace(caller, &project).await?;
        let context = parse_context(context_digest)?;
        let (session, cursor) = match outcome {
            PlanningSessionSubmitOutcome::WithdrawCandidate => self
                .store
                .withdraw_planning_candidate(
                    &workspace_id,
                    &project,
                    session_id,
                    generation,
                    &context,
                    caller.repository_directory(),
                    caller.observation().worktree_root(),
                )
                .await
                .map_err(tool_error)?,
            PlanningSessionSubmitOutcome::ReturnPlanningSession => self
                .store
                .return_planning_session(
                    &workspace_id,
                    &project,
                    session_id,
                    generation,
                    &context,
                    caller.repository_directory(),
                    caller.observation().worktree_root(),
                )
                .await
                .map_err(tool_error)?,
        };
        Ok(PlanningSessionSubmissionReceipt {
            project_path: project.to_string(),
            session_id: session.session_id,
            generation: session.generation,
            context_digest: session.context_digest,
            state: session.state,
            workspace_cursor: cursor,
            detail: match outcome {
                PlanningSessionSubmitOutcome::WithdrawCandidate => "candidate_withdrawn",
                PlanningSessionSubmitOutcome::ReturnPlanningSession => "planning_session_returned",
            }
            .into(),
        })
    }

    async fn prepare_child_terminal_verification(
        &self,
        request: ChildTerminalVerificationRequest<'_>,
    ) -> Result<Option<PreparedChildVerification>, ToolError> {
        let ChildTerminalVerificationRequest {
            workspace_id,
            path,
            generation,
            context,
            disposition,
            caller,
            cancellation,
        } = request;
        if !matches!(
            disposition,
            SubmissionDisposition::Completed | SubmissionDisposition::Accepted
        ) {
            return Ok(None);
        }
        let (action, frozen) = self
            .store
            .assignment_history_for_request(workspace_id, path, generation, context)
            .await
            .map_err(|error| submission_transition_error(error, path))?;
        require_same_worktree(&frozen, caller)?;
        let is_exact_retry = match disposition {
            SubmissionDisposition::Completed => matches!(
                action.state,
                StoredAssignmentState::Completed | StoredAssignmentState::Accepted
            ),
            SubmissionDisposition::Accepted => action.state == StoredAssignmentState::Accepted,
            SubmissionDisposition::Blocked
            | SubmissionDisposition::ReturnedAssignment
            | SubmissionDisposition::ChangesRequested => false,
        };
        if is_exact_retry || action.role == CoordinationRole::Coordinator {
            return Ok(None);
        }
        let bundle = verify_assignment(
            &self.store,
            workspace_id,
            path,
            VerificationRequest::new(
                action.role,
                generation,
                context,
                None,
                cancellation,
                &self.verification_process_owners,
            ),
        )
        .await
        .map_err(|error| assignment_validation_error(error, path))?;
        Ok(Some(PreparedChildVerification {
            action,
            frozen,
            bundle,
            disposition,
        }))
    }

    async fn persist_prepared_child_verification(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context: &ContextDigest,
        caller: &CallerWorkspace,
        prepared: PreparedChildVerification,
    ) -> Result<(), ToolError> {
        let (observed, _) = self
            .store
            .assignment_history_for_request(workspace_id, path, generation, context)
            .await
            .map_err(|error| submission_transition_error(error, path))?;
        let transitioned = match prepared.disposition {
            SubmissionDisposition::Completed => matches!(
                observed.state,
                StoredAssignmentState::Completed | StoredAssignmentState::Accepted
            ),
            SubmissionDisposition::Accepted => observed.state == StoredAssignmentState::Accepted,
            SubmissionDisposition::Blocked
            | SubmissionDisposition::ReturnedAssignment
            | SubmissionDisposition::ChangesRequested => false,
        };
        if transitioned {
            return Ok(());
        }
        let revalidated = validate_frozen_assignment(
            &self.store,
            workspace_id,
            path,
            Some(prepared.action.role),
            generation,
            context,
        )
        .await
        .map_err(|error| assignment_validation_error(error, path))?;
        if revalidated.action != prepared.action || revalidated.frozen != prepared.frozen {
            return Err(submission_transition_error(
                LifecycleError::StaleContext,
                path,
            ));
        }
        require_same_worktree(&revalidated.frozen, caller)?;
        self.store
            .require_action_mutation_allowed(&revalidated.action)
            .await
            .map_err(tool_error)?;
        self.store
            .record_verification_bundle(
                workspace_id,
                &revalidated.action,
                &revalidated.frozen,
                &prepared.bundle,
                &revalidated.observation,
            )
            .await
            .map_err(tool_error)?;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one guarded submission binds its exact assignment, outcome, evidence, and response limit"
    )]
    async fn transition_simple_submission_with_verification(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context: &ContextDigest,
        disposition: SubmissionDisposition,
        summary: Option<String>,
        sprawl: Option<super::closure_storage::LiveSprawlSubmission>,
        cleanup: Option<super::closure_storage::LiveCycleCleanupSubmission>,
        max_response_bytes: usize,
        caller: &CallerWorkspace,
        cancellation: RequestCancellation,
    ) -> Result<SubmissionReceipt, ToolError> {
        let prepared = self
            .prepare_child_terminal_verification(ChildTerminalVerificationRequest {
                workspace_id,
                path,
                generation,
                context,
                disposition,
                caller,
                cancellation: cancellation.clone(),
            })
            .await?;
        let _planning_transition = cancellation
            .wait_for(self.store.planning_transition_guard())
            .await
            .map_err(|error| request_cancelled_error(error, path))?;
        if let Some(prepared) = prepared {
            if cancellation.is_cancelled() {
                return Err(request_cancelled_error(
                    super::request_workspace::RequestCancelled,
                    path,
                ));
            }
            self.persist_prepared_child_verification(
                workspace_id,
                path,
                generation,
                context,
                caller,
                prepared,
            )
            .await?;
        }
        Box::pin(self.store.transition_simple_submission_closed(
            workspace_id,
            path,
            generation,
            context,
            disposition,
            summary,
            sprawl,
            cleanup,
            max_response_bytes,
        ))
        .await
        .map_err(|error| submission_transition_error(error, path))
    }

    #[cfg(test)]
    async fn submit_closed_with_max_response_bytes(
        &self,
        request: FinalCoordinatorSubmitRequest,
        caller: &CallerWorkspace,
        max_response_bytes: usize,
    ) -> Result<SubmissionReceipt, ToolError> {
        self.submit_closed_with_max_response_bytes_cancellable(
            request,
            caller,
            max_response_bytes,
            RequestCancellation::pending(),
        )
        .await
    }

    async fn submit_closed_with_max_response_bytes_cancellable(
        &self,
        request: FinalCoordinatorSubmitRequest,
        caller: &CallerWorkspace,
        max_response_bytes: usize,
        cancellation: RequestCancellation,
    ) -> Result<SubmissionReceipt, ToolError> {
        let FinalCoordinatorSubmitRequest {
            path,
            session_id,
            generation,
            context_digest,
            outcome,
        } = request;
        if session_id.is_some() {
            return Err(invalid(
                "assignment submit forbids planning-session session_id",
            ));
        }
        let path = parse_path(&path)?;
        let workspace_id = self.resolve_workspace(caller, &path).await?;
        let context = parse_context(&context_digest)?;
        let normalized =
            NormalizedSubmissionOutcome::normalize(outcome.clone()).map_err(invalid)?;
        if let NormalizedSubmissionOutcome::Sprawl {
            verdict,
            normalized_result,
        } = &normalized
        {
            let (_, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let (disposition, verdict) = match verdict {
                SprawlVerdictInput::Clean => {
                    (SubmissionDisposition::Completed, SprawlVerdict::Clean)
                }
                SprawlVerdictInput::Report => {
                    (SubmissionDisposition::Completed, SprawlVerdict::Report)
                }
                SprawlVerdictInput::ReportWithEscalations => (
                    SubmissionDisposition::ReturnedAssignment,
                    SprawlVerdict::ReportWithEscalations,
                ),
                SprawlVerdictInput::Blocked => {
                    (SubmissionDisposition::Blocked, SprawlVerdict::Blocked)
                }
            };
            return self
                .transition_simple_submission_with_verification(
                    &workspace_id,
                    &path,
                    generation,
                    &context,
                    disposition,
                    None,
                    Some(super::closure_storage::LiveSprawlSubmission {
                        verdict,
                        normalized_result: normalized_result.clone(),
                    }),
                    None,
                    max_response_bytes,
                    caller,
                    cancellation,
                )
                .await;
        }
        if let NormalizedSubmissionOutcome::CycleCleanup { submission } = &normalized {
            let (_, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let disposition = match submission.result {
                CycleCleanupResultInput::Accepted => SubmissionDisposition::Completed,
                CycleCleanupResultInput::Blocked => SubmissionDisposition::Blocked,
            };
            return self
                .transition_simple_submission_with_verification(
                    &workspace_id,
                    &path,
                    generation,
                    &context,
                    disposition,
                    None,
                    None,
                    Some(super::closure_storage::LiveCycleCleanupSubmission {
                        input: submission.clone(),
                    }),
                    max_response_bytes,
                    caller,
                    cancellation,
                )
                .await;
        }
        if let normalized @ (NormalizedSubmissionOutcome::Blocked { .. }
        | NormalizedSubmissionOutcome::ReturnedAssignment { .. }
        | NormalizedSubmissionOutcome::Completed) = normalized
        {
            let (_, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let (disposition, summary) = match normalized {
                NormalizedSubmissionOutcome::Blocked { summary } => {
                    (SubmissionDisposition::Blocked, Some(summary))
                }
                NormalizedSubmissionOutcome::ReturnedAssignment { summary } => {
                    (SubmissionDisposition::ReturnedAssignment, Some(summary))
                }
                NormalizedSubmissionOutcome::Completed => (SubmissionDisposition::Completed, None),
                NormalizedSubmissionOutcome::CycleCleanup { .. } => unreachable!(),
                NormalizedSubmissionOutcome::Sprawl { .. } => unreachable!(),
                NormalizedSubmissionOutcome::Accepted { .. }
                | NormalizedSubmissionOutcome::ChangesRequested { .. } => unreachable!(),
            };
            return self
                .transition_simple_submission_with_verification(
                    &workspace_id,
                    &path,
                    generation,
                    &context,
                    disposition,
                    summary,
                    None,
                    None,
                    max_response_bytes,
                    caller,
                    cancellation,
                )
                .await;
        }
        if let SubmissionOutcomeInput::ChangesRequested(value) = &outcome
            && let ChangesRequestedReviewReportInput::Planning(report) = &value.report
        {
            let _planning_transition = self.store.planning_transition_guard().await;
            let legacy_report = super::role::PlanningReviewReportInput {
                disposition: super::role::PlanningReviewDispositionInput::ChangesRequested,
                findings: report
                    .findings
                    .iter()
                    .cloned()
                    .map(|finding| super::role::PlanningReviewFindingInput {
                        revision_path: finding.revision_path,
                        section_id: finding.section_id,
                        severity: finding.severity,
                        summary: finding.summary,
                        detail: finding.detail,
                    })
                    .collect(),
            };
            let (_, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let report = NormalizedPlanningReviewReport::for_submission(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Returned,
                None,
                Some(legacy_report),
            )
            .map_err(invalid)?
            .ok_or_else(|| invalid("planning review decision has no normalized report"))?;
            return Box::pin(self.store.transition_structured_planning_review_closed(
                &workspace_id,
                &path,
                generation,
                &context,
                SubmissionOutcome::Returned,
                report,
                max_response_bytes,
            ))
            .await
            .map_err(|error| submission_transition_error(error, &path));
        }
        if let SubmissionOutcomeInput::Accepted(value) = &outcome
            && matches!(value.report, CleanReviewReportInput::Planning(_))
        {
            let (_, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let report = NormalizedPlanningReviewReport::for_submission(
                LifecycleStage::PlanningReview,
                SubmissionOutcome::Accepted,
                None,
                Some(super::role::PlanningReviewReportInput {
                    disposition: super::role::PlanningReviewDispositionInput::Clean,
                    findings: Vec::new(),
                }),
            )
            .map_err(invalid)?
            .ok_or_else(|| invalid("planning review decision has no normalized report"))?;
            let prepared = self
                .prepare_child_terminal_verification(ChildTerminalVerificationRequest {
                    workspace_id: &workspace_id,
                    path: &path,
                    generation,
                    context: &context,
                    disposition: SubmissionDisposition::Accepted,
                    caller,
                    cancellation: cancellation.clone(),
                })
                .await?;
            let _planning_transition = cancellation
                .wait_for(self.store.planning_transition_guard())
                .await
                .map_err(|error| request_cancelled_error(error, &path))?;
            if let Some(prepared) = prepared {
                self.persist_prepared_child_verification(
                    &workspace_id,
                    &path,
                    generation,
                    &context,
                    caller,
                    prepared,
                )
                .await?;
            }
            return Box::pin(self.store.transition_structured_planning_review_closed(
                &workspace_id,
                &path,
                generation,
                &context,
                SubmissionOutcome::Accepted,
                report,
                max_response_bytes,
            ))
            .await
            .map_err(|error| submission_transition_error(error, &path));
        }
        if let SubmissionOutcomeInput::ChangesRequested(value) = &outcome
            && let ChangesRequestedReviewReportInput::Boundary(report) = &value.report
        {
            let _planning_transition = self.store.planning_transition_guard().await;
            let (action, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let is_boundary_review = action.role == CoordinationRole::Reviewer
                && action.action == StoredActionKind::Review
                && workflow_review_kind(action.stage) == Some(ReviewKind::Boundary);
            if !is_boundary_review {
                return Err(invalid(
                    "review report kind does not match the frozen review boundary",
                ));
            }
            return Box::pin(
                self.store
                    .transition_boundary_review_changes_requested_closed(
                        &workspace_id,
                        &path,
                        generation,
                        &context,
                        boundary_findings(report.clone())?,
                        max_response_bytes,
                    ),
            )
            .await
            .map_err(|error| submission_transition_error(error, &path));
        }
        if let SubmissionOutcomeInput::Accepted(value) = &outcome
            && matches!(value.report, CleanReviewReportInput::Boundary(_))
        {
            let (action, frozen) = self
                .store
                .assignment_history_for_request(&workspace_id, &path, generation, &context)
                .await
                .map_err(|error| submission_transition_error(error, &path))?;
            require_same_worktree(&frozen, caller)?;
            let is_boundary_review = action.role == CoordinationRole::Reviewer
                && action.action == StoredActionKind::Review
                && workflow_review_kind(action.stage) == Some(ReviewKind::Boundary);
            if !is_boundary_review {
                return Err(invalid(
                    "review report kind does not match the frozen review boundary",
                ));
            }
            let prepared = self
                .prepare_child_terminal_verification(ChildTerminalVerificationRequest {
                    workspace_id: &workspace_id,
                    path: &path,
                    generation,
                    context: &context,
                    disposition: SubmissionDisposition::Accepted,
                    caller,
                    cancellation: cancellation.clone(),
                })
                .await?;
            let _planning_transition = cancellation
                .wait_for(self.store.planning_transition_guard())
                .await
                .map_err(|error| request_cancelled_error(error, &path))?;
            if let Some(prepared) = prepared {
                self.persist_prepared_child_verification(
                    &workspace_id,
                    &path,
                    generation,
                    &context,
                    caller,
                    prepared,
                )
                .await?;
            }
            return Box::pin(self.store.transition_boundary_review_accepted_closed(
                &workspace_id,
                &path,
                generation,
                &context,
                max_response_bytes,
            ))
            .await
            .map_err(|error| submission_transition_error(error, &path));
        }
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
        let assignment_id = action
            .assignment_id
            .as_ref()
            .ok_or_else(|| invalid("submission assignment has no frozen identity"))?
            .to_string();
        let before = assignment_state_view(&action);
        let is_review = action.role == CoordinationRole::Reviewer
            && action.action == StoredActionKind::Review
            && workflow_review_kind(action.stage).is_some_and(|kind| kind != ReviewKind::None);
        let planning_review = workflow_review_kind(action.stage) == Some(ReviewKind::Planning);

        let mut review_receipt = None;
        let invalidated_ids = Vec::new();
        let reseeded_ids = Vec::new();
        let (legacy_outcome, summary, report, disposition) = match outcome {
            SubmissionOutcomeInput::Blocked(value) => (
                SubmissionOutcome::Blocked,
                Some(value.summary),
                None,
                SubmissionDisposition::Blocked,
            ),
            SubmissionOutcomeInput::ReturnedAssignment(value) => {
                if is_review {
                    return Err(invalid(
                        "returned_assignment is forbidden for a review-decision assignment",
                    ));
                }
                (
                    SubmissionOutcome::Returned,
                    Some(value.summary),
                    None,
                    SubmissionDisposition::ReturnedAssignment,
                )
            }
            SubmissionOutcomeInput::Completed(_) => {
                if is_review {
                    return Err(invalid(
                        "completed is forbidden for a review-decision assignment",
                    ));
                }
                (
                    SubmissionOutcome::Completed,
                    None,
                    None,
                    SubmissionDisposition::Completed,
                )
            }
            SubmissionOutcomeInput::CycleCleanup(_) => {
                unreachable!("closed cleanup submissions return before legacy routing")
            }
            SubmissionOutcomeInput::Sprawl(_) => {
                unreachable!("closed sprawl submissions return before legacy routing")
            }
            SubmissionOutcomeInput::Accepted(value) => {
                if !is_review {
                    return Err(invalid("accepted requires a review-decision assignment"));
                }
                let report = match value.report {
                    CleanReviewReportInput::Planning(_) if planning_review => {
                        Some(super::role::PlanningReviewReportInput {
                            disposition: super::role::PlanningReviewDispositionInput::Clean,
                            findings: Vec::new(),
                        })
                    }
                    CleanReviewReportInput::Boundary(_) if !planning_review => None,
                    CleanReviewReportInput::Planning(_) | CleanReviewReportInput::Boundary(_) => {
                        return Err(invalid(
                            "review report kind does not match the frozen review boundary",
                        ));
                    }
                };
                (
                    SubmissionOutcome::Accepted,
                    None,
                    report,
                    SubmissionDisposition::Accepted,
                )
            }
            SubmissionOutcomeInput::ChangesRequested(_) => {
                unreachable!("closed changes-requested submissions return before legacy routing")
            }
            SubmissionOutcomeInput::PlanningSession(_) => {
                unreachable!("planning-session submissions return before assignment routing")
            }
        };

        let legacy = self
            .submit(
                CoordinatorSubmitRequest {
                    path: path.to_string(),
                    generation,
                    context_digest: context_digest.clone(),
                    outcome: legacy_outcome,
                    summary,
                    review_report: report,
                },
                caller,
            )
            .await?;
        if is_review {
            review_receipt = if planning_review {
                match legacy.review_report.as_ref() {
                    Some(report) => Some(
                        planning_review_receipt(
                            &self.store,
                            &workspace_id,
                            report,
                            &validated.frozen,
                        )
                        .await?,
                    ),
                    None => None,
                }
            } else {
                Some(
                    boundary_review_receipt(
                        &self.store,
                        &workspace_id,
                        &review_receipt_id_for_action(
                            &self.store,
                            &workspace_id,
                            &action.action_id,
                        )
                        .await?,
                        &invalidated_ids,
                        &reseeded_ids,
                    )
                    .await?,
                )
            };
        }
        let after_state = match disposition {
            SubmissionDisposition::Blocked => AssignmentStateInput::Blocked,
            SubmissionDisposition::ReturnedAssignment | SubmissionDisposition::ChangesRequested => {
                AssignmentStateInput::Returned
            }
            SubmissionDisposition::Completed => AssignmentStateInput::Completed,
            SubmissionDisposition::Accepted => AssignmentStateInput::Accepted,
        };
        let receipt = SubmissionReceipt {
            operation: SubmittedOperation::Submitted,
            path: path.to_string(),
            generation,
            assignment_id,
            outcome: disposition,
            before,
            after: AssignmentStateView {
                role: action.role.into(),
                action: action.action.into(),
                stage: action.stage.into(),
                state: after_state,
            },
            workspace_cursor: legacy.workspace_cursor,
            review_receipt,
            cycle_cleanup: None,
            invalidated: Vec::new(),
            reseeded: Vec::new(),
            prompt_request: None,
        };
        preflight_control_result_with_limit(&receipt, &path, max_response_bytes)?;
        Ok(receipt)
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
            review_report,
        } = request;
        let path = parse_path(&path)?;
        let workspace_id = self.resolve_workspace(caller, &path).await?;
        let _planning_transition = self.store.planning_transition_guard().await;
        let context = parse_context(&context_digest)?;
        let structured_report = review_report
            .map(|review_report| {
                NormalizedPlanningReviewReport::for_submission(
                    LifecycleStage::PlanningReview,
                    outcome,
                    summary.as_deref(),
                    Some(review_report),
                )
                .map_err(invalid)
                .and_then(|report| {
                    report
                        .ok_or_else(|| invalid("planning-review decisions require a review report"))
                })
            })
            .transpose()?;
        if let Some(report) = structured_report.as_ref()
            && let Some(result) = self
                .store
                .structured_planning_review_retry(
                    &workspace_id,
                    &path,
                    generation,
                    &context,
                    outcome,
                    report,
                )
                .await
                .map_err(planning_review_submission_error)?
        {
            return Ok(result);
        }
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
        if let Some(report) = structured_report {
            if workflow_review_kind(action.stage) != Some(ReviewKind::Planning)
                || action.role != CoordinationRole::Reviewer
                || action.action != StoredActionKind::Review
            {
                return Err(invalid("a review report is forbidden for this submission"));
            }
            self.store
                .require_action_mutation_allowed(&action)
                .await
                .map_err(tool_error)?;
            let decision = SubmissionMutationDecision::select(outcome, action.stage);
            if decision.requires_verification() {
                self.store
                    .require_terminal_verification_gate(&action, &validated.frozen)
                    .await
                    .map_err(tool_error)?;
            }
            return Box::pin(self.store.transition_structured_planning_review(
                &workspace_id,
                &path,
                generation,
                &context,
                outcome,
                report,
            ))
            .await
            .map_err(planning_review_submission_error);
        }
        NormalizedPlanningReviewReport::for_submission(
            action.stage,
            outcome,
            summary.as_deref(),
            None,
        )
        .map_err(invalid)?;
        self.store
            .require_action_mutation_allowed(&action)
            .await
            .map_err(tool_error)?;
        let decision = SubmissionMutationDecision::select(outcome, action.stage);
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
        Box::pin(self.store.transition_assignment(
            &workspace_id,
            &path,
            generation,
            &context,
            decision.outcome(),
        ))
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
            review_report: None,
            publication_preparation: None,
        })
    }

    async fn generate(
        &self,
        request: CoordinatorGenerateRequest,
        caller: &CallerWorkspace,
    ) -> Result<GenerationResponse, ToolError> {
        let decision = GenerationDecision::select(request.mode());
        let project = parse_project(request.path())?;
        let workspace_id = self.resolve_workspace(caller, &project).await?;
        let (action, frozen) = self
            .store
            .current_action_for_role(&workspace_id, &project, CoordinationRole::Coordinator)
            .await
            .map_err(|error| current_assignment_error(error, &project))?;
        require_same_worktree(&frozen, caller)?;
        let candidate = self
            .store
            .render_project_candidate(&workspace_id, &project)
            .await
            .map_err(tool_error)?;
        let project_folder = caller.worktree_root().join(candidate.project_folder());
        let preview = candidate
            .generation_preview(Some(&project_folder))
            .map_err(tool_error)?;
        match decision {
            GenerationDecision::Preview => Ok(GenerationResponse::Preview(preview)),
            GenerationDecision::Apply => {
                let expected_preview = request
                    .apply_basis()
                    .ok_or_else(|| invalid("apply requires an exact preview basis"))?;
                validate_generation_apply_basis(expected_preview)?;
                let mut receipt =
                    preflight_generation_receipt(&project.to_string(), expected_preview)?;
                let assignment_id = action
                    .assignment_id
                    .as_ref()
                    .ok_or_else(|| invalid("generation assignment is not checked out"))?;
                let operation = self
                    .store
                    .prepare_generated_operation_against_basis(
                        assignment_id,
                        &candidate,
                        expected_preview,
                    )
                    .await
                    .map_err(generation_git_error)?;
                let resulting_commit = self
                    .store
                    .reconcile_generated_operation(operation.id())
                    .await
                    .map_err(generation_git_error)?
                    .commit()
                    .as_str()
                    .to_owned();
                *receipt
                    .get_mut("resulting_commit")
                    .ok_or_else(|| tool_error("generation receipt lost its commit field"))? =
                    serde_json::Value::String(resulting_commit);
                Ok(GenerationResponse::Apply(receipt))
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one closed typed publication boundary dispatches four non-overlapping operations"
    )]
    async fn publish(
        &self,
        request: CoordinatorPublishRequest,
        caller: &CallerWorkspace,
    ) -> Result<CoordinatorPublishResult, ToolError> {
        let decision = PublicationDecision::select(request.command);
        match decision {
            PublicationDecision::DocumentRevision {
                path,
                expected_generation,
            } => {
                let document_path = parse_path(&path)?;
                let workspace_id = self.resolve_workspace(caller, &document_path).await?;
                let result = CoordinationCommandBoundary::new(self.store.clone())
                    .publish_revision_in_workspace(
                        &workspace_id,
                        PublishDocumentRevision::new(path, expected_generation),
                    )
                    .await?;
                Ok(result.into())
            }
            PublicationDecision::PlanningSnapshot {
                path,
                session_id,
                generation,
                context_digest,
                repository_basis_digest,
                revisions,
            } => {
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
                    .publish_planning_candidate(
                        command,
                        &session_id,
                        generation,
                        &parse_context(&context_digest)?,
                        &ContentDigest::parse(repository_basis_digest).map_err(invalid)?,
                    )
                    .await
                    .map_err(tool_error)?;
                let cursor = self
                    .store
                    .workspace_cursor(&workspace_id)
                    .await
                    .map_err(tool_error)?;
                Ok(operation_result(&path, "planning_snapshot", cursor).into())
            }
            PublicationDecision::PlanningResolution {
                path,
                link_id,
                planning,
                source_evidence_id,
                source_evidence_digest,
                targets,
            } => {
                let project = parse_project(&path)?;
                let workspace_id = self.resolve_workspace(caller, &project).await?;
                let _planning_transition = self.store.planning_transition_guard().await;
                let link = self
                    .store
                    .persist_planning_resolution(
                        &workspace_id,
                        link_id,
                        planning,
                        source_evidence_id,
                        source_evidence_digest,
                        targets,
                    )
                    .await
                    .map_err(tool_error)?;
                let cursor = self
                    .store
                    .workspace_cursor(&workspace_id)
                    .await
                    .map_err(tool_error)?;
                let mut result = operation_result(&project, "planning_resolution", cursor);
                result.detail = link.link_digest;
                Ok(result.into())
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
                let scope = parse_path(&path)?;
                let project = project_of(&scope);
                let workspace_id = self.resolve_workspace(caller, &project).await?;
                let (action, frozen) = self
                    .store
                    .current_action_for_role(&workspace_id, &scope, CoordinationRole::Coordinator)
                    .await
                    .map_err(tool_error)?;
                require_same_worktree(&frozen, caller)?;
                if active_workflow()
                    .ok()
                    .and_then(|workflow| workflow.stage(action.stage))
                    .is_none_or(|stage| stage.engine_primitive != EnginePrimitive::Publication)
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
                    review_report: None,
                    publication_preparation: Some(PublicationPreparationView {
                        prepared_operation_digest: prepared.prepared_digest().as_str().to_owned(),
                        expected_head: prepared.expected_head().as_str().to_owned(),
                    }),
                }
                .into())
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
                let scope = parse_path(&path)?;
                let project = project_of(&scope);
                let workspace_id = self.resolve_workspace(caller, &project).await?;
                let (action, frozen) = self
                    .store
                    .current_action_for_role(&workspace_id, &scope, CoordinationRole::Coordinator)
                    .await
                    .map_err(tool_error)?;
                require_same_worktree(&frozen, caller)?;
                if active_workflow()
                    .ok()
                    .and_then(|workflow| workflow.stage(action.stage))
                    .is_none_or(|stage| stage.engine_primitive != EnginePrimitive::Publication)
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
                    review_report: None,
                    publication_preparation: None,
                }
                .into())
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
                let workspace_id = self.resolve_workspace(caller, &path).await?;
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
                if workflow_review_kind(validated.action.stage) == Some(ReviewKind::Planning) {
                    let _planning_transition = self.store.planning_transition_guard().await;
                    return self
                        .store
                        .administratively_return_planning_review(
                            &workspace_id,
                            &path,
                            generation,
                            &context,
                            reason,
                        )
                        .await
                        .map_err(planning_review_submission_error);
                }
                self.submit(
                    CoordinatorSubmitRequest {
                        path: path.to_string(),
                        generation,
                        context_digest: context.as_str().to_owned(),
                        outcome: SubmissionOutcome::Returned,
                        summary: Some(reason),
                        review_report: None,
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
                let (action, frozen) = self
                    .store
                    .current_action_any_role(&workspace_id, &path)
                    .await
                    .map_err(|error| current_assignment_error(error, &path))?;
                require_same_worktree(&frozen, caller)?;
                let context = frozen.context_digest;
                if workflow_review_kind(action.stage) == Some(ReviewKind::Planning) {
                    let _planning_transition = self.store.planning_transition_guard().await;
                    return self
                        .store
                        .administratively_return_planning_review(
                            &workspace_id,
                            &path,
                            generation,
                            &context,
                            reason,
                        )
                        .await
                        .map_err(planning_review_submission_error);
                }
                let submit = CoordinatorSubmitRequest {
                    path: path.to_string(),
                    generation,
                    context_digest: context.as_str().to_owned(),
                    outcome: SubmissionOutcome::Returned,
                    summary: Some(reason),
                    review_report: None,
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
        if path.kind() == EntityKind::Project
            && let Some(session) = self
                .store
                .planning_session_view(workspace_id, path)
                .await
                .map_err(tool_error)?
            && session.generation == generation
            && session.context_digest == context.as_str()
            && session.state == crate::coordination::role::PlanningSessionStateInput::Drafting
        {
            self.store
                .open_planning_session(
                    workspace_id,
                    path,
                    caller.repository_directory(),
                    caller.observation().worktree_root(),
                )
                .await
                .map_err(|error| planning_prompt_error(error, path))?;
            return Ok(());
        }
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

#[cfg(test)]
#[derive(Clone)]
pub(crate) enum CheckoutPreTransactionInterleaving {
    AdvanceAffordanceCursor,
    InvalidateSequenceReadiness { sequence_path: HierarchyPath },
}

#[cfg(test)]
tokio::task_local! {
    static CHECKOUT_PRE_TRANSACTION_INTERLEAVING: CheckoutPreTransactionInterleaving;
}

#[cfg(test)]
pub(crate) async fn with_checkout_pre_transaction_interleaving<F>(
    interleaving: CheckoutPreTransactionInterleaving,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    CHECKOUT_PRE_TRANSACTION_INTERLEAVING
        .scope(interleaving, future)
        .await
}

#[cfg(test)]
async fn run_checkout_pre_transaction_interleaving(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<(), LifecycleError> {
    let interleaving = CHECKOUT_PRE_TRANSACTION_INTERLEAVING
        .try_with(Clone::clone)
        .ok();
    match interleaving {
        Some(CheckoutPreTransactionInterleaving::AdvanceAffordanceCursor) => {
            store
                .advance_checkout_affordance_cursor_for_test(workspace_id, &action.target_path)
                .await?;
        }
        Some(CheckoutPreTransactionInterleaving::InvalidateSequenceReadiness { sequence_path }) => {
            store
                .invalidate_sequence_readiness_for_checkout_test(workspace_id, &sequence_path)
                .await?;
        }
        None => {}
    }
    Ok(())
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for CoordinationService {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(server_capabilities())
            .with_protocol_version(ProtocolVersion::V_2026_07_28)
            .with_server_info(server_implementation())
            .with_instructions(SERVER_INSTRUCTIONS)
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
    }

    fn initialize(
        &self,
        _request: InitializeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<InitializeResult, ErrorData>> + Send + '_ {
        std::future::ready(Err(ErrorData::method_not_found::<InitializeResultMethod>()))
    }

    fn discover(
        &self,
        context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<DiscoverResult, ErrorData>> + Send + '_ {
        std::future::ready(admit_request_context(&context).map(|_| discovery_result()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        mut context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let mut admission = admit_request_context(&context)?;
        let arguments = request.arguments.clone().unwrap_or_default();
        macro_rules! reject_invalid_arguments {
            ($request_type:ty) => {
                if let Err(error) = serde_json::from_value::<$request_type>(
                    serde_json::Value::Object(arguments.clone()),
                ) {
                    return status_invalid_input_response(error).map(Into::into);
                }
            };
        }
        match request.name.as_ref() {
            "coordinator_generate" => reject_invalid_arguments!(CoordinatorGenerateRequest),
            "coordinator_prompt" => reject_invalid_arguments!(CoordinatorPromptRequest),
            "coordinator_status" => reject_invalid_arguments!(StatusRequest),
            "coordinator_verify" | "reviewer_verify" | "worker_verify" => {
                reject_invalid_arguments!(VerifyRequest);
            }
            "dashboard_open" => reject_invalid_arguments!(OpenDashboardRequest),
            "document_read" => reject_invalid_arguments!(DocumentReadInput),
            "document_search" => reject_invalid_arguments!(DocumentSearchInput),
            "git_evidence" => reject_invalid_arguments!(GitEvidenceRequest),
            "issue_search" => reject_invalid_arguments!(IssueSearchRequest),
            "reviewer_prompt" | "worker_prompt" => reject_invalid_arguments!(PromptRequest),
            _ => {}
        }
        if request.name == "coordinator_reopen"
            && let Err(error) = serde_json::from_value::<CoordinatorReopenRequest>(
                serde_json::Value::Object(arguments.clone()),
            )
        {
            return direct_reopen_invalid_input(error)
                .into_call_tool_result()
                .map(Into::into);
        }
        if !matches!(request.name.as_ref(), "commit_validate" | "tool_help") {
            let workspace = match CallerWorkspace::resolve(&admission).await {
                Ok(workspace) => workspace,
                Err(error) => {
                    return caller_workspace_error(error)
                        .into_call_tool_result()
                        .map(Into::into);
                }
            };
            admission.cache_resolved_workspace(workspace);
        }
        context.extensions.insert(admission);
        let context = ToolCallContext::new(self, request, context);
        self.tool_router.call(context).await
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Err(ErrorData::method_not_found::<
            rmcp::model::ListPromptsRequestMethod,
        >())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        admit_request_context(&context)?;
        Ok(ListToolsResult::with_all_items(self.tool_router.list_all())
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        admit_request_context(&context)?;
        let resource = Resource::new(WIDGET_URI, "pisct-coordination-dashboard-launcher")
            .with_title("PISCT coordination dashboard")
            .with_description("Launches the local coordination coordination dashboard")
            .with_mime_type(WIDGET_MIME_TYPE)
            .with_size(WIDGET_HTML.len().try_into().unwrap_or(u64::MAX))
            .with_meta(widget_meta());
        Ok(ListResourcesResult::with_all_items(vec![resource])
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        admit_request_context(&context)?;
        if request.uri != WIDGET_URI {
            return Err(ErrorData::resource_not_found(
                format!("resource '{}' was not found", request.uri),
                None,
            ));
        }
        let contents = ResourceContents::text(WIDGET_HTML, WIDGET_URI)
            .with_mime_type(WIDGET_MIME_TYPE)
            .with_meta(widget_meta());
        Ok(ReadResourceResult::new(vec![contents])
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private)
            .into())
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

#[derive(Debug)]
enum ImportSourceFailure {
    Missing { label: String },
    Malformed { label: String, detail: String },
    WrongKind { label: String, detail: String },
    Unreadable { label: String },
    TooLarge { label: String, detail: String },
    Backend { label: String },
}

impl ImportSourceFailure {
    const fn code(&self) -> &'static str {
        match self {
            Self::Missing { .. } => "missing_input",
            Self::Malformed { .. } => "malformed_input",
            Self::WrongKind { .. } => "wrong_input_kind",
            Self::Unreadable { .. } => "unreadable_input",
            Self::TooLarge { .. } => "input_too_large",
            Self::Backend { .. } => "backend_error",
        }
    }

    const fn retryable(&self) -> bool {
        matches!(self, Self::Backend { .. })
    }

    fn public_message(&self) -> String {
        match self {
            Self::Missing { label } => format!("bootstrap input '{label}' does not exist"),
            Self::Malformed { label, detail } => {
                format!("bootstrap input '{label}' is malformed: {detail}")
            }
            Self::WrongKind { label, detail } => {
                format!("bootstrap input '{label}' has the wrong file kind: {detail}")
            }
            Self::Unreadable { label } => format!("bootstrap input '{label}' is not readable"),
            Self::TooLarge { label, detail } => {
                format!("bootstrap input '{label}' is too large: {detail}")
            }
            Self::Backend { label } => format!(
                "bootstrap input '{}' could not be read because a runtime or resource is temporarily unavailable",
                label
            ),
        }
    }
}

fn read_import_packet(
    worktree_root: &Path,
    authored: &str,
) -> Result<BootstrapPacket, ImportSourceFailure> {
    let project_folder = validated_project_folder(worktree_root, authored)?;
    BootstrapPacket::read(&project_folder)
        .map_err(|error| classify_bootstrap_error(error, &project_folder, authored))
}

fn validated_project_folder(
    worktree_root: &Path,
    authored: &str,
) -> Result<PathBuf, ImportSourceFailure> {
    const MAX_PROJECT_FOLDER_BYTES: usize = 4_096;

    if authored.is_empty()
        || authored.len() > MAX_PROJECT_FOLDER_BYTES
        || authored.chars().any(char::is_control)
        || authored.contains('\\')
    {
        return Err(ImportSourceFailure::Malformed {
            label: "project_folder".into(),
            detail: "the authored folder is invalid".into(),
        });
    }
    let authored_path = Path::new(authored);
    if authored_path.is_absolute() {
        return Err(invalid_import_folder_shape());
    }
    let mut components = authored_path.components();
    let Some(std::path::Component::Normal(plans_component)) = components.next() else {
        return Err(invalid_import_folder_shape());
    };
    let Some(std::path::Component::Normal(folder_component)) = components.next() else {
        return Err(invalid_import_folder_shape());
    };
    if plans_component != "plans" || components.next().is_some() {
        return Err(invalid_import_folder_shape());
    }
    let folder = folder_component
        .to_str()
        .ok_or_else(|| ImportSourceFailure::Malformed {
            label: "project_folder".into(),
            detail: "the authored folder is not UTF-8".into(),
        })?;
    if authored != format!("plans/{folder}") {
        return Err(ImportSourceFailure::Malformed {
            label: "project_folder".into(),
            detail: "the authored folder must be lexically normalized".into(),
        });
    }

    let plans = worktree_root.join("plans");
    let plans_metadata = std::fs::symlink_metadata(&plans)
        .map_err(|error| classify_import_io(error, "plans/".into()))?;
    if plans_metadata.file_type().is_symlink() || !plans_metadata.is_dir() {
        return Err(ImportSourceFailure::WrongKind {
            label: "plans/".into(),
            detail: "expected a real directory".into(),
        });
    }
    let candidate = plans.join(folder_component);
    let metadata = std::fs::symlink_metadata(&candidate)
        .map_err(|error| classify_import_io(error, authored.to_owned()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(ImportSourceFailure::WrongKind {
            label: authored.into(),
            detail: "expected a real directory".into(),
        });
    }
    Ok(candidate)
}

fn invalid_import_folder_shape() -> ImportSourceFailure {
    ImportSourceFailure::Malformed {
        label: "project_folder".into(),
        detail: "expected one direct child of caller plans/".into(),
    }
}

fn classify_import_io(error: std::io::Error, label: String) -> ImportSourceFailure {
    match error.kind() {
        std::io::ErrorKind::NotFound => ImportSourceFailure::Missing { label },
        std::io::ErrorKind::PermissionDenied => ImportSourceFailure::Unreadable { label },
        std::io::ErrorKind::IsADirectory | std::io::ErrorKind::NotADirectory => {
            ImportSourceFailure::WrongKind {
                label,
                detail: "the filesystem object has an incompatible kind".into(),
            }
        }
        std::io::ErrorKind::InvalidData | std::io::ErrorKind::InvalidInput => {
            ImportSourceFailure::Malformed {
                label,
                detail: "the filesystem rejected invalid input data".into(),
            }
        }
        std::io::ErrorKind::Interrupted
        | std::io::ErrorKind::WouldBlock
        | std::io::ErrorKind::TimedOut => ImportSourceFailure::Backend { label },
        _ => ImportSourceFailure::Backend { label },
    }
}

fn classify_bootstrap_error(
    error: BootstrapError,
    project_folder: &Path,
    authored: &str,
) -> ImportSourceFailure {
    match error {
        BootstrapError::Read { path, source } => {
            classify_import_io(source, import_path_label(project_folder, authored, &path))
        }
        BootstrapError::Symlink(path) => ImportSourceFailure::WrongKind {
            label: import_path_label(project_folder, authored, &path),
            detail: "symlinks are not importable".into(),
        },
        BootstrapError::NonUtf8Path(_) => ImportSourceFailure::Malformed {
            label: "non-UTF-8 bootstrap entry".into(),
            detail: "all import paths must be UTF-8".into(),
        },
        BootstrapError::MissingManifest => ImportSourceFailure::Missing {
            label: "manifest.json".into(),
        },
        error @ (BootstrapError::TooManyEntries
        | BootstrapError::FileTooLarge(_)
        | BootstrapError::PacketTooLarge) => ImportSourceFailure::TooLarge {
            label: authored.into(),
            detail: bounded_import_text(&error.to_string()),
        },
        error => ImportSourceFailure::Malformed {
            label: authored.into(),
            detail: bounded_import_text(&error.to_string()),
        },
    }
}

fn import_path_label(project_folder: &Path, authored: &str, path: &Path) -> String {
    if path == project_folder {
        return authored.to_owned();
    }
    path.strip_prefix(project_folder)
        .ok()
        .and_then(Path::to_str)
        .filter(|relative| {
            !relative.is_empty()
                && relative.len() <= 4_096
                && !relative.chars().any(char::is_control)
        })
        .map(|relative| relative.replace(std::path::MAIN_SEPARATOR, "/"))
        .unwrap_or_else(|| "bootstrap entry".into())
}

fn bounded_import_text(text: &str) -> String {
    const MAX_PUBLIC_IMPORT_DETAIL_BYTES: usize = 4_096;

    if text.len() <= MAX_PUBLIC_IMPORT_DETAIL_BYTES {
        return text.to_owned();
    }
    let mut end = MAX_PUBLIC_IMPORT_DETAIL_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &text[..end])
}

#[cfg(test)]
fn canonical_project_folder(worktree_root: &Path, authored: &str) -> Result<PathBuf, ToolError> {
    validated_project_folder(worktree_root, authored).map_err(import_source_error)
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
                heading: section.heading().as_str().to_owned(),
                body: section.body().as_str().to_owned(),
                kind: section.kind().into(),
                archived: section.archived(),
            })
            .collect(),
        sequence_candidate: None,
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
        ".pisct",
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
        review_report: None,
        publication_preparation: None,
    }
}

#[derive(Debug)]
struct NextInventory {
    inspection: LegalWorkInspection,
    affordance_cursor: u64,
    scope_action: Option<CheckoutAffordanceView>,
    eligible_tasks: Vec<(ActionRecord, CheckoutAffordanceView)>,
    available_cycles: Vec<AvailableCycleView>,
}

struct PreparedCheckout {
    mutation: CheckoutMutation,
    action: ActionRecord,
    assignment: AssignmentSummaryView,
}

impl NextInventory {
    fn result(&self, outcome: CoordinatorNextOutcome) -> CoordinatorNextResult {
        self.result_with_cursor(outcome, self.affordance_cursor)
    }

    fn result_with_cursor(
        &self,
        outcome: CoordinatorNextOutcome,
        affordance_cursor: u64,
    ) -> CoordinatorNextResult {
        CoordinatorNextResult::from_outcome(
            outcome,
            affordance_cursor,
            self.scope_action.clone(),
            self.eligible_tasks
                .iter()
                .map(|(_, affordance)| affordance.clone())
                .collect(),
            self.available_cycles.clone(),
        )
    }

    fn revalidate_selection(
        &self,
        selection: &CheckoutSelectionInput,
        scope: &HierarchyPath,
    ) -> Result<ActionRecord, ToolError> {
        let selected_path = parse_path(&selection.path)?;
        ContextDigest::parse(selection.eligibility_digest.clone()).map_err(invalid)?;
        if selection.affordance_cursor != self.affordance_cursor {
            return Err(stale_affordance(scope));
        }
        let mut candidates = Vec::new();
        if let (Some(action), Some(affordance)) =
            (&self.inspection.scope_action, self.scope_action.as_ref())
        {
            candidates.push((action, affordance));
        }
        candidates.extend(
            self.eligible_tasks
                .iter()
                .map(|(action, affordance)| (action, affordance)),
        );
        let matching_basis = candidates.into_iter().find(|(action, _)| {
            action.target_path == selected_path
                && action.generation == selection.generation
                && RoleInput::from(action.role) == selection.role
                && ActionInput::from(action.action) == selection.action
        });
        let Some((action, affordance)) = matching_basis else {
            return Err(control_failure(
                "action_unavailable",
                "selected action is not a current legal affordance",
                true,
                Some(scope),
                Some(inspect_recovery(scope)),
            ));
        };
        if affordance.eligibility_digest != selection.eligibility_digest
            || affordance.checkout_request.selection != *selection
        {
            return Err(stale_affordance(scope));
        }
        Ok(action.clone())
    }

    fn narrowing_candidate(&self) -> Option<HierarchyPath> {
        self.eligible_tasks
            .first()
            .map(|(action, _)| action.target_path.clone())
            .or_else(|| {
                self.available_cycles
                    .first()
                    .and_then(|cycle| HierarchyPath::parse(&cycle.path).ok())
            })
    }

    fn checkout_result(
        &self,
        scope: &HierarchyPath,
        caller: &CallerWorkspace,
        action: &ActionRecord,
        assignment: AssignmentSummaryView,
        disposition: CheckoutDisposition,
        cursor_advance: u64,
    ) -> Result<(CoordinatorNextResult, CheckoutResultAuthority), ToolError> {
        let affordance_cursor = self
            .affordance_cursor
            .checked_add(cursor_advance)
            .ok_or_else(|| invalid("checkout affordance cursor overflow"))?;
        let mut checked_out = action.clone();
        checked_out.state = StoredAssignmentState::CheckedOut;
        let scope_action = (checked_out.target_path == *scope).then(|| {
            checkout_affordance(
                &checked_out,
                &checked_out.workspace_id,
                scope,
                caller,
                affordance_cursor,
            )
        });
        let eligible_tasks = self
            .eligible_tasks
            .iter()
            .filter(|(candidate, _)| candidate.action_id != action.action_id)
            .map(|(candidate, _)| {
                checkout_affordance(
                    candidate,
                    &candidate.workspace_id,
                    scope,
                    caller,
                    affordance_cursor,
                )
            })
            .collect();
        let prompt_request = prompt_request(&assignment);
        let outcome = match disposition {
            CheckoutDisposition::Existing => CoordinatorNextOutcome::Existing {
                assignment: assignment.clone(),
                prompt_request: prompt_request.clone(),
            },
            CheckoutDisposition::Reserved => CoordinatorNextOutcome::Reserved {
                assignment: assignment.clone(),
                prompt_request: prompt_request.clone(),
            },
            CheckoutDisposition::Resumed => CoordinatorNextOutcome::Resumed {
                assignment: assignment.clone(),
                prompt_request: prompt_request.clone(),
            },
            CheckoutDisposition::Inspected => {
                return Err(invalid("inspection is not a checkout outcome"));
            }
        };
        let result = CoordinatorNextResult::from_outcome(
            outcome,
            affordance_cursor,
            scope_action,
            eligible_tasks,
            self.available_cycles.clone(),
        );
        let authority = CheckoutResultAuthority::new(
            disposition,
            assignment,
            prompt_request,
            affordance_cursor,
        );
        Ok((result, authority))
    }
}

fn checkout_affordance(
    action: &ActionRecord,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
    caller: &CallerWorkspace,
    affordance_cursor: u64,
) -> CheckoutAffordanceView {
    let observation = caller.observation();
    let repository_basis = RepositoryBasisView {
        repository_root: observation.repository_directory().as_str().to_owned(),
        worktree_root: observation.worktree_root().as_str().to_owned(),
        branch: observation.head_reference().to_owned(),
        base_commit: observation.head_commit().as_str().to_owned(),
        base_tree: observation.head_tree().as_str().to_owned(),
        status_digest: observation.status().digest().as_str().to_owned(),
        authorized_write_paths: Vec::new(),
    };
    let eligibility_digest = checkout_eligibility_digest(
        action,
        &CheckoutEligibilityContext {
            actor_workspace: caller.provenance_key(),
            actor_repository: observation.repository_directory(),
            actor_worktree: observation.worktree_root(),
            repository_basis: &repository_basis,
            target_workspace: workspace_id,
            scope,
            affordance_cursor,
        },
    )
    .expect("closed affordance basis serialization cannot fail");
    let selection = CheckoutSelectionInput {
        path: action.target_path.to_string(),
        generation: action.generation,
        role: action.role.into(),
        action: action.action.into(),
        eligibility_digest: eligibility_digest.clone(),
        affordance_cursor,
    };
    CheckoutAffordanceView {
        path: action.target_path.to_string(),
        generation: action.generation,
        role: action.role.into(),
        action: action.action.into(),
        eligibility_digest,
        checkout_request: CheckoutRequestView {
            mode: CheckoutMode::Checkout,
            scope: scope.to_string(),
            selection,
        },
    }
}

fn available_cycle_view(
    cycle: super::lifecycle::sequence_availability::SequenceAvailability,
    expected_workspace_cursor: u64,
) -> AvailableCycleView {
    let predecessor_publications = cycle
        .predecessor_publications
        .into_iter()
        .map(|receipt| PredecessorPublicationInput {
            cycle_path: receipt.cycle_path,
            cycle_generation: receipt.cycle_generation,
            publication_receipt_id: receipt.publication_receipt_id,
            remote: receipt.remote,
            remote_main_commit: receipt.remote_main_commit,
        })
        .collect::<Vec<_>>();
    let authorization = CoordinatorCreateReference {
        session_id: format!("sequence-materialization:{}", cycle.availability_digest),
        project_path: cycle.sequence_path.clone(),
        generation: cycle.sequence_generation,
        context_digest: cycle.sequence_digest.clone(),
    };
    let materialize_request = MaterializeCycleRequestView {
        operation: MaterializeCycleOperation::MaterializeCycle,
        path: cycle.declaration.path.clone(),
        expected_workspace_cursor,
        authorization,
        sequence_path: cycle.sequence_path.clone(),
        sequence_generation: cycle.sequence_generation,
        sequence_digest: cycle.sequence_digest.clone(),
        predecessor_publications: predecessor_publications.clone(),
        availability_digest: cycle.availability_digest.clone(),
    };
    AvailableCycleView {
        path: cycle.declaration.path,
        title: cycle.declaration.title,
        outcome: cycle.declaration.outcome,
        repository: cycle.declaration.repository,
        specification_sections: cycle.declaration.specification_sections,
        entry_conditions: cycle.declaration.entry_conditions,
        exit_evidence: cycle.declaration.exit_evidence,
        handoff: cycle.declaration.handoff,
        sequence_path: cycle.sequence_path,
        sequence_generation: cycle.sequence_generation,
        sequence_digest: cycle.sequence_digest,
        predecessor_publications,
        availability_digest: cycle.availability_digest,
        materialize_request,
    }
}

fn prompt_request(assignment: &AssignmentSummaryView) -> PromptRequestGuard {
    PromptRequestGuard {
        path: assignment.path.clone(),
        generation: assignment.generation,
        context_digest: assignment.context_digest.clone(),
    }
}

fn assignment_state_view(action: &ActionRecord) -> AssignmentStateView {
    AssignmentStateView {
        role: action.role.into(),
        action: action.action.into(),
        stage: action.stage.into(),
        state: action.state.into(),
    }
}

fn boundary_findings(
    report: BoundaryChangesReportInput,
) -> Result<Vec<LifecycleBoundaryFindingInput>, ToolError> {
    report
        .findings
        .into_iter()
        .map(|finding| {
            Ok(LifecycleBoundaryFindingInput {
                task_path: parse_path(&finding.task_path)?,
                task_generation: finding.task_generation,
                severity: match finding.severity {
                    super::role::FindingSeverityInput::Low => ReviewFindingSeverity::Low,
                    super::role::FindingSeverityInput::Medium => ReviewFindingSeverity::Medium,
                    super::role::FindingSeverityInput::High => ReviewFindingSeverity::High,
                    super::role::FindingSeverityInput::Critical => ReviewFindingSeverity::Critical,
                },
                summary: finding.summary,
                detail: finding.detail,
            })
        })
        .collect()
}

async fn review_receipt_id_for_action(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action_id: &str,
) -> Result<String, ToolError> {
    let connection = store.database.connect().map_err(tool_error)?;
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND action_id = ? ORDER BY last_event_sequence DESC LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await
        .map_err(tool_error)?;
    let row = rows
        .next()
        .await
        .map_err(tool_error)?
        .ok_or_else(|| invalid("boundary review decision has no durable receipt"))?;
    let receipt_id = row.get::<String>(0).map_err(tool_error)?;
    if rows.next().await.map_err(tool_error)?.is_some() {
        return Err(invalid(
            "boundary review action has multiple durable receipts",
        ));
    }
    Ok(receipt_id)
}

async fn boundary_review_receipt(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    receipt_id: &str,
    invalidated_ids: &[String],
    reseeded_ids: &[String],
) -> Result<ReviewReceiptView, ToolError> {
    let connection = store.database.connect().map_err(tool_error)?;
    let state = review_graph_storage::reduced_state(&connection)
        .await
        .map_err(tool_error)?;
    let fact = state
        .receipts
        .values()
        .find(|receipt| {
            receipt.workspace_id == workspace_id.to_string()
                && receipt.fact.receipt_id == receipt_id
        })
        .ok_or_else(|| invalid("boundary review receipt is missing"))?;
    let invalidated = submission_action_rows(
        store,
        workspace_id,
        invalidated_ids,
        Some(&fact.fact.action_id),
    )
    .await?;
    let reseeded = reseeded_action_rows(store, workspace_id, reseeded_ids).await?;
    Ok(ReviewReceiptView {
        kind: ReviewReceiptKind::Boundary,
        disposition: match fact.fact.disposition {
            ReviewDisposition::Accepted => ReviewReceiptDisposition::Clean,
            ReviewDisposition::ChangesRequested => ReviewReceiptDisposition::ChangesRequested,
        },
        frozen_basis_digest: fact.fact.basis.basis_digest.clone(),
        evidence_id: fact.fact.evidence_id.clone(),
        finding_ids: fact.fact.finding_ids.clone(),
        finding_targets: fact
            .fact
            .findings
            .iter()
            .map(|finding| format!("{}/g{}", finding.task_path, finding.task_generation))
            .collect(),
        invalidated,
        reseeded,
    })
}

async fn planning_review_receipt(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    report: &super::role::PlanningReviewReceiptView,
    frozen: &FrozenAssignmentContext,
) -> Result<ReviewReceiptView, ToolError> {
    let connection = store.database.connect().map_err(tool_error)?;
    let mut finding_targets = Vec::with_capacity(report.finding_ids.len());
    for finding_id in &report.finding_ids {
        let mut rows = connection
            .sql_query(
                "SELECT revision.revision_path, finding.section_id
                 FROM coordination_findings finding
                 JOIN coordination_document_revisions revision
                   ON revision.workspace_id = finding.workspace_id
                  AND revision.revision_id = finding.revision_id
                 WHERE finding.workspace_id = ? AND finding.finding_id = ?
                   AND finding.finding_kind = 'planning'
                 LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(finding_id.clone()),
                ],
            )
            .await
            .map_err(tool_error)?;
        let row = rows
            .next()
            .await
            .map_err(tool_error)?
            .ok_or_else(|| invalid("planning review finding target is missing"))?;
        let revision_path = row.get::<String>(0).map_err(tool_error)?;
        let section_id = row
            .get::<Option<String>>(1)
            .map_err(tool_error)?
            .ok_or_else(|| invalid("planning review finding section is missing"))?;
        if rows.next().await.map_err(tool_error)?.is_some() {
            return Err(invalid("planning review finding target is ambiguous"));
        }
        finding_targets.push(format!("{revision_path}#{section_id}"));
    }
    Ok(ReviewReceiptView {
        kind: ReviewReceiptKind::Planning,
        disposition: match report.disposition {
            super::role::PlanningReviewDispositionInput::Clean => ReviewReceiptDisposition::Clean,
            super::role::PlanningReviewDispositionInput::ChangesRequested => {
                ReviewReceiptDisposition::ChangesRequested
            }
        },
        frozen_basis_digest: frozen.snapshot_digest.as_str().to_owned(),
        evidence_id: report.evidence_id.clone(),
        finding_ids: report.finding_ids.clone(),
        finding_targets,
        invalidated: Vec::new(),
        reseeded: Vec::new(),
    })
}

async fn submission_action_rows(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action_ids: &[String],
    active_action_id: Option<&str>,
) -> Result<Vec<InvalidatedReviewView>, ToolError> {
    let connection = store.database.connect().map_err(tool_error)?;
    let mut rows_out = Vec::with_capacity(action_ids.len());
    for action_id in action_ids {
        let mut rows = connection
            .sql_query(
                "SELECT target_path, generation, state FROM coordination_action_projection
                 WHERE workspace_id = ? AND action_id = ? LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(action_id.clone()),
                ],
            )
            .await
            .map_err(tool_error)?;
        let row = rows
            .next()
            .await
            .map_err(tool_error)?
            .ok_or_else(|| invalid("invalidated action receipt row is missing"))?;
        let state = if active_action_id == Some(action_id.as_str()) {
            AssignmentStateInput::CheckedOut
        } else {
            assignment_state_token(&row.get::<String>(2).map_err(tool_error)?)?
        };
        rows_out.push(InvalidatedReviewView {
            path: row.get::<String>(0).map_err(tool_error)?,
            action_generation: u64::try_from(row.get::<i64>(1).map_err(tool_error)?)
                .map_err(|_| invalid("invalidated action generation is corrupt"))?,
            action_id: action_id.clone(),
            receipt_id: review_receipt_for_action(&connection, workspace_id, action_id).await?,
            prior_state: state,
        });
    }
    rows_out.sort_by(|left, right| {
        HierarchyPath::parse(&left.path)
            .expect("stored action path was validated")
            .cmp(&HierarchyPath::parse(&right.path).expect("stored action path was validated"))
            .then_with(|| left.action_generation.cmp(&right.action_generation))
            .then_with(|| left.action_id.cmp(&right.action_id))
    });
    Ok(rows_out)
}

async fn review_receipt_for_action(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    action_id: &str,
) -> Result<Option<String>, ToolError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND action_id = ? ORDER BY last_event_sequence DESC LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await
        .map_err(tool_error)?;
    let receipt = rows
        .next()
        .await
        .map_err(tool_error)?
        .map(|row| row.get::<String>(0))
        .transpose()
        .map_err(tool_error)?;
    if rows.next().await.map_err(tool_error)?.is_some() {
        return Err(invalid("action has multiple review receipts"));
    }
    Ok(receipt)
}

async fn reseeded_action_rows(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    action_ids: &[String],
) -> Result<Vec<ReseededActionView>, ToolError> {
    let connection = store.database.connect().map_err(tool_error)?;
    let mut output = Vec::with_capacity(action_ids.len());
    for action_id in action_ids {
        let mut rows = connection
            .sql_query(
                "SELECT target_path, generation FROM coordination_action_projection
                 WHERE workspace_id = ? AND action_id = ? AND state = 'pending' LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(action_id.clone()),
                ],
            )
            .await
            .map_err(tool_error)?;
        let row = rows
            .next()
            .await
            .map_err(tool_error)?
            .ok_or_else(|| invalid("reseeded pending action receipt row is missing"))?;
        let path = row.get::<String>(0).map_err(tool_error)?;
        let generation = u64::try_from(row.get::<i64>(1).map_err(tool_error)?)
            .map_err(|_| invalid("reseeded action generation is corrupt"))?;
        let mut prerequisites = connection
            .sql_query(
                "SELECT prerequisite_receipt_id
                 FROM coordination_action_prerequisite_projection
                 WHERE workspace_id = ? AND action_path = ? AND action_generation = ?
                   AND action_id = ? ORDER BY prerequisite_path",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.clone()),
                    Value::Integer(i64::try_from(generation).map_err(|_| invalid("generation"))?),
                    Value::Text(action_id.clone()),
                ],
            )
            .await
            .map_err(tool_error)?;
        let mut waits_for = Vec::new();
        while let Some(row) = prerequisites.next().await.map_err(tool_error)? {
            waits_for.push(row.get::<String>(0).map_err(tool_error)?);
        }
        output.push(ReseededActionView {
            path,
            action_generation: generation,
            action_id: action_id.clone(),
            state: PendingState::Pending,
            waits_for,
        });
    }
    output.sort_by(|left, right| {
        HierarchyPath::parse(&left.path)
            .expect("stored action path was validated")
            .cmp(&HierarchyPath::parse(&right.path).expect("stored action path was validated"))
            .then_with(|| left.action_generation.cmp(&right.action_generation))
            .then_with(|| left.action_id.cmp(&right.action_id))
    });
    Ok(output)
}

fn assignment_state_token(value: &str) -> Result<AssignmentStateInput, ToolError> {
    match value {
        "pending" => Ok(AssignmentStateInput::Pending),
        "checked_out" => Ok(AssignmentStateInput::CheckedOut),
        "blocked" => Ok(AssignmentStateInput::Blocked),
        "completed" => Ok(AssignmentStateInput::Completed),
        "accepted" => Ok(AssignmentStateInput::Accepted),
        "returned" => Ok(AssignmentStateInput::Returned),
        _ => Err(invalid("stored assignment state is corrupt")),
    }
}

fn assignment_excerpt(objective: &str) -> String {
    let normalized = objective.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.len() <= MAX_ASSIGNMENT_EXCERPT_BYTES {
        return normalized;
    }
    let mut end = MAX_ASSIGNMENT_EXCERPT_BYTES - 3;
    while !normalized.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &normalized[..end])
}

fn preflight_next_result(
    result: &CoordinatorNextResult,
    scope: &HierarchyPath,
    narrowing_candidate: Option<&HierarchyPath>,
) -> Result<(), ToolError> {
    let bytes = serde_json::to_vec(result).map_err(tool_error)?;
    if bytes.len() > MAX_PUBLIC_PAYLOAD_BYTES {
        return Err(next_response_too_large(
            scope,
            narrowing_candidate,
            "complete coordinator_next result exceeds one MiB",
        ));
    }
    Ok(())
}

fn preflight_control_request<T: Serialize>(
    request: &T,
    path: Option<&HierarchyPath>,
) -> Result<(), ToolError> {
    let bytes = serde_json::to_vec(request).map_err(tool_error)?;
    if bytes.len() > MAX_PUBLIC_PAYLOAD_BYTES {
        return Err(control_failure(
            "request_too_large",
            "complete normalized control request exceeds one MiB",
            false,
            path,
            None,
        ));
    }
    Ok(())
}

fn preflight_control_result<T: Serialize>(
    result: &T,
    path: &HierarchyPath,
) -> Result<(), ToolError> {
    preflight_control_result_with_limit(result, path, MAX_PUBLIC_PAYLOAD_BYTES)
}

fn preflight_control_result_with_limit<T: Serialize>(
    result: &T,
    path: &HierarchyPath,
    max_response_bytes: usize,
) -> Result<(), ToolError> {
    let bytes = serde_json::to_vec(result).map_err(tool_error)?;
    if bytes.len() > max_response_bytes {
        return Err(control_failure(
            "response_too_large",
            "complete structured control result exceeds one MiB",
            false,
            Some(path),
            None,
        ));
    }
    Ok(())
}

fn narrower_scope(scope: &HierarchyPath, candidate: Option<&HierarchyPath>) -> HierarchyPath {
    let Some(candidate) = candidate else {
        return scope.clone();
    };
    let mut narrowed = candidate.clone();
    while let Some(parent) = narrowed.parent() {
        if parent == *scope {
            return narrowed;
        }
        if !parent.is_descendant_of(scope) {
            break;
        }
        narrowed = parent;
    }
    candidate.clone()
}

fn inspect_recovery(scope: &HierarchyPath) -> serde_json::Value {
    json!({"mode": "inspect", "scope": scope.to_string()})
}

fn next_response_too_large(
    scope: &HierarchyPath,
    candidate: Option<&HierarchyPath>,
    message: impl ToString,
) -> ToolError {
    let narrowed = narrower_scope(scope, candidate);
    control_failure(
        "response_too_large",
        message,
        false,
        Some(scope),
        Some(inspect_recovery(&narrowed)),
    )
}

fn stale_affordance(scope: &HierarchyPath) -> ToolError {
    control_failure(
        "stale_generation",
        "checkout affordance no longer matches the current workspace, scope, action, or readiness basis",
        true,
        Some(scope),
        Some(inspect_recovery(scope)),
    )
}

fn current_assignment_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        error @ (LifecycleError::NoCurrentAssignment(_) | LifecycleError::WrongRole { .. }) => {
            control_failure(
                "action_unavailable",
                error,
                true,
                Some(path),
                Some(inspect_recovery(path)),
            )
        }
        error => tool_error(error),
    }
}

fn control_failure(
    code: &'static str,
    message: impl ToString,
    retryable: bool,
    path: Option<&HierarchyPath>,
    recovery: Option<serde_json::Value>,
) -> ToolError {
    ToolError::Control(Box::new(ControlToolFailure {
        code,
        message: message.to_string(),
        retryable,
        path: path.map(ToString::to_string),
        recovery,
    }))
}

pub(super) fn request_cancelled_error(
    error: super::request_workspace::RequestCancelled,
    path: &HierarchyPath,
) -> ToolError {
    control_failure("request_cancelled", error, true, Some(path), None)
}

fn direct_reopen_invalid_input(error: impl ToString) -> ToolError {
    control_failure("invalid_input", error, false, None, None)
}

fn direct_reopen_error(error: LifecycleError, path: Option<&HierarchyPath>) -> ToolError {
    match error {
        LifecycleError::Reopen(error) => {
            use super::role::direct_reopen_contract::ReopenFailureCode;

            let (code, retryable, recovery) = match error.failure_code() {
                ReopenFailureCode::InvalidInput => ("invalid_input", false, None),
                ReopenFailureCode::CoordinationRejected => ("coordination_rejected", false, None),
                ReopenFailureCode::StaleGeneration => {
                    ("stale_generation", true, path.map(inspect_recovery))
                }
                ReopenFailureCode::ReopenUnavailable => {
                    ("reopen_unavailable", true, path.map(inspect_recovery))
                }
                ReopenFailureCode::RequestTooLarge => ("request_too_large", false, None),
                ReopenFailureCode::ResponseTooLarge => ("response_too_large", false, None),
                ReopenFailureCode::BackendError => ("backend_error", true, None),
                ReopenFailureCode::CorruptLedger => ("corrupt_ledger", false, None),
            };
            control_failure(code, error, retryable, path, recovery)
        }
        LifecycleError::Store(error) => create_store_error(error, path, None, None),
        error @ LifecycleError::Backend(_) => {
            control_failure("backend_error", error, true, path, None)
        }
        error @ (LifecycleError::Corrupt(_)
        | LifecycleError::Serialize(_)
        | LifecycleError::Model(_)
        | LifecycleError::ReplayConflict) => {
            control_failure("corrupt_ledger", error, false, path, None)
        }
        error => control_failure(
            "reopen_unavailable",
            error,
            true,
            path,
            path.map(inspect_recovery),
        ),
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
        requested_cursor: None,
        current_cursor: None,
        recovery: None,
        actor_workspace,
        target_workspace,
    }))
}

fn stale_sequence_cursor_failure(
    requested_cursor: u64,
    current_cursor: u64,
    path: &HierarchyPath,
    owning_sequence: &HierarchyPath,
    actor_workspace: Option<WorkspaceProvenanceKey>,
    target_workspace: Option<WorkspaceProvenanceKey>,
) -> ToolError {
    ToolError::Authority(Box::new(AuthorityToolFailure {
        failure: ToolFailure {
            code: "stale_generation",
            message: format!(
                "sequence allocation cursor is stale: requested {requested_cursor}, current {current_cursor}"
            ),
            retryable: true,
            path: Some(path.to_string()),
            expected_generation: None,
            observed_generation: None,
        },
        requested_cursor: Some(requested_cursor),
        current_cursor: Some(current_cursor),
        recovery: Some(inspect_recovery(owning_sequence)),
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
        error @ LifecycleError::MaterializationRequestTooLarge { .. } => create_failure(
            "request_too_large",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
        error @ LifecycleError::MaterializationResponseTooLarge { .. } => create_failure(
            "response_too_large",
            error,
            false,
            path,
            None,
            None,
            (actor_workspace, target_workspace),
        ),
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

fn materialize_cycle_error(
    error: LifecycleError,
    path: &HierarchyPath,
    owning_sequence: &HierarchyPath,
    actor_workspace: Option<WorkspaceProvenanceKey>,
    target_workspace: Option<WorkspaceProvenanceKey>,
) -> ToolError {
    match error {
        LifecycleError::StaleSequenceCursor { expected, observed } => {
            stale_sequence_cursor_failure(
                expected,
                observed,
                path,
                owning_sequence,
                actor_workspace,
                target_workspace,
            )
        }
        error => create_lifecycle_error(error, Some(path), actor_workspace, target_workspace),
    }
}

fn issue_failure(
    code: &'static str,
    message: impl ToString,
    retryable: bool,
    mutation_guard: Option<IssueFailureGuard>,
    recovery: Option<serde_json::Value>,
) -> ToolError {
    ToolError::Issue(Box::new(IssueToolFailure {
        code,
        message: message.to_string(),
        retryable,
        mutation_guard,
        recovery,
    }))
}

fn issue_invalid(error: impl ToString) -> ToolError {
    issue_failure("invalid_input", error, false, None, None)
}

fn issue_caller_workspace_error(error: CallerWorkspaceError) -> ToolError {
    let class = error.failure_class();
    issue_failure(class.code(), error, class.retryable(), None, None)
}

fn issue_not_found() -> ToolError {
    issue_failure(
        "not_found",
        "issue does not exist in the authorized workspace",
        false,
        None,
        None,
    )
}

fn issue_authorization_denied() -> ToolError {
    issue_failure(
        "authorization_denied",
        "issue operation is not authorized for the request workspace",
        false,
        None,
        None,
    )
}

fn issue_corrupt(error: impl ToString) -> ToolError {
    issue_failure("corrupt_ledger", error, false, None, None)
}

fn issue_authority_error(error: ToolError) -> ToolError {
    let failure = error.into_failure();
    match failure.code {
        "backend_error" | "corrupt_ledger" | "stale_workspace" => {
            issue_failure(failure.code, failure.message, failure.retryable, None, None)
        }
        _ => issue_authorization_denied(),
    }
}

fn issue_scope_authority_error(error: ToolError) -> ToolError {
    let failure = error.into_failure();
    match failure.code {
        "backend_error" | "corrupt_ledger" => {
            issue_failure(failure.code, failure.message, failure.retryable, None, None)
        }
        _ => issue_not_found(),
    }
}

fn require_same_issue_runtime(
    selected: Option<&super::lifecycle::WorkspaceRuntime>,
    candidate: &super::lifecycle::WorkspaceRuntime,
) -> Result<(), ToolError> {
    if selected.is_some_and(|selected| {
        selected.workspace_id() != candidate.workspace_id()
            || selected.incarnation_id() != candidate.incarnation_id()
    }) {
        return Err(issue_not_found());
    }
    Ok(())
}

fn issue_mutation_error(error: LifecycleError) -> ToolError {
    issue_lifecycle_error(error)
}

fn issue_read_error(error: IssueReadError) -> ToolError {
    match error {
        IssueReadError::Lifecycle(error) => issue_lifecycle_error(error),
        IssueReadError::NotFound => issue_not_found(),
        IssueReadError::Stale { recovery } => match serde_json::to_value(recovery) {
            Ok(recovery) => issue_failure(
                "stale_generation",
                "issue activity continuation is stale",
                true,
                None,
                Some(recovery),
            ),
            Err(error) => issue_corrupt(error),
        },
    }
}

fn issue_search_error(error: IssueSearchError) -> ToolError {
    match error {
        IssueSearchError::Lifecycle(error) => issue_lifecycle_error(error),
        error @ IssueSearchError::Output(
            super::concise_output::ConciseOutputError::ResponseTooLarge,
        ) => issue_failure("response_too_large", error, false, None, None),
        IssueSearchError::Output(error) => issue_corrupt(error),
        IssueSearchError::Stale { fresh_recovery } => issue_failure(
            "stale_generation",
            "issue search continuation is stale",
            true,
            None,
            Some(serde_json::Value::String(fresh_recovery)),
        ),
    }
}

fn issue_lifecycle_error(error: LifecycleError) -> ToolError {
    match error {
        LifecycleError::StaleIssueCursor { expected, .. } => issue_failure(
            "stale_generation",
            "issue cursor is stale",
            true,
            Some(IssueFailureGuard {
                expected_issue_cursor: expected,
                expected_revision: None,
            }),
            None,
        ),
        LifecycleError::StaleIssueRevision {
            issue_cursor,
            expected,
            ..
        } => issue_failure(
            "stale_generation",
            "issue revision is stale",
            true,
            Some(IssueFailureGuard {
                expected_issue_cursor: issue_cursor,
                expected_revision: Some(expected),
            }),
            None,
        ),
        error @ LifecycleError::IssueRequestTooLarge { .. } => {
            issue_failure("request_too_large", error, false, None, None)
        }
        error @ LifecycleError::IssueResponseTooLarge { .. } => {
            issue_failure("response_too_large", error, false, None, None)
        }
        LifecycleError::UnknownIssue(_) | LifecycleError::UnknownScope(_) => issue_not_found(),
        LifecycleError::AuthorizationDenied(_) => issue_authorization_denied(),
        error @ LifecycleError::Issue(
            IssueModelError::InvalidTransition { .. } | IssueModelError::NoOpEdit,
        ) => issue_failure("coordination_rejected", error, false, None, None),
        error @ LifecycleError::Issue(IssueModelError::CursorExhausted) => {
            issue_failure("cursor_exhausted", error, false, None, None)
        }
        error @ (LifecycleError::IssueReferenceBackend(_)
        | LifecycleError::Backend(_)
        | LifecycleError::Git(_)
        | LifecycleError::Prompt(_)) => issue_failure("backend_error", error, true, None, None),
        LifecycleError::Store(error) => {
            issue_authority_error(create_store_error(error, None, None, None))
        }
        error @ (LifecycleError::Corrupt(_)
        | LifecycleError::Serialize(_)
        | LifecycleError::Model(_)
        | LifecycleError::ReplayConflict) => issue_corrupt(error),
        error @ LifecycleError::Issue(_) => issue_invalid(error),
        error => issue_failure("coordination_rejected", error, false, None, None),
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

fn generation_preview_response(preview: &GenerationPreview) -> Result<CallToolResult, ToolError> {
    let output = generation_preview_text(preview).map_err(|error| match error {
        super::concise_output::ConciseOutputError::ResponseTooLarge => response_too_large(error),
        error => tool_error(error),
    })?;
    Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
}

fn validate_generation_apply_basis(basis: &GenerationApplyBasis) -> Result<(), ToolError> {
    for digest in [
        &basis.snapshot_digest,
        &basis.candidate_digest,
        &basis.drift_digest,
    ] {
        ContentDigest::parse(digest.clone()).map_err(invalid)?;
    }
    if let Some(unexpected) = basis
        .drift
        .iter()
        .find(|fact| fact.kind == super::role::GenerationDriftKind::Unexpected)
    {
        return Err(ToolError::Domain(ToolFailure {
            code: "coordination_rejected",
            message: format!(
                "generated plans refuse unexpected path '{}'",
                unexpected.path
            ),
            retryable: false,
            path: None,
            expected_generation: None,
            observed_generation: None,
        }));
    }
    Ok(())
}

pub(super) fn preflight_generation_receipt(
    path: &str,
    basis: &GenerationApplyBasis,
) -> Result<serde_json::Value, ToolError> {
    let receipt = GenerationResult {
        path: path.to_owned(),
        mode: GenerationMode::Apply,
        snapshot_digest: basis.snapshot_digest.clone(),
        candidate_digest: basis.candidate_digest.clone(),
        clean: basis.drift.is_empty(),
        drift: basis.drift.clone(),
        resulting_commit: "0".repeat(64),
    };
    let value = serde_json::to_value(receipt).map_err(tool_error)?;
    let bytes = serde_json::to_vec(&value).map_err(tool_error)?;
    if bytes.len() > super::concise_output::MAX_CONCISE_RESPONSE_BYTES {
        return Err(response_too_large("generation receipt exceeds one MiB"));
    }
    Ok(value)
}

fn response_too_large(error: impl ToString) -> ToolError {
    ToolError::Domain(ToolFailure {
        code: "response_too_large",
        message: error.to_string(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn generation_git_error(error: GitOperationError) -> ToolError {
    match error {
        error @ GitOperationError::StaleGenerationBasis => ToolError::Domain(ToolFailure {
            code: "stale_generation",
            message: error.to_string(),
            retryable: true,
            path: None,
            expected_generation: None,
            observed_generation: None,
        }),
        error @ GitOperationError::UnexpectedGeneratedDrift(_) => ToolError::Domain(ToolFailure {
            code: "coordination_rejected",
            message: error.to_string(),
            retryable: false,
            path: None,
            expected_generation: None,
            observed_generation: None,
        }),
        error => tool_error(error),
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

fn stale_verification_authority(path: &HierarchyPath) -> ToolError {
    control_failure(
        "stale_generation",
        "verification authority or repository state changed while configured checks were running",
        true,
        Some(path),
        Some(inspect_recovery(path)),
    )
}

fn coordinator_verification_error(error: VerificationError, path: &HierarchyPath) -> ToolError {
    match error {
        VerificationError::Cancelled
        | VerificationError::Lifecycle(LifecycleError::RequestCancelled) => {
            request_cancelled_error(super::request_workspace::RequestCancelled, path)
        }
        error @ VerificationError::CancelledCleanupIncomplete => {
            control_failure("process_cleanup_incomplete", error, false, Some(path), None)
        }
        VerificationError::Lifecycle(LifecycleError::StaleContext)
        | VerificationError::StalePolicy => stale_verification_authority(path),
        error => assignment_validation_error(error, path),
    }
}

fn coordinator_verification_persistence_error(
    error: LifecycleError,
    path: &HierarchyPath,
) -> ToolError {
    match error {
        LifecycleError::RequestCancelled => {
            request_cancelled_error(super::request_workspace::RequestCancelled, path)
        }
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
        requested_cursor: None,
        current_cursor: None,
        recovery: None,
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

fn planning_review_submission_error(error: LifecycleError) -> ToolError {
    match error {
        LifecycleError::InvalidPlanningReview(reason) => invalid(reason),
        error @ LifecycleError::StaleGeneration { expected, observed } => create_failure(
            "stale_generation",
            error,
            true,
            None,
            Some(expected),
            Some(observed),
            (None, None),
        ),
        error => lifecycle_error(error),
    }
}

fn planning_prompt_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        LifecycleError::PlanningCandidateActive(_) | LifecycleError::ReplanningUnavailable(_) => {
            control_failure(
                "action_unavailable",
                error,
                true,
                Some(path),
                Some(inspect_recovery(path)),
            )
        }
        LifecycleError::NotStarted(_) | LifecycleError::UnknownScope(_) => {
            control_failure("action_unavailable", error, false, Some(path), None)
        }
        error => authority_error(error, Some(path.to_string()), None, None),
    }
}

fn submission_transition_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        LifecycleError::SubmissionResponseTooLarge { .. } => {
            control_failure("response_too_large", error, false, Some(path), None)
        }
        error @ LifecycleError::StaleGeneration { expected, observed } => create_failure(
            "stale_generation",
            error,
            true,
            Some(path),
            Some(expected),
            Some(observed),
            (None, None),
        ),
        error => planning_review_submission_error(error),
    }
}

pub(super) fn status_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        LifecycleError::InvalidReviewPage(reason) => create_failure(
            "invalid_input",
            reason,
            false,
            Some(path),
            None,
            None,
            (None, None),
        ),
        LifecycleError::StaleReviewCursor { expected, observed } => create_failure(
            "stale_review_cursor",
            format!("review cursor is stale: expected {expected}, observed {observed}"),
            true,
            Some(path),
            Some(expected),
            Some(observed),
            (None, None),
        ),
        error => lifecycle_error(error),
    }
}

pub(super) fn dependency_edit_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        LifecycleError::RequestCancelled => {
            request_cancelled_error(super::request_workspace::RequestCancelled, path)
        }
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

pub(super) fn planning_document_edit_error(
    error: LifecycleError,
    path: &HierarchyPath,
) -> ToolError {
    match error {
        LifecycleError::RequestCancelled => {
            request_cancelled_error(super::request_workspace::RequestCancelled, path)
        }
        LifecycleError::Store(error) => command_error(error),
        error => dependency_edit_error(error, path),
    }
}

pub(super) fn sequence_edit_error(error: LifecycleError, path: &HierarchyPath) -> ToolError {
    match error {
        LifecycleError::Sequence(error) => create_failure(
            match error {
                super::sequence::SequenceModelError::RequestTooLarge { .. } => "request_too_large",
                super::sequence::SequenceModelError::ResponseTooLarge { .. } => {
                    "response_too_large"
                }
                _ => "invalid_input",
            },
            error,
            false,
            Some(path),
            None,
            None,
            (None, None),
        ),
        LifecycleError::InvalidDependencyEdit(reason) => create_failure(
            "invalid_input",
            reason,
            false,
            Some(path),
            None,
            None,
            (None, None),
        ),
        LifecycleError::StaleGeneration { expected, observed } => create_failure(
            "stale_generation",
            format!("sequence generation is stale: requested {observed}, current {expected}"),
            true,
            Some(path),
            Some(observed),
            Some(expected),
            (None, None),
        ),
        LifecycleError::StaleSequenceCursor { expected, observed } => {
            stale_sequence_cursor_failure(expected, observed, path, path, None, None)
        }
        error => dependency_edit_error(error, path),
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

fn import_source_error(error: ImportSourceFailure) -> ToolError {
    ToolError::Domain(ToolFailure {
        code: error.code(),
        message: error.public_message(),
        retryable: error.retryable(),
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
}

fn import_runtime_error(_: tokio::task::JoinError) -> ToolError {
    backend_tool_error("bootstrap import reader did not complete")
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

#[cfg(test)]
fn import_io_error(error: std::io::Error) -> ToolError {
    import_source_error(classify_import_io(error, "bootstrap input".into()))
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

#[cfg(test)]
#[path = "mcp_tests/mod.rs"]
pub(crate) mod tests;
