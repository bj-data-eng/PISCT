//! Pure project-planning transitions.
//!
//! This module owns no database, repository, or rule-engine handles.  It turns
//! validated planning inputs into immutable candidate and accepted snapshots;
//! the core actor persists the resulting authoritative values atomically.

use std::collections::{BTreeMap, BTreeSet};

use pisct_state_machine::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    document::{
        DocumentError, Heading, MarkdownBody, NamedReference, NamedReferenceSet, PlanningDocument,
        ReferenceName,
    },
    error::{CoreError, ErrorKind, Phase, Result},
    limits::CoreLimits,
    model::{
        CandidateReference, DraftRevision, Lineage, LineageKind, ProjectRevision, ReviewDecision,
        ReviewVerdict, RoleKind, lineage_is_contextually_valid, revision_graph_is_acyclic,
    },
    path::{
        ClauseNumber, EntityKind, PathVersion, PlanningPath, ProjectPath, RevisionLocator,
        RevisionPath, RoleAttemptPath,
    },
    repository::{GitScope, SourceBasis, normalize_scopes},
};

mod candidate;
mod codec;
mod draft;
mod purge;
mod readable;
mod resolve;
mod review;
mod state;

pub use candidate::{
    CandidateDisposition, CandidateHistory, CandidateSupersession, PlanningCandidate,
};
pub use draft::{
    DraftConsumption, DraftDependency, DraftDisposition, DraftEntity, DraftHistory, DraftLineage,
    DraftPlan, DraftReference, DraftReplacement, ProjectDraft,
};
pub use readable::{
    CandidateDeltaView, ExpandedReferenceView, PlanningReviewPackageView, ReviewDocumentView,
    ReviewScopesView,
};
pub use review::{
    CandidateDelta, ConfirmationPreview, ExpandedReference, LivePlanningOwner,
    PlanningReviewEvidence, PlanningReviewPackage,
};
pub use state::{ProjectDeletion, ProjectPlanning};

#[cfg(test)]
pub(in crate::planning) use codec::encode_source_basis;
#[allow(unused_imports)]
pub(crate) use codec::{
    decode_dependencies, decode_document, decode_draft_plan, decode_frozen_candidate,
    decode_lineage, decode_named_references, encode_dependencies, encode_document,
    encode_draft_plan, encode_frozen_candidate, encode_lineage, encode_named_references,
};
pub(in crate::planning) use codec::{
    encode_expanded_reference, encode_git_scopes, encode_review_package, require_strict_order,
    text, validate_review_package_context,
};
pub(crate) use purge::PlanningPurgeBaseline;
pub(in crate::planning) use resolve::*;
pub(in crate::planning) use state::validation::*;
pub(crate) use state::{PlanningProjection, PlanningProjectionParts};
pub(in crate::planning) use state::{same_frozen_candidate, validate_derived_locked_prefixes};

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Planning, message)
}

fn conflict(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, Phase::Planning, message)
}

fn stale(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, Phase::Planning, message)
}

fn transition(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidTransition, Phase::Planning, message)
}

fn resource_limit(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::ResourceLimit, Phase::Planning, message)
}

fn not_found(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::NotFound, Phase::Planning, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Planning, message)
}

fn document_error(context: &str, error: DocumentError) -> CoreError {
    invalid(format!("{context}: {error}"))
}

#[cfg(test)]
#[path = "../planning_tests.rs"]
mod tests;
