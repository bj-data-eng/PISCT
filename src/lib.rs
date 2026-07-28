#![forbid(unsafe_code)]

mod coordination;

pub use coordination::{
    ActionInput, AdminCorrectionOperation, AdminCorrectionRequest, AdminImportRequest,
    AdminPurgeRequest, AssignmentStateInput, AssignmentView, CheckDispositionInput, CheckResult,
    CheckResultClass, CommitMessageTrailer, CommitMessageValidationResult, CommitMessageViolation,
    CommitMessageViolationCode, CommitTrailerKind, CommitType, CoordinationRuntime,
    CoordinationRuntimeConfig, CoordinationRuntimeOpenError, CoordinationService,
    CoordinationServiceConfig, CoordinationServiceOpenError, CoordinatorEditRequest,
    CoordinatorGenerateRequest, CoordinatorPublishOperation, CoordinatorPublishRequest,
    CoordinatorStartRequest, CoordinatorSubmitRequest, CreateEntityInput,
    DEFAULT_DASHBOARD_ADDRESS, DashboardInfo, DashboardOpenResult, DependencyEditInput,
    DocumentEditInput, DocumentReadRequest, DocumentSearchInput, DocumentSearchMatchView,
    DocumentSearchView, DocumentSectionView, DocumentView, GenerationMode, GenerationResult,
    ImportResult, LifecycleStageInput, OpenDashboardRequest, OperationResult, PathRequest,
    ProcessInvocation, PromptCheck, PromptEnvelope, PromptRequest, PromptSection,
    PublicationTargetInput, PurgePreview, ReadFormat, RepositoryBasisView, RequiredGateOutcome,
    ReturnContract, RoleInput, SectionKindInput, StatusRequest, StatusView, SubmissionOutcome,
    ToolHelpRequest, ToolHelpView, ToolName, ToolNameParseError, ValidateCommitMessageRequest,
    VerificationBundle, VerifyRequest, default_database_path, validate_commit_message,
};
