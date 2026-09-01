#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod actor;
mod api;
mod codec;
mod config;
mod document;
mod error;
mod identity;
mod limits;
mod model;
mod path;
mod persistence;
mod planning;
mod program;
mod projection;
mod state;
mod workflow;

pub use actor::{CoreHandle, CoreOwner, CoreShutdown, ServeExit};
pub use api::{
    AbandonCandidate, AbandonDraft, AcceptedPlanning, AcceptedPlanningQuery, ArchiveChanged,
    CandidateAbandoned, CandidateConfirmed, CandidatePublished, Command, CommandResult,
    ConfirmCandidate, ConfirmationPreviewQuery, CreateProjectDraft, DeleteDraftProject,
    DraftAbandoned, DraftCurrent, MoveDraftSubtree, PlanningReviewPackageQuery,
    PlanningReviewRecorded, ProjectGuard, ProjectQuery, ProjectSnapshot, PublishDraft,
    PublishedClause, PublishedClauseQuery, Query, QueryResult, RebaseDraft, RecordPlanningReview,
    ReplaceDraft, SetProjectArchived, StartDraft,
};
pub use config::CoreConfig;
pub use document::{
    DocumentDraft, DocumentError, DocumentSection, Heading, MarkdownBody, NamedReference,
    NamedReferenceSet, PlanningDocument, ReferenceName, SectionEdit,
};
pub use error::{BuildError, CoreError, ErrorKind, Phase, Result};
pub use identity::{ProjectKey, RepositoryKey};
pub use limits::CoreLimits;
pub use model::{
    ActionKind, AdjudicationDecision, AdjudicationVerdict, AttemptNumber, CandidateReference,
    Dependency, DraftRevision, EffectAttemptNumber, EffectCheckout, EffectKind, EffectOutcome,
    EffectStatus, ExecutorKind, Finding, FindingKind, FindingNumber, FindingReference,
    FindingResolution, FindingSeverity, FindingText, Lineage, LineageKind, ProfileName,
    ProjectEpoch, ProjectRevision, RepositoryName, ResolutionKind, ReviewDecision, ReviewVerdict,
    RoleKind, RoleProfile, SprawlDecision, SprawlVerdict, VerificationProfile, WorkspaceName,
};
pub use path::{
    ClauseNumber, CyclePath, EntityKind, InitiativePath, MAX_CLAUSE_DEPTH, PathCode, PathError,
    PathVersion, PlanningPath, ProjectPath, RevisionLocator, RevisionPath, RoleAttemptPath,
    SequencePath, TaskPath,
};
pub use planning::{
    CandidateDelta, CandidateDisposition, CandidateHistory, ConfirmationPreview, DraftDependency,
    DraftEntity, DraftLineage, DraftPlan, DraftReference, ExpandedReference, LiveOwnerKind,
    LivePlanningOwner, PlanningCandidate, PlanningReviewEvidence, PlanningReviewPackage,
    ProjectDeletion, ProjectDraft, ProjectPlanning,
};
