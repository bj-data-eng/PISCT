#![forbid(unsafe_code)]

mod commit_message;
mod dashboard;
mod dashboard_launch;
mod history_import;
mod history_import_store;
mod mcp;
mod model;
#[expect(
    dead_code,
    reason = "P02 exports the role service while T06 retains staged core surfaces until cutover"
)]
mod p02;
mod read_output;
mod reference;
mod schema_upgrade;
mod sha256;
mod store;
mod workflow;

#[cfg(test)]
mod history_import_tests;

pub use commit_message::{
    CommitMessageTrailer, CommitMessageValidationResult, CommitMessageViolation,
    CommitMessageViolationCode, CommitTrailerKind, CommitType, ValidateCommitMessageRequest,
    validate_commit_message,
};
pub use dashboard::{DashboardServer, DashboardServerError};
pub use history_import::{
    ApplyRepositoryHistoryImportRequest, AuthoredRepositoryHistoryImport, HistoryCycleInput,
    HistoryGitCommitInput, HistoryInitiativeInput, HistoryProjectInput, HistorySequenceInput,
    HistorySpecRevisionInput, HistoryTaskInput, ImmutableImportAction, ImportAction,
    ImportEffectCounts, ImportIssue, ImportIssueCode, ImportOperation, ImportedTaskState,
    PreviewRepositoryHistoryImportRequest, RepositoryHistoryImportPlan,
    RepositoryHistoryImportPlanOperation, RepositoryHistoryImportPreviewResult,
    RepositoryHistoryImportResult,
};
pub use mcp::TelemetryService;
pub use model::{
    AddTaskRequest, AdoptSpecRevisionRequest, CandidateSnapshot, CheckInTaskRequest,
    CheckOutNextTaskRequest, CoordinationParticipantInput, CoordinationParticipantSnapshot,
    CoordinationRunSnapshot, CoordinationRunStatus, CoordinationRunTransition,
    CoordinationRunsRequest, CoordinationRunsResult, CreateCoordinationRunRequest,
    CreateCycleRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
    CyclePhase, CycleSnapshot, DashboardInfo, DashboardSnapshot, EntityKind, EventKind,
    EventRecord, GetWorkspacesRequest, GitCommitReplacementInput, GitCommitSnapshot,
    HandoffSnapshot, HandoffStatus, HandoffTransition, InitiativeSnapshot, IssueHandoffRequest,
    OpenDashboardRequest, ProjectSnapshot, PublishCandidateRequest, PublishSpecRevisionRequest,
    PurgeWorkspaceRequest, ReadFormat, RebaseCycleRequest, RecordGitCommitRequest, RecordResult,
    ReviewCommitsRequest, ReviewCommitsResult, RevisionOwnerKind, SequenceSnapshot,
    SetCoordinationRunStateRequest, SetEntityArchivedRequest, SetHandoffBlockedRequest,
    SetHandoffStateRequest, SetTaskStateRequest, SpecRevisionSnapshot, SupersedeGitCommitRequest,
    TaskDefinitionInput, TaskSnapshot, TaskStatus, TaskTransition, TimelineRequest, TimelineResult,
    UpdateEntityRequest, WorkItemSnapshot, WorkQueue, WorkQueueRequest, WorkspaceCursor,
    WorkspaceCursorRequest, WorkspacePurgeResult, WorkspaceSummary, WorkspacesResult,
};
pub use p02::mcp::{P02Service, P02ServiceConfig, P02ServiceOpenError};
pub use p02::role::{
    ActionInput, AdminCorrectionOperation, AdminCorrectionRequest, AdminImportRequest,
    AdminPurgeRequest, AssignmentStateInput, AssignmentView, CheckDispositionInput, CheckResult,
    CheckResultClass, CoordinatorEditRequest, CoordinatorGenerateRequest,
    CoordinatorPublishOperation, CoordinatorPublishRequest, CoordinatorStartRequest,
    CoordinatorSubmitRequest, DashboardOpenResult, DependencyEditInput, DocumentEditInput,
    DocumentReadRequest, DocumentSearchInput, DocumentSearchMatchView, DocumentSearchView,
    DocumentSectionView, DocumentView, GenerationMode, GenerationResult, ImportResult,
    LifecycleStageInput, OperationResult, PathRequest, ProcessInvocation, PromptCheck,
    PromptEnvelope, PromptRequest, PromptSection, PublicationTargetInput, PurgePreview,
    RepositoryBasisView, ReturnContract, RoleInput, SectionKindInput, StatusRequest, StatusView,
    SubmissionOutcome, VerificationBundle, VerifyRequest,
};
pub use p02::{
    DEFAULT_P02_DASHBOARD_ADDRESS, P02Runtime, P02RuntimeConfig, P02RuntimeOpenError,
    default_p02_database_path,
};
pub use read_output::{
    CompactFieldDecodeError, CompactRead, decode_compact_field, encode_compact_field,
};
pub use store::{StoreError, TelemetryStore, default_database_path};
