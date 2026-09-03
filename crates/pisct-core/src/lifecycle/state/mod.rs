use super::*;

pub(in crate::lifecycle) mod dispatch;
mod history;
pub(in crate::lifecycle) mod machine;

/// Authoritative lifecycle history for one accepted project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LifecycleState {
    pub(in crate::lifecycle) project: ProjectPath,
    pub(in crate::lifecycle) basis: LifecycleBasisState,
    pub(in crate::lifecycle) role_attempts: BTreeMap<RoleAttemptPath, RoleAttemptRecord>,
    pub(in crate::lifecycle) effects: BTreeMap<EffectCheckout, EffectRecord>,
    pub(in crate::lifecycle) attestations: BTreeMap<ExecutionReference, AttestationRecord>,
    pub(in crate::lifecycle) resolutions: BTreeMap<FindingReference, ResolutionRecord>,
    pub(in crate::lifecycle) execution_references:
        BTreeMap<CompatibilityExecutionIdentity, ExecutionReference>,
}

/// One immutable resolution plus the accepted planning revision at which it
/// was bound. The private binding prevents earlier lineage from silently
/// changing the meaning of a later resolution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResolutionRecord {
    resolution: FindingResolution,
    bound_in: Option<ProjectRevision>,
}

impl ResolutionRecord {
    pub(crate) const fn unbound(resolution: FindingResolution) -> Self {
        Self {
            resolution,
            bound_in: None,
        }
    }

    pub(crate) const fn bound(resolution: FindingResolution, bound_in: ProjectRevision) -> Self {
        Self {
            resolution,
            bound_in: Some(bound_in),
        }
    }

    pub(crate) const fn resolution(&self) -> &FindingResolution {
        &self.resolution
    }

    pub(crate) const fn bound_in(&self) -> Option<ProjectRevision> {
        self.bound_in
    }

    pub(in crate::lifecycle) const fn finding(&self) -> FindingReference {
        self.resolution.finding()
    }

    pub(in crate::lifecycle) const fn kind(&self) -> ResolutionKind {
        self.resolution.kind()
    }

    pub(in crate::lifecycle) fn targets(&self) -> &[RevisionPath] {
        self.resolution.targets()
    }
}

/// Private compatibility identity for locating a generic persisted execution.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum CompatibilityExecutionIdentity {
    Role(RoleAttemptPath),
    ManagedEffect(EffectCheckout),
    Attestation(ExecutionReference),
}

pub(crate) struct LifecyclePurgeChange {
    pub(crate) lifecycle: LifecycleState,
    pub(crate) removed_executions: Vec<ExecutionReference>,
    pub(crate) removed_completions: Vec<CompletionReference>,
    pub(crate) removed_resolutions: Vec<FindingReference>,
}

pub(in crate::lifecycle) use dispatch::validate_target;
pub(crate) use dispatch::{validate_role_submission, validate_role_submission_shape};
pub(crate) use machine::{
    LifecycleMachineFacts, effect_submission_claims, effect_submission_semantically_accepted,
    machine_planning_revision_key, machine_selected_path_key, machine_source_scope_key,
    role_submission_claims, role_submission_semantically_accepted,
};
pub(crate) use machine::{effect_record_claims, role_record_claims};
