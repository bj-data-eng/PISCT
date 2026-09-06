#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

pub mod received;

mod actor;
mod api;
mod codec;
mod config;
mod document;
mod error;
mod generation;
mod identity;
mod lifecycle;
mod limits;
mod model;
mod navigation;
mod path;
mod persistence;
mod planning;
mod program;
mod projection;
mod repository;
#[cfg(feature = "json-schema")]
mod schema;
#[cfg(all(test, feature = "json-schema"))]
mod schema_tests;
mod state;
mod workflow;

pub use actor::{CoreHandle, CoreOwner, CoreShutdown, HostExecutionContext, ServeExit};
pub use api::{
    AbandonCandidate, AbandonDraft, AcceptedPlanning, AcceptedPlanningQuery, ActionAuthorityQuery,
    ActionCursor, ArchiveChanged, CandidateAbandoned, CandidateConfirmed, CandidatePublished,
    CheckoutRole, Command, CommandResult, CompletionInspection, CompletionQuery, ConfirmCandidate,
    ConfirmRepository, ConfirmationPreviewQuery, CreateProjectDraft, DeleteDraftProject,
    DraftAbandoned, DraftClause, DraftClauseQuery, DraftCurrent, DraftDocument, DraftDocumentEdits,
    DraftDocumentQuery, DraftDocumentReplacement, DraftEdit, DraftGitScopes, DraftSubtreeMove,
    DraftSubtreeRemoval, EstablishLifecycleBasis, ExecutionInspection, ExecutionQuery,
    FindingResolutionQuery, FindingResolved, InspectionPageSize, LifecycleBasisEstablished,
    LifecycleQuery, LifecycleSnapshot, MoveDraftSubtree, PatchDraft, PlanningOutlineEntry,
    PlanningOutlinePage, PlanningOutlineQuery, PlanningOutlineSource, PlanningPathPurged,
    PlanningPurgeGuard, PlanningPurgeImpactItem, PlanningPurgeImpactTotals, PlanningPurgePreview,
    PlanningPurgePreviewQuery, PlanningReviewPackageQuery, ProjectGuard, ProjectInspection,
    ProjectInspectionQuery, ProjectQuery, ProjectSnapshot, PublishDraft, PublishedClause,
    PublishedClauseQuery, PurgePlanningPath, Query, QueryResult, RebaseDraft, ReplaceDraft,
    RepositoryBlobQuery, RepositoryBlockingOwner, RepositoryChangePreview, RepositoryConfirmed,
    RepositoryFileReferenceQuery, RepositoryPreviewQuery, RepositoryQuery, ResolveFinding,
    RoleAttemptQuery, RoleCheckedOut, RoleSubmitted, SetProjectArchived, StartDraft,
    SubmitAttestation, SubmitRole, WorkspaceGuard, WorkspaceLiveOwner, WorkspaceNamesPage,
    WorkspaceNamesQuery, WorkspaceProjectsPage, WorkspaceProjectsQuery, WorkspaceQuiescence,
    WorkspaceQuiescenceQuery,
};
pub use config::{CoreConfig, StorageRecordLimit};
pub use document::{
    DocumentDraft, DocumentError, DocumentSection, Heading, MarkdownBody, NamedReference,
    NamedReferenceSet, PlanningDocument, ReferenceName, SectionEdit,
};
pub use error::{BuildError, CoreError, ErrorKind, Phase, Result};
pub use generation::{
    GenerationPlanning, GenerationRepositoryContext, GenerationSnapshot, GenerationSnapshotLimit,
    GenerationSnapshotQuery,
};
pub use identity::{ProjectKey, RepositoryKey};
pub use lifecycle::{
    ACTIVE_GUIDANCE_IDS, ACTIVE_HOST_CAPABILITY_IDS, ActionAuthority, ActionTarget,
    AssignmentEvidence, AttestationAnswer, AttestationContractRevision,
    AttestationObservationPolicy, AttestationPrompt, AttestationReceipt, AttestationSubmitted,
    BasisObservation, CandidateAssignmentEvidence, CandidateLifecycleContext, CheckPolicyBasis,
    CompletionReference, ConfigurationBasis, EvidenceBasis, EvidenceIdentity, EvidencePackage,
    ExecutionReference, GuidanceId, HostCapabilityId, ImplementationOutcome,
    ImplementationSpanEvidence, ImplementationStatus, LifecycleBasisAuthority, LifecycleBasisState,
    LifecycleBlocker, LifecycleContext, LifecyclePlanningContext, PrerequisiteEvidence,
    ReturnContract, ReturnReason, ReturnedRole, RoleAssignment, RoleAttemptRecord,
    RolePrerequisite, RoleSubmission, SourceReviewAssignmentEvidence, SourceReviewOutcome,
    ToolchainBasis, VerificationEvidence,
};
pub use lifecycle::{
    AssignmentEvidenceView, CandidateEvidenceView, RoleAssignmentView, RoleDisposition,
    SourceReviewEvidenceView,
};
pub use limits::CoreLimits;
pub use model::{
    ActionKind, AdjudicationDecision, AdjudicationVerdict, ArchitecturalChangeKind,
    ArchitecturalFinding, ArchitecturalReviewDecision, ArchitecturalReviewVerdict, AttemptNumber,
    CandidateReference, Dependency, DraftRevision, Finding, FindingKind, FindingNumber,
    FindingReference, FindingResolution, FindingSeverity, FindingText, Lineage, LineageKind,
    ProfileName, ProjectEpoch, ProjectRevision, RepositoryName, ResolutionKind, ReviewDecision,
    ReviewVerdict, RoleKind, RoleProfile, VerificationProfile, WorkspaceName,
};
pub use navigation::*;
pub use path::{
    ClauseNumber, CyclePath, EntityKind, InitiativePath, MAX_CLAUSE_DEPTH, PathCode, PathError,
    PathVersion, PlanningPath, ProjectPath, RevisionLocator, RevisionPath, RoleAttemptPath,
    SequencePath, TaskPath,
};
pub use planning::{
    CandidateDelta, CandidateDisposition, CandidateHistory, CandidateSupersession,
    ConfirmationPreview, DraftConsumption, DraftDependency, DraftEntity, DraftLineage, DraftPlan,
    DraftReference, DraftReplacement, ExpandedReference, LivePlanningOwner, PlanningCandidate,
    PlanningReviewEvidence, PlanningReviewPackage, ProjectDeletion, ProjectDraft, ProjectPlanning,
};
pub use planning::{
    CandidateDeltaView, ExpandedReferenceView, PlanningReviewPackageView, ReviewDocumentView,
    ReviewScopesView,
};
pub use repository::{
    GitScope, GitSelector, RepositoryAttachment, RepositoryBlobEvidence, RepositoryChangeKind,
    RepositoryFileReference, RepositoryHeadIdentity, RepositoryImpact, RepositoryPaths,
    RepositoryRevision, SourceBasis, SourceRevision, WorkspaceEpoch,
};
pub use workflow::CompletionContractRevision;

// Managed effects remain an internal historical provider. They are deliberately
// not part of the standalone core's public completion surface.
#[cfg(test)]
pub(crate) use api::EffectSubmitted;
#[cfg(test)]
pub(crate) use lifecycle::{
    ArtifactIdentity, FinalizationEvidence, GenerationEvidence, ManifestBasis, ReadbackIdentity,
    VersionDecision,
};
pub(crate) use lifecycle::{
    CleanupEvidence, EffectAssignment, EffectRecord, EffectResult, EffectSubmission,
    FinalizationProposal, GenerationProposal, LifecycleProjection, LiveLifecycleOwner,
    PublicationEvidence, SourceEffectProposal,
};
pub(crate) use model::ExecutorKind;
pub(crate) use model::{EffectAttemptNumber, EffectCheckout, EffectOutcome, EffectStatus};
