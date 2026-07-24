#![forbid(unsafe_code)]

mod commit_message;
mod dashboard;
mod history_import;
mod history_import_store;
mod mcp;
mod model;
mod reference;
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
    AddTaskRequest, AdoptSpecRevisionRequest, CandidateSnapshot, CheckInNextTaskRequest,
    CheckOutTaskRequest, CoordinationParticipantInput, CoordinationParticipantSnapshot,
    CoordinationRunSnapshot, CoordinationRunStatus, CoordinationRunTransition,
    CoordinationRunsRequest, CoordinationRunsResult, CreateCoordinationRunRequest,
    CreateCycleRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
    CyclePhase, CycleSnapshot, DashboardInfo, DashboardSnapshot, EntityKind, EventKind,
    EventRecord, GitCommitReplacementInput, GitCommitSnapshot, HandoffSnapshot, HandoffStatus,
    HandoffTransition, InitiativeSnapshot, IssueHandoffRequest, ListWorkspacesRequest,
    ProjectSnapshot, PublishCandidateRequest, PublishSpecRevisionRequest, RebaseCycleRequest,
    RecordGitCommitRequest, RecordResult, ReviewCommitsRequest, ReviewCommitsResult,
    RevisionOwnerKind, SequenceSnapshot, SetCoordinationRunStateRequest, SetEntityArchivedRequest,
    SetHandoffBlockedRequest, SetHandoffStateRequest, SetTaskStateRequest, SpecRevisionSnapshot,
    SupersedeGitCommitRequest, TaskDefinitionInput, TaskSnapshot, TaskStatus, TaskTransition,
    TimelineRequest, TimelineResult, UpdateEntityRequest, WorkItemSnapshot, WorkQueue,
    WorkQueueRequest, WorkspaceCursor, WorkspaceCursorRequest, WorkspaceList, WorkspaceSummary,
};
pub use store::{StoreError, TelemetryStore, default_database_path};
