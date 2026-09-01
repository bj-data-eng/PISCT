#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod document;
mod error;
mod limits;
mod model;
mod path;
mod program;
mod workflow;

pub use document::{
    DocumentDraft, DocumentError, DocumentSection, Heading, MarkdownBody, NamedReference,
    NamedReferenceSet, PlanningDocument, ReferenceName, SectionEdit,
};
pub use error::{BuildError, CoreError, ErrorKind, Phase, Result};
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
