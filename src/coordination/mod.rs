#[cfg(test)]
type StatefulDecisionCatalogMapping = (&'static str, &'static str, &'static str);

#[cfg(test)]
macro_rules! define_stateful_decision_catalog {
    (
        $decision:ty,
        {
            $(
                $variant:pat => $mapping:expr
            ),+ $(,)?
        }
    ) => {
        impl $decision {
            const CATALOG_MAPPINGS: &'static [$crate::coordination::StatefulDecisionCatalogMapping] =
                &[$($mapping),+];

            const fn catalog_mapping(
                &self,
            ) -> $crate::coordination::StatefulDecisionCatalogMapping {
                match self {
                    $($variant => $mapping),+
                }
            }
        }

        const _: fn(&$decision) -> $crate::coordination::StatefulDecisionCatalogMapping =
            <$decision>::catalog_mapping;
    };
}

mod bootstrap;
mod check_policy;
mod command_boundary;
mod commit_message;
mod dashboard;
mod database_family;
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
mod tool_registry;
mod transaction_boundary;
mod verification;

pub use commit_message::validate_commit_message;
pub use domain::{WorkspaceDisplayLabel, WorkspaceProvenanceKey};
pub use mcp::{CoordinationService, CoordinationServiceConfig, CoordinationServiceOpenError};
pub use role::{
    ActionInput, ActionStatusView, AdminCorrectionOperation, AdminCorrectionRequest,
    AdminImportRequest, AdminPurgeRequest, AssignmentStateInput, AssignmentView,
    CheckDispositionInput, CheckResult, CheckResultClass, CommitMessageTrailer,
    CommitMessageValidationResult, CommitMessageViolation, CommitMessageViolationCode,
    CommitTrailerKind, CommitType, CoordinatorCreateKind, CoordinatorCreateReference,
    CoordinatorCreateRequest, CoordinatorCreateResult, CoordinatorCreationContext,
    CoordinatorEditRequest, CoordinatorGenerateRequest, CoordinatorPromptRequest,
    CoordinatorPromptResult, CoordinatorPublishOperation, CoordinatorPublishRequest,
    CoordinatorStartRequest, CoordinatorSubmitRequest, DashboardInfo, DashboardOpenResult,
    DependencyEdgeView, DependencyEditInput, DocumentEditInput, DocumentReadRequest,
    DocumentSearchInput, DocumentSearchMatchView, DocumentSearchView, DocumentSectionView,
    DocumentView, FindingDispositionInput, FindingKindInput, FindingSeverityInput,
    FindingStatusView, GenerationMode, GenerationResult, GitCommitView, GitEvidenceAggregation,
    GitEvidenceRequest, GitEvidenceSetView, GitEvidenceView, GitOperationKindInput,
    GitOperationStateInput, GitOperationStatusView, GitSpanView, ImportResult, LifecycleStageInput,
    OpenDashboardRequest, OperationResult, PathRequest, PersistedGateView, PlanningReadbackView,
    PlanningStatusView, ProcessInvocation, PromptCheck, PromptEnvelope, PromptRequest,
    PromptSection, PublicationAttestationStateInput, PublicationPreparationView,
    PublicationTargetInput, PurgePreview, ReadFormat, RecoveryStateInput, RepositoryBasisView,
    RequiredGateOutcome, ReservationStatusView, ReturnContract, RoleInput, ScopedStatusView,
    SectionKindInput, SnapshotBasisView, StatusRequest, StatusView, SubmissionOutcome,
    ValidateCommitMessageRequest, VerificationBundle, VerifyRequest, WorkspaceStatusView,
};
pub use runtime::{
    CoordinationRuntime, CoordinationRuntimeConfig, CoordinationRuntimeOpenError,
    DEFAULT_DASHBOARD_ADDRESS, default_database_path,
};
pub use tool_registry::{ToolHelpRequest, ToolHelpView, ToolName, ToolNameParseError};

#[cfg(test)]
mod bootstrap_tests;
#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod git_tests;
#[cfg(test)]
mod interruption_tests;
#[cfg(test)]
mod renderer_tests;
#[cfg(test)]
mod role_tests;
#[cfg(test)]
mod tests;
