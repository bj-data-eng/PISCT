#![forbid(unsafe_code)]

mod commit_message;
mod dashboard;
mod mcp;
mod model;
mod store;
mod workflow;

pub use commit_message::{
    CommitMessageTrailer, CommitMessageValidationResult, CommitMessageViolation,
    CommitMessageViolationCode, CommitTrailerKind, CommitType, ValidateCommitMessageRequest,
    validate_commit_message,
};
pub use dashboard::{DashboardServer, DashboardServerError};
pub use mcp::TelemetryService;
pub use model::{
    AddTaskRequest, AdoptSpecRevisionRequest, CandidateDefinition, CandidateSnapshot,
    CheckInNextTaskRequest, CheckOutTaskRequest, CoordinationParticipantDefinition,
    CoordinationParticipantInput, CoordinationParticipantSnapshot, CoordinationRunDefinition,
    CoordinationRunSnapshot, CoordinationRunStatus, CoordinationRunTransition,
    CoordinationRunsRequest, CoordinationRunsResult, CreateCoordinationRunRequest,
    CreateCycleRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
    CyclePhase, CycleSnapshot, DashboardInfo, DashboardSnapshot, EntityDefinition, EntityFields,
    EntityKind, EventKind, EventPayload, EventRecord, GitCommitAttributionDefinition,
    GitCommitDefinition, GitCommitReplacementInput, GitCommitSnapshot, HandoffDefinition,
    HandoffSnapshot, HandoffStatus, HandoffTransition, InitiativeSnapshot, IssueHandoffRequest,
    ProjectDefinition, ProjectSnapshot, PublishCandidateRequest, PublishSpecRevisionRequest,
    RebaseCycleRequest, RecordGitCommitRequest, RecordResult, ReviewCommitsRequest,
    ReviewCommitsResult, RevisionOwnerKind, SequenceSnapshot, SetCoordinationRunStateRequest,
    SetEntityArchivedRequest, SetHandoffBlockedRequest, SetHandoffStateRequest,
    SetTaskStateRequest, SpecRevisionDefinition, SpecRevisionSnapshot, SupersedeGitCommitRequest,
    TaskDefinition, TaskDefinitionInput, TaskSnapshot, TaskStatus, TaskTransition, TimelineRequest,
    TimelineResult, UpdateEntityRequest, WorkItemSnapshot, WorkQueue, WorkQueueRequest,
};
pub use store::{StoreError, TelemetryStore, default_database_path};
