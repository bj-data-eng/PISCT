mod bootstrap;
mod check_policy;
mod command_boundary;
mod commit_message;
mod dashboard;
mod document;
mod domain;
mod drift;
mod git_adapter;
mod git_journal;
mod git_operation;
mod git_publication;
mod git_span;
mod git_status;
mod git_store;
mod lifecycle;
mod mcp;
mod mcp_support;
mod path;
mod planning_store;
mod prompt;
mod read_output;
mod renderer;
mod request_workspace;
mod role;
mod runtime;
mod schema;
mod search;
mod sha256;
mod shared_runtime;
mod store;
mod verification;

pub use commit_message::validate_commit_message;
pub use mcp::{P02Service, P02ServiceConfig, P02ServiceOpenError};
pub use role::{
    ActionInput, AdminCorrectionOperation, AdminCorrectionRequest, AdminImportRequest,
    AdminPurgeRequest, AssignmentStateInput, AssignmentView, CheckDispositionInput, CheckResult,
    CheckResultClass, CommitMessageTrailer, CommitMessageValidationResult, CommitMessageViolation,
    CommitMessageViolationCode, CommitTrailerKind, CommitType, CoordinatorEditRequest,
    CoordinatorGenerateRequest, CoordinatorPublishOperation, CoordinatorPublishRequest,
    CoordinatorStartRequest, CoordinatorSubmitRequest, CreateEntityInput, DashboardInfo,
    DashboardOpenResult, DependencyEditInput, DocumentEditInput, DocumentReadRequest,
    DocumentSearchInput, DocumentSearchMatchView, DocumentSearchView, DocumentSectionView,
    DocumentView, GenerationMode, GenerationResult, ImportResult, LifecycleStageInput,
    OpenDashboardRequest, OperationResult, PathRequest, ProcessInvocation, PromptCheck,
    PromptEnvelope, PromptRequest, PromptSection, PublicationTargetInput, PurgePreview, ReadFormat,
    RepositoryBasisView, RequiredGateOutcome, ReturnContract, RoleInput, SectionKindInput,
    StatusRequest, StatusView, SubmissionOutcome, ValidateCommitMessageRequest, VerificationBundle,
    VerifyRequest,
};
pub use runtime::{
    DEFAULT_P02_DASHBOARD_ADDRESS, P02Runtime, P02RuntimeConfig, P02RuntimeOpenError,
    default_p02_database_path,
};

#[cfg(test)]
mod bootstrap_tests;
#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod git_tests;
#[cfg(test)]
mod renderer_tests;
#[cfg(test)]
mod role_tests;
#[cfg(test)]
mod tests;
