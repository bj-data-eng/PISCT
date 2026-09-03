//! Closed command and query surface for the owned core actor.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

use pisct_git::{BlobRequirement, RepoPath, SymlinkPolicy};
use serde::{Deserialize, Serialize};

use crate::{
    ActionKind, ActionTarget, AttemptNumber, AttestationAnswer, AttestationContractRevision,
    AttestationSubmitted, BasisObservation, CandidateReference, ConfirmationPreview, CoreError,
    DraftDependency, DraftEntity, DraftLineage, DraftPlan, DraftReference, DraftRevision,
    EntityKind, ErrorKind, FindingResolution, LifecycleBasisAuthority, Phase,
    PlanningReviewPackage, ProjectEpoch, ProjectKey, ProjectPath, ProjectRevision, ReferenceName,
    RepositoryAttachment, RepositoryBlobEvidence, RepositoryChangeKind, RepositoryFileReference,
    RepositoryImpact, RepositoryKey, RepositoryRevision, RoleAttemptPath, RoleSubmission,
    WorkspaceEpoch, WorkspaceName,
    model::{lineage_is_contextually_valid, revision_graph_is_acyclic},
};

#[cfg(test)]
use crate::{EffectAttemptNumber, EffectCheckout, EffectSubmission};

mod envelope;
mod lifecycle;
mod outcome;
mod planning;
mod purge;
mod query;
mod repository;
mod validation;
mod view;

pub use envelope::*;
pub use lifecycle::*;
pub use outcome::*;
pub use planning::*;
pub use purge::*;
pub use query::*;
pub use repository::*;
use validation::*;
pub use view::*;

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
