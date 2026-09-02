//! Normalized persistence projection for reviewed planning authority.
//!
//! Database rows preserve immutable planning, lifecycle, and repository
//! history under natural identities. Domain owners retain every invariant;
//! projection only translates between owned authority and storage relations.

mod authority;
mod common;
mod lifecycle;
mod planning;
mod repository;

#[allow(unused_imports)]
pub(crate) use authority::{
    PreparedAuthorityParts, PreparedAuthorityProjection, prepare_authority_project,
    prepare_authority_project_for_purge,
};
#[allow(unused_imports)]
pub(crate) use lifecycle::{
    DecodedLifecycleRows, effect_checkout_epoch, effect_outcome_epoch,
    encode_role_outcome_document, finding_resolution_epoch, initial_lifecycle_basis,
    rebuild_lifecycle, role_checkout_epoch, role_outcome_epoch,
    validate_lifecycle_basis_history_sources,
};
#[allow(unused_imports)]
pub(crate) use planning::{
    CandidateRow, CandidateState, DecodedRows, DraftRow, DraftState, PlanningDocumentRow,
    ProjectStateRow, decode_rows, rebuild,
};
#[allow(unused_imports)]
pub(crate) use repository::{
    PreparedRepositoryProjection, prepare_repository_owner_purge, prepare_repository_update,
    prepare_repository_updates, rebuild_repositories,
};

#[cfg(test)]
use crate::{
    ActionKind, CandidateReference, EffectAttemptNumber, EffectCheckout, EffectSubmission,
    ErrorKind, ProjectEpoch, ProjectKey, ProjectRevision, RevisionPath, RoleAttemptPath,
    RoleSubmission, WorkspaceName,
    lifecycle::{BasisObservation, LifecycleBasisState},
    state::{AuthoritativeFact, DocumentReference},
};
#[cfg(test)]
use lifecycle::{
    LifecycleBasisProducer, validate_basis_history, validate_project_planning_reconciliations,
};
#[cfg(test)]
use std::collections::BTreeMap;

#[cfg(test)]
#[path = "projection_tests.rs"]
mod tests;
