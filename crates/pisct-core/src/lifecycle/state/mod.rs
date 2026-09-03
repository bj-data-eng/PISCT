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
    pub(in crate::lifecycle) resolutions: BTreeMap<FindingReference, FindingResolution>,
    pub(in crate::lifecycle) execution_references:
        BTreeMap<CompatibilityExecutionIdentity, ExecutionReference>,
}

/// Private compatibility identity for locating a generic persisted execution.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum CompatibilityExecutionIdentity {
    Role(RoleAttemptPath),
    ManagedEffect(EffectCheckout),
}

pub(crate) struct LifecyclePurgeChange {
    pub(crate) lifecycle: LifecycleState,
    pub(crate) removed_role_attempts: Vec<RoleAttemptPath>,
    pub(crate) removed_effects: Vec<EffectCheckout>,
    pub(crate) removed_resolutions: Vec<FindingReference>,
}

pub(in crate::lifecycle) use dispatch::{validate_role_submission, validate_target};
pub(crate) use machine::{
    LifecycleMachineFacts, effect_submission_semantically_accepted, machine_planning_revision_key,
    machine_selected_path_key, machine_source_scope_key, role_submission_semantically_accepted,
};
