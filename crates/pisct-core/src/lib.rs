#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod actor;
mod api;
mod codec;
mod config;
mod document;
mod error;
mod identity;
mod lifecycle;
mod limits;
mod model;
mod path;
mod persistence;
mod planning;
mod program;
mod projection;
mod repository;
mod state;
mod workflow;

pub use actor::{CoreHandle, CoreOwner, CoreShutdown, HostExecutionContext, ServeExit};
pub use api::{
    AbandonCandidate, AbandonDraft, AcceptedPlanning, AcceptedPlanningQuery, ActionAuthorityQuery,
    ActionCursor, ArchiveChanged, CandidateAbandoned, CandidateConfirmed, CandidatePublished,
    CheckoutEffect, CheckoutRole, Command, CommandResult, ConfirmCandidate, ConfirmRepository,
    ConfirmationPreviewQuery, CreateProjectDraft, DeleteDraftProject, DraftAbandoned, DraftClause,
    DraftClauseQuery, DraftCurrent, DraftDocument, DraftDocumentEdits, DraftDocumentQuery,
    DraftDocumentReplacement, DraftEdit, DraftGitScopes, DraftSubtreeMove, DraftSubtreeRemoval,
    EffectCheckedOut, EffectQuery, EffectSubmitted, EstablishLifecycleBasis,
    FindingResolutionQuery, FindingResolved, InspectionPageSize, LifecycleBasisEstablished,
    LifecycleQuery, LifecycleSnapshot, MoveDraftSubtree, PatchDraft, PlanningOutlineEntry,
    PlanningOutlinePage, PlanningOutlineQuery, PlanningOutlineSource, PlanningPathPurged,
    PlanningPurgeGuard, PlanningPurgeImpactItem, PlanningPurgeImpactTotals, PlanningPurgePreview,
    PlanningPurgePreviewQuery, PlanningReviewPackageQuery, ProjectGuard, ProjectInspection,
    ProjectInspectionQuery, ProjectQuery, ProjectSnapshot, PublishDraft, PublishedClause,
    PublishedClauseQuery, PurgePlanningPath, Query, QueryResult, RebaseDraft, ReplaceDraft,
    RepositoryBlobQuery, RepositoryBlockingOwner, RepositoryChangePreview, RepositoryConfirmed,
    RepositoryFileReferenceQuery, RepositoryPreviewQuery, RepositoryQuery, ResolveFinding,
    RoleAttemptQuery, RoleCheckedOut, RoleSubmitted, SetProjectArchived, StartDraft, SubmitEffect,
    SubmitRole, WorkspaceGuard, WorkspaceLiveOwner, WorkspaceNamesPage, WorkspaceNamesQuery,
    WorkspaceProjectsPage, WorkspaceProjectsQuery, WorkspaceQuiescence, WorkspaceQuiescenceQuery,
};
pub use config::CoreConfig;
pub use document::{
    DocumentDraft, DocumentError, DocumentSection, Heading, MarkdownBody, NamedReference,
    NamedReferenceSet, PlanningDocument, ReferenceName, SectionEdit,
};
pub use error::{BuildError, CoreError, ErrorKind, Phase, Result};
pub use identity::{ProjectKey, RepositoryKey};
pub use lifecycle::{
    ActionAuthority, ActionTarget, ArtifactIdentity, AssignmentEvidence, BasisObservation,
    CandidateAssignmentEvidence, CandidateLifecycleContext, CheckPolicyBasis, CleanupEvidence,
    CompletionReference, ConfigurationBasis, EffectAssignment, EffectOutcomeKind,
    EffectPrerequisite, EffectRecord, EffectResult, EffectSubmission, EvidenceBasis,
    EvidenceIdentity, EvidencePackage, ExecutionReference, FinalizationEvidence,
    FinalizationProposal, GenerationEvidence, GenerationProposal, ImplementationOutcome,
    ImplementationSpanEvidence, ImplementationStatus, LifecycleBasisAuthority, LifecycleBasisState,
    LifecycleBlocker, LifecycleContext, LifecyclePlanningContext, LifecycleProjection,
    LiveLifecycleOwner, ManifestBasis, PrerequisiteEvidence, ProcessCleanupIdentity,
    PublicationEvidence, ReadbackIdentity, ReturnContract, ReturnReason, ReturnedRole,
    RoleAssignment, RoleAttemptRecord, RolePrerequisite, RoleSubmission, SemanticVersion,
    SourceEffectProposal, SourceReviewAssignmentEvidence, SourceReviewOutcome, ToolchainBasis,
    VerificationEvidence, VersionDecision, VersionNoChange, VersionTransition,
    WorkspaceCleanupIdentity,
};
pub use limits::CoreLimits;
pub use model::{
    ActionKind, AdjudicationDecision, AdjudicationVerdict, ArchitecturalChangeKind,
    ArchitecturalFinding, ArchitecturalReviewDecision, ArchitecturalReviewVerdict, AttemptNumber,
    CandidateReference, Dependency, DraftRevision, EffectAttemptNumber, EffectCheckout,
    EffectOutcome, EffectStatus, ExecutorKind, Finding, FindingKind, FindingNumber,
    FindingReference, FindingResolution, FindingSeverity, FindingText, Lineage, LineageKind,
    ProfileName, ProjectEpoch, ProjectRevision, RepositoryName, ResolutionKind, ReviewDecision,
    ReviewVerdict, RoleKind, RoleProfile, VerificationProfile, WorkspaceName,
};
pub use path::{
    ClauseNumber, CyclePath, EntityKind, InitiativePath, MAX_CLAUSE_DEPTH, PathCode, PathError,
    PathVersion, PlanningPath, ProjectPath, RevisionLocator, RevisionPath, RoleAttemptPath,
    SequencePath, TaskPath,
};
pub use planning::{
    CandidateDelta, CandidateDisposition, CandidateHistory, CandidateSupersession,
    ConfirmationPreview, DraftConsumption, DraftDependency, DraftEntity, DraftLineage, DraftPlan,
    DraftReference, DraftReplacement, ExpandedReference, LiveOwnerKind, LivePlanningOwner,
    PlanningCandidate, PlanningReviewEvidence, PlanningReviewPackage, ProjectDeletion,
    ProjectDraft, ProjectPlanning,
};
pub use repository::{
    GitScope, GitSelector, RepositoryAttachment, RepositoryBlobEvidence, RepositoryChangeKind,
    RepositoryFileReference, RepositoryHeadIdentity, RepositoryImpact, RepositoryPaths,
    RepositoryRevision, SourceBasis, SourceRevision, WorkspaceEpoch,
};
pub use workflow::CompletionContractRevision;
