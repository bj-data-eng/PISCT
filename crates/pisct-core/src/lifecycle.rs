//! Pure authoritative lifecycle records and declaration-driven transitions.
//!
//! This module deliberately owns no transport, persistence, Git, process, or
//! check execution. Callers freeze external evidence into typed assignments
//! and terminal submissions; every readiness and closure result is derived.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    ArchitecturalChangeKind, ArchitecturalReviewDecision, ArchitecturalReviewVerdict,
    CandidateReference, CoreError, CoreLimits, EffectAttemptNumber, EffectCheckout, EffectOutcome,
    EffectStatus, EntityKind, ErrorKind, Finding, FindingReference, FindingResolution, Phase,
    PlanningPath, ProfileName, ProjectEpoch, ProjectKey, ProjectPath, ProjectRevision,
    ResolutionKind, Result, ReviewDecision, ReviewVerdict, RoleAttemptPath, RoleKind, RoleProfile,
    VerificationProfile,
    model::{
        ActionKind, AdjudicationDecision, AttemptNumber, lineage_is_contextually_valid,
        revision_graph_is_acyclic,
    },
    path::{PathVersion, RevisionPath},
    repository::{
        GitScope, GitSelector, RepositorySpanBasis, RepositorySpanEvidence, SourceBasis,
        normalize_scopes,
    },
    workflow::{
        ArtifactClassification, AssignmentBasisMode, BasisTransitionPolicy, CompletionClaims,
        CompletionContract, CompletionContractReference, CompletionFindingDisposition,
        CompletionSubmission, FindingCapability, OutcomePolicy, PrerequisiteScope,
        ResolutionPolicy, SourcePayloadCapability, TargetKind, action_precedence_in, action_spec,
        candidate_package_action, declaration, declaration_specs, known_action_spec,
    },
};

#[cfg(test)]
use crate::model::{AdjudicationVerdict, ArchitecturalFinding};

const MAX_EVIDENCE_IDENTITY_BYTES: usize = 256;

fn invalid(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, phase, message)
}

fn conflict(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, phase, message)
}

fn stale(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, phase, message)
}

fn invalid_transition(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidTransition, phase, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn max_lifecycle_records(limits: &CoreLimits) -> usize {
    limits
        .max_selected_entities_per_project()
        .saturating_mul(limits.max_mutations_per_transition())
}

mod assignment;
mod authority;
mod basis;
mod context;
mod evidence;
mod execution;
mod identity;
mod outcome;
mod prerequisite;
mod record;
mod state;
mod target;

pub use assignment::RoleAssignment;
pub use authority::{ActionAuthority, LifecycleBlocker};
pub use basis::{EvidenceBasis, ImplementationSpanEvidence};
pub use context::{
    BasisObservation, CandidateLifecycleContext, LifecycleBasisAuthority, LifecycleBasisState,
    LifecycleContext, LifecyclePlanningContext,
};
pub use evidence::{
    AssignmentEvidence, CandidateAssignmentEvidence, EvidencePackage,
    SourceReviewAssignmentEvidence, SourceReviewOutcome,
};
pub use execution::{CompletionReference, ExecutionReference};
pub use identity::{
    ArtifactIdentity, CheckPolicyBasis, ConfigurationBasis, EvidenceIdentity, ManifestBasis,
    ProcessCleanupIdentity, ReadbackIdentity, ToolchainBasis, WorkspaceCleanupIdentity,
};
pub use outcome::{
    CleanupEvidence, EffectAssignment, EffectOutcomeKind, EffectResult, EffectSubmission,
    FinalizationEvidence, FinalizationProposal, GenerationEvidence, GenerationProposal,
    ImplementationOutcome, ImplementationStatus, PublicationEvidence, ReturnReason, ReturnedRole,
    RoleSubmission, SemanticVersion, SourceEffectProposal, VerificationEvidence, VersionDecision,
    VersionNoChange, VersionTransition,
};
pub use prerequisite::{EffectPrerequisite, PrerequisiteEvidence, RolePrerequisite};
pub use record::{EffectRecord, LifecycleProjection, LiveLifecycleOwner, RoleAttemptRecord};
pub(crate) use state::CompatibilityExecutionIdentity;
pub use target::{ActionTarget, ReturnContract};

pub(crate) use assignment::{PreparedEffectAssignment, PreparedRoleAssignment};
pub(crate) use execution::{
    CompletionPayload, CompletionRecord, ExecutionAssignment, ExecutionRecord, PersistedCompletion,
    PersistedExecution,
};
pub(in crate::lifecycle) use state::validate_target;
#[allow(unused_imports)]
pub(crate) use state::{
    LifecycleMachineFacts, LifecyclePurgeChange, LifecycleState, effect_record_claims,
    effect_submission_claims, effect_submission_semantically_accepted,
    machine_planning_revision_key, machine_selected_path_key, machine_source_scope_key,
    role_record_claims, role_submission_claims, role_submission_semantically_accepted,
};
pub(crate) use state::{validate_role_submission, validate_role_submission_shape};

#[cfg(test)]
use context::{
    assignment_scope_matches_context, assignment_source_planes, effective_source_planes,
};
#[cfg(test)]
use state::ResolutionRecord;
#[cfg(test)]
use state::machine::{
    helpers::{
        action_instance_is_current, declaration_rework_entry, evidence_source_matches_current,
        insert_action_basis, lifecycle_source_matches_current, machine_finding_key,
        project_resolutions, source_currentness_required, target_is_nonvacuous,
        target_matches_spec,
    },
    keys::machine_instance_key,
    project::{current_prerequisites_and_revisions, selected_ancestor_revisions},
};

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
