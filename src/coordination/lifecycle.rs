use super::transaction_boundary::StoreSql as _;

mod planning_review_administration;
mod planning_review_orchestration;
mod reducer;
pub(in crate::coordination) mod sequence;
#[expect(
    dead_code,
    reason = "the private readiness contract intentionally precedes its C05 selection consumer"
)]
pub(in crate::coordination) mod sequence_availability;
pub(in crate::coordination) mod sequence_materialization;

#[cfg(test)]
pub(super) use planning_review_orchestration::planning_review_retry_key;
#[cfg(test)]
pub(super) use reducer::planning_review::{
    PlanningReviewReducerCheckpoint, with_checkpoint as with_planning_review_checkpoint,
};

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    path::Path,
};

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use turso::{Connection, Error as TursoError, Value};
use uuid::Uuid;

#[cfg(test)]
use turso::Database;

#[cfg(test)]
use tokio::sync::Notify;

use super::sha256;

use super::{
    check_policy::{CheckDisposition, load_accepted_policy},
    control_contracts::NormalizedCheckoutRequest,
    direct_reopen_storage::DirectReopenReceiptLookup,
    document::NormalizedPublishSnapshot,
    domain::{
        ActionKind, AssignmentId, CanonicalRepositoryRoot, ContentDigest, ContextDigest,
        CoordinationRole, CoordinatorCreateAuthorization, DocumentId, DocumentRevisionId, EntityId,
        EventId, FrozenCoordinatorAuthority, FrozenWorkspaceAuthority, GitObjectId, LifecycleStage,
        NormalizedCommand, PlanningSnapshotId, RepositoryId, WorkspaceAllocationCursor,
        WorkspaceDisplayLabel, WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey,
    },
    git_adapter::{RepositoryObservation, inspect_worktree},
    git_span::AssignmentGitBasis,
    git_store::{
        GitCheckoutRequest, GitStoreError, ReservationRelease,
        authoritative_assignment_repository_basis, git_reservation_is_active_in_transaction,
        persist_preflighted_checkout_in_transaction, release_git_reservation_in_transaction,
    },
    issue_mutation::{IssueCreateBatchEvent, IssueUpdateBatchEvent},
    issues::{IssueId, IssueModelError},
    path::{EntityKind, HierarchyPath},
    planning_store::load_revision_by_id,
    prompt::{PromptError, planning_context_digest_with_connection},
    reopen_contracts::{
        InvalidatedReview, NormalizedReopenCommand, OpenedReconciliation, ReopenModelError,
        ReseededAction, SelectiveReopenClosure, StoredReopenReceipt,
    },
    request_workspace::{RequestCancellation, RequestCancelled},
    review_graph::{
        ActionPrerequisitesFact, BoundaryReviewBasis, BoundaryReviewFindingFact,
        ReviewDecisionFact, ReviewDisposition, ReviewFindingSeverity, ReviewGraphFact,
        ReviewGraphMutation, ReviewInvalidationFact, ReviewPrerequisite,
        validate_finding_targets_against_frozen_basis,
    },
    review_graph_storage,
    review_status::{ReviewStatusError, read_review_status_in_transaction},
    role::{
        ActionInput, ActionStatusView, AssignmentStateInput, AssignmentView,
        ConcernScopeStatusView, DependencyEdgeView, GitOperationKindInput, GitOperationStateInput,
        GitOperationStatusView, LifecycleStageInput, PersistedGateView, PlanningReadbackView,
        PlanningReopenAuthorityView, PlanningSessionStateInput, PlanningSessionView,
        PlanningStatusView, PublicationAttestationStateInput, RecoveryStateInput,
        RepositoryBasisView, ReservationStatusView, ReviewPageInput, RoleInput, ScopedStatusView,
        SnapshotBasisView, StatusView, SubmissionOutcome, WorkspaceStatusView,
        control_contract::{
            AssignmentStateView, AssignmentSummaryView, CheckoutDisposition,
            CheckoutResultAuthority, CoordinatorNextResult, InvalidatedReviewView,
            MAX_ASSIGNMENT_EXCERPT_BYTES, PendingState, PlanningSessionSubmitOutcome,
            ReseededActionView, ReviewReceiptDisposition, ReviewReceiptKind, ReviewReceiptView,
            SubmissionDisposition, SubmissionReceipt, SubmittedOperation,
        },
        direct_reopen_contract::{CoordinatorReopenRequest, CoordinatorReopenResult},
    },
    store::{
        CommandResult, CoordinationStore, CoordinationStoreError, execute_in_transaction,
        published_snapshot_for_result,
    },
    transaction_boundary::{
        MutationClassification, MutationProcedure, MutationTransaction, begin_deferred_read,
    },
    workflow::{
        ActionDefinition, Activation, DependencySelector, EnginePrimitive, ReviewKind,
        StageDefinition, TargetSelector, TransitionTrigger, WorkflowDefinition, WorkflowStage,
        WorkflowTransitionDestination, WorkflowTransitionPredicate, WorkflowTransitionSource,
        active_workflow,
    },
};

const OBSERVABILITY_ACTION_LIMIT: usize = 256;
const OBSERVABILITY_ACTION_PROBE_LIMIT: i64 = 257;
const OBSERVABILITY_DEPENDENCY_LIMIT: usize = 1_024;
const OBSERVABILITY_DEPENDENCY_PROBE_LIMIT: i64 = 1_025;
const OBSERVABILITY_PROJECT_LIMIT: usize = 99;
const OBSERVABILITY_PROJECT_PROBE_LIMIT: i64 = 100;

const fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug)]
pub(super) enum LifecycleError {
    Backend(TursoError),
    Store(CoordinationStoreError),
    Git(GitStoreError),
    GitOperation(Box<super::git_operation::GitOperationError>),
    Publication(Box<super::git_publication::PublicationError>),
    Prompt(PromptError),
    Serialize(serde_json::Error),
    Model(super::domain::ModelError),
    UnknownScope(HierarchyPath),
    NoCurrentAssignment(HierarchyPath),
    NotStarted(HierarchyPath),
    NoEligibleAction(HierarchyPath),
    CheckoutAffordanceChanged {
        expected_cursor: u64,
        current_cursor: u64,
    },
    AmbiguousAssignment(HierarchyPath),
    AmbiguousRoleAssignment {
        path: HierarchyPath,
        role: CoordinationRole,
    },
    WrongRole {
        expected: CoordinationRole,
        observed: CoordinationRole,
    },
    StaleGeneration {
        expected: u64,
        observed: u64,
    },
    StaleContext,
    InvalidTransition {
        from: AssignmentStateInput,
        to: SubmissionOutcome,
    },
    InvalidLifecycleTransition {
        from: LifecycleStage,
        to: LifecycleStage,
    },
    ReplanningUnavailable(LifecycleStage),
    PlanningCandidateActive(HierarchyPath),
    InvalidDependencyEdit(String),
    RequestCancelled,
    Sequence(super::sequence::SequenceModelError),
    StaleSequenceCursor {
        expected: u64,
        observed: u64,
    },
    InvalidPlanningReview(String),
    InvalidReviewDecision(String),
    InvalidReviewPage(String),
    StaleReviewCursor {
        expected: u64,
        observed: u64,
    },
    UnknownFinding(String),
    IncompleteVerificationGate,
    AuthorizationDenied(String),
    ExecutionWorkspaceUnavailable(WorkspaceProvenanceKey),
    ExecutionWorkspaceChanged {
        requested: WorkspaceProvenanceKey,
        active: bool,
    },
    ExecutionWorkspaceStale(WorkspaceProvenanceKey),
    StaleIssueCursor {
        expected: u64,
        observed: u64,
    },
    StaleIssueRevision {
        issue_cursor: u64,
        expected: u64,
        observed: u64,
    },
    IssueRequestTooLarge {
        maximum: usize,
        observed: usize,
    },
    IssueResponseTooLarge {
        maximum: usize,
        observed: usize,
    },
    MaterializationRequestTooLarge {
        maximum: usize,
        observed: usize,
    },
    MaterializationResponseTooLarge {
        maximum: usize,
        observed: usize,
    },
    SubmissionResponseTooLarge {
        maximum: usize,
        observed: usize,
    },
    IssueReferenceBackend(String),
    UnknownIssue(IssueId),
    Issue(IssueModelError),
    Reopen(ReopenModelError),
    ReplayConflict,
    ObservabilityBound(String),
    Corrupt(String),
}

impl fmt::Display for LifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => {
                write!(formatter, "coordination lifecycle store failed: {error}")
            }
            Self::Store(error) => error.fmt(formatter),
            Self::Git(error) => error.fmt(formatter),
            Self::GitOperation(error) => error.fmt(formatter),
            Self::Publication(error) => error.fmt(formatter),
            Self::Prompt(error) => error.fmt(formatter),
            Self::Serialize(error) => {
                write!(formatter, "coordination lifecycle data is invalid: {error}")
            }
            Self::Model(error) => error.fmt(formatter),
            Self::UnknownScope(path) => write!(formatter, "scope '{path}' does not exist"),
            Self::NoCurrentAssignment(path) => {
                write!(formatter, "scope '{path}' has no current assignment")
            }
            Self::NotStarted(path) => write!(formatter, "project '{path}' is not started"),
            Self::NoEligibleAction(path) => {
                write!(
                    formatter,
                    "scope '{path}' has no dependency-eligible action"
                )
            }
            Self::CheckoutAffordanceChanged {
                expected_cursor,
                current_cursor,
            } => write!(
                formatter,
                "checkout affordance changed after preparation: selected cursor {expected_cursor}, current cursor {current_cursor}"
            ),
            Self::AmbiguousAssignment(path) => write!(
                formatter,
                "assignment path '{path}' is active in more than one workspace"
            ),
            Self::AmbiguousRoleAssignment { path, role } => write!(
                formatter,
                "assignment path '{path}' is active for role {role:?} in more than one workspace"
            ),
            Self::WrongRole { expected, observed } => write!(
                formatter,
                "assignment role is {observed:?}; {expected:?} was required"
            ),
            Self::StaleGeneration { expected, observed } => write!(
                formatter,
                "assignment generation is stale: expected {expected}, observed {observed}"
            ),
            Self::StaleContext => formatter.write_str("assignment context is stale"),
            Self::InvalidTransition { from, to } => {
                write!(
                    formatter,
                    "assignment cannot transition from {from:?} to {to:?}"
                )
            }
            Self::InvalidLifecycleTransition { from, to } => {
                write!(
                    formatter,
                    "lifecycle cannot transition from {from:?} to {to:?}"
                )
            }
            Self::ReplanningUnavailable(stage) => {
                write!(
                    formatter,
                    "planning revision is not available during the {stage:?} lifecycle stage"
                )
            }
            Self::PlanningCandidateActive(path) => write!(
                formatter,
                "project '{path}' already has a planning candidate under review"
            ),
            Self::InvalidDependencyEdit(reason) => {
                write!(formatter, "dependency edit is invalid: {reason}")
            }
            Self::RequestCancelled => formatter.write_str("request was cancelled"),
            Self::Sequence(error) => error.fmt(formatter),
            Self::StaleSequenceCursor { expected, observed } => write!(
                formatter,
                "sequence allocation cursor is stale: expected {expected}, observed {observed}"
            ),
            Self::InvalidPlanningReview(reason) => {
                write!(formatter, "planning review is invalid: {reason}")
            }
            Self::InvalidReviewDecision(reason) => {
                write!(formatter, "boundary review decision is invalid: {reason}")
            }
            Self::InvalidReviewPage(reason) => write!(formatter, "invalid review page: {reason}"),
            Self::StaleReviewCursor { expected, observed } => write!(
                formatter,
                "review cursor is stale: expected {expected}, observed {observed}"
            ),
            Self::UnknownFinding(id) => {
                write!(formatter, "finding '{id}' does not exist or is closed")
            }
            Self::IncompleteVerificationGate => {
                formatter.write_str("assignment has no complete passing required verification gate")
            }
            Self::AuthorizationDenied(reason) => {
                write!(
                    formatter,
                    "coordinator assignment is not authorized: {reason}"
                )
            }
            Self::ExecutionWorkspaceUnavailable(provenance) => write!(
                formatter,
                "execution workspace '{provenance}' has no active runtime mapping"
            ),
            Self::ExecutionWorkspaceChanged { requested, .. } => write!(
                formatter,
                "project lifecycle is already bound to a different execution workspace than \
                 '{requested}'"
            ),
            Self::ExecutionWorkspaceStale(provenance) => write!(
                formatter,
                "execution workspace '{provenance}' no longer matches the frozen project binding"
            ),
            Self::StaleIssueCursor { expected, observed } => write!(
                formatter,
                "issue cursor is stale: expected {expected}, observed {observed}"
            ),
            Self::StaleIssueRevision {
                issue_cursor,
                expected,
                observed,
            } => write!(
                formatter,
                "issue revision is stale at cursor {issue_cursor}: expected {expected}, observed {observed}"
            ),
            Self::IssueRequestTooLarge { maximum, observed } => write!(
                formatter,
                "normalized issue request is {observed} bytes; the maximum is {maximum}"
            ),
            Self::IssueResponseTooLarge { maximum, observed } => write!(
                formatter,
                "complete issue response is {observed} bytes; the maximum is {maximum}"
            ),
            Self::MaterializationRequestTooLarge { maximum, observed } => write!(
                formatter,
                "canonical materialization request is {observed} bytes; the maximum is {maximum}"
            ),
            Self::MaterializationResponseTooLarge { maximum, observed } => write!(
                formatter,
                "complete materialization receipt is {observed} bytes; the maximum is {maximum}"
            ),
            Self::SubmissionResponseTooLarge { maximum, observed } => write!(
                formatter,
                "complete submission receipt is {observed} bytes; the maximum is {maximum}"
            ),
            Self::IssueReferenceBackend(reason) => {
                write!(formatter, "issue reference validation failed: {reason}")
            }
            Self::UnknownIssue(issue_id) => {
                write!(formatter, "issue '{}' does not exist", issue_id.as_str())
            }
            Self::Issue(error) => error.fmt(formatter),
            Self::Reopen(error) => error.fmt(formatter),
            Self::ReplayConflict => {
                formatter.write_str("role command was replayed with conflicting content")
            }
            Self::ObservabilityBound(reason) | Self::Corrupt(reason) => {
                write!(
                    formatter,
                    "coordination lifecycle projection is corrupt: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for LifecycleError {}

impl From<TursoError> for LifecycleError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<CoordinationStoreError> for LifecycleError {
    fn from(error: CoordinationStoreError) -> Self {
        Self::Store(error)
    }
}

impl From<GitStoreError> for LifecycleError {
    fn from(error: GitStoreError) -> Self {
        Self::Git(error)
    }
}

impl From<super::git_operation::GitOperationError> for LifecycleError {
    fn from(error: super::git_operation::GitOperationError) -> Self {
        Self::GitOperation(Box::new(error))
    }
}

impl From<super::git_publication::PublicationError> for LifecycleError {
    fn from(error: super::git_publication::PublicationError) -> Self {
        Self::Publication(Box::new(error))
    }
}

impl From<PromptError> for LifecycleError {
    fn from(error: PromptError) -> Self {
        Self::Prompt(error)
    }
}

impl From<serde_json::Error> for LifecycleError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<super::domain::ModelError> for LifecycleError {
    fn from(error: super::domain::ModelError) -> Self {
        Self::Model(error)
    }
}

impl From<super::path::PathError> for LifecycleError {
    fn from(error: super::path::PathError) -> Self {
        Self::Model(super::domain::ModelError::from(error))
    }
}

impl From<IssueModelError> for LifecycleError {
    fn from(error: IssueModelError) -> Self {
        Self::Issue(error)
    }
}

impl From<super::sequence::SequenceModelError> for LifecycleError {
    fn from(error: super::sequence::SequenceModelError) -> Self {
        Self::Sequence(error)
    }
}

impl From<ReopenModelError> for LifecycleError {
    fn from(error: ReopenModelError) -> Self {
        Self::Reopen(error)
    }
}

impl From<RequestCancelled> for LifecycleError {
    fn from(_: RequestCancelled) -> Self {
        Self::RequestCancelled
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ActionRecord {
    pub(super) action_id: String,
    pub(super) workspace_id: WorkspaceId,
    pub(super) project_path: HierarchyPath,
    pub(super) target_path: HierarchyPath,
    pub(super) generation: u64,
    pub(super) role: CoordinationRole,
    pub(super) action: StoredActionKind,
    pub(super) stage: LifecycleStage,
    pub(super) state: StoredAssignmentState,
    pub(super) precedence: u32,
    pub(super) assignment_id: Option<AssignmentId>,
    pub(super) planning_snapshot_id: Option<PlanningSnapshotId>,
    pub(super) planning_snapshot_digest: Option<ContentDigest>,
    pub(super) dependencies: Vec<HierarchyPath>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegalWorkInspection {
    pub(super) affordance_cursor: u64,
    pub(super) active_assignment: Option<ActionRecord>,
    pub(super) scope_action: Option<ActionRecord>,
    pub(super) eligible_tasks: Vec<ActionRecord>,
    pub(super) available_cycles: Vec<sequence_availability::SequenceAvailability>,
    pub(super) workspace_cursor: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StoredActionKind {
    Implement,
    Review,
    Verify,
    Generate,
    Publish,
    Complete,
}

impl StoredActionKind {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Implement => "implement",
            Self::Review => "review",
            Self::Verify => "verify",
            Self::Generate => "generate",
            Self::Publish => "publish",
            Self::Complete => "complete",
        }
    }

    pub(super) const fn git_action(self) -> ActionKind {
        match self {
            Self::Implement => ActionKind::Implement,
            Self::Review => ActionKind::Review,
            Self::Verify => ActionKind::Verify,
            Self::Generate => ActionKind::Generate,
            Self::Publish | Self::Complete => ActionKind::Publish,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum StoredAssignmentState {
    Pending,
    CheckedOut,
    Blocked,
    Completed,
    Accepted,
    Returned,
}

impl StoredAssignmentState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::CheckedOut => "checked_out",
            Self::Blocked => "blocked",
            Self::Completed => "completed",
            Self::Accepted => "accepted",
            Self::Returned => "returned",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FrozenAssignmentContext {
    pub(super) assignment_id: AssignmentId,
    pub(super) context_digest: ContextDigest,
    pub(super) policy_blob_id: String,
    pub(super) policy_digest: ContentDigest,
    pub(super) snapshot_digest: ContentDigest,
    pub(super) planning_context_digest: ContextDigest,
    pub(super) prompt_json: String,
    pub(super) repository_basis: RepositoryBasisView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredRepositoryAuthority {
    repository_basis: RepositoryBasisView,
    authority: FrozenCoordinatorAuthority,
}

#[derive(Debug, Clone)]
pub(super) struct CoordinatorPromptSnapshot {
    pub(super) frozen: FrozenAssignmentContext,
    pub(super) creation_authorization: Option<CoordinatorCreateAuthorization>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WorkspaceRuntime {
    workspace_id: WorkspaceId,
    provenance_key: WorkspaceProvenanceKey,
    incarnation: WorkspaceIncarnationId,
    canonical_repository: CanonicalRepositoryRoot,
    _display_label: WorkspaceDisplayLabel,
}

impl WorkspaceRuntime {
    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    pub(super) fn workspace_key(&self) -> &str {
        self.provenance_key.as_str()
    }

    pub(super) const fn provenance_key(&self) -> &WorkspaceProvenanceKey {
        &self.provenance_key
    }

    pub(super) fn incarnation(&self) -> &str {
        self.incarnation.as_str()
    }

    pub(super) const fn incarnation_id(&self) -> &WorkspaceIncarnationId {
        &self.incarnation
    }

    pub(super) const fn canonical_repository(&self) -> &CanonicalRepositoryRoot {
        &self.canonical_repository
    }

    pub(super) fn frozen_authority(&self) -> FrozenWorkspaceAuthority {
        FrozenWorkspaceAuthority {
            workspace_id: self.workspace_id.clone(),
            incarnation: self.incarnation.clone(),
            provenance_key: self.provenance_key.clone(),
            canonical_repository: self.canonical_repository.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectExecutionBinding {
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    provenance_key: WorkspaceProvenanceKey,
    canonical_repository: CanonicalRepositoryRoot,
    repository_id: RepositoryId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredProjectExecutionBinding {
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    provenance_key: WorkspaceProvenanceKey,
    repository_id: RepositoryId,
}

impl ProjectExecutionBinding {
    fn stored(&self) -> StoredProjectExecutionBinding {
        StoredProjectExecutionBinding {
            workspace_id: self.workspace_id.clone(),
            incarnation: self.incarnation.clone(),
            provenance_key: self.provenance_key.clone(),
            repository_id: self.repository_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ForeignProjectResolution {
    None,
    Exact(WorkspaceRuntime),
    Stale {
        target: Option<WorkspaceProvenanceKey>,
    },
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LifecycleAdvance {
    pub(super) decision_id: String,
    pub(super) from: LifecycleStage,
    pub(super) to: LifecycleStage,
    pub(super) basis_digest: ContextDigest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SnapshotBasis {
    id: PlanningSnapshotId,
    digest: ContentDigest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlanningProjectionState {
    accepted: Option<SnapshotBasis>,
    candidate: Option<SnapshotBasis>,
    interrupted_stage: Option<LifecycleStage>,
    candidate_origin: Option<PlanningCandidateOrigin>,
    resume_stage: Option<LifecycleStage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlanningCandidateOrigin {
    Initial,
    ActiveReplan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanningReviewCorrection {
    action: ActionRecord,
    accepted_snapshot: Option<SnapshotBasis>,
    candidate_snapshot: SnapshotBasis,
    interrupted_stage: LifecycleStage,
    discarded_action_ids: Vec<String>,
    replacement_author: Option<ActionRecord>,
    lifecycle_resume: LifecycleAdvance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoundaryReviewFindingInput {
    pub(super) task_path: HierarchyPath,
    pub(super) task_generation: u64,
    pub(super) severity: ReviewFindingSeverity,
    pub(super) summary: String,
    pub(super) detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignmentSubmissionCommand {
    retry_key: String,
    request_digest: String,
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    path: HierarchyPath,
    generation: u64,
    context_digest: ContextDigest,
    disposition: SubmissionDisposition,
    summary: Option<String>,
    sprawl: Option<super::closure_storage::LiveSprawlSubmission>,
    cleanup: Option<super::closure_storage::LiveCycleCleanupSubmission>,
    cleanup_outcome: Option<super::closure::CycleCleanupOutcome>,
    result_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct SubmissionReceiptLookup {
    pub(in crate::coordination::lifecycle) retry_key: String,
    pub(in crate::coordination::lifecycle) request_digest: String,
    pub(in crate::coordination::lifecycle) incarnation: WorkspaceIncarnationId,
}

impl SubmissionReceiptLookup {
    fn command_digest(&self) -> Result<String, LifecycleError> {
        Ok(sha256::digest_hex(serde_json::to_string(self)?.as_bytes()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignmentSubmissionTransition {
    command: AssignmentSubmissionCommand,
    prior_action: ActionRecord,
    action: ActionRecord,
    derived_actions: Vec<ActionRecord>,
    lifecycle_advance: Option<LifecycleAdvance>,
    complete_result: CanonicalSubmissionReceipt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CanonicalSubmissionReceipt {
    pub(super) result_json: String,
    pub(super) result_digest: String,
}

impl CanonicalSubmissionReceipt {
    fn new(result: &SubmissionReceipt) -> Result<Self, LifecycleError> {
        let result_json = serde_json::to_string(result)?;
        Ok(Self {
            result_digest: sha256::digest_hex(result_json.as_bytes()),
            result_json,
        })
    }

    pub(in crate::coordination::lifecycle) fn validate(
        &self,
    ) -> Result<SubmissionReceipt, LifecycleError> {
        let result = serde_json::from_str::<SubmissionReceipt>(&self.result_json)?;
        if serde_json::to_string(&result)? != self.result_json
            || sha256::digest_hex(self.result_json.as_bytes()) != self.result_digest
        {
            return Err(LifecycleError::Corrupt(
                "submission receipt bytes or semantic digest are not canonical".into(),
            ));
        }
        Ok(result)
    }

    pub(in crate::coordination::lifecycle) fn require_exact(
        &self,
        expected: &SubmissionReceipt,
    ) -> Result<(), LifecycleError> {
        let stored = self.validate()?;
        if &stored != expected || serde_json::to_string(expected)? != self.result_json {
            return Err(LifecycleError::Corrupt(
                "canonical submission receipt differs from reconstructed authority".into(),
            ));
        }
        Ok(())
    }
}

fn assignment_submission_request_digest(
    disposition: SubmissionDisposition,
    summary: Option<&str>,
    sprawl: Option<&super::closure_storage::LiveSprawlSubmission>,
    cleanup: Option<&super::closure_storage::LiveCycleCleanupSubmission>,
) -> Result<String, LifecycleError> {
    Ok(sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:assignment-submission-request:v1",
        disposition,
        summary,
        sprawl,
        cleanup,
    ))?))
}

fn assignment_submission_retry_key(
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
    path: &HierarchyPath,
    generation: u64,
    context_digest: &ContextDigest,
    request_digest: &str,
) -> Result<String, LifecycleError> {
    Ok(sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:assignment-submission-retry:v1",
        workspace_id,
        incarnation,
        path,
        generation,
        context_digest,
        request_digest,
    ))?))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundaryChangesRequestedCommand {
    retry_key: String,
    request_digest: String,
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    review_path: HierarchyPath,
    review_generation: u64,
    context_digest: ContextDigest,
    findings: Vec<BoundaryReviewFindingInput>,
    result_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BoundaryChangesRequestedReceipt {
    pub(super) review_path: HierarchyPath,
    pub(super) review_generation: u64,
    pub(super) review_receipt_id: String,
    pub(super) evidence_id: String,
    pub(super) finding_ids: Vec<String>,
    pub(super) invalidated_action_ids: Vec<String>,
    pub(super) reseeded_action_ids: Vec<String>,
    pub(super) workspace_cursor: u64,
    pub(super) complete_result: CanonicalSubmissionReceipt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundaryReviewChangesRequested {
    command: BoundaryChangesRequestedCommand,
    result: BoundaryChangesRequestedReceipt,
    action: ActionRecord,
    invalidated_action_ids: Vec<String>,
    released_assignment_ids: Vec<AssignmentId>,
    replacement_actions: Vec<ActionRecord>,
    lifecycle_rewind: Option<LifecycleAdvance>,
    review_decision: ReviewDecisionFact,
    review_invalidations: Vec<ReviewInvalidationFact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundaryAcceptedCommand {
    retry_key: String,
    request_digest: String,
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    review_path: HierarchyPath,
    review_generation: u64,
    context_digest: ContextDigest,
    result_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundaryReviewAccepted {
    command: BoundaryAcceptedCommand,
    complete_result: CanonicalSubmissionReceipt,
    action: ActionRecord,
    derived_actions: Vec<ActionRecord>,
    lifecycle_advance: Option<LifecycleAdvance>,
    review_decision: ReviewDecisionFact,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckoutReceiptRequest {
    actor_provenance: WorkspaceProvenanceKey,
    actor_repository: CanonicalRepositoryRoot,
    actor_worktree: CanonicalRepositoryRoot,
    target_workspace_id: WorkspaceId,
    target_incarnation: WorkspaceIncarnationId,
    request: NormalizedCheckoutRequest,
}

impl CheckoutReceiptRequest {
    pub(super) fn new(
        actor_provenance: WorkspaceProvenanceKey,
        actor_repository: CanonicalRepositoryRoot,
        actor_worktree: CanonicalRepositoryRoot,
        target_workspace_id: WorkspaceId,
        target_incarnation: WorkspaceIncarnationId,
        request: NormalizedCheckoutRequest,
    ) -> Self {
        Self {
            actor_provenance,
            actor_repository,
            actor_worktree,
            target_workspace_id,
            target_incarnation,
            request,
        }
    }

    fn request_key(&self) -> Result<String, LifecycleError> {
        Ok(sha256::digest_hex(&serde_json::to_vec(&(
            "pisct:coordination:checkout-receipt:v1",
            self,
        ))?))
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.target_workspace_id
    }

    pub(super) const fn scope(&self) -> &HierarchyPath {
        self.request.scope()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutReceipt {
    request_key: String,
    request: CheckoutReceiptRequest,
    selected_action: ActionRecord,
    outcome_action: ActionRecord,
    result_authority: CheckoutResultAuthority,
    result_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckoutReceiptCommand {
    request_key: String,
    request: CheckoutReceiptRequest,
    selected_action: ActionRecord,
    outcome_action: ActionRecord,
    result_authority: CheckoutResultAuthority,
    result_digest: String,
}

#[derive(Serialize)]
struct CheckoutEligibilityDigestBasis<'a> {
    frame: &'static str,
    actor_workspace: &'a str,
    actor_repository: &'a str,
    actor_worktree: &'a str,
    head_commit: &'a str,
    head_tree: &'a str,
    status_digest: &'a str,
    target_workspace: &'a WorkspaceId,
    scope: &'a HierarchyPath,
    affordance_cursor: u64,
    action_id: &'a str,
    path: &'a HierarchyPath,
    generation: u64,
    role: CoordinationRole,
    action: StoredActionKind,
    stage: LifecycleStage,
    state: StoredAssignmentState,
    planning_snapshot_id: &'a Option<PlanningSnapshotId>,
    planning_snapshot_digest: &'a Option<ContentDigest>,
    prerequisites: &'a [HierarchyPath],
}

pub(super) struct CheckoutEligibilityContext<'a> {
    pub(super) actor_workspace: &'a WorkspaceProvenanceKey,
    pub(super) actor_repository: &'a CanonicalRepositoryRoot,
    pub(super) actor_worktree: &'a CanonicalRepositoryRoot,
    pub(super) repository_basis: &'a RepositoryBasisView,
    pub(super) target_workspace: &'a WorkspaceId,
    pub(super) scope: &'a HierarchyPath,
    pub(super) affordance_cursor: u64,
}

pub(super) fn checkout_eligibility_digest(
    action: &ActionRecord,
    context: &CheckoutEligibilityContext<'_>,
) -> Result<String, LifecycleError> {
    Ok(sha256::digest_hex(&serde_json::to_vec(
        &CheckoutEligibilityDigestBasis {
            frame: "pisct:coordination:checkout-affordance:v1",
            actor_workspace: context.actor_workspace.as_str(),
            actor_repository: context.actor_repository.as_str(),
            actor_worktree: context.actor_worktree.as_str(),
            head_commit: &context.repository_basis.base_commit,
            head_tree: &context.repository_basis.base_tree,
            status_digest: &context.repository_basis.status_digest,
            target_workspace: context.target_workspace,
            scope: context.scope,
            affordance_cursor: context.affordance_cursor,
            action_id: &action.action_id,
            path: &action.target_path,
            generation: action.generation,
            role: action.role,
            action: action.action,
            stage: action.stage,
            state: action.state,
            planning_snapshot_id: &action.planning_snapshot_id,
            planning_snapshot_digest: &action.planning_snapshot_digest,
            prerequisites: &action.dependencies,
        },
    )?))
}

pub(super) enum CheckoutMutation {
    Existing {
        action: ActionRecord,
    },
    Resume {
        action: ActionRecord,
    },
    Reserve(Box<PreparedAssignmentCheckout>),
    RetryAndReserve {
        returned_action: ActionRecord,
        checkout: Box<PreparedAssignmentCheckout>,
    },
}

pub(super) struct PreparedAssignmentCheckout {
    pub(super) action: ActionRecord,
    pub(super) git_request: GitCheckoutRequest,
    pub(super) git_basis: AssignmentGitBasis,
    pub(super) context: FrozenAssignmentContext,
    pub(super) authority: FrozenCoordinatorAuthority,
}

impl CheckoutMutation {
    fn receipt_actions(&self) -> (ActionRecord, ActionRecord) {
        match self {
            Self::Existing { action } => (action.clone(), action.clone()),
            Self::Resume { action } => {
                let mut outcome = action.clone();
                outcome.state = StoredAssignmentState::CheckedOut;
                (action.clone(), outcome)
            }
            Self::Reserve(checkout) => {
                let mut outcome = checkout.action.clone();
                outcome.state = StoredAssignmentState::CheckedOut;
                outcome.assignment_id = Some(checkout.context.assignment_id.clone());
                (checkout.action.clone(), outcome)
            }
            Self::RetryAndReserve {
                returned_action,
                checkout,
            } => {
                let mut outcome = checkout.action.clone();
                outcome.state = StoredAssignmentState::CheckedOut;
                outcome.assignment_id = Some(checkout.context.assignment_id.clone());
                (returned_action.clone(), outcome)
            }
        }
    }

    const fn cursor_advance(&self) -> u64 {
        match self {
            Self::Existing { .. } => 0,
            Self::Resume { .. } | Self::Reserve(_) => 1,
            Self::RetryAndReserve { .. } => 2,
        }
    }
}

impl CheckoutReceipt {
    fn new(
        request: CheckoutReceiptRequest,
        selected_action: ActionRecord,
        outcome_action: ActionRecord,
        result_authority: CheckoutResultAuthority,
        result: &CoordinatorNextResult,
    ) -> Result<Self, LifecycleError> {
        let request_key = request.request_key()?;
        let receipt = Self {
            request_key,
            request,
            selected_action,
            outcome_action,
            result_authority,
            result_json: serde_json::to_string(result)?,
        };
        receipt.validate()?;
        Ok(receipt)
    }

    fn validate(&self) -> Result<CoordinatorNextResult, LifecycleError> {
        if self.request_key != self.request.request_key()? {
            return Err(LifecycleError::Corrupt(
                "checkout receipt request key diverges from its authority and request".into(),
            ));
        }
        let result = serde_json::from_str::<CoordinatorNextResult>(&self.result_json)?;
        if serde_json::to_string(&result)? != self.result_json {
            return Err(LifecycleError::Corrupt(
                "checkout receipt result is not canonical".into(),
            ));
        }
        result
            .validate_checkout_authority(&self.result_authority)
            .map_err(|reason| LifecycleError::Corrupt(reason.into()))?;
        let selection = self.request.request.selection();
        let assignment = &self.result_authority.assignment;
        let transition_matches = match self.result_authority.disposition {
            CheckoutDisposition::Existing => {
                self.selected_action.state == StoredAssignmentState::CheckedOut
                    && self.outcome_action.action_id == self.selected_action.action_id
                    && self.outcome_action.generation == self.selected_action.generation
            }
            CheckoutDisposition::Resumed => {
                self.selected_action.state == StoredAssignmentState::Blocked
                    && self.outcome_action.action_id == self.selected_action.action_id
                    && self.outcome_action.generation == self.selected_action.generation
            }
            CheckoutDisposition::Reserved => match self.selected_action.state {
                StoredAssignmentState::Pending => {
                    self.outcome_action.action_id == self.selected_action.action_id
                        && self.outcome_action.generation == self.selected_action.generation
                }
                StoredAssignmentState::Returned => {
                    self.outcome_action.action_id != self.selected_action.action_id
                        && self.selected_action.generation.checked_add(1)
                            == Some(self.outcome_action.generation)
                }
                _ => false,
            },
            CheckoutDisposition::Inspected => false,
        };
        if self.selected_action.target_path != *selection.path()
            || self.selected_action.generation != selection.generation()
            || RoleInput::from(self.selected_action.role) != selection.role()
            || ActionInput::from(self.selected_action.action) != selection.action()
            || self.outcome_action.workspace_id != self.selected_action.workspace_id
            || self.outcome_action.target_path != self.selected_action.target_path
            || self.outcome_action.project_path != self.selected_action.project_path
            || self.outcome_action.role != self.selected_action.role
            || self.outcome_action.action != self.selected_action.action
            || self.outcome_action.stage != self.selected_action.stage
            || self.outcome_action.state != StoredAssignmentState::CheckedOut
            || assignment.path != self.outcome_action.target_path.to_string()
            || assignment.generation != self.outcome_action.generation
            || assignment.generation != self.result_authority.prompt_request.generation
            || assignment.context_digest != self.result_authority.prompt_request.context_digest
            || self.result_authority.prompt_request.path != assignment.path
            || RoleInput::from(self.outcome_action.role) != assignment.role
            || ActionInput::from(self.outcome_action.action) != assignment.action
            || self.outcome_action.assignment_id.is_none()
            || !transition_matches
        {
            return Err(LifecycleError::Corrupt(
                "checkout receipt result does not bind its normalized selection".into(),
            ));
        }
        Ok(result)
    }

    fn command(&self) -> CheckoutReceiptCommand {
        CheckoutReceiptCommand {
            request_key: self.request_key.clone(),
            request: self.request.clone(),
            selected_action: self.selected_action.clone(),
            outcome_action: self.outcome_action.clone(),
            result_authority: self.result_authority.clone(),
            result_digest: sha256::digest_hex(self.result_json.as_bytes()),
        }
    }
}

#[derive(Debug, Clone)]
struct HistoricalCheckoutAssignment {
    action: ActionRecord,
    context: FrozenAssignmentContext,
    authority: FrozenCoordinatorAuthority,
    review_prerequisites: Option<ActionPrerequisitesFact>,
}

async fn validate_checkout_receipt_persisted_authority(
    connection: &Connection,
    receipt: &CheckoutReceipt,
    assignments: &BTreeMap<AssignmentId, HistoricalCheckoutAssignment>,
    authoritative_actions: &[ActionRecord],
    historical_affordance_cursor: u64,
) -> Result<(), LifecycleError> {
    let assignment_id = receipt
        .outcome_action
        .assignment_id
        .as_ref()
        .ok_or_else(|| {
            LifecycleError::Corrupt("checkout receipt has no assignment identity".into())
        })?;
    let historical = assignments.get(assignment_id).ok_or_else(|| {
        LifecycleError::Corrupt(
            "checkout receipt assignment has no prior authoritative checkout event".into(),
        )
    })?;
    validate_static_assignment_authority(
        &historical.action,
        &historical.context,
        &historical.authority,
    )?;
    if historical.action != receipt.outcome_action {
        return Err(LifecycleError::Corrupt(
            "checkout receipt outcome diverges from its historical assignment action".into(),
        ));
    }

    let repository_basis = authoritative_assignment_repository_basis(connection, assignment_id)
        .await
        .map_err(LifecycleError::Git)?;
    if repository_basis != historical.context.repository_basis {
        return Err(LifecycleError::Corrupt(
            "checkout receipt assignment context diverges from persisted Git authority".into(),
        ));
    }
    validate_persisted_checkout_assignment(connection, historical).await?;

    let request = &receipt.request;
    if request.actor_provenance != historical.authority.actor.provenance_key
        || request.actor_repository != historical.authority.actor.canonical_repository
        || request.actor_repository.as_str() != repository_basis.repository_root
        || request.actor_worktree.as_str() != repository_basis.worktree_root
        || request.target_workspace_id != historical.authority.target.workspace_id
        || request.target_incarnation != historical.authority.target.incarnation
    {
        return Err(LifecycleError::Corrupt(
            "checkout receipt caller or workspace authority diverges from persisted assignment"
                .into(),
        ));
    }

    let (title, objective) = action_title_and_objective(connection, &historical.action).await?;
    let assignment_state = match receipt.result_authority.disposition {
        CheckoutDisposition::Resumed => AssignmentStateInput::Blocked,
        CheckoutDisposition::Existing | CheckoutDisposition::Reserved => {
            AssignmentStateInput::CheckedOut
        }
        CheckoutDisposition::Inspected => {
            return Err(LifecycleError::Corrupt(
                "checkout receipt cannot persist an inspected disposition".into(),
            ));
        }
    };
    let expected_assignment = AssignmentSummaryView {
        path: historical.action.target_path.to_string(),
        title,
        objective_excerpt: assignment_excerpt(&objective),
        generation: historical.action.generation,
        role: historical.action.role.into(),
        action: historical.action.action.into(),
        stage: historical.action.stage.into(),
        state: assignment_state,
        context_digest: historical.context.context_digest.as_str().to_owned(),
        planning_snapshot_digest: historical.context.snapshot_digest.as_str().to_owned(),
        repository_basis: repository_basis.clone(),
    };
    if receipt.result_authority.assignment != expected_assignment {
        return Err(LifecycleError::Corrupt(
            "checkout receipt assignment summary diverges from persisted historical authority"
                .into(),
        ));
    }

    let selected_action = historical_checkout_selection(receipt, authoritative_actions)?;
    if selected_action != &receipt.selected_action {
        return Err(LifecycleError::Corrupt(
            "checkout receipt selection diverges from the historical pre-checkout action".into(),
        ));
    }
    let selection = receipt.request.request.selection();
    let expected_eligibility_digest = checkout_eligibility_digest(
        selected_action,
        &CheckoutEligibilityContext {
            actor_workspace: &request.actor_provenance,
            actor_repository: &request.actor_repository,
            actor_worktree: &request.actor_worktree,
            repository_basis: &repository_basis,
            target_workspace: &request.target_workspace_id,
            scope: receipt.request.scope(),
            affordance_cursor: selection.affordance_cursor(),
        },
    )?;
    let cursor_advance = match receipt.result_authority.disposition {
        CheckoutDisposition::Existing => 0,
        CheckoutDisposition::Resumed => 1,
        CheckoutDisposition::Reserved
            if receipt.selected_action.state == StoredAssignmentState::Returned =>
        {
            2
        }
        CheckoutDisposition::Reserved => 1,
        CheckoutDisposition::Inspected => {
            return Err(LifecycleError::Corrupt(
                "checkout receipt cannot persist an inspected disposition".into(),
            ));
        }
    };
    if selection.eligibility_digest() != expected_eligibility_digest
        || selection.affordance_cursor().checked_add(cursor_advance)
            != Some(historical_affordance_cursor)
        || receipt.result_authority.affordance_cursor != historical_affordance_cursor
    {
        return Err(LifecycleError::Corrupt(
            "checkout receipt eligibility digest or historical affordance cursor diverges".into(),
        ));
    }
    Ok(())
}

fn historical_checkout_selection<'a>(
    receipt: &CheckoutReceipt,
    authoritative_actions: &'a [ActionRecord],
) -> Result<&'a ActionRecord, LifecycleError> {
    let (generation, state, action_id) = match receipt.result_authority.disposition {
        CheckoutDisposition::Existing => (
            receipt.outcome_action.generation,
            StoredAssignmentState::CheckedOut,
            Some(receipt.outcome_action.action_id.as_str()),
        ),
        CheckoutDisposition::Resumed => (
            receipt.outcome_action.generation,
            StoredAssignmentState::Blocked,
            Some(receipt.outcome_action.action_id.as_str()),
        ),
        CheckoutDisposition::Reserved
            if receipt.selected_action.state == StoredAssignmentState::Returned =>
        {
            (
                receipt
                    .outcome_action
                    .generation
                    .checked_sub(1)
                    .ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "returned checkout receipt outcome has no prior generation".into(),
                        )
                    })?,
                StoredAssignmentState::Returned,
                None,
            )
        }
        CheckoutDisposition::Reserved => (
            receipt.outcome_action.generation,
            StoredAssignmentState::Pending,
            Some(receipt.outcome_action.action_id.as_str()),
        ),
        CheckoutDisposition::Inspected => {
            return Err(LifecycleError::Corrupt(
                "checkout receipt cannot persist an inspected disposition".into(),
            ));
        }
    };
    authoritative_actions
        .iter()
        .rev()
        .find(|action| {
            action.workspace_id == receipt.outcome_action.workspace_id
                && action.target_path == receipt.outcome_action.target_path
                && action.project_path == receipt.outcome_action.project_path
                && action.generation == generation
                && action.role == receipt.outcome_action.role
                && action.action == receipt.outcome_action.action
                && action.stage == receipt.outcome_action.stage
                && action.state == state
                && action_id.is_none_or(|expected| action.action_id == expected)
        })
        .ok_or_else(|| {
            LifecycleError::Corrupt(
                "checkout receipt has no authoritative historical pre-checkout action".into(),
            )
        })
}

async fn validate_persisted_checkout_assignment(
    connection: &Connection,
    historical: &HistoricalCheckoutAssignment,
) -> Result<(), LifecycleError> {
    let assignment_id = historical.action.assignment_id.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("historical checkout action has no assignment identity".into())
    })?;
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, target_path, generation, role, action_kind,
                    context_digest, planning_snapshot_id
             FROM coordination_assignments WHERE assignment_id = ? LIMIT 2",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("checkout receipt persisted assignment is missing".into())
    })?;
    if rows.next().await?.is_some()
        || row.get::<String>(0)? != historical.action.workspace_id.to_string()
        || row.get::<String>(1)? != historical.action.target_path.to_string()
        || from_i64(row.get::<i64>(2)?)? != historical.action.generation
        || parse_role(&row.get::<String>(3)?)? != historical.action.role
        || row.get::<String>(4)? != historical.action.action.as_str()
        || row.get::<String>(5)? != historical.context.context_digest.as_str()
        || row.get::<String>(6)?
            != historical
                .action
                .planning_snapshot_id
                .as_ref()
                .ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "historical checkout action has no planning snapshot identity".into(),
                    )
                })?
                .to_string()
    {
        return Err(LifecycleError::Corrupt(
            "checkout receipt persisted assignment relation diverges from role authority".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PlanningSessionRecord {
    session_id: String,
    project_path: HierarchyPath,
    generation: u64,
    context_digest: ContextDigest,
    state: PlanningSessionStateInput,
    opened_stage: LifecycleStage,
    accepted_snapshot: Option<SnapshotBasis>,
    candidate_snapshot: Option<SnapshotBasis>,
    repository_basis_digest: ContentDigest,
    allocation_cursor: WorkspaceAllocationCursor,
    reopen_authority: Option<Box<PlanningReopenAuthority>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanningReopenAuthority {
    receipt_id: String,
    result_digest: ContentDigest,
    selected_path: HierarchyPath,
    selected_generation: u64,
    closure_paths: Vec<HierarchyPath>,
}

impl PlanningReopenAuthority {
    pub(super) fn new(
        receipt_id: String,
        result_digest: ContentDigest,
        selected_path: HierarchyPath,
        selected_generation: u64,
        mut closure_paths: Vec<HierarchyPath>,
    ) -> Result<Self, LifecycleError> {
        closure_paths.sort();
        if selected_generation == 0
            || receipt_id.is_empty()
            || !closure_paths.contains(&selected_path)
            || closure_paths.windows(2).any(|paths| paths[0] == paths[1])
        {
            return Err(LifecycleError::Corrupt(
                "direct-reopen planning authority has an invalid selected closure".into(),
            ));
        }
        Ok(Self {
            receipt_id,
            result_digest,
            selected_path,
            selected_generation,
            closure_paths,
        })
    }

    fn allows(&self, path: &HierarchyPath) -> bool {
        self.closure_paths.binary_search(path).is_ok()
    }

    fn view(&self) -> PlanningReopenAuthorityView {
        PlanningReopenAuthorityView {
            receipt_id: self.receipt_id.clone(),
            result_digest: self.result_digest.as_str().to_owned(),
            selected_path: self.selected_path.to_string(),
            selected_generation: self.selected_generation,
            closure_paths: self.closure_paths.iter().map(ToString::to_string).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum RoleEventPayload {
    ProjectStarted {
        decision_id: String,
        project_path: HierarchyPath,
        execution: ProjectExecutionBinding,
        stage: LifecycleStage,
        candidate_snapshot: Option<SnapshotBasis>,
        actions: Vec<ActionRecord>,
    },
    PlanningSessionRecorded {
        session: PlanningSessionRecord,
    },
    PlanningSessionReturned {
        session: PlanningSessionRecord,
        archived_paths: Vec<HierarchyPath>,
        lifecycle_resume: Option<LifecycleAdvance>,
    },
    AssignmentCheckedOut {
        action: ActionRecord,
        context: Box<FrozenAssignmentContext>,
        authority: Box<FrozenCoordinatorAuthority>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        review_prerequisites: Option<ActionPrerequisitesFact>,
    },
    AssignmentTransitioned {
        action: ActionRecord,
        derived_actions: Vec<ActionRecord>,
        invalidated_action_ids: Vec<String>,
        lifecycle_advance: Option<LifecycleAdvance>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        review_decision: Option<ReviewDecisionFact>,
    },
    AssignmentSubmitted {
        submission: Box<AssignmentSubmissionTransition>,
    },
    BoundaryReviewChangesRequested {
        correction: Box<BoundaryReviewChangesRequested>,
    },
    BoundaryReviewAccepted {
        decision: Box<BoundaryReviewAccepted>,
    },
    PlanningSnapshotProposed {
        project_path: HierarchyPath,
        accepted_snapshot: Option<SnapshotBasis>,
        candidate_snapshot: SnapshotBasis,
        interrupted_stage: LifecycleStage,
        planning_review: Option<ActionRecord>,
        lifecycle_advance: Option<LifecycleAdvance>,
    },
    PlanningSnapshotReturned {
        action: ActionRecord,
        accepted_snapshot: Option<SnapshotBasis>,
        candidate_snapshot: SnapshotBasis,
        interrupted_stage: LifecycleStage,
        discarded_action_ids: Vec<String>,
        replacement_author: Option<ActionRecord>,
        lifecycle_resume: LifecycleAdvance,
    },
    PlanningSnapshotAccepted {
        action: ActionRecord,
        prior_accepted_snapshot: Option<SnapshotBasis>,
        candidate_snapshot: SnapshotBasis,
        interrupted_stage: LifecycleStage,
        invalidated_action_ids: Vec<String>,
        preserved_action_ids: Vec<String>,
        released_assignment_ids: Vec<AssignmentId>,
        invalidated_planning_finding_ids: Vec<String>,
        invalidated_planning_review_evidence_ids: Vec<String>,
        replacement_actions: Vec<ActionRecord>,
        lifecycle_advance: LifecycleAdvance,
    },
    PlanningSnapshotReturnedWithReview {
        decision: Box<planning_review_orchestration::PlanningSnapshotReturnedWithReview>,
    },
    PlanningSnapshotAcceptedWithReview {
        decision: Box<planning_review_orchestration::PlanningSnapshotAcceptedWithReview>,
    },
    PlanningSnapshotAdministrativelyReturned {
        recovery: Box<planning_review_administration::PlanningSnapshotAdministrativeReturn>,
    },
    ReturnedRetried {
        returned_action_id: String,
        new_action: ActionRecord,
    },
    CheckoutReceiptRecorded {
        receipt: Box<CheckoutReceipt>,
    },
    LifecycleTransitioned {
        decision_id: String,
        project_path: HierarchyPath,
        from: LifecycleStage,
        to: LifecycleStage,
    },
    DependenciesEdited {
        action: ActionRecord,
    },
    SequenceEdited {
        edit: Box<sequence::SequenceEditedEvent>,
    },
    CycleMaterialized {
        materialization: Box<sequence_materialization::CycleMaterializedEvent>,
    },
    AcceptedReopened {
        accepted_action_id: String,
        invalidated_action_ids: Vec<String>,
        released_assignment_ids: Vec<AssignmentId>,
        replacement_actions: Vec<ActionRecord>,
        lifecycle_rewind: Option<LifecycleAdvance>,
        reason: String,
    },
    FindingResolved {
        finding_id: String,
        path: HierarchyPath,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        planning_review_correction: Option<Box<PlanningReviewCorrection>>,
    },
    DirectReopened {
        receipt: Box<StoredReopenReceipt>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        replacement_actions: Vec<ActionRecord>,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_lifecycle: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opened_stage: Option<LifecycleStage>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence_reopen: Option<Box<sequence::SequenceReopenedEvent>>,
    },
    IssuesCreated {
        mutation: Box<IssueCreateBatchEvent>,
    },
    IssuesUpdated {
        mutation: Box<IssueUpdateBatchEvent>,
    },
    VerificationRecorded {
        run_id: String,
        assignment_id: AssignmentId,
        context_digest: ContextDigest,
        policy_blob_id: String,
        policy_digest: ContentDigest,
        bundle_digest: String,
        bundle_json: String,
        git_observation_digest: String,
        git_observation_json: String,
    },
}

impl RoleEventPayload {
    const fn mutation_classification(&self) -> MutationClassification {
        match self {
            Self::ProjectStarted { .. } => MutationClassification::LifecycleProjectStarted,
            Self::PlanningSessionRecorded { .. } | Self::PlanningSessionReturned { .. } => {
                MutationClassification::LifecycleTransitioned
            }
            Self::AssignmentCheckedOut { .. } => {
                MutationClassification::LifecycleAssignmentCheckedOut
            }
            Self::AssignmentTransitioned { .. } => {
                MutationClassification::LifecycleAssignmentTransitioned
            }
            Self::AssignmentSubmitted { .. } => {
                MutationClassification::LifecycleAssignmentTransitioned
            }
            Self::BoundaryReviewChangesRequested { .. } => {
                MutationClassification::LifecycleAssignmentTransitioned
            }
            Self::BoundaryReviewAccepted { .. } => {
                MutationClassification::LifecycleAssignmentTransitioned
            }
            Self::PlanningSnapshotProposed { .. } => {
                MutationClassification::LifecyclePlanningSnapshotProposed
            }
            Self::PlanningSnapshotReturned { .. } => {
                MutationClassification::LifecyclePlanningSnapshotReturned
            }
            Self::PlanningSnapshotAccepted { .. } => {
                MutationClassification::LifecyclePlanningSnapshotAccepted
            }
            Self::PlanningSnapshotReturnedWithReview { .. } => {
                MutationClassification::LifecyclePlanningSnapshotReturned
            }
            Self::PlanningSnapshotAcceptedWithReview { .. } => {
                MutationClassification::LifecyclePlanningSnapshotAccepted
            }
            Self::PlanningSnapshotAdministrativelyReturned { .. } => {
                MutationClassification::LifecyclePlanningSnapshotReturned
            }
            Self::ReturnedRetried { .. } => MutationClassification::LifecycleReturnedRetried,
            Self::CheckoutReceiptRecorded { .. } => {
                MutationClassification::LifecycleAssignmentCheckedOut
            }
            Self::LifecycleTransitioned { .. } => MutationClassification::LifecycleTransitioned,
            Self::DependenciesEdited { .. } => MutationClassification::LifecycleDependenciesEdited,
            Self::SequenceEdited { .. } => MutationClassification::LifecycleSequenceEdited,
            Self::CycleMaterialized { .. } => MutationClassification::LifecycleCycleMaterialized,
            Self::AcceptedReopened { .. } => MutationClassification::LifecycleAcceptedReopened,
            Self::FindingResolved { .. } => MutationClassification::LifecycleFindingResolved,
            Self::DirectReopened { .. } => MutationClassification::LifecycleDirectReopen,
            Self::IssuesCreated { .. } | Self::IssuesUpdated { .. } => {
                MutationClassification::LifecycleIssueMutation
            }
            Self::VerificationRecorded { .. } => {
                MutationClassification::LifecycleVerificationRecorded
            }
        }
    }

    fn planning_review_command(
        &self,
    ) -> Option<&planning_review_orchestration::AuthoredPlanningReviewCommand> {
        match self {
            Self::PlanningSnapshotReturnedWithReview { decision } => Some(&decision.command),
            Self::PlanningSnapshotAcceptedWithReview { decision } => Some(&decision.command),
            _ => None,
        }
    }

    fn assignment_submission_command(&self) -> Option<&AssignmentSubmissionCommand> {
        match self {
            Self::AssignmentSubmitted { submission } => Some(&submission.command),
            _ => None,
        }
    }

    fn submission_receipt_lookup(&self) -> Option<SubmissionReceiptLookup> {
        if let Some(command) = self.assignment_submission_command() {
            return Some(SubmissionReceiptLookup {
                retry_key: command.retry_key.clone(),
                request_digest: command.request_digest.clone(),
                incarnation: command.incarnation.clone(),
            });
        }
        if let Some(command) = self.planning_review_command() {
            return Some(SubmissionReceiptLookup {
                retry_key: command.retry_key.clone(),
                request_digest: command.request_digest.clone(),
                incarnation: command.incarnation.clone(),
            });
        }
        match self {
            Self::BoundaryReviewChangesRequested { correction } => Some(SubmissionReceiptLookup {
                retry_key: correction.command.retry_key.clone(),
                request_digest: correction.command.request_digest.clone(),
                incarnation: correction.command.incarnation.clone(),
            }),
            Self::BoundaryReviewAccepted { decision } => Some(SubmissionReceiptLookup {
                retry_key: decision.command.retry_key.clone(),
                request_digest: decision.command.request_digest.clone(),
                incarnation: decision.command.incarnation.clone(),
            }),
            _ => None,
        }
    }

    fn submission_event_relation(&self) -> Option<(&'static str, &HierarchyPath)> {
        match self {
            Self::AssignmentSubmitted { submission } => {
                Some(("assignment_submitted", &submission.command.path))
            }
            Self::PlanningSnapshotReturnedWithReview { decision } => Some((
                "planning_snapshot_returned_with_review",
                &decision.command.path,
            )),
            Self::PlanningSnapshotAcceptedWithReview { decision } => Some((
                "planning_snapshot_accepted_with_review",
                &decision.command.path,
            )),
            Self::BoundaryReviewChangesRequested { correction } => Some((
                "boundary_review_changes_requested",
                &correction.command.review_path,
            )),
            Self::BoundaryReviewAccepted { decision } => {
                Some(("boundary_review_accepted", &decision.command.review_path))
            }
            _ => None,
        }
    }

    fn cycle_materialization_command(
        &self,
    ) -> Option<&sequence_materialization::AuthoredCycleMaterialization> {
        match self {
            Self::CycleMaterialized { materialization } => Some(&materialization.command),
            _ => None,
        }
    }

    fn issue_command_relation(&self) -> Option<(&'static str, &HierarchyPath)> {
        match self {
            Self::IssuesCreated { mutation } => Some(("issue_created", mutation.subject_path())),
            Self::IssuesUpdated { mutation } => Some(("issue_updated", mutation.subject_path())),
            _ => None,
        }
    }

    fn sequence_edit_relation(&self) -> Option<&sequence::SequenceEditedEvent> {
        match self {
            Self::SequenceEdited { edit } => Some(edit),
            _ => None,
        }
    }

    fn direct_reopen_command(&self) -> Option<DirectReopenReceiptLookup> {
        match self {
            Self::DirectReopened { receipt, .. } => {
                Some(DirectReopenReceiptLookup::for_receipt(receipt))
            }
            _ => None,
        }
    }

    fn checkout_receipt_command(&self) -> Option<CheckoutReceiptCommand> {
        match self {
            Self::CheckoutReceiptRecorded { receipt } => Some(receipt.command()),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct StrictRoleSequenceValidator {
    expected_sequence: u64,
    workspace_sequences: BTreeMap<WorkspaceId, u64>,
}

impl StrictRoleSequenceValidator {
    fn new() -> Self {
        Self {
            expected_sequence: 1,
            workspace_sequences: BTreeMap::new(),
        }
    }

    fn observe(
        &mut self,
        sequence: u64,
        workspace_id: &WorkspaceId,
        workspace_sequence: u64,
    ) -> Result<(), String> {
        if sequence != self.expected_sequence {
            return Err(format!(
                "role event sequence gap: expected {}, observed {sequence}",
                self.expected_sequence
            ));
        }
        self.expected_sequence = self
            .expected_sequence
            .checked_add(1)
            .ok_or_else(|| "role event sequence overflow".to_owned())?;

        let expected_workspace = self
            .workspace_sequences
            .get(workspace_id)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| "role workspace cursor overflow".to_owned())?;
        if workspace_sequence != expected_workspace {
            return Err(format!(
                "role workspace sequence gap: expected {expected_workspace}, observed {workspace_sequence}"
            ));
        }
        self.workspace_sequences
            .insert(workspace_id.clone(), workspace_sequence);
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct RoleLedgerEvent {
    #[cfg(test)]
    sequence: u64,
    #[cfg(test)]
    event_id: EventId,
    #[cfg(test)]
    workspace_sequence: u64,
    workspace_id: WorkspaceId,
    payload: RoleEventPayload,
}

#[cfg(test)]
thread_local! {
    static CAUSAL_ALLOCATION_AUTHORITY_QUERY_COUNT: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
fn record_causal_allocation_authority_query_for_test() {
    CAUSAL_ALLOCATION_AUTHORITY_QUERY_COUNT.set(
        CAUSAL_ALLOCATION_AUTHORITY_QUERY_COUNT
            .get()
            .checked_add(1)
            .expect("causal authority query count overflow"),
    );
}

#[cfg(test)]
pub(super) fn reset_causal_allocation_authority_query_count_for_test() {
    CAUSAL_ALLOCATION_AUTHORITY_QUERY_COUNT.set(0);
}

#[cfg(test)]
pub(super) fn causal_allocation_authority_query_count_for_test() -> usize {
    CAUSAL_ALLOCATION_AUTHORITY_QUERY_COUNT.get()
}

#[cfg(test)]
#[derive(Clone)]
pub(super) struct RoleLedgerReadCheckpoint {
    reached: Arc<Notify>,
    resume: Arc<Notify>,
}

#[cfg(test)]
impl RoleLedgerReadCheckpoint {
    pub(super) fn new() -> Self {
        Self {
            reached: Arc::new(Notify::new()),
            resume: Arc::new(Notify::new()),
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
    static ROLE_LEDGER_READ_CHECKPOINT: RoleLedgerReadCheckpoint;
}

#[cfg(test)]
pub(super) async fn with_role_ledger_read_checkpoint<F>(
    checkpoint: RoleLedgerReadCheckpoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    ROLE_LEDGER_READ_CHECKPOINT.scope(checkpoint, future).await
}

#[cfg(test)]
async fn pause_after_causal_authority_query_for_test() {
    let checkpoint = ROLE_LEDGER_READ_CHECKPOINT.try_with(Clone::clone).ok();
    if let Some(checkpoint) = checkpoint {
        checkpoint.reached.notify_one();
        checkpoint.resume.notified().await;
    }
}

#[cfg(not(test))]
async fn pause_after_causal_authority_query_for_test() {}

#[cfg(test)]
#[derive(Clone)]
pub(super) struct PlanningEditTransactionCheckpoint {
    reached: Arc<Notify>,
}

#[cfg(test)]
impl PlanningEditTransactionCheckpoint {
    pub(super) fn new() -> Self {
        Self {
            reached: Arc::new(Notify::new()),
        }
    }

    pub(super) async fn reached(&self) {
        self.reached.notified().await;
    }
}

#[cfg(test)]
tokio::task_local! {
    static PLANNING_EDIT_TRANSACTION_CHECKPOINT: PlanningEditTransactionCheckpoint;
}

#[cfg(test)]
pub(super) async fn with_planning_edit_transaction_checkpoint<F>(
    checkpoint: PlanningEditTransactionCheckpoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    PLANNING_EDIT_TRANSACTION_CHECKPOINT
        .scope(checkpoint, future)
        .await
}

#[cfg(test)]
async fn pause_after_planning_edit_transaction_for_test() {
    let checkpoint = PLANNING_EDIT_TRANSACTION_CHECKPOINT
        .try_with(Clone::clone)
        .ok();
    if let Some(checkpoint) = checkpoint {
        checkpoint.reached.notify_one();
        std::future::pending::<()>().await;
    }
}

#[cfg(not(test))]
async fn pause_after_planning_edit_transaction_for_test() {}

#[cfg(test)]
#[derive(Clone)]
pub(super) struct CommitPointOfNoReturnCheckpoint {
    reached: Arc<Notify>,
    resume: Arc<Notify>,
}

#[cfg(test)]
impl CommitPointOfNoReturnCheckpoint {
    pub(super) fn new() -> Self {
        Self {
            reached: Arc::new(Notify::new()),
            resume: Arc::new(Notify::new()),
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
    static COMMIT_POINT_OF_NO_RETURN_CHECKPOINT: CommitPointOfNoReturnCheckpoint;
}

#[cfg(test)]
pub(super) async fn with_commit_point_of_no_return_checkpoint<F>(
    checkpoint: CommitPointOfNoReturnCheckpoint,
    future: F,
) -> F::Output
where
    F: std::future::Future,
{
    COMMIT_POINT_OF_NO_RETURN_CHECKPOINT
        .scope(checkpoint, future)
        .await
}

#[cfg(test)]
async fn pause_after_commit_point_of_no_return_for_test() {
    let checkpoint = COMMIT_POINT_OF_NO_RETURN_CHECKPOINT
        .try_with(Clone::clone)
        .ok();
    if let Some(checkpoint) = checkpoint {
        checkpoint.reached.notify_one();
        checkpoint.resume.notified().await;
    }
}

#[cfg(not(test))]
async fn pause_after_commit_point_of_no_return_for_test() {}

const BATCHED_CAUSAL_ALLOCATION_AUTHORITY_SQL: &str =
    "SELECT role.sequence, role.workspace_id, role.event_id,
            role.historical_allocation_cursor, role.historical_allocation_source,
            role.historical_allocation_event_sequence,
            core.event_id, core.incarnation, core.allocation_cursor,
            sequence_event.event_id,
            json_extract(sequence_event.fact_json, '$.workspace_cursor'),
            runtime.incarnation, materialization.payload_json,
            COUNT(history.cursor), MAX(history.cursor)
     FROM coordination_role_events AS role
     LEFT JOIN coordination_workspace_runtime AS runtime
       ON runtime.workspace_id = role.workspace_id
     LEFT JOIN coordination_events AS core
       ON role.historical_allocation_source = 'core'
      AND core.sequence = role.historical_allocation_event_sequence
      AND core.workspace_id = role.workspace_id
      AND core.incarnation = runtime.incarnation
      AND core.allocation_cursor IS NOT NULL
     LEFT JOIN coordination_sequence_events AS sequence_event
       ON role.historical_allocation_source = 'sequence'
      AND sequence_event.sequence = role.historical_allocation_event_sequence
      AND sequence_event.workspace_id = role.workspace_id
      AND sequence_event.kind = 'edited'
      AND json_array_length(sequence_event.fact_json, '$.allocated_paths') > 0
     LEFT JOIN coordination_role_events AS materialization
       ON role.historical_allocation_source = 'materialization'
      AND materialization.sequence = role.historical_allocation_event_sequence
      AND materialization.workspace_id = role.workspace_id
      AND materialization.command_kind = 'cycle_materialized'
     LEFT JOIN coordination_allocation_history AS history
       ON role.historical_allocation_source IN ('core', 'sequence')
      AND history.workspace_id = role.workspace_id
      AND history.incarnation = CASE role.historical_allocation_source
            WHEN 'core' THEN core.incarnation
            WHEN 'sequence' THEN runtime.incarnation
          END
      AND history.event_id = CASE role.historical_allocation_source
            WHEN 'core' THEN core.event_id
            WHEN 'sequence' THEN sequence_event.event_id
          END
     WHERE role.command_kind IN (
         'assignment_submitted',
         'planning_snapshot_returned_with_review',
         'planning_snapshot_accepted_with_review',
         'boundary_review_accepted',
         'direct_reopened'
     )
     GROUP BY role.sequence, role.workspace_id, role.event_id,
              role.historical_allocation_cursor, role.historical_allocation_source,
              role.historical_allocation_event_sequence,
              core.event_id, core.incarnation, core.allocation_cursor,
              sequence_event.event_id,
              json_extract(sequence_event.fact_json, '$.workspace_cursor'),
              runtime.incarnation, materialization.payload_json
     ORDER BY role.sequence";

async fn load_causal_allocation_authorities(
    connection: &Connection,
) -> Result<
    (
        HashMap<(WorkspaceId, EventId), WorkspaceAllocationCursor>,
        usize,
    ),
    LifecycleError,
> {
    #[cfg(test)]
    record_causal_allocation_authority_query_for_test();
    let mut rows = connection
        .sql_query(BATCHED_CAUSAL_ALLOCATION_AUTHORITY_SQL, Vec::<Value>::new())
        .await?;
    let mut authorities = HashMap::new();
    let mut row_count = 0_usize;
    while let Some(row) = rows.next().await? {
        row_count = row_count
            .checked_add(1)
            .ok_or_else(|| LifecycleError::Corrupt("role event count overflow".into()))?;
        let role_event_sequence = from_i64(row.get::<i64>(0)?)?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
        let role_event_id = EventId::parse(row.get::<String>(2)?)?;
        let cached_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(3)?)?;
        let source = HistoricalAllocationSource::parse(&row.get::<String>(4)?)?;
        let allocation_event_sequence = from_i64(row.get::<i64>(5)?)?;
        let history_count = from_i64(row.get::<i64>(13)?)?;
        let history_maximum = row
            .get::<Option<i64>>(14)?
            .map(WorkspaceAllocationCursor::from_sql)
            .transpose()?;
        let derived_cursor = match source {
            HistoricalAllocationSource::Core => {
                let event_id = row.get::<Option<String>>(6)?.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "historical core allocation event authority is missing".into(),
                    )
                })?;
                let _incarnation = row.get::<Option<String>>(7)?.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "historical core allocation event authority is missing".into(),
                    )
                })?;
                let cursor = row
                    .get::<Option<i64>>(8)?
                    .map(WorkspaceAllocationCursor::from_sql)
                    .transpose()?
                    .ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "historical core allocation event authority is missing".into(),
                        )
                    })?;
                validate_allocation_history_cursor(
                    &event_id,
                    history_count,
                    history_maximum,
                    cursor,
                )?;
                cursor
            }
            HistoricalAllocationSource::Sequence => {
                if allocation_event_sequence > role_event_sequence {
                    return Err(LifecycleError::Corrupt(
                        "historical sequence allocation occurs after its role event".into(),
                    ));
                }
                let event_id = row.get::<Option<String>>(9)?.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "historical sequence allocation event authority is missing".into(),
                    )
                })?;
                let cursor = row
                    .get::<Option<i64>>(10)?
                    .map(WorkspaceAllocationCursor::from_sql)
                    .transpose()?
                    .ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "historical sequence allocation event authority is missing".into(),
                        )
                    })?;
                let _incarnation = row.get::<Option<String>>(11)?.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "historical sequence allocation event authority is missing".into(),
                    )
                })?;
                validate_allocation_history_cursor(
                    &event_id,
                    history_count,
                    history_maximum,
                    cursor,
                )?;
                cursor
            }
            HistoricalAllocationSource::Materialization => {
                if allocation_event_sequence >= role_event_sequence {
                    return Err(LifecycleError::Corrupt(
                        "historical materialization allocation does not precede its role event"
                            .into(),
                    ));
                }
                let payload_json = row.get::<Option<String>>(12)?.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "historical materialization allocation authority is missing".into(),
                    )
                })?;
                let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
                let RoleEventPayload::CycleMaterialized { materialization } = payload else {
                    return Err(LifecycleError::Corrupt(
                        "historical materialization allocation authority has the wrong payload"
                            .into(),
                    ));
                };
                WorkspaceAllocationCursor::new(materialization.workspace_cursor())?
            }
        };
        if cached_cursor != derived_cursor {
            return Err(LifecycleError::Corrupt(format!(
                "historical allocation cursor cache {} differs from causal authority {}",
                cached_cursor.get(),
                derived_cursor.get()
            )));
        }
        if authorities
            .insert((workspace_id, role_event_id), derived_cursor)
            .is_some()
        {
            return Err(LifecycleError::Corrupt(
                "role event has duplicate historical allocation cursor authority".into(),
            ));
        }
    }
    pause_after_causal_authority_query_for_test().await;
    Ok((authorities, row_count))
}

#[cfg(test)]
pub(super) async fn read_role_events(
    database: &Database,
) -> Result<Vec<RoleLedgerEvent>, LifecycleError> {
    let mut connection = database.connect()?;
    let transaction = begin_deferred_read(&mut connection).await?;
    let result = decode_role_events_in_transaction(&transaction).await;
    finish_deferred_role_read(transaction, result).await
}

pub(super) async fn validate_role_ledger_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    decode_role_events_in_transaction(connection)
        .await
        .map(|_| ())
        .map_err(|error| CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: error.to_string(),
        })
}

pub(in crate::coordination) struct HistoricalSequenceAcceptance {
    pub(in crate::coordination) revision_id: DocumentRevisionId,
    pub(in crate::coordination) bound_generation: Option<u64>,
    pub(in crate::coordination) bound_revision_path: Option<super::path::RevisionPath>,
    pub(in crate::coordination) bound_sequence_digest: Option<String>,
}

enum HistoricalSequenceReviewBinding {
    Legacy,
    Reviewed(Option<planning_review_orchestration::SequenceReviewBinding>),
}

pub(in crate::coordination) async fn historical_sequence_acceptance_before(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    before_event_sequence: u64,
) -> Result<Option<HistoricalSequenceAcceptance>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE workspace_id = ? AND sequence < ?
               AND command_kind IN (
                   'planning_snapshot_accepted',
                   'planning_snapshot_accepted_with_review'
               )
             ORDER BY sequence",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(to_i64(before_event_sequence)?),
            ],
        )
        .await?;
    let mut latest = None;
    while let Some(row) = rows.next().await? {
        let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(0)?)?;
        let (snapshot, binding) = match payload {
            RoleEventPayload::PlanningSnapshotAccepted {
                candidate_snapshot, ..
            } => (candidate_snapshot, HistoricalSequenceReviewBinding::Legacy),
            RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision } => {
                let mut bindings = decision
                    .bindings
                    .sequence_candidates
                    .iter()
                    .filter(|binding| binding.sequence_path == *sequence_path);
                let binding = bindings.next().cloned();
                if bindings.next().is_some() {
                    return Err(LifecycleError::Corrupt(
                        "historical sequence acceptance repeats one sequence binding".into(),
                    ));
                }
                (
                    decision.candidate_snapshot.clone(),
                    HistoricalSequenceReviewBinding::Reviewed(binding),
                )
            }
            _ => {
                return Err(LifecycleError::Corrupt(
                    "historical sequence acceptance command decoded a different role event".into(),
                ));
            }
        };
        let Some(revision_id) = historical_snapshot_sequence_revision(
            connection,
            workspace_id,
            &snapshot,
            sequence_path,
        )
        .await?
        else {
            if matches!(binding, HistoricalSequenceReviewBinding::Reviewed(Some(_))) {
                return Err(LifecycleError::Corrupt(
                    "historical sequence review binding is absent from its immutable snapshot"
                        .into(),
                ));
            }
            continue;
        };
        if let HistoricalSequenceReviewBinding::Reviewed(binding) = binding {
            let binding = binding.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "historical reviewed sequence acceptance has no frozen candidate binding"
                        .into(),
                )
            })?;
            if binding.revision_id != revision_id {
                return Err(LifecycleError::Corrupt(
                    "historical sequence review binding selects a different snapshot revision"
                        .into(),
                ));
            }
            latest = Some(HistoricalSequenceAcceptance {
                revision_id,
                bound_generation: Some(binding.generation),
                bound_revision_path: Some(binding.revision_path),
                bound_sequence_digest: Some(binding.sequence_digest),
            });
        } else {
            latest = Some(HistoricalSequenceAcceptance {
                revision_id,
                bound_generation: None,
                bound_revision_path: None,
                bound_sequence_digest: None,
            });
        }
    }
    Ok(latest)
}

async fn historical_snapshot_sequence_revision(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_basis: &SnapshotBasis,
    sequence_path: &HierarchyPath,
) -> Result<Option<DocumentRevisionId>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_events
             WHERE workspace_id = ? AND kind = 'snapshot_published' ORDER BY sequence",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut matched = None;
    while let Some(row) = rows.next().await? {
        let payload = serde_json::from_str::<super::planning_store::PlanningEventPayload>(
            &row.get::<String>(0)?,
        )?;
        let super::planning_store::PlanningEventPayload::SnapshotPublished(snapshot) = payload
        else {
            return Err(LifecycleError::Corrupt(
                "snapshot publication row decoded a different planning event".into(),
            ));
        };
        if snapshot.workspace_id != *workspace_id || snapshot.snapshot_id != snapshot_basis.id {
            continue;
        }
        if snapshot.content_digest != snapshot_basis.digest {
            return Err(LifecycleError::Corrupt(
                "historical planning acceptance snapshot digest diverges".into(),
            ));
        }
        let mut selected = snapshot
            .revisions
            .into_iter()
            .filter(|(path, _)| path == sequence_path);
        let revision = selected.next().map(|(_, revision)| revision);
        if selected.next().is_some() {
            return Err(LifecycleError::Corrupt(
                "historical snapshot repeats one sequence revision".into(),
            ));
        }
        if matched.as_ref().is_some_and(|matched| matched != &revision) {
            return Err(LifecycleError::Corrupt(
                "historical planning acceptance has divergent immutable snapshot authority".into(),
            ));
        }
        matched = Some(revision);
    }
    matched.ok_or_else(|| {
        LifecycleError::Corrupt(
            "historical planning acceptance has no prior immutable snapshot authority".into(),
        )
    })
}

async fn finish_deferred_role_read<T>(
    transaction: turso::transaction::Transaction<'_>,
    result: Result<T, LifecycleError>,
) -> Result<T, LifecycleError> {
    match result {
        Ok(value) => {
            transaction.commit().await?;
            Ok(value)
        }
        Err(error) => {
            transaction.rollback().await?;
            Err(error)
        }
    }
}

async fn decode_role_events_in_transaction(
    connection: &Connection,
) -> Result<Vec<RoleLedgerEvent>, LifecycleError> {
    let (causal_allocation_authorities, authority_row_count) =
        load_causal_allocation_authorities(connection).await?;
    let mut rows = connection
        .sql_query(
            "SELECT role.sequence, role.event_id, role.workspace_sequence, role.workspace_id,
                    role.command_kind, role.subject_path, role.command_json, role.command_digest,
                    role.payload_json, role.historical_allocation_cursor
             FROM coordination_role_events AS role ORDER BY role.sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut events = Vec::new();
    let mut sequences = StrictRoleSequenceValidator::new();
    let mut authoritative_actions = Vec::<ActionRecord>::new();
    let mut current_review_receipts = BTreeMap::<String, String>::new();
    let mut checkout_assignments = BTreeMap::<AssignmentId, HistoricalCheckoutAssignment>::new();
    let mut historical_affordance_cursors = BTreeMap::<WorkspaceId, u64>::new();
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?)?;
        let workspace_sequence = from_i64(row.get::<i64>(2)?)?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(3)?)?;
        sequences
            .observe(sequence, &workspace_id, workspace_sequence)
            .map_err(LifecycleError::Corrupt)?;
        let event_id = EventId::parse(row.get::<String>(1)?)?;
        let command_kind = row.get::<String>(4)?;
        let subject_path = row.get::<String>(5)?;
        let command_json = row.get::<String>(6)?;
        let command_digest = row.get::<String>(7)?;
        if sha256::digest_hex(command_json.as_bytes()) != command_digest {
            return Err(LifecycleError::Corrupt(format!(
                "role command digest mismatch at sequence {sequence}"
            )));
        }
        let payload_json = row.get::<String>(8)?;
        if super::historical_parent_session::is_obsolete_event(&payload_json) {
            return Err(LifecycleError::Corrupt(format!(
                "obsolete P08 parent-session authority at sequence {sequence}"
            )));
        }
        let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
        let _historical_workspace_cursor_cache = from_i64(row.get::<i64>(9)?)?;
        match &payload {
            RoleEventPayload::AssignmentSubmitted { submission } => {
                require_exact_historical_workspace_cursor(
                    submission.complete_result.validate()?.workspace_cursor,
                    causal_allocation_authorities
                        .get(&(workspace_id.clone(), event_id.clone()))
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "role event has no historical allocation cursor authority".into(),
                            )
                        })?
                        .get(),
                )?;
            }
            RoleEventPayload::PlanningSnapshotReturnedWithReview { decision } => {
                require_exact_historical_workspace_cursor(
                    decision.result.workspace_cursor,
                    causal_allocation_authorities
                        .get(&(workspace_id.clone(), event_id.clone()))
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "role event has no historical allocation cursor authority".into(),
                            )
                        })?
                        .get(),
                )?;
            }
            RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision } => {
                require_exact_historical_workspace_cursor(
                    decision.result.workspace_cursor,
                    causal_allocation_authorities
                        .get(&(workspace_id.clone(), event_id.clone()))
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "role event has no historical allocation cursor authority".into(),
                            )
                        })?
                        .get(),
                )?;
            }
            RoleEventPayload::BoundaryReviewAccepted { decision } => {
                require_exact_historical_workspace_cursor(
                    decision.complete_result.validate()?.workspace_cursor,
                    causal_allocation_authorities
                        .get(&(workspace_id.clone(), event_id.clone()))
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "role event has no historical allocation cursor authority".into(),
                            )
                        })?
                        .get(),
                )?;
            }
            RoleEventPayload::DirectReopened { receipt, .. } => {
                receipt
                    .validate()
                    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
                require_exact_historical_workspace_cursor(
                    receipt.result().workspace_cursor,
                    causal_allocation_authorities
                        .get(&(workspace_id.clone(), event_id.clone()))
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "role event has no historical allocation cursor authority".into(),
                            )
                        })?
                        .get(),
                )?;
            }
            _ => {}
        }
        validate_historical_submission_receipt(
            &payload,
            &workspace_id,
            workspace_sequence,
            &authoritative_actions,
            &current_review_receipts,
            &checkout_assignments,
        )?;
        if let RoleEventPayload::CheckoutReceiptRecorded { receipt } = &payload {
            receipt.validate()?;
            if !authoritative_actions.contains(&receipt.selected_action)
                || !authoritative_actions.contains(&receipt.outcome_action)
            {
                return Err(LifecycleError::Corrupt(format!(
                    "checkout receipt action authority mismatch at sequence {sequence}"
                )));
            }
            validate_checkout_receipt_persisted_authority(
                connection,
                receipt,
                &checkout_assignments,
                &authoritative_actions,
                historical_affordance_cursors
                    .get(&workspace_id)
                    .copied()
                    .unwrap_or(0),
            )
            .await?;
        }
        if let Some((expected_kind, expected_path)) = payload.submission_event_relation() {
            let lookup = payload.submission_receipt_lookup().ok_or_else(|| {
                LifecycleError::Corrupt(format!(
                    "submission retry lookup is missing at sequence {sequence}"
                ))
            })?;
            if command_kind != expected_kind
                || subject_path != expected_path.to_string()
                || serde_json::to_string(&lookup)? != command_json
            {
                return Err(LifecycleError::Corrupt(format!(
                    "submission command and payload differ at sequence {sequence}"
                )));
            }
        } else if let Some(materialization) = payload.cycle_materialization_command() {
            if command_kind != "cycle_materialized"
                || subject_path != materialization.path.to_string()
                || serde_json::to_string(materialization)? != command_json
            {
                return Err(LifecycleError::Corrupt(format!(
                    "cycle materialization command and payload differ at sequence {sequence}"
                )));
            }
        } else if let Some((expected_kind, expected_subject)) = payload.issue_command_relation() {
            if command_kind != expected_kind
                || subject_path != expected_subject.to_string()
                || command_json != payload_json
            {
                return Err(LifecycleError::Corrupt(format!(
                    "issue role command and payload differ at sequence {sequence}"
                )));
            }
        } else if let Some(edit) = payload.sequence_edit_relation() {
            let command = serde_json::from_str::<serde_json::Value>(&command_json)?;
            let expected_path = edit.sequence_path.to_string();
            let expected_prior_generation = edit.generation.checked_sub(1).ok_or_else(|| {
                LifecycleError::Corrupt(format!(
                    "sequence edit generation is zero at sequence {sequence}"
                ))
            })?;
            if command_kind != "sequence_edited"
                || subject_path != expected_path
                || command.get("path").and_then(serde_json::Value::as_str)
                    != Some(expected_path.as_str())
                || command
                    .get("expected_generation")
                    .and_then(serde_json::Value::as_u64)
                    != Some(expected_prior_generation)
                || command.get("operations").is_none()
                || command
                    .get("document_command")
                    .is_some_and(|value| !value.is_null())
                    != edit.document_was_edited
            {
                return Err(LifecycleError::Corrupt(format!(
                    "sequence role command and payload differ at sequence {sequence}"
                )));
            }
        } else if let Some(command) = payload.direct_reopen_command() {
            let expected_subject = match &payload {
                RoleEventPayload::DirectReopened { receipt, .. } => receipt.result().path.as_str(),
                _ => unreachable!("direct reopen command relation owns its event variant"),
            };
            if command_kind != "direct_reopened"
                || subject_path != expected_subject
                || serde_json::to_string(&command)? != command_json
            {
                return Err(LifecycleError::Corrupt(format!(
                    "direct reopen command and payload differ at sequence {sequence}"
                )));
            }
        } else if let Some(command) = payload.checkout_receipt_command() {
            if command_kind != "checkout_receipt_recorded"
                || subject_path != command.request.scope().to_string()
                || serde_json::to_string(&command)? != command_json
            {
                return Err(LifecycleError::Corrupt(format!(
                    "checkout receipt command and payload differ at sequence {sequence}"
                )));
            }
        } else if command_json != payload_json {
            return Err(LifecycleError::Corrupt(format!(
                "role command and payload differ at sequence {sequence}"
            )));
        }
        if let RoleEventPayload::AssignmentCheckedOut {
            action,
            context,
            authority,
            review_prerequisites,
        } = &payload
        {
            validate_static_assignment_authority(action, context, authority)?;
            validate_historical_project_finalization_prerequisite(
                connection,
                &workspace_id,
                action,
                review_prerequisites.as_ref(),
            )
            .await?;
            let assignment_id = action.assignment_id.clone().ok_or_else(|| {
                LifecycleError::Corrupt(format!(
                    "assignment checkout has no assignment identity at sequence {sequence}"
                ))
            })?;
            let historical = HistoricalCheckoutAssignment {
                action: action.clone(),
                context: context.as_ref().clone(),
                authority: authority.as_ref().clone(),
                review_prerequisites: review_prerequisites.clone(),
            };
            if checkout_assignments
                .insert(assignment_id, historical)
                .is_some()
            {
                return Err(LifecycleError::Corrupt(format!(
                    "assignment checkout identity repeats at sequence {sequence}"
                )));
            }
        }
        if command_kind != "checkout_receipt_recorded" {
            let cursor = historical_affordance_cursors
                .entry(workspace_id.clone())
                .or_default();
            *cursor = cursor.checked_add(1).ok_or_else(|| {
                LifecycleError::Corrupt("historical checkout affordance cursor overflow".into())
            })?;
        }
        update_historical_review_receipts(&payload, &mut current_review_receipts);
        events.push(RoleLedgerEvent {
            #[cfg(test)]
            sequence,
            #[cfg(test)]
            event_id,
            #[cfg(test)]
            workspace_sequence,
            workspace_id,
            payload,
        });
        collect_role_payload_actions(&payload_json, &mut authoritative_actions)?;
    }
    if authority_row_count > events.len() {
        return Err(LifecycleError::Corrupt(
            "causal allocation authority rows exceed role event count".into(),
        ));
    }
    Ok(events)
}

async fn validate_historical_project_finalization_prerequisite(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    prerequisites: Option<&ActionPrerequisitesFact>,
) -> Result<(), LifecycleError> {
    if action.stage != LifecycleStage::ProjectReview {
        return Ok(());
    }
    let prerequisites = prerequisites.ok_or_else(|| {
        LifecycleError::Corrupt("project review has no frozen finalization prerequisite".into())
    })?;
    let mut finalizations = prerequisites
        .prerequisites
        .iter()
        .filter(|prerequisite| prerequisite.path == action.target_path.to_string());
    let finalization = finalizations.next().ok_or_else(|| {
        LifecycleError::Corrupt(
            "project review does not bind its exact project finalization receipt".into(),
        )
    })?;
    if finalizations.next().is_some() {
        return Err(LifecycleError::Corrupt(
            "project review binds multiple project finalization receipts".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_closure_events
             WHERE workspace_id = ? AND kind = 'project_finalized'
             ORDER BY sequence",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut matched = false;
    #[cfg(test)]
    let mut observed = false;
    while let Some(row) = rows.next().await? {
        #[cfg(test)]
        {
            observed = true;
        }
        let event = serde_json::from_str::<super::closure::ClosureEvent>(&row.get::<String>(0)?)?;
        let super::closure::ClosureEvent::ProjectFinalized(receipt) = event else {
            return Err(LifecycleError::Corrupt(
                "project-finalized closure row decoded a different event".into(),
            ));
        };
        if receipt.finalization_id == finalization.receipt_id
            && receipt.project_path == finalization.path
            && receipt.project_generation == finalization.generation
        {
            if matched {
                return Err(LifecycleError::Corrupt(
                    "project finalization receipt identity repeats".into(),
                ));
            }
            matched = true;
        }
    }
    if !matched {
        #[cfg(test)]
        if !observed {
            return Ok(());
        }
        return Err(LifecycleError::Corrupt(
            "project review finalization prerequisite has no exact closure receipt and Git span"
                .into(),
        ));
    }
    Ok(())
}

fn latest_historical_action<'a>(
    actions: &'a [ActionRecord],
    action_id: &str,
) -> Result<&'a ActionRecord, LifecycleError> {
    actions
        .iter()
        .rev()
        .find(|action| action.action_id == action_id)
        .ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "submission receipt action '{action_id}' has no prior ledger authority"
            ))
        })
}

fn historical_invalidated_rows(
    action_ids: &[String],
    active_action_id: Option<&str>,
    actions: &[ActionRecord],
    receipts: &BTreeMap<String, String>,
) -> Result<Vec<InvalidatedReviewView>, LifecycleError> {
    let mut rows = action_ids
        .iter()
        .map(|action_id| {
            let action = latest_historical_action(actions, action_id)?;
            Ok(InvalidatedReviewView {
                path: action.target_path.to_string(),
                action_generation: action.generation,
                action_id: action_id.clone(),
                receipt_id: receipts.get(action_id).cloned(),
                prior_state: if active_action_id == Some(action_id.as_str()) {
                    AssignmentStateInput::CheckedOut
                } else {
                    action.state.into()
                },
            })
        })
        .collect::<Result<Vec<_>, LifecycleError>>()?;
    rows.sort_by(|left, right| {
        HierarchyPath::parse(&left.path)
            .expect("historical action path was validated")
            .cmp(&HierarchyPath::parse(&right.path).expect("historical action path was validated"))
            .then_with(|| left.action_generation.cmp(&right.action_generation))
            .then_with(|| left.action_id.cmp(&right.action_id))
    });
    Ok(rows)
}

fn require_historical_receipt(
    artifact: &CanonicalSubmissionReceipt,
    expected: SubmissionReceipt,
) -> Result<(), LifecycleError> {
    artifact.require_exact(&expected)
}

fn validate_historical_boundary_changes_requested(
    correction: &BoundaryReviewChangesRequested,
    workspace_sequence: u64,
    actions: &[ActionRecord],
    receipts: &BTreeMap<String, String>,
    checkout_assignments: &BTreeMap<AssignmentId, HistoricalCheckoutAssignment>,
) -> Result<(), LifecycleError> {
    let assignment_id = correction.action.assignment_id.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("returned boundary action has no assignment".into())
    })?;
    let checkout = checkout_assignments.get(assignment_id).ok_or_else(|| {
        LifecycleError::Corrupt(
            "returned boundary action has no historical checkout authority".into(),
        )
    })?;
    let prerequisites = checkout.review_prerequisites.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt(
            "returned boundary action has no frozen historical prerequisites".into(),
        )
    })?;
    let git_evidence_digest = repository_basis_digest(&checkout.context.repository_basis)?;
    let expected_basis = BoundaryReviewBasis::freeze(
        correction.action.target_path.to_string(),
        correction.action.generation,
        prerequisites.prerequisites.clone(),
        git_evidence_digest.as_str(),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let mut expected_action = checkout.action.clone();
    expected_action.state = StoredAssignmentState::Returned;
    if prerequisites.path != correction.action.target_path.to_string()
        || prerequisites.action_generation != correction.action.generation
        || prerequisites.action_id != correction.action.action_id
        || correction.review_decision.basis != expected_basis
        || correction.action != expected_action
    {
        return Err(LifecycleError::Corrupt(
            "returned boundary decision differs from frozen historical authority".into(),
        ));
    }
    let invalidated = historical_invalidated_rows(
        &correction.invalidated_action_ids,
        Some(&correction.action.action_id),
        actions,
        receipts,
    )?;
    let reseeded = reseeded_action_rows_from_actions(&correction.replacement_actions);
    let review = ReviewReceiptView {
        kind: ReviewReceiptKind::Boundary,
        disposition: ReviewReceiptDisposition::ChangesRequested,
        frozen_basis_digest: correction.review_decision.basis.basis_digest.clone(),
        evidence_id: correction.review_decision.evidence_id.clone(),
        finding_ids: correction.review_decision.finding_ids.clone(),
        finding_targets: correction
            .review_decision
            .findings
            .iter()
            .map(|finding| format!("{}/g{}", finding.task_path, finding.task_generation))
            .collect(),
        invalidated: invalidated.clone(),
        reseeded: reseeded.clone(),
    };
    let expected = submission_receipt_from_action(
        &correction.action,
        SubmissionDisposition::ChangesRequested,
        AssignmentStateInput::CheckedOut,
        AssignmentStateInput::Returned,
        workspace_sequence,
        review,
        invalidated,
        reseeded,
    )?;
    require_historical_receipt(&correction.result.complete_result, expected)?;
    if correction.command.result_digest != correction.result.complete_result.result_digest {
        return Err(LifecycleError::Corrupt(
            "boundary changes command does not bind canonical receipt bytes".into(),
        ));
    }
    Ok(())
}

fn validate_historical_boundary_accepted(
    decision: &BoundaryReviewAccepted,
    workspace_id: &WorkspaceId,
    actions: &[ActionRecord],
    checkout_assignments: &BTreeMap<AssignmentId, HistoricalCheckoutAssignment>,
) -> Result<(), LifecycleError> {
    let prior = latest_historical_action(actions, &decision.action.action_id)?;
    let assignment_id = decision.action.assignment_id.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("accepted boundary action has no assignment".into())
    })?;
    let checkout = checkout_assignments.get(assignment_id).ok_or_else(|| {
        LifecycleError::Corrupt(
            "accepted boundary action has no historical checkout authority".into(),
        )
    })?;
    if checkout.action.action_id != decision.action.action_id
        || checkout.action.state != StoredAssignmentState::CheckedOut
        || !matches!(
            prior.state,
            StoredAssignmentState::CheckedOut | StoredAssignmentState::Completed
        )
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary action diverges from its historical checkout or completion".into(),
        ));
    }
    let prerequisites = checkout.review_prerequisites.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt(
            "accepted boundary action has no frozen historical prerequisites".into(),
        )
    })?;
    if prerequisites.path != decision.action.target_path.to_string()
        || prerequisites.action_generation != decision.action.generation
        || prerequisites.action_id != decision.action.action_id
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary prerequisites identify a different review action".into(),
        ));
    }
    let git_evidence_digest = repository_basis_digest(&checkout.context.repository_basis)?;
    let basis = BoundaryReviewBasis::freeze(
        decision.action.target_path.to_string(),
        decision.action.generation,
        prerequisites.prerequisites.clone(),
        git_evidence_digest.as_str(),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let receipt_id = sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:boundary-review-receipt:v1",
        workspace_id,
        &decision.action.action_id,
        &basis.basis_digest,
        &checkout.context.context_digest,
    ))?);
    let expected_decision = ReviewDecisionFact::new(
        decision.action.action_id.clone(),
        basis,
        ReviewDisposition::Accepted,
        receipt_id,
        checkout.context.context_digest.as_str(),
        Vec::new(),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let mut expected_action = prior.clone();
    expected_action.state = StoredAssignmentState::Accepted;
    if expected_action != decision.action || expected_decision != decision.review_decision {
        return Err(LifecycleError::Corrupt(
            "accepted boundary decision differs from frozen historical authority".into(),
        ));
    }
    let mut expected_derived = Vec::new();
    if decision.action.target_path.kind() == EntityKind::Task {
        let implementation = actions
            .iter()
            .rev()
            .find(|action| {
                action.workspace_id == *workspace_id
                    && action.target_path == decision.action.target_path
                    && action.generation == decision.action.generation
                    && action.action == StoredActionKind::Implement
                    && action.state == StoredAssignmentState::Completed
            })
            .ok_or_else(|| {
                LifecycleError::Corrupt(
                    "accepted task review has no historical completed implementation".into(),
                )
            })?;
        let mut accepted_implementation = implementation.clone();
        accepted_implementation.state = StoredAssignmentState::Accepted;
        expected_derived.push(accepted_implementation);
    }
    let expected_advance = if decision.action.stage == LifecycleStage::ProjectReview
        && decision.action.action == StoredActionKind::Review
        && decision.action.target_path.kind() == EntityKind::Project
    {
        let mut advance = required_workflow_advance(
            LifecycleStage::ProjectReview,
            TransitionTrigger::StageAccepted,
            WorkflowTransitionPredicate::ProjectBoundaryAccepted,
            decision.command.context_digest.clone(),
        )?;
        advance.decision_id.clear();
        Some(advance)
    } else {
        None
    };
    if expected_derived != decision.derived_actions
        || !lifecycle_advance_matches(
            decision.lifecycle_advance.as_ref(),
            expected_advance.as_ref(),
        )
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary effects differ from historical action authority".into(),
        ));
    }
    let expected = boundary_accepted_submission_receipt(
        prior,
        &decision.action,
        &decision.review_decision,
        decision.complete_result.validate()?.workspace_cursor,
    )?;
    require_historical_receipt(&decision.complete_result, expected)?;
    if decision.command.result_digest != decision.complete_result.result_digest {
        return Err(LifecycleError::Corrupt(
            "boundary acceptance command does not bind canonical receipt bytes".into(),
        ));
    }
    Ok(())
}

fn validate_historical_submission_receipt(
    payload: &RoleEventPayload,
    workspace_id: &WorkspaceId,
    workspace_sequence: u64,
    actions: &[ActionRecord],
    receipts: &BTreeMap<String, String>,
    checkout_assignments: &BTreeMap<AssignmentId, HistoricalCheckoutAssignment>,
) -> Result<(), LifecycleError> {
    match payload {
        RoleEventPayload::AssignmentSubmitted { submission } => {
            let checkout = submission
                .prior_action
                .assignment_id
                .as_ref()
                .and_then(|assignment_id| checkout_assignments.get(assignment_id))
                .ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "assignment submission has no frozen checkout authority".into(),
                    )
                })?;
            let latest = latest_historical_action(actions, &submission.action.action_id)?;
            if latest != &submission.prior_action
                || checkout.action.action_id != submission.action.action_id
                || submission.command.workspace_id != *workspace_id
                || submission.command.path != submission.action.target_path
                || submission.command.generation != submission.action.generation
                || submission.command.context_digest != checkout.context.context_digest
                || submission.command.incarnation != checkout.authority.target.incarnation
                || submission.command.result_digest != submission.complete_result.result_digest
            {
                return Err(LifecycleError::Corrupt(
                    "assignment submission diverges from frozen historical authority".into(),
                ));
            }
            let expected_request_digest = assignment_submission_request_digest(
                submission.command.disposition,
                submission.command.summary.as_deref(),
                submission.command.sprawl.as_ref(),
                submission.command.cleanup.as_ref(),
            )?;
            let expected_retry_key = assignment_submission_retry_key(
                workspace_id,
                &submission.command.incarnation,
                &submission.command.path,
                submission.command.generation,
                &submission.command.context_digest,
                &expected_request_digest,
            )?;
            if submission.command.request_digest != expected_request_digest
                || submission.command.retry_key != expected_retry_key
            {
                return Err(LifecycleError::Corrupt(
                    "assignment submission retry identity is inconsistent".into(),
                ));
            }
            let expected = simple_submission_receipt(
                &submission.prior_action,
                &submission.action,
                submission.command.disposition,
                submission.complete_result.validate()?.workspace_cursor,
                submission.command.cleanup_outcome.clone(),
            )?;
            submission.complete_result.require_exact(&expected)?;
        }
        RoleEventPayload::PlanningSnapshotReturnedWithReview { decision } => {
            let invalidated = historical_invalidated_rows(
                &decision.discarded_action_ids,
                Some(&decision.action.action_id),
                actions,
                receipts,
            )?;
            let reseeded = reseeded_action_rows_from_actions(
                &decision
                    .replacement_author
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            let review = ReviewReceiptView {
                kind: ReviewReceiptKind::Planning,
                disposition: ReviewReceiptDisposition::ChangesRequested,
                frozen_basis_digest: decision.bindings.snapshot_digest.as_str().to_owned(),
                evidence_id: decision.result.review_report.evidence_id.clone(),
                finding_ids: decision.result.review_report.finding_ids.clone(),
                finding_targets: decision
                    .bindings
                    .findings
                    .iter()
                    .map(|finding| {
                        format!("{}#{}", finding.revision_path, finding.section_id.as_str())
                    })
                    .collect(),
                invalidated: invalidated.clone(),
                reseeded: reseeded.clone(),
            };
            let expected = submission_receipt_from_action(
                &decision.action,
                SubmissionDisposition::ChangesRequested,
                AssignmentStateInput::CheckedOut,
                AssignmentStateInput::Returned,
                decision.result.workspace_cursor,
                review,
                invalidated,
                reseeded,
            )?;
            require_historical_receipt(&decision.result.complete_result, expected)?;
            if decision.command.result_digest != decision.result.complete_result.result_digest {
                return Err(LifecycleError::Corrupt(
                    "planning return command does not bind canonical receipt bytes".into(),
                ));
            }
        }
        RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision } => {
            let invalidated = historical_invalidated_rows(
                &decision.invalidated_action_ids,
                Some(&decision.action.action_id),
                actions,
                receipts,
            )?;
            let reseeded = reseeded_action_rows_from_actions(&decision.replacement_actions);
            let review = ReviewReceiptView {
                kind: ReviewReceiptKind::Planning,
                disposition: ReviewReceiptDisposition::Clean,
                frozen_basis_digest: decision.bindings.snapshot_digest.as_str().to_owned(),
                evidence_id: decision.result.review_report.evidence_id.clone(),
                finding_ids: decision.result.review_report.finding_ids.clone(),
                finding_targets: decision
                    .bindings
                    .findings
                    .iter()
                    .map(|finding| {
                        format!("{}#{}", finding.revision_path, finding.section_id.as_str())
                    })
                    .collect(),
                invalidated: invalidated.clone(),
                reseeded: reseeded.clone(),
            };
            let expected = submission_receipt_from_action(
                &decision.action,
                SubmissionDisposition::Accepted,
                AssignmentStateInput::CheckedOut,
                AssignmentStateInput::Accepted,
                decision.result.workspace_cursor,
                review,
                invalidated,
                reseeded,
            )?;
            require_historical_receipt(&decision.result.complete_result, expected).map_err(|_| {
                LifecycleError::Corrupt(
                    "planning promotion does not match its derived reconciliation or canonical submission receipt"
                        .into(),
                )
            })?;
            if decision.command.result_digest != decision.result.complete_result.result_digest {
                return Err(LifecycleError::Corrupt(
                    "planning acceptance command does not bind canonical receipt bytes".into(),
                ));
            }
        }
        RoleEventPayload::BoundaryReviewChangesRequested { correction } => {
            validate_historical_boundary_changes_requested(
                correction,
                workspace_sequence,
                actions,
                receipts,
                checkout_assignments,
            )?;
        }
        RoleEventPayload::BoundaryReviewAccepted { decision } => {
            validate_historical_boundary_accepted(
                decision,
                workspace_id,
                actions,
                checkout_assignments,
            )?;
        }
        _ => {}
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "canonical receipt reconstruction binds one action, transition, cursor, review, and ordered effects"
)]
fn submission_receipt_from_action(
    action: &ActionRecord,
    outcome: SubmissionDisposition,
    before: AssignmentStateInput,
    after: AssignmentStateInput,
    workspace_cursor: u64,
    review_receipt: ReviewReceiptView,
    invalidated: Vec<InvalidatedReviewView>,
    reseeded: Vec<ReseededActionView>,
) -> Result<SubmissionReceipt, LifecycleError> {
    Ok(SubmissionReceipt {
        operation: SubmittedOperation::Submitted,
        path: action.target_path.to_string(),
        generation: action.generation,
        assignment_id: action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("review receipt has no assignment".into()))?
            .to_string(),
        outcome,
        before: AssignmentStateView {
            role: action.role.into(),
            action: action.action.into(),
            stage: action.stage.into(),
            state: before,
        },
        after: AssignmentStateView {
            role: action.role.into(),
            action: action.action.into(),
            stage: action.stage.into(),
            state: after,
        },
        workspace_cursor,
        review_receipt: Some(review_receipt),
        cycle_cleanup: None,
        invalidated,
        reseeded,
        prompt_request: None,
    })
}

fn simple_submission_receipt(
    prior_action: &ActionRecord,
    action: &ActionRecord,
    outcome: SubmissionDisposition,
    workspace_cursor: u64,
    cycle_cleanup: Option<super::closure::CycleCleanupOutcome>,
) -> Result<SubmissionReceipt, LifecycleError> {
    if prior_action.action_id != action.action_id
        || prior_action.assignment_id != action.assignment_id
        || prior_action.workspace_id != action.workspace_id
        || prior_action.target_path != action.target_path
        || prior_action.generation != action.generation
    {
        return Err(LifecycleError::Corrupt(
            "assignment submission transition changes frozen identity".into(),
        ));
    }
    Ok(SubmissionReceipt {
        operation: SubmittedOperation::Submitted,
        path: action.target_path.to_string(),
        generation: action.generation,
        assignment_id: action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("submission has no assignment".into()))?
            .to_string(),
        outcome,
        before: AssignmentStateView {
            role: prior_action.role.into(),
            action: prior_action.action.into(),
            stage: prior_action.stage.into(),
            state: prior_action.state.into(),
        },
        after: AssignmentStateView {
            role: action.role.into(),
            action: action.action.into(),
            stage: action.stage.into(),
            state: action.state.into(),
        },
        workspace_cursor,
        review_receipt: None,
        cycle_cleanup,
        invalidated: Vec::new(),
        reseeded: Vec::new(),
        prompt_request: None,
    })
}

fn update_historical_review_receipts(
    payload: &RoleEventPayload,
    receipts: &mut BTreeMap<String, String>,
) {
    let invalidated = match payload {
        RoleEventPayload::AssignmentCheckedOut { action, .. } => {
            receipts.remove(&action.action_id);
            return;
        }
        RoleEventPayload::AssignmentTransitioned {
            invalidated_action_ids,
            review_decision,
            ..
        } => {
            if let Some(decision) = review_decision {
                receipts.insert(decision.action_id.clone(), decision.receipt_id.clone());
            }
            invalidated_action_ids.as_slice()
        }
        RoleEventPayload::AssignmentSubmitted { .. } => return,
        RoleEventPayload::BoundaryReviewChangesRequested { correction } => {
            for action_id in &correction.invalidated_action_ids {
                receipts.remove(action_id);
            }
            receipts.insert(
                correction.review_decision.action_id.clone(),
                correction.review_decision.receipt_id.clone(),
            );
            return;
        }
        RoleEventPayload::BoundaryReviewAccepted { decision } => {
            receipts.insert(
                decision.review_decision.action_id.clone(),
                decision.review_decision.receipt_id.clone(),
            );
            return;
        }
        RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision } => {
            decision.invalidated_action_ids.as_slice()
        }
        RoleEventPayload::PlanningSnapshotAccepted {
            invalidated_action_ids,
            ..
        }
        | RoleEventPayload::AcceptedReopened {
            invalidated_action_ids,
            ..
        } => invalidated_action_ids.as_slice(),
        _ => &[],
    };
    for action_id in invalidated {
        receipts.remove(action_id);
    }
}

fn collect_role_payload_actions(
    payload_json: &str,
    output: &mut Vec<ActionRecord>,
) -> Result<(), LifecycleError> {
    fn collect(value: &serde_json::Value, output: &mut Vec<ActionRecord>) {
        match value {
            serde_json::Value::Object(object) => {
                if object.contains_key("action_id")
                    && object.contains_key("workspace_id")
                    && object.contains_key("target_path")
                    && let Ok(action) = serde_json::from_value::<ActionRecord>(value.clone())
                    && !output.contains(&action)
                {
                    output.push(action);
                }
                for child in object.values() {
                    collect(child, output);
                }
            }
            serde_json::Value::Array(values) => {
                for child in values {
                    collect(child, output);
                }
            }
            _ => {}
        }
    }
    collect(&serde_json::from_str(payload_json)?, output);
    Ok(())
}

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(super) enum CheckoutReceiptTestCorruption {
    ResultDigest,
    AuthoritativeAction,
    RepositoryBasis,
    EligibilityDigest,
}

#[cfg(test)]
pub(super) async fn corrupt_latest_checkout_receipt_for_test(
    database: &Database,
    corruption: CheckoutReceiptTestCorruption,
) -> Result<(), LifecycleError> {
    let connection = database.connect()?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json FROM coordination_role_events
             WHERE command_kind = 'checkout_receipt_recorded'
             ORDER BY sequence DESC LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("test fixture has no checkout receipt to corrupt".into())
    })?;
    let sequence = row.get::<i64>(0)?;
    let mut payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(1)?)?;
    let RoleEventPayload::CheckoutReceiptRecorded { receipt } = &mut payload else {
        return Err(LifecycleError::Corrupt(
            "test fixture selected a non-checkout receipt event".into(),
        ));
    };
    match corruption {
        CheckoutReceiptTestCorruption::ResultDigest => {
            let mut result = serde_json::from_str::<serde_json::Value>(&receipt.result_json)?;
            result["checkout"]["disposition"] = serde_json::json!("existing");
            result["checkout"]["reason"] = serde_json::json!("active_assignment");
            receipt.result_json = serde_json::to_string(&result)?;
        }
        CheckoutReceiptTestCorruption::AuthoritativeAction => {
            receipt.outcome_action.action_id = "action-corrupt-authority".into();
        }
        CheckoutReceiptTestCorruption::RepositoryBasis => {
            let substituted = "0".repeat(40);
            receipt
                .result_authority
                .assignment
                .repository_basis
                .base_commit
                .clone_from(&substituted);
            let mut result = serde_json::from_str::<serde_json::Value>(&receipt.result_json)?;
            result["assignment"]["repository_basis"]["base_commit"] =
                serde_json::json!(substituted);
            let result = serde_json::from_value::<CoordinatorNextResult>(result)?;
            receipt.result_json = serde_json::to_string(&result)?;
        }
        CheckoutReceiptTestCorruption::EligibilityDigest => {
            let substituted = format!("sha256:{}", "e".repeat(64));
            let mut request = serde_json::to_value(&receipt.request.request)?;
            request["selection"]["eligibility_digest"] = serde_json::json!(substituted);
            receipt.request.request = serde_json::from_value(request)?;
            receipt.request_key = receipt.request.request_key()?;
        }
    }
    let command = receipt.command();
    let command_json = serde_json::to_string(&command)?;
    let payload_json = serde_json::to_string(&payload)?;
    let command_digest = sha256::digest_hex(command_json.as_bytes());
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await?;
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET command_json = ?, command_digest = ?, payload_json = ? WHERE sequence = ?",
            vec![
                Value::Text(command_json),
                Value::Text(command_digest),
                Value::Text(payload_json),
                Value::Integer(sequence),
            ],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn corrupt_latest_dependency_event_for_test(
    database: &Database,
) -> Result<(), LifecycleError> {
    let connection = database.connect()?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json
             FROM coordination_role_events
             WHERE command_kind = 'dependencies_edited'
             ORDER BY sequence DESC LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("test fixture has no dependency event to corrupt".into())
    })?;
    let sequence = from_i64(row.get::<i64>(0)?)?;
    let mut payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(1)?)?;
    let RoleEventPayload::DependenciesEdited { action } = &mut payload else {
        return Err(LifecycleError::Corrupt(
            "test fixture selected a non-dependency event".into(),
        ));
    };
    action.dependencies.push(action.target_path.clone());
    let payload_json = serde_json::to_string(&payload)?;
    let command_digest = sha256::digest_hex(payload_json.as_bytes());
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await?;
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET command_json = ?, payload_json = ?, command_digest = ?
             WHERE sequence = ?",
            vec![
                Value::Text(payload_json.clone()),
                Value::Text(payload_json),
                Value::Text(command_digest),
                Value::Integer(to_i64(sequence)?),
            ],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn corrupt_latest_structured_review_result_for_test(
    database: &Database,
) -> Result<(), LifecycleError> {
    let connection = database.connect()?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json
             FROM coordination_role_events
             WHERE command_kind IN (
                'planning_snapshot_returned_with_review',
                'planning_snapshot_accepted_with_review'
             ) ORDER BY sequence DESC LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("test fixture has no structured review event".into())
    })?;
    let sequence = from_i64(row.get::<i64>(0)?)?;
    let mut payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(1)?)?;
    let result = match &mut payload {
        RoleEventPayload::PlanningSnapshotReturnedWithReview { decision } => &mut decision.result,
        RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision } => &mut decision.result,
        _ => {
            return Err(LifecycleError::Corrupt(
                "test fixture selected a non-structured review event".into(),
            ));
        }
    };
    result.review_report.snapshot_id = PlanningSnapshotId::generate().to_string();
    let command_json = serde_json::to_string(
        &payload
            .submission_receipt_lookup()
            .expect("structured review test lookup"),
    )?;
    let payload_json = serde_json::to_string(&payload)?;
    let command_digest = sha256::digest_hex(command_json.as_bytes());
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await?;
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET command_json = ?, payload_json = ?, command_digest = ?
             WHERE sequence = ?",
            vec![
                Value::Text(command_json),
                Value::Text(payload_json),
                Value::Text(command_digest),
                Value::Integer(to_i64(sequence)?),
            ],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubmissionReceiptTestCorruption {
    NestedReceipt,
    CanonicalSubstitution,
    CoherentReviewDecisionSubstitution,
    HistoricalCursorSubstitution,
    OrderedRows,
    RowOmission,
}

#[cfg(test)]
pub(super) async fn corrupt_latest_submission_receipt_for_test(
    database: &Database,
    command_kind: &str,
    corruption: SubmissionReceiptTestCorruption,
) -> Result<(), LifecycleError> {
    let connection = database.connect()?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json FROM coordination_role_events
             WHERE command_kind = ? ORDER BY sequence DESC LIMIT 1",
            vec![Value::Text(command_kind.to_owned())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("test fixture has no submission receipt to corrupt".into())
    })?;
    let sequence = row.get::<i64>(0)?;
    let mut payload = serde_json::from_str::<serde_json::Value>(&row.get::<String>(1)?)?;
    let (artifact_path, command_path) = match command_kind {
        "assignment_submitted" => (
            ["submission", "complete_result"].as_slice(),
            ["submission", "command"].as_slice(),
        ),
        "planning_snapshot_returned_with_review" | "planning_snapshot_accepted_with_review" => (
            ["decision", "result", "complete_result"].as_slice(),
            ["decision", "command"].as_slice(),
        ),
        "boundary_review_changes_requested" => (
            ["correction", "result", "complete_result"].as_slice(),
            ["correction", "command"].as_slice(),
        ),
        "boundary_review_accepted" => (
            ["decision", "complete_result"].as_slice(),
            ["decision", "command"].as_slice(),
        ),
        _ => {
            return Err(LifecycleError::Corrupt(
                "test corruption selected a non-submission event".into(),
            ));
        }
    };
    let mut artifact = &mut payload;
    for segment in artifact_path {
        artifact = artifact.get_mut(*segment).ok_or_else(|| {
            LifecycleError::Corrupt("test submission artifact path is missing".into())
        })?;
    }
    let result_json = artifact
        .get("result_json")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| LifecycleError::Corrupt("test submission result JSON is missing".into()))?;
    let mut receipt = serde_json::from_str::<serde_json::Value>(result_json)?;
    let coherent_evidence_id = match corruption {
        SubmissionReceiptTestCorruption::NestedReceipt => {
            receipt["review_receipt"]["frozen_basis_digest"] =
                serde_json::json!(format!("sha256:{}", "e".repeat(64)));
            None
        }
        SubmissionReceiptTestCorruption::CanonicalSubstitution => {
            receipt["assignment_id"] = serde_json::json!(Uuid::now_v7().to_string());
            None
        }
        SubmissionReceiptTestCorruption::CoherentReviewDecisionSubstitution => {
            if command_kind != "boundary_review_accepted" {
                return Err(LifecycleError::Corrupt(
                    "coherent review substitution requires an accepted boundary receipt".into(),
                ));
            }
            let evidence_id = format!("coherent-substitution-{}", Uuid::now_v7());
            receipt["review_receipt"]["evidence_id"] =
                serde_json::Value::String(evidence_id.clone());
            Some(evidence_id)
        }
        SubmissionReceiptTestCorruption::HistoricalCursorSubstitution => {
            let cursor = receipt["workspace_cursor"].as_u64().ok_or_else(|| {
                LifecycleError::Corrupt("test receipt has no workspace cursor".into())
            })?;
            receipt["workspace_cursor"] = serde_json::json!(cursor.checked_add(1).ok_or_else(
                || LifecycleError::Corrupt("test receipt workspace cursor overflow".into()),
            )?);
            None
        }
        SubmissionReceiptTestCorruption::OrderedRows => {
            let rows = receipt["invalidated"].as_array_mut().ok_or_else(|| {
                LifecycleError::Corrupt("test receipt has no invalidated rows".into())
            })?;
            if rows.len() < 2 {
                return Err(LifecycleError::Corrupt(
                    "test receipt has too few rows to reorder".into(),
                ));
            }
            rows.reverse();
            receipt["review_receipt"]["invalidated"] = serde_json::Value::Array(rows.clone());
            None
        }
        SubmissionReceiptTestCorruption::RowOmission => {
            let rows = receipt["invalidated"].as_array_mut().ok_or_else(|| {
                LifecycleError::Corrupt("test receipt has no invalidated rows".into())
            })?;
            rows.pop()
                .ok_or_else(|| LifecycleError::Corrupt("test receipt has no row to omit".into()))?;
            receipt["review_receipt"]["invalidated"] = serde_json::Value::Array(rows.clone());
            None
        }
    };
    let result = serde_json::from_value::<SubmissionReceipt>(receipt)?;
    let result_json = serde_json::to_string(&result)?;
    let result_digest = sha256::digest_hex(result_json.as_bytes());
    artifact["result_json"] = serde_json::Value::String(result_json);
    artifact["result_digest"] = serde_json::Value::String(result_digest.clone());
    let mut command = &mut payload;
    for segment in command_path {
        command = command.get_mut(*segment).ok_or_else(|| {
            LifecycleError::Corrupt("test submission command path is missing".into())
        })?;
    }
    command["result_digest"] = serde_json::Value::String(result_digest);
    if let Some(evidence_id) = coherent_evidence_id {
        payload["decision"]["review_decision"]["evidence_id"] =
            serde_json::Value::String(evidence_id);
    }
    if corruption == SubmissionReceiptTestCorruption::HistoricalCursorSubstitution {
        let substituted_cursor = result.workspace_cursor;
        match command_kind {
            "planning_snapshot_returned_with_review" | "planning_snapshot_accepted_with_review" => {
                payload["decision"]["result"]["workspace_cursor"] =
                    serde_json::json!(substituted_cursor);
            }
            _ => {
                return Err(LifecycleError::Corrupt(
                    "historical cursor substitution requires a planning receipt".into(),
                ));
            }
        }
    }
    let payload = serde_json::from_value::<RoleEventPayload>(payload)?;
    let command_json = if let Some(lookup) = payload.submission_receipt_lookup() {
        serde_json::to_string(&lookup)?
    } else {
        return Err(LifecycleError::Corrupt(
            "test submission command relation is missing".into(),
        ));
    };
    let payload_json = serde_json::to_string(&payload)?;
    let command_digest = sha256::digest_hex(command_json.as_bytes());
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await?;
    if corruption == SubmissionReceiptTestCorruption::HistoricalCursorSubstitution {
        connection
            .sql_execute(
                "UPDATE coordination_role_events
                 SET historical_allocation_cursor = ?, command_json = ?,
                     command_digest = ?, payload_json = ? WHERE sequence = ?",
                vec![
                    Value::Integer(to_i64(result.workspace_cursor)?),
                    Value::Text(command_json),
                    Value::Text(command_digest),
                    Value::Text(payload_json),
                    Value::Integer(sequence),
                ],
            )
            .await?;
    } else {
        connection
            .sql_execute(
                "UPDATE coordination_role_events
                 SET command_json = ?, command_digest = ?, payload_json = ? WHERE sequence = ?",
                vec![
                    Value::Text(command_json),
                    Value::Text(command_digest),
                    Value::Text(payload_json),
                    Value::Integer(sequence),
                ],
            )
            .await?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn apply_role_events(
    connection: &Connection,
    events: Vec<RoleLedgerEvent>,
) -> Result<(), LifecycleError> {
    for event in events {
        apply_role_payload(
            connection,
            &event.workspace_id,
            &event.payload,
            &event.event_id,
            event.sequence,
            event.workspace_sequence,
        )
        .await?;
        connection
            .sql_execute(
                "INSERT INTO coordination_role_projection_metadata (
                    workspace_id, last_workspace_sequence, last_event_sequence
                 ) VALUES (?, ?, ?)
                 ON CONFLICT (workspace_id) DO UPDATE SET
                    last_workspace_sequence = excluded.last_workspace_sequence,
                    last_event_sequence = excluded.last_event_sequence",
                vec![
                    Value::Text(event.workspace_id.to_string()),
                    Value::Integer(to_i64(event.workspace_sequence)?),
                    Value::Integer(to_i64(event.sequence)?),
                ],
            )
            .await?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn apply_role_assignment_digests(
    connection: &Connection,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "UPDATE coordination_assignments
             SET context_digest = (
                SELECT context.context_digest
                FROM coordination_role_assignment_context context
                WHERE context.assignment_id = coordination_assignments.assignment_id
             )
             WHERE assignment_id IN (
                SELECT assignment_id FROM coordination_role_assignment_context
             )",
            Vec::<Value>::new(),
        )
        .await?;
    Ok(())
}

async fn query_workspace_runtime(
    connection: &Connection,
    query: &str,
    parameters: Vec<Value>,
) -> Result<Option<WorkspaceRuntime>, LifecycleError> {
    let mut rows = connection.sql_query(query, parameters).await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let runtime = WorkspaceRuntime {
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
        provenance_key: WorkspaceProvenanceKey::parse(row.get::<String>(1)?)?,
        incarnation: WorkspaceIncarnationId::parse(row.get::<String>(2)?)?,
        canonical_repository: CanonicalRepositoryRoot::normalize(row.get::<String>(3)?)?,
        _display_label: WorkspaceDisplayLabel::parse(row.get::<String>(4)?)?,
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "workspace authority lookup is ambiguous".into(),
        ));
    }
    if runtime.provenance_key
        != WorkspaceProvenanceKey::for_repository(&runtime.canonical_repository)
    {
        return Err(LifecycleError::Corrupt(
            "workspace provenance key does not bind its canonical repository".into(),
        ));
    }
    Ok(Some(runtime))
}

async fn workspace_runtime_by_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<WorkspaceRuntime, LifecycleError> {
    query_workspace_runtime(
        connection,
        "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                display_label
         FROM coordination_workspace_runtime
         WHERE workspace_id = ?
         LIMIT 2",
        vec![Value::Text(workspace_id.to_string())],
    )
    .await?
    .ok_or_else(|| LifecycleError::Corrupt("workspace runtime is missing".into()))
}

async fn actor_runtime_for_identity(
    connection: &Connection,
    provenance_key: &WorkspaceProvenanceKey,
    canonical_repository: &CanonicalRepositoryRoot,
) -> Result<WorkspaceRuntime, LifecycleError> {
    let runtime = query_workspace_runtime(
        connection,
        "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                display_label
         FROM coordination_workspace_runtime
         WHERE provenance_key = ? OR canonical_repository = ?
         ORDER BY workspace_id
         LIMIT 2",
        vec![
            Value::Text(provenance_key.as_str().to_owned()),
            Value::Text(canonical_repository.as_str().to_owned()),
        ],
    )
    .await?
    .ok_or_else(|| {
        LifecycleError::AuthorizationDenied(
            "caller repository has no active workspace mapping".into(),
        )
    })?;
    if runtime.provenance_key() != provenance_key
        || runtime.canonical_repository() != canonical_repository
    {
        return Err(LifecycleError::Corrupt(
            "caller workspace provenance identity is inconsistent".into(),
        ));
    }
    Ok(runtime)
}

fn frozen_workspace(runtime: &WorkspaceRuntime) -> FrozenWorkspaceAuthority {
    FrozenWorkspaceAuthority {
        workspace_id: runtime.workspace_id.clone(),
        incarnation: runtime.incarnation.clone(),
        provenance_key: runtime.provenance_key.clone(),
        canonical_repository: runtime.canonical_repository.clone(),
    }
}

async fn workspace_runtime_for_provenance(
    connection: &Connection,
    provenance_key: &WorkspaceProvenanceKey,
) -> Result<Option<WorkspaceRuntime>, LifecycleError> {
    query_workspace_runtime(
        connection,
        "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                display_label
         FROM coordination_workspace_runtime
         WHERE provenance_key = ?
         LIMIT 2",
        vec![Value::Text(provenance_key.as_str().to_owned())],
    )
    .await
}

async fn workspace_owns_project_in(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<bool, LifecycleError> {
    Ok(scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_entity_projection
         WHERE workspace_id = ? AND canonical_path = ? AND kind = 'project'
           AND archived = 0",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project_path.to_string()),
        ],
    )
    .await?
        == 1)
}

async fn execution_binding_for_runtime(
    connection: &Connection,
    runtime: &WorkspaceRuntime,
) -> Result<ProjectExecutionBinding, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT repository_id
             FROM coordination_repository_projection
             WHERE workspace_id = ? AND canonical_root = ?
             ORDER BY repository_id
             LIMIT 2",
            vec![
                Value::Text(runtime.workspace_id().to_string()),
                Value::Text(runtime.canonical_repository().as_str().to_owned()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("active execution workspace has no repository identity".into())
    })?;
    let repository_id = RepositoryId::parse(row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "active execution workspace has ambiguous repository identity".into(),
        ));
    }
    Ok(ProjectExecutionBinding {
        workspace_id: runtime.workspace_id().clone(),
        incarnation: runtime.incarnation_id().clone(),
        provenance_key: runtime.provenance_key().clone(),
        canonical_repository: runtime.canonical_repository().clone(),
        repository_id,
    })
}

async fn read_project_execution_binding(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<StoredProjectExecutionBinding, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT project_repository.execution_workspace_id,
                    project_repository.execution_incarnation,
                    project_repository.execution_provenance_key,
                    project_repository.repository_id
             FROM coordination_entity_projection entity
             JOIN coordination_project_repository_projection project_repository
               ON project_repository.project_entity_id = entity.entity_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = ?
               AND entity.kind = 'project' AND entity.archived = 0
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("started project has no execution binding".into())
    })?;
    let binding = StoredProjectExecutionBinding {
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
        incarnation: WorkspaceIncarnationId::parse(row.get::<String>(1)?)?,
        provenance_key: WorkspaceProvenanceKey::parse(row.get::<String>(2)?)?,
        repository_id: RepositoryId::parse(row.get::<String>(3)?)?,
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "started project has ambiguous execution binding".into(),
        ));
    }
    Ok(binding)
}

pub(super) fn direct_reseed_action_id(
    command: &NormalizedReopenCommand,
    action_id: &str,
) -> String {
    format!(
        "direct-action:{}",
        sha256::digest_hex(
            format!(
                "pisct:coordination:direct-reseed:v1:{}:{action_id}",
                command.command_digest()
            )
            .as_bytes()
        )
        .trim_start_matches("sha256:")
    )
}

fn direct_reopen_affected_paths(path: &HierarchyPath) -> BTreeSet<HierarchyPath> {
    let mut affected = BTreeSet::from([path.clone()]);
    let mut ancestor = path.parent();
    while let Some(path) = ancestor {
        if matches!(
            path.kind(),
            EntityKind::Cycle | EntityKind::Initiative | EntityKind::Project
        ) {
            affected.insert(path.clone());
        }
        ancestor = path.parent();
    }
    affected
}

fn direct_reopen_action_is_affected(
    workflow: &WorkflowDefinition,
    affected_paths: &BTreeSet<HierarchyPath>,
    target_path: &HierarchyPath,
    stage: WorkflowStage,
) -> bool {
    affected_paths.contains(target_path) && workflow.action_participates_in_direct_reopen(stage)
}

async fn reject_changed_direct_reopen_retry(
    connection: &Connection,
    lookup: &DirectReopenReceiptLookup,
    command: &NormalizedReopenCommand,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_direct_reopen_receipt_projection
         WHERE actor_workspace = ? AND target_workspace = ?
           AND target_incarnation = ?
           AND json_extract(command_json, '$.path') = ?
           AND json_extract(command_json, '$.expected_generation') = ?",
        vec![
            Value::Text(lookup.actor_workspace().to_string()),
            Value::Text(lookup.target_workspace().to_string()),
            Value::Text(lookup.target_incarnation().to_string()),
            Value::Text(command.path().to_string()),
            Value::Integer(to_i64(command.expected_generation())?),
        ],
    )
    .await?;
    if count == 0 {
        Ok(())
    } else {
        Err(LifecycleError::Reopen(
            ReopenModelError::CoordinationRejected,
        ))
    }
}

async fn direct_closed_generation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<u64, LifecycleError> {
    if path.kind() == EntityKind::Sequence {
        return scalar_u64(
            connection,
            "SELECT COALESCE(MAX(generation), 0)
             FROM coordination_sequence_candidate_projection
             WHERE workspace_id = ? AND sequence_path = ?
               AND review_status = 'accepted'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await;
    }
    let reopened_generation = scalar_u64(
        connection,
        "SELECT COALESCE(MAX(to_generation), 0)
         FROM coordination_direct_reopen_currentness_projection
         WHERE workspace_id = ? AND selected_path = ?
           AND selected_document_currentness = 'closed'",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(path.to_string()),
        ],
    )
    .await?;
    if reopened_generation != 0 {
        return Ok(reopened_generation);
    }
    scalar_u64(
        connection,
        "SELECT COALESCE(MAX(review_generation), 0)
         FROM coordination_review_receipt_projection
         WHERE workspace_id = ? AND review_path = ?
           AND disposition = 'accepted' AND current = 1",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(path.to_string()),
        ],
    )
    .await
}

async fn direct_reopen_planning_is_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<bool, LifecycleError> {
    Ok(scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_direct_reopen_currentness_projection AS reopened
         WHERE reopened.workspace_id = ? AND reopened.project_path = ?
           AND reopened.selected_document_currentness = 'current'
           AND NOT EXISTS (
               SELECT 1 FROM coordination_role_events AS accepted
               WHERE accepted.workspace_id = reopened.workspace_id
                 AND accepted.sequence > reopened.last_event_sequence
                 AND accepted.command_kind IN (
                     'planning_snapshot_accepted',
                     'planning_snapshot_accepted_with_review'
                 )
           )",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project_path.to_string()),
        ],
    )
    .await?
        == 0)
}

async fn active_direct_reopen_selected_path(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<HierarchyPath>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT selected_path
             FROM coordination_direct_reopen_currentness_projection
             WHERE workspace_id = ? AND project_path = ?
               AND selected_document_currentness = 'current'
             ORDER BY reopen_receipt_id LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let selected = HierarchyPath::parse(&row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "project has more than one current direct reopen".into(),
        ));
    }
    Ok(Some(selected))
}

async fn prepare_direct_reopen_receipt(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    actor_workspace: &WorkspaceProvenanceKey,
    runtime: &WorkspaceRuntime,
    command: NormalizedReopenCommand,
) -> Result<(StoredReopenReceipt, Vec<ActionRecord>), LifecycleError> {
    let path = command.path();
    let project = project_of(path);
    if scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_direct_reopen_currentness_projection
         WHERE workspace_id = ? AND project_path = ?
           AND selected_document_currentness = 'current'",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project.to_string()),
        ],
    )
    .await?
        != 0
    {
        return Err(ReopenModelError::ReopenUnavailable.into());
    }

    let affected_paths = direct_reopen_affected_paths(path);
    let mut opened_reconciliation = Vec::new();
    for ancestor in affected_paths.iter().filter(|candidate| *candidate != path) {
        opened_reconciliation.push(OpenedReconciliation::new(
            &ancestor.to_string(),
            direct_closed_generation(connection, workspace_id, ancestor).await?,
        )?);
    }

    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    let mut affected_actions = read_actions(connection, workspace_id, &project)
        .await?
        .into_iter()
        .filter(|action| {
            direct_reopen_action_is_affected(
                workflow,
                &affected_paths,
                &action.target_path,
                action.stage.into(),
            )
        })
        .collect::<Vec<_>>();
    affected_actions.sort_by(action_order);
    if affected_actions.is_empty() {
        return Err(ReopenModelError::ReopenUnavailable.into());
    }
    let affected_refs = affected_actions.iter().collect::<Vec<_>>();
    reject_nonterminal_operations(connection, &affected_refs).await?;

    let mut invalidated = Vec::with_capacity(affected_actions.len());
    let mut reseeded = Vec::with_capacity(affected_actions.len());
    let mut replacement_generations = BTreeMap::<(HierarchyPath, &'static str), u64>::new();
    for action in &affected_actions {
        let review_receipt =
            review_receipt_for_action_in_transaction(connection, workspace_id, &action.action_id)
                .await?;
        invalidated.push(InvalidatedReview::with_state(
            &action.target_path.to_string(),
            action.generation,
            &action.action_id,
            review_receipt.as_deref(),
            action.state.into(),
        )?);
        let generation_key = (action.target_path.clone(), action.action.as_str());
        let replacement_generation =
            if let Some(previous) = replacement_generations.get(&generation_key) {
                previous
                    .checked_add(1)
                    .ok_or(ReopenModelError::GenerationOverflow)?
            } else {
                next_action_generation(connection, workspace_id, &action.target_path, action.action)
                    .await?
            };
        replacement_generations.insert(generation_key, replacement_generation);
        reseeded.push(ReseededAction::new(
            &action.target_path.to_string(),
            replacement_generation,
            &direct_reseed_action_id(&command, &action.action_id),
            Vec::new(),
        )?);
    }
    if path.kind() != EntityKind::Sequence
        && !invalidated
            .iter()
            .any(|row| row.path() == path && row.receipt_id().is_some())
    {
        return Err(ReopenModelError::ReopenUnavailable.into());
    }

    let affected_text = affected_paths
        .iter()
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>();
    let mut retained_rows = connection
        .sql_query(
            "SELECT review_path FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND disposition = 'accepted' AND current = 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut retained = 0_u64;
    while let Some(row) = retained_rows.next().await? {
        if !affected_text.contains(&row.get::<String>(0)?) {
            retained = retained
                .checked_add(1)
                .ok_or(ReopenModelError::ValueTooLarge {
                    field: "retained_sibling_receipt_count",
                })?;
        }
    }
    let closure = SelectiveReopenClosure::close(
        &command,
        command
            .expected_generation()
            .checked_add(1)
            .ok_or(ReopenModelError::GenerationOverflow)?,
        workspace_allocation_cursor(connection, workspace_id)
            .await?
            .get(),
        opened_reconciliation,
        invalidated,
        reseeded,
        retained,
    )?;
    let receipt_id = format!(
        "direct-reopen:{}",
        sha256::digest_hex(
            format!(
                "pisct:coordination:direct-reopen-receipt:v1:{}:{}:{}:{}",
                actor_workspace,
                runtime.provenance_key(),
                runtime.incarnation_id(),
                command.command_digest()
            )
            .as_bytes()
        )
        .trim_start_matches("sha256:")
    );
    let receipt = StoredReopenReceipt::bind(
        &receipt_id,
        actor_workspace.clone(),
        runtime.provenance_key().clone(),
        runtime.incarnation_id().clone(),
        command,
        closure,
    )
    .map_err(LifecycleError::from)?;
    let mut replacement_actions = Vec::with_capacity(affected_actions.len());
    for original in affected_actions {
        let row = receipt
            .result()
            .reseeded_actions
            .iter()
            .find(|row| {
                direct_reseed_action_id(receipt.command(), &original.action_id) == row.action_id
            })
            .ok_or_else(|| {
                LifecycleError::Corrupt(
                    "direct reopen receipt omits its deterministic replacement action".into(),
                )
            })?;
        let mut replacement = original;
        replacement.action_id.clone_from(&row.action_id);
        replacement.generation = row.action_generation;
        replacement.state = StoredAssignmentState::Pending;
        replacement.assignment_id = None;
        replacement_actions.push(replacement);
    }
    Ok((receipt, replacement_actions))
}

impl CoordinationStore {
    pub(super) async fn direct_reopen(
        &self,
        actor_workspace: &WorkspaceProvenanceKey,
        workspace_id: &WorkspaceId,
        request: CoordinatorReopenRequest,
    ) -> Result<CoordinatorReopenResult, LifecycleError> {
        let command = NormalizedReopenCommand::normalize(request)?;
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PersistDirectReopen,
            MutationClassification::LifecycleDirectReopen,
        )
        .await?;
        let attempt = async {
            let runtime = workspace_runtime_by_id(&transaction, workspace_id).await?;
            let lookup = DirectReopenReceiptLookup::new(
                actor_workspace.clone(),
                runtime.provenance_key().clone(),
                runtime.incarnation_id().clone(),
                command.clone(),
            );
            if let Some(existing) =
                super::direct_reopen_storage::exact_receipt(&transaction, &lookup).await?
            {
                return Ok(existing.result().clone());
            }
            reject_changed_direct_reopen_retry(&transaction, &lookup, &command).await?;
            if direct_closed_generation(&transaction, workspace_id, command.path()).await?
                != command.expected_generation()
            {
                return Err(ReopenModelError::StaleGeneration.into());
            }
            let sequence_reopen = if command.path().kind() == EntityKind::Sequence {
                Some(Box::new(
                    super::sequence_storage::prepare_sequence_reopen(
                        &transaction,
                        workspace_id,
                        command.path(),
                        command.expected_generation(),
                    )
                    .await?,
                ))
            } else {
                None
            };
            let opened_stage =
                project_stage(&transaction, workspace_id, &project_of(command.path())).await?;
            let (receipt, replacement_actions) = prepare_direct_reopen_receipt(
                &transaction,
                workspace_id,
                actor_workspace,
                &runtime,
                command,
            )
            .await?;
            super::direct_reopen_storage::validate_for_append(&transaction, workspace_id, &receipt)
                .await?;
            let path = receipt.command().path().clone();
            let payload = RoleEventPayload::DirectReopened {
                receipt: Box::new(receipt.clone()),
                replacement_actions,
                apply_lifecycle: true,
                opened_stage,
                sequence_reopen,
            };
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "direct_reopened",
                &path,
                &lookup,
                &payload,
            )
            .await?;
            Ok(receipt.result().clone())
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the atomic persisted receipt seam is consumed by the T03 live direct-reopen transition"
        )
    )]
    pub(super) async fn persist_direct_reopen_receipt(
        &self,
        workspace_id: &WorkspaceId,
        receipt: StoredReopenReceipt,
    ) -> Result<StoredReopenReceipt, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PersistDirectReopen,
            MutationClassification::LifecycleDirectReopen,
        )
        .await?;
        let lookup = DirectReopenReceiptLookup::for_receipt(&receipt);
        if let Some(existing) =
            super::direct_reopen_storage::exact_receipt(&transaction, &lookup).await?
        {
            transaction.commit().await?;
            return Ok(existing);
        }
        super::direct_reopen_storage::validate_for_append(&transaction, workspace_id, &receipt)
            .await?;
        let path = receipt.command().path().clone();
        let payload = RoleEventPayload::DirectReopened {
            receipt: Box::new(receipt.clone()),
            replacement_actions: Vec::new(),
            apply_lifecycle: false,
            opened_stage: None,
            sequence_reopen: None,
        };
        append_role_event_in_transaction(
            &transaction,
            workspace_id,
            "direct_reopened",
            &path,
            &lookup,
            &payload,
        )
        .await?;
        transaction.commit().await?;
        Ok(receipt)
    }

    #[cfg(test)]
    pub(super) async fn advance_checkout_affordance_cursor_for_test(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
    ) -> Result<u64, LifecycleError> {
        let connection = self.database.connect()?;
        let action = latest_action(&connection, workspace_id, path).await?;
        let payload = RoleEventPayload::DependenciesEdited { action };
        self.append_role_event(
            workspace_id,
            "dependencies_edited",
            path,
            &payload,
            &payload,
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn invalidate_sequence_readiness_for_checkout_test(
        &self,
        workspace_id: &WorkspaceId,
        sequence_path: &HierarchyPath,
    ) -> Result<(), LifecycleError> {
        let _writer = self.writer.lock().await;
        let connection = self.database.connect()?;
        let changed = connection
            .sql_execute(
                "UPDATE coordination_sequence_candidate_projection
                 SET review_status = 'rejected'
                 WHERE workspace_id = ? AND sequence_path = ? AND review_status = 'accepted'",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence_path.to_string()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(LifecycleError::Corrupt(
                "test checkout interleaving did not change one sequence readiness fact".into(),
            ));
        }
        Ok(())
    }

    pub(super) async fn workspace_for_key(
        &self,
        workspace_key: &str,
    ) -> Result<Option<WorkspaceRuntime>, LifecycleError> {
        let provenance_key = WorkspaceProvenanceKey::parse(workspace_key.to_owned())?;
        self.workspace_for_provenance(&provenance_key).await
    }

    pub(super) async fn workspace_for_provenance(
        &self,
        provenance_key: &WorkspaceProvenanceKey,
    ) -> Result<Option<WorkspaceRuntime>, LifecycleError> {
        let connection = self.database.connect()?;
        let runtime = query_workspace_runtime(
            &connection,
            "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                    display_label
             FROM coordination_workspace_runtime
             WHERE provenance_key = ?
             LIMIT 2",
            vec![Value::Text(provenance_key.as_str().to_owned())],
        )
        .await?;
        if runtime
            .as_ref()
            .is_some_and(|runtime| runtime.provenance_key() != provenance_key)
        {
            return Err(LifecycleError::Corrupt(
                "workspace provenance lookup returned a different key".into(),
            ));
        }
        Ok(runtime)
    }

    pub(super) async fn workspace_for_repository(
        &self,
        canonical_repository: &str,
    ) -> Result<Option<WorkspaceRuntime>, LifecycleError> {
        let canonical_repository =
            CanonicalRepositoryRoot::normalize(canonical_repository.to_owned())?;
        let provenance_key = WorkspaceProvenanceKey::for_repository(&canonical_repository);
        self.workspace_for_identity(&provenance_key, &canonical_repository)
            .await
    }

    pub(super) async fn foreign_project_resolution(
        &self,
        actor_provenance: &WorkspaceProvenanceKey,
        project_path: &HierarchyPath,
    ) -> Result<ForeignProjectResolution, LifecycleError> {
        let connection = self.database.connect()?;
        let actor_runtime = query_workspace_runtime(
            &connection,
            "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                    display_label
             FROM coordination_workspace_runtime
             WHERE provenance_key = ?
             LIMIT 2",
            vec![Value::Text(actor_provenance.as_str().to_owned())],
        )
        .await?;
        let mut rows = connection
            .sql_query(
                "SELECT runtime.workspace_id, runtime.provenance_key, runtime.incarnation,
                    runtime.canonical_repository, runtime.display_label,
                    project_repository.execution_workspace_id,
                    project_repository.execution_incarnation
             FROM coordination_workspace_runtime runtime
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = runtime.workspace_id
             JOIN coordination_project_repository_projection project_repository
               ON project_repository.project_entity_id = entity.entity_id
             WHERE entity.canonical_path = ?
               AND entity.kind = 'project'
               AND entity.archived = 0
               AND project_repository.execution_provenance_key = ?
               AND runtime.provenance_key <> ?
             ORDER BY runtime.workspace_id
                ",
                vec![
                    Value::Text(project_path.to_string()),
                    Value::Text(actor_provenance.as_str().to_owned()),
                    Value::Text(actor_provenance.as_str().to_owned()),
                ],
            )
            .await?;
        let mut candidates = Vec::new();
        while let Some(row) = rows.next().await? {
            let owner = WorkspaceRuntime {
                workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
                provenance_key: WorkspaceProvenanceKey::parse(row.get::<String>(1)?)?,
                incarnation: WorkspaceIncarnationId::parse(row.get::<String>(2)?)?,
                canonical_repository: CanonicalRepositoryRoot::normalize(row.get::<String>(3)?)?,
                _display_label: WorkspaceDisplayLabel::parse(row.get::<String>(4)?)?,
            };
            if owner.provenance_key
                != WorkspaceProvenanceKey::for_repository(&owner.canonical_repository)
            {
                return Err(LifecycleError::Corrupt(
                    "foreign project owner provenance does not bind its repository".into(),
                ));
            }
            candidates.push((
                owner,
                WorkspaceId::parse(row.get::<String>(5)?)?,
                WorkspaceIncarnationId::parse(row.get::<String>(6)?)?,
            ));
        }
        if candidates.is_empty() {
            return Ok(ForeignProjectResolution::None);
        }
        let stale = actor_runtime.as_ref().is_none_or(|runtime| {
            candidates.iter().any(|(_, workspace_id, incarnation)| {
                runtime.workspace_id() != workspace_id || runtime.incarnation_id() != incarnation
            })
        });
        if stale {
            return Ok(ForeignProjectResolution::Stale {
                target: (candidates.len() == 1).then(|| candidates[0].0.provenance_key().clone()),
            });
        }
        if candidates.len() > 1 {
            return Ok(ForeignProjectResolution::Ambiguous);
        }
        Ok(ForeignProjectResolution::Exact(candidates.remove(0).0))
    }

    pub(super) async fn workspace_for_identity(
        &self,
        provenance_key: &WorkspaceProvenanceKey,
        canonical_repository: &CanonicalRepositoryRoot,
    ) -> Result<Option<WorkspaceRuntime>, LifecycleError> {
        let connection = self.database.connect()?;
        let runtime = query_workspace_runtime(
            &connection,
            "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                    display_label
             FROM coordination_workspace_runtime
             WHERE provenance_key = ? OR canonical_repository = ?
             ORDER BY workspace_id
             LIMIT 2",
            vec![
                Value::Text(provenance_key.as_str().to_owned()),
                Value::Text(canonical_repository.as_str().to_owned()),
            ],
        )
        .await?;
        if runtime.as_ref().is_some_and(|runtime| {
            runtime.provenance_key() != provenance_key
                || runtime.canonical_repository() != canonical_repository
        }) {
            return Err(LifecycleError::Corrupt(
                "workspace provenance key collides with a different canonical repository".into(),
            ));
        }
        Ok(runtime)
    }

    pub(super) async fn workspace_owns_project(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
    ) -> Result<bool, LifecycleError> {
        let connection = self.database.connect()?;
        workspace_owns_project_in(&connection, workspace_id, project_path).await
    }

    #[cfg(test)]
    pub(super) async fn start_project_lifecycle(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
    ) -> Result<u64, LifecycleError> {
        let connection = self.database.connect()?;
        let owner = workspace_runtime_by_id(&connection, workspace_id).await?;
        self.start_project_lifecycle_in(workspace_id, project_path, owner.provenance_key())
            .await
    }

    pub(super) async fn start_project_lifecycle_in(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
        execution_provenance: &WorkspaceProvenanceKey,
    ) -> Result<u64, LifecycleError> {
        if project_path.kind() != EntityKind::Project {
            return Err(LifecycleError::UnknownScope(project_path.clone()));
        }
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::StartProjectLifecycle,
            MutationClassification::LifecycleProjectStarted,
        )
        .await?;
        if !workspace_owns_project_in(&transaction, workspace_id, project_path).await? {
            return Err(LifecycleError::UnknownScope(project_path.clone()));
        }
        if project_stage(&transaction, workspace_id, project_path)
            .await?
            .is_some()
        {
            let frozen =
                read_project_execution_binding(&transaction, workspace_id, project_path).await?;
            if frozen.provenance_key != *execution_provenance {
                let active = workspace_runtime_for_provenance(&transaction, execution_provenance)
                    .await?
                    .is_some();
                return Err(LifecycleError::ExecutionWorkspaceChanged {
                    requested: execution_provenance.clone(),
                    active,
                });
            }
            let active = workspace_runtime_for_provenance(&transaction, execution_provenance)
                .await?
                .ok_or_else(|| {
                    LifecycleError::ExecutionWorkspaceStale(execution_provenance.clone())
                })?;
            let current = execution_binding_for_runtime(&transaction, &active).await?;
            if current.stored() != frozen {
                return Err(LifecycleError::ExecutionWorkspaceStale(
                    execution_provenance.clone(),
                ));
            }
            let cursor = role_cursor(&transaction, workspace_id).await?;
            transaction.commit().await?;
            return Ok(cursor);
        }
        let selected = workspace_runtime_for_provenance(&transaction, execution_provenance)
            .await?
            .ok_or_else(|| {
                LifecycleError::ExecutionWorkspaceUnavailable(execution_provenance.clone())
            })?;
        let execution = execution_binding_for_runtime(&transaction, &selected).await?;
        let snapshot =
            latest_published_snapshot_basis(&transaction, workspace_id, project_path).await?;
        let startup_predicate = if snapshot.is_some() {
            WorkflowTransitionPredicate::PublishedSnapshot
        } else {
            WorkflowTransitionPredicate::NoPublishedSnapshot
        };
        let stage =
            workflow_destination(None, TransitionTrigger::ProjectStarted, startup_predicate)?
                .ok_or_else(|| {
                    LifecycleError::Corrupt("project-start transition cannot stay unstarted".into())
                })?;
        let actions = match snapshot.as_ref() {
            Some(snapshot) => {
                let generation = next_action_generation(
                    &transaction,
                    workspace_id,
                    project_path,
                    StoredActionKind::Review,
                )
                .await?;
                vec![planning_review_action(
                    workspace_id,
                    project_path,
                    generation,
                    snapshot,
                )]
            }
            None => Vec::new(),
        };
        let payload = RoleEventPayload::ProjectStarted {
            decision_id: super::domain::LifecycleDecisionId::generate().to_string(),
            project_path: project_path.clone(),
            execution,
            stage,
            candidate_snapshot: snapshot,
            actions,
        };
        let cursor = append_role_event_in_transaction(
            &transaction,
            workspace_id,
            "project_started",
            project_path,
            &payload,
            &payload,
        )
        .await?;
        transaction.commit().await?;
        Ok(cursor)
    }

    pub(super) async fn open_planning_session(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
        actor_repository: &CanonicalRepositoryRoot,
        actor_worktree: &CanonicalRepositoryRoot,
    ) -> Result<PlanningSessionView, LifecycleError> {
        if project_path.kind() != EntityKind::Project {
            return Err(LifecycleError::UnknownScope(project_path.clone()));
        }
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PublishPlanningSnapshot,
            MutationClassification::LifecyclePlanningSnapshotProposed,
        )
        .await?;
        if let Some(current) =
            read_current_planning_session(&transaction, workspace_id, project_path).await?
        {
            let observed_basis =
                planning_repository_basis_digest(project_path, actor_repository, actor_worktree)?;
            if current.repository_basis_digest != observed_basis {
                return Err(LifecycleError::AuthorizationDenied(
                    "planning session belongs to a different repository worktree".into(),
                ));
            }
            require_current_planning_reopen_authority(
                &transaction,
                workspace_id,
                project_path,
                current.reopen_authority.as_deref(),
            )
            .await?;
            transaction.commit().await?;
            return Ok(current.view());
        }
        let stage = project_stage(&transaction, workspace_id, project_path)
            .await?
            .ok_or_else(|| LifecycleError::NotStarted(project_path.clone()))?;
        if stage == LifecycleStage::PlanningReview {
            return Err(LifecycleError::PlanningCandidateActive(
                project_path.clone(),
            ));
        }
        let reopen_authority = super::direct_reopen_storage::current_planning_reopen_authority(
            &transaction,
            workspace_id,
            project_path,
        )
        .await?;
        if stage == LifecycleStage::Complete && reopen_authority.is_none() {
            return Err(LifecycleError::ReplanningUnavailable(stage));
        }
        let mut reopen_rows = transaction
            .sql_query(
                "SELECT opened_stage
                 FROM coordination_direct_reopen_currentness_projection
                 WHERE workspace_id = ? AND project_path = ?
                   AND selected_document_currentness = 'current'
                 ORDER BY last_event_sequence DESC LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project_path.to_string()),
                ],
            )
            .await?;
        let reopened_stage = reopen_rows
            .next()
            .await?
            .map(|row| row.get::<Option<String>>(0))
            .transpose()?
            .flatten()
            .map(|stage| parse_stage(&stage))
            .transpose()?;
        if reopen_rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "project has more than one current direct reopen".into(),
            ));
        }
        let opened_stage = reopened_stage.unwrap_or(stage);
        let planning = planning_projection_state(&transaction, workspace_id, project_path).await?;
        let allocation_cursor = workspace_allocation_cursor(&transaction, workspace_id).await?;
        let repository_basis_digest =
            planning_repository_basis_digest(project_path, actor_repository, actor_worktree)?;
        let session_id = Uuid::now_v7().to_string();
        let generation = 1;
        let context_digest = planning_session_context(
            &session_id,
            project_path,
            generation,
            opened_stage,
            &repository_basis_digest,
            allocation_cursor,
            reopen_authority.as_ref(),
        );
        let session = PlanningSessionRecord {
            session_id,
            project_path: project_path.clone(),
            generation,
            context_digest,
            state: PlanningSessionStateInput::Drafting,
            opened_stage,
            accepted_snapshot: planning.accepted,
            candidate_snapshot: None,
            repository_basis_digest,
            allocation_cursor,
            reopen_authority: reopen_authority.map(Box::new),
        };
        let payload = RoleEventPayload::PlanningSessionRecorded {
            session: session.clone(),
        };
        append_role_event_in_transaction(
            &transaction,
            workspace_id,
            "planning_session_recorded",
            project_path,
            &payload,
            &payload,
        )
        .await?;
        transaction.commit().await?;
        Ok(session.view())
    }

    pub(super) async fn planning_session_view(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
    ) -> Result<Option<PlanningSessionView>, LifecycleError> {
        let connection = self.database.connect()?;
        Ok(
            read_current_authorized_planning_session(&connection, workspace_id, project_path)
                .await?
                .map(|session| session.view()),
        )
    }

    pub(super) async fn validate_planning_session_edit_authority(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
        target_path: &HierarchyPath,
        session_id: &str,
        generation: u64,
        context_digest: &ContextDigest,
    ) -> Result<(), LifecycleError> {
        let connection = self.database.connect()?;
        let session = read_current_planning_session(&connection, workspace_id, project_path)
            .await?
            .ok_or(LifecycleError::StaleContext)?;
        if session.session_id != session_id
            || session.generation != generation
            || session.context_digest != *context_digest
            || session.state != PlanningSessionStateInput::Drafting
        {
            return Err(LifecycleError::StaleContext);
        }
        require_current_planning_reopen_authority(
            &connection,
            workspace_id,
            project_path,
            session.reopen_authority.as_deref(),
        )
        .await?;
        if session
            .reopen_authority
            .as_ref()
            .is_some_and(|authority| !authority.allows(target_path))
        {
            return Err(LifecycleError::AuthorizationDenied(format!(
                "planning edit target '{target_path}' is outside the selected direct-reopen closure"
            )));
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "planning creation authority binds the full caller, session, and cursor guard"
    )]
    pub(super) async fn resolve_planning_create_authorization(
        &self,
        actor_provenance: &WorkspaceProvenanceKey,
        actor_repository: &CanonicalRepositoryRoot,
        actor_worktree: &CanonicalRepositoryRoot,
        target_workspace_id: &WorkspaceId,
        session_id: &str,
        project_path: &HierarchyPath,
        generation: u64,
        context: &ContextDigest,
        parent: &HierarchyPath,
        expected_cursor: WorkspaceAllocationCursor,
    ) -> Result<CoordinatorCreateAuthorization, LifecycleError> {
        let connection = self.database.connect()?;
        let actor_runtime = workspace_runtime_for_provenance(&connection, actor_provenance)
            .await?
            .ok_or_else(|| {
                LifecycleError::AuthorizationDenied("caller workspace is stale".into())
            })?;
        if actor_runtime.canonical_repository() != actor_repository {
            return Err(LifecycleError::AuthorizationDenied(
                "caller repository identity is stale".into(),
            ));
        }
        let target_runtime = workspace_runtime_by_id(&connection, target_workspace_id).await?;
        let session = read_current_planning_session(&connection, target_workspace_id, project_path)
            .await?
            .ok_or_else(|| {
                LifecycleError::AuthorizationDenied("planning session is not current".into())
            })?;
        if session.session_id != session_id
            || session.generation != generation
            || &session.context_digest != context
            || session.state != PlanningSessionStateInput::Drafting
            || session.repository_basis_digest
                != planning_repository_basis_digest(project_path, actor_repository, actor_worktree)?
        {
            return Err(LifecycleError::StaleContext);
        }
        require_current_planning_reopen_authority(
            &connection,
            target_workspace_id,
            project_path,
            session.reopen_authority.as_deref(),
        )
        .await?;
        if session.reopen_authority.is_some() {
            return Err(LifecycleError::AuthorizationDenied(
                "direct-reopen planning cannot allocate outside its selected closure".into(),
            ));
        }
        if parent != project_path && !parent.is_descendant_of(project_path) {
            return Err(LifecycleError::AuthorizationDenied(
                "submitted parent is outside the planning project".into(),
            ));
        }
        let current_cursor = workspace_allocation_cursor(&connection, target_workspace_id).await?;
        if current_cursor != expected_cursor || session.allocation_cursor > current_cursor {
            return Err(LifecycleError::StaleGeneration {
                expected: expected_cursor.get(),
                observed: current_cursor.get(),
            });
        }
        let target_project_id =
            active_entity_id(&connection, target_workspace_id, project_path).await?;
        let parent_entity_id = active_entity_id(&connection, target_workspace_id, parent).await?;
        let snapshot = session.accepted_snapshot.unwrap_or_else(|| SnapshotBasis {
            id: PlanningSnapshotId::generate(),
            digest: unpublished_planning_digest(),
        });
        let assignment_id = AssignmentId::generate();
        Ok(CoordinatorCreateAuthorization {
            planning_session_id: Some(session.session_id),
            frozen: FrozenCoordinatorAuthority {
                assignment_id,
                assignment_path: project_path.clone(),
                generation,
                role: CoordinationRole::Coordinator,
                action: "planning".into(),
                stage: LifecycleStage::AuthoredPlanning,
                actor: frozen_workspace(&actor_runtime),
                target: frozen_workspace(&target_runtime),
                target_project_id,
                authorized_scope_id: parent_entity_id.clone(),
                planning_snapshot_id: snapshot.id,
                planning_snapshot_digest: snapshot.digest,
                repository_basis_digest: session.repository_basis_digest,
                prompt_basis_digest: context.clone(),
            },
            context_digest: context.clone(),
            parent_path: parent.clone(),
            parent_entity_id,
            expected_cursor: current_cursor,
        })
    }

    pub(super) async fn planning_publication_blockers(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
    ) -> Result<Vec<String>, LifecycleError> {
        let connection = self.database.connect()?;
        planning_publication_blockers_in(&connection, workspace_id, project_path).await
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "planning submission binds workspace, session, and repository-worktree authority"
    )]
    pub(super) async fn withdraw_planning_candidate(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
        session_id: &str,
        generation: u64,
        context_digest: &ContextDigest,
        actor_repository: &CanonicalRepositoryRoot,
        actor_worktree: &CanonicalRepositoryRoot,
    ) -> Result<(PlanningSessionView, u64), LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::TransitionPlanningSnapshotReview,
            MutationClassification::LifecyclePlanningSnapshotReturned,
        )
        .await?;
        let attempt = async {
            let repository_basis =
                planning_repository_basis_digest(project_path, actor_repository, actor_worktree)?;
            if let Some(retry) = planning_session_submission_retry(
                &transaction,
                workspace_id,
                project_path,
                session_id,
                generation,
                context_digest,
                &repository_basis,
                PlanningSessionSubmitOutcome::WithdrawCandidate,
            )
            .await?
            {
                return Ok(retry);
            }
            let session =
                read_current_authorized_planning_session(&transaction, workspace_id, project_path)
                    .await?
                    .ok_or(LifecycleError::StaleContext)?;
            if session.session_id != session_id
                || session.generation != generation
                || session.context_digest != *context_digest
                || session.state != PlanningSessionStateInput::CandidateReview
                || session.repository_basis_digest != repository_basis
            {
                return Err(LifecycleError::StaleContext);
            }
            let planning =
                planning_projection_state(&transaction, workspace_id, project_path).await?;
            let candidate = planning.candidate.clone().ok_or_else(|| {
                LifecycleError::Corrupt("candidate-review session has no candidate".into())
            })?;
            let interrupted_stage = planning.interrupted_stage.ok_or_else(|| {
                LifecycleError::Corrupt("candidate-review session has no resume stage".into())
            })?;
            let mut reviews = read_actions(&transaction, workspace_id, project_path)
                .await?
                .into_iter()
                .filter(|action| {
                    action.stage == LifecycleStage::PlanningReview
                        && action.action == StoredActionKind::Review
                        && action.planning_snapshot_id.as_ref() == Some(&candidate.id)
                        && action.state == StoredAssignmentState::Pending
                        && action.assignment_id.is_none()
                })
                .collect::<Vec<_>>();
            if reviews.len() != 1 {
                return Err(LifecycleError::AuthorizationDenied(
                    "planning candidate is no longer an unreserved pending review".into(),
                ));
            }
            let mut review = reviews.pop().expect("length checked");
            let evidence = scalar_u64(
                &transaction,
                "SELECT COUNT(*) FROM coordination_planning_review_evidence
                 WHERE workspace_id = ? AND snapshot_id = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(candidate.id.to_string()),
                ],
            )
            .await?;
            let findings = scalar_u64(
                &transaction,
                "SELECT COUNT(*) FROM coordination_findings
                 WHERE workspace_id = ? AND snapshot_id = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(candidate.id.to_string()),
                ],
            )
            .await?;
            if evidence != 0 || findings != 0 {
                return Err(LifecycleError::AuthorizationDenied(
                    "planning candidate already has immutable review evidence".into(),
                ));
            }
            review.state = StoredAssignmentState::Returned;
            let discarded_action_ids = candidate_return_discarded_action_ids(
                &transaction,
                workspace_id,
                project_path,
                planning.accepted.as_ref(),
                &candidate,
            )
            .await?;
            let lifecycle_resume = planning_review_resume_advance(
                interrupted_stage,
                TransitionTrigger::PlanningReviewReturned,
                candidate_review_basis_digest(planning.accepted.as_ref(), &candidate, "returned"),
            )?;
            let payload = RoleEventPayload::PlanningSnapshotReturned {
                action: review,
                accepted_snapshot: planning.accepted,
                candidate_snapshot: candidate,
                interrupted_stage,
                discarded_action_ids,
                replacement_author: None,
                lifecycle_resume,
            };
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "planning_candidate_withdrawn",
                project_path,
                &payload,
                &payload,
            )
            .await?;
            let resumed = read_current_planning_session(&transaction, workspace_id, project_path)
                .await?
                .map(|value| value.view())
                .ok_or_else(|| {
                    LifecycleError::Corrupt("candidate withdrawal did not resume drafting".into())
                })?;
            let cursor = workspace_allocation_cursor(&transaction, workspace_id)
                .await?
                .get();
            Ok((resumed, cursor))
        }
        .await;
        match attempt {
            Ok(view) => {
                transaction.commit().await?;
                Ok(view)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "planning submission binds workspace, session, and repository-worktree authority"
    )]
    pub(super) async fn return_planning_session(
        &self,
        workspace_id: &WorkspaceId,
        project_path: &HierarchyPath,
        session_id: &str,
        generation: u64,
        context_digest: &ContextDigest,
        actor_repository: &CanonicalRepositoryRoot,
        actor_worktree: &CanonicalRepositoryRoot,
    ) -> Result<(PlanningSessionView, u64), LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_role_event_mutation(
            &mut connection,
            MutationClassification::LifecycleTransitioned,
        )
        .await?;
        let attempt = async {
            let repository_basis =
                planning_repository_basis_digest(project_path, actor_repository, actor_worktree)?;
            if let Some(retry) = planning_session_submission_retry(
                &transaction,
                workspace_id,
                project_path,
                session_id,
                generation,
                context_digest,
                &repository_basis,
                PlanningSessionSubmitOutcome::ReturnPlanningSession,
            )
            .await?
            {
                return Ok(retry);
            }
            let mut session =
                read_current_authorized_planning_session(&transaction, workspace_id, project_path)
                    .await?
                    .ok_or(LifecycleError::StaleContext)?;
            if session.session_id != session_id
                || session.generation != generation
                || session.context_digest != *context_digest
                || session.state != PlanningSessionStateInput::Drafting
                || session.repository_basis_digest != repository_basis
            {
                return Err(LifecycleError::StaleContext);
            }
            let archived_paths = session_allocated_paths(
                &transaction,
                workspace_id,
                project_path,
                session.allocation_cursor,
            )
            .await?;
            let observed_stage = project_stage(&transaction, workspace_id, project_path)
                .await?
                .ok_or_else(|| LifecycleError::NotStarted(project_path.clone()))?;
            let lifecycle_resume =
                (observed_stage != session.opened_stage).then(|| LifecycleAdvance {
                    decision_id: super::domain::LifecycleDecisionId::generate().to_string(),
                    from: observed_stage,
                    to: session.opened_stage,
                    basis_digest: planning_session_return_basis(&session, &archived_paths),
                });
            session.state = PlanningSessionStateInput::Returned;
            let returned = session.view();
            let payload = RoleEventPayload::PlanningSessionReturned {
                session,
                archived_paths,
                lifecycle_resume,
            };
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "planning_session_returned",
                project_path,
                &payload,
                &payload,
            )
            .await?;
            let cursor = workspace_allocation_cursor(&transaction, workspace_id)
                .await?
                .get();
            Ok((returned, cursor))
        }
        .await;
        match attempt {
            Ok(view) => {
                transaction.commit().await?;
                Ok(view)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    pub(super) async fn publish_planning_candidate(
        &self,
        command: NormalizedPublishSnapshot,
        session_id: &str,
        generation: u64,
        context_digest: &ContextDigest,
        repository_basis_digest: &ContentDigest,
    ) -> Result<CommandResult, LifecycleError> {
        self.publish_planning_snapshot_inner(
            command,
            PlanningPublicationGuard {
                session_id,
                generation,
                context_digest,
                repository_basis_digest,
            },
        )
        .await
    }
}

#[derive(Clone, Copy)]
struct PlanningPublicationGuard<'a> {
    session_id: &'a str,
    generation: u64,
    context_digest: &'a ContextDigest,
    repository_basis_digest: &'a ContentDigest,
}

async fn planning_publication_blockers_in(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Vec<String>, LifecycleError> {
    let mut blockers = Vec::new();
    let mut rows = connection
        .sql_query(
            "SELECT target_path, generation, state
                 FROM coordination_action_projection
                 WHERE workspace_id = ? AND project_path = ?
                   AND state IN ('checked_out', 'blocked')
                   AND invalidated_sequence IS NULL
                 ORDER BY target_path, generation, state",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        blockers.push(format!(
            "assignment:{}:{}:{}",
            row.get::<String>(0)?,
            from_i64(row.get::<i64>(1)?)?,
            row.get::<String>(2)?
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT reservation.active_assignment_id
                 FROM coordination_git_worktrees reservation
                 JOIN coordination_assignments assignment
                   ON assignment.assignment_id = reservation.active_assignment_id
                 WHERE assignment.workspace_id = ?
                   AND assignment.target_path LIKE ?
                   AND reservation.active_assignment_id IS NOT NULL
                 ORDER BY reservation.active_assignment_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(format!("{}%", project_path)),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        blockers.push(format!("reservation:{}", row.get::<String>(0)?));
    }
    let mut rows = connection
        .sql_query(
            "SELECT operation_id, operation_kind, state
                 FROM coordination_git_operations
                 WHERE workspace_id = ? AND project_path = ?
                   AND state IN ('prepared', 'git_committed', 'external_applied')
                 ORDER BY operation_kind, operation_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        blockers.push(format!(
            "git_operation:{}:{}:{}",
            row.get::<String>(1)?,
            row.get::<String>(0)?,
            row.get::<String>(2)?
        ));
    }
    blockers.sort();
    blockers.dedup();
    Ok(blockers)
}

async fn planning_publication_command_receipt_exists(
    connection: &Connection,
    command: &NormalizedCommand,
) -> Result<bool, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_command_receipts
             WHERE workspace_id = ? AND command_id = ? LIMIT 1",
            vec![
                Value::Text(command.workspace_id().to_string()),
                Value::Text(command.command_id().to_string()),
            ],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

async fn session_allocated_paths(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    opened_cursor: WorkspaceAllocationCursor,
) -> Result<Vec<HierarchyPath>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT history.canonical_path
             FROM coordination_allocation_history history
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = history.workspace_id
              AND entity.canonical_path = history.canonical_path
             WHERE history.workspace_id = ? AND history.cursor > ?
               AND history.disposition = 'active' AND entity.archived = 0
               AND history.canonical_path LIKE ?
             ORDER BY history.cursor, history.canonical_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(to_i64(opened_cursor.get())?),
                Value::Text(format!("{project_path}/%")),
            ],
        )
        .await?;
    let mut paths = Vec::new();
    while let Some(row) = rows.next().await? {
        paths.push(HierarchyPath::parse(&row.get::<String>(0)?)?);
    }
    Ok(paths)
}

#[derive(Debug)]
struct PlanningReturnArchiveTarget {
    document_id: DocumentId,
    section_count: u64,
}

async fn planning_return_archive_target(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<PlanningReturnArchiveTarget, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT document.document_id, COUNT(section.section_id),
                    (SELECT COUNT(*) FROM coordination_document_sections all_sections
                     WHERE all_sections.document_id = document.document_id)
             FROM coordination_entity_projection entity
             JOIN coordination_document_projection document
               ON document.workspace_id = entity.workspace_id
              AND document.entity_id = entity.entity_id
             LEFT JOIN coordination_document_sections section
               ON section.workspace_id = document.workspace_id
              AND section.document_id = document.document_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = ?
               AND entity.archived = 0
             GROUP BY document.document_id
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt(format!(
            "planning return path '{path}' has no exact mutable document source"
        ))
    })?;
    let section_count = from_i64(row.get::<i64>(1)?)?;
    let all_workspace_section_count = from_i64(row.get::<i64>(2)?)?;
    if section_count != all_workspace_section_count {
        return Err(LifecycleError::Corrupt(format!(
            "planning return path '{path}' has sections outside its exact workspace source"
        )));
    }
    let target = PlanningReturnArchiveTarget {
        document_id: DocumentId::parse(row.get::<String>(0)?)?,
        section_count,
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(format!(
            "planning return path '{path}' has an ambiguous mutable document source"
        )));
    }
    Ok(target)
}

fn planning_session_return_basis(
    session: &PlanningSessionRecord,
    archived_paths: &[HierarchyPath],
) -> ContextDigest {
    let framed = serde_json::to_vec(&(
        "pisct:planning-session-return:v1",
        &session.session_id,
        session.generation,
        &session.context_digest,
        archived_paths,
    ))
    .expect("planning session return basis is serializable");
    ContextDigest::parse(sha256::digest_hex(&framed)).expect("sha256 helper emits a digest")
}

impl CoordinationStore {
    async fn publish_planning_snapshot_inner(
        &self,
        command: NormalizedPublishSnapshot,
        planning_guard: PlanningPublicationGuard<'_>,
    ) -> Result<CommandResult, LifecycleError> {
        let workspace_id = command.workspace_id().clone();
        let project_path = command.scope().clone();
        let normalized = NormalizedCommand::PublishSnapshot(command);
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PublishPlanningSnapshot,
            MutationClassification::LifecyclePlanningSnapshotProposed,
        )
        .await?;
        let attempt = async {
            let mut guarded_session =
                read_current_planning_session(&transaction, &workspace_id, &project_path)
                    .await?
                    .ok_or(LifecycleError::StaleContext)?;
            if guarded_session.session_id != planning_guard.session_id
                || guarded_session.generation != planning_guard.generation
                || guarded_session.context_digest != *planning_guard.context_digest
                || guarded_session.repository_basis_digest
                    != *planning_guard.repository_basis_digest
                || !matches!(
                    guarded_session.state,
                    PlanningSessionStateInput::Drafting
                        | PlanningSessionStateInput::CandidateReview
                )
            {
                return Err(LifecycleError::StaleContext);
            }
            if guarded_session.state == PlanningSessionStateInput::Drafting {
                let blockers =
                    planning_publication_blockers_in(&transaction, &workspace_id, &project_path)
                        .await?;
                if !blockers.is_empty() {
                    return Err(LifecycleError::AuthorizationDenied(format!(
                        "planning publication requires project quiescence: {}",
                        blockers.join(", ")
                    )));
                }
            }
            let interrupted_stage =
                project_stage(&transaction, &workspace_id, &project_path).await?;
            let planning_state = match interrupted_stage {
                Some(_) => Some(
                    planning_projection_state(&transaction, &workspace_id, &project_path).await?,
                ),
                None => None,
            };
            if let Some(stage) = interrupted_stage
                && !matches!(
                    stage,
                    LifecycleStage::AuthoredPlanning
                        | LifecycleStage::PlanningReview
                        | LifecycleStage::Implementation
                )
            {
                return Err(LifecycleError::ReplanningUnavailable(stage));
            }
            if guarded_session.state == PlanningSessionStateInput::CandidateReview
                && !planning_publication_command_receipt_exists(&transaction, &normalized).await?
            {
                return Err(LifecycleError::PlanningCandidateActive(
                    project_path.clone(),
                ));
            }
            let result = execute_in_transaction(&transaction, &normalized).await?;
            let (candidate_id, candidate_digest) =
                published_snapshot_for_result(&transaction, &result).await?;
            let candidate_snapshot = SnapshotBasis {
                id: candidate_id,
                digest: candidate_digest,
            };
            require_planning_candidate_within_reopen_authority(
                &transaction,
                &workspace_id,
                &project_path,
                &guarded_session,
                &candidate_snapshot,
            )
            .await?;
            if guarded_session.state == PlanningSessionStateInput::CandidateReview {
                if guarded_session.candidate_snapshot.as_ref() == Some(&candidate_snapshot) {
                    return Ok(result);
                }
                return Err(LifecycleError::PlanningCandidateActive(
                    project_path.clone(),
                ));
            }
            let Some(interrupted_stage) = interrupted_stage else {
                return Ok(result);
            };
            let planning_state = planning_state.ok_or_else(|| {
                LifecycleError::Corrupt("started project has no planning projection".into())
            })?;
            if let Some(existing) = planning_state.candidate.as_ref() {
                if existing == &candidate_snapshot
                    && snapshot_was_published_by_event(
                        &transaction,
                        &workspace_id,
                        &candidate_snapshot,
                        result.event().sequence(),
                    )
                    .await?
                {
                    return Ok(result);
                }
                return Err(LifecycleError::PlanningCandidateActive(
                    project_path.clone(),
                ));
            }
            if planning_state.accepted.as_ref() == Some(&candidate_snapshot) {
                return Ok(result);
            }
            let (planning_review, lifecycle_advance) = match interrupted_stage {
                LifecycleStage::AuthoredPlanning => {
                    let generation = next_action_generation(
                        &transaction,
                        &workspace_id,
                        &project_path,
                        StoredActionKind::Review,
                    )
                    .await?;
                    let review = planning_review_action(
                        &workspace_id,
                        &project_path,
                        generation,
                        &candidate_snapshot,
                    );
                    let advance = required_workflow_advance(
                        LifecycleStage::AuthoredPlanning,
                        TransitionTrigger::AuthoringCompleted,
                        WorkflowTransitionPredicate::CandidatePublished,
                        candidate_review_basis_digest(None, &candidate_snapshot, "published"),
                    )?;
                    (Some(review), Some(advance))
                }
                LifecycleStage::Implementation => {
                    let accepted = planning_state.accepted.as_ref().ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "implementation project has no accepted planning snapshot".into(),
                        )
                    })?;
                    let (review, advance) = planning_candidate_review_contract(
                        &transaction,
                        &workspace_id,
                        &project_path,
                        accepted,
                        &candidate_snapshot,
                    )
                    .await?;
                    (Some(review), Some(advance))
                }
                _ => {
                    return Err(LifecycleError::ReplanningUnavailable(interrupted_stage));
                }
            };
            let payload = RoleEventPayload::PlanningSnapshotProposed {
                project_path: project_path.clone(),
                accepted_snapshot: planning_state.accepted,
                candidate_snapshot: candidate_snapshot.clone(),
                interrupted_stage,
                planning_review,
                lifecycle_advance,
            };
            append_role_event_in_transaction(
                &transaction,
                &workspace_id,
                "planning_snapshot_proposed",
                &project_path,
                &payload,
                &payload,
            )
            .await?;
            guarded_session.state = PlanningSessionStateInput::CandidateReview;
            guarded_session.candidate_snapshot = Some(candidate_snapshot);
            let session_payload = RoleEventPayload::PlanningSessionRecorded {
                session: guarded_session,
            };
            append_role_event_in_transaction(
                &transaction,
                &workspace_id,
                "planning_session_recorded",
                &project_path,
                &session_payload,
                &session_payload,
            )
            .await?;
            Ok(result)
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    #[cfg(test)]
    pub(super) async fn next_action(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<ActionRecord, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        let result = async {
            let project = project_of(scope);
            let stage = project_stage(&transaction, workspace_id, &project)
                .await?
                .ok_or_else(|| LifecycleError::NotStarted(project.clone()))?;
            let current =
                current_validated_dependency_state(&transaction, workspace_id, &project).await?;
            let accepted_reviews =
                current_accepted_review_generations(&transaction, workspace_id, &project).await?;
            let direct_reopen_planning_accepted =
                direct_reopen_planning_is_accepted(&transaction, workspace_id, &project).await?;
            let mut actions = current
                .actions
                .iter()
                .filter(|action| {
                    action.target_path == *scope || action.target_path.is_descendant_of(scope)
                })
                .cloned()
                .collect::<Vec<_>>();
            if let Some(existing) = actions
                .iter()
                .filter(|action| {
                    action_is_current_for_project_stage(stage, action.stage)
                        && matches!(
                            action.state,
                            StoredAssignmentState::CheckedOut | StoredAssignmentState::Blocked
                        )
                })
                .min_by(|left, right| action_order(left, right))
            {
                return Ok(existing.clone());
            }
            actions.retain(|action| {
                action_is_current_for_project_stage(stage, action.stage)
                    && (action.state == StoredAssignmentState::Pending
                        || action.state == StoredAssignmentState::Returned)
            });
            actions.sort_by(action_order);
            for action in actions {
                if action.stage == LifecycleStage::SprawlReview
                    && terminal_sprawl_result_exists(&transaction, workspace_id, &action).await?
                {
                    continue;
                }
                if (direct_reopen_planning_accepted
                    || action.stage == LifecycleStage::PlanningReview)
                    && task_review_implementation_is_complete(&transaction, workspace_id, &action)
                        .await?
                    && current.dependencies.is_action_eligible(
                        &action,
                        &current.actions,
                        &accepted_reviews,
                    )
                {
                    return Ok(action);
                }
            }
            Err(LifecycleError::NoEligibleAction(scope.clone()))
        }
        .await;
        finish_deferred_role_read(transaction, result).await
    }

    pub(super) async fn checkout_receipt(
        &self,
        request: &CheckoutReceiptRequest,
    ) -> Result<Option<CoordinatorNextResult>, LifecycleError> {
        let request_key = request.request_key()?;
        let mut connection = self.database.connect()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        let result = async {
            decode_role_events_in_transaction(&transaction).await?;
            let mut rows = transaction
                .sql_query(
                    "SELECT command_kind, subject_path, command_json, command_digest, payload_json
                 FROM coordination_role_events
                 WHERE workspace_id = ? AND command_kind = 'checkout_receipt_recorded'
                   AND json_extract(payload_json, '$.receipt.request_key') = ?
                 LIMIT 2",
                    vec![
                        Value::Text(request.workspace_id().to_string()),
                        Value::Text(request_key),
                    ],
                )
                .await?;
            let Some(row) = rows.next().await? else {
                return Ok(None);
            };
            let command_kind = row.get::<String>(0)?;
            let subject_path = row.get::<String>(1)?;
            let command_json = row.get::<String>(2)?;
            let command_digest = row.get::<String>(3)?;
            let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(4)?)?;
            let RoleEventPayload::CheckoutReceiptRecorded { receipt } = payload else {
                return Err(LifecycleError::Corrupt(
                    "checkout receipt query resolved a different role event".into(),
                ));
            };
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "checkout request has more than one immutable receipt".into(),
                ));
            }
            if receipt.request != *request {
                return Err(LifecycleError::ReplayConflict);
            }
            let command = receipt.command();
            if command_kind != "checkout_receipt_recorded"
                || subject_path != request.scope().to_string()
                || serde_json::to_string(&command)? != command_json
                || sha256::digest_hex(command_json.as_bytes()) != command_digest
            {
                return Err(LifecycleError::Corrupt(
                    "checkout receipt command, digest, and payload disagree".into(),
                ));
            }
            receipt.validate().map(Some)
        }
        .await;
        finish_deferred_role_read(transaction, result).await
    }

    pub(super) async fn commit_checkout(
        &self,
        request: CheckoutReceiptRequest,
        mutation: CheckoutMutation,
        inspected_legal_work: LegalWorkInspection,
        result_authority: CheckoutResultAuthority,
        result: &CoordinatorNextResult,
    ) -> Result<u64, LifecycleError> {
        let subject = request.scope().clone();
        let workspace_id = request.workspace_id().clone();
        let lookup = request.clone();
        let (selected_action, outcome_action) = mutation.receipt_actions();
        let receipt = CheckoutReceipt::new(
            request.clone(),
            selected_action,
            outcome_action,
            result_authority.clone(),
            result,
        )?;
        let command = receipt.command();
        let receipt_payload = RoleEventPayload::CheckoutReceiptRecorded {
            receipt: Box::new(receipt),
        };
        let checkout_observation =
            preflight_checkout_git_observation(&mutation, inspected_legal_work.affordance_cursor)
                .await?;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::CheckoutLegalWork,
            MutationClassification::LifecycleCheckout,
        )
        .await?;
        validate_checkout_legal_work_in_transaction(
            &transaction,
            &request,
            &mutation,
            &inspected_legal_work,
            &result_authority,
        )
        .await?;
        match mutation {
            CheckoutMutation::Existing { action } => {
                let current = latest_action(&transaction, &workspace_id, &subject).await?;
                if current != action || current.state != StoredAssignmentState::CheckedOut {
                    return Err(LifecycleError::ReplayConflict);
                }
            }
            CheckoutMutation::Resume { mut action } => {
                let current =
                    active_action_by_id(&transaction, &workspace_id, &action.action_id).await?;
                if current != action || action.state != StoredAssignmentState::Blocked {
                    return Err(LifecycleError::ReplayConflict);
                }
                action.state = StoredAssignmentState::CheckedOut;
                let payload = RoleEventPayload::AssignmentTransitioned {
                    action: action.clone(),
                    derived_actions: Vec::new(),
                    invalidated_action_ids: Vec::new(),
                    lifecycle_advance: None,
                    review_decision: None,
                };
                append_role_event_in_transaction(
                    &transaction,
                    &workspace_id,
                    "assignment_resumed",
                    &action.target_path,
                    &payload,
                    &payload,
                )
                .await?;
            }
            CheckoutMutation::Reserve(checkout) => {
                append_atomic_assignment_checkout(
                    &transaction,
                    &checkout.action,
                    checkout.git_request,
                    &checkout.git_basis,
                    checkout_observation.as_ref().ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "prepared checkout has no revalidated Git observation".into(),
                        )
                    })?,
                    checkout.context,
                    checkout.authority,
                )
                .await?;
            }
            CheckoutMutation::RetryAndReserve {
                returned_action,
                checkout,
            } => {
                if returned_action.stage == LifecycleStage::CycleCleanup {
                    Box::pin(super::closure_storage::recover_cycle_cleanup(
                        &transaction,
                        &workspace_id,
                        &returned_action,
                        &checkout.action,
                    ))
                    .await?;
                }
                let retry_payload = RoleEventPayload::ReturnedRetried {
                    returned_action_id: returned_action.action_id,
                    new_action: checkout.action.clone(),
                };
                append_role_event_in_transaction(
                    &transaction,
                    &workspace_id,
                    "returned_retried",
                    &checkout.action.target_path,
                    &retry_payload,
                    &retry_payload,
                )
                .await?;
                append_atomic_assignment_checkout(
                    &transaction,
                    &checkout.action,
                    checkout.git_request,
                    &checkout.git_basis,
                    checkout_observation.as_ref().ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "prepared retry checkout has no revalidated Git observation".into(),
                        )
                    })?,
                    checkout.context,
                    checkout.authority,
                )
                .await?;
            }
        }
        let cursor = append_role_event_in_transaction(
            &transaction,
            &workspace_id,
            "checkout_receipt_recorded",
            &subject,
            &command,
            &receipt_payload,
        )
        .await?;
        transaction.commit().await?;
        let stored = self.checkout_receipt(&lookup).await?.ok_or_else(|| {
            LifecycleError::Corrupt("checkout receipt commit has no durable readback".into())
        })?;
        if &stored != result {
            return Err(LifecycleError::ReplayConflict);
        }
        Ok(cursor)
    }

    pub(super) async fn inspect_legal_work(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<LegalWorkInspection, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let inspection =
            inspect_legal_work_in_connection(&transaction, workspace_id, scope).await?;
        transaction.commit().await?;
        Ok(inspection)
    }

    #[cfg(test)]
    pub(super) async fn record_assignment_checkout(
        &self,
        mut action: ActionRecord,
        context: FrozenAssignmentContext,
        authority: FrozenCoordinatorAuthority,
    ) -> Result<u64, LifecycleError> {
        let connection = self.database.connect()?;
        require_action_mutation_allowed(&connection, &action).await?;
        validate_static_assignment_authority(&action, &context, &authority)?;
        let review_prerequisites = if is_boundary_review(&action) {
            Some(freeze_action_prerequisites(&connection, &action).await?)
        } else {
            None
        };
        action.state = StoredAssignmentState::CheckedOut;
        action.assignment_id = Some(context.assignment_id.clone());
        let payload = RoleEventPayload::AssignmentCheckedOut {
            action: action.clone(),
            context: Box::new(context),
            authority: Box::new(authority),
            review_prerequisites,
        };
        self.append_role_event(
            &action.workspace_id,
            "assignment_checked_out",
            &action.target_path,
            &payload,
            &payload,
        )
        .await
    }

    pub(super) async fn freeze_assignment_authority(
        &self,
        action: &ActionRecord,
        assignment_id: &AssignmentId,
        repository_basis: &RepositoryBasisView,
        prompt_basis_digest: &ContextDigest,
    ) -> Result<FrozenCoordinatorAuthority, LifecycleError> {
        let connection = self.database.connect()?;
        let actor_repository =
            CanonicalRepositoryRoot::normalize(repository_basis.repository_root.clone())?;
        let actor_key = WorkspaceProvenanceKey::for_repository(&actor_repository);
        let actor = actor_runtime_for_identity(&connection, &actor_key, &actor_repository).await?;
        let target = workspace_runtime_by_id(&connection, &action.workspace_id).await?;
        let target_project_id =
            active_entity_id(&connection, target.workspace_id(), &action.project_path).await?;
        let authorized_scope_id =
            active_entity_id(&connection, target.workspace_id(), &action.target_path).await?;
        let planning_snapshot_id = action
            .planning_snapshot_id
            .clone()
            .ok_or_else(|| LifecycleError::Corrupt("action has no planning snapshot ID".into()))?;
        let planning_snapshot_digest =
            action.planning_snapshot_digest.clone().ok_or_else(|| {
                LifecycleError::Corrupt("action has no planning snapshot digest".into())
            })?;
        let repository_basis_digest = repository_basis_digest(repository_basis)?;
        Ok(FrozenCoordinatorAuthority {
            assignment_id: assignment_id.clone(),
            assignment_path: action.target_path.clone(),
            generation: action.generation,
            role: action.role,
            action: action.action.as_str().to_owned(),
            stage: action.stage,
            actor: frozen_workspace(&actor),
            target: frozen_workspace(&target),
            target_project_id,
            authorized_scope_id,
            planning_snapshot_id,
            planning_snapshot_digest,
            repository_basis_digest,
            prompt_basis_digest: prompt_basis_digest.clone(),
        })
    }

    pub(super) async fn coordinator_prompt_snapshot(
        &self,
        actor_provenance: &WorkspaceProvenanceKey,
        actor_repository: &CanonicalRepositoryRoot,
        actor_worktree: &CanonicalRepositoryRoot,
        target_workspace_id: &WorkspaceId,
        path: &HierarchyPath,
    ) -> Result<CoordinatorPromptSnapshot, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let actor_runtime =
            actor_runtime_for_identity(&transaction, actor_provenance, actor_repository).await?;

        let mut rows = transaction
            .sql_query(
                "SELECT DISTINCT workspace_id
                 FROM coordination_action_projection
                 WHERE workspace_id = ?
                   AND target_path = ?
                   AND invalidated_sequence IS NULL
                   AND state IN ('checked_out', 'blocked', 'completed')
                 ORDER BY workspace_id",
                vec![
                    Value::Text(target_workspace_id.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await?;
        let mut selected = None;
        while let Some(row) = rows.next().await? {
            let workspace_id = WorkspaceId::parse(row.get::<String>(0)?)?;
            let action = current_action(&transaction, &workspace_id, path).await?;
            if action.role != CoordinationRole::Coordinator {
                continue;
            }
            let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
                LifecycleError::Corrupt("current coordinator action has no assignment".into())
            })?;
            let (frozen, authority) =
                read_frozen_context_and_authority(&transaction, assignment_id).await?;
            if authority.actor == frozen_workspace(&actor_runtime)
                && frozen.repository_basis.repository_root == actor_repository.as_str()
                && frozen.repository_basis.worktree_root == actor_worktree.as_str()
            {
                if selected.is_some() {
                    return Err(LifecycleError::AuthorizationDenied(
                        "more than one current coordinator assignment matches the caller".into(),
                    ));
                }
                selected = Some((action, frozen, authority));
            }
        }
        let (action, frozen, authority) = selected.ok_or_else(|| {
            LifecycleError::AuthorizationDenied(
                "no current coordinator assignment matches the caller".into(),
            )
        })?;
        validate_live_assignment_authority(
            &transaction,
            &action,
            &frozen,
            &authority,
            &actor_runtime,
        )
        .await?;

        let creation_authorization = None;
        transaction.commit().await?;
        Ok(CoordinatorPromptSnapshot {
            frozen,
            creation_authorization,
        })
    }

    #[cfg(test)]
    pub(super) async fn retry_returned(
        &self,
        returned: &ActionRecord,
    ) -> Result<ActionRecord, LifecycleError> {
        let retry = Self::prepare_returned_retry(returned)?;
        let payload = RoleEventPayload::ReturnedRetried {
            returned_action_id: returned.action_id.clone(),
            new_action: retry.clone(),
        };
        self.append_role_event(
            &returned.workspace_id,
            "returned_retried",
            &returned.target_path,
            &payload,
            &payload,
        )
        .await?;
        Ok(retry)
    }

    pub(super) fn prepare_returned_retry(
        returned: &ActionRecord,
    ) -> Result<ActionRecord, LifecycleError> {
        if returned.state != StoredAssignmentState::Returned {
            return Err(LifecycleError::Corrupt(
                "only returned work can be retried".into(),
            ));
        }
        let generation = returned
            .generation
            .checked_add(1)
            .ok_or_else(|| LifecycleError::Corrupt("assignment generation overflow".into()))?;
        let retry = new_action(
            &returned.workspace_id,
            &returned.project_path,
            &returned.target_path,
            generation,
            returned.role,
            returned.action,
            returned.stage,
            returned.precedence,
            returned.planning_snapshot_id.clone(),
            returned.planning_snapshot_digest.clone(),
            returned.dependencies.clone(),
        );
        Ok(retry)
    }

    pub(super) async fn current_action_for_role(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        role: CoordinationRole,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let action = current_action(&connection, workspace_id, path).await?;
        if action.role != role {
            return Err(LifecycleError::WrongRole {
                expected: role,
                observed: action.role,
            });
        }
        let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
            LifecycleError::Corrupt("checked-out action has no assignment".into())
        })?;
        let context = read_frozen_context(&connection, assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn current_action_for_role_unscoped(
        &self,
        path: &HierarchyPath,
        role: CoordinationRole,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let actions = current_actions_for_path(&connection, path).await?;
        let mut matching = actions.iter().filter(|action| action.role == role);
        let action = matching.next().cloned();
        if matching.next().is_some() {
            return Err(LifecycleError::AmbiguousRoleAssignment {
                path: path.clone(),
                role,
            });
        }
        let action = match action {
            Some(action) => action,
            None => match actions.as_slice() {
                [action] => {
                    return Err(LifecycleError::WrongRole {
                        expected: role,
                        observed: action.role,
                    });
                }
                [] => return Err(LifecycleError::UnknownScope(path.clone())),
                _ => {
                    return Err(LifecycleError::AmbiguousRoleAssignment {
                        path: path.clone(),
                        role,
                    });
                }
            },
        };
        let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
            LifecycleError::Corrupt("checked-out action has no assignment".into())
        })?;
        let context = read_frozen_context(&connection, assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn current_action_any_role(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let action = current_action(&connection, workspace_id, path).await?;
        let assignment_id = action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("current action has no assignment".into()))?;
        let context = read_frozen_context(&connection, assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn recovery_action_for_request(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let action =
            action_for_recovery(&connection, workspace_id, path, generation, context_digest)
                .await?;
        let assignment_id = action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("recovery action has no assignment".into()))?;
        let context = read_frozen_context(&connection, assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn assignment_history_for_request(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT action.action_id, action.assignment_id
                 FROM coordination_action_projection action
                 JOIN coordination_role_assignment_context context
                   ON context.assignment_id = action.assignment_id
                 WHERE action.workspace_id = ? AND action.target_path = ?
                   AND action.generation = ? AND context.context_digest = ?
                 ORDER BY action.action_id LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_string()),
                    Value::Integer(to_i64(generation)?),
                    Value::Text(context_digest.as_str().to_owned()),
                ],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            let current = match current_action(&connection, workspace_id, path).await {
                Ok(current) => current,
                Err(
                    LifecycleError::UnknownScope(_) | LifecycleError::NoCurrentAssignment(_),
                ) => {
                    return Err(LifecycleError::StaleContext);
                }
                Err(error) => return Err(error),
            };
            if generation != current.generation {
                return Err(LifecycleError::StaleGeneration {
                    expected: current.generation,
                    observed: generation,
                });
            }
            return Err(LifecycleError::StaleContext);
        };
        let action_id = row.get::<String>(0)?;
        let assignment_id = AssignmentId::parse(row.get::<String>(1)?)?;
        if rows.next().await?.is_some() {
            return Err(LifecycleError::AmbiguousAssignment(path.clone()));
        }
        let action = read_action(&connection, &action_id).await?;
        let context = read_frozen_context(&connection, &assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn current_action_for_request(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let action =
            action_for_request(&connection, workspace_id, path, generation, context_digest).await?;
        let assignment_id = action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("current action has no assignment".into()))?;
        let context = read_frozen_context(&connection, assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn current_action_for_request_unscoped(
        &self,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
    ) -> Result<(ActionRecord, FrozenAssignmentContext), LifecycleError> {
        let connection = self.database.connect()?;
        let action =
            action_for_request_unscoped(&connection, path, generation, context_digest).await?;
        let assignment_id = action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("current action has no assignment".into()))?;
        let context = read_frozen_context(&connection, assignment_id).await?;
        Ok((action, context))
    }

    pub(super) async fn validate_frozen_planning_basis(
        &self,
        action: &ActionRecord,
        context: &FrozenAssignmentContext,
    ) -> Result<(), LifecycleError> {
        if action.planning_snapshot_digest.as_ref() != Some(&context.snapshot_digest) {
            return Err(LifecycleError::StaleContext);
        }
        let connection = self.database.connect()?;
        require_action_mutation_allowed(&connection, action).await?;
        if action.stage == LifecycleStage::AuthoredPlanning {
            return Err(LifecycleError::StaleContext);
        }
        let latest = assignment_snapshot_basis(&connection, &action.workspace_id, action).await?;
        if latest.is_none() && action.stage != LifecycleStage::AuthoredPlanning {
            return Err(LifecycleError::StaleContext);
        }
        if let Some(latest) = latest {
            let current_digest = super::prompt::planning_context_digest(
                self,
                &action.workspace_id,
                action,
                latest.id.as_str(),
            )
            .await
            .map_err(|_| LifecycleError::StaleContext)?;
            if current_digest != context.planning_context_digest {
                return Err(LifecycleError::StaleContext);
            }
        }
        Ok(())
    }

    pub(super) async fn transition_assignment(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        outcome: SubmissionOutcome,
    ) -> Result<(ActionRecord, u64), LifecycleError> {
        let connection = self.database.connect()?;
        let mut action =
            action_for_request(&connection, workspace_id, path, generation, context_digest).await?;
        validate_assignment_identity(&connection, &action, generation, context_digest).await?;
        require_action_mutation_allowed(&connection, &action).await?;
        let from: AssignmentStateInput = action.state.into();
        let next_state = transition_state(action.state, outcome)
            .ok_or(LifecycleError::InvalidTransition { from, to: outcome })?;
        if outcome.terminally_advances() {
            let assignment_id = action
                .assignment_id
                .as_ref()
                .ok_or(LifecycleError::IncompleteVerificationGate)?;
            let frozen = read_frozen_context(&connection, assignment_id).await?;
            self.require_terminal_verification_gate(&action, &frozen)
                .await?;
        }
        if action.stage == LifecycleStage::PlanningReview
            && matches!(
                outcome,
                SubmissionOutcome::Returned | SubmissionOutcome::Accepted
            )
        {
            return Box::pin(self.transition_planning_snapshot_review(
                workspace_id,
                path,
                generation,
                context_digest,
                outcome,
            ))
            .await;
        }
        action.state = next_state;
        let review_decision =
            if action.state == StoredAssignmentState::Accepted && is_boundary_review(&action) {
                Some(freeze_accepted_review_decision(&connection, workspace_id, &action).await?)
            } else {
                None
            };
        let mut derived_actions = Vec::new();
        if action.state == StoredAssignmentState::Completed
            && action.role == CoordinationRole::Worker
            && current_task_review_for_implementation(&connection, workspace_id, &action)
                .await?
                .is_none()
        {
            derived_actions.push(review_action(&action)?);
        }
        if action.state == StoredAssignmentState::Accepted
            && action.role == CoordinationRole::Reviewer
            && action.target_path.kind() == EntityKind::Task
            && let Some(mut implementation) =
                completed_implementation(&connection, workspace_id, path).await?
        {
            implementation.state = StoredAssignmentState::Accepted;
            derived_actions.push(implementation);
        }
        if action.state == StoredAssignmentState::Accepted
            && action.stage == LifecycleStage::AuthoredPlanning
        {
            let snapshot =
                candidate_snapshot_basis(&connection, workspace_id, &action.project_path)
                    .await?
                    .ok_or_else(|| {
                        LifecycleError::Corrupt(
                    "authored planning cannot be accepted before a planning snapshot is published"
                        .into(),
                )
                    })?;
            derived_actions.extend(
                seed_planned_actions(&connection, workspace_id, &action.project_path, &snapshot)
                    .await?,
            );
        }
        let lifecycle_advance =
            lifecycle_advance_after(&connection, &action, &derived_actions, context_digest).await?;
        let payload = RoleEventPayload::AssignmentTransitioned {
            action: action.clone(),
            derived_actions,
            invalidated_action_ids: Vec::new(),
            lifecycle_advance,
            review_decision,
        };
        let cursor = self
            .append_role_event(
                workspace_id,
                "assignment_transitioned",
                path,
                &payload,
                &payload,
            )
            .await?;
        Ok((action, cursor))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one atomic submission binds its full request identity and response limit"
    )]
    pub(super) async fn transition_simple_submission_closed(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        disposition: SubmissionDisposition,
        summary: Option<String>,
        sprawl: Option<super::closure_storage::LiveSprawlSubmission>,
        cleanup: Option<super::closure_storage::LiveCycleCleanupSubmission>,
        max_response_bytes: usize,
    ) -> Result<SubmissionReceipt, LifecycleError> {
        if !matches!(
            disposition,
            SubmissionDisposition::Blocked
                | SubmissionDisposition::ReturnedAssignment
                | SubmissionDisposition::Completed
        ) {
            return Err(LifecycleError::Corrupt(
                "simple submission received a review disposition".into(),
            ));
        }
        if sprawl.is_some() && path.kind() != EntityKind::Initiative {
            return Err(LifecycleError::InvalidReviewDecision(
                "sprawl result must target an initiative".into(),
            ));
        }
        if cleanup.is_some() && path.kind() != EntityKind::Cycle {
            return Err(LifecycleError::InvalidReviewDecision(
                "cycle cleanup result must target a cycle".into(),
            ));
        }
        if sprawl.is_some() && cleanup.is_some() {
            return Err(LifecycleError::InvalidReviewDecision(
                "one submission cannot contain sprawl and cleanup results".into(),
            ));
        }
        if let Some(sprawl) = &sprawl {
            let expected = match sprawl.verdict {
                super::closure::SprawlVerdict::Clean | super::closure::SprawlVerdict::Report => {
                    SubmissionDisposition::Completed
                }
                super::closure::SprawlVerdict::ReportWithEscalations => {
                    SubmissionDisposition::ReturnedAssignment
                }
                super::closure::SprawlVerdict::Blocked => SubmissionDisposition::Blocked,
            };
            if disposition != expected {
                return Err(LifecycleError::InvalidReviewDecision(
                    "sprawl verdict conflicts with its lifecycle disposition".into(),
                ));
            }
        }
        let request_digest = assignment_submission_request_digest(
            disposition,
            summary.as_deref(),
            sprawl.as_ref(),
            cleanup.as_ref(),
        )?;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_role_event_mutation(
            &mut connection,
            MutationClassification::LifecycleAssignmentTransitioned,
        )
        .await?;
        let attempt = async {
            let runtime = workspace_runtime_by_id(&transaction, workspace_id).await?;
            let retry_key = assignment_submission_retry_key(
                workspace_id,
                runtime.incarnation_id(),
                path,
                generation,
                context_digest,
                &request_digest,
            )?;
            if let Some(receipt) = assignment_submission_retry(
                &transaction,
                workspace_id,
                path,
                &retry_key,
                &request_digest,
            )
            .await?
            {
                preflight_submission_receipt(&receipt, max_response_bytes)?;
                return Ok(receipt);
            }

            let mut action =
                action_for_request(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            validate_assignment_identity(&transaction, &action, generation, context_digest).await?;
            require_action_mutation_allowed(&transaction, &action).await?;
            if sprawl.is_some() && action.stage != LifecycleStage::SprawlReview {
                return Err(LifecycleError::InvalidReviewDecision(
                    "sprawl result requires the frozen sprawl-review action".into(),
                ));
            }
            if cleanup.is_some() && action.stage != LifecycleStage::CycleCleanup {
                return Err(LifecycleError::InvalidReviewDecision(
                    "cleanup result requires the frozen cycle-cleanup action".into(),
                ));
            }
            if action.stage == LifecycleStage::CycleCleanup && cleanup.is_none() {
                return Err(LifecycleError::InvalidReviewDecision(
                    "cycle cleanup forbids generic blocked, returned, or completed outcomes".into(),
                ));
            }
            let is_review = is_boundary_review(&action)
                || (action.stage == LifecycleStage::PlanningReview
                    && action.role == CoordinationRole::Reviewer
                    && action.action == StoredActionKind::Review);
            if is_review
                && matches!(
                    disposition,
                    SubmissionDisposition::ReturnedAssignment | SubmissionDisposition::Completed
                )
            {
                return Err(LifecycleError::InvalidReviewDecision(
                    "review assignments require a review decision".into(),
                ));
            }
            let outcome = match disposition {
                SubmissionDisposition::Blocked => SubmissionOutcome::Blocked,
                SubmissionDisposition::ReturnedAssignment => SubmissionOutcome::Returned,
                SubmissionDisposition::Completed => SubmissionOutcome::Completed,
                SubmissionDisposition::Accepted | SubmissionDisposition::ChangesRequested => {
                    unreachable!()
                }
            };
            let prior_action = action.clone();
            let from: AssignmentStateInput = action.state.into();
            action.state = transition_state(action.state, outcome)
                .ok_or(LifecycleError::InvalidTransition { from, to: outcome })?;
            if disposition == SubmissionDisposition::Completed
                && (action.stage == LifecycleStage::SprawlReview
                    || action.role == CoordinationRole::Coordinator
                        && matches!(
                            action.stage,
                            LifecycleStage::CyclePublication
                                | LifecycleStage::CycleCleanup
                                | LifecycleStage::ProjectFinalization
                                | LifecycleStage::GeneratedPlanningSnapshot
                                | LifecycleStage::AuthorizedPublication
                        ))
            {
                action.state = StoredAssignmentState::Accepted;
            }

            let assignment_id = action
                .assignment_id
                .clone()
                .ok_or_else(|| LifecycleError::Corrupt("submission has no assignment".into()))?;
            let frozen = read_frozen_context(&transaction, &assignment_id).await?;
            let verification_observation = if disposition == SubmissionDisposition::Completed {
                self.require_terminal_verification_gate(&prior_action, &frozen)
                    .await?
            } else {
                None
            };
            let mut derived_actions = Vec::new();
            if action.state == StoredAssignmentState::Completed
                && action.role == CoordinationRole::Worker
                && current_task_review_for_implementation(&transaction, workspace_id, &action)
                    .await?
                    .is_none()
            {
                derived_actions.push(review_action(&action)?);
            }
            if action.state == StoredAssignmentState::Completed
                && action.stage == LifecycleStage::AuthoredPlanning
            {
                let snapshot =
                    candidate_snapshot_basis(&transaction, workspace_id, &action.project_path)
                        .await?
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                        "authored planning cannot complete before a planning snapshot is published"
                            .into(),
                    )
                        })?;
                derived_actions.extend(
                    seed_planned_actions(
                        &transaction,
                        workspace_id,
                        &action.project_path,
                        &snapshot,
                    )
                    .await?,
                );
            }
            let lifecycle_advance = if action.state == StoredAssignmentState::Completed
                && action.stage == LifecycleStage::AuthoredPlanning
            {
                Some(required_workflow_advance(
                    action.stage,
                    TransitionTrigger::AuthoringCompleted,
                    WorkflowTransitionPredicate::CandidatePublished,
                    context_digest.clone(),
                )?)
            } else {
                lifecycle_advance_after(&transaction, &action, &derived_actions, context_digest)
                    .await?
            };
            let workspace_cursor = workspace_allocation_cursor(&transaction, workspace_id)
                .await?
                .get();
            let cleanup_outcome = if cleanup.is_some() {
                Box::pin(super::closure_storage::record_simple_acceptance(
                    &transaction,
                    workspace_id,
                    &action,
                    &frozen,
                    None,
                    cleanup.as_ref(),
                ))
                .await?
            } else {
                None
            };
            let complete = simple_submission_receipt(
                &prior_action,
                &action,
                disposition,
                workspace_cursor,
                cleanup_outcome.clone(),
            )?;
            preflight_submission_receipt(&complete, max_response_bytes)?;
            let complete_result = CanonicalSubmissionReceipt::new(&complete)?;
            let command = AssignmentSubmissionCommand {
                retry_key,
                request_digest,
                workspace_id: workspace_id.clone(),
                incarnation: runtime.incarnation_id().clone(),
                path: path.clone(),
                generation,
                context_digest: context_digest.clone(),
                disposition,
                summary,
                sprawl: sprawl.clone(),
                cleanup: cleanup.clone(),
                cleanup_outcome: cleanup_outcome.clone(),
                result_digest: complete_result.result_digest.clone(),
            };

            match disposition {
                SubmissionDisposition::Blocked => {}
                SubmissionDisposition::ReturnedAssignment => {
                    release_git_reservation_in_transaction(
                        &transaction,
                        &assignment_id,
                        ReservationRelease::CheckIn,
                    )
                    .await?;
                }
                SubmissionDisposition::Completed => match action.role {
                    CoordinationRole::Worker => {
                        self.submit_git_assignment_in_transaction(
                            &transaction,
                            &assignment_id,
                            verification_observation.as_ref(),
                        )
                        .await?;
                    }
                    CoordinationRole::Coordinator | CoordinationRole::Reviewer => {
                        match action.stage {
                            LifecycleStage::ProjectFinalization => {
                                self.submit_git_assignment_in_transaction(
                                    &transaction,
                                    &assignment_id,
                                    verification_observation.as_ref(),
                                )
                                .await?;
                            }
                            LifecycleStage::GeneratedPlanningSnapshot => {
                                self.require_recorded_generated_operation_in_transaction(
                                    &transaction,
                                    &assignment_id,
                                )
                                .await?;
                            }
                            LifecycleStage::AuthorizedPublication => {
                                self.require_recorded_publication_operation_in_transaction(
                                    &transaction,
                                    &assignment_id,
                                )
                                .await?;
                            }
                            _ => {}
                        }
                        if action.stage != LifecycleStage::ProjectFinalization {
                            release_git_reservation_in_transaction(
                                &transaction,
                                &assignment_id,
                                ReservationRelease::Completion,
                            )
                            .await?;
                        }
                    }
                },
                SubmissionDisposition::Accepted | SubmissionDisposition::ChangesRequested => {
                    unreachable!()
                }
            }
            let closure_action = action.clone();
            let submission = AssignmentSubmissionTransition {
                command: command.clone(),
                prior_action,
                action,
                derived_actions,
                lifecycle_advance,
                complete_result,
            };
            let payload = RoleEventPayload::AssignmentSubmitted {
                submission: Box::new(submission),
            };
            let lookup = payload.submission_receipt_lookup().ok_or_else(|| {
                LifecycleError::Corrupt("assignment submission lost retry lookup".into())
            })?;
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "assignment_submitted",
                path,
                &lookup,
                &payload,
            )
            .await?;
            if cleanup.is_none()
                && (closure_action.state == StoredAssignmentState::Accepted
                    || closure_action.stage == LifecycleStage::SprawlReview && sprawl.is_some())
            {
                Box::pin(super::closure_storage::record_simple_acceptance(
                    &transaction,
                    workspace_id,
                    &closure_action,
                    &frozen,
                    sprawl.as_ref(),
                    None,
                ))
                .await?;
            }
            Ok(complete)
        }
        .await;
        match attempt {
            Ok(receipt) => {
                transaction.commit().await?;
                Ok(receipt)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    #[cfg(test)]
    pub(super) async fn transition_boundary_review_changes_requested(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        findings: Vec<BoundaryReviewFindingInput>,
    ) -> Result<BoundaryChangesRequestedReceipt, LifecycleError> {
        self.transition_boundary_review_changes_requested_inner(
            workspace_id,
            path,
            generation,
            context_digest,
            findings,
            usize::MAX,
        )
        .await
    }

    pub(super) async fn transition_boundary_review_changes_requested_closed(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        findings: Vec<BoundaryReviewFindingInput>,
        max_response_bytes: usize,
    ) -> Result<SubmissionReceipt, LifecycleError> {
        self.transition_boundary_review_changes_requested_inner(
            workspace_id,
            path,
            generation,
            context_digest,
            findings,
            max_response_bytes,
        )
        .await?
        .complete_result
        .validate()
    }

    pub(super) async fn transition_boundary_review_accepted_closed(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        max_response_bytes: usize,
    ) -> Result<SubmissionReceipt, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_role_event_mutation(
            &mut connection,
            MutationClassification::LifecycleAssignmentTransitioned,
        )
        .await?;
        let attempt = async {
            let runtime = workspace_runtime_by_id(&transaction, workspace_id).await?;
            let request_digest = sha256::digest_hex(&serde_json::to_vec(&(
                "pisct:coordination:boundary-submission-request:v1",
                SubmissionDisposition::Accepted,
            ))?);
            let retry_key = sha256::digest_hex(&serde_json::to_vec(&(
                "pisct:coordination:boundary-submission-retry:v1",
                workspace_id,
                runtime.incarnation_id(),
                path,
                generation,
                context_digest,
            ))?);
            let mut command = BoundaryAcceptedCommand {
                retry_key,
                request_digest,
                workspace_id: workspace_id.clone(),
                incarnation: runtime.incarnation_id().clone(),
                review_path: path.clone(),
                review_generation: generation,
                context_digest: context_digest.clone(),
                result_digest: String::new(),
            };
            if let Some(receipt) = boundary_accepted_retry(&transaction, &command).await? {
                preflight_submission_receipt(&receipt, max_response_bytes)?;
                return Ok(receipt);
            }
            let mut action =
                action_for_request(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            validate_assignment_identity(&transaction, &action, generation, context_digest).await?;
            require_action_mutation_allowed(&transaction, &action).await?;
            if !is_boundary_review(&action)
                || !matches!(
                    action.state,
                    StoredAssignmentState::CheckedOut | StoredAssignmentState::Completed
                )
            {
                return Err(LifecycleError::InvalidReviewDecision(
                    "accepted requires one checked-out or completed boundary review".into(),
                ));
            }
            let assignment_id = action.assignment_id.clone().ok_or_else(|| {
                LifecycleError::Corrupt("accepted boundary review has no assignment".into())
            })?;
            let frozen = read_frozen_context(&transaction, &assignment_id).await?;
            self.require_terminal_verification_gate(&action, &frozen)
                .await?;
            let prior_action = action.clone();
            action.state = StoredAssignmentState::Accepted;
            let review_decision =
                freeze_accepted_review_decision(&transaction, workspace_id, &action).await?;
            let mut derived_actions = Vec::new();
            if action.target_path.kind() == EntityKind::Task
                && let Some(mut implementation) =
                    completed_implementation(&transaction, workspace_id, path).await?
            {
                implementation.state = StoredAssignmentState::Accepted;
                derived_actions.push(implementation);
            }
            let lifecycle_advance =
                lifecycle_advance_after(&transaction, &action, &derived_actions, context_digest)
                    .await?;
            let workspace_cursor = workspace_allocation_cursor(&transaction, workspace_id)
                .await?
                .get();
            let complete = boundary_accepted_submission_receipt(
                &prior_action,
                &action,
                &review_decision,
                workspace_cursor,
            )?;
            preflight_submission_receipt(&complete, max_response_bytes)?;
            let complete_result = CanonicalSubmissionReceipt::new(&complete)?;
            command
                .result_digest
                .clone_from(&complete_result.result_digest);
            let decision = BoundaryReviewAccepted {
                command: command.clone(),
                complete_result,
                action,
                derived_actions,
                lifecycle_advance,
                review_decision,
            };
            validate_boundary_accepted_authority(&transaction, workspace_id, &decision).await?;
            if prior_action.state == StoredAssignmentState::CheckedOut
                && git_reservation_is_active_in_transaction(&transaction, &assignment_id).await?
            {
                release_git_reservation_in_transaction(
                    &transaction,
                    &assignment_id,
                    ReservationRelease::Completion,
                )
                .await?;
            }
            let payload = RoleEventPayload::BoundaryReviewAccepted {
                decision: Box::new(decision.clone()),
            };
            let lookup = payload.submission_receipt_lookup().ok_or_else(|| {
                LifecycleError::Corrupt("boundary acceptance lost retry lookup".into())
            })?;
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "boundary_review_accepted",
                path,
                &lookup,
                &payload,
            )
            .await?;
            Box::pin(super::closure_storage::record_boundary_acceptance(
                &transaction,
                workspace_id,
                &decision.action,
                &frozen,
                &decision.review_decision,
            ))
            .await?;
            Ok(complete)
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    async fn transition_boundary_review_changes_requested_inner(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        findings: Vec<BoundaryReviewFindingInput>,
        max_response_bytes: usize,
    ) -> Result<BoundaryChangesRequestedReceipt, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_role_event_mutation(
            &mut connection,
            MutationClassification::LifecycleAssignmentTransitioned,
        )
        .await?;
        let attempt = async {
            let runtime = workspace_runtime_by_id(&transaction, workspace_id).await?;
            let mut command = normalize_boundary_changes_command(
                workspace_id,
                runtime.incarnation_id(),
                path,
                generation,
                context_digest,
                findings,
            )?;
            if let Some(receipt) = boundary_changes_requested_retry(&transaction, &command).await? {
                return Ok(receipt);
            }

            let mut action =
                action_for_request(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            validate_assignment_identity(&transaction, &action, generation, context_digest).await?;
            require_action_mutation_allowed(&transaction, &action).await?;
            if !is_boundary_review(&action) || action.state != StoredAssignmentState::CheckedOut {
                return Err(LifecycleError::InvalidReviewDecision(
                    "changes requested requires one checked-out boundary review".into(),
                ));
            }
            let prerequisites = stored_action_prerequisites(&transaction, &action).await?;
            let assignment_id = action.assignment_id.clone().ok_or_else(|| {
                LifecycleError::Corrupt(
                    "changes-requested boundary review has no assignment".into(),
                )
            })?;
            let context = read_frozen_context(&transaction, &assignment_id).await?;
            let basis = BoundaryReviewBasis::freeze(
                action.target_path.to_string(),
                action.generation,
                prerequisites,
                repository_basis_digest(&context.repository_basis)?.as_str(),
            )
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
            let validated_finding_actions = validate_boundary_finding_targets(
                &transaction,
                workspace_id,
                &action,
                &basis,
                &command,
            )
            .await?;
            let evidence_id = Uuid::now_v7().to_string();
            let finding_facts = command
                .findings
                .iter()
                .map(|finding| {
                    BoundaryReviewFindingFact::new(
                        Uuid::now_v7().to_string(),
                        finding.task_path.to_string(),
                        finding.task_generation,
                        finding.severity,
                        finding.summary.clone(),
                        finding.detail.clone(),
                    )
                    .map_err(|error| LifecycleError::Corrupt(error.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let receipt_id = sha256::digest_hex(&serde_json::to_vec(&(
                "pisct:coordination:boundary-review-changes-receipt:v1",
                workspace_id,
                &action.action_id,
                &basis.basis_digest,
                context_digest,
                &command.findings,
            ))?);
            let review_decision = ReviewDecisionFact::changes_requested(
                action.action_id.clone(),
                basis,
                receipt_id.clone(),
                evidence_id.clone(),
                finding_facts,
            )
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;

            let mut review_invalidations = Vec::new();
            let mut prior_invalidated_receipts = BTreeSet::new();
            let unique_targets = command
                .findings
                .iter()
                .map(|finding| (finding.task_path.clone(), finding.task_generation))
                .collect::<BTreeSet<_>>();
            let event_id = EventId::generate();
            for (index, (task_path, task_generation)) in unique_targets.iter().enumerate() {
                let changed_action_id = validated_finding_actions
                    .get(&(task_path.clone(), *task_generation))
                    .cloned()
                    .ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "validated boundary finding target is missing".into(),
                        )
                    })?;
                let closure = if changed_action_id.is_some() {
                    review_graph_storage::derive_invalidation_receipts(
                        &transaction,
                        workspace_id,
                        &task_path.to_string(),
                        *task_generation,
                    )
                    .await?
                } else {
                    Vec::new()
                };
                let invalidated_receipt_ids = closure
                    .into_iter()
                    .filter(|receipt| prior_invalidated_receipts.insert(receipt.clone()))
                    .collect::<Vec<_>>();
                let reason_digest = sha256::digest_hex(&serde_json::to_vec(&(
                    "pisct:coordination:boundary-review-correction:v1",
                    &event_id,
                    task_path,
                    task_generation,
                    &invalidated_receipt_ids,
                ))?);
                let invalidation_id = sha256::digest_hex(&serde_json::to_vec(&(
                    "pisct:coordination:boundary-review-invalidation:v1",
                    &event_id,
                    index,
                ))?);
                if let Some(changed_action_id) = changed_action_id {
                    review_invalidations.push(
                        ReviewInvalidationFact::new(
                            invalidation_id,
                            task_path.to_string(),
                            *task_generation,
                            changed_action_id,
                            invalidated_receipt_ids,
                            reason_digest,
                        )
                        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?,
                    );
                } else if !invalidated_receipt_ids.is_empty() {
                    return Err(LifecycleError::Corrupt(
                        "current task review unexpectedly has accepted review lineage".into(),
                    ));
                }
            }

            let mut affected_by_id = BTreeMap::new();
            for (task_path, _) in &unique_targets {
                for affected in
                    recursively_dependent_actions(&transaction, workspace_id, task_path).await?
                {
                    affected_by_id.insert(affected.action_id.clone(), affected);
                }
            }
            let affected = affected_by_id.into_values().collect::<Vec<_>>();
            let invalidated_action_ids = affected
                .iter()
                .map(|affected| affected.action_id.clone())
                .collect::<Vec<_>>();
            if !invalidated_action_ids.contains(&action.action_id) {
                return Err(LifecycleError::Corrupt(
                    "boundary correction closure omits the active reviewer".into(),
                ));
            }
            let affected_refs = affected.iter().collect::<Vec<_>>();
            reject_nonterminal_operations(&transaction, &affected_refs).await?;
            let released_assignment_ids = active_reservations(&transaction, &affected_refs).await?;
            let replacement_actions =
                replacement_actions_for_correction(&transaction, workspace_id, affected).await?;
            for released in &released_assignment_ids {
                release_git_reservation_in_transaction(
                    &transaction,
                    released,
                    ReservationRelease::PlanningRevision,
                )
                .await?;
            }

            action.state = StoredAssignmentState::Returned;
            let observed = project_stage(&transaction, workspace_id, &action.project_path)
                .await?
                .ok_or_else(|| LifecycleError::NotStarted(action.project_path.clone()))?;
            let lifecycle_rewind = if observed == LifecycleStage::PlanningReview {
                None
            } else {
                recovery_rewind_advance(
                    observed,
                    TransitionTrigger::BoundaryChangesRequested,
                    ContextDigest::parse(sha256::digest_hex(receipt_id.as_bytes()))
                        .expect("sha256 helper emits a context digest"),
                )?
            };
            let workspace_cursor = role_cursor(&transaction, workspace_id)
                .await?
                .checked_add(1)
                .ok_or_else(|| LifecycleError::Corrupt("role cursor overflow".into()))?;
            let result = BoundaryChangesRequestedReceipt {
                review_path: action.target_path.clone(),
                review_generation: action.generation,
                review_receipt_id: receipt_id,
                evidence_id,
                finding_ids: review_decision.finding_ids.clone(),
                invalidated_action_ids: invalidated_action_ids.clone(),
                reseeded_action_ids: replacement_actions
                    .iter()
                    .map(|replacement| replacement.action_id.clone())
                    .collect(),
                workspace_cursor,
                complete_result: CanonicalSubmissionReceipt {
                    result_json: String::new(),
                    result_digest: String::new(),
                },
            };
            let mut correction = BoundaryReviewChangesRequested {
                command: command.clone(),
                result: result.clone(),
                action,
                invalidated_action_ids,
                released_assignment_ids,
                replacement_actions,
                lifecycle_rewind,
                review_decision,
                review_invalidations,
            };
            let complete =
                boundary_submission_receipt(&transaction, workspace_id, &correction).await?;
            preflight_submission_receipt(&complete, max_response_bytes)?;
            correction.result.complete_result = CanonicalSubmissionReceipt::new(&complete)?;
            correction
                .command
                .result_digest
                .clone_from(&correction.result.complete_result.result_digest);
            command
                .result_digest
                .clone_from(&correction.result.complete_result.result_digest);
            let payload = RoleEventPayload::BoundaryReviewChangesRequested {
                correction: Box::new(correction.clone()),
            };
            let lookup = payload.submission_receipt_lookup().ok_or_else(|| {
                LifecycleError::Corrupt("boundary correction lost retry lookup".into())
            })?;
            let cursor = append_role_event_with_id_in_transaction(
                &transaction,
                workspace_id,
                "boundary_review_changes_requested",
                path,
                &lookup,
                &payload,
                &event_id,
            )
            .await?;
            if cursor != result.workspace_cursor {
                return Err(LifecycleError::Corrupt(
                    "boundary correction receipt cursor diverges".into(),
                ));
            }
            if correction.action.stage == LifecycleStage::ProjectReview {
                Box::pin(super::closure_storage::invalidate_for_source_change(
                    &transaction,
                    workspace_id,
                    &correction.action.project_path,
                    unique_targets
                        .iter()
                        .map(|(path, _)| path.to_string())
                        .collect(),
                ))
                .await?;
            }
            Ok(correction.result)
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    async fn transition_planning_snapshot_review(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        outcome: SubmissionOutcome,
    ) -> Result<(ActionRecord, u64), LifecycleError> {
        let classification = match outcome {
            SubmissionOutcome::Returned => {
                MutationClassification::LifecyclePlanningSnapshotReturned
            }
            SubmissionOutcome::Accepted => {
                MutationClassification::LifecyclePlanningSnapshotAccepted
            }
            SubmissionOutcome::Blocked | SubmissionOutcome::Completed => {
                return Err(LifecycleError::Corrupt(
                    "planning candidate review received a nonterminal outcome".into(),
                ));
            }
        };
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::TransitionPlanningSnapshotReview,
            classification,
        )
        .await?;
        let attempt = async {
            let mut action =
                action_for_request(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            validate_assignment_identity(&transaction, &action, generation, context_digest).await?;
            if action.stage != LifecycleStage::PlanningReview
                || action.role != CoordinationRole::Reviewer
                || action.action != StoredActionKind::Review
            {
                return Err(LifecycleError::Corrupt(
                    "planning candidate outcome targets a non-planning review".into(),
                ));
            }
            let from: AssignmentStateInput = action.state.into();
            action.state = transition_state(action.state, outcome)
                .ok_or(LifecycleError::InvalidTransition { from, to: outcome })?;
            let project_path = action.project_path.clone();
            let planning_state =
                planning_projection_state(&transaction, workspace_id, &project_path).await?;
            let candidate_snapshot = planning_state.candidate.clone().ok_or_else(|| {
                LifecycleError::Corrupt("planning review has no candidate snapshot".into())
            })?;
            let interrupted_stage = planning_state.interrupted_stage.ok_or_else(|| {
                LifecycleError::Corrupt("planning candidate has no interrupted stage".into())
            })?;
            if action.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
                || action.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
            {
                return Err(LifecycleError::StaleContext);
            }

            match outcome {
                SubmissionOutcome::Returned => {
                    let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "planning review return has no checked-out assignment".into(),
                        )
                    })?;
                    release_git_reservation_in_transaction(
                        &transaction,
                        assignment_id,
                        ReservationRelease::CheckIn,
                    )
                    .await?;
                    let discarded_action_ids = candidate_return_discarded_action_ids(
                        &transaction,
                        workspace_id,
                        &project_path,
                        planning_state.accepted.as_ref(),
                        &candidate_snapshot,
                    )
                    .await?;
                    let replacement_author = None;
                    let lifecycle_resume = planning_review_resume_advance(
                        interrupted_stage,
                        TransitionTrigger::PlanningReviewReturned,
                        candidate_review_basis_digest(
                            planning_state.accepted.as_ref(),
                            &candidate_snapshot,
                            "returned",
                        ),
                    )?;
                    let payload = RoleEventPayload::PlanningSnapshotReturned {
                        action: action.clone(),
                        accepted_snapshot: planning_state.accepted,
                        candidate_snapshot,
                        interrupted_stage,
                        discarded_action_ids,
                        replacement_author,
                        lifecycle_resume,
                    };
                    let cursor = append_role_event_in_transaction(
                        &transaction,
                        workspace_id,
                        "planning_snapshot_returned",
                        &project_path,
                        &payload,
                        &payload,
                    )
                    .await?;
                    Ok((action, cursor))
                }
                SubmissionOutcome::Accepted => {
                    require_current_planning_candidate_authority(
                        &transaction,
                        workspace_id,
                        &project_path,
                        &candidate_snapshot,
                        planning_state.accepted.is_some(),
                    )
                    .await?;
                    let reconciliation = match planning_state.accepted.as_ref() {
                        Some(accepted_snapshot) => {
                            prepare_planning_reconciliation(
                                &transaction,
                                workspace_id,
                                &project_path,
                                accepted_snapshot,
                                &candidate_snapshot,
                            )
                            .await?
                        }
                        None => {
                            initial_planning_reconciliation(
                                &transaction,
                                workspace_id,
                                &project_path,
                                &candidate_snapshot,
                            )
                            .await?
                        }
                    };
                    for assignment_id in &reconciliation.released_assignment_ids {
                        release_git_reservation_in_transaction(
                            &transaction,
                            assignment_id,
                            ReservationRelease::PlanningRevision,
                        )
                        .await?;
                    }
                    let next_stage = planning_acceptance_stage(
                        &transaction,
                        workspace_id,
                        &project_path,
                        &reconciliation.invalidated_action_ids,
                        &reconciliation.replacement_actions,
                    )
                    .await?;
                    let lifecycle_advance = planning_review_acceptance_advance(
                        next_stage,
                        candidate_review_basis_digest(
                            planning_state.accepted.as_ref(),
                            &candidate_snapshot,
                            "accepted",
                        ),
                    )?;
                    let payload = RoleEventPayload::PlanningSnapshotAccepted {
                        action: action.clone(),
                        prior_accepted_snapshot: planning_state.accepted,
                        candidate_snapshot,
                        interrupted_stage,
                        invalidated_action_ids: reconciliation.invalidated_action_ids,
                        preserved_action_ids: reconciliation.preserved_action_ids,
                        released_assignment_ids: reconciliation.released_assignment_ids,
                        invalidated_planning_finding_ids: reconciliation
                            .invalidated_planning_finding_ids,
                        invalidated_planning_review_evidence_ids: reconciliation
                            .invalidated_planning_review_evidence_ids,
                        replacement_actions: reconciliation.replacement_actions,
                        lifecycle_advance,
                    };
                    let cursor = append_role_event_in_transaction(
                        &transaction,
                        workspace_id,
                        "planning_snapshot_accepted",
                        &project_path,
                        &payload,
                        &payload,
                    )
                    .await?;
                    let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
                        LifecycleError::Corrupt("accepted planning review has no assignment".into())
                    })?;
                    let frozen = read_frozen_context(&transaction, assignment_id).await?;
                    let review = super::role::PlanningReviewReceiptView {
                        evidence_id: sha256::digest_hex(
                            format!("planning-review:{}", action.action_id).as_bytes(),
                        ),
                        snapshot_id: action
                            .planning_snapshot_id
                            .as_ref()
                            .ok_or_else(|| {
                                LifecycleError::Corrupt(
                                    "accepted planning review has no snapshot".into(),
                                )
                            })?
                            .as_str()
                            .to_owned(),
                        disposition: super::role::PlanningReviewDispositionInput::Clean,
                        finding_ids: Vec::new(),
                    };
                    Box::pin(super::closure_storage::record_planning_acceptance(
                        &transaction,
                        workspace_id,
                        &action,
                        &frozen,
                        &review,
                    ))
                    .await?;
                    Ok((action, cursor))
                }
                SubmissionOutcome::Blocked | SubmissionOutcome::Completed => {
                    Err(LifecycleError::Corrupt(
                        "planning candidate review received a nonterminal outcome".into(),
                    ))
                }
            }
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    pub(super) async fn edit_action_dependencies(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        additions: Vec<HierarchyPath>,
        removals: Vec<HierarchyPath>,
    ) -> Result<u64, LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        let cancellation = RequestCancellation::pending();
        self.edit_action_dependencies_under_planning_transition(
            workspace_id,
            path,
            generation,
            additions,
            removals,
            &cancellation,
        )
        .await
    }

    pub(super) async fn edit_action_dependencies_under_planning_transition(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        additions: Vec<HierarchyPath>,
        removals: Vec<HierarchyPath>,
        cancellation: &RequestCancellation,
    ) -> Result<u64, LifecycleError> {
        let _writer = cancellation.wait_for(self.writer.lock()).await?;
        let mut connection = self.database.connect()?;
        let transaction = cancellation
            .wait_for(begin_role_event_mutation(
                &mut connection,
                MutationClassification::LifecycleDependenciesEdited,
            ))
            .await??;
        let attempt = cancellation
            .wait_for(async {
                pause_after_planning_edit_transaction_for_test().await;
                edit_action_dependencies_in_transaction(
                    &transaction,
                    workspace_id,
                    path,
                    generation,
                    additions,
                    removals,
                )
                .await
            })
            .await;
        finish_cancellable_planning_edit(transaction, attempt, cancellation).await
    }

    pub(super) async fn edit_document_and_action_dependencies(
        &self,
        workspace_id: &WorkspaceId,
        document_command: &NormalizedCommand,
        path: &HierarchyPath,
        generation: u64,
        additions: Vec<HierarchyPath>,
        removals: Vec<HierarchyPath>,
    ) -> Result<u64, LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        let cancellation = RequestCancellation::pending();
        self.edit_document_and_action_dependencies_under_planning_transition(
            workspace_id,
            document_command,
            path,
            generation,
            additions,
            removals,
            &cancellation,
        )
        .await
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the atomic planning edit retains its document, dependency, and cancellation guards"
    )]
    pub(super) async fn edit_document_and_action_dependencies_under_planning_transition(
        &self,
        workspace_id: &WorkspaceId,
        document_command: &NormalizedCommand,
        path: &HierarchyPath,
        generation: u64,
        additions: Vec<HierarchyPath>,
        removals: Vec<HierarchyPath>,
        cancellation: &RequestCancellation,
    ) -> Result<u64, LifecycleError> {
        let _writer = cancellation.wait_for(self.writer.lock()).await?;
        let mut connection = self.database.connect()?;
        let transaction = cancellation
            .wait_for(begin_role_event_mutation(
                &mut connection,
                MutationClassification::LifecycleDependenciesEdited,
            ))
            .await??;
        let attempt = cancellation
            .wait_for(async {
                pause_after_planning_edit_transaction_for_test().await;
                execute_in_transaction(&transaction, document_command).await?;
                edit_action_dependencies_in_transaction(
                    &transaction,
                    workspace_id,
                    path,
                    generation,
                    additions,
                    removals,
                )
                .await
            })
            .await;
        finish_cancellable_planning_edit(transaction, attempt, cancellation).await
    }

    pub(super) async fn edit_document_under_planning_transition(
        &self,
        document_command: &NormalizedCommand,
        cancellation: &RequestCancellation,
    ) -> Result<CommandResult, LifecycleError> {
        let _writer = cancellation.wait_for(self.writer.lock()).await?;
        let mut connection = self.database.connect()?;
        let transaction = cancellation
            .wait_for(super::transaction_boundary::begin_mutation(
                &mut connection,
                MutationProcedure::ExecuteCoordinationCommand,
                document_command.mutation_classification(),
            ))
            .await??;
        let attempt = cancellation
            .wait_for(async {
                let result = execute_in_transaction(&transaction, document_command)
                    .await
                    .map_err(LifecycleError::from);
                if result.is_ok() {
                    pause_after_planning_edit_transaction_for_test().await;
                }
                result
            })
            .await;
        finish_cancellable_planning_edit(transaction, attempt, cancellation).await
    }

    pub(super) async fn reopen_accepted(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        reason: String,
    ) -> Result<u64, LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::ReopenAcceptedAction,
            MutationClassification::LifecycleAcceptedReopened,
        )
        .await?;
        let attempt = async {
            let accepted = latest_action(&transaction, workspace_id, path).await?;
            if accepted.generation != generation {
                return Err(LifecycleError::StaleGeneration {
                    expected: accepted.generation,
                    observed: generation,
                });
            }
            if accepted.state != StoredAssignmentState::Accepted
                || accepted.stage != LifecycleStage::TaskReview
                || accepted.action != StoredActionKind::Review
            {
                return Err(LifecycleError::Corrupt(
                    "only an accepted task review can reopen implementation".into(),
                ));
            }
            require_action_mutation_allowed(&transaction, &accepted).await?;
            let affected = recursively_dependent_actions(&transaction, workspace_id, path).await?;
            let invalidated_action_ids = affected
                .iter()
                .map(|action| action.action_id.clone())
                .collect::<Vec<_>>();
            if !invalidated_action_ids.contains(&accepted.action_id) {
                return Err(LifecycleError::Corrupt(
                    "accepted task review is absent from its correction closure".into(),
                ));
            }
            let affected_refs = affected.iter().collect::<Vec<_>>();
            reject_nonterminal_operations(&transaction, &affected_refs).await?;
            let released_assignment_ids = active_reservations(&transaction, &affected_refs).await?;
            let replacement_actions =
                replacement_actions_for_correction(&transaction, workspace_id, affected).await?;
            let observed = project_stage(&transaction, workspace_id, &accepted.project_path)
                .await?
                .ok_or_else(|| LifecycleError::NotStarted(accepted.project_path.clone()))?;
            let lifecycle_rewind = if observed == LifecycleStage::PlanningReview {
                None
            } else {
                recovery_rewind_advance(
                    observed,
                    TransitionTrigger::AcceptedTaskReviewReopened,
                    ContextDigest::parse(sha256::digest_hex(reason.as_bytes()))
                        .expect("sha256 helper emits a context digest"),
                )?
            };
            for assignment_id in &released_assignment_ids {
                release_git_reservation_in_transaction(
                    &transaction,
                    assignment_id,
                    ReservationRelease::PlanningRevision,
                )
                .await?;
            }
            let payload = RoleEventPayload::AcceptedReopened {
                accepted_action_id: accepted.action_id,
                invalidated_action_ids,
                released_assignment_ids,
                replacement_actions,
                lifecycle_rewind,
                reason,
            };
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "accepted_reopened",
                path,
                &payload,
                &payload,
            )
            .await
        }
        .await;
        match attempt {
            Ok(cursor) => {
                transaction.commit().await?;
                Ok(cursor)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    pub(super) async fn resolve_finding(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        finding_id: String,
        reason: String,
    ) -> Result<u64, LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_role_event_mutation(
            &mut connection,
            MutationClassification::LifecycleFindingResolved,
        )
        .await?;
        let attempt = async {
            if path.kind() == EntityKind::Project
                && let Some(session) =
                    read_current_planning_session(&transaction, workspace_id, path).await?
                && session.generation == generation
                && session.context_digest == *context_digest
                && session.state == PlanningSessionStateInput::Drafting
            {
                require_resolvable_finding(&transaction, workspace_id, path, &finding_id).await?;
                let payload = RoleEventPayload::FindingResolved {
                    finding_id,
                    path: path.clone(),
                    reason,
                    planning_review_correction: None,
                };
                return append_role_event_in_transaction(
                    &transaction,
                    workspace_id,
                    "finding_resolved",
                    path,
                    &payload,
                    &payload,
                )
                .await;
            }
            let mut action =
                action_for_recovery(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            require_action_mutation_allowed(&transaction, &action).await?;
            require_resolvable_finding(&transaction, workspace_id, path, &finding_id).await?;
            let planning_review_correction = if action.stage == LifecycleStage::PlanningReview
                && action.role == CoordinationRole::Reviewer
                && action.action == StoredActionKind::Review
                && action.state == StoredAssignmentState::CheckedOut
            {
                action.state = StoredAssignmentState::Returned;
                let project_path = action.project_path.clone();
                let planning_state =
                    planning_projection_state(&transaction, workspace_id, &project_path).await?;
                let candidate_snapshot = planning_state.candidate.clone().ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "planning finding correction has no candidate snapshot".into(),
                    )
                })?;
                let interrupted_stage = planning_state.interrupted_stage.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "planning finding correction has no interrupted stage".into(),
                    )
                })?;
                if action.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
                    || action.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
                {
                    return Err(LifecycleError::StaleContext);
                }
                let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "planning finding correction has no checked-out assignment".into(),
                    )
                })?;
                release_git_reservation_in_transaction(
                    &transaction,
                    assignment_id,
                    ReservationRelease::CheckIn,
                )
                .await?;
                let discarded_action_ids = candidate_return_discarded_action_ids(
                    &transaction,
                    workspace_id,
                    &project_path,
                    planning_state.accepted.as_ref(),
                    &candidate_snapshot,
                )
                .await?;
                let replacement_author = None;
                let accepted_snapshot = planning_state.accepted;
                let lifecycle_resume = planning_review_resume_advance(
                    interrupted_stage,
                    TransitionTrigger::PlanningFindingCorrected,
                    candidate_review_basis_digest(
                        accepted_snapshot.as_ref(),
                        &candidate_snapshot,
                        "returned",
                    ),
                )?;
                Some(Box::new(PlanningReviewCorrection {
                    action,
                    accepted_snapshot,
                    candidate_snapshot,
                    interrupted_stage,
                    discarded_action_ids,
                    replacement_author,
                    lifecycle_resume,
                }))
            } else {
                None
            };
            let payload = RoleEventPayload::FindingResolved {
                finding_id,
                path: path.clone(),
                reason,
                planning_review_correction,
            };
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                "finding_resolved",
                path,
                &payload,
                &payload,
            )
            .await
        }
        .await;
        match attempt {
            Ok(cursor) => {
                transaction.commit().await?;
                Ok(cursor)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    #[cfg(test)]
    pub(super) async fn lifecycle_status(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<StatusView, LifecycleError> {
        self.lifecycle_status_with_review_page(workspace_id, scope, ReviewPageInput::default())
            .await
    }

    pub(super) async fn lifecycle_status_with_review_page(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
        review_page: ReviewPageInput,
    ) -> Result<StatusView, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let project = project_of(scope);
        require_entity_exists(&transaction, workspace_id, scope).await?;
        let stage = project_stage(&transaction, workspace_id, &project)
            .await?
            .ok_or_else(|| LifecycleError::NotStarted(project.clone()))?;
        let actions = read_actions_bounded(&transaction, workspace_id, scope).await?;
        let mut action_views = Vec::with_capacity(actions.len());
        for action in &actions {
            action_views.push(action_status_view(&transaction, action).await?);
        }
        let planning_state =
            planning_projection_state(&transaction, workspace_id, &project).await?;
        let reconciliation = super::direct_reopen_storage::current_reconciliation_in_transaction(
            &transaction,
            workspace_id,
            &project.to_string(),
        )
        .await?;
        let mut planning = planning_status_view(&planning_state);
        planning.session =
            read_current_authorized_planning_session(&transaction, workspace_id, &project)
                .await?
                .map(|session| session.view());
        let review_status =
            read_review_status_in_transaction(&transaction, workspace_id, scope, review_page)
                .await
                .map_err(lifecycle_review_status_error)?;
        let generated_operation =
            current_git_operation(&transaction, workspace_id, &project, "generated_plans").await?;
        let publication =
            current_git_operation(&transaction, workspace_id, &project, "publication").await?;
        let closure =
            super::closure_status::read_current(&transaction, &workspace_id.to_string(), scope)
                .await?;
        let workspace = workspace_status_by_id(&transaction, workspace_id).await?;
        let git_evidence = self.git_evidence(workspace_id, scope).await?;
        let status = StatusView {
            workspace,
            scope: Some(ScopedStatusView {
                scope: scope.to_string(),
                lifecycle_stage: stage.into(),
                reconciliation,
                planning,
                closure,
                actions: action_views,
                findings: review_status.findings,
                finding_count: review_status.finding_count,
                findings_truncated: review_status.findings_truncated,
                current_clean_evidence_count: review_status.current_clean_evidence_count,
                current_changes_requested_evidence_count: review_status
                    .current_changes_requested_evidence_count,
                review_records: review_status.review_records,
                git_evidence,
                generated_operation,
                publication,
            }),
        };
        transaction.commit().await?;
        Ok(status)
    }

    pub(super) async fn concern_scope_status(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<ConcernScopeStatusView, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let project = project_of(scope);
        require_entity_exists(&transaction, workspace_id, scope).await?;
        let stage = project_stage(&transaction, workspace_id, &project)
            .await?
            .ok_or_else(|| LifecycleError::NotStarted(project.clone()))?;
        let actions = read_actions_bounded(&transaction, workspace_id, scope).await?;
        let mut action_views = Vec::with_capacity(actions.len());
        let mut dependency_edges = Vec::new();
        for action in &actions {
            dependency_edges.extend(action.dependencies.iter().map(|dependency| {
                DependencyEdgeView {
                    precedent: Some(dependency.to_string()),
                    dependent: action.target_path.to_string(),
                }
            }));
            action_views.push(action_status_view(&transaction, action).await?);
        }
        let planning_state =
            planning_projection_state(&transaction, workspace_id, &project).await?;
        let reconciliation = super::direct_reopen_storage::current_reconciliation_in_transaction(
            &transaction,
            workspace_id,
            &project.to_string(),
        )
        .await?;
        let review_status = read_review_status_in_transaction(
            &transaction,
            workspace_id,
            scope,
            ReviewPageInput::default(),
        )
        .await
        .map_err(lifecycle_review_status_error)?;
        let mut planning = planning_status_view(&planning_state);
        planning.session =
            read_current_authorized_planning_session(&transaction, workspace_id, &project)
                .await?
                .map(|session| session.view());
        let closure =
            super::closure_status::read_current(&transaction, &workspace_id.to_string(), scope)
                .await?;
        let result = ConcernScopeStatusView {
            scope: scope.to_string(),
            lifecycle_stage: stage.into(),
            reconciliation,
            planning,
            closure,
            actions: action_views,
            dependency_edges,
            findings: review_status.findings,
            finding_count: review_status.finding_count,
            findings_truncated: review_status.findings_truncated,
            current_clean_evidence_count: review_status.current_clean_evidence_count,
            current_changes_requested_evidence_count: review_status
                .current_changes_requested_evidence_count,
        };
        transaction.commit().await?;
        Ok(result)
    }

    pub(super) async fn caller_workspace_status(
        &self,
        provenance_key: &WorkspaceProvenanceKey,
        canonical_repository: &CanonicalRepositoryRoot,
    ) -> Result<StatusView, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_deferred_read(&mut connection).await?;
        let runtime = query_workspace_runtime(
            &transaction,
            "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                    display_label
             FROM coordination_workspace_runtime
             WHERE provenance_key = ? OR canonical_repository = ?
             ORDER BY workspace_id
             LIMIT 2",
            vec![
                Value::Text(provenance_key.as_str().to_owned()),
                Value::Text(canonical_repository.as_str().to_owned()),
            ],
        )
        .await?;
        let workspace = match runtime {
            Some(runtime)
                if runtime.provenance_key() == provenance_key
                    && runtime.canonical_repository() == canonical_repository =>
            {
                workspace_status_by_id(&transaction, runtime.workspace_id()).await?
            }
            Some(_) => {
                return Err(LifecycleError::Corrupt(
                    "caller provenance collides with a different workspace identity".into(),
                ));
            }
            None => WorkspaceStatusView {
                registered: false,
                workspace_key: provenance_key.clone(),
                cursor: None,
                project_paths: Vec::new(),
            },
        };
        transaction.commit().await?;
        Ok(StatusView {
            workspace,
            scope: None,
        })
    }

    pub(super) async fn planning_readback(
        &self,
        workspace_id: &WorkspaceId,
        scope: &HierarchyPath,
    ) -> Result<PlanningReadbackView, LifecycleError> {
        let mut connection = self.database.connect()?;
        let transaction = begin_deferred_read(&mut connection).await?;
        let result = async {
            let project = project_of(scope);
            let planning_state = if project_stage(&transaction, workspace_id, &project)
                .await?
                .is_some()
            {
                planning_projection_state(&transaction, workspace_id, &project).await?
            } else {
                PlanningProjectionState {
                    accepted: None,
                    candidate: None,
                    interrupted_stage: None,
                    candidate_origin: None,
                    resume_stage: None,
                }
            };
            let current =
                current_validated_dependency_state(&transaction, workspace_id, &project).await?;
            let actions = current
                .actions
                .iter()
                .filter(|action| {
                    action.target_path == *scope || action.target_path.is_descendant_of(scope)
                })
                .cloned()
                .collect::<Vec<_>>();
            let selected_action = actions
                .iter()
                .filter(|action| action.target_path == *scope)
                .max_by_key(|action| (action.generation, action.precedence));
            let selected_snapshot = match selected_action {
                Some(action) => action_snapshot_view(action)?,
                None => None,
            }
            .or_else(|| {
                planning_state
                    .candidate
                    .as_ref()
                    .or(planning_state.accepted.as_ref())
                    .map(snapshot_basis_view)
            });
            let mut planning = planning_status_view(&planning_state);
            planning.session =
                read_current_authorized_planning_session(&transaction, workspace_id, &project)
                    .await?
                    .map(|session| session.view());
            Ok(PlanningReadbackView {
                selected_snapshot,
                planning,
                dependencies: current.dependencies.display_rows(scope),
            })
        }
        .await;
        finish_deferred_role_read(transaction, result).await
    }

    pub(super) async fn assignment_view_for_action(
        &self,
        action: &ActionRecord,
    ) -> Result<AssignmentView, LifecycleError> {
        let connection = self.database.connect()?;
        assignment_view(&connection, action).await
    }

    pub(super) async fn action_title_and_objective(
        &self,
        action: &ActionRecord,
    ) -> Result<(String, String), LifecycleError> {
        let connection = self.database.connect()?;
        action_title_and_objective(&connection, action).await
    }

    pub(super) async fn require_action_mutation_allowed(
        &self,
        action: &ActionRecord,
    ) -> Result<(), LifecycleError> {
        let connection = self.database.connect()?;
        require_action_mutation_allowed(&connection, action).await
    }

    pub(super) async fn core_workspace_cursor(
        &self,
        workspace_id: &WorkspaceId,
    ) -> Result<u64, LifecycleError> {
        let connection = self.database.connect()?;
        scalar_u64(
            &connection,
            "SELECT COALESCE(MAX(last_workspace_sequence), 0)
             FROM coordination_projection_metadata WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
    }

    pub(super) async fn workspace_cursor(
        &self,
        workspace_id: &WorkspaceId,
    ) -> Result<u64, LifecycleError> {
        let connection = self.database.connect()?;
        Ok(workspace_allocation_cursor(&connection, workspace_id)
            .await?
            .get())
    }

    pub(super) async fn record_verification_bundle(
        &self,
        workspace_id: &WorkspaceId,
        action: &ActionRecord,
        context: &FrozenAssignmentContext,
        bundle: &super::role::VerificationBundle,
        git_observation: &RepositoryObservation,
    ) -> Result<u64, LifecycleError> {
        Box::pin(self.record_verification_bundle_cancellable(
            workspace_id,
            action,
            context,
            bundle,
            git_observation,
            &RequestCancellation::pending(),
        ))
        .await
    }

    pub(super) async fn record_verification_bundle_cancellable(
        &self,
        workspace_id: &WorkspaceId,
        action: &ActionRecord,
        context: &FrozenAssignmentContext,
        bundle: &super::role::VerificationBundle,
        git_observation: &RepositoryObservation,
        cancellation: &RequestCancellation,
    ) -> Result<u64, LifecycleError> {
        let workflow_contract_digest = active_workflow()
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?
            .contract_digest()
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        if bundle.workspace_id != workspace_id.to_string()
            || bundle.path != action.target_path.to_string()
            || bundle.generation != action.generation
            || bundle.context_digest != context.context_digest.as_str()
            || bundle.policy_blob != context.policy_blob_id
            || bundle.policy_digest != context.policy_digest.as_str()
            || bundle.workflow_contract_digest != workflow_contract_digest
            || bundle.repository_basis != context.repository_basis
            || bundle.role != action.role.into()
            || bundle.stage != action.stage.into()
            || bundle.bundle_digest
                != super::verification::verification_bundle_digest(bundle)
                    .map_err(LifecycleError::Serialize)?
        {
            return Err(LifecycleError::IncompleteVerificationGate);
        }
        if git_observation.repository_directory().as_str()
            != context.repository_basis.repository_root
            || git_observation.worktree_root().as_str() != context.repository_basis.worktree_root
            || git_observation.head_reference() != context.repository_basis.branch
        {
            return Err(LifecycleError::IncompleteVerificationGate);
        }
        let git_observation_json = serde_json::to_string(git_observation)?;
        let git_observation_digest = sha256::digest_hex(git_observation_json.as_bytes());
        let required_check_count = usize::try_from(bundle.required_check_count)
            .map_err(|_| LifecycleError::IncompleteVerificationGate)?;
        let (selected_passed, required_gate) = super::verification::verification_outcome(
            required_check_count,
            &bundle.results,
            &bundle.omitted_checks,
        );
        if bundle.selected_passed != selected_passed || bundle.required_gate != required_gate {
            return Err(LifecycleError::IncompleteVerificationGate);
        }
        if matches!(
            super::verification::verification_state(bundle),
            super::role::control_contract::VerificationState::Incomplete
                | super::role::control_contract::VerificationState::UnsafeCleanup
        ) {
            return Err(LifecycleError::IncompleteVerificationGate);
        }
        let assignment_id = action
            .assignment_id
            .clone()
            .ok_or_else(|| LifecycleError::Corrupt("verification assignment is missing".into()))?;
        let exact_observation_digest = git_observation_digest.clone();
        let payload = RoleEventPayload::VerificationRecorded {
            run_id: super::domain::VerificationRunId::generate().to_string(),
            assignment_id: assignment_id.clone(),
            context_digest: context.context_digest.clone(),
            policy_blob_id: context.policy_blob_id.clone(),
            policy_digest: context.policy_digest.clone(),
            bundle_digest: bundle.bundle_digest.clone(),
            bundle_json: serde_json::to_string(bundle)?,
            git_observation_digest,
            git_observation_json,
        };
        let _writer = cancellation.wait_for(self.writer.lock()).await?;
        let mut connection = self.database.connect()?;
        let transaction = cancellation
            .wait_for(begin_role_event_mutation(
                &mut connection,
                MutationClassification::LifecycleVerificationRecorded,
            ))
            .await??;
        let attempt = cancellation
            .wait_for(async {
                let existing = scalar_u64(
                    &transaction,
                    "SELECT COUNT(*) FROM coordination_verification_runs
                     WHERE assignment_id = ? AND bundle_digest = ?
                       AND git_observation_digest = ?",
                    vec![
                        Value::Text(assignment_id.to_string()),
                        Value::Text(bundle.bundle_digest.clone()),
                        Value::Text(exact_observation_digest),
                    ],
                )
                .await?;
                if existing == 1 {
                    return role_cursor(&transaction, workspace_id).await;
                }
                append_role_event_in_transaction(
                    &transaction,
                    workspace_id,
                    "verification_recorded",
                    &action.target_path,
                    &payload,
                    &payload,
                )
                .await
            })
            .await;
        finish_cancellable_planning_edit(transaction, attempt, cancellation).await
    }

    pub(super) async fn require_terminal_verification_gate(
        &self,
        action: &ActionRecord,
        context: &FrozenAssignmentContext,
    ) -> Result<Option<RepositoryObservation>, LifecycleError> {
        let accepted = load_accepted_policy(
            Path::new(&context.repository_basis.worktree_root),
            GitObjectId::parse(context.repository_basis.base_commit.clone())
                .map_err(|_| LifecycleError::IncompleteVerificationGate)?,
        )
        .await
        .map_err(|_| LifecycleError::IncompleteVerificationGate)?;
        if accepted.blob_id().as_str() != context.policy_blob_id
            || accepted.digest() != &context.policy_digest
        {
            return Err(LifecycleError::IncompleteVerificationGate);
        }
        let required_check_ids = accepted
            .policy()
            .applicable(action.role, action.stage, action.target_path.kind())
            .map_err(|_| LifecycleError::IncompleteVerificationGate)?
            .into_iter()
            .filter(|definition| definition.disposition() == CheckDisposition::Required)
            .map(|definition| definition.id().to_owned())
            .collect::<Vec<_>>();
        let assignment_id = action
            .assignment_id
            .as_ref()
            .ok_or(LifecycleError::IncompleteVerificationGate)?;
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT context_digest, policy_blob_id, policy_digest, bundle_digest, bundle_json,
                        git_observation_digest, git_observation_json
                 FROM coordination_verification_runs
                 WHERE assignment_id = ?
                 ORDER BY recorded_sequence DESC LIMIT 1",
                vec![Value::Text(assignment_id.to_string())],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Err(LifecycleError::IncompleteVerificationGate);
        };
        let stored_context = row.get::<String>(0)?;
        let stored_policy_blob = row.get::<String>(1)?;
        let stored_policy_digest = row.get::<String>(2)?;
        let stored_bundle_digest = row.get::<String>(3)?;
        let bundle =
            serde_json::from_str::<super::role::VerificationBundle>(&row.get::<String>(4)?)?;
        let stored_observation_digest = row.get::<String>(5)?;
        let stored_observation_json = row.get::<String>(6)?;
        let stored_observation =
            serde_json::from_str::<RepositoryObservation>(&stored_observation_json)?;
        let current_observation =
            inspect_worktree(Path::new(&context.repository_basis.worktree_root))
                .await
                .map_err(|_| LifecycleError::IncompleteVerificationGate)?;
        let expected_required = required_check_ids.iter().collect::<BTreeSet<_>>();
        let observed_required = bundle
            .results
            .iter()
            .filter(|result| result.disposition == super::role::CheckDispositionInput::Required)
            .map(|result| &result.id)
            .collect::<BTreeSet<_>>();
        let required_check_count = usize::try_from(bundle.required_check_count)
            .map_err(|_| LifecycleError::IncompleteVerificationGate)?;
        let (selected_passed, required_gate) = super::verification::verification_outcome(
            required_check_count,
            &bundle.results,
            &bundle.omitted_checks,
        );
        let workflow_contract_digest = active_workflow()
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?
            .contract_digest()
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        let expected_gate = if required_check_ids.is_empty() {
            super::role::RequiredGateOutcome::NotApplicable
        } else {
            super::role::RequiredGateOutcome::Passed
        };
        if stored_context != context.context_digest.as_str()
            || stored_policy_blob != context.policy_blob_id
            || stored_policy_digest != context.policy_digest.as_str()
            || stored_bundle_digest != bundle.bundle_digest
            || bundle.workspace_id != action.workspace_id.to_string()
            || bundle.path != action.target_path.to_string()
            || bundle.generation != action.generation
            || bundle.context_digest != context.context_digest.as_str()
            || bundle.policy_blob != context.policy_blob_id
            || bundle.policy_digest != context.policy_digest.as_str()
            || bundle.workflow_contract_digest != workflow_contract_digest
            || bundle.repository_basis != context.repository_basis
            || bundle.role != action.role.into()
            || bundle.stage != action.stage.into()
            || required_check_count != required_check_ids.len()
            || observed_required != expected_required
            || bundle.selected_passed != selected_passed
            || bundle.required_gate != required_gate
            || required_gate != expected_gate
            || stored_observation_digest != sha256::digest_hex(stored_observation_json.as_bytes())
            || stored_observation.repository_directory().as_str()
                != context.repository_basis.repository_root
            || stored_observation.worktree_root().as_str() != context.repository_basis.worktree_root
            || stored_observation.head_reference() != context.repository_basis.branch
            || current_observation != stored_observation
            || bundle.bundle_digest
                != super::verification::verification_bundle_digest(&bundle)
                    .map_err(LifecycleError::Serialize)?
        {
            return Err(LifecycleError::IncompleteVerificationGate);
        }
        Ok(Some(stored_observation))
    }

    #[cfg(test)]
    pub(super) async fn role_projection_bytes(&self) -> Result<Vec<u8>, LifecycleError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT payload_json FROM coordination_role_events ORDER BY sequence",
                Vec::<Value>::new(),
            )
            .await?;
        let mut payloads = Vec::new();
        while let Some(row) = rows.next().await? {
            let payload: RoleEventPayload = serde_json::from_str(&row.get::<String>(0)?)?;
            payloads.push(payload);
        }
        let mut rows = connection
            .sql_query(
                "SELECT workspace_id, project_path, accepted_snapshot_id,
                        accepted_snapshot_digest, candidate_snapshot_id,
                        candidate_snapshot_digest, interrupted_stage, last_sequence
                 FROM coordination_project_planning_projection
                 ORDER BY workspace_id, project_path",
                Vec::<Value>::new(),
            )
            .await?;
        let mut planning = Vec::new();
        while let Some(row) = rows.next().await? {
            planning.push(serde_json::json!({
                "workspace_id": row.get::<String>(0)?,
                "project_path": row.get::<String>(1)?,
                "accepted_snapshot_id": row.get::<Option<String>>(2)?,
                "accepted_snapshot_digest": row.get::<Option<String>>(3)?,
                "candidate_snapshot_id": row.get::<Option<String>>(4)?,
                "candidate_snapshot_digest": row.get::<Option<String>>(5)?,
                "interrupted_stage": row.get::<Option<String>>(6)?,
                "last_sequence": row.get::<i64>(7)?,
            }));
        }
        serde_json::to_vec(&serde_json::json!({
            "events": payloads,
            "planning": planning,
        }))
        .map_err(LifecycleError::Serialize)
    }

    #[cfg(test)]
    pub(super) async fn assignment_projection_bytes(&self) -> Result<Vec<u8>, LifecycleError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .sql_query(
                "SELECT assignment_id, workspace_id, target_path, generation, role,
                        action_kind, state, context_digest, planning_snapshot_id,
                        git_basis_id, last_sequence
                 FROM coordination_assignments ORDER BY assignment_id",
                Vec::<Value>::new(),
            )
            .await?;
        let mut assignments = Vec::new();
        while let Some(row) = rows.next().await? {
            assignments.push(serde_json::json!({
                "assignment_id": row.get::<String>(0)?,
                "workspace_id": row.get::<String>(1)?,
                "target_path": row.get::<String>(2)?,
                "generation": row.get::<i64>(3)?,
                "role": row.get::<String>(4)?,
                "action_kind": row.get::<String>(5)?,
                "state": row.get::<String>(6)?,
                "context_digest": row.get::<String>(7)?,
                "planning_snapshot_id": row.get::<String>(8)?,
                "git_basis_id": row.get::<String>(9)?,
                "last_sequence": row.get::<i64>(10)?,
            }));
        }
        serde_json::to_vec(&assignments).map_err(LifecycleError::Serialize)
    }

    pub(super) async fn purge_workspace(
        &self,
        workspace_id: &WorkspaceId,
    ) -> Result<(), LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::PurgeWorkspace,
            MutationClassification::LifecyclePurgeWorkspace,
        )
        .await?;
        let workspace = Value::Text(workspace_id.to_string());
        transaction
            .sql_execute(
                "INSERT INTO coordination_purge_guard (workspace_id) VALUES (?)",
                vec![workspace.clone()],
            )
            .await?;
        super::direct_reopen_storage::purge_workspace(&transaction, workspace_id).await?;
        super::issue_storage::purge_workspace(&transaction, workspace_id).await?;
        super::sequence_storage::purge_workspace(&transaction, workspace_id).await?;
        super::review_graph_storage::purge_workspace(&transaction, workspace_id)
            .await
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        for statement in [
            "DELETE FROM coordination_create_receipts
             WHERE actor_workspace_id = ? OR target_workspace_id = ?",
            "DELETE FROM coordination_publication_attestations WHERE operation_id IN (
                SELECT operation_id FROM coordination_git_operations WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_git_operation_files WHERE operation_id IN (
                SELECT operation_id FROM coordination_git_operations WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_git_span_commits WHERE git_span_id IN (
                SELECT git_span_id FROM coordination_git_spans WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_assignment_dependencies WHERE assignment_id IN (
                SELECT assignment_id FROM coordination_assignments WHERE workspace_id = ?
            ) OR depends_on_assignment_id IN (
                SELECT assignment_id FROM coordination_assignments WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_action_dependencies WHERE action_id IN (
                SELECT action_id FROM coordination_action_projection WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_planning_resolution_targets WHERE link_id IN (
                SELECT link_id FROM coordination_planning_resolution_links WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_revision_sections WHERE revision_id IN (
                SELECT revision_id FROM coordination_document_revisions WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_snapshot_revisions WHERE snapshot_id IN (
                SELECT snapshot_id FROM coordination_planning_snapshots WHERE workspace_id = ?
            )",
            "DELETE FROM coordination_project_repository_projection WHERE project_entity_id IN (
                SELECT entity_id FROM coordination_entity_projection WHERE workspace_id = ?
            )",
        ] {
            let parameter_count = statement.bytes().filter(|byte| *byte == b'?').count();
            transaction
                .sql_execute(statement, vec![workspace.clone(); parameter_count])
                .await?;
        }
        for table in [
            "coordination_import_receipts",
            "coordination_verification_evidence",
            "coordination_verification_definitions",
            "coordination_verification_runs",
            "coordination_findings",
            "coordination_planning_review_evidence",
            "coordination_bootstrap_packets",
            "coordination_planning_snapshots",
            "coordination_document_revisions",
            "coordination_document_sections",
            "coordination_git_operations",
            "coordination_git_spans",
            "coordination_git_bases",
            "coordination_assignments",
            "coordination_git_worktrees",
            "coordination_role_assignment_context",
            "coordination_action_projection",
            "coordination_lifecycle_decisions",
            "coordination_planning_session_projection",
            "coordination_planning_session_history",
            "coordination_project_planning_projection",
            "coordination_version_decisions",
            "coordination_cycle_publication_receipts",
            "coordination_cycle_cleanup_attempts",
            "coordination_cycle_cleanup_receipts",
            "coordination_sprawl_results",
            "coordination_planning_resolution_links",
            "coordination_project_finalization_receipts",
            "coordination_document_projection",
            "coordination_allocation_history",
            "coordination_entity_projection",
            "coordination_repository_projection",
            "coordination_projection_metadata",
            "coordination_role_projection_metadata",
            "coordination_workspace_cursor",
            "coordination_workspace_runtime",
            "coordination_command_receipts",
            "coordination_role_events",
            "coordination_closure_events",
            "coordination_events",
            "coordination_workspace_projection",
        ] {
            let statement = format!("DELETE FROM {table} WHERE workspace_id = ?");
            transaction
                .sql_execute(&statement, vec![workspace.clone()])
                .await?;
        }
        transaction
            .sql_execute(
                "DELETE FROM coordination_git_events
                 WHERE json_extract(envelope_json, '$.workspace_id') = ?",
                vec![workspace.clone()],
            )
            .await?;
        transaction
            .sql_execute(
                "DELETE FROM coordination_purge_guard WHERE workspace_id = ?",
                vec![workspace],
            )
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn append_role_event<C: Serialize>(
        &self,
        workspace_id: &WorkspaceId,
        command_kind: &str,
        subject: &HierarchyPath,
        command: &C,
        payload: &RoleEventPayload,
    ) -> Result<u64, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction =
            begin_role_event_mutation(&mut connection, payload.mutation_classification()).await?;
        let workspace_sequence = append_role_event_in_transaction(
            &transaction,
            workspace_id,
            command_kind,
            subject,
            command,
            payload,
        )
        .await?;
        transaction.commit().await?;
        Ok(workspace_sequence)
    }
}

async fn inspect_legal_work_in_connection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<LegalWorkInspection, LifecycleError> {
    let project = project_of(scope);
    let stage = project_stage(connection, workspace_id, &project)
        .await?
        .ok_or_else(|| LifecycleError::NotStarted(project.clone()))?;
    let current = current_validated_dependency_state(connection, workspace_id, &project).await?;
    let accepted_reviews =
        current_accepted_review_generations(connection, workspace_id, &project).await?;
    let direct_reopen_planning_accepted =
        direct_reopen_planning_is_accepted(connection, workspace_id, &project).await?;
    let mut scoped = current
        .actions
        .iter()
        .filter(|action| action.target_path == *scope || action.target_path.is_descendant_of(scope))
        .filter(|action| action_is_current_for_project_stage(stage, action.stage))
        .cloned()
        .collect::<Vec<_>>();
    scoped.sort_by(action_order);
    let active_assignment = scoped
        .iter()
        .find(|action| {
            matches!(
                action.state,
                StoredAssignmentState::CheckedOut | StoredAssignmentState::Blocked
            )
        })
        .cloned();

    let mut selectable = Vec::new();
    for action in scoped.iter().filter(|action| {
        action.state == StoredAssignmentState::Pending
            || action.state == StoredAssignmentState::Returned
    }) {
        if action.stage == LifecycleStage::SprawlReview
            && terminal_sprawl_result_exists(connection, workspace_id, action).await?
        {
            continue;
        }
        if (direct_reopen_planning_accepted || action.stage == LifecycleStage::PlanningReview)
            && task_review_implementation_is_complete(connection, workspace_id, action).await?
            && current
                .dependencies
                .is_action_eligible(action, &current.actions, &accepted_reviews)
        {
            selectable.push(action.clone());
        }
    }
    let scope_action = scoped
        .iter()
        .find(|action| {
            action.target_path == *scope
                && matches!(
                    action.state,
                    StoredAssignmentState::CheckedOut | StoredAssignmentState::Blocked
                )
        })
        .cloned()
        .or_else(|| {
            selectable
                .iter()
                .find(|action| action.target_path == *scope)
                .cloned()
        });
    let eligible_tasks = selectable
        .into_iter()
        .filter(|action| action.target_path.kind() == EntityKind::Task)
        .collect();
    Ok(LegalWorkInspection {
        affordance_cursor: checkout_affordance_cursor(connection, workspace_id).await?,
        active_assignment,
        scope_action,
        eligible_tasks,
        available_cycles: sequence_availability::derive_sequence_availability_for_scope(
            connection,
            workspace_id,
            scope,
        )
        .await?,
        workspace_cursor: workspace_allocation_cursor(connection, workspace_id)
            .await?
            .get(),
    })
}

async fn terminal_sprawl_result_exists(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<bool, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_sprawl_results
             WHERE workspace_id = ? AND action_id = ? AND current = 1 LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(action.action_id.clone()),
            ],
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

async fn validate_checkout_legal_work_in_transaction(
    connection: &Connection,
    request: &CheckoutReceiptRequest,
    mutation: &CheckoutMutation,
    inspected: &LegalWorkInspection,
    result_authority: &CheckoutResultAuthority,
) -> Result<(), LifecycleError> {
    let current =
        inspect_legal_work_in_connection(connection, request.workspace_id(), request.scope())
            .await?;
    if &current != inspected {
        return Err(LifecycleError::CheckoutAffordanceChanged {
            expected_cursor: inspected.affordance_cursor,
            current_cursor: current.affordance_cursor,
        });
    }

    let target = workspace_runtime_by_id(connection, request.workspace_id()).await?;
    if target.incarnation_id() != &request.target_incarnation {
        return Err(LifecycleError::CheckoutAffordanceChanged {
            expected_cursor: inspected.affordance_cursor,
            current_cursor: current.affordance_cursor,
        });
    }
    let project = project_of(request.scope());
    let execution =
        read_project_execution_binding(connection, request.workspace_id(), &project).await?;
    let actor = actor_runtime_for_identity(
        connection,
        &request.actor_provenance,
        &request.actor_repository,
    )
    .await?;
    if execution.workspace_id != *actor.workspace_id()
        || execution.incarnation != *actor.incarnation_id()
        || execution.provenance_key != *actor.provenance_key()
    {
        return Err(LifecycleError::CheckoutAffordanceChanged {
            expected_cursor: inspected.affordance_cursor,
            current_cursor: current.affordance_cursor,
        });
    }

    let (selected_action, _) = mutation.receipt_actions();
    let selection = request.request.selection();
    let candidate = current
        .scope_action
        .iter()
        .chain(current.eligible_tasks.iter())
        .find(|action| {
            action.target_path == *selection.path()
                && action.generation == selection.generation()
                && RoleInput::from(action.role) == selection.role()
                && ActionInput::from(action.action) == selection.action()
        });
    if candidate != Some(&selected_action)
        || selection.affordance_cursor() != current.affordance_cursor
    {
        return Err(LifecycleError::CheckoutAffordanceChanged {
            expected_cursor: selection.affordance_cursor(),
            current_cursor: current.affordance_cursor,
        });
    }

    let repository_basis = match mutation {
        CheckoutMutation::Existing { action } | CheckoutMutation::Resume { action } => {
            let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
                LifecycleError::Corrupt("active checkout action has no assignment identity".into())
            })?;
            authoritative_assignment_repository_basis(connection, assignment_id)
                .await
                .map_err(LifecycleError::Git)?
        }
        CheckoutMutation::Reserve(checkout)
        | CheckoutMutation::RetryAndReserve { checkout, .. } => {
            checkout.context.repository_basis.clone()
        }
    };
    let expected_digest = checkout_eligibility_digest(
        &selected_action,
        &CheckoutEligibilityContext {
            actor_workspace: &request.actor_provenance,
            actor_repository: &request.actor_repository,
            actor_worktree: &request.actor_worktree,
            repository_basis: &repository_basis,
            target_workspace: request.workspace_id(),
            scope: request.scope(),
            affordance_cursor: current.affordance_cursor,
        },
    )?;
    if selection.eligibility_digest() != expected_digest
        || selection
            .affordance_cursor()
            .checked_add(mutation.cursor_advance())
            != Some(result_authority.affordance_cursor)
    {
        return Err(LifecycleError::CheckoutAffordanceChanged {
            expected_cursor: selection.affordance_cursor(),
            current_cursor: current.affordance_cursor,
        });
    }
    Ok(())
}

async fn preflight_checkout_git_observation(
    mutation: &CheckoutMutation,
    affordance_cursor: u64,
) -> Result<Option<RepositoryObservation>, LifecycleError> {
    let checkout = match mutation {
        CheckoutMutation::Reserve(checkout)
        | CheckoutMutation::RetryAndReserve { checkout, .. } => checkout,
        CheckoutMutation::Existing { .. } | CheckoutMutation::Resume { .. } => return Ok(None),
    };
    let observation = inspect_worktree(&checkout.git_request.worktree_root)
        .await
        .map_err(GitStoreError::from)?;
    let current_basis = AssignmentGitBasis::capture(
        &observation,
        checkout.git_request.check_policy_digest.clone(),
        checkout.git_request.authorized_write_set.clone(),
    )
    .map_err(GitStoreError::from)?;
    if current_basis != checkout.git_basis {
        return Err(LifecycleError::CheckoutAffordanceChanged {
            expected_cursor: affordance_cursor,
            current_cursor: affordance_cursor,
        });
    }
    Ok(Some(observation))
}

pub(super) async fn append_issue_create_batch_event_in_transaction(
    connection: &Connection,
    mutation: &IssueCreateBatchEvent,
) -> Result<u64, LifecycleError> {
    let payload = RoleEventPayload::IssuesCreated {
        mutation: Box::new(mutation.clone()),
    };
    append_role_event_with_id_in_transaction(
        connection,
        &mutation.workspace_id,
        "issue_created",
        mutation.subject_path(),
        &payload,
        &payload,
        &mutation.role_event_id,
    )
    .await
}

pub(super) async fn append_issue_update_batch_event_in_transaction(
    connection: &Connection,
    mutation: &IssueUpdateBatchEvent,
) -> Result<u64, LifecycleError> {
    let payload = RoleEventPayload::IssuesUpdated {
        mutation: Box::new(mutation.clone()),
    };
    append_role_event_with_id_in_transaction(
        connection,
        &mutation.workspace_id,
        "issue_updated",
        mutation.subject_path(),
        &payload,
        &payload,
        &mutation.role_event_id,
    )
    .await
}

async fn begin_role_event_mutation<'connection>(
    connection: &'connection mut Connection,
    classification: MutationClassification,
) -> Result<MutationTransaction<'connection>, LifecycleError> {
    super::transaction_boundary::begin_mutation(
        connection,
        MutationProcedure::AppendRoleEvent,
        classification,
    )
    .await
    .map_err(LifecycleError::Backend)
}

pub(in crate::coordination) async fn finish_cancellable_planning_edit<T>(
    transaction: MutationTransaction<'_>,
    attempt: Result<Result<T, LifecycleError>, RequestCancelled>,
    cancellation: &RequestCancellation,
) -> Result<T, LifecycleError> {
    match attempt {
        Err(cancelled) => {
            transaction.rollback().await?;
            Err(cancelled.into())
        }
        Ok(Ok(_)) if cancellation.is_cancelled() => {
            transaction.rollback().await?;
            Err(RequestCancelled.into())
        }
        Ok(Ok(result)) => {
            // The final cancellation check above is the transaction's point of no return.
            // Once commit owns the transaction, always await it and report its exact outcome;
            // dropping or racing this future could leave the caller unsure whether data landed.
            pause_after_commit_point_of_no_return_for_test().await;
            transaction.commit().await?;
            Ok(result)
        }
        Ok(Err(error)) => {
            transaction.rollback().await?;
            Err(error)
        }
    }
}

async fn edit_action_dependencies_in_transaction(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    generation: u64,
    additions: Vec<HierarchyPath>,
    removals: Vec<HierarchyPath>,
) -> Result<u64, LifecycleError> {
    let mut action = latest_action(connection, workspace_id, path).await?;
    if action.generation != generation {
        return Err(LifecycleError::StaleGeneration {
            expected: action.generation,
            observed: generation,
        });
    }
    if action.action != StoredActionKind::Implement
        || !matches!(
            action.state,
            StoredAssignmentState::Pending | StoredAssignmentState::Returned
        )
    {
        return Err(LifecycleError::InvalidDependencyEdit(
            "dependencies may change only on pending or returned implementation work".into(),
        ));
    }
    require_action_mutation_allowed(connection, &action).await?;

    let mut graph =
        current_implementation_dependency_graph(connection, workspace_id, &action.project_path)
            .await?;
    validate_dependency_graph(&graph).map_err(LifecycleError::Corrupt)?;
    let current = graph.get_mut(path).ok_or_else(|| {
        LifecycleError::Corrupt("dependency target has no current implementation action".into())
    })?;
    for dependency in removals.into_iter().collect::<BTreeSet<_>>() {
        current.remove(&dependency);
    }
    for dependency in additions.into_iter().collect::<BTreeSet<_>>() {
        current.insert(dependency);
    }
    validate_dependency_graph(&graph).map_err(LifecycleError::InvalidDependencyEdit)?;

    action.dependencies = graph
        .remove(path)
        .ok_or_else(|| LifecycleError::Corrupt("validated dependency target disappeared".into()))?
        .into_iter()
        .collect();
    let payload = RoleEventPayload::DependenciesEdited { action };
    append_role_event_in_transaction(
        connection,
        workspace_id,
        "dependencies_edited",
        path,
        &payload,
        &payload,
    )
    .await
}

async fn current_implementation_dependency_graph(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<BTreeMap<HierarchyPath, BTreeSet<HierarchyPath>>, LifecycleError> {
    let actions = read_actions_bounded(connection, workspace_id, project_path).await?;
    let mut graph = BTreeMap::new();
    for action in actions
        .into_iter()
        .filter(|action| action.action == StoredActionKind::Implement)
    {
        if graph
            .insert(
                action.target_path.clone(),
                action.dependencies.into_iter().collect(),
            )
            .is_some()
        {
            return Err(LifecycleError::Corrupt(format!(
                "project '{project_path}' has multiple current implementation actions for one task"
            )));
        }
    }
    Ok(graph)
}

#[derive(Debug)]
struct CurrentValidatedDependencyState {
    actions: Vec<ActionRecord>,
    dependencies: ValidatedDependencyGraph,
}

#[derive(Debug)]
struct ValidatedDependencyGraph {
    dependencies: BTreeMap<HierarchyPath, BTreeSet<HierarchyPath>>,
    waves: Vec<Vec<HierarchyPath>>,
}

impl ValidatedDependencyGraph {
    fn new(dependencies: BTreeMap<HierarchyPath, BTreeSet<HierarchyPath>>) -> Result<Self, String> {
        if dependencies.len() > OBSERVABILITY_ACTION_LIMIT {
            return Err(format!(
                "dependency graph exceeds the {OBSERVABILITY_ACTION_LIMIT}-task bound"
            ));
        }
        let mut edge_count = 0_usize;
        let mut indegree = dependencies
            .keys()
            .cloned()
            .map(|path| (path, 0_usize))
            .collect::<BTreeMap<_, _>>();
        let mut dependents = BTreeMap::<HierarchyPath, BTreeSet<HierarchyPath>>::new();
        for (target, precedents) in &dependencies {
            if target.kind() != super::path::EntityKind::Task {
                return Err(format!("dependency target '{target}' is not a task"));
            }
            edge_count = edge_count
                .checked_add(precedents.len())
                .ok_or_else(|| "dependency edge count overflow".to_owned())?;
            if edge_count > OBSERVABILITY_DEPENDENCY_LIMIT {
                return Err(format!(
                    "dependency graph exceeds the {OBSERVABILITY_DEPENDENCY_LIMIT}-edge bound"
                ));
            }
            for precedent in precedents {
                if precedent.kind() != super::path::EntityKind::Task {
                    return Err(format!("dependency '{precedent}' is not a task"));
                }
                if precedent == target {
                    return Err(format!("task '{target}' cannot depend on itself"));
                }
                if project_of(precedent) != project_of(target) {
                    return Err(format!(
                        "dependency '{precedent}' is outside target project '{}'",
                        project_of(target)
                    ));
                }
                if !dependencies.contains_key(precedent) {
                    return Err(format!(
                        "dependency '{precedent}' has no current implementation task"
                    ));
                }
                *indegree.get_mut(target).expect("graph target initialized") += 1;
                dependents
                    .entry(precedent.clone())
                    .or_default()
                    .insert(target.clone());
            }
        }

        let mut ready = indegree
            .iter()
            .filter_map(|(path, degree)| (*degree == 0).then_some(path.clone()))
            .collect::<BTreeSet<_>>();
        let mut waves = Vec::new();
        let mut visited = 0_usize;
        while !ready.is_empty() {
            let wave = std::mem::take(&mut ready).into_iter().collect::<Vec<_>>();
            visited = visited.saturating_add(wave.len());
            let mut next = BTreeSet::new();
            for path in &wave {
                if let Some(children) = dependents.get(path) {
                    for child in children {
                        let degree = indegree
                            .get_mut(child)
                            .expect("dependent graph target initialized");
                        *degree -= 1;
                        if *degree == 0 {
                            next.insert(child.clone());
                        }
                    }
                }
            }
            waves.push(wave);
            ready = next;
        }
        if visited != dependencies.len() {
            return Err("dependency graph contains a cycle".into());
        }
        Ok(Self {
            dependencies,
            waves,
        })
    }

    fn display_rows(&self, scope: &HierarchyPath) -> Vec<DependencyEdgeView> {
        let mut rows = Vec::new();
        for (wave_index, wave) in self.waves.iter().enumerate() {
            for dependent in wave
                .iter()
                .filter(|path| *path == scope || path.is_descendant_of(scope))
            {
                if wave_index == 0 {
                    rows.push(DependencyEdgeView {
                        precedent: None,
                        dependent: dependent.to_string(),
                    });
                    continue;
                }
                for precedent in self
                    .dependencies
                    .get(dependent)
                    .expect("validated graph wave member")
                {
                    rows.push(DependencyEdgeView {
                        precedent: Some(precedent.to_string()),
                        dependent: dependent.to_string(),
                    });
                }
            }
        }
        rows
    }

    fn is_action_eligible(
        &self,
        action: &ActionRecord,
        actions: &[ActionRecord],
        accepted_reviews: &BTreeMap<HierarchyPath, u64>,
    ) -> bool {
        let dependencies = if action.action == StoredActionKind::Implement {
            let Some(precedents) = self.dependencies.get(&action.target_path) else {
                return false;
            };
            precedents
        } else {
            return action.dependencies.iter().all(|dependency| {
                closure_dependency_matches(action, dependency, actions, accepted_reviews)
            });
        };
        dependencies
            .iter()
            .all(|dependency| current_receipt_matches_action(dependency, actions, accepted_reviews))
    }
}

fn closure_dependency_matches(
    action: &ActionRecord,
    dependency: &HierarchyPath,
    actions: &[ActionRecord],
    accepted_reviews: &BTreeMap<HierarchyPath, u64>,
) -> bool {
    let prerequisite_stage = match action.stage {
        LifecycleStage::CycleCleanup => Some(LifecycleStage::CyclePublication),
        LifecycleStage::InitiativeReview => Some(LifecycleStage::CycleCleanup),
        LifecycleStage::ProjectFinalization => Some(LifecycleStage::SprawlReview),
        LifecycleStage::ProjectReview => Some(LifecycleStage::ProjectFinalization),
        _ => None,
    };
    if let Some(stage) = prerequisite_stage {
        return actions.iter().any(|candidate| {
            candidate.target_path == *dependency
                && candidate.stage == stage
                && candidate.state == StoredAssignmentState::Accepted
        });
    }
    current_receipt_matches_action(dependency, actions, accepted_reviews)
}

fn current_receipt_matches_action(
    path: &HierarchyPath,
    actions: &[ActionRecord],
    accepted_reviews: &BTreeMap<HierarchyPath, u64>,
) -> bool {
    let Some(generation) = accepted_reviews.get(path) else {
        return false;
    };
    actions.iter().any(|candidate| {
        candidate.target_path == *path
            && candidate.action == StoredActionKind::Review
            && candidate.generation == *generation
            && candidate.state == StoredAssignmentState::Accepted
    })
}

async fn current_accepted_review_generations(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<BTreeMap<HierarchyPath, u64>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT review_path, review_generation
             FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND disposition = 'accepted' AND current = 1
               AND (review_path = ? OR review_path LIKE ?)
             ORDER BY review_path, review_generation",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(format!("{project_path}/%")),
            ],
        )
        .await?;
    let mut accepted = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)?;
        let generation = from_i64(row.get::<i64>(1)?)?;
        if accepted.insert(path.clone(), generation).is_some() {
            return Err(LifecycleError::Corrupt(format!(
                "review path '{path}' has multiple current accepted receipts"
            )));
        }
    }
    Ok(accepted)
}

async fn current_validated_dependency_state(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<CurrentValidatedDependencyState, LifecycleError> {
    let actions = read_actions_bounded(connection, workspace_id, project_path).await?;
    let mut projected = BTreeMap::new();
    let mut implementation_actions = BTreeMap::new();
    for action in &actions {
        if action.action != StoredActionKind::Implement {
            continue;
        }
        if projected
            .insert(
                action.target_path.clone(),
                action.dependencies.iter().cloned().collect(),
            )
            .is_some()
        {
            return Err(LifecycleError::Corrupt(format!(
                "project '{project_path}' has multiple current implementation actions for one task"
            )));
        }
        implementation_actions.insert(action.action_id.clone(), action);
    }
    validate_dependency_projection(connection, workspace_id, &implementation_actions).await?;
    let dependencies = ValidatedDependencyGraph::new(projected).map_err(LifecycleError::Corrupt)?;
    Ok(CurrentValidatedDependencyState {
        actions,
        dependencies,
    })
}

async fn validate_dependency_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    current: &BTreeMap<String, &ActionRecord>,
) -> Result<(), LifecycleError> {
    if current.is_empty() {
        return Ok(());
    }
    let wanted = current.keys().cloned().collect::<BTreeSet<_>>();
    let mut authoritative = BTreeMap::<String, BTreeSet<HierarchyPath>>::new();
    for event in decode_role_events_in_transaction(connection).await? {
        if event.workspace_id != *workspace_id {
            continue;
        }
        let value = serde_json::to_value(&event.payload)?;
        collect_action_dependency_records(&value, &wanted, &mut authoritative)?;
    }
    for (action_id, action) in current {
        let expected = authoritative.get(action_id).ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "dependency projection disagrees with its ledger for action '{action_id}'"
            ))
        })?;
        let observed = action.dependencies.iter().cloned().collect::<BTreeSet<_>>();
        if expected != &observed {
            return Err(LifecycleError::Corrupt(format!(
                "dependency projection disagrees with its ledger for action '{action_id}'"
            )));
        }
    }
    Ok(())
}

fn collect_action_dependency_records(
    value: &serde_json::Value,
    wanted: &BTreeSet<String>,
    output: &mut BTreeMap<String, BTreeSet<HierarchyPath>>,
) -> Result<(), LifecycleError> {
    match value {
        serde_json::Value::Object(object) => {
            if let (Some(action_id), Some(dependencies)) = (
                object.get("action_id").and_then(serde_json::Value::as_str),
                object
                    .get("dependencies")
                    .and_then(serde_json::Value::as_array),
            ) && wanted.contains(action_id)
            {
                let dependencies = dependencies
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .ok_or_else(|| {
                                LifecycleError::Corrupt(
                                    "ledger action dependency is not a path".into(),
                                )
                            })
                            .and_then(|path| {
                                HierarchyPath::parse(path).map_err(LifecycleError::from)
                            })
                    })
                    .collect::<Result<BTreeSet<_>, _>>()?;
                output.insert(action_id.to_owned(), dependencies);
            }
            for child in object.values() {
                collect_action_dependency_records(child, wanted, output)?;
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                collect_action_dependency_records(child, wanted, output)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_dependency_graph(
    graph: &BTreeMap<HierarchyPath, BTreeSet<HierarchyPath>>,
) -> Result<(), String> {
    ValidatedDependencyGraph::new(graph.clone()).map(|_| ())
}

async fn append_role_event_in_transaction<C: Serialize>(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    command_kind: &str,
    subject: &HierarchyPath,
    command: &C,
    payload: &RoleEventPayload,
) -> Result<u64, LifecycleError> {
    let event_id = EventId::generate();
    append_role_event_with_id_in_transaction(
        connection,
        workspace_id,
        command_kind,
        subject,
        command,
        payload,
        &event_id,
    )
    .await
}

async fn append_atomic_assignment_checkout(
    connection: &Connection,
    action: &ActionRecord,
    git_request: GitCheckoutRequest,
    git_basis: &AssignmentGitBasis,
    git_observation: &RepositoryObservation,
    context: FrozenAssignmentContext,
    authority: FrozenCoordinatorAuthority,
) -> Result<(), LifecycleError> {
    let current = active_action_by_id(connection, &action.workspace_id, &action.action_id).await?;
    if current != *action || action.state != StoredAssignmentState::Pending {
        return Err(LifecycleError::ReplayConflict);
    }
    require_action_mutation_allowed(connection, action).await?;
    validate_static_assignment_authority(action, &context, &authority)?;
    if git_request.assignment_id != context.assignment_id
        || git_request.workspace_id != action.workspace_id
        || git_request.project_path != action.project_path
        || git_request.target_path != action.target_path
        || git_request.generation != action.generation
        || git_request.role != action.role
        || git_request.action != action.action.git_action()
        || git_request.context_digest != context.context_digest
        || git_request.planning_snapshot_id.as_str()
            != action
                .planning_snapshot_id
                .as_ref()
                .ok_or_else(|| LifecycleError::Corrupt("action has no snapshot ID".into()))?
                .as_str()
    {
        return Err(LifecycleError::Corrupt(
            "atomic checkout inputs do not describe one assignment".into(),
        ));
    }
    persist_preflighted_checkout_in_transaction(
        connection,
        &git_request,
        git_basis,
        git_observation,
    )
    .await?;
    let review_prerequisites = if is_boundary_review(action) {
        Some(freeze_action_prerequisites(connection, action).await?)
    } else {
        None
    };
    let mut checked_out = action.clone();
    checked_out.state = StoredAssignmentState::CheckedOut;
    checked_out.assignment_id = Some(context.assignment_id.clone());
    let payload = RoleEventPayload::AssignmentCheckedOut {
        action: checked_out,
        context: Box::new(context),
        authority: Box::new(authority),
        review_prerequisites,
    };
    append_role_event_in_transaction(
        connection,
        &action.workspace_id,
        "assignment_checked_out",
        &action.target_path,
        &payload,
        &payload,
    )
    .await?;
    Ok(())
}

async fn append_role_event_with_id_in_transaction<C: Serialize>(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    command_kind: &str,
    subject: &HierarchyPath,
    command: &C,
    payload: &RoleEventPayload,
    event_id: &EventId,
) -> Result<u64, LifecycleError> {
    let command_json = serde_json::to_string(command)?;
    let command_digest = sha256::digest_hex(command_json.as_bytes());
    let mut prior = connection
        .sql_query(
            "SELECT command_json, workspace_sequence
             FROM coordination_role_events WHERE workspace_id = ? AND command_digest = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(command_digest.clone()),
            ],
        )
        .await?;
    if let Some(row) = prior.next().await? {
        if row.get::<String>(0)? != command_json {
            return Err(LifecycleError::ReplayConflict);
        }
        return u64::try_from(row.get::<i64>(1)?)
            .map_err(|_| LifecycleError::Corrupt("negative role cursor".into()));
    }
    let workspace_sequence = role_cursor(connection, workspace_id)
        .await?
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("role cursor overflow".into()))?;
    let event_sequence = scalar_u64(
        connection,
        "SELECT COALESCE(MAX(sequence), 0) + 1 FROM coordination_role_events",
        Vec::new(),
    )
    .await?;
    let payload_json = serde_json::to_string(payload)?;
    let historical_allocation = current_historical_allocation_authority(
        connection,
        workspace_id,
        event_sequence,
        Some((event_id, payload)),
    )
    .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_role_events (
                sequence, event_id, workspace_sequence, workspace_id,
                historical_allocation_cursor, historical_allocation_source,
                historical_allocation_event_sequence, command_digest, command_kind,
                subject_path, command_json, payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Integer(historical_allocation.cursor().as_sql()),
                Value::Text(historical_allocation.source().to_owned()),
                Value::Integer(to_i64(historical_allocation.event_sequence())?),
                Value::Text(command_digest),
                Value::Text(command_kind.to_owned()),
                Value::Text(subject.to_string()),
                Value::Text(command_json),
                Value::Text(payload_json),
            ],
        )
        .await?;
    apply_role_payload(
        connection,
        workspace_id,
        payload,
        event_id,
        event_sequence,
        workspace_sequence,
    )
    .await?;
    reducer::planning_review::before_projection_metadata(matches!(
        payload,
        RoleEventPayload::PlanningSnapshotReturnedWithReview { .. }
            | RoleEventPayload::PlanningSnapshotAcceptedWithReview { .. }
    ))?;
    connection
        .sql_execute(
            "INSERT INTO coordination_role_projection_metadata (
                workspace_id, last_workspace_sequence, last_event_sequence
             ) VALUES (?, ?, ?)
             ON CONFLICT (workspace_id) DO UPDATE SET
                last_workspace_sequence = excluded.last_workspace_sequence,
                last_event_sequence = excluded.last_event_sequence",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(workspace_sequence)
}

fn preflight_submission_receipt(
    receipt: &SubmissionReceipt,
    maximum: usize,
) -> Result<(), LifecycleError> {
    let observed = serde_json::to_vec(receipt)?.len();
    if observed > maximum {
        return Err(LifecycleError::SubmissionResponseTooLarge { maximum, observed });
    }
    Ok(())
}

async fn assignment_submission_retry(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    retry_key: &str,
    request_digest: &str,
) -> Result<Option<SubmissionReceipt>, LifecycleError> {
    let incarnation = workspace_runtime_by_id(connection, workspace_id)
        .await?
        .incarnation_id()
        .clone();
    let lookup = SubmissionReceiptLookup {
        retry_key: retry_key.to_owned(),
        request_digest: request_digest.to_owned(),
        incarnation,
    };
    let mut rows = connection
        .sql_query(
            "SELECT event_id, command_json, payload_json
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_digest = ?
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(lookup.command_digest()?),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let event_id = EventId::parse(row.get::<String>(0)?)?;
    let command_json = row.get::<String>(1)?;
    let payload_json = row.get::<String>(2)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "assignment submission retry key resolves to more than one event".into(),
        ));
    }
    if command_json != serde_json::to_string(&lookup)? {
        return Err(LifecycleError::Corrupt(
            "assignment submission retry lookup bytes are not canonical".into(),
        ));
    }
    let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
    let RoleEventPayload::AssignmentSubmitted { submission } = payload else {
        return Err(LifecycleError::Corrupt(
            "assignment submission retry resolves to a different event".into(),
        ));
    };
    let stored = &submission.command;
    if stored.retry_key != retry_key
        || stored.request_digest != request_digest
        || stored.workspace_id != *workspace_id
        || stored.path != *path
        || stored.incarnation != lookup.incarnation
        || stored.result_digest != submission.complete_result.result_digest
    {
        return Err(LifecycleError::Corrupt(
            "assignment submission command and receipt disagree".into(),
        ));
    }
    let expected = simple_submission_receipt(
        &submission.prior_action,
        &submission.action,
        stored.disposition,
        submission.complete_result.validate()?.workspace_cursor,
        stored.cleanup_outcome.clone(),
    )?;
    submission.complete_result.require_exact(&expected)?;
    require_historical_workspace_cursor(
        connection,
        workspace_id,
        &event_id,
        expected.workspace_cursor,
    )
    .await?;
    Ok(Some(expected))
}

fn stored_assignment_state(value: &str) -> Result<StoredAssignmentState, LifecycleError> {
    match value {
        "pending" => Ok(StoredAssignmentState::Pending),
        "checked_out" => Ok(StoredAssignmentState::CheckedOut),
        "blocked" => Ok(StoredAssignmentState::Blocked),
        "completed" => Ok(StoredAssignmentState::Completed),
        "accepted" => Ok(StoredAssignmentState::Accepted),
        "returned" => Ok(StoredAssignmentState::Returned),
        _ => Err(LifecycleError::Corrupt(
            "stored assignment state is invalid".into(),
        )),
    }
}

async fn submission_action_rows_in_transaction(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action_ids: &[String],
    active_action_id: Option<&str>,
) -> Result<Vec<InvalidatedReviewView>, LifecycleError> {
    let mut output = Vec::with_capacity(action_ids.len());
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
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::Corrupt("invalidated action receipt row is missing".into())
        })?;
        if rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "invalidated action receipt row is ambiguous".into(),
            ));
        }
        let state = if active_action_id == Some(action_id.as_str()) {
            AssignmentStateInput::CheckedOut
        } else {
            stored_assignment_state(&row.get::<String>(2)?)?.into()
        };
        output.push(InvalidatedReviewView {
            path: row.get::<String>(0)?,
            action_generation: from_i64(row.get::<i64>(1)?)?,
            action_id: action_id.clone(),
            receipt_id: review_receipt_for_action_in_transaction(
                connection,
                workspace_id,
                action_id,
            )
            .await?,
            prior_state: state,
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

async fn review_receipt_for_action_in_transaction(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action_id: &str,
) -> Result<Option<String>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt_id FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND action_id = ? ORDER BY last_event_sequence DESC LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await?;
    let receipt = rows
        .next()
        .await?
        .map(|row| row.get::<String>(0))
        .transpose()?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "action has multiple review receipts".into(),
        ));
    }
    Ok(receipt)
}

fn reseeded_action_rows_from_actions(actions: &[ActionRecord]) -> Vec<ReseededActionView> {
    let mut output = actions
        .iter()
        .map(|action| ReseededActionView {
            path: action.target_path.to_string(),
            action_generation: action.generation,
            action_id: action.action_id.clone(),
            state: PendingState::Pending,
            waits_for: Vec::new(),
        })
        .collect::<Vec<_>>();
    output.sort_by(|left, right| {
        HierarchyPath::parse(&left.path)
            .expect("stored action path was validated")
            .cmp(&HierarchyPath::parse(&right.path).expect("stored action path was validated"))
            .then_with(|| left.action_generation.cmp(&right.action_generation))
            .then_with(|| left.action_id.cmp(&right.action_id))
    });
    output
}

async fn apply_role_payload(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    payload: &RoleEventPayload,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    match payload {
        RoleEventPayload::ProjectStarted {
            decision_id,
            project_path,
            execution,
            stage,
            candidate_snapshot,
            actions,
        } => {
            reducer::hierarchy_documents::apply_project_started(
                connection,
                workspace_id,
                reducer::hierarchy_documents::ProjectStartRef {
                    decision_id,
                    project_path,
                    execution,
                    stage: *stage,
                    candidate_snapshot: candidate_snapshot.as_ref(),
                    actions,
                },
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSessionRecorded { session } => {
            apply_planning_session_recorded(connection, workspace_id, session, event_sequence)
                .await?;
        }
        RoleEventPayload::PlanningSessionReturned {
            session,
            archived_paths,
            lifecycle_resume,
        } => {
            let expected_paths = session_allocated_paths(
                connection,
                workspace_id,
                &session.project_path,
                session.allocation_cursor,
            )
            .await?;
            let observed_stage = project_stage(connection, workspace_id, &session.project_path)
                .await?
                .ok_or_else(|| LifecycleError::NotStarted(session.project_path.clone()))?;
            let valid_resume = match lifecycle_resume {
                Some(advance) => {
                    observed_stage != session.opened_stage
                        && advance.from == observed_stage
                        && advance.to == session.opened_stage
                        && advance.basis_digest
                            == planning_session_return_basis(session, archived_paths)
                }
                None => observed_stage == session.opened_stage,
            };
            if session.state != PlanningSessionStateInput::Returned
                || expected_paths != *archived_paths
                || !valid_resume
            {
                return Err(LifecycleError::Corrupt(
                    "returned planning session has an invalid archive contract".into(),
                ));
            }
            for path in archived_paths {
                let archive_target =
                    planning_return_archive_target(connection, workspace_id, path).await?;
                let archived_entity_count = connection
                    .sql_execute(
                        "UPDATE coordination_entity_projection
                         SET archived = 1, last_sequence = ?
                         WHERE workspace_id = ? AND canonical_path = ? AND archived = 0",
                        vec![
                            Value::Integer(to_i64(event_sequence)?),
                            Value::Text(workspace_id.to_string()),
                            Value::Text(path.to_string()),
                        ],
                    )
                    .await?;
                if archived_entity_count != 1 {
                    return Err(LifecycleError::Corrupt(format!(
                        "planning return expected one active entity for '{path}', updated {archived_entity_count}"
                    )));
                }
                let archived_section_count = connection
                    .sql_execute(
                        "UPDATE coordination_document_sections
                         SET archived = 1, last_sequence = ?
                         WHERE workspace_id = ? AND document_id = ?",
                        vec![
                            Value::Integer(to_i64(event_sequence)?),
                            Value::Text(workspace_id.to_string()),
                            Value::Text(archive_target.document_id.to_string()),
                        ],
                    )
                    .await?;
                if archived_section_count != archive_target.section_count {
                    return Err(LifecycleError::Corrupt(format!(
                        "planning return expected to archive {} sections for '{path}', updated {archived_section_count}",
                        archive_target.section_count
                    )));
                }
            }
            if let Some(advance) = lifecycle_resume {
                insert_lifecycle_advance(
                    connection,
                    workspace_id,
                    &session.project_path,
                    advance,
                    event_sequence,
                )
                .await?;
            }
            apply_planning_session_recorded(connection, workspace_id, session, event_sequence)
                .await?;
        }
        RoleEventPayload::AssignmentCheckedOut {
            action,
            context,
            authority,
            review_prerequisites,
        } => {
            reducer::assignments_dependencies::apply_assignment_checked_out(
                connection,
                workspace_id,
                reducer::assignments_dependencies::AssignmentCheckoutRef {
                    action,
                    context,
                    authority,
                },
                event_sequence,
            )
            .await?;
            if let Some(prerequisites) = review_prerequisites {
                let mutation = ReviewGraphMutation::new(
                    workspace_id.clone(),
                    format!("role-checkout-{event_id}"),
                    ReviewGraphFact::ActionPrerequisites(prerequisites.clone()),
                )
                .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
                review_graph_storage::persist_in_transaction(connection, &mutation).await?;
            }
        }
        RoleEventPayload::AssignmentTransitioned {
            action,
            derived_actions,
            invalidated_action_ids,
            lifecycle_advance,
            review_decision,
        } => {
            reducer::assignments_dependencies::apply_assignment_transitioned(
                connection,
                workspace_id,
                reducer::assignments_dependencies::AssignmentTransitionRef {
                    action,
                    derived_actions,
                    invalidated_action_ids,
                    lifecycle_advance: lifecycle_advance.as_ref(),
                },
                event_sequence,
            )
            .await?;
            if let Some(decision) = review_decision {
                let mutation = ReviewGraphMutation::new(
                    workspace_id.clone(),
                    format!("role-decision-{event_id}"),
                    ReviewGraphFact::ReviewDecision(decision.clone()),
                )
                .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
                review_graph_storage::persist_in_transaction(connection, &mutation).await?;
            }
        }
        RoleEventPayload::AssignmentSubmitted { submission } => {
            reducer::assignments_dependencies::apply_assignment_transitioned(
                connection,
                workspace_id,
                reducer::assignments_dependencies::AssignmentTransitionRef {
                    action: &submission.action,
                    derived_actions: &submission.derived_actions,
                    invalidated_action_ids: &[],
                    lifecycle_advance: submission.lifecycle_advance.as_ref(),
                },
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::BoundaryReviewChangesRequested { correction } => {
            apply_boundary_review_changes_requested(
                connection,
                workspace_id,
                correction,
                event_id,
                event_sequence,
                workspace_sequence,
            )
            .await?;
        }
        RoleEventPayload::BoundaryReviewAccepted { decision } => {
            apply_boundary_review_accepted(
                connection,
                workspace_id,
                decision,
                event_id,
                event_sequence,
                workspace_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSnapshotProposed {
            project_path,
            accepted_snapshot,
            candidate_snapshot,
            interrupted_stage,
            planning_review,
            lifecycle_advance,
        } => {
            reducer::hierarchy_documents::apply_planning_snapshot_proposed(
                connection,
                workspace_id,
                reducer::hierarchy_documents::PlanningSnapshotProposalRef {
                    project_path,
                    accepted_snapshot: accepted_snapshot.as_ref(),
                    candidate_snapshot,
                    interrupted_stage: *interrupted_stage,
                    planning_review: planning_review.as_ref(),
                    lifecycle_advance: lifecycle_advance.as_ref(),
                },
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSnapshotReturned {
            action,
            accepted_snapshot,
            candidate_snapshot,
            interrupted_stage,
            discarded_action_ids,
            replacement_author,
            lifecycle_resume,
        } => {
            reducer::findings_reviews::apply_planning_snapshot_returned(
                connection,
                workspace_id,
                reducer::findings_reviews::PlanningSnapshotReturnRef {
                    action,
                    accepted_snapshot: accepted_snapshot.as_ref(),
                    candidate_snapshot,
                    interrupted_stage: *interrupted_stage,
                    discarded_action_ids,
                    replacement_author: replacement_author.as_ref(),
                    lifecycle_resume,
                },
                event_sequence,
            )
            .await?;
            resume_planning_session_after_review(
                connection,
                workspace_id,
                &action.project_path,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSnapshotAccepted {
            action,
            prior_accepted_snapshot,
            candidate_snapshot,
            interrupted_stage,
            invalidated_action_ids,
            preserved_action_ids,
            released_assignment_ids,
            invalidated_planning_finding_ids,
            invalidated_planning_review_evidence_ids,
            replacement_actions,
            lifecycle_advance,
        } => {
            reducer::findings_reviews::apply_planning_snapshot_accepted(
                connection,
                workspace_id,
                reducer::findings_reviews::PlanningSnapshotAcceptanceRef {
                    action,
                    prior_accepted_snapshot: prior_accepted_snapshot.as_ref(),
                    candidate_snapshot,
                    interrupted_stage: *interrupted_stage,
                    invalidated_action_ids,
                    preserved_action_ids,
                    released_assignment_ids,
                    invalidated_planning_finding_ids,
                    invalidated_planning_review_evidence_ids,
                    replacement_actions,
                    lifecycle_advance,
                },
                event_sequence,
            )
            .await?;
            invalidate_reconciled_review_receipts(
                connection,
                workspace_id,
                invalidated_action_ids,
                event_id,
            )
            .await?;
            accept_planning_session_after_review(
                connection,
                workspace_id,
                &action.project_path,
                candidate_snapshot,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSnapshotReturnedWithReview { decision } => {
            require_historical_workspace_cursor(
                connection,
                workspace_id,
                event_id,
                decision.result.workspace_cursor,
            )
            .await?;
            reducer::planning_review::apply_returned_with_review(
                connection,
                workspace_id,
                decision,
                event_sequence,
            )
            .await?;
            resume_planning_session_after_review(
                connection,
                workspace_id,
                &decision.action.project_path,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSnapshotAcceptedWithReview { decision } => {
            require_historical_workspace_cursor(
                connection,
                workspace_id,
                event_id,
                decision.result.workspace_cursor,
            )
            .await?;
            reducer::planning_review::apply_accepted_with_review(
                connection,
                workspace_id,
                decision,
                event_sequence,
            )
            .await?;
            invalidate_reconciled_review_receipts(
                connection,
                workspace_id,
                &decision.invalidated_action_ids,
                event_id,
            )
            .await?;
            accept_planning_session_after_review(
                connection,
                workspace_id,
                &decision.action.project_path,
                &decision.candidate_snapshot,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::PlanningSnapshotAdministrativelyReturned { recovery } => {
            planning_review_administration::apply_administrative_return(
                connection,
                workspace_id,
                recovery,
                event_sequence,
            )
            .await?;
            resume_planning_session_after_review(
                connection,
                workspace_id,
                &recovery.action.project_path,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::ReturnedRetried {
            returned_action_id,
            new_action,
        } => {
            reducer::assignments_dependencies::apply_returned_retried(
                connection,
                workspace_id,
                returned_action_id,
                new_action,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::CheckoutReceiptRecorded { receipt } => {
            receipt.validate()?;
        }
        RoleEventPayload::LifecycleTransitioned {
            decision_id,
            project_path,
            from,
            to,
        } => {
            reducer::lifecycle_generation::apply_lifecycle_transitioned(
                connection,
                workspace_id,
                reducer::lifecycle_generation::LifecycleTransitionRef {
                    decision_id,
                    project_path,
                    from: *from,
                    to: *to,
                },
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::DependenciesEdited { action } => {
            reducer::assignments_dependencies::apply_dependencies_edited(
                connection,
                workspace_id,
                action,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::SequenceEdited { edit } => {
            sequence::apply_sequence_edited(
                connection,
                workspace_id,
                edit,
                event_id,
                event_sequence,
                workspace_sequence,
            )
            .await?;
        }
        RoleEventPayload::CycleMaterialized { materialization } => {
            sequence_materialization::apply_cycle_materialized(
                connection,
                workspace_id,
                materialization,
                event_id,
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::AcceptedReopened {
            accepted_action_id,
            invalidated_action_ids,
            released_assignment_ids,
            replacement_actions,
            lifecycle_rewind,
            reason: _,
        } => {
            reducer::findings_reviews::apply_accepted_reopened(
                connection,
                workspace_id,
                reducer::findings_reviews::AcceptedReopenRef {
                    accepted_action_id,
                    invalidated_action_ids,
                    released_assignment_ids,
                    replacement_actions,
                    lifecycle_rewind: lifecycle_rewind.as_ref(),
                },
                event_sequence,
            )
            .await?;
            invalidate_reconciled_review_receipts(
                connection,
                workspace_id,
                invalidated_action_ids,
                event_id,
            )
            .await?;
        }
        RoleEventPayload::FindingResolved {
            finding_id,
            path,
            reason: _,
            planning_review_correction,
        } => {
            reducer::findings_reviews::apply_finding_resolved(
                connection,
                workspace_id,
                finding_id,
                path,
                planning_review_correction.as_deref(),
                event_sequence,
            )
            .await?;
        }
        RoleEventPayload::DirectReopened {
            receipt,
            replacement_actions,
            apply_lifecycle,
            opened_stage,
            sequence_reopen,
        } => {
            super::direct_reopen_storage::apply(
                connection,
                workspace_id,
                receipt,
                event_id,
                event_sequence,
                workspace_sequence,
            )
            .await?;
            if let Some(opened_stage) = opened_stage {
                connection
                    .sql_execute(
                        "UPDATE coordination_direct_reopen_currentness_projection
                         SET opened_stage = ?
                         WHERE workspace_id = ? AND reopen_receipt_id = ?",
                        vec![
                            Value::Text(opened_stage.as_str().to_owned()),
                            Value::Text(workspace_id.to_string()),
                            Value::Text(receipt.receipt_id().to_owned()),
                        ],
                    )
                    .await?;
            }
            if *apply_lifecycle {
                reducer::direct_reopen::apply(
                    connection,
                    workspace_id,
                    receipt,
                    replacement_actions,
                    event_id,
                    event_sequence,
                )
                .await?;
            }
            if let Some(sequence_reopen) = sequence_reopen {
                sequence::apply_sequence_reopened(
                    connection,
                    workspace_id,
                    sequence_reopen,
                    receipt,
                    event_id,
                    event_sequence,
                    workspace_sequence,
                )
                .await?;
            }
        }
        RoleEventPayload::IssuesCreated { mutation } => {
            reducer::issues::apply_issue_create_batch(
                connection,
                workspace_id,
                mutation,
                event_id,
                event_sequence,
                workspace_sequence,
            )
            .await?;
        }
        RoleEventPayload::IssuesUpdated { mutation } => {
            reducer::issues::apply_issue_update_batch(
                connection,
                workspace_id,
                mutation,
                event_id,
                event_sequence,
                workspace_sequence,
            )
            .await?;
        }
        RoleEventPayload::VerificationRecorded {
            run_id,
            assignment_id,
            context_digest,
            policy_blob_id,
            policy_digest,
            bundle_digest,
            bundle_json,
            git_observation_digest,
            git_observation_json,
        } => {
            reducer::verification_git_publication::apply_verification_recorded(
                connection,
                workspace_id,
                reducer::verification_git_publication::VerificationRecordRef {
                    run_id,
                    assignment_id,
                    context_digest,
                    policy_blob_id,
                    policy_digest,
                    bundle_digest,
                    bundle_json,
                    git_observation_digest,
                    git_observation_json,
                },
                event_sequence,
            )
            .await?;
        }
    }
    Ok(())
}

async fn apply_boundary_review_changes_requested(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    correction: &BoundaryReviewChangesRequested,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_boundary_correction_shape(correction)?;
    if correction.command.workspace_id != *workspace_id
        || correction.result.workspace_cursor != workspace_sequence
        || correction.command.result_digest != correction.result.complete_result.result_digest
    {
        return Err(LifecycleError::Corrupt(
            "boundary correction workspace authority diverges".into(),
        ));
    }
    reducer::assignments_dependencies::apply_assignment_transitioned(
        connection,
        workspace_id,
        reducer::assignments_dependencies::AssignmentTransitionRef {
            action: &correction.action,
            derived_actions: &correction.replacement_actions,
            invalidated_action_ids: &correction.invalidated_action_ids,
            lifecycle_advance: correction.lifecycle_rewind.as_ref(),
        },
        event_sequence,
    )
    .await?;
    let decision = ReviewGraphMutation::new(
        workspace_id.clone(),
        format!("role-boundary-decision-{event_id}"),
        ReviewGraphFact::ReviewDecision(correction.review_decision.clone()),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    review_graph_storage::persist_in_transaction(connection, &decision).await?;
    for (index, invalidation) in correction.review_invalidations.iter().enumerate() {
        let mutation = ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("role-boundary-invalidation-{event_id}-{index}"),
            ReviewGraphFact::ReviewInvalidated(invalidation.clone()),
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        review_graph_storage::persist_in_transaction(connection, &mutation).await?;
    }
    Ok(())
}

async fn apply_boundary_review_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &BoundaryReviewAccepted,
    event_id: &EventId,
    event_sequence: u64,
    _workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_boundary_accepted_authority(connection, workspace_id, decision).await?;
    reducer::assignments_dependencies::apply_assignment_transitioned(
        connection,
        workspace_id,
        reducer::assignments_dependencies::AssignmentTransitionRef {
            action: &decision.action,
            derived_actions: &decision.derived_actions,
            invalidated_action_ids: &[],
            lifecycle_advance: decision.lifecycle_advance.as_ref(),
        },
        event_sequence,
    )
    .await?;
    let mutation = ReviewGraphMutation::new(
        workspace_id.clone(),
        format!("role-boundary-accepted-{event_id}"),
        ReviewGraphFact::ReviewDecision(decision.review_decision.clone()),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    review_graph_storage::persist_in_transaction(connection, &mutation).await?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "replay validates one complete planning-candidate proposal"
)]
async fn validate_planning_proposal(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    accepted_snapshot: Option<&SnapshotBasis>,
    candidate_snapshot: &SnapshotBasis,
    interrupted_stage: LifecycleStage,
    planning_review: Option<&ActionRecord>,
    lifecycle_advance: Option<&LifecycleAdvance>,
) -> Result<(), LifecycleError> {
    let current = planning_projection_state(connection, workspace_id, project_path).await?;
    if current.candidate.is_some() {
        return Err(LifecycleError::Corrupt(
            "planning candidate proposal is nested".into(),
        ));
    }
    if current.accepted.as_ref() != accepted_snapshot
        || accepted_snapshot == Some(candidate_snapshot)
        || project_stage(connection, workspace_id, project_path).await? != Some(interrupted_stage)
    {
        return Err(LifecycleError::Corrupt(
            "planning candidate proposal does not match the current accepted basis".into(),
        ));
    }
    require_snapshot_basis(connection, workspace_id, project_path, candidate_snapshot).await?;
    match interrupted_stage {
        LifecycleStage::AuthoredPlanning if accepted_snapshot.is_none() => {
            let planning_review = planning_review.ok_or_else(|| {
                LifecycleError::Corrupt("initial planning proposal has no review action".into())
            })?;
            let generation = next_action_generation(
                connection,
                workspace_id,
                project_path,
                StoredActionKind::Review,
            )
            .await?;
            let expected_review =
                planning_review_action(workspace_id, project_path, generation, candidate_snapshot);
            if !same_replacement_action(planning_review, &expected_review) {
                return Err(LifecycleError::Corrupt(
                    "initial planning review contract is invalid".into(),
                ));
            }
            require_fresh_action_id(connection, workspace_id, planning_review).await?;
            let expected_advance = required_workflow_advance(
                LifecycleStage::AuthoredPlanning,
                TransitionTrigger::AuthoringCompleted,
                WorkflowTransitionPredicate::CandidatePublished,
                candidate_review_basis_digest(None, candidate_snapshot, "published"),
            )?;
            let lifecycle_advance = lifecycle_advance.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "initial planning proposal has no lifecycle transition".into(),
                )
            })?;
            if lifecycle_advance.from != expected_advance.from
                || lifecycle_advance.to != expected_advance.to
                || lifecycle_advance.basis_digest != expected_advance.basis_digest
            {
                return Err(LifecycleError::Corrupt(
                    "initial planning proposal has an invalid lifecycle transition".into(),
                ));
            }
        }
        LifecycleStage::Implementation => {
            let accepted_snapshot = accepted_snapshot.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "implementation planning proposal has no accepted basis".into(),
                )
            })?;
            let planning_review = planning_review.ok_or_else(|| {
                LifecycleError::Corrupt("active planning proposal has no review action".into())
            })?;
            let (expected_review, expected_advance) = planning_candidate_review_contract(
                connection,
                workspace_id,
                project_path,
                accepted_snapshot,
                candidate_snapshot,
            )
            .await?;
            if !same_replacement_action(planning_review, &expected_review) {
                return Err(LifecycleError::Corrupt(
                    "planning candidate review contract is invalid".into(),
                ));
            }
            require_fresh_action_id(connection, workspace_id, planning_review).await?;
            let lifecycle_advance = lifecycle_advance.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "active planning proposal has no lifecycle transition".into(),
                )
            })?;
            if lifecycle_advance.from != expected_advance.from
                || lifecycle_advance.to != expected_advance.to
                || lifecycle_advance.basis_digest != expected_advance.basis_digest
            {
                return Err(LifecycleError::Corrupt(
                    "active planning proposal has an invalid lifecycle transition".into(),
                ));
            }
        }
        _ => {
            return Err(LifecycleError::Corrupt(
                "planning candidate proposal has an invalid interrupted stage".into(),
            ));
        }
    }
    Ok(())
}

async fn snapshot_was_published_by_event(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot: &SnapshotBasis,
    event_sequence: u64,
) -> Result<bool, LifecycleError> {
    let published = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_planning_snapshots
         WHERE workspace_id = ? AND snapshot_id = ?
           AND content_digest = ? AND published_sequence = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(snapshot.id.to_string()),
            Value::Text(snapshot.digest.as_str().to_owned()),
            Value::Integer(to_i64(event_sequence)?),
        ],
    )
    .await?
        == 1;
    if published {
        require_snapshot_identity(connection, workspace_id, snapshot).await?;
    }
    Ok(published)
}

async fn validate_project_start(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    stage: LifecycleStage,
    candidate_snapshot: Option<&SnapshotBasis>,
    actions: &[ActionRecord],
) -> Result<(), LifecycleError> {
    let project_count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_entity_projection
         WHERE workspace_id = ? AND canonical_path = ? AND kind = 'project' AND archived = 0",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project_path.to_string()),
        ],
    )
    .await?;
    if project_path.kind() != EntityKind::Project
        || project_count != 1
        || project_stage(connection, workspace_id, project_path)
            .await?
            .is_some()
        || candidate_snapshot.is_some() != (actions.len() == 1)
    {
        return Err(LifecycleError::Corrupt(
            "project start does not match an unstarted project".into(),
        ));
    }
    if let Some(snapshot) = candidate_snapshot {
        require_snapshot_basis(connection, workspace_id, project_path, snapshot).await?;
    }
    let matches = match candidate_snapshot {
        Some(snapshot) if stage == LifecycleStage::PlanningReview => {
            let action = actions.first().ok_or_else(|| {
                LifecycleError::Corrupt("planning review start has no review action".into())
            })?;
            let generation = next_action_generation(
                connection,
                workspace_id,
                project_path,
                StoredActionKind::Review,
            )
            .await?;
            let expected = planning_review_action(workspace_id, project_path, generation, snapshot);
            same_replacement_action(action, &expected)
        }
        Some(_) | None => false,
    };
    if candidate_snapshot.is_some() && !matches {
        return Err(LifecycleError::Corrupt(
            "project start has an invalid initial planning action".into(),
        ));
    }
    if let Some(action) = actions.first() {
        require_fresh_action_id(connection, workspace_id, action).await?;
    }
    Ok(())
}

async fn apply_project_execution_binding(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    execution: &ProjectExecutionBinding,
) -> Result<(), LifecycleError> {
    if execution.provenance_key
        != WorkspaceProvenanceKey::for_repository(&execution.canonical_repository)
    {
        return Err(LifecycleError::Corrupt(
            "project start execution provenance does not bind its canonical repository".into(),
        ));
    }
    let mut repositories = connection
        .sql_query(
            "SELECT repository_id, workspace_id, canonical_root
             FROM coordination_repository_projection
             WHERE repository_id = ?
                OR (workspace_id = ? AND canonical_root = ?)
             ORDER BY repository_id
             LIMIT 2",
            vec![
                Value::Text(execution.repository_id.to_string()),
                Value::Text(execution.workspace_id.to_string()),
                Value::Text(execution.canonical_repository.as_str().to_owned()),
            ],
        )
        .await?;
    if let Some(row) = repositories.next().await? {
        if RepositoryId::parse(row.get::<String>(0)?)? != execution.repository_id
            || WorkspaceId::parse(row.get::<String>(1)?)? != execution.workspace_id
            || CanonicalRepositoryRoot::normalize(row.get::<String>(2)?)?
                != execution.canonical_repository
            || repositories.next().await?.is_some()
        {
            return Err(LifecycleError::Corrupt(
                "project start repository identity conflicts with replayed state".into(),
            ));
        }
    } else {
        connection
            .sql_execute(
                "INSERT INTO coordination_repository_projection (
                    repository_id, workspace_id, canonical_root
                 ) VALUES (?, ?, ?)",
                vec![
                    Value::Text(execution.repository_id.to_string()),
                    Value::Text(execution.workspace_id.to_string()),
                    Value::Text(execution.canonical_repository.as_str().to_owned()),
                ],
            )
            .await?;
    }
    let changed = connection
        .sql_execute(
            "UPDATE coordination_project_repository_projection
             SET repository_id = ?,
                 execution_workspace_id = ?,
                 execution_incarnation = ?,
                 execution_provenance_key = ?
             WHERE project_entity_id = (
                 SELECT entity_id
                 FROM coordination_entity_projection
                 WHERE workspace_id = ? AND canonical_path = ?
                   AND kind = 'project' AND archived = 0
             )",
            vec![
                Value::Text(execution.repository_id.to_string()),
                Value::Text(execution.workspace_id.to_string()),
                Value::Text(execution.incarnation.to_string()),
                Value::Text(execution.provenance_key.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "project start did not replace exactly one execution binding".into(),
        ));
    }
    Ok(())
}

async fn require_resolvable_finding(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    finding_id: &str,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_findings
         WHERE workspace_id = ? AND finding_id = ? AND disposition = 'open'
           AND invalidated_sequence IS NULL
           AND (
               (
                   finding_kind = 'planning'
                   AND EXISTS (
                       SELECT 1 FROM coordination_document_revisions revision
                       JOIN coordination_planning_snapshots snapshot
                         ON snapshot.workspace_id = revision.workspace_id
                        AND snapshot.snapshot_id = coordination_findings.snapshot_id
                       JOIN coordination_snapshot_revisions selection
                         ON selection.snapshot_id = snapshot.snapshot_id
                        AND selection.revision_id = revision.revision_id
                        AND selection.entity_path = revision.entity_path
                       JOIN coordination_document_projection document
                         ON document.workspace_id = revision.workspace_id
                        AND document.document_id = revision.document_id
                       JOIN coordination_entity_projection entity
                         ON entity.workspace_id = document.workspace_id
                        AND entity.entity_id = document.entity_id
                        AND entity.canonical_path = revision.entity_path
                       JOIN coordination_revision_sections section
                         ON section.revision_id = revision.revision_id
                        AND section.section_id = coordination_findings.section_id
                       JOIN coordination_document_sections mutable
                         ON mutable.workspace_id = revision.workspace_id
                        AND mutable.document_id = revision.document_id
                        AND mutable.section_id = section.section_id
                       WHERE revision.workspace_id = coordination_findings.workspace_id
                         AND revision.revision_id = coordination_findings.revision_id
                         AND (
                             revision.entity_path = ?
                             OR revision.entity_path LIKE ?
                         )
                   )
               )
               OR (
                   finding_kind = 'implementation'
                   AND EXISTS (
                       SELECT 1 FROM coordination_assignments assignment
                       WHERE assignment.workspace_id = coordination_findings.workspace_id
                         AND assignment.assignment_id = coordination_findings.assignment_id
                         AND (
                             assignment.target_path = ?
                             OR assignment.target_path LIKE ?
                         )
                   )
               )
           )",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(finding_id.to_owned()),
            Value::Text(path.to_string()),
            Value::Text(format!("{path}/%")),
            Value::Text(path.to_string()),
            Value::Text(format!("{path}/%")),
        ],
    )
    .await?;
    if count == 1 {
        Ok(())
    } else {
        Err(LifecycleError::UnknownFinding(finding_id.to_owned()))
    }
}

async fn planning_candidate_review_contract(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    accepted_snapshot: &SnapshotBasis,
    candidate_snapshot: &SnapshotBasis,
) -> Result<(ActionRecord, LifecycleAdvance), LifecycleError> {
    let generation = next_action_generation(
        connection,
        workspace_id,
        project_path,
        StoredActionKind::Review,
    )
    .await?;
    Ok((
        planning_review_action(workspace_id, project_path, generation, candidate_snapshot),
        required_workflow_advance(
            LifecycleStage::Implementation,
            TransitionTrigger::ReplanningRequested,
            WorkflowTransitionPredicate::AcceptedSnapshotAndReplacementPublished,
            reconciliation_basis_digest(accepted_snapshot, candidate_snapshot),
        )?,
    ))
}

async fn upsert_action(
    connection: &Connection,
    action: &ActionRecord,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                action_id, workspace_id, project_path, target_path, generation, role,
                action_kind, lifecycle_stage, state, precedence, assignment_id,
                planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)
             ON CONFLICT (action_id) DO UPDATE SET
                state = excluded.state,
                assignment_id = excluded.assignment_id,
                planning_snapshot_id = excluded.planning_snapshot_id,
                planning_snapshot_digest = excluded.planning_snapshot_digest,
                last_sequence = excluded.last_sequence",
            vec![
                Value::Text(action.action_id.clone()),
                Value::Text(action.workspace_id.to_string()),
                Value::Text(action.project_path.to_string()),
                Value::Text(action.target_path.to_string()),
                Value::Integer(to_i64(action.generation)?),
                Value::Text(role_text(action.role).to_owned()),
                Value::Text(action.action.as_str().to_owned()),
                Value::Text(stage_text(action.stage).to_owned()),
                Value::Text(action.state.as_str().to_owned()),
                Value::Integer(i64::from(action.precedence)),
                action
                    .assignment_id
                    .as_ref()
                    .map_or(Value::Null, |id| Value::Text(id.to_string())),
                action
                    .planning_snapshot_id
                    .as_ref()
                    .map_or(Value::Null, |id| Value::Text(id.to_string())),
                action
                    .planning_snapshot_digest
                    .as_ref()
                    .map_or(Value::Null, |digest| {
                        Value::Text(digest.as_str().to_owned())
                    }),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    connection
        .sql_execute(
            "DELETE FROM coordination_action_dependencies WHERE action_id = ?",
            vec![Value::Text(action.action_id.clone())],
        )
        .await?;
    for dependency in &action.dependencies {
        connection
            .sql_execute(
                "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
                 VALUES (?, ?)",
                vec![
                    Value::Text(action.action_id.clone()),
                    Value::Text(dependency.to_string()),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn insert_lifecycle_advance(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    advance: &LifecycleAdvance,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_lifecycle_decisions (
                decision_id, workspace_id, project_path, from_stage, to_stage,
                basis_digest, recorded_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(advance.decision_id.clone()),
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(stage_text(advance.from).to_owned()),
                Value::Text(stage_text(advance.to).to_owned()),
                Value::Text(advance.basis_digest.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

async fn seed_planned_actions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    snapshot: &SnapshotBasis,
) -> Result<Vec<ActionRecord>, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    let tasks = project_task_paths(connection, workspace_id, project_path, &snapshot.id).await?;
    let dependency_edges = recorded_dependencies(connection, workspace_id, &snapshot.id, &tasks)
        .await?
        .into_iter()
        .collect::<Vec<_>>();
    let topology = planned_action_topology(workflow, project_path, &tasks, &dependency_edges)?;
    let mut actions = Vec::new();
    let mut reserved_generations = BTreeMap::<(HierarchyPath, &'static str), u64>::new();
    for planned in topology {
        let definition = planned.definition;
        let stored_action = stored_action_kind(definition.action_kind);
        let stage_id = planned.stage.lifecycle_stage().ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "active workflow stage '{}' is not a production lifecycle stage",
                planned.stage.as_str()
            ))
        })?;
        let generation_key = (planned.target_path.clone(), stored_action.as_str());
        let generation = if let Some(previous) = reserved_generations.get(&generation_key) {
            previous
                .checked_add(1)
                .ok_or_else(|| LifecycleError::Corrupt("action generation overflow".into()))?
        } else {
            next_action_generation(
                connection,
                workspace_id,
                &planned.target_path,
                stored_action,
            )
            .await?
        };
        reserved_generations.insert(generation_key, generation);
        actions.push(new_action(
            workspace_id,
            project_path,
            &planned.target_path,
            generation,
            definition.role,
            stored_action,
            stage_id,
            u32::from(definition.precedence),
            Some(snapshot.id.clone()),
            Some(snapshot.digest.clone()),
            planned.dependencies,
        ));
    }
    Ok(actions)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedActionTopology {
    stage: WorkflowStage,
    target_path: HierarchyPath,
    definition: ActionDefinition,
    dependencies: Vec<HierarchyPath>,
}

fn planned_action_topology(
    workflow: &WorkflowDefinition,
    project_path: &HierarchyPath,
    tasks: &[HierarchyPath],
    dependency_edges: &[(HierarchyPath, HierarchyPath)],
) -> Result<Vec<PlannedActionTopology>, LifecycleError> {
    let cycles = tasks
        .iter()
        .filter_map(HierarchyPath::parent)
        .collect::<BTreeSet<_>>();
    let initiatives = cycles
        .iter()
        .filter_map(|cycle| cycle.parent().and_then(|sequence| sequence.parent()))
        .collect::<BTreeSet<_>>();
    let mut planned = Vec::new();
    for stage in accepted_planning_action_definitions(workflow) {
        let definition = stage.action.expect("filtered action definition");
        let targets = match definition.target_selector {
            TargetSelector::Project => vec![project_path.clone()],
            TargetSelector::EveryTask => tasks.to_vec(),
            TargetSelector::EveryCycle => cycles.iter().cloned().collect(),
            TargetSelector::EveryInitiative => initiatives.iter().cloned().collect(),
            TargetSelector::CompletedTask => {
                return Err(LifecycleError::Corrupt(
                    "completed-task action activated during planning seed".into(),
                ));
            }
        };
        for target_path in targets {
            let dependencies = match definition.dependency_selector {
                DependencySelector::None => Vec::new(),
                DependencySelector::DeclaredTaskPredecessors => dependency_edges
                    .iter()
                    .filter_map(|(candidate, dependency)| {
                        (candidate == &target_path).then_some(dependency.clone())
                    })
                    .collect(),
                DependencySelector::DescendantTasks => tasks
                    .iter()
                    .filter(|task| task.is_descendant_of(&target_path))
                    .cloned()
                    .collect(),
                DependencySelector::DescendantCycles => cycles
                    .iter()
                    .filter(|cycle| cycle.is_descendant_of(&target_path))
                    .cloned()
                    .collect(),
                DependencySelector::DescendantInitiatives => initiatives
                    .iter()
                    .filter(|initiative| initiative.is_descendant_of(&target_path))
                    .cloned()
                    .collect(),
                DependencySelector::ProjectBoundary => vec![project_path.clone()],
                DependencySelector::SameCycleCorrectness
                | DependencySelector::SameCyclePublication => vec![target_path.clone()],
                DependencySelector::DescendantCycleCleanup => cycles
                    .iter()
                    .filter(|cycle| cycle.is_descendant_of(&target_path))
                    .cloned()
                    .collect(),
                DependencySelector::SameInitiativeCorrectness => vec![target_path.clone()],
                DependencySelector::AllInitiativeSprawl => initiatives.iter().cloned().collect(),
                DependencySelector::ProjectFinalization => vec![project_path.clone()],
                DependencySelector::SameTaskImplementation => {
                    return Err(LifecycleError::Corrupt(
                        "same-task action activated during planning seed".into(),
                    ));
                }
            };
            planned.push(PlannedActionTopology {
                stage: stage.stage(),
                target_path,
                definition,
                dependencies,
            });
        }
    }
    Ok(planned)
}

fn accepted_planning_action_definitions(workflow: &WorkflowDefinition) -> Vec<&StageDefinition> {
    workflow
        .stages()
        .iter()
        .filter(|stage| {
            stage
                .action
                .is_some_and(|action| action.target_selector != TargetSelector::CompletedTask)
        })
        .collect()
}

const fn stored_action_kind(action: ActionKind) -> StoredActionKind {
    match action {
        ActionKind::Implement => StoredActionKind::Implement,
        ActionKind::Review => StoredActionKind::Review,
        ActionKind::Verify => StoredActionKind::Verify,
        ActionKind::Generate => StoredActionKind::Generate,
        ActionKind::Publish => StoredActionKind::Publish,
    }
}

fn planning_review_action(
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    generation: u64,
    snapshot: &SnapshotBasis,
) -> ActionRecord {
    new_defined_action(
        workspace_id,
        project_path,
        project_path,
        generation,
        LifecycleStage::PlanningReview,
        Some(snapshot.id.clone()),
        Some(snapshot.digest.clone()),
        Vec::new(),
    )
}

async fn project_task_paths(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    snapshot_id: &PlanningSnapshotId,
) -> Result<Vec<HierarchyPath>, LifecycleError> {
    require_snapshot_lineage(connection, workspace_id, snapshot_id).await?;
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             WHERE snapshot.workspace_id = ? AND snapshot.scope_path = ?
               AND snapshot.snapshot_id = ?
             ORDER BY selection.entity_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(snapshot_id.to_string()),
            ],
        )
        .await?;
    let mut tasks = Vec::new();
    while let Some(row) = rows.next().await? {
        let path = HierarchyPath::parse(&row.get::<String>(0)?)?;
        if project_of(&path) != *project_path {
            return Err(LifecycleError::Corrupt(
                "planning snapshot contains a path outside its project".into(),
            ));
        }
        if path.kind() == EntityKind::Task {
            tasks.push(path);
        }
    }
    tasks.sort();
    tasks.dedup();
    Ok(tasks)
}

fn unpublished_planning_digest() -> ContentDigest {
    ContentDigest::parse(sha256::digest_hex(
        b"pisct:coordination:unpublished-planning:v1",
    ))
    .expect("sha256 helper emits a content digest")
}

#[derive(Debug, Clone)]
struct PlanningReconciliation {
    invalidated_action_ids: Vec<String>,
    preserved_action_ids: Vec<String>,
    released_assignment_ids: Vec<AssignmentId>,
    invalidated_planning_finding_ids: Vec<String>,
    invalidated_planning_review_evidence_ids: Vec<String>,
    replacement_actions: Vec<ActionRecord>,
}

async fn candidate_return_discarded_action_ids(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    accepted_snapshot: Option<&SnapshotBasis>,
    candidate_snapshot: &SnapshotBasis,
) -> Result<Vec<String>, LifecycleError> {
    if accepted_snapshot.is_some() {
        return Ok(Vec::new());
    }
    let mut action_ids = read_actions(connection, workspace_id, project_path)
        .await?
        .into_iter()
        .filter(|action| {
            action.planning_snapshot_id.as_ref() == Some(&candidate_snapshot.id)
                && !matches!(
                    action.stage,
                    LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
                )
        })
        .map(|action| action.action_id)
        .collect::<Vec<_>>();
    action_ids.sort();
    action_ids.dedup();
    Ok(action_ids)
}

async fn initial_planning_reconciliation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    candidate_snapshot: &SnapshotBasis,
) -> Result<PlanningReconciliation, LifecycleError> {
    let actions = read_actions(connection, workspace_id, project_path).await?;
    let desired = seed_planned_actions(connection, workspace_id, project_path, candidate_snapshot)
        .await?
        .into_iter()
        .filter(|action| action.stage != LifecycleStage::PlanningReview)
        .collect::<Vec<_>>();
    let existing = actions
        .iter()
        .filter(|action| {
            !matches!(
                action.stage,
                LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
            )
        })
        .collect::<Vec<_>>();
    for action in &existing {
        let matches = desired
            .iter()
            .filter(|candidate| same_action_contract(action, candidate))
            .collect::<Vec<_>>();
        if matches.len() != 1
            || action.state != StoredAssignmentState::Pending
            || action.assignment_id.is_some()
            || action.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
            || action.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
            || action.dependencies != matches[0].dependencies
        {
            return Err(LifecycleError::Corrupt(
                "initial planning promotion found an invalid candidate action".into(),
            ));
        }
    }
    let mut preserved_action_ids = existing
        .iter()
        .map(|action| action.action_id.clone())
        .collect::<Vec<_>>();
    preserved_action_ids.sort();
    preserved_action_ids.dedup();
    let mut replacement_actions = desired
        .into_iter()
        .filter(|candidate| {
            !existing
                .iter()
                .any(|action| same_action_contract(action, candidate))
        })
        .collect::<Vec<_>>();
    replacement_actions.sort_by(action_order);
    let (invalidated_planning_finding_ids, invalidated_planning_review_evidence_ids) =
        initial_planning_evidence_invalidations(
            connection,
            workspace_id,
            project_path,
            candidate_snapshot,
        )
        .await?;
    Ok(PlanningReconciliation {
        invalidated_action_ids: Vec::new(),
        preserved_action_ids,
        released_assignment_ids: Vec::new(),
        invalidated_planning_finding_ids,
        invalidated_planning_review_evidence_ids,
        replacement_actions,
    })
}

async fn initial_planning_evidence_invalidations(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    candidate_snapshot: &SnapshotBasis,
) -> Result<(Vec<String>, Vec<String>), LifecycleError> {
    require_snapshot_basis(connection, workspace_id, project_path, candidate_snapshot).await?;
    let mut rows = connection
        .sql_query(
            "SELECT finding.finding_id
             FROM coordination_findings finding
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = finding.workspace_id
              AND revision.revision_id = finding.revision_id
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             JOIN coordination_planning_snapshots candidate
               ON candidate.workspace_id = finding.workspace_id
              AND candidate.snapshot_id = ?
              AND candidate.content_digest = ?
             LEFT JOIN coordination_snapshot_revisions selected
               ON selected.snapshot_id = candidate.snapshot_id
              AND selected.revision_id = finding.revision_id
              AND selected.entity_path = revision.entity_path
             WHERE finding.workspace_id = ? AND finding.finding_kind = 'planning'
               AND finding.invalidated_sequence IS NULL
               AND (revision.entity_path = ? OR revision.entity_path LIKE ?)
               AND selected.revision_id IS NULL
             ORDER BY finding.finding_id",
            vec![
                Value::Text(candidate_snapshot.id.to_string()),
                Value::Text(candidate_snapshot.digest.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(format!("{project_path}/%")),
            ],
        )
        .await?;
    let mut finding_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        finding_ids.push(row.get::<String>(0)?);
    }

    let mut rows = connection
        .sql_query(
            "SELECT evidence.evidence_id
             FROM coordination_planning_review_evidence evidence
             JOIN coordination_planning_snapshots snapshot
               ON snapshot.workspace_id = evidence.workspace_id
              AND snapshot.snapshot_id = evidence.snapshot_id
             WHERE evidence.workspace_id = ? AND snapshot.scope_path = ?
               AND evidence.snapshot_id <> ?
               AND evidence.invalidated_sequence IS NULL
             ORDER BY evidence.evidence_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(candidate_snapshot.id.to_string()),
            ],
        )
        .await?;
    let mut evidence_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        evidence_ids.push(row.get::<String>(0)?);
    }
    Ok((finding_ids, evidence_ids))
}

#[expect(
    clippy::too_many_lines,
    reason = "one reconciliation pass makes preservation, invalidation, reseeding, and release atomic"
)]
async fn prepare_planning_reconciliation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    prior_snapshot: &SnapshotBasis,
    replacement_snapshot: &SnapshotBasis,
) -> Result<PlanningReconciliation, LifecycleError> {
    let actions = read_actions(connection, workspace_id, project_path).await?;
    let desired =
        seed_planned_actions(connection, workspace_id, project_path, replacement_snapshot).await?;
    let sequence_only = active_direct_reopen_selected_path(connection, workspace_id, project_path)
        .await?
        .is_some_and(|path| path.kind() == EntityKind::Sequence);
    let mut invalidated = BTreeSet::new();
    let mut changed_paths = BTreeSet::new();
    for action in &actions {
        if action.stage == LifecycleStage::AuthoredPlanning {
            continue;
        }
        if action.stage == LifecycleStage::PlanningReview {
            continue;
        }
        let changed = if sequence_only
            && matches!(
                action.target_path.kind(),
                EntityKind::Cycle | EntityKind::Task
            ) {
            false
        } else {
            let candidate = desired_contract_for(action, &desired)?;
            match candidate {
                Some(candidate) => {
                    planning_action_inputs_changed(
                        connection,
                        workspace_id,
                        action,
                        &candidate,
                        prior_snapshot,
                        replacement_snapshot,
                    )
                    .await?
                }
                None => true,
            }
        };
        if changed {
            invalidated.insert(action.action_id.clone());
            changed_paths.insert(action.target_path.clone());
        }
    }
    loop {
        let mut added = false;
        for action in &actions {
            if invalidated.contains(&action.action_id)
                || matches!(
                    action.stage,
                    LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
                )
            {
                continue;
            }
            let directly_changed_review = action.stage == LifecycleStage::TaskReview
                && changed_paths.contains(&action.target_path);
            let affected_dependency = action
                .dependencies
                .iter()
                .any(|dependency| changed_paths.contains(dependency));
            if directly_changed_review || affected_dependency {
                invalidated.insert(action.action_id.clone());
                added |= changed_paths.insert(action.target_path.clone());
            }
        }
        if !added {
            break;
        }
    }

    let mut preserved_action_ids = actions
        .iter()
        .filter(|action| {
            !invalidated.contains(&action.action_id)
                && !matches!(
                    action.stage,
                    LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
                )
        })
        .map(|action| action.action_id.clone())
        .collect::<Vec<_>>();
    preserved_action_ids.sort();
    preserved_action_ids.dedup();
    let mut replacement_actions = Vec::new();
    let mut replacement_generations = BTreeMap::<(HierarchyPath, &'static str), u64>::new();
    for candidate in desired
        .into_iter()
        .filter(|action| action.stage != LifecycleStage::PlanningReview)
    {
        let matching = actions
            .iter()
            .filter(|action| same_action_contract(action, &candidate))
            .collect::<Vec<_>>();
        let preserved = matching
            .iter()
            .any(|action| !invalidated.contains(&action.action_id));
        if preserved {
            continue;
        }
        let generation_key = (candidate.target_path.clone(), candidate.action.as_str());
        let generation = if let Some(previous) = replacement_generations.get(&generation_key) {
            previous
                .checked_add(1)
                .ok_or_else(|| LifecycleError::Corrupt("action generation overflow".into()))?
        } else {
            next_action_generation(
                connection,
                workspace_id,
                &candidate.target_path,
                candidate.action,
            )
            .await?
        };
        replacement_generations.insert(generation_key, generation);
        replacement_actions.push(reseed_action(candidate, generation));
    }
    replacement_actions.sort_by(action_order);

    let invalidated_actions = actions
        .iter()
        .filter(|action| invalidated.contains(&action.action_id))
        .collect::<Vec<_>>();
    reject_nonterminal_operations(connection, &invalidated_actions).await?;
    let released_assignment_ids = active_reservations(connection, &invalidated_actions).await?;
    let (invalidated_planning_finding_ids, invalidated_planning_review_evidence_ids) =
        planning_evidence_invalidations(
            connection,
            workspace_id,
            prior_snapshot,
            replacement_snapshot,
        )
        .await?;
    Ok(PlanningReconciliation {
        invalidated_action_ids: invalidated.into_iter().collect(),
        preserved_action_ids,
        released_assignment_ids,
        invalidated_planning_finding_ids,
        invalidated_planning_review_evidence_ids,
        replacement_actions,
    })
}

async fn planning_evidence_invalidations(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    prior_snapshot: &SnapshotBasis,
    replacement_snapshot: &SnapshotBasis,
) -> Result<(Vec<String>, Vec<String>), LifecycleError> {
    require_snapshot_lineage(connection, workspace_id, &prior_snapshot.id).await?;
    require_snapshot_lineage(connection, workspace_id, &replacement_snapshot.id).await?;
    let mut rows = connection
        .sql_query(
            "SELECT prior.revision_id
             FROM coordination_planning_snapshots prior_snapshot
             JOIN coordination_snapshot_revisions prior
               ON prior.snapshot_id = prior_snapshot.snapshot_id
             JOIN coordination_planning_snapshots replacement_snapshot
               ON replacement_snapshot.workspace_id = ?
              AND replacement_snapshot.snapshot_id = ?
              AND replacement_snapshot.content_digest = ?
             LEFT JOIN coordination_snapshot_revisions replacement
               ON replacement.snapshot_id = replacement_snapshot.snapshot_id
              AND replacement.entity_path = prior.entity_path
             WHERE prior_snapshot.workspace_id = ?
               AND prior_snapshot.snapshot_id = ?
               AND prior_snapshot.content_digest = ?
               AND (
                    replacement.revision_id IS NULL
                    OR replacement.revision_id <> prior.revision_id
               )
             ORDER BY prior.entity_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(replacement_snapshot.id.to_string()),
                Value::Text(replacement_snapshot.digest.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(prior_snapshot.id.to_string()),
                Value::Text(prior_snapshot.digest.as_str().to_owned()),
            ],
        )
        .await?;
    let mut replaced_revision_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        replaced_revision_ids.push(row.get::<String>(0)?);
    }

    let mut finding_ids = Vec::new();
    for revision_id in replaced_revision_ids {
        let mut rows = connection
            .sql_query(
                "SELECT finding_id FROM coordination_findings
                 WHERE workspace_id = ? AND revision_id = ?
                   AND invalidated_sequence IS NULL
                 ORDER BY finding_id",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(revision_id),
                ],
            )
            .await?;
        while let Some(row) = rows.next().await? {
            finding_ids.push(row.get::<String>(0)?);
        }
    }
    finding_ids.sort();
    finding_ids.dedup();

    let mut rows = connection
        .sql_query(
            "SELECT evidence_id FROM coordination_planning_review_evidence
             WHERE workspace_id = ? AND snapshot_id = ?
               AND invalidated_sequence IS NULL
             ORDER BY evidence_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(prior_snapshot.id.to_string()),
            ],
        )
        .await?;
    let mut review_evidence_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        review_evidence_ids.push(row.get::<String>(0)?);
    }
    Ok((finding_ids, review_evidence_ids))
}

fn desired_contract_for(
    action: &ActionRecord,
    desired: &[ActionRecord],
) -> Result<Option<ActionRecord>, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    if workflow.is_task_completion_action_stage(action.stage.into()) {
        return desired
            .iter()
            .find(|candidate| {
                workflow
                    .is_engine_stage(candidate.stage.into(), EnginePrimitive::TaskImplementation)
                    && candidate.target_path == action.target_path
            })
            .map(review_action)
            .transpose();
    }
    Ok(desired
        .iter()
        .find(|candidate| same_action_contract(action, candidate))
        .cloned())
}

async fn planning_action_inputs_changed(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    candidate: &ActionRecord,
    prior_snapshot: &SnapshotBasis,
    replacement_snapshot: &SnapshotBasis,
) -> Result<bool, LifecycleError> {
    if action.dependencies != candidate.dependencies {
        return Ok(true);
    }
    let Some(action_snapshot_id) = action.planning_snapshot_id.as_ref() else {
        return Ok(true);
    };
    if action_snapshot_id != &prior_snapshot.id {
        let prior_digest = planning_context_digest_with_connection(
            connection,
            workspace_id,
            action,
            action_snapshot_id.as_str(),
        )
        .await;
        let replacement_digest = planning_context_digest_with_connection(
            connection,
            workspace_id,
            candidate,
            replacement_snapshot.id.as_str(),
        )
        .await;
        return planning_digest_changed(prior_digest, replacement_digest);
    }
    let prior_digest = planning_context_digest_with_connection(
        connection,
        workspace_id,
        action,
        prior_snapshot.id.as_str(),
    )
    .await;
    let replacement_digest = planning_context_digest_with_connection(
        connection,
        workspace_id,
        candidate,
        replacement_snapshot.id.as_str(),
    )
    .await;
    planning_digest_changed(prior_digest, replacement_digest)
}

fn planning_digest_changed(
    prior: Result<ContextDigest, PromptError>,
    replacement: Result<ContextDigest, PromptError>,
) -> Result<bool, LifecycleError> {
    match (prior, replacement) {
        (Ok(prior), Ok(replacement)) => Ok(prior != replacement),
        (Err(PromptError::MissingDependencyRevision(_)), _)
        | (_, Err(PromptError::MissingDependencyRevision(_))) => Ok(true),
        (Err(error), _) | (_, Err(error)) => Err(error.into()),
    }
}

fn same_action_contract(left: &ActionRecord, right: &ActionRecord) -> bool {
    left.target_path == right.target_path
        && left.role == right.role
        && left.action == right.action
        && left.stage == right.stage
}

fn same_optional_candidate_return_author(
    actual: Option<&ActionRecord>,
    expected: Option<&ActionRecord>,
) -> bool {
    match (actual, expected) {
        (Some(actual), Some(expected)) => {
            let mut normalized = actual.clone();
            normalized.action_id.clone_from(&expected.action_id);
            normalized
                .planning_snapshot_id
                .clone_from(&expected.planning_snapshot_id);
            actual.planning_snapshot_id.is_some() && normalized == *expected
        }
        (None, None) => true,
        _ => false,
    }
}

fn same_replacement_action_set(actual: &[ActionRecord], expected: &[ActionRecord]) -> bool {
    if actual.len() != expected.len() {
        return false;
    }
    let unique_ids = actual
        .iter()
        .map(|action| action.action_id.as_str())
        .collect::<BTreeSet<_>>();
    if unique_ids.len() != actual.len() {
        return false;
    }
    let mut unmatched = expected.iter().collect::<Vec<_>>();
    for action in actual {
        let Some(index) = unmatched
            .iter()
            .position(|candidate| same_replacement_action(action, candidate))
        else {
            return false;
        };
        unmatched.swap_remove(index);
    }
    unmatched.is_empty()
}

fn same_replacement_action(left: &ActionRecord, right: &ActionRecord) -> bool {
    left.workspace_id == right.workspace_id
        && left.project_path == right.project_path
        && left.target_path == right.target_path
        && left.generation == right.generation
        && left.role == right.role
        && left.action == right.action
        && left.stage == right.stage
        && left.state == right.state
        && left.precedence == right.precedence
        && left.assignment_id == right.assignment_id
        && left.planning_snapshot_id == right.planning_snapshot_id
        && left.planning_snapshot_digest == right.planning_snapshot_digest
        && left.dependencies == right.dependencies
}

async fn require_fresh_action_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_action_projection
         WHERE workspace_id = ? AND action_id = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(action.action_id.clone()),
        ],
    )
    .await?;
    if count != 0 {
        return Err(LifecycleError::Corrupt(
            "planning reconciliation reused an action identity".into(),
        ));
    }
    Ok(())
}

async fn require_fresh_unpublished_snapshot_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<(), LifecycleError> {
    let snapshot_id = action.planning_snapshot_id.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("replacement planning session has no unpublished basis".into())
    })?;
    let count = scalar_u64(
        connection,
        "SELECT (
            SELECT COUNT(*) FROM coordination_planning_snapshots
            WHERE workspace_id = ? AND snapshot_id = ?
         ) + (
            SELECT COUNT(*) FROM coordination_action_projection
            WHERE workspace_id = ? AND planning_snapshot_id = ?
         )",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(snapshot_id.to_string()),
            Value::Text(workspace_id.to_string()),
            Value::Text(snapshot_id.to_string()),
        ],
    )
    .await?;
    if count != 0 {
        return Err(LifecycleError::Corrupt(
            "replacement planning session reused a snapshot identity".into(),
        ));
    }
    Ok(())
}

async fn expected_released_assignments(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    invalidated_action_ids: &[String],
) -> Result<Vec<AssignmentId>, LifecycleError> {
    let mut assignment_ids = Vec::new();
    for action_id in invalidated_action_ids {
        let action = active_action_by_id(connection, workspace_id, action_id).await?;
        if matches!(
            action.state,
            StoredAssignmentState::CheckedOut | StoredAssignmentState::Blocked
        ) {
            assignment_ids.push(action.assignment_id.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "active invalidated action has no assignment identity".into(),
                )
            })?);
        }
    }
    assignment_ids.sort();
    assignment_ids.dedup();
    Ok(assignment_ids)
}

fn reseed_action(mut action: ActionRecord, generation: u64) -> ActionRecord {
    action.action_id = super::domain::AssignmentId::generate().to_string();
    action.generation = generation;
    action.state = StoredAssignmentState::Pending;
    action.assignment_id = None;
    action
}

async fn next_action_generation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    action_kind: StoredActionKind,
) -> Result<u64, LifecycleError> {
    scalar_u64(
        connection,
        "SELECT COALESCE(MAX(generation), 0) + 1
         FROM coordination_action_projection
         WHERE workspace_id = ? AND target_path = ? AND action_kind = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(path.to_string()),
            Value::Text(action_kind.as_str().to_owned()),
        ],
    )
    .await
}

async fn reject_nonterminal_operations(
    connection: &Connection,
    actions: &[&ActionRecord],
) -> Result<(), LifecycleError> {
    for assignment_id in actions
        .iter()
        .filter_map(|action| action.assignment_id.as_ref())
    {
        let count = scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_git_operations
             WHERE assignment_id = ?
               AND state NOT IN ('failed_no_mutation', 'recorded', 'cancelled')",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
        if count != 0 {
            return Err(LifecycleError::Corrupt(
                "planning revision cannot invalidate a nonterminal Git operation".into(),
            ));
        }
    }
    Ok(())
}

async fn active_reservations(
    connection: &Connection,
    actions: &[&ActionRecord],
) -> Result<Vec<AssignmentId>, LifecycleError> {
    let mut assignments = Vec::new();
    for assignment_id in actions
        .iter()
        .filter_map(|action| action.assignment_id.as_ref())
    {
        let count = scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_git_worktrees WHERE active_assignment_id = ?",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
        if count == 1 {
            assignments.push(assignment_id.clone());
        } else if count > 1 {
            return Err(LifecycleError::Corrupt(
                "assignment reserves more than one worktree".into(),
            ));
        }
    }
    assignments.sort();
    assignments.dedup();
    Ok(assignments)
}

fn reconciliation_basis_digest(
    prior: &SnapshotBasis,
    replacement: &SnapshotBasis,
) -> ContextDigest {
    ContextDigest::parse(sha256::digest_hex(
        format!(
            "pisct:coordination:planning-reconciliation:v1:{}:{}:{}:{}",
            prior.id,
            prior.digest.as_str(),
            replacement.id,
            replacement.digest.as_str()
        )
        .as_bytes(),
    ))
    .expect("sha256 helper emits a context digest")
}

fn candidate_review_basis_digest(
    accepted: Option<&SnapshotBasis>,
    candidate: &SnapshotBasis,
    outcome: &str,
) -> ContextDigest {
    let accepted = accepted.map_or("none", |snapshot| snapshot.id.as_str());
    ContextDigest::parse(sha256::digest_hex(
        format!(
            "pisct:coordination:planning-candidate-review:v1:{accepted}:{}:{outcome}",
            candidate.id
        )
        .as_bytes(),
    ))
    .expect("sha256 helper emits a context digest")
}

async fn planning_acceptance_stage(
    _connection: &Connection,
    _workspace_id: &WorkspaceId,
    _project_path: &HierarchyPath,
    _invalidated_action_ids: &[String],
    _replacement_actions: &[ActionRecord],
) -> Result<LifecycleStage, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    workflow
        .planning_acceptance_stage()
        .and_then(WorkflowStage::lifecycle_stage)
        .ok_or_else(|| {
            LifecycleError::Corrupt(
                "active workflow has no production planning-acceptance destination".into(),
            )
        })
}

async fn planning_projection_state(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<PlanningProjectionState, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT accepted_snapshot_id, accepted_snapshot_digest,
                    candidate_snapshot_id, candidate_snapshot_digest, interrupted_stage,
                    candidate_origin, resume_stage
             FROM coordination_project_planning_projection
             WHERE workspace_id = ? AND project_path = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("started project has no planning projection".into())
    })?;
    let accepted_id = row.get::<Option<String>>(0)?;
    let accepted_digest = row.get::<Option<String>>(1)?;
    let candidate_id = row.get::<Option<String>>(2)?;
    let candidate_digest = row.get::<Option<String>>(3)?;
    let interrupted_stage = row
        .get::<Option<String>>(4)?
        .map(|stage| parse_stage(&stage))
        .transpose()?;
    let mut candidate_origin = row
        .get::<Option<String>>(5)?
        .map(|origin| match origin.as_str() {
            "initial" => Ok(PlanningCandidateOrigin::Initial),
            "active_replan" => Ok(PlanningCandidateOrigin::ActiveReplan),
            _ => Err(LifecycleError::Corrupt(
                "planning candidate has an invalid origin".into(),
            )),
        })
        .transpose()?;
    let mut resume_stage = row
        .get::<Option<String>>(6)?
        .map(|stage| parse_stage(&stage))
        .transpose()?;
    let accepted = parse_optional_snapshot_basis(accepted_id, accepted_digest)?;
    let candidate = parse_optional_snapshot_basis(candidate_id, candidate_digest)?;
    if candidate.is_some() && candidate_origin.is_none() {
        match interrupted_stage {
            Some(LifecycleStage::AuthoredPlanning) => {
                candidate_origin = Some(PlanningCandidateOrigin::Initial);
            }
            Some(LifecycleStage::Implementation) => {
                candidate_origin = Some(PlanningCandidateOrigin::ActiveReplan);
                resume_stage = Some(LifecycleStage::Implementation);
            }
            _ => {}
        }
    }
    if candidate.is_some() != interrupted_stage.is_some()
        || candidate.is_some() != candidate_origin.is_some()
        || matches!(candidate_origin, Some(PlanningCandidateOrigin::Initial))
            && resume_stage.is_some()
        || matches!(
            candidate_origin,
            Some(PlanningCandidateOrigin::ActiveReplan)
        ) && resume_stage.is_none()
    {
        return Err(LifecycleError::Corrupt(
            "planning candidate and interrupted stage disagree".into(),
        ));
    }
    Ok(PlanningProjectionState {
        accepted,
        candidate,
        interrupted_stage,
        candidate_origin,
        resume_stage,
    })
}

impl PlanningSessionRecord {
    fn view(&self) -> PlanningSessionView {
        PlanningSessionView {
            session_id: self.session_id.clone(),
            project_path: self.project_path.to_string(),
            generation: self.generation,
            context_digest: self.context_digest.as_str().to_owned(),
            state: self.state,
            opened_stage: self.opened_stage.into(),
            accepted_snapshot: self.accepted_snapshot.as_ref().map(snapshot_basis_view),
            candidate_snapshot: self.candidate_snapshot.as_ref().map(snapshot_basis_view),
            repository_basis_digest: self.repository_basis_digest.as_str().to_owned(),
            allocation_cursor: self.allocation_cursor.get(),
            reopen_authority: self
                .reopen_authority
                .as_deref()
                .map(|authority| Box::new(authority.view())),
        }
    }
}

fn planning_session_state_text(state: PlanningSessionStateInput) -> &'static str {
    match state {
        PlanningSessionStateInput::Drafting => "drafting",
        PlanningSessionStateInput::CandidateReview => "candidate_review",
        PlanningSessionStateInput::Accepted => "accepted",
        PlanningSessionStateInput::Returned => "returned",
    }
}

fn planning_session_context(
    session_id: &str,
    project_path: &HierarchyPath,
    generation: u64,
    opened_stage: LifecycleStage,
    repository_basis_digest: &ContentDigest,
    allocation_cursor: WorkspaceAllocationCursor,
    reopen_authority: Option<&PlanningReopenAuthority>,
) -> ContextDigest {
    let basis = serde_json::to_vec(&(
        "pisct:coordination:planning-session:v2",
        session_id,
        project_path,
        generation,
        opened_stage,
        repository_basis_digest,
        allocation_cursor,
        reopen_authority,
    ))
    .expect("planning session context is serializable");
    ContextDigest::parse(sha256::digest_hex(&basis)).expect("sha256 helper emits a context digest")
}

async fn require_current_planning_reopen_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    expected: Option<&PlanningReopenAuthority>,
) -> Result<(), LifecycleError> {
    let current = super::direct_reopen_storage::current_planning_reopen_authority(
        connection,
        workspace_id,
        project_path,
    )
    .await?;
    if current.as_ref() != expected {
        return Err(LifecycleError::StaleContext);
    }
    Ok(())
}

async fn read_current_authorized_planning_session(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<PlanningSessionRecord>, LifecycleError> {
    let session = read_current_planning_session(connection, workspace_id, project_path).await?;
    if let Some(session) = session.as_ref() {
        require_current_planning_reopen_authority(
            connection,
            workspace_id,
            project_path,
            session.reopen_authority.as_deref(),
        )
        .await?;
    }
    Ok(session)
}

async fn require_planning_candidate_within_reopen_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    session: &PlanningSessionRecord,
    candidate: &SnapshotBasis,
) -> Result<(), LifecycleError> {
    require_current_planning_reopen_authority(
        connection,
        workspace_id,
        project_path,
        session.reopen_authority.as_deref(),
    )
    .await?;
    let Some(authority) = session.reopen_authority.as_deref() else {
        return Ok(());
    };
    let accepted = session.accepted_snapshot.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("direct-reopen planning session has no accepted snapshot".into())
    })?;
    require_snapshot_lineage(connection, workspace_id, &accepted.id).await?;
    require_snapshot_lineage(connection, workspace_id, &candidate.id).await?;
    let mut rows = connection
        .sql_query(
            "SELECT entity_path FROM (
                 SELECT replacement.entity_path AS entity_path
                 FROM coordination_planning_snapshots replacement_snapshot
                 JOIN coordination_snapshot_revisions replacement
                   ON replacement.snapshot_id = replacement_snapshot.snapshot_id
                 JOIN coordination_planning_snapshots prior_snapshot
                   ON prior_snapshot.workspace_id = ?
                  AND prior_snapshot.snapshot_id = ?
                  AND prior_snapshot.content_digest = ?
                 LEFT JOIN coordination_snapshot_revisions prior
                   ON prior.snapshot_id = prior_snapshot.snapshot_id
                  AND prior.entity_path = replacement.entity_path
                 WHERE replacement_snapshot.workspace_id = ?
                   AND replacement_snapshot.snapshot_id = ?
                   AND replacement_snapshot.content_digest = ?
                   AND (prior.revision_id IS NULL OR prior.revision_id <> replacement.revision_id)
                 UNION
                 SELECT prior.entity_path AS entity_path
                 FROM coordination_planning_snapshots prior_snapshot
                 JOIN coordination_snapshot_revisions prior
                   ON prior.snapshot_id = prior_snapshot.snapshot_id
                 JOIN coordination_planning_snapshots replacement_snapshot
                   ON replacement_snapshot.workspace_id = ?
                  AND replacement_snapshot.snapshot_id = ?
                  AND replacement_snapshot.content_digest = ?
                 LEFT JOIN coordination_snapshot_revisions replacement
                   ON replacement.snapshot_id = replacement_snapshot.snapshot_id
                  AND replacement.entity_path = prior.entity_path
                 WHERE prior_snapshot.workspace_id = ?
                   AND prior_snapshot.snapshot_id = ?
                   AND prior_snapshot.content_digest = ?
                   AND replacement.revision_id IS NULL
             ) ORDER BY entity_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(accepted.id.to_string()),
                Value::Text(accepted.digest.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(candidate.id.to_string()),
                Value::Text(candidate.digest.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(candidate.id.to_string()),
                Value::Text(candidate.digest.as_str().to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(accepted.id.to_string()),
                Value::Text(accepted.digest.as_str().to_owned()),
            ],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let changed = HierarchyPath::parse(&row.get::<String>(0)?)?;
        if !authority.allows(&changed) {
            return Err(LifecycleError::AuthorizationDenied(format!(
                "planning candidate changes '{changed}' outside the selected direct-reopen closure"
            )));
        }
    }
    Ok(())
}

async fn require_current_planning_candidate_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    candidate: &SnapshotBasis,
    replacement: bool,
) -> Result<(), LifecycleError> {
    let session = read_current_planning_session(connection, workspace_id, project_path).await?;
    if let Some(session) = session {
        if session.state != PlanningSessionStateInput::CandidateReview
            || session.candidate_snapshot.as_ref() != Some(candidate)
        {
            return Err(LifecycleError::StaleContext);
        }
        require_planning_candidate_within_reopen_authority(
            connection,
            workspace_id,
            project_path,
            &session,
            candidate,
        )
        .await
    } else if replacement {
        Err(LifecycleError::StaleContext)
    } else {
        Ok(())
    }
}

fn planning_repository_basis_digest(
    project_path: &HierarchyPath,
    actor_repository: &CanonicalRepositoryRoot,
    actor_worktree: &CanonicalRepositoryRoot,
) -> Result<ContentDigest, LifecycleError> {
    Ok(ContentDigest::parse(sha256::digest_hex(
        format!(
            "pisct:coordination:planning-repository-basis:v1:{}:{}:{}",
            project_path,
            actor_repository.as_str(),
            actor_worktree.as_str()
        )
        .as_bytes(),
    ))?)
}

#[expect(
    clippy::too_many_arguments,
    reason = "retry lookup binds the exact session command and repository-worktree authority"
)]
async fn planning_session_submission_retry(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    session_id: &str,
    generation: u64,
    context_digest: &ContextDigest,
    repository_basis_digest: &ContentDigest,
    outcome: PlanningSessionSubmitOutcome,
) -> Result<Option<(PlanningSessionView, u64)>, LifecycleError> {
    let common_select =
        "SELECT result.session_id, result.generation, result.context_digest, result.state,
                result.opened_stage, result.accepted_snapshot_id,
                result.accepted_snapshot_digest, result.candidate_snapshot_id,
                result.candidate_snapshot_digest, result.repository_basis_digest,
                result.allocation_cursor, result.reopen_authority_json,
                event.historical_allocation_cursor
         FROM coordination_planning_session_history result
         JOIN coordination_role_events event
           ON event.workspace_id = result.workspace_id
          AND event.sequence = result.event_sequence";
    let (sql, values) = match outcome {
        PlanningSessionSubmitOutcome::WithdrawCandidate => {
            let Some(result_generation) = generation.checked_add(1) else {
                return Ok(None);
            };
            (
                format!(
                    "{common_select}
                     WHERE result.workspace_id = ? AND result.project_path = ?
                       AND result.session_id = ? AND result.generation = ?
                       AND result.state = 'drafting'
                       AND event.command_kind = 'planning_candidate_withdrawn'
                       AND EXISTS (
                           SELECT 1 FROM coordination_planning_session_history candidate
                           WHERE candidate.workspace_id = result.workspace_id
                             AND candidate.project_path = result.project_path
                             AND candidate.session_id = result.session_id
                             AND candidate.generation = ?
                             AND candidate.context_digest = ?
                             AND candidate.state = 'candidate_review'
                       )
                     LIMIT 2"
                ),
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project_path.to_string()),
                    Value::Text(session_id.to_owned()),
                    Value::Integer(to_i64(result_generation)?),
                    Value::Integer(to_i64(generation)?),
                    Value::Text(context_digest.as_str().to_owned()),
                ],
            )
        }
        PlanningSessionSubmitOutcome::ReturnPlanningSession => (
            format!(
                "{common_select}
                 WHERE result.workspace_id = ? AND result.project_path = ?
                   AND result.session_id = ? AND result.generation = ?
                   AND result.context_digest = ? AND result.state = 'returned'
                   AND event.command_kind = 'planning_session_returned'
                 LIMIT 2"
            ),
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                Value::Text(session_id.to_owned()),
                Value::Integer(to_i64(generation)?),
                Value::Text(context_digest.as_str().to_owned()),
            ],
        ),
    };
    let mut rows = connection.sql_query(&sql, values).await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let record = PlanningSessionRecord {
        session_id: row.get::<String>(0)?,
        project_path: project_path.clone(),
        generation: from_i64(row.get::<i64>(1)?)?,
        context_digest: ContextDigest::parse(row.get::<String>(2)?)?,
        state: match row.get::<String>(3)?.as_str() {
            "drafting" => PlanningSessionStateInput::Drafting,
            "returned" => PlanningSessionStateInput::Returned,
            _ => {
                return Err(LifecycleError::Corrupt(
                    "planning session retry resolved a non-result state".into(),
                ));
            }
        },
        opened_stage: parse_stage(&row.get::<String>(4)?)?,
        accepted_snapshot: parse_optional_snapshot_basis(
            row.get::<Option<String>>(5)?,
            row.get::<Option<String>>(6)?,
        )?,
        candidate_snapshot: parse_optional_snapshot_basis(
            row.get::<Option<String>>(7)?,
            row.get::<Option<String>>(8)?,
        )?,
        repository_basis_digest: ContentDigest::parse(row.get::<String>(9)?)?,
        allocation_cursor: WorkspaceAllocationCursor::from_sql(row.get::<i64>(10)?)?,
        reopen_authority: row
            .get::<Option<String>>(11)?
            .map(|value| serde_json::from_str(&value))
            .transpose()?,
    };
    let historical_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(12)?)?.get();
    if record.repository_basis_digest != *repository_basis_digest {
        return Err(LifecycleError::AuthorizationDenied(
            "planning session belongs to a different repository worktree".into(),
        ));
    }
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "planning session submit retry resolves to more than one event".into(),
        ));
    }
    Ok(Some((record.view(), historical_cursor)))
}

async fn read_current_planning_session(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<PlanningSessionRecord>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT session_id, generation, context_digest, state, opened_stage,
                    accepted_snapshot_id, accepted_snapshot_digest,
                    candidate_snapshot_id, candidate_snapshot_digest,
                    repository_basis_digest, allocation_cursor, reopen_authority_json
             FROM coordination_planning_session_projection
             WHERE workspace_id = ? AND project_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "project has more than one current planning session".into(),
        ));
    }
    let state = match row.get::<String>(3)?.as_str() {
        "drafting" => PlanningSessionStateInput::Drafting,
        "candidate_review" => PlanningSessionStateInput::CandidateReview,
        _ => {
            return Err(LifecycleError::Corrupt(
                "current planning session has a terminal state".into(),
            ));
        }
    };
    let record = PlanningSessionRecord {
        session_id: row.get::<String>(0)?,
        project_path: project_path.clone(),
        generation: from_i64(row.get::<i64>(1)?)?,
        context_digest: ContextDigest::parse(row.get::<String>(2)?)?,
        state,
        opened_stage: parse_stage(&row.get::<String>(4)?)?,
        accepted_snapshot: parse_optional_snapshot_basis(
            row.get::<Option<String>>(5)?,
            row.get::<Option<String>>(6)?,
        )?,
        candidate_snapshot: parse_optional_snapshot_basis(
            row.get::<Option<String>>(7)?,
            row.get::<Option<String>>(8)?,
        )?,
        repository_basis_digest: ContentDigest::parse(row.get::<String>(9)?)?,
        allocation_cursor: WorkspaceAllocationCursor::from_sql(row.get::<i64>(10)?)?,
        reopen_authority: row
            .get::<Option<String>>(11)?
            .map(|value| serde_json::from_str(&value))
            .transpose()?,
    };
    let expected_context = planning_session_context(
        &record.session_id,
        &record.project_path,
        record.generation,
        record.opened_stage,
        &record.repository_basis_digest,
        record.allocation_cursor,
        record.reopen_authority.as_deref(),
    );
    if record.context_digest != expected_context
        || (record.state == PlanningSessionStateInput::Drafting
            && record.candidate_snapshot.is_some())
        || (record.state == PlanningSessionStateInput::CandidateReview
            && record.candidate_snapshot.is_none())
    {
        return Err(LifecycleError::Corrupt(
            "current planning session projection is inconsistent".into(),
        ));
    }
    Ok(Some(record))
}

async fn apply_planning_session_recorded(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    session: &PlanningSessionRecord,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    if session.project_path.kind() != EntityKind::Project
        || session.generation == 0
        || session.context_digest
            != planning_session_context(
                &session.session_id,
                &session.project_path,
                session.generation,
                session.opened_stage,
                &session.repository_basis_digest,
                session.allocation_cursor,
                session.reopen_authority.as_deref(),
            )
    {
        return Err(LifecycleError::Corrupt(
            "planning session event has an invalid guard".into(),
        ));
    }
    let inserted = connection
        .sql_execute(
            "INSERT INTO coordination_planning_session_history (
                workspace_id, project_path, session_id, generation, context_digest,
                state, opened_stage, accepted_snapshot_id, accepted_snapshot_digest,
                candidate_snapshot_id, candidate_snapshot_digest, repository_basis_digest,
                allocation_cursor, reopen_authority_json, event_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (workspace_id, session_id, generation, state) DO NOTHING",
            planning_session_values(workspace_id, session, event_sequence),
        )
        .await?;
    if inserted == 0 {
        return Err(LifecycleError::Corrupt(
            "planning session transition duplicates divergent immutable history".into(),
        ));
    }
    if matches!(
        session.state,
        PlanningSessionStateInput::Drafting | PlanningSessionStateInput::CandidateReview
    ) {
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_session_projection (
                    workspace_id, project_path, session_id, generation, context_digest,
                    state, opened_stage, accepted_snapshot_id, accepted_snapshot_digest,
                    candidate_snapshot_id, candidate_snapshot_digest, repository_basis_digest,
                    allocation_cursor, reopen_authority_json, last_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (workspace_id, project_path) DO UPDATE SET
                    session_id = excluded.session_id,
                    generation = excluded.generation,
                    context_digest = excluded.context_digest,
                    state = excluded.state,
                    opened_stage = excluded.opened_stage,
                    accepted_snapshot_id = excluded.accepted_snapshot_id,
                    accepted_snapshot_digest = excluded.accepted_snapshot_digest,
                    candidate_snapshot_id = excluded.candidate_snapshot_id,
                    candidate_snapshot_digest = excluded.candidate_snapshot_digest,
                    repository_basis_digest = excluded.repository_basis_digest,
                    allocation_cursor = excluded.allocation_cursor,
                    reopen_authority_json = excluded.reopen_authority_json,
                    last_sequence = excluded.last_sequence",
                planning_session_values(workspace_id, session, event_sequence),
            )
            .await?;
    } else {
        let deleted = connection
            .sql_execute(
                "DELETE FROM coordination_planning_session_projection
                 WHERE workspace_id = ? AND project_path = ? AND session_id = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(session.project_path.to_string()),
                    Value::Text(session.session_id.clone()),
                ],
            )
            .await?;
        if deleted != 1 {
            return Err(LifecycleError::Corrupt(format!(
                "terminal planning session '{}' removed {deleted} current projections",
                session.session_id
            )));
        }
    }
    Ok(())
}

async fn resume_planning_session_after_review(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let Some(mut session) =
        read_current_planning_session(connection, workspace_id, project_path).await?
    else {
        return Ok(());
    };
    if session.state != PlanningSessionStateInput::CandidateReview {
        return Err(LifecycleError::Corrupt(
            "planning review returned without a candidate-review session".into(),
        ));
    }
    session.generation = session
        .generation
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("planning session generation overflow".into()))?;
    session.state = PlanningSessionStateInput::Drafting;
    session.candidate_snapshot = None;
    session.allocation_cursor = workspace_allocation_cursor(connection, workspace_id).await?;
    session.context_digest = planning_session_context(
        &session.session_id,
        project_path,
        session.generation,
        session.opened_stage,
        &session.repository_basis_digest,
        session.allocation_cursor,
        session.reopen_authority.as_deref(),
    );
    apply_planning_session_recorded(connection, workspace_id, &session, event_sequence).await
}

async fn accept_planning_session_after_review(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    accepted_snapshot: &SnapshotBasis,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let Some(mut session) =
        read_current_planning_session(connection, workspace_id, project_path).await?
    else {
        return Ok(());
    };
    if session.state != PlanningSessionStateInput::CandidateReview
        || session.candidate_snapshot.as_ref() != Some(accepted_snapshot)
    {
        return Err(LifecycleError::Corrupt(
            "planning review accepted a different current candidate session".into(),
        ));
    }
    session.state = PlanningSessionStateInput::Accepted;
    session.accepted_snapshot = Some(accepted_snapshot.clone());
    apply_planning_session_recorded(connection, workspace_id, &session, event_sequence).await
}

fn planning_session_values(
    workspace_id: &WorkspaceId,
    session: &PlanningSessionRecord,
    event_sequence: u64,
) -> Vec<Value> {
    vec![
        Value::Text(workspace_id.to_string()),
        Value::Text(session.project_path.to_string()),
        Value::Text(session.session_id.clone()),
        Value::Integer(i64::try_from(session.generation).expect("planning generation SQL domain")),
        Value::Text(session.context_digest.as_str().to_owned()),
        Value::Text(planning_session_state_text(session.state).to_owned()),
        Value::Text(session.opened_stage.as_str().to_owned()),
        session
            .accepted_snapshot
            .as_ref()
            .map_or(Value::Null, |snapshot| Value::Text(snapshot.id.to_string())),
        session
            .accepted_snapshot
            .as_ref()
            .map_or(Value::Null, |snapshot| {
                Value::Text(snapshot.digest.as_str().to_owned())
            }),
        session
            .candidate_snapshot
            .as_ref()
            .map_or(Value::Null, |snapshot| Value::Text(snapshot.id.to_string())),
        session
            .candidate_snapshot
            .as_ref()
            .map_or(Value::Null, |snapshot| {
                Value::Text(snapshot.digest.as_str().to_owned())
            }),
        Value::Text(session.repository_basis_digest.as_str().to_owned()),
        Value::Integer(session.allocation_cursor.as_sql()),
        session
            .reopen_authority
            .as_ref()
            .map_or(Value::Null, |authority| {
                Value::Text(
                    serde_json::to_string(authority)
                        .expect("planning reopen authority is serializable"),
                )
            }),
        Value::Integer(i64::try_from(event_sequence).expect("event sequence SQL domain")),
    ]
}

fn parse_optional_snapshot_basis(
    id: Option<String>,
    digest: Option<String>,
) -> Result<Option<SnapshotBasis>, LifecycleError> {
    match (id, digest) {
        (Some(id), Some(digest)) => Ok(Some(SnapshotBasis {
            id: PlanningSnapshotId::parse(id)?,
            digest: ContentDigest::parse(digest)?,
        })),
        (None, None) => Ok(None),
        _ => Err(LifecycleError::Corrupt(
            "planning snapshot identity and digest disagree".into(),
        )),
    }
}

async fn write_planning_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    state: &PlanningProjectionState,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_project_planning_projection (
                workspace_id, project_path, accepted_snapshot_id, accepted_snapshot_digest,
                candidate_snapshot_id, candidate_snapshot_digest, interrupted_stage,
                candidate_origin, resume_stage, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (workspace_id, project_path) DO UPDATE SET
                accepted_snapshot_id = excluded.accepted_snapshot_id,
                accepted_snapshot_digest = excluded.accepted_snapshot_digest,
                candidate_snapshot_id = excluded.candidate_snapshot_id,
                candidate_snapshot_digest = excluded.candidate_snapshot_digest,
                interrupted_stage = excluded.interrupted_stage,
                candidate_origin = excluded.candidate_origin,
                resume_stage = excluded.resume_stage,
                last_sequence = excluded.last_sequence",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
                state
                    .accepted
                    .as_ref()
                    .map_or(Value::Null, |snapshot| Value::Text(snapshot.id.to_string())),
                state.accepted.as_ref().map_or(Value::Null, |snapshot| {
                    Value::Text(snapshot.digest.as_str().to_owned())
                }),
                state
                    .candidate
                    .as_ref()
                    .map_or(Value::Null, |snapshot| Value::Text(snapshot.id.to_string())),
                state.candidate.as_ref().map_or(Value::Null, |snapshot| {
                    Value::Text(snapshot.digest.as_str().to_owned())
                }),
                state.interrupted_stage.map_or(Value::Null, |stage| {
                    Value::Text(stage_text(stage).to_owned())
                }),
                state.candidate_origin.map_or(Value::Null, |origin| {
                    Value::Text(
                        match origin {
                            PlanningCandidateOrigin::Initial => "initial",
                            PlanningCandidateOrigin::ActiveReplan => "active_replan",
                        }
                        .to_owned(),
                    )
                }),
                state.resume_stage.map_or(Value::Null, |stage| {
                    Value::Text(stage_text(stage).to_owned())
                }),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

async fn require_snapshot_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    snapshot: &SnapshotBasis,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_planning_snapshots
         WHERE workspace_id = ? AND scope_path = ? AND snapshot_id = ? AND content_digest = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project_path.to_string()),
            Value::Text(snapshot.id.to_string()),
            Value::Text(snapshot.digest.as_str().to_owned()),
        ],
    )
    .await?;
    if count == 1 {
        require_snapshot_identity(connection, workspace_id, snapshot).await
    } else {
        Err(LifecycleError::Corrupt(
            "planning projection references an unknown snapshot basis".into(),
        ))
    }
}

async fn require_snapshot_identity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot: &SnapshotBasis,
) -> Result<(), LifecycleError> {
    if scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_planning_snapshots
         WHERE workspace_id = ? AND snapshot_id = ? AND content_digest = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(snapshot.id.to_string()),
            Value::Text(snapshot.digest.as_str().to_owned()),
        ],
    )
    .await?
        != 1
    {
        return Err(LifecycleError::Corrupt(
            "planning snapshot has no exact immutable identity".into(),
        ));
    }
    require_snapshot_lineage(connection, workspace_id, &snapshot.id).await
}

async fn require_snapshot_lineage(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
) -> Result<(), LifecycleError> {
    if scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_planning_snapshots
         WHERE workspace_id = ? AND snapshot_id = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(snapshot_id.to_string()),
        ],
    )
    .await?
        != 1
    {
        return Err(LifecycleError::Corrupt(
            "planning snapshot has no exact workspace source".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT selection.entity_path, selection.revision_id
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
             ORDER BY selection.entity_path, selection.revision_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_string()),
            ],
        )
        .await?;
    let mut paths = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        let selected_path = HierarchyPath::parse(&row.get::<String>(0)?)?;
        let revision_id = DocumentRevisionId::parse(row.get::<String>(1)?)?;
        let revision = load_revision_by_id(connection, workspace_id, &revision_id).await?;
        if revision.entity_path != selected_path
            || revision.revision_path.document() != &selected_path
            || !paths.insert(selected_path)
            || !revisions.insert(revision_id)
        {
            return Err(LifecycleError::Corrupt(
                "planning snapshot has invalid immutable revision lineage".into(),
            ));
        }
    }
    Ok(())
}

async fn accepted_snapshot_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<SnapshotBasis>, LifecycleError> {
    Ok(
        planning_projection_state(connection, workspace_id, project_path)
            .await?
            .accepted,
    )
}

async fn candidate_snapshot_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<SnapshotBasis>, LifecycleError> {
    Ok(
        planning_projection_state(connection, workspace_id, project_path)
            .await?
            .candidate,
    )
}

async fn assignment_snapshot_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<Option<SnapshotBasis>, LifecycleError> {
    if action.stage == LifecycleStage::PlanningReview {
        candidate_snapshot_basis(connection, workspace_id, &action.project_path).await
    } else {
        accepted_snapshot_basis(connection, workspace_id, &action.project_path).await
    }
}

async fn latest_published_snapshot_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
) -> Result<Option<SnapshotBasis>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT snapshot_id, content_digest FROM coordination_planning_snapshots
             WHERE workspace_id = ? AND scope_path = ?
             ORDER BY published_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        Ok(Some(SnapshotBasis {
            id: PlanningSnapshotId::parse(row.get::<String>(0)?)?,
            digest: ContentDigest::parse(row.get::<String>(1)?)?,
        }))
    })
}

async fn recorded_dependencies(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
    tasks: &[HierarchyPath],
) -> Result<BTreeSet<(HierarchyPath, HierarchyPath)>, LifecycleError> {
    require_snapshot_lineage(connection, workspace_id, snapshot_id).await?;
    let mut rows = connection
        .sql_query(
            "SELECT section.body
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             JOIN coordination_document_sections mutable
               ON mutable.workspace_id = revision.workspace_id
              AND mutable.document_id = revision.document_id
              AND mutable.section_id = section.section_id
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
               AND section.section_kind = 'dependency'
               AND section.archived = 0
             ORDER BY selection.entity_path, section.ordinal, section.section_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_string()),
            ],
        )
        .await?;
    let mut edges = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        edges.extend(dependency_edges_from_body(&row.get::<String>(0)?, tasks));
    }
    Ok(edges)
}

pub(super) fn dependency_edges_from_body(
    body: &str,
    tasks: &[HierarchyPath],
) -> BTreeSet<(HierarchyPath, HierarchyPath)> {
    let mut output = BTreeSet::new();
    for line in body.lines().filter(|line| line.contains("->")) {
        let groups = line
            .split("->")
            .map(|group| {
                group
                    .split(['+', ',', ' '])
                    .filter_map(|token| resolve_task_token(token, tasks))
                    .collect::<Vec<_>>()
            })
            .filter(|group| !group.is_empty())
            .collect::<Vec<_>>();
        for pair in groups.windows(2) {
            for target in &pair[1] {
                for dependency in &pair[0] {
                    if target != dependency {
                        output.insert((target.clone(), dependency.clone()));
                    }
                }
            }
        }
    }
    output
}

fn resolve_task_token(token: &str, tasks: &[HierarchyPath]) -> Option<HierarchyPath> {
    let token = token.trim_matches(|character: char| {
        !character.is_ascii_alphanumeric() && !matches!(character, '/' | '_')
    });
    if token.starts_with('P') {
        return HierarchyPath::parse(token)
            .ok()
            .filter(|path| path.kind() == EntityKind::Task);
    }
    if token.len() >= 3
        && token.starts_with('T')
        && token[1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        let suffix = format!("/{token}");
        let mut matches = tasks
            .iter()
            .filter(|task| task.to_string().ends_with(&suffix));
        let first = matches.next()?.clone();
        return matches.next().is_none().then_some(first);
    }
    None
}

#[expect(
    clippy::too_many_arguments,
    reason = "one complete normalized action seed"
)]
fn new_action(
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    target_path: &HierarchyPath,
    generation: u64,
    role: CoordinationRole,
    action: StoredActionKind,
    stage: LifecycleStage,
    precedence: u32,
    planning_snapshot_id: Option<PlanningSnapshotId>,
    planning_snapshot_digest: Option<ContentDigest>,
    dependencies: Vec<HierarchyPath>,
) -> ActionRecord {
    ActionRecord {
        action_id: super::domain::AssignmentId::generate().to_string(),
        workspace_id: workspace_id.clone(),
        project_path: project_path.clone(),
        target_path: target_path.clone(),
        generation,
        role,
        action,
        stage,
        state: StoredAssignmentState::Pending,
        precedence,
        assignment_id: None,
        planning_snapshot_id,
        planning_snapshot_digest,
        dependencies,
    }
}

fn definition_action(stage: LifecycleStage) -> ActionDefinition {
    active_workflow()
        .expect("service startup validates the active workflow")
        .action(stage)
        .expect("validated action stage has one action definition")
}

fn production_stage_for_activation(
    activation: Activation,
) -> Result<LifecycleStage, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    workflow
        .action_stage_for_activation(activation)
        .and_then(|stage| stage.stage().lifecycle_stage())
        .ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "active workflow has no unique production action for {activation:?}"
            ))
        })
}

fn production_stage_for_primitive(
    primitive: EnginePrimitive,
) -> Result<LifecycleStage, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    workflow
        .engine_stage(primitive)
        .and_then(|stage| stage.stage().lifecycle_stage())
        .ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "active workflow has no unique production stage for {primitive:?}"
            ))
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "definition-backed action construction retains complete snapshot authority"
)]
fn new_defined_action(
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    target_path: &HierarchyPath,
    generation: u64,
    stage: LifecycleStage,
    planning_snapshot_id: Option<PlanningSnapshotId>,
    planning_snapshot_digest: Option<ContentDigest>,
    dependencies: Vec<HierarchyPath>,
) -> ActionRecord {
    let definition = definition_action(stage);
    new_action(
        workspace_id,
        project_path,
        target_path,
        generation,
        definition.role,
        stored_action_kind(definition.action_kind),
        stage,
        u32::from(definition.precedence),
        planning_snapshot_id,
        planning_snapshot_digest,
        dependencies,
    )
}

fn review_action(completed: &ActionRecord) -> Result<ActionRecord, LifecycleError> {
    Ok(new_defined_action(
        &completed.workspace_id,
        &completed.project_path,
        &completed.target_path,
        completed.generation,
        production_stage_for_activation(Activation::TaskImplementationCompleted)?,
        completed.planning_snapshot_id.clone(),
        completed.planning_snapshot_digest.clone(),
        Vec::new(),
    ))
}

fn is_boundary_review(action: &ActionRecord) -> bool {
    active_workflow()
        .ok()
        .and_then(|workflow| workflow.stage(action.stage))
        .is_some_and(|stage| stage.review_kind == ReviewKind::Boundary)
}

fn normalize_boundary_changes_command(
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
    review_path: &HierarchyPath,
    review_generation: u64,
    context_digest: &ContextDigest,
    mut findings: Vec<BoundaryReviewFindingInput>,
) -> Result<BoundaryChangesRequestedCommand, LifecycleError> {
    if findings.is_empty() || findings.len() > 64 {
        return Err(LifecycleError::InvalidReviewDecision(
            "changes requested requires 1..=64 findings".into(),
        ));
    }
    if review_generation == 0 || review_generation > i64::MAX as u64 {
        return Err(LifecycleError::InvalidReviewDecision(
            "review generation is outside the storage domain".into(),
        ));
    }
    for finding in &findings {
        BoundaryReviewFindingFact::new(
            "normalization-probe",
            finding.task_path.to_string(),
            finding.task_generation,
            finding.severity,
            finding.summary.clone(),
            finding.detail.clone(),
        )
        .map_err(|error| LifecycleError::InvalidReviewDecision(error.to_string()))?;
    }
    findings.sort_by(|left, right| {
        (
            &left.task_path,
            left.task_generation,
            left.severity,
            &left.summary,
            &left.detail,
        )
            .cmp(&(
                &right.task_path,
                right.task_generation,
                right.severity,
                &right.summary,
                &right.detail,
            ))
    });
    if findings.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(LifecycleError::InvalidReviewDecision(
            "boundary findings contain an exact duplicate".into(),
        ));
    }
    let request_digest = sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:boundary-submission-request:v1",
        SubmissionDisposition::ChangesRequested,
        &findings,
    ))?);
    let retry_key = sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:boundary-submission-retry:v1",
        workspace_id,
        incarnation,
        review_path,
        review_generation,
        context_digest,
    ))?);
    Ok(BoundaryChangesRequestedCommand {
        retry_key,
        request_digest,
        workspace_id: workspace_id.clone(),
        incarnation: incarnation.clone(),
        review_path: review_path.clone(),
        review_generation,
        context_digest: context_digest.clone(),
        findings,
        result_digest: String::new(),
    })
}

async fn boundary_changes_requested_retry(
    connection: &Connection,
    command: &BoundaryChangesRequestedCommand,
) -> Result<Option<BoundaryChangesRequestedReceipt>, LifecycleError> {
    let lookup = SubmissionReceiptLookup {
        retry_key: command.retry_key.clone(),
        request_digest: command.request_digest.clone(),
        incarnation: command.incarnation.clone(),
    };
    let mut rows = connection
        .sql_query(
            "SELECT workspace_sequence, event_id, command_kind, command_json, payload_json
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_digest = ?
             LIMIT 2",
            vec![
                Value::Text(command.workspace_id.to_string()),
                Value::Text(lookup.command_digest()?),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "boundary changes retry resolves to more than one event".into(),
        ));
    }
    if row.get::<String>(2)? != "boundary_review_changes_requested"
        || row.get::<String>(3)? != serde_json::to_string(&lookup)?
    {
        return Err(LifecycleError::Corrupt(
            "boundary changes retry resolves to a different outcome".into(),
        ));
    }
    let event_id = EventId::parse(row.get::<String>(1)?)?;
    let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(4)?)?;
    let RoleEventPayload::BoundaryReviewChangesRequested { correction } = payload else {
        return Err(LifecycleError::Corrupt(
            "boundary review receipt resolves to the wrong role event".into(),
        ));
    };
    let mut stored_request = correction.command.clone();
    stored_request.result_digest.clear();
    if stored_request != *command
        || correction.result.workspace_cursor != from_i64(row.get::<i64>(0)?)?
        || correction.command.result_digest != correction.result.complete_result.result_digest
    {
        return Err(LifecycleError::Corrupt(
            "boundary review command and receipt diverge".into(),
        ));
    }
    validate_boundary_correction_shape(&correction)?;
    validate_boundary_correction_projection(connection, &correction).await?;
    let decision = ReviewGraphMutation::new(
        correction.command.workspace_id.clone(),
        format!("role-boundary-decision-{event_id}"),
        ReviewGraphFact::ReviewDecision(correction.review_decision.clone()),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    review_graph_storage::validate_exact_receipt_bounded(connection, &decision).await?;
    let receipt = correction.result.complete_result.validate()?;
    let invalidated_ids = receipt
        .invalidated
        .iter()
        .map(|row| row.action_id.as_str())
        .collect::<BTreeSet<_>>();
    let expected_invalidated_ids = correction
        .invalidated_action_ids
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let invalidated_are_ordered = receipt.invalidated.windows(2).all(|pair| {
        HierarchyPath::parse(&pair[0].path)
            .expect("stored invalidation path was validated")
            .cmp(
                &HierarchyPath::parse(&pair[1].path)
                    .expect("stored invalidation path was validated"),
            )
            .then_with(|| pair[0].action_generation.cmp(&pair[1].action_generation))
            .then_with(|| pair[0].action_id.cmp(&pair[1].action_id))
            .is_lt()
    });
    if invalidated_ids != expected_invalidated_ids
        || receipt.invalidated.len() != correction.invalidated_action_ids.len()
        || !invalidated_are_ordered
        || receipt.reseeded != reseeded_action_rows_from_actions(&correction.replacement_actions)
        || receipt.review_receipt.as_ref().is_none_or(|review| {
            review.invalidated != receipt.invalidated || review.reseeded != receipt.reseeded
        })
    {
        return Err(LifecycleError::Corrupt(
            "boundary retry receipt rows differ from its recorded transition".into(),
        ));
    }
    Ok(Some(correction.result))
}

async fn boundary_submission_receipt(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    correction: &BoundaryReviewChangesRequested,
) -> Result<SubmissionReceipt, LifecycleError> {
    let invalidated = submission_action_rows_in_transaction(
        connection,
        workspace_id,
        &correction.invalidated_action_ids,
        Some(&correction.action.action_id),
    )
    .await?;
    let reseeded = reseeded_action_rows_from_actions(&correction.replacement_actions);
    let review_receipt = ReviewReceiptView {
        kind: ReviewReceiptKind::Boundary,
        disposition: ReviewReceiptDisposition::ChangesRequested,
        frozen_basis_digest: correction.review_decision.basis.basis_digest.clone(),
        evidence_id: correction.review_decision.evidence_id.clone(),
        finding_ids: correction.review_decision.finding_ids.clone(),
        finding_targets: correction
            .review_decision
            .findings
            .iter()
            .map(|finding| format!("{}/g{}", finding.task_path, finding.task_generation))
            .collect(),
        invalidated: invalidated.clone(),
        reseeded: reseeded.clone(),
    };
    Ok(SubmissionReceipt {
        operation: SubmittedOperation::Submitted,
        path: correction.action.target_path.to_string(),
        generation: correction.action.generation,
        assignment_id: correction
            .action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("boundary review has no assignment".into()))?
            .to_string(),
        outcome: SubmissionDisposition::ChangesRequested,
        before: AssignmentStateView {
            role: correction.action.role.into(),
            action: correction.action.action.into(),
            stage: correction.action.stage.into(),
            state: AssignmentStateInput::CheckedOut,
        },
        after: AssignmentStateView {
            role: correction.action.role.into(),
            action: correction.action.action.into(),
            stage: correction.action.stage.into(),
            state: AssignmentStateInput::Returned,
        },
        workspace_cursor: correction.result.workspace_cursor,
        review_receipt: Some(review_receipt),
        cycle_cleanup: None,
        invalidated,
        reseeded,
        prompt_request: None,
    })
}

fn boundary_accepted_submission_receipt(
    prior_action: &ActionRecord,
    accepted_action: &ActionRecord,
    decision: &ReviewDecisionFact,
    workspace_cursor: u64,
) -> Result<SubmissionReceipt, LifecycleError> {
    if prior_action.action_id != accepted_action.action_id
        || prior_action.assignment_id != accepted_action.assignment_id
        || !matches!(
            prior_action.state,
            StoredAssignmentState::CheckedOut | StoredAssignmentState::Completed
        )
        || accepted_action.state != StoredAssignmentState::Accepted
        || decision.action_id != accepted_action.action_id
        || decision.disposition != ReviewDisposition::Accepted
        || !decision.findings.is_empty()
        || !decision.finding_ids.is_empty()
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary receipt authority is inconsistent".into(),
        ));
    }
    let review_receipt = ReviewReceiptView {
        kind: ReviewReceiptKind::Boundary,
        disposition: ReviewReceiptDisposition::Clean,
        frozen_basis_digest: decision.basis.basis_digest.clone(),
        evidence_id: decision.evidence_id.clone(),
        finding_ids: Vec::new(),
        finding_targets: Vec::new(),
        invalidated: Vec::new(),
        reseeded: Vec::new(),
    };
    Ok(SubmissionReceipt {
        operation: SubmittedOperation::Submitted,
        path: accepted_action.target_path.to_string(),
        generation: accepted_action.generation,
        assignment_id: accepted_action
            .assignment_id
            .as_ref()
            .ok_or_else(|| LifecycleError::Corrupt("boundary review has no assignment".into()))?
            .to_string(),
        outcome: SubmissionDisposition::Accepted,
        before: AssignmentStateView {
            role: prior_action.role.into(),
            action: prior_action.action.into(),
            stage: prior_action.stage.into(),
            state: prior_action.state.into(),
        },
        after: AssignmentStateView {
            role: accepted_action.role.into(),
            action: accepted_action.action.into(),
            stage: accepted_action.stage.into(),
            state: AssignmentStateInput::Accepted,
        },
        workspace_cursor,
        review_receipt: Some(review_receipt),
        cycle_cleanup: None,
        invalidated: Vec::new(),
        reseeded: Vec::new(),
        prompt_request: None,
    })
}

async fn validate_boundary_accepted_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &BoundaryReviewAccepted,
) -> Result<SubmissionReceipt, LifecycleError> {
    if decision.command.workspace_id != *workspace_id
        || decision.command.review_path != decision.action.target_path
        || decision.command.review_generation != decision.action.generation
        || decision.command.result_digest != decision.complete_result.result_digest
        || !is_boundary_review(&decision.action)
        || decision.action.state != StoredAssignmentState::Accepted
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary event command and action disagree".into(),
        ));
    }
    let prior = action_for_request(
        connection,
        workspace_id,
        &decision.command.review_path,
        decision.command.review_generation,
        &decision.command.context_digest,
    )
    .await?;
    let mut expected_action = prior.clone();
    expected_action.state = StoredAssignmentState::Accepted;
    if !matches!(
        prior.state,
        StoredAssignmentState::CheckedOut | StoredAssignmentState::Completed
    ) || expected_action != decision.action
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary event differs from the prior assignment".into(),
        ));
    }
    let expected_decision =
        freeze_accepted_review_decision(connection, workspace_id, &decision.action).await?;
    if expected_decision != decision.review_decision {
        return Err(LifecycleError::Corrupt(
            "accepted boundary review differs from frozen review and Git authority".into(),
        ));
    }
    let mut expected_derived = Vec::new();
    if decision.action.target_path.kind() == EntityKind::Task
        && let Some(mut implementation) =
            completed_implementation(connection, workspace_id, &decision.action.target_path).await?
    {
        implementation.state = StoredAssignmentState::Accepted;
        expected_derived.push(implementation);
    }
    if expected_derived != decision.derived_actions {
        return Err(LifecycleError::Corrupt(
            "accepted boundary derived actions differ from prior projection".into(),
        ));
    }
    let expected_advance = lifecycle_advance_after(
        connection,
        &decision.action,
        &decision.derived_actions,
        &decision.command.context_digest,
    )
    .await?;
    if !lifecycle_advance_matches(
        decision.lifecycle_advance.as_ref(),
        expected_advance.as_ref(),
    ) {
        return Err(LifecycleError::Corrupt(
            "accepted boundary lifecycle transition differs from prior projection".into(),
        ));
    }
    let workspace_cursor = workspace_allocation_cursor(connection, workspace_id)
        .await?
        .get();
    let expected = boundary_accepted_submission_receipt(
        &prior,
        &decision.action,
        &decision.review_decision,
        workspace_cursor,
    )?;
    decision.complete_result.require_exact(&expected)?;
    Ok(expected)
}

fn lifecycle_advance_matches(
    actual: Option<&LifecycleAdvance>,
    expected: Option<&LifecycleAdvance>,
) -> bool {
    match (actual, expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => {
            super::domain::LifecycleDecisionId::parse(actual.decision_id.clone()).is_ok()
                && actual.from == expected.from
                && actual.to == expected.to
                && actual.basis_digest == expected.basis_digest
        }
        (None, Some(_)) | (Some(_), None) => false,
    }
}

async fn boundary_accepted_retry(
    connection: &Connection,
    command: &BoundaryAcceptedCommand,
) -> Result<Option<SubmissionReceipt>, LifecycleError> {
    let lookup = SubmissionReceiptLookup {
        retry_key: command.retry_key.clone(),
        request_digest: command.request_digest.clone(),
        incarnation: command.incarnation.clone(),
    };
    let mut rows = connection
        .sql_query(
            "SELECT event_id, command_kind, command_json, payload_json
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_digest = ?
             LIMIT 2",
            vec![
                Value::Text(command.workspace_id.to_string()),
                Value::Text(lookup.command_digest()?),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "accepted boundary retry resolves to more than one event".into(),
        ));
    }
    if row.get::<String>(1)? != "boundary_review_accepted"
        || row.get::<String>(2)? != serde_json::to_string(&lookup)?
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary retry resolves to a different outcome".into(),
        ));
    }
    let event_id = EventId::parse(row.get::<String>(0)?)?;
    let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(3)?)?;
    let RoleEventPayload::BoundaryReviewAccepted { decision } = payload else {
        return Err(LifecycleError::Corrupt(
            "accepted boundary retry resolves to a different event".into(),
        ));
    };
    let mut stored_request = decision.command.clone();
    stored_request.result_digest.clear();
    if stored_request != *command
        || decision.command.result_digest != decision.complete_result.result_digest
    {
        return Err(LifecycleError::Corrupt(
            "accepted boundary command and canonical receipt disagree".into(),
        ));
    }
    let expected_decision =
        freeze_accepted_review_decision(connection, &command.workspace_id, &decision.action)
            .await?;
    if expected_decision != decision.review_decision {
        return Err(LifecycleError::Corrupt(
            "accepted boundary retry differs from frozen review authority".into(),
        ));
    }
    let mutation = ReviewGraphMutation::new(
        command.workspace_id.clone(),
        format!("role-boundary-accepted-{event_id}"),
        ReviewGraphFact::ReviewDecision(decision.review_decision.clone()),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    review_graph_storage::validate_exact_receipt_bounded(connection, &mutation).await?;
    let complete = decision.complete_result.validate()?;
    let mut prior = decision.action.clone();
    prior.state = match complete.before.state {
        AssignmentStateInput::CheckedOut => StoredAssignmentState::CheckedOut,
        AssignmentStateInput::Completed => StoredAssignmentState::Completed,
        _ => {
            return Err(LifecycleError::Corrupt(
                "accepted boundary retry has an invalid prior assignment state".into(),
            ));
        }
    };
    let expected = boundary_accepted_submission_receipt(
        &prior,
        &decision.action,
        &decision.review_decision,
        complete.workspace_cursor,
    )?;
    decision.complete_result.require_exact(&expected)?;
    require_historical_workspace_cursor(
        connection,
        &command.workspace_id,
        &event_id,
        expected.workspace_cursor,
    )
    .await?;
    Ok(Some(expected))
}

async fn validate_boundary_finding_targets(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    basis: &BoundaryReviewBasis,
    command: &BoundaryChangesRequestedCommand,
) -> Result<BTreeMap<(HierarchyPath, u64), Option<String>>, LifecycleError> {
    let graph = review_graph_storage::reduced_state(connection).await?;
    let frozen_receipts = validate_finding_targets_against_frozen_basis(
        &graph,
        &workspace_id.to_string(),
        basis,
        command
            .findings
            .iter()
            .map(|finding| (finding.task_path.to_string(), finding.task_generation)),
    )
    .map_err(|error| LifecycleError::InvalidReviewDecision(error.to_string()))?;
    let mut validated = BTreeMap::new();
    for (finding, frozen_receipt) in command.findings.iter().zip(&frozen_receipts) {
        let action_id = current_task_review_action_id(
            connection,
            workspace_id,
            action,
            &finding.task_path,
            finding.task_generation,
            frozen_receipt.as_ref(),
        )
        .await?;
        if let Some(prior) = validated.insert(
            (finding.task_path.clone(), finding.task_generation),
            action_id.clone(),
        ) && prior != action_id
        {
            return Err(LifecycleError::Corrupt(
                "duplicate boundary finding target resolved inconsistently".into(),
            ));
        }
    }
    Ok(validated)
}

async fn current_task_review_action_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    boundary_action: &ActionRecord,
    task_path: &HierarchyPath,
    task_generation: u64,
    frozen_receipt: Option<&ReviewPrerequisite>,
) -> Result<Option<String>, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    if workflow.is_task_completion_action_stage(boundary_action.stage.into()) {
        if frozen_receipt.is_some() {
            return Err(LifecycleError::Corrupt(
                "task-review finding unexpectedly resolved a prerequisite receipt".into(),
            ));
        }
        let implementation = completed_implementation(connection, workspace_id, task_path)
            .await?
            .ok_or_else(|| {
                LifecycleError::InvalidReviewDecision(format!(
                    "finding target '{task_path}/g{task_generation}' has no current completed implementation"
                ))
            })?;
        if boundary_action.target_path != *task_path
            || boundary_action.generation != task_generation
            || implementation.generation != task_generation
        {
            return Err(LifecycleError::InvalidReviewDecision(format!(
                "finding target '{task_path}/g{task_generation}' is not the exact current task under review"
            )));
        }
        return Ok(None);
    }
    let mut rows = connection
        .sql_query(
            "SELECT receipt.action_id, receipt.receipt_id
             FROM coordination_review_receipt_projection receipt
             JOIN coordination_action_projection action
               ON action.workspace_id = receipt.workspace_id
              AND action.action_id = receipt.action_id
             WHERE receipt.workspace_id = ? AND receipt.review_path = ?
               AND receipt.review_generation = ? AND receipt.disposition = 'accepted'
               AND receipt.current = 1 AND action.lifecycle_stage = ?
               AND action.state = 'accepted' AND action.invalidated_sequence IS NULL
             ORDER BY receipt.receipt_id LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(task_path.to_string()),
                Value::Integer(to_i64(task_generation)?),
                Value::Text(
                    production_stage_for_activation(Activation::TaskImplementationCompleted)?
                        .as_str()
                        .to_owned(),
                ),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::InvalidReviewDecision(format!(
            "finding target '{task_path}/g{task_generation}' is not the exact current task review"
        ))
    })?;
    let action_id = row.get::<String>(0)?;
    let receipt_id = row.get::<String>(1)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(format!(
            "finding target '{task_path}/g{task_generation}' has multiple accepted receipts"
        )));
    }
    let frozen_receipt = frozen_receipt.ok_or_else(|| {
        LifecycleError::Corrupt(
            "non-task boundary finding has no frozen task-review receipt".into(),
        )
    })?;
    if frozen_receipt.path != task_path.to_string()
        || frozen_receipt.generation != task_generation
        || frozen_receipt.receipt_id != receipt_id
    {
        return Err(LifecycleError::InvalidReviewDecision(format!(
            "finding target '{task_path}/g{task_generation}' does not match its exact current receipt in the frozen prerequisite receipt closure"
        )));
    }
    Ok(Some(action_id))
}

fn validate_boundary_correction_shape(
    correction: &BoundaryReviewChangesRequested,
) -> Result<(), LifecycleError> {
    if correction.command.workspace_id != correction.action.workspace_id
        || correction.command.review_path != correction.action.target_path
        || correction.command.review_generation != correction.action.generation
        || correction.action.state != StoredAssignmentState::Returned
        || correction.review_decision.disposition != ReviewDisposition::ChangesRequested
        || correction.review_decision.action_id != correction.action.action_id
        || correction.result.review_path != correction.action.target_path
        || correction.result.review_generation != correction.action.generation
        || correction.result.review_receipt_id != correction.review_decision.receipt_id
        || correction.result.evidence_id != correction.review_decision.evidence_id
        || correction.result.finding_ids != correction.review_decision.finding_ids
        || correction.result.invalidated_action_ids != correction.invalidated_action_ids
        || correction.result.reseeded_action_ids
            != correction
                .replacement_actions
                .iter()
                .map(|action| action.action_id.clone())
                .collect::<Vec<_>>()
        || !correction
            .invalidated_action_ids
            .contains(&correction.action.action_id)
        || correction.review_decision.findings.len() != correction.command.findings.len()
    {
        return Err(LifecycleError::Corrupt(
            "boundary review correction event is internally inconsistent".into(),
        ));
    }
    for (authored, stored) in correction
        .command
        .findings
        .iter()
        .zip(&correction.review_decision.findings)
    {
        if authored.task_path.to_string() != stored.task_path
            || authored.task_generation != stored.task_generation
            || authored.severity != stored.severity
            || authored.summary != stored.summary
            || authored.detail != stored.detail
        {
            return Err(LifecycleError::Corrupt(
                "boundary finding command and durable fact diverge".into(),
            ));
        }
    }
    Ok(())
}

async fn validate_boundary_correction_projection(
    connection: &Connection,
    correction: &BoundaryReviewChangesRequested,
) -> Result<(), LifecycleError> {
    let result_json = serde_json::to_string(
        &ReviewGraphMutation::new(
            correction.command.workspace_id.clone(),
            "projection-validation",
            ReviewGraphFact::ReviewDecision(correction.review_decision.clone()),
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?
        .result(),
    )?;
    let mut rows = connection
        .sql_query(
            "SELECT evidence_id, finding_ids_json, result_json
             FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND receipt_id = ? LIMIT 2",
            vec![
                Value::Text(correction.command.workspace_id.to_string()),
                Value::Text(correction.result.review_receipt_id.clone()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("boundary review receipt projection is missing".into())
    })?;
    if row.get::<String>(0)? != correction.result.evidence_id
        || serde_json::from_str::<Vec<String>>(&row.get::<String>(1)?)?
            != correction.result.finding_ids
        || row.get::<String>(2)? != result_json
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "boundary review receipt projection diverges".into(),
        ));
    }
    Ok(())
}

pub(super) async fn freeze_action_prerequisites(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<ActionPrerequisitesFact, LifecycleError> {
    let mut prerequisites = Vec::new();
    if action.stage == LifecycleStage::ProjectReview {
        if action.dependencies.as_slice() != [action.target_path.clone()] {
            return Err(LifecycleError::Corrupt(
                "project review does not depend on its exact project finalization".into(),
            ));
        }
        let mut finalizations = connection
            .sql_query(
                "SELECT finalization_id, project_generation
                 FROM coordination_project_finalization_receipts
                 WHERE workspace_id = ? AND project_path = ? AND current = 1
                 ORDER BY recorded_sequence DESC LIMIT 2",
                vec![
                    Value::Text(action.workspace_id.to_string()),
                    Value::Text(action.target_path.to_string()),
                ],
            )
            .await?;
        let row = finalizations.next().await?;
        let finalization_identity = if let Some(row) = row {
            (row.get::<String>(0)?, from_i64(row.get::<i64>(1)?)?)
        } else {
            #[cfg(not(test))]
            return Err(LifecycleError::NoEligibleAction(action.target_path.clone()));
            #[cfg(test)]
            {
                let mut actions = connection
                    .sql_query(
                        "SELECT action_id, generation FROM coordination_action_projection
                         WHERE workspace_id = ? AND target_path = ?
                           AND lifecycle_stage = 'project_finalization'
                         ORDER BY generation DESC LIMIT 2",
                        vec![
                            Value::Text(action.workspace_id.to_string()),
                            Value::Text(action.target_path.to_string()),
                        ],
                    )
                    .await?;
                let fallback = actions
                    .next()
                    .await?
                    .ok_or_else(|| LifecycleError::NoEligibleAction(action.target_path.clone()))?;
                (
                    fallback.get::<String>(0)?,
                    from_i64(fallback.get::<i64>(1)?)?,
                )
            }
        };
        prerequisites.push(
            ReviewPrerequisite::new(
                action.target_path.to_string(),
                finalization_identity.1,
                finalization_identity.0,
            )
            .map_err(|error| LifecycleError::Corrupt(error.to_string()))?,
        );
        if finalizations.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "project has multiple current finalization receipts".into(),
            ));
        }

        let mut initiative_receipts = connection
            .sql_query(
                "SELECT review_path, review_generation, receipt_id
                 FROM coordination_review_receipt_projection
                 WHERE workspace_id = ? AND disposition = 'accepted' AND current = 1
                   AND review_path LIKE ?
                 ORDER BY review_path, review_generation, receipt_id",
                vec![
                    Value::Text(action.workspace_id.to_string()),
                    Value::Text(format!("{}/%", action.target_path)),
                ],
            )
            .await?;
        while let Some(row) = initiative_receipts.next().await? {
            let path_text = row.get::<String>(0)?;
            let path = HierarchyPath::parse(&path_text)?;
            if path.kind() == EntityKind::Initiative {
                prerequisites.push(
                    ReviewPrerequisite::new(
                        path.to_string(),
                        from_i64(row.get::<i64>(1)?)?,
                        row.get::<String>(2)?,
                    )
                    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?,
                );
            }
        }
    } else {
        for dependency in &action.dependencies {
            let mut rows = connection
                .sql_query(
                    "SELECT receipt_id, review_generation
                 FROM coordination_review_receipt_projection
                 WHERE workspace_id = ? AND review_path = ?
                   AND disposition = 'accepted' AND current = 1
                 ORDER BY review_generation DESC, receipt_id LIMIT 2",
                    vec![
                        Value::Text(action.workspace_id.to_string()),
                        Value::Text(dependency.to_string()),
                    ],
                )
                .await?;
            let row = rows
                .next()
                .await?
                .ok_or_else(|| LifecycleError::NoEligibleAction(action.target_path.clone()))?;
            let receipt_id = row.get::<String>(0)?;
            let generation = from_i64(row.get::<i64>(1)?)?;
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(format!(
                    "review dependency '{dependency}' has multiple current accepted receipts"
                )));
            }
            prerequisites.push(
                ReviewPrerequisite::new(dependency.to_string(), generation, receipt_id)
                    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?,
            );
        }
    }
    ActionPrerequisitesFact::new(
        action.target_path.to_string(),
        action.generation,
        action.action_id.clone(),
        prerequisites,
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))
}

async fn stored_action_prerequisites(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<Vec<ReviewPrerequisite>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT prerequisites_json
             FROM coordination_action_prerequisite_set_projection
             WHERE workspace_id = ? AND action_path = ?
               AND action_generation = ? AND action_id = ? LIMIT 2",
            vec![
                Value::Text(action.workspace_id.to_string()),
                Value::Text(action.target_path.to_string()),
                Value::Integer(to_i64(action.generation)?),
                Value::Text(action.action_id.clone()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("boundary review has no frozen prerequisite set".into())
    })?;
    let prerequisites = serde_json::from_str::<Vec<ReviewPrerequisite>>(&row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "boundary review has multiple frozen prerequisite sets".into(),
        ));
    }
    Ok(prerequisites)
}

async fn freeze_accepted_review_decision(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<ReviewDecisionFact, LifecycleError> {
    let prerequisites = stored_action_prerequisites(connection, action).await?;
    let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("accepted boundary review has no assignment".into())
    })?;
    let context = read_frozen_context(connection, assignment_id).await?;
    let git_evidence_digest = repository_basis_digest(&context.repository_basis)?;
    let basis = BoundaryReviewBasis::freeze(
        action.target_path.to_string(),
        action.generation,
        prerequisites,
        git_evidence_digest.as_str(),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let receipt_id = sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:boundary-review-receipt:v1",
        workspace_id,
        &action.action_id,
        &basis.basis_digest,
        &context.context_digest,
    ))?);
    ReviewDecisionFact::new(
        action.action_id.clone(),
        basis,
        ReviewDisposition::Accepted,
        receipt_id,
        context.context_digest.as_str(),
        Vec::new(),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))
}

async fn invalidate_reconciled_review_receipts(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    invalidated_action_ids: &[String],
    event_id: &EventId,
) -> Result<(), LifecycleError> {
    let mut changed = Vec::<ActionRecord>::new();
    for action_id in invalidated_action_ids {
        let action = read_action(connection, action_id).await?;
        if !is_boundary_review(&action) {
            continue;
        }
        let mut rows = connection
            .sql_query(
                "SELECT 1 FROM coordination_review_receipt_projection
                 WHERE workspace_id = ? AND action_id = ?
                   AND disposition = 'accepted' AND current = 1 LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(action.action_id.clone()),
                ],
            )
            .await?;
        if rows.next().await?.is_some() {
            changed.push(action);
        }
    }
    changed.sort_by(|left, right| left.target_path.cmp(&right.target_path));
    let changed_paths = changed
        .iter()
        .map(|action| (action.action_id.clone(), action.target_path.clone()))
        .collect::<Vec<_>>();
    changed.retain(|candidate| {
        !changed_paths.iter().any(|(action_id, path)| {
            action_id != &candidate.action_id && path.is_descendant_of(&candidate.target_path)
        })
    });
    for (index, action) in changed.into_iter().enumerate() {
        let invalidated_receipt_ids = review_graph_storage::derive_invalidation_receipts(
            connection,
            workspace_id,
            &action.target_path.to_string(),
            action.generation,
        )
        .await?;
        let reason_digest = sha256::digest_hex(&serde_json::to_vec(&(
            "pisct:coordination:planning-reconciliation-review-invalidation:v1",
            event_id,
            &action.action_id,
            &invalidated_receipt_ids,
        ))?);
        let invalidation_id = sha256::digest_hex(&serde_json::to_vec(&(
            "pisct:coordination:review-invalidation-identity:v1",
            event_id,
            index,
        ))?);
        let fact = ReviewInvalidationFact::new(
            invalidation_id,
            action.target_path.to_string(),
            action.generation,
            action.action_id,
            invalidated_receipt_ids,
            reason_digest,
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        let mutation = ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("role-reconciliation-{event_id}-{index}"),
            ReviewGraphFact::ReviewInvalidated(fact),
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        review_graph_storage::persist_in_transaction(connection, &mutation).await?;
    }
    Ok(())
}

async fn read_actions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<Vec<ActionRecord>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND invalidated_sequence IS NULL
               AND (target_path = ? OR target_path LIKE ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(scope.to_string()),
                Value::Text(format!("{scope}/%")),
            ],
        )
        .await?;
    let mut actions = Vec::new();
    while let Some(row) = rows.next().await? {
        actions.push(read_action(connection, &row.get::<String>(0)?).await?);
    }
    Ok(actions)
}

async fn read_actions_bounded(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<Vec<ActionRecord>, LifecycleError> {
    let workspace = Value::Text(workspace_id.to_string());
    let exact_scope = Value::Text(scope.to_string());
    let descendant_scope = Value::Text(format!("{scope}/%"));
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND invalidated_sequence IS NULL
               AND (target_path = ? OR target_path LIKE ?)
             ORDER BY precedence, target_path COLLATE BINARY, generation,
                      action_kind, action_id
             LIMIT ?",
            vec![
                workspace.clone(),
                exact_scope.clone(),
                descendant_scope.clone(),
                Value::Integer(OBSERVABILITY_ACTION_PROBE_LIMIT),
            ],
        )
        .await?;
    let mut action_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        action_ids.push(row.get::<String>(0)?);
    }
    if action_ids.len() > OBSERVABILITY_ACTION_LIMIT {
        return Err(LifecycleError::ObservabilityBound(format!(
            "scope exceeds the {OBSERVABILITY_ACTION_LIMIT}-action observability bound"
        )));
    }

    let mut dependency_rows = connection
        .sql_query(
            "SELECT dependency.action_id, dependency.dependency_path
             FROM coordination_action_dependencies dependency
             JOIN coordination_action_projection action
               ON action.action_id = dependency.action_id
             WHERE action.workspace_id = ? AND action.invalidated_sequence IS NULL
               AND (action.target_path = ? OR action.target_path LIKE ?)
             ORDER BY dependency.action_id, dependency.dependency_path
             LIMIT ?",
            vec![
                workspace,
                exact_scope,
                descendant_scope,
                Value::Integer(OBSERVABILITY_DEPENDENCY_PROBE_LIMIT),
            ],
        )
        .await?;
    let mut dependencies = BTreeMap::<String, Vec<HierarchyPath>>::new();
    let mut dependency_count = 0_usize;
    while let Some(row) = dependency_rows.next().await? {
        dependency_count = dependency_count.saturating_add(1);
        dependencies
            .entry(row.get::<String>(0)?)
            .or_default()
            .push(HierarchyPath::parse(&row.get::<String>(1)?)?);
    }
    if dependency_count > OBSERVABILITY_DEPENDENCY_LIMIT {
        return Err(LifecycleError::ObservabilityBound(format!(
            "scope exceeds the {OBSERVABILITY_DEPENDENCY_LIMIT}-dependency observability bound"
        )));
    }

    let mut actions = Vec::with_capacity(action_ids.len());
    for action_id in action_ids {
        let mut action = read_action_projection(connection, &action_id).await?;
        action.dependencies = dependencies.remove(&action_id).unwrap_or_default();
        actions.push(action);
    }
    Ok(actions)
}

async fn current_action(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND invalidated_sequence IS NULL
               AND state IN ('checked_out', 'blocked', 'completed')
             ORDER BY generation DESC,
               CASE state WHEN 'checked_out' THEN 1 WHEN 'blocked' THEN 2 ELSE 3 END,
               precedence
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        require_entity_exists(connection, workspace_id, path).await?;
        return Err(LifecycleError::NoCurrentAssignment(path.clone()));
    };
    read_action(connection, &row.get::<String>(0)?).await
}

async fn current_actions_for_path(
    connection: &Connection,
    path: &HierarchyPath,
) -> Result<Vec<ActionRecord>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT DISTINCT workspace_id FROM coordination_action_projection
             WHERE target_path = ? AND invalidated_sequence IS NULL
               AND state IN ('checked_out', 'blocked', 'completed')
             ORDER BY workspace_id",
            vec![Value::Text(path.to_string())],
        )
        .await?;
    let mut actions = Vec::new();
    while let Some(row) = rows.next().await? {
        let workspace_id = WorkspaceId::parse(row.get::<String>(0)?)?;
        actions.push(current_action(connection, &workspace_id, path).await?);
    }
    Ok(actions)
}

async fn action_for_request(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    generation: u64,
    context_digest: &ContextDigest,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action.action_id
             FROM coordination_action_projection action
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = action.assignment_id
             WHERE action.workspace_id = ? AND action.target_path = ?
               AND context.context_digest = ?
               AND action.invalidated_sequence IS NULL
               AND action.state IN ('checked_out', 'blocked', 'completed')
             ORDER BY action.precedence, action.action_id
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
                Value::Text(context_digest.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        let current = match current_action(connection, workspace_id, path).await {
            Ok(current) => current,
            Err(LifecycleError::UnknownScope(_)) => {
                return Err(LifecycleError::StaleContext);
            }
            Err(error) => return Err(error),
        };
        if generation != current.generation {
            return Err(LifecycleError::StaleGeneration {
                expected: current.generation,
                observed: generation,
            });
        }
        return Err(LifecycleError::StaleContext);
    };
    let action = read_action(connection, &row.get::<String>(0)?).await?;
    validate_assignment_identity(connection, &action, generation, context_digest).await?;
    Ok(action)
}

async fn action_for_request_unscoped(
    connection: &Connection,
    path: &HierarchyPath,
    generation: u64,
    context_digest: &ContextDigest,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action.action_id
             FROM coordination_action_projection action
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = action.assignment_id
             WHERE action.target_path = ? AND action.generation = ?
               AND context.context_digest = ?
               AND action.invalidated_sequence IS NULL
               AND action.state IN ('checked_out', 'blocked', 'completed')
             ORDER BY action.workspace_id, action.precedence, action.action_id
             LIMIT 2",
            vec![
                Value::Text(path.to_string()),
                Value::Integer(to_i64(generation)?),
                Value::Text(context_digest.as_str().to_owned()),
            ],
        )
        .await?;
    let action_id = rows
        .next()
        .await?
        .map(|row| row.get::<String>(0))
        .transpose()?
        .ok_or(LifecycleError::StaleContext)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::AmbiguousAssignment(path.clone()));
    }
    read_action(connection, &action_id).await
}

async fn action_for_recovery(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    generation: u64,
    context_digest: &ContextDigest,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action.action_id
             FROM coordination_action_projection action
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = action.assignment_id
             WHERE action.workspace_id = ? AND action.target_path = ?
               AND action.generation = ? AND context.context_digest = ?
               AND action.invalidated_sequence IS NULL
               AND action.state IN ('checked_out', 'blocked', 'completed', 'accepted')
             ORDER BY action.precedence, action.action_id
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
                Value::Integer(to_i64(generation)?),
                Value::Text(context_digest.as_str().to_owned()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or(LifecycleError::StaleContext)?;
    read_action(connection, &row.get::<String>(0)?).await
}

async fn latest_action(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND invalidated_sequence IS NULL
             ORDER BY generation DESC, precedence, action_id LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::UnknownScope(path.clone()))?;
    read_action(connection, &row.get::<String>(0)?).await
}

async fn active_action_by_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action_id: &str,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_action_projection
             WHERE workspace_id = ? AND action_id = ?
               AND invalidated_sequence IS NULL LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(action_id.to_owned()),
            ],
        )
        .await?;
    if rows.next().await?.is_none() {
        return Err(LifecycleError::Corrupt(
            "returned retry does not target an active assignment".into(),
        ));
    }
    read_action(connection, action_id).await
}

async fn recursively_dependent_actions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<Vec<ActionRecord>, LifecycleError> {
    let actions = read_actions(connection, workspace_id, &project_of(path)).await?;
    let mut affected_paths = BTreeSet::from([path.clone()]);
    loop {
        let mut added = false;
        for action in &actions {
            if action
                .dependencies
                .iter()
                .any(|dependency| affected_paths.contains(dependency))
            {
                added |= affected_paths.insert(action.target_path.clone());
            }
        }
        if !added {
            break;
        }
    }
    let mut affected = actions
        .into_iter()
        .filter(|action| {
            affected_paths.contains(&action.target_path)
                && !matches!(
                    action.stage,
                    LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
                )
        })
        .collect::<Vec<_>>();
    affected.sort_by(action_order);
    Ok(affected)
}

async fn replacement_actions_for_correction(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    affected: Vec<ActionRecord>,
) -> Result<Vec<ActionRecord>, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    let mut contracts = BTreeSet::new();
    let mut replacement_generations = BTreeMap::<(HierarchyPath, &'static str), u64>::new();
    let mut replacements = Vec::new();
    for action in affected {
        if workflow.is_task_completion_action_stage(action.stage.into()) {
            continue;
        }
        let contract = (
            action.target_path.to_string(),
            action.action.as_str(),
            action.stage.as_str(),
        );
        if !contracts.insert(contract) {
            continue;
        }
        let generation_key = (action.target_path.clone(), action.action.as_str());
        let generation = if let Some(previous) = replacement_generations.get(&generation_key) {
            previous
                .checked_add(1)
                .ok_or_else(|| LifecycleError::Corrupt("action generation overflow".into()))?
        } else {
            next_action_generation(connection, workspace_id, &action.target_path, action.action)
                .await?
        };
        replacement_generations.insert(generation_key, generation);
        replacements.push(reseed_action(action, generation));
    }
    replacements.sort_by(action_order);
    if !replacements.iter().any(|action| {
        action.target_path.kind() == EntityKind::Task
            && workflow.is_engine_stage(action.stage.into(), EnginePrimitive::TaskImplementation)
            && action.action == StoredActionKind::Implement
    }) {
        return Err(LifecycleError::Corrupt(
            "task correction produced no replacement implementation".into(),
        ));
    }
    Ok(replacements)
}

async fn completed_implementation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<Option<ActionRecord>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = 'implement'
               AND state = 'completed' AND invalidated_sequence IS NULL
             ORDER BY generation DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    read_action(connection, &row.get::<String>(0)?)
        .await
        .map(Some)
}

async fn current_task_review_for_implementation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    implementation: &ActionRecord,
) -> Result<Option<ActionRecord>, LifecycleError> {
    let task_review_stage =
        production_stage_for_activation(Activation::TaskImplementationCompleted)?;
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND generation = ?
               AND action_kind = 'review' AND lifecycle_stage = ?
               AND invalidated_sequence IS NULL
             ORDER BY action_id LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(implementation.target_path.to_string()),
                Value::Integer(to_i64(implementation.generation)?),
                Value::Text(task_review_stage.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let review = read_action(connection, &row.get::<String>(0)?).await?;
    if rows.next().await?.is_some()
        || review.role != CoordinationRole::Reviewer
        || review.action != StoredActionKind::Review
        || review.stage != task_review_stage
        || review.state != StoredAssignmentState::Pending
        || review.assignment_id.is_some()
        || review.planning_snapshot_id != implementation.planning_snapshot_id
        || review.planning_snapshot_digest != implementation.planning_snapshot_digest
    {
        return Err(LifecycleError::Corrupt(
            "current task review does not match its completed implementation".into(),
        ));
    }
    Ok(Some(review))
}

async fn task_review_implementation_is_complete(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
) -> Result<bool, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    if !workflow.is_task_completion_action_stage(action.stage.into()) {
        return Ok(true);
    }
    Ok(
        completed_implementation(connection, workspace_id, &action.target_path)
            .await?
            .is_some_and(|implementation| implementation.generation == action.generation),
    )
}

pub(super) async fn read_action(
    connection: &Connection,
    action_id: &str,
) -> Result<ActionRecord, LifecycleError> {
    let mut action = read_action_projection(connection, action_id).await?;
    let mut dependency_rows = connection
        .sql_query(
            "SELECT dependency_path FROM coordination_action_dependencies
             WHERE action_id = ? ORDER BY dependency_path",
            vec![Value::Text(action_id.to_owned())],
        )
        .await?;
    while let Some(dependency) = dependency_rows.next().await? {
        action
            .dependencies
            .push(HierarchyPath::parse(&dependency.get::<String>(0)?)?);
    }
    Ok(action)
}

async fn read_action_projection(
    connection: &Connection,
    action_id: &str,
) -> Result<ActionRecord, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, project_path, target_path, generation, role, action_kind,
                    lifecycle_stage, state, precedence, assignment_id, planning_snapshot_id,
                    planning_snapshot_digest
             FROM coordination_action_projection WHERE action_id = ? LIMIT 1",
            vec![Value::Text(action_id.to_owned())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("action disappeared".into()))?;
    Ok(ActionRecord {
        action_id: action_id.to_owned(),
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
        project_path: HierarchyPath::parse(&row.get::<String>(1)?)?,
        target_path: HierarchyPath::parse(&row.get::<String>(2)?)?,
        generation: from_i64(row.get::<i64>(3)?)?,
        role: parse_role(&row.get::<String>(4)?)?,
        action: parse_action(&row.get::<String>(5)?)?,
        stage: parse_stage(&row.get::<String>(6)?)?,
        state: parse_state(&row.get::<String>(7)?)?,
        precedence: u32::try_from(row.get::<i64>(8)?)
            .map_err(|_| LifecycleError::Corrupt("invalid precedence".into()))?,
        assignment_id: row
            .get::<Option<String>>(9)?
            .map(AssignmentId::parse)
            .transpose()?,
        planning_snapshot_id: row
            .get::<Option<String>>(10)?
            .map(PlanningSnapshotId::parse)
            .transpose()?,
        planning_snapshot_digest: row
            .get::<Option<String>>(11)?
            .map(ContentDigest::parse)
            .transpose()?,
        dependencies: Vec::new(),
    })
}

fn action_order(left: &ActionRecord, right: &ActionRecord) -> std::cmp::Ordering {
    left.precedence
        .cmp(&right.precedence)
        .then_with(|| left.target_path.cmp(&right.target_path))
        .then_with(|| left.generation.cmp(&right.generation))
        .then_with(|| left.action_id.cmp(&right.action_id))
}

fn action_is_current_for_project_stage(
    project_stage: LifecycleStage,
    action_stage: LifecycleStage,
) -> bool {
    active_workflow().is_ok_and(|workflow| {
        action_is_current_for_project_stage_in(workflow, project_stage.into(), action_stage.into())
    })
}

fn action_is_current_for_project_stage_in(
    workflow: &WorkflowDefinition,
    project_stage: WorkflowStage,
    action_stage: WorkflowStage,
) -> bool {
    workflow.action_is_current(project_stage, action_stage)
}

async fn validate_assignment_identity(
    connection: &Connection,
    action: &ActionRecord,
    generation: u64,
    context_digest: &ContextDigest,
) -> Result<(), LifecycleError> {
    if generation != action.generation {
        return Err(LifecycleError::StaleGeneration {
            expected: action.generation,
            observed: generation,
        });
    }
    let assignment = action
        .assignment_id
        .as_ref()
        .ok_or_else(|| LifecycleError::Corrupt("current action has no assignment".into()))?;
    let context = read_frozen_context(connection, assignment).await?;
    if &context.context_digest != context_digest {
        return Err(LifecycleError::StaleContext);
    }
    Ok(())
}

async fn require_action_mutation_allowed(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<(), LifecycleError> {
    let stage = project_stage(connection, &action.workspace_id, &action.project_path)
        .await?
        .ok_or_else(|| LifecycleError::NotStarted(action.project_path.clone()))?;
    if action.stage != LifecycleStage::PlanningReview
        && stage == LifecycleStage::PlanningReview
        && planning_projection_state(connection, &action.workspace_id, &action.project_path)
            .await?
            .candidate
            .is_some()
    {
        return Err(LifecycleError::PlanningCandidateActive(
            action.project_path.clone(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AssignmentTransitionDecision {
    Block,
    ReturnCheckedOut,
    ReturnBlocked,
    Complete,
    Accept,
}

impl AssignmentTransitionDecision {
    const fn select(from: StoredAssignmentState, outcome: SubmissionOutcome) -> Option<Self> {
        match outcome {
            SubmissionOutcome::Blocked => match from {
                StoredAssignmentState::CheckedOut => Some(Self::Block),
                StoredAssignmentState::Pending
                | StoredAssignmentState::Blocked
                | StoredAssignmentState::Completed
                | StoredAssignmentState::Accepted
                | StoredAssignmentState::Returned => None,
            },
            SubmissionOutcome::Returned => match from {
                StoredAssignmentState::CheckedOut => Some(Self::ReturnCheckedOut),
                StoredAssignmentState::Blocked => Some(Self::ReturnBlocked),
                StoredAssignmentState::Pending
                | StoredAssignmentState::Completed
                | StoredAssignmentState::Accepted
                | StoredAssignmentState::Returned => None,
            },
            SubmissionOutcome::Completed => match from {
                StoredAssignmentState::CheckedOut => Some(Self::Complete),
                StoredAssignmentState::Pending
                | StoredAssignmentState::Blocked
                | StoredAssignmentState::Completed
                | StoredAssignmentState::Accepted
                | StoredAssignmentState::Returned => None,
            },
            SubmissionOutcome::Accepted => match from {
                StoredAssignmentState::Completed => Some(Self::Accept),
                StoredAssignmentState::Pending
                | StoredAssignmentState::CheckedOut
                | StoredAssignmentState::Blocked
                | StoredAssignmentState::Accepted
                | StoredAssignmentState::Returned => None,
            },
        }
    }

    const fn target(self) -> StoredAssignmentState {
        match self {
            Self::Block => StoredAssignmentState::Blocked,
            Self::ReturnCheckedOut | Self::ReturnBlocked => StoredAssignmentState::Returned,
            Self::Complete => StoredAssignmentState::Completed,
            Self::Accept => StoredAssignmentState::Accepted,
        }
    }
}

fn transition_state(
    from: StoredAssignmentState,
    outcome: SubmissionOutcome,
) -> Option<StoredAssignmentState> {
    AssignmentTransitionDecision::select(from, outcome).map(AssignmentTransitionDecision::target)
}

async fn lifecycle_advance_after(
    connection: &Connection,
    action: &ActionRecord,
    derived_actions: &[ActionRecord],
    basis_digest: &ContextDigest,
) -> Result<Option<LifecycleAdvance>, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    let observed = project_stage(connection, &action.workspace_id, &action.project_path)
        .await?
        .ok_or_else(|| LifecycleError::NotStarted(action.project_path.clone()))?;
    if !action_is_current_for_project_stage(observed, action.stage) {
        return Err(LifecycleError::InvalidLifecycleTransition {
            from: observed,
            to: action.stage,
        });
    }
    let observed_definition = workflow
        .stage(observed)
        .ok_or_else(|| LifecycleError::Corrupt("observed stage is not registered".into()))?;
    let action_definition = workflow
        .stage(action.stage)
        .ok_or_else(|| LifecycleError::Corrupt("action stage is not registered".into()))?;
    if action_definition.review_kind == ReviewKind::Boundary
        && action_definition
            .action
            .is_some_and(|definition| definition.target_selector == TargetSelector::Project)
        && action.action == StoredActionKind::Review
        && action.target_path.kind() == EntityKind::Project
        && action.state == StoredAssignmentState::Accepted
    {
        let to = workflow_destination(
            Some(observed),
            TransitionTrigger::StageAccepted,
            WorkflowTransitionPredicate::ProjectBoundaryAccepted,
        )?
        .ok_or_else(|| {
            LifecycleError::Corrupt("accepted project boundary transition cannot stay".into())
        })?;
        return Ok(Some(LifecycleAdvance {
            decision_id: super::domain::LifecycleDecisionId::generate().to_string(),
            from: observed,
            to,
            basis_digest: basis_digest.clone(),
        }));
    }
    let triggered = match observed_definition.engine_primitive {
        EnginePrimitive::PlanningAuthoring => false,
        EnginePrimitive::PlanningReview | EnginePrimitive::TaskImplementation => {
            action.state == StoredAssignmentState::Accepted
        }
        EnginePrimitive::PlanningGeneration
        | EnginePrimitive::Publication
        | EnginePrimitive::Finalization => action.state == StoredAssignmentState::Accepted,
        EnginePrimitive::Symbolic
        | EnginePrimitive::BoundaryReview
        | EnginePrimitive::SprawlReview
        | EnginePrimitive::Cleanup
        | EnginePrimitive::Terminal => false,
    };
    if !triggered {
        return Ok(None);
    }

    let mut projected =
        read_actions(connection, &action.workspace_id, &action.project_path).await?;
    replace_projected_action(&mut projected, action);
    for derived in derived_actions {
        replace_projected_action(&mut projected, derived);
    }
    let current_actions = projected
        .iter()
        .filter(|candidate| action_is_current_for_project_stage(observed, candidate.stage))
        .collect::<Vec<_>>();
    let ready = !current_actions.is_empty()
        && current_actions
            .iter()
            .all(|candidate| candidate.state == StoredAssignmentState::Accepted);
    if !ready {
        return Ok(None);
    }
    let (trigger, predicate) =
        if observed_definition.engine_primitive == EnginePrimitive::PlanningReview {
            (
                TransitionTrigger::StageAccepted,
                if execution_actions_are_accepted(workflow, &projected) {
                    WorkflowTransitionPredicate::PreservedExecutionAccepted
                } else {
                    WorkflowTransitionPredicate::PreservedExecutionNotAccepted
                },
            )
        } else {
            match observed_definition.engine_primitive {
                EnginePrimitive::PlanningAuthoring => (
                    TransitionTrigger::AuthoringCompleted,
                    WorkflowTransitionPredicate::CandidatePublished,
                ),
                EnginePrimitive::TaskImplementation
                | EnginePrimitive::PlanningGeneration
                | EnginePrimitive::Publication
                | EnginePrimitive::Finalization => (
                    TransitionTrigger::StageAccepted,
                    WorkflowTransitionPredicate::AllActiveActionsAccepted,
                ),
                EnginePrimitive::Symbolic
                | EnginePrimitive::PlanningReview
                | EnginePrimitive::BoundaryReview
                | EnginePrimitive::SprawlReview
                | EnginePrimitive::Cleanup
                | EnginePrimitive::Terminal => return Ok(None),
            }
        };
    let Some(next) = workflow_destination(Some(observed), trigger, predicate)? else {
        return Ok(None);
    };
    Ok(Some(LifecycleAdvance {
        decision_id: super::domain::LifecycleDecisionId::generate().to_string(),
        from: observed,
        to: next,
        basis_digest: basis_digest.clone(),
    }))
}

fn execution_actions_are_accepted(workflow: &WorkflowDefinition, actions: &[ActionRecord]) -> bool {
    let execution = actions
        .iter()
        .filter(|action| workflow.is_task_execution_stage(action.stage.into()))
        .collect::<Vec<_>>();
    !execution.is_empty()
        && execution
            .iter()
            .all(|action| action.state == StoredAssignmentState::Accepted)
}

fn replace_projected_action(actions: &mut Vec<ActionRecord>, replacement: &ActionRecord) {
    if let Some(existing) = actions
        .iter_mut()
        .find(|candidate| candidate.action_id == replacement.action_id)
    {
        *existing = replacement.clone();
    } else {
        actions.push(replacement.clone());
    }
}

pub(in crate::coordination::lifecycle) fn workflow_destination(
    source: Option<LifecycleStage>,
    trigger: TransitionTrigger,
    predicate: WorkflowTransitionPredicate,
) -> Result<Option<LifecycleStage>, LifecycleError> {
    let workflow = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?;
    match workflow_destination_in(workflow, source.map(Into::into), trigger, predicate)? {
        None => Ok(None),
        Some(destination) => destination.lifecycle_stage().map(Some).ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "active transition destination '{}' is not a production lifecycle stage",
                destination.as_str()
            ))
        }),
    }
}

fn workflow_destination_in(
    workflow: &WorkflowDefinition,
    source: Option<WorkflowStage>,
    trigger: TransitionTrigger,
    predicate: WorkflowTransitionPredicate,
) -> Result<Option<WorkflowStage>, LifecycleError> {
    let source = source.map_or(WorkflowTransitionSource::Unstarted, |stage| {
        WorkflowTransitionSource::Stage(stage)
    });
    match workflow.transition_destination(source, trigger, predicate) {
        Some(WorkflowTransitionDestination::Stay) => Ok(None),
        Some(WorkflowTransitionDestination::Stage(destination)) => Ok(Some(destination)),
        None => Err(LifecycleError::Corrupt(format!(
            "active workflow has no {trigger:?} transition for the observed source"
        ))),
    }
}

fn required_workflow_advance(
    from: LifecycleStage,
    trigger: TransitionTrigger,
    predicate: WorkflowTransitionPredicate,
    basis_digest: ContextDigest,
) -> Result<LifecycleAdvance, LifecycleError> {
    let to = workflow_destination(Some(from), trigger, predicate)?.ok_or_else(|| {
        LifecycleError::Corrupt(format!(
            "{trigger:?} unexpectedly selected a stay transition"
        ))
    })?;
    Ok(LifecycleAdvance {
        decision_id: super::domain::LifecycleDecisionId::generate().to_string(),
        from,
        to,
        basis_digest,
    })
}

fn planning_review_resume_advance(
    interrupted_stage: LifecycleStage,
    trigger: TransitionTrigger,
    basis_digest: ContextDigest,
) -> Result<LifecycleAdvance, LifecycleError> {
    required_workflow_advance(
        production_stage_for_primitive(EnginePrimitive::PlanningReview)?,
        trigger,
        WorkflowTransitionPredicate::InterruptedStage(interrupted_stage.into()),
        basis_digest,
    )
}

fn planning_review_acceptance_advance(
    next_stage: LifecycleStage,
    basis_digest: ContextDigest,
) -> Result<LifecycleAdvance, LifecycleError> {
    let planning_stage = production_stage_for_primitive(EnginePrimitive::PlanningReview)?;
    let candidate_stage = active_workflow()
        .map_err(|error| LifecycleError::Corrupt(format!("invalid active workflow: {error}")))?
        .planning_acceptance_stage()
        .and_then(WorkflowStage::lifecycle_stage)
        .ok_or_else(|| {
            LifecycleError::Corrupt(
                "active workflow has no production planning-acceptance destination".into(),
            )
        })?;
    let (trigger, predicate) = if next_stage == candidate_stage {
        (
            TransitionTrigger::PlanningReviewAccepted,
            WorkflowTransitionPredicate::CandidateAccepted,
        )
    } else {
        (
            TransitionTrigger::StageAccepted,
            WorkflowTransitionPredicate::PreservedExecutionAccepted,
        )
    };
    let advance = required_workflow_advance(planning_stage, trigger, predicate, basis_digest)?;
    if advance.to != next_stage {
        return Err(LifecycleError::Corrupt(
            "planning acceptance calculation conflicts with active workflow".into(),
        ));
    }
    Ok(advance)
}

fn recovery_rewind_advance(
    observed: LifecycleStage,
    trigger: TransitionTrigger,
    basis_digest: ContextDigest,
) -> Result<Option<LifecycleAdvance>, LifecycleError> {
    let destination = workflow_destination(
        Some(observed),
        trigger,
        WorkflowTransitionPredicate::ObservedStage(observed.into()),
    )?;
    Ok(destination.map(|to| LifecycleAdvance {
        decision_id: super::domain::LifecycleDecisionId::generate().to_string(),
        from: observed,
        to,
        basis_digest,
    }))
}

fn repository_basis_digest(
    repository_basis: &RepositoryBasisView,
) -> Result<ContentDigest, LifecycleError> {
    ContentDigest::parse(sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:repository-basis:v1",
        repository_basis,
    ))?))
    .map_err(LifecycleError::Model)
}

pub(super) fn assignment_authority_context_digest(
    authority: &FrozenCoordinatorAuthority,
) -> Result<ContextDigest, LifecycleError> {
    ContextDigest::parse(sha256::digest_hex(&serde_json::to_vec(&(
        "pisct:coordination:assignment-authority:v1",
        authority,
    ))?))
    .map_err(LifecycleError::Model)
}

fn validate_frozen_workspace(authority: &FrozenWorkspaceAuthority) -> Result<(), LifecycleError> {
    if authority.provenance_key
        != WorkspaceProvenanceKey::for_repository(&authority.canonical_repository)
    {
        return Err(LifecycleError::Corrupt(
            "frozen workspace provenance does not bind its canonical repository".into(),
        ));
    }
    Ok(())
}

fn validate_stored_assignment_authority(
    context: &FrozenAssignmentContext,
    authority: &FrozenCoordinatorAuthority,
) -> Result<(), LifecycleError> {
    validate_frozen_workspace(&authority.actor)?;
    validate_frozen_workspace(&authority.target)?;
    if authority.assignment_id != context.assignment_id
        || authority.planning_snapshot_digest != context.snapshot_digest
        || authority.repository_basis_digest != repository_basis_digest(&context.repository_basis)?
        || assignment_authority_context_digest(authority)? != context.context_digest
        || authority.actor.canonical_repository.as_str() != context.repository_basis.repository_root
    {
        return Err(LifecycleError::Corrupt(
            "frozen assignment authority digest or basis is inconsistent".into(),
        ));
    }
    Ok(())
}

fn validate_static_assignment_authority(
    action: &ActionRecord,
    context: &FrozenAssignmentContext,
    authority: &FrozenCoordinatorAuthority,
) -> Result<(), LifecycleError> {
    validate_stored_assignment_authority(context, authority)?;
    if authority.assignment_path != action.target_path
        || authority.generation != action.generation
        || authority.role != action.role
        || authority.action != action.action.as_str()
        || authority.stage != action.stage
        || authority.target.workspace_id != action.workspace_id
        || authority.planning_snapshot_id.as_str()
            != action
                .planning_snapshot_id
                .as_ref()
                .ok_or_else(|| {
                    LifecycleError::Corrupt("action has no planning snapshot ID".into())
                })?
                .as_str()
        || action.planning_snapshot_digest.as_ref() != Some(&context.snapshot_digest)
    {
        return Err(LifecycleError::Corrupt(
            "frozen assignment authority does not match its action".into(),
        ));
    }
    Ok(())
}

async fn validate_live_assignment_authority(
    connection: &Connection,
    action: &ActionRecord,
    context: &FrozenAssignmentContext,
    authority: &FrozenCoordinatorAuthority,
    actor_runtime: &WorkspaceRuntime,
) -> Result<(), LifecycleError> {
    validate_static_assignment_authority(action, context, authority)?;
    let current = match current_action(connection, &action.workspace_id, &action.target_path).await
    {
        Ok(current) => current,
        Err(LifecycleError::UnknownScope(_) | LifecycleError::NoCurrentAssignment(_)) => {
            return Err(LifecycleError::AuthorizationDenied(
                "assignment is no longer current".into(),
            ));
        }
        Err(error) => return Err(error),
    };
    if current.action_id != action.action_id {
        return Err(LifecycleError::AuthorizationDenied(
            "assignment has been superseded".into(),
        ));
    }
    if authority.actor != frozen_workspace(actor_runtime) {
        return Err(LifecycleError::AuthorizationDenied(
            "caller workspace incarnation is stale".into(),
        ));
    }
    let target_runtime =
        workspace_runtime_by_id(connection, &authority.target.workspace_id).await?;
    if authority.target != frozen_workspace(&target_runtime) {
        return Err(LifecycleError::AuthorizationDenied(
            "target workspace incarnation is stale".into(),
        ));
    }
    validate_live_assignment_snapshot(connection, action, authority).await?;
    let target_project_id = active_entity_id(
        connection,
        target_runtime.workspace_id(),
        &action.project_path,
    )
    .await?;
    let authorized_scope_id = active_entity_id(
        connection,
        target_runtime.workspace_id(),
        &action.target_path,
    )
    .await?;
    if target_project_id != authority.target_project_id
        || authorized_scope_id != authority.authorized_scope_id
    {
        return Err(LifecycleError::AuthorizationDenied(
            "authorized project or scope identity is stale".into(),
        ));
    }
    Ok(())
}

async fn validate_live_assignment_snapshot(
    connection: &Connection,
    _action: &ActionRecord,
    authority: &FrozenCoordinatorAuthority,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT content_digest
             FROM coordination_planning_snapshots
             WHERE workspace_id = ? AND snapshot_id = ?
             LIMIT 2",
            vec![
                Value::Text(authority.target.workspace_id.to_string()),
                Value::Text(authority.planning_snapshot_id.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Err(LifecycleError::AuthorizationDenied(
            "assignment planning snapshot is stale".into(),
        ));
    };
    let digest = ContentDigest::parse(row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "assignment planning snapshot identity is ambiguous".into(),
        ));
    }
    if digest != authority.planning_snapshot_digest {
        return Err(LifecycleError::AuthorizationDenied(
            "assignment planning snapshot has diverged".into(),
        ));
    }
    require_snapshot_lineage(
        connection,
        &authority.target.workspace_id,
        &authority.planning_snapshot_id,
    )
    .await
}

async fn active_entity_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<EntityId, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
             ORDER BY entity_id
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::AuthorizationDenied(format!("authorized scope '{path}' is not active"))
    })?;
    let entity_id = EntityId::parse(row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(format!(
            "authorized scope '{path}' has multiple active identities"
        )));
    }
    Ok(entity_id)
}

async fn read_frozen_context(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<FrozenAssignmentContext, LifecycleError> {
    read_frozen_context_and_authority(connection, assignment_id)
        .await
        .map(|(context, _)| context)
}

async fn read_frozen_context_and_authority(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<(FrozenAssignmentContext, FrozenCoordinatorAuthority), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT context_digest, policy_blob_id, policy_digest, snapshot_digest,
                    planning_context_digest, prompt_json, repository_basis_json
             FROM coordination_role_assignment_context WHERE assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("assignment context is missing".into()))?;
    let stored: StoredRepositoryAuthority = serde_json::from_str(&row.get::<String>(6)?)?;
    let context = FrozenAssignmentContext {
        assignment_id: assignment_id.clone(),
        context_digest: ContextDigest::parse(row.get::<String>(0)?)?,
        policy_blob_id: row.get::<String>(1)?,
        policy_digest: ContentDigest::parse(row.get::<String>(2)?)?,
        snapshot_digest: ContentDigest::parse(row.get::<String>(3)?)?,
        planning_context_digest: ContextDigest::parse(row.get::<String>(4)?)?,
        prompt_json: row.get::<String>(5)?,
        repository_basis: stored.repository_basis,
    };
    validate_stored_assignment_authority(&context, &stored.authority)?;
    Ok((context, stored.authority))
}

async fn assignment_view(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<AssignmentView, LifecycleError> {
    let assignment_id = action
        .assignment_id
        .as_ref()
        .ok_or_else(|| LifecycleError::Corrupt("assignment ID is missing".into()))?;
    let context = read_frozen_context(connection, assignment_id).await?;
    let snapshot_id = action
        .planning_snapshot_id
        .as_ref()
        .ok_or_else(|| LifecycleError::Corrupt("assignment has no planning snapshot ID".into()))?;
    let sequence_candidates = super::sequence_storage::snapshot_candidate_views(
        connection,
        &action.workspace_id,
        snapshot_id,
    )
    .await?;
    Ok(AssignmentView {
        path: action.target_path.to_string(),
        generation: action.generation,
        role: action.role.into(),
        action: action.action.into(),
        stage: action.stage.into(),
        state: action.state.into(),
        context_digest: context.context_digest.as_str().to_owned(),
        planning_snapshot_digest: context.snapshot_digest.as_str().to_owned(),
        sequence_candidates,
        check_policy_blob: context.policy_blob_id,
        check_policy_digest: context.policy_digest.as_str().to_owned(),
        repository: context.repository_basis,
    })
}

async fn action_title_and_objective(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<(String, String), LifecycleError> {
    let mut title_rows = connection
        .sql_query(
            "SELECT title
             FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
             LIMIT 2",
            vec![
                Value::Text(action.workspace_id.to_string()),
                Value::Text(action.target_path.to_string()),
            ],
        )
        .await?;
    let title = title_rows
        .next()
        .await?
        .ok_or_else(|| {
            LifecycleError::Corrupt(format!(
                "action target '{}' has no active entity",
                action.target_path
            ))
        })?
        .get::<String>(0)?;
    if title_rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(format!(
            "action target '{}' is ambiguous",
            action.target_path
        )));
    }
    let snapshot_id = action
        .planning_snapshot_id
        .as_ref()
        .ok_or_else(|| LifecycleError::Corrupt("action has no planning snapshot ID".into()))?;
    require_snapshot_lineage(connection, &action.workspace_id, snapshot_id).await?;
    let mut objective_rows = connection
        .sql_query(
            "SELECT section.body
             FROM coordination_planning_snapshots snapshot
             JOIN coordination_snapshot_revisions selection
               ON selection.snapshot_id = snapshot.snapshot_id
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = snapshot.workspace_id
              AND revision.revision_id = selection.revision_id
              AND revision.entity_path = selection.entity_path
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
              AND entity.canonical_path = revision.entity_path
             JOIN coordination_revision_sections section
               ON section.revision_id = revision.revision_id
             JOIN coordination_document_sections mutable
               ON mutable.workspace_id = revision.workspace_id
              AND mutable.document_id = revision.document_id
              AND mutable.section_id = section.section_id
             WHERE snapshot.workspace_id = ? AND snapshot.snapshot_id = ?
               AND selection.entity_path = ?
               AND section.archived = 0
               AND section.section_kind IN ('objective', 'purpose')
             ORDER BY CASE section.section_kind WHEN 'objective' THEN 0 ELSE 1 END,
                      section.ordinal
             LIMIT 2",
            vec![
                Value::Text(action.workspace_id.to_string()),
                Value::Text(snapshot_id.to_string()),
                Value::Text(action.target_path.to_string()),
            ],
        )
        .await?;
    let objective = match objective_rows.next().await? {
        Some(row) => row.get::<String>(0)?,
        None => format!(
            "Perform the {} action for {}.",
            action.action.as_str(),
            action.target_path
        ),
    };
    Ok((title, objective))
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

async fn require_entity_exists(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_entity_projection
         WHERE workspace_id = ? AND canonical_path = ? AND archived = 0",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(scope.to_string()),
        ],
    )
    .await?;
    if count == 1 {
        Ok(())
    } else {
        Err(LifecycleError::UnknownScope(scope.clone()))
    }
}

async fn workspace_status_by_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<WorkspaceStatusView, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT provenance_key, canonical_repository
             FROM coordination_workspace_runtime
             WHERE workspace_id = ? LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("workspace runtime is missing".into()))?;
    let provenance_key = WorkspaceProvenanceKey::parse(row.get::<String>(0)?)?;
    let canonical_repository = CanonicalRepositoryRoot::normalize(row.get::<String>(1)?)?;
    if provenance_key != WorkspaceProvenanceKey::for_repository(&canonical_repository) {
        return Err(LifecycleError::Corrupt(
            "workspace status provenance does not bind its canonical repository".into(),
        ));
    }
    let mut project_rows = connection
        .sql_query(
            "SELECT canonical_path FROM coordination_entity_projection
             WHERE workspace_id = ? AND kind = 'project' AND archived = 0
             ORDER BY numeric_code
             LIMIT ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(OBSERVABILITY_PROJECT_PROBE_LIMIT),
            ],
        )
        .await?;
    let mut project_paths = Vec::new();
    while let Some(project) = project_rows.next().await? {
        project_paths.push(project.get::<String>(0)?);
    }
    if project_paths.len() > OBSERVABILITY_PROJECT_LIMIT {
        return Err(LifecycleError::ObservabilityBound(format!(
            "workspace exceeds the {OBSERVABILITY_PROJECT_LIMIT}-project observability bound"
        )));
    }
    Ok(WorkspaceStatusView {
        registered: true,
        workspace_key: provenance_key,
        cursor: Some(
            workspace_allocation_cursor(connection, workspace_id)
                .await?
                .get(),
        ),
        project_paths,
    })
}

async fn action_status_view(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<ActionStatusView, LifecycleError> {
    let assignment = match action.assignment_id.as_ref() {
        Some(_) => Some(assignment_view(connection, action).await?),
        None => None,
    };
    let reservation = match action.assignment_id.as_ref() {
        Some(assignment_id) => reservation_status(connection, assignment_id).await?,
        None => None,
    };
    let persisted_gate = match action.assignment_id.as_ref() {
        Some(assignment_id) => persisted_gate(connection, assignment_id).await?,
        None => None,
    };
    Ok(ActionStatusView {
        path: action.target_path.to_string(),
        generation: action.generation,
        role: action.role.into(),
        action: action.action.into(),
        stage: action.stage.into(),
        state: action.state.into(),
        selected_snapshot: action_snapshot_view(action)?,
        dependencies: action
            .dependencies
            .iter()
            .map(ToString::to_string)
            .collect(),
        assignment,
        reservation,
        persisted_gate,
    })
}

async fn reservation_status(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<Option<ReservationStatusView>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT worktree.canonical_root, worktree.active_assignment_id
             FROM coordination_git_bases basis
             JOIN coordination_git_worktrees worktree
               ON worktree.worktree_id = basis.worktree_id
              AND worktree.workspace_id = basis.workspace_id
             WHERE basis.assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        Ok(Some(ReservationStatusView {
            active: row.get::<Option<String>>(1)?.as_deref() == Some(assignment_id.as_str()),
            worktree_root: row.get::<String>(0)?,
        }))
    })
}

async fn persisted_gate(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<Option<PersistedGateView>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT bundle_digest, bundle_json, git_observation_digest, recorded_sequence
             FROM coordination_verification_runs
             WHERE assignment_id = ? ORDER BY recorded_sequence DESC LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        let bundle =
            serde_json::from_str::<super::role::VerificationBundle>(&row.get::<String>(1)?)?;
        Ok(Some(PersistedGateView {
            verification_profile: bundle.verification_profile,
            planning_snapshot_digest: bundle.planning_snapshot_digest,
            policy_digest: bundle.policy_digest,
            workflow_contract_digest: bundle.workflow_contract_digest,
            repository_basis: bundle.repository_basis,
            bundle_digest: row.get::<String>(0)?,
            required_gate: bundle.required_gate,
            git_observation_digest: row.get::<String>(2)?,
            recorded_sequence: from_i64(row.get::<i64>(3)?)?,
        }))
    })
}

fn action_snapshot_view(
    action: &ActionRecord,
) -> Result<Option<SnapshotBasisView>, LifecycleError> {
    match (
        action.planning_snapshot_id.as_ref(),
        action.planning_snapshot_digest.as_ref(),
    ) {
        (Some(id), Some(digest)) => Ok(Some(SnapshotBasisView {
            snapshot_id: id.to_string(),
            snapshot_digest: digest.as_str().to_owned(),
        })),
        (None, None) => Ok(None),
        _ => Err(LifecycleError::Corrupt(
            "action snapshot identity and digest disagree".into(),
        )),
    }
}

fn snapshot_basis_view(snapshot: &SnapshotBasis) -> SnapshotBasisView {
    SnapshotBasisView {
        snapshot_id: snapshot.id.to_string(),
        snapshot_digest: snapshot.digest.as_str().to_owned(),
    }
}

fn planning_status_view(state: &PlanningProjectionState) -> PlanningStatusView {
    PlanningStatusView {
        accepted: state.accepted.as_ref().map(snapshot_basis_view),
        candidate: state.candidate.as_ref().map(snapshot_basis_view),
        interrupted_stage: state.interrupted_stage.map(Into::into),
        session: None,
    }
}

fn lifecycle_review_status_error(error: ReviewStatusError) -> LifecycleError {
    match error {
        ReviewStatusError::Backend(error) => LifecycleError::Backend(error),
        ReviewStatusError::Corrupt(reason) => LifecycleError::Corrupt(reason),
        ReviewStatusError::InvalidInput(reason) => LifecycleError::InvalidReviewPage(reason),
        ReviewStatusError::StaleReviewCursor { expected, observed } => {
            LifecycleError::StaleReviewCursor { expected, observed }
        }
    }
}

async fn current_git_operation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    kind: &str,
) -> Result<Option<GitOperationStatusView>, LifecycleError> {
    let active = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_git_operations operation
         WHERE operation.workspace_id = ? AND operation.project_path = ?
           AND operation.operation_kind = ?
           AND operation.state IN ('prepared', 'git_committed', 'external_applied')
           AND (
               operation.operation_kind != 'publication'
               OR NOT EXISTS (
                   SELECT 1 FROM coordination_publication_attestations attestation
                   WHERE attestation.operation_id = operation.operation_id
                     AND attestation.state IN ('cancelled', 'superseded')
               )
           )",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project.to_string()),
            Value::Text(kind.to_owned()),
        ],
    )
    .await?;
    if active > 1 {
        return Err(LifecycleError::Corrupt(format!(
            "project has competing active {kind} operations"
        )));
    }
    let mut rows = connection
        .sql_query(
            "SELECT operation.operation_id, operation.state, operation.prepared_digest,
                    operation.expected_head, operation.resulting_commit,
                    operation.snapshot_digest, operation.target_json, operation.failure,
                    attestation.state
             FROM coordination_git_operations operation
             LEFT JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
             WHERE operation.workspace_id = ? AND operation.project_path = ?
               AND operation.operation_kind = ?
             ORDER BY operation.rowid DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(kind.to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let operation_kind = parse_git_operation_kind(kind)?;
    let state = parse_git_operation_state(&row.get::<String>(1)?)?;
    let target = match operation_kind {
        GitOperationKindInput::GeneratedPlans => None,
        GitOperationKindInput::Publication => row
            .get::<Option<String>>(6)?
            .map(|value| serde_json::from_str(&value))
            .transpose()?,
    };
    let attestation_state = row
        .get::<Option<String>>(8)?
        .map(|value| parse_attestation_state(&value))
        .transpose()?;
    Ok(Some(GitOperationStatusView {
        kind: operation_kind,
        state,
        recovery: recovery_state(operation_kind, state, attestation_state),
        prepared_digest: row.get::<String>(2)?,
        expected_head: row.get::<String>(3)?,
        resulting_commit: row.get::<Option<String>>(4)?,
        snapshot_digest: row.get::<String>(5)?,
        target,
        failure: row.get::<Option<String>>(7)?,
        attestation_state,
    }))
}

async fn project_stage(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
) -> Result<Option<LifecycleStage>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT to_stage FROM coordination_lifecycle_decisions
             WHERE workspace_id = ? AND project_path = ?
             ORDER BY recorded_sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        parse_stage(&row.get::<String>(0)?).map(Some)
    })
}

pub(super) fn project_of(path: &HierarchyPath) -> HierarchyPath {
    let mut project = path.clone();
    while let Some(parent) = project.parent() {
        project = parent;
    }
    project
}

async fn role_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<u64, LifecycleError> {
    scalar_u64(
        connection,
        "SELECT COALESCE(MAX(last_workspace_sequence), 0)
         FROM coordination_role_projection_metadata WHERE workspace_id = ?",
        vec![Value::Text(workspace_id.to_string())],
    )
    .await
}

async fn checkout_affordance_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<u64, LifecycleError> {
    scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_role_events
         WHERE workspace_id = ? AND command_kind <> 'checkout_receipt_recorded'",
        vec![Value::Text(workspace_id.to_string())],
    )
    .await
}

async fn workspace_allocation_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<WorkspaceAllocationCursor, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT cursor FROM coordination_workspace_cursor
             WHERE workspace_id = ? LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("workspace allocation cursor is missing".into()))?;
    WorkspaceAllocationCursor::from_sql(row.get::<i64>(0)?).map_err(LifecycleError::Model)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoricalAllocationSource {
    Core,
    Sequence,
    Materialization,
}

impl HistoricalAllocationSource {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Sequence => "sequence",
            Self::Materialization => "materialization",
        }
    }

    fn parse(value: &str) -> Result<Self, LifecycleError> {
        match value {
            "core" => Ok(Self::Core),
            "sequence" => Ok(Self::Sequence),
            "materialization" => Ok(Self::Materialization),
            _ => Err(LifecycleError::Corrupt(format!(
                "unknown historical allocation source '{value}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HistoricalAllocationAuthority {
    cursor: WorkspaceAllocationCursor,
    source: HistoricalAllocationSource,
    event_sequence: u64,
}

impl HistoricalAllocationAuthority {
    pub(super) const fn cursor(self) -> WorkspaceAllocationCursor {
        self.cursor
    }

    pub(super) const fn source(self) -> &'static str {
        self.source.as_str()
    }

    pub(super) const fn event_sequence(self) -> u64 {
        self.event_sequence
    }
}

async fn allocation_history_cursor_for_event(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &str,
    event_id: &str,
    expected: WorkspaceAllocationCursor,
) -> Result<(), LifecycleError> {
    #[cfg(test)]
    record_causal_allocation_authority_query_for_test();
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*), MAX(cursor)
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ? AND event_id = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
                Value::Text(event_id.to_owned()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("allocation history query returned no row".into())
    })?;
    let count = from_i64(row.get::<i64>(0)?)?;
    let maximum = row
        .get::<Option<i64>>(1)?
        .map(WorkspaceAllocationCursor::from_sql)
        .transpose()?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "allocation history query returned multiple aggregate rows".into(),
        ));
    }
    validate_allocation_history_cursor(event_id, count, maximum, expected)
}

fn validate_allocation_history_cursor(
    event_id: &str,
    count: u64,
    maximum: Option<WorkspaceAllocationCursor>,
    expected: WorkspaceAllocationCursor,
) -> Result<(), LifecycleError> {
    if (count == 0 && expected.get() != 0) || (count != 0 && maximum != Some(expected)) {
        return Err(LifecycleError::Corrupt(format!(
            "allocation event '{event_id}' does not reconcile with cursor {}",
            expected.get()
        )));
    }
    Ok(())
}

async fn derive_historical_allocation_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    role_event_sequence: u64,
    source: HistoricalAllocationSource,
    allocation_event_sequence: u64,
) -> Result<HistoricalAllocationAuthority, LifecycleError> {
    #[cfg(test)]
    record_causal_allocation_authority_query_for_test();
    let sequence_value = Value::Integer(to_i64(allocation_event_sequence)?);
    let workspace_value = Value::Text(workspace_id.to_string());
    let cursor = match source {
        HistoricalAllocationSource::Core => {
            let mut rows = connection
                .sql_query(
                    "SELECT event.event_id, event.incarnation, event.allocation_cursor
                     FROM coordination_events event
                     JOIN coordination_workspace_runtime runtime
                       ON runtime.workspace_id = event.workspace_id
                      AND runtime.incarnation = event.incarnation
                     WHERE event.sequence = ? AND event.workspace_id = ?
                       AND event.allocation_cursor IS NOT NULL
                     LIMIT 2",
                    vec![sequence_value, workspace_value],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "historical core allocation event authority is missing".into(),
                )
            })?;
            let event_id = row.get::<String>(0)?;
            let incarnation = row.get::<String>(1)?;
            let cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(2)?)?;
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "historical core allocation event authority is ambiguous".into(),
                ));
            }
            allocation_history_cursor_for_event(
                connection,
                workspace_id,
                &incarnation,
                &event_id,
                cursor,
            )
            .await?;
            cursor
        }
        HistoricalAllocationSource::Sequence => {
            if allocation_event_sequence > role_event_sequence {
                return Err(LifecycleError::Corrupt(
                    "historical sequence allocation occurs after its role event".into(),
                ));
            }
            let mut rows = connection
                .sql_query(
                    "SELECT event.event_id,
                            json_extract(event.fact_json, '$.workspace_cursor'),
                            runtime.incarnation
                     FROM coordination_sequence_events event
                     JOIN coordination_workspace_runtime runtime
                       ON runtime.workspace_id = event.workspace_id
                     WHERE event.sequence = ? AND event.workspace_id = ?
                       AND event.kind = 'edited'
                       AND json_array_length(event.fact_json, '$.allocated_paths') > 0
                     LIMIT 2",
                    vec![sequence_value, workspace_value],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "historical sequence allocation event authority is missing".into(),
                )
            })?;
            let event_id = row.get::<String>(0)?;
            let cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(1)?)?;
            let incarnation = row.get::<String>(2)?;
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "historical sequence allocation event authority is ambiguous".into(),
                ));
            }
            allocation_history_cursor_for_event(
                connection,
                workspace_id,
                &incarnation,
                &event_id,
                cursor,
            )
            .await?;
            cursor
        }
        HistoricalAllocationSource::Materialization => {
            if allocation_event_sequence >= role_event_sequence {
                return Err(LifecycleError::Corrupt(
                    "historical materialization allocation does not precede its role event".into(),
                ));
            }
            let mut rows = connection
                .sql_query(
                    "SELECT payload_json FROM coordination_role_events
                     WHERE sequence = ? AND workspace_id = ?
                       AND command_kind = 'cycle_materialized'
                     LIMIT 2",
                    vec![sequence_value, workspace_value],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "historical materialization allocation authority is missing".into(),
                )
            })?;
            let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(0)?)?;
            let RoleEventPayload::CycleMaterialized { materialization } = payload else {
                return Err(LifecycleError::Corrupt(
                    "historical materialization allocation authority has the wrong payload".into(),
                ));
            };
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "historical materialization allocation authority is ambiguous".into(),
                ));
            }
            WorkspaceAllocationCursor::new(materialization.workspace_cursor())?
        }
    };
    Ok(HistoricalAllocationAuthority {
        cursor,
        source,
        event_sequence: allocation_event_sequence,
    })
}

async fn current_historical_allocation_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    role_event_sequence: u64,
    pending_sequence_event: Option<(&EventId, &RoleEventPayload)>,
) -> Result<HistoricalAllocationAuthority, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT cursor, last_event_id FROM coordination_workspace_cursor
             WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("workspace allocation cursor is missing".into()))?;
    let cached_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(0)?)?;
    let last_event_id = row.get::<String>(1)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "workspace allocation cursor authority is ambiguous".into(),
        ));
    }
    if let Some((event_id, RoleEventPayload::SequenceEdited { edit })) = pending_sequence_event
        && last_event_id == event_id.to_string()
    {
        if edit.allocated_paths.is_empty() || edit.workspace_cursor != cached_cursor {
            return Err(LifecycleError::Corrupt(
                "pending sequence allocation does not match the workspace cursor".into(),
            ));
        }
        return Ok(HistoricalAllocationAuthority {
            cursor: cached_cursor,
            source: HistoricalAllocationSource::Sequence,
            event_sequence: role_event_sequence,
        });
    }

    let mut relations = connection
        .sql_query(
            "SELECT 'core', sequence FROM coordination_events WHERE event_id = ?
             UNION ALL
             SELECT 'sequence', sequence FROM coordination_sequence_events WHERE event_id = ?
             UNION ALL
             SELECT 'materialization', sequence FROM coordination_role_events
             WHERE event_id = ? AND command_kind = 'cycle_materialized'
             LIMIT 2",
            vec![
                Value::Text(last_event_id.clone()),
                Value::Text(last_event_id.clone()),
                Value::Text(last_event_id),
            ],
        )
        .await?;
    let relation = relations.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("workspace cursor has no causal allocation event".into())
    })?;
    let source = HistoricalAllocationSource::parse(&relation.get::<String>(0)?)?;
    let allocation_event_sequence = from_i64(relation.get::<i64>(1)?)?;
    if relations.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "workspace cursor has ambiguous causal allocation events".into(),
        ));
    }
    let authority = derive_historical_allocation_authority(
        connection,
        workspace_id,
        role_event_sequence,
        source,
        allocation_event_sequence,
    )
    .await?;
    if authority.cursor != cached_cursor {
        return Err(LifecycleError::Corrupt(format!(
            "workspace cursor {} differs from its causal allocation authority {}",
            cached_cursor.get(),
            authority.cursor.get()
        )));
    }
    Ok(authority)
}

#[cfg(test)]
pub(super) async fn current_historical_allocation_authority_for_test(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    role_event_sequence: u64,
) -> Result<HistoricalAllocationAuthority, LifecycleError> {
    current_historical_allocation_authority(connection, workspace_id, role_event_sequence, None)
        .await
}

async fn historical_workspace_allocation_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    role_event_id: &EventId,
) -> Result<WorkspaceAllocationCursor, LifecycleError> {
    #[cfg(test)]
    record_causal_allocation_authority_query_for_test();
    let mut rows = connection
        .sql_query(
            "SELECT sequence, historical_allocation_cursor,
                    historical_allocation_source, historical_allocation_event_sequence
             FROM coordination_role_events
             WHERE workspace_id = ? AND event_id = ?
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(role_event_id.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("role event has no historical allocation cursor authority".into())
    })?;
    let role_event_sequence = from_i64(row.get::<i64>(0)?)?;
    let cached_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(1)?)?;
    let source = HistoricalAllocationSource::parse(&row.get::<String>(2)?)?;
    let allocation_event_sequence = from_i64(row.get::<i64>(3)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "role event has duplicate historical allocation cursor authority".into(),
        ));
    }
    let authority = derive_historical_allocation_authority(
        connection,
        workspace_id,
        role_event_sequence,
        source,
        allocation_event_sequence,
    )
    .await?;
    if cached_cursor != authority.cursor {
        return Err(LifecycleError::Corrupt(format!(
            "historical allocation cursor cache {} differs from causal authority {}",
            cached_cursor.get(),
            authority.cursor.get()
        )));
    }
    Ok(authority.cursor)
}

async fn require_historical_workspace_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    role_event_id: &EventId,
    observed: u64,
) -> Result<(), LifecycleError> {
    let expected = historical_workspace_allocation_cursor(connection, workspace_id, role_event_id)
        .await?
        .get();
    require_exact_historical_workspace_cursor(observed, expected)
}

fn require_exact_historical_workspace_cursor(
    observed: u64,
    expected: u64,
) -> Result<(), LifecycleError> {
    if observed != expected {
        return Err(LifecycleError::Corrupt(format!(
            "submission receipt workspace cursor {observed} differs from historical cursor {expected}"
        )));
    }
    Ok(())
}

fn empty_context_digest() -> ContextDigest {
    ContextDigest::parse(sha256::digest_hex(b"pisct:coordination:lifecycle-empty:v1"))
        .expect("sha256 helper emits a context digest")
}

const fn role_text(role: CoordinationRole) -> &'static str {
    match role {
        CoordinationRole::Coordinator => "coordinator",
        CoordinationRole::Worker => "worker",
        CoordinationRole::Reviewer => "reviewer",
    }
}

fn parse_role(value: &str) -> Result<CoordinationRole, LifecycleError> {
    match value {
        "coordinator" => Ok(CoordinationRole::Coordinator),
        "worker" => Ok(CoordinationRole::Worker),
        "reviewer" => Ok(CoordinationRole::Reviewer),
        _ => Err(LifecycleError::Corrupt(format!("unknown role '{value}'"))),
    }
}

pub(super) const fn stage_text(stage: LifecycleStage) -> &'static str {
    stage.as_str()
}

pub(super) fn parse_stage(value: &str) -> Result<LifecycleStage, LifecycleError> {
    LifecycleStage::parse(value)
        .map_err(|_| LifecycleError::Corrupt(format!("unknown stage '{value}'")))
}

fn parse_action(value: &str) -> Result<StoredActionKind, LifecycleError> {
    match value {
        "implement" => Ok(StoredActionKind::Implement),
        "review" => Ok(StoredActionKind::Review),
        "verify" => Ok(StoredActionKind::Verify),
        "generate" => Ok(StoredActionKind::Generate),
        "publish" => Ok(StoredActionKind::Publish),
        "complete" => Ok(StoredActionKind::Complete),
        _ => Err(LifecycleError::Corrupt(format!("unknown action '{value}'"))),
    }
}

fn parse_state(value: &str) -> Result<StoredAssignmentState, LifecycleError> {
    match value {
        "pending" => Ok(StoredAssignmentState::Pending),
        "checked_out" => Ok(StoredAssignmentState::CheckedOut),
        "blocked" => Ok(StoredAssignmentState::Blocked),
        "completed" => Ok(StoredAssignmentState::Completed),
        "accepted" => Ok(StoredAssignmentState::Accepted),
        "returned" => Ok(StoredAssignmentState::Returned),
        _ => Err(LifecycleError::Corrupt(format!("unknown state '{value}'"))),
    }
}

fn parse_git_operation_kind(value: &str) -> Result<GitOperationKindInput, LifecycleError> {
    match value {
        "generated_plans" => Ok(GitOperationKindInput::GeneratedPlans),
        "publication" => Ok(GitOperationKindInput::Publication),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown Git operation kind '{value}'"
        ))),
    }
}

fn parse_git_operation_state(value: &str) -> Result<GitOperationStateInput, LifecycleError> {
    match value {
        "prepared" => Ok(GitOperationStateInput::Prepared),
        "git_committed" => Ok(GitOperationStateInput::GitCommitted),
        "external_applied" => Ok(GitOperationStateInput::ExternalApplied),
        "failed_no_mutation" => Ok(GitOperationStateInput::FailedNoMutation),
        "recorded" => Ok(GitOperationStateInput::Recorded),
        "cancelled" => Ok(GitOperationStateInput::Cancelled),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown Git operation state '{value}'"
        ))),
    }
}

fn parse_attestation_state(
    value: &str,
) -> Result<PublicationAttestationStateInput, LifecycleError> {
    match value {
        "available" => Ok(PublicationAttestationStateInput::Available),
        "consuming" => Ok(PublicationAttestationStateInput::Consuming),
        "retryable" => Ok(PublicationAttestationStateInput::Retryable),
        "consumed" => Ok(PublicationAttestationStateInput::Consumed),
        "cancelled" => Ok(PublicationAttestationStateInput::Cancelled),
        "superseded" => Ok(PublicationAttestationStateInput::Superseded),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown publication attestation state '{value}'"
        ))),
    }
}

const fn recovery_state(
    kind: GitOperationKindInput,
    state: GitOperationStateInput,
    attestation: Option<PublicationAttestationStateInput>,
) -> RecoveryStateInput {
    match state {
        GitOperationStateInput::Recorded | GitOperationStateInput::Cancelled => {
            RecoveryStateInput::Complete
        }
        GitOperationStateInput::FailedNoMutation => RecoveryStateInput::Retry,
        GitOperationStateInput::GitCommitted | GitOperationStateInput::ExternalApplied => {
            RecoveryStateInput::Resume
        }
        GitOperationStateInput::Prepared => match kind {
            GitOperationKindInput::GeneratedPlans => RecoveryStateInput::Resume,
            GitOperationKindInput::Publication => match attestation {
                None
                | Some(
                    PublicationAttestationStateInput::Cancelled
                    | PublicationAttestationStateInput::Superseded,
                ) => RecoveryStateInput::AwaitAttestation,
                Some(
                    PublicationAttestationStateInput::Available
                    | PublicationAttestationStateInput::Consuming
                    | PublicationAttestationStateInput::Retryable,
                ) => RecoveryStateInput::Resume,
                Some(PublicationAttestationStateInput::Consumed) => {
                    RecoveryStateInput::InspectExternal
                }
            },
        },
    }
}

impl From<CoordinationRole> for RoleInput {
    fn from(value: CoordinationRole) -> Self {
        match value {
            CoordinationRole::Coordinator => Self::Coordinator,
            CoordinationRole::Worker => Self::Worker,
            CoordinationRole::Reviewer => Self::Reviewer,
        }
    }
}

impl From<StoredActionKind> for ActionInput {
    fn from(value: StoredActionKind) -> Self {
        match value {
            StoredActionKind::Implement => Self::Implement,
            StoredActionKind::Review => Self::Review,
            StoredActionKind::Verify => Self::Verify,
            StoredActionKind::Generate => Self::Generate,
            StoredActionKind::Publish => Self::Publish,
            StoredActionKind::Complete => Self::Complete,
        }
    }
}

impl From<StoredAssignmentState> for AssignmentStateInput {
    fn from(value: StoredAssignmentState) -> Self {
        match value {
            StoredAssignmentState::Pending => Self::Pending,
            StoredAssignmentState::CheckedOut => Self::CheckedOut,
            StoredAssignmentState::Blocked => Self::Blocked,
            StoredAssignmentState::Completed => Self::Completed,
            StoredAssignmentState::Accepted => Self::Accepted,
            StoredAssignmentState::Returned => Self::Returned,
        }
    }
}

impl From<LifecycleStage> for LifecycleStageInput {
    fn from(value: LifecycleStage) -> Self {
        Self::from_stage(value)
    }
}

async fn scalar_u64(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<u64, LifecycleError> {
    let mut rows = connection.sql_query(sql, parameters).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("scalar query returned no row".into()))?;
    from_i64(row.get::<i64>(0)?)
}

pub(super) fn to_i64(value: u64) -> Result<i64, LifecycleError> {
    i64::try_from(value).map_err(|_| LifecycleError::Corrupt("integer overflow".into()))
}

fn from_i64(value: i64) -> Result<u64, LifecycleError> {
    u64::try_from(value).map_err(|_| LifecycleError::Corrupt("negative integer".into()))
}

#[cfg(test)]
mod declarative_workflow_tests {
    use super::*;
    use crate::coordination::workflow::{
        TransitionTrigger, WorkflowTransitionDestination, WorkflowTransitionPredicate,
        WorkflowTransitionSource, declarative_consumer_fixture, workflow_lifecycle_stage_schema,
    };

    #[test]
    fn declarative_stage_insertion_drives_consumers() {
        let workflow = declarative_consumer_fixture(true);
        let project = HierarchyPath::parse("P01").expect("project path");
        let task = HierarchyPath::parse("P01/I01/S01/C01/T01").expect("task path");
        let implementation = workflow
            .stage_named("implementation")
            .expect("implementation stage")
            .stage();
        let boundary = workflow
            .stage_named("fixture_boundary_review")
            .expect("inserted boundary stage")
            .stage();
        let planned =
            planned_action_topology(&workflow, &project, std::slice::from_ref(&task), &[])
                .expect("fixture topology");

        assert!(action_is_current_for_project_stage_in(
            &workflow, boundary, boundary,
        ));
        assert!(
            crate::coordination::dashboard_projection::dashboard_action_stage_is_current_in(
                &workflow,
                boundary.as_str(),
                boundary.as_str(),
            )
        );
        assert_eq!(
            workflow_destination_in(
                &workflow,
                Some(implementation),
                TransitionTrigger::StageAccepted,
                WorkflowTransitionPredicate::ProjectBoundaryAccepted,
            )
            .expect("fixture transition"),
            Some(boundary)
        );
        assert_eq!(
            planned
                .into_iter()
                .map(|action| (
                    action.stage.as_str(),
                    action.target_path.to_string(),
                    action
                        .dependencies
                        .into_iter()
                        .map(|path| path.to_string())
                        .collect::<Vec<_>>(),
                ))
                .collect::<Vec<_>>(),
            vec![
                ("implementation", task.to_string(), Vec::new()),
                (
                    "fixture_boundary_review",
                    "P01/I01/S01/C01".to_owned(),
                    vec![task.to_string()],
                ),
            ]
        );
        assert_eq!(
            serde_json::to_value(workflow_lifecycle_stage_schema(&workflow))
                .expect("fixture lifecycle-stage schema")["enum"],
            serde_json::json!(["implementation", "fixture_boundary_review", "complete"]),
        );
        assert!(LifecycleStage::parse("fixture_boundary_review").is_err());
    }

    #[test]
    fn declarative_stage_removal_drives_consumers() {
        let workflow = declarative_consumer_fixture(false);
        let project = HierarchyPath::parse("P01").expect("project path");
        let task = HierarchyPath::parse("P01/I01/S01/C01/T01").expect("task path");
        let implementation = workflow
            .stage_named("implementation")
            .expect("implementation stage")
            .stage();
        let complete = workflow
            .stage_named("complete")
            .expect("complete stage")
            .stage();
        let planned =
            planned_action_topology(&workflow, &project, std::slice::from_ref(&task), &[])
                .expect("fixture topology");

        assert!(workflow.stage_named("fixture_boundary_review").is_none());
        assert!(
            !crate::coordination::dashboard_projection::dashboard_action_stage_is_current_in(
                &workflow,
                implementation.as_str(),
                "fixture_boundary_review",
            )
        );
        assert_eq!(
            workflow_destination_in(
                &workflow,
                Some(implementation),
                TransitionTrigger::StageAccepted,
                WorkflowTransitionPredicate::ProjectBoundaryAccepted,
            )
            .expect("fixture transition"),
            Some(complete)
        );
        assert_eq!(
            planned
                .into_iter()
                .map(|action| action.stage.as_str())
                .collect::<Vec<_>>(),
            vec!["implementation"]
        );
        assert_eq!(
            serde_json::to_value(workflow_lifecycle_stage_schema(&workflow))
                .expect("fixture lifecycle-stage schema")["enum"],
            serde_json::json!(["implementation", "complete"]),
        );
    }

    #[test]
    fn definition_owned_non_planning_action_drives_direct_reopen_selection() {
        let workflow = declarative_consumer_fixture(true);
        let task = HierarchyPath::parse("P01/I01/S01/C01/T01").expect("task path");
        let cycle = task.parent().expect("task has a cycle");
        let boundary = workflow
            .stage_named("fixture_boundary_review")
            .expect("inserted boundary stage")
            .stage();
        let affected_paths = direct_reopen_affected_paths(&task);

        assert!(direct_reopen_action_is_affected(
            &workflow,
            &affected_paths,
            &cycle,
            boundary,
        ));
        assert!(LifecycleStage::parse(boundary.as_str()).is_err());
    }

    #[test]
    fn production_workflow_preserves_lifecycle_topology() {
        let workflow = active_workflow().expect("production workflow");
        let implementation = workflow
            .stage(LifecycleStage::Implementation)
            .expect("implementation stage")
            .stage();
        let project_review = workflow
            .stage(LifecycleStage::ProjectReview)
            .expect("project review stage")
            .stage();
        let expected = workflow.transition_destination(
            WorkflowTransitionSource::Stage(project_review),
            TransitionTrigger::StageAccepted,
            WorkflowTransitionPredicate::ProjectBoundaryAccepted,
        );

        assert_eq!(
            expected,
            Some(WorkflowTransitionDestination::Stage(
                workflow
                    .stage(LifecycleStage::GeneratedPlanningSnapshot)
                    .expect("generated planning stage")
                    .stage()
            ))
        );
        assert_eq!(
            workflow_destination_in(
                workflow,
                Some(project_review),
                TransitionTrigger::StageAccepted,
                WorkflowTransitionPredicate::ProjectBoundaryAccepted,
            )
            .expect("production transition"),
            expected.and_then(|destination| match destination {
                WorkflowTransitionDestination::Stay => None,
                WorkflowTransitionDestination::Stage(stage) => Some(stage),
            })
        );
        assert_eq!(workflow.planning_acceptance_stage(), Some(implementation),);
        assert!(
            workflow.is_task_execution_stage(
                workflow
                    .stage(LifecycleStage::TaskReview)
                    .expect("task review")
                    .stage()
            )
        );
    }
}

#[cfg(test)]
mod mutable_planning_return_tests {
    use super::*;
    use crate::coordination::{
        domain::{AuthoredCreateIntent, CreateRequestKey, Title, WorkspaceDisplayLabel},
        role_tests::{accept_initial_imported_planning, lifecycle_store},
    };

    #[tokio::test]
    async fn planning_session_return_rejects_mismatched_document_source_atomically() {
        let (store, workspace_id, project, repository) = lifecycle_store().await;
        accept_initial_imported_planning(&store, &workspace_id, &project, &repository).await;
        let repository_identity = repository
            .path()
            .join(".git")
            .canonicalize()
            .expect("canonical repository identity");
        let runtime = store
            .workspace_for_repository(&repository_identity.to_string_lossy())
            .await
            .expect("workspace lookup")
            .expect("registered workspace");
        let worktree = CanonicalRepositoryRoot::normalize(
            repository
                .path()
                .canonicalize()
                .expect("canonical worktree")
                .to_string_lossy(),
        )
        .expect("normalized worktree");
        let session = store
            .open_planning_session(
                &workspace_id,
                &project,
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect("planning session");
        let context = ContextDigest::parse(&session.context_digest).expect("session context");
        let workspace_title = Title::normalize("Planning return test").expect("workspace title");
        let display_label = WorkspaceDisplayLabel::for_repository(
            workspace_title.as_str(),
            runtime.canonical_repository(),
        )
        .expect("workspace display label");
        let mut allocated_paths = Vec::new();

        for authored_title in ["First session allocation", "Second session allocation"] {
            let title = Title::normalize(authored_title).expect("allocation title");
            let expected_cursor = WorkspaceAllocationCursor::new(
                store
                    .workspace_cursor(&workspace_id)
                    .await
                    .expect("workspace cursor"),
            )
            .expect("bounded workspace cursor");
            let authorization = store
                .resolve_planning_create_authorization(
                    runtime.provenance_key(),
                    runtime.canonical_repository(),
                    &worktree,
                    &workspace_id,
                    &session.session_id,
                    &project,
                    session.generation,
                    &context,
                    &project,
                    expected_cursor,
                )
                .await
                .expect("planning create authorization");
            let request_key = CreateRequestKey::derive(
                runtime.canonical_repository(),
                Some(&project),
                &title,
                expected_cursor,
                Some((&project, session.generation, &context)),
            )
            .expect("create request key");
            let result = store
                .create(AuthoredCreateIntent {
                    request_key,
                    parent: Some(project.clone()),
                    title,
                    expected_cursor,
                    actor_provenance: runtime.provenance_key().clone(),
                    actor_repository: runtime.canonical_repository().clone(),
                    workspace_title: workspace_title.clone(),
                    display_label: display_label.clone(),
                    authorization: Some(authorization),
                })
                .await
                .expect("planning allocation");
            allocated_paths.push(HierarchyPath::parse(&result.path).expect("allocated path"));
        }

        let connection = store.database.connect().expect("corruption connection");
        let affected = connection
            .sql_execute(
                "UPDATE coordination_document_projection
                 SET workspace_id = ?
                 WHERE workspace_id = ? AND entity_id = (
                     SELECT entity_id FROM coordination_entity_projection
                     WHERE workspace_id = ? AND canonical_path = ?
                 )",
                vec![
                    Value::Text(WorkspaceId::generate().to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(allocated_paths[1].to_string()),
                ],
            )
            .await
            .expect("mismatched document source fixture");
        assert_eq!(affected, 1);
        drop(connection);

        let before = store
            .planning_state_bytes()
            .await
            .expect("state before planning return");
        let role_events_before = role_event_count(&store).await;
        let error = store
            .return_planning_session(
                &workspace_id,
                &project,
                &session.session_id,
                session.generation,
                &context,
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect_err("mismatched document source must reject planning return");
        assert!(matches!(error, LifecycleError::Corrupt(_)));
        assert_eq!(role_event_count(&store).await, role_events_before);
        assert_eq!(
            store
                .planning_state_bytes()
                .await
                .expect("state after rejected planning return"),
            before,
            "a late archive-source mismatch must roll back earlier path mutations"
        );

        let connection = store.database.connect().expect("archive state connection");
        for path in allocated_paths {
            let mut rows = connection
                .sql_query(
                    "SELECT archived FROM coordination_entity_projection
                     WHERE workspace_id = ? AND canonical_path = ? LIMIT 1",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(path.to_string()),
                    ],
                )
                .await
                .expect("archive state query");
            assert_eq!(
                rows.next()
                    .await
                    .expect("archive state row")
                    .expect("allocated entity")
                    .get::<i64>(0)
                    .expect("archive flag"),
                0
            );
        }
    }

    async fn role_event_count(store: &CoordinationStore) -> u64 {
        let connection = store.database.connect().expect("role event connection");
        scalar_u64(
            &connection,
            "SELECT COUNT(*) FROM coordination_role_events",
            Vec::<Value>::new(),
        )
        .await
        .expect("role event count")
    }
}
