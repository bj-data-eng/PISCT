use super::*;

/// Complete lifecycle-owned input projection for the compiled rule program.
///
/// The fields stay private so no consumer can construct an incomplete
/// negative-rule world. Actor integration may frame and insert only the whole
/// validated projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LifecycleMachineFacts {
    pub(in crate::lifecycle) target_declared:
        BTreeSet<crate::program::coordination::target_declared::Row>,
    pub(in crate::lifecycle) target_closable:
        BTreeSet<crate::program::coordination::target_closable::Row>,
    pub(in crate::lifecycle) target_nonvacuous:
        BTreeSet<crate::program::coordination::target_nonvacuous::Row>,
    pub(in crate::lifecycle) target_required_action:
        BTreeSet<crate::program::coordination::target_required_action::Row>,
    pub(in crate::lifecycle) action_instance:
        BTreeSet<crate::program::coordination::action_instance::Row>,
    pub(in crate::lifecycle) action_prerequisite:
        BTreeSet<crate::program::coordination::action_prerequisite::Row>,
    pub(in crate::lifecycle) action_prerequisite_mismatch:
        BTreeSet<crate::program::coordination::action_prerequisite_mismatch::Row>,
    pub(in crate::lifecycle) action_basis:
        BTreeSet<crate::program::coordination::action_basis::Row>,
    pub(in crate::lifecycle) action_basis_complete:
        BTreeSet<crate::program::coordination::action_basis_complete::Row>,
    pub(in crate::lifecycle) action_accepted:
        BTreeSet<crate::program::coordination::action_accepted::Row>,
    pub(in crate::lifecycle) action_rework_required:
        BTreeSet<crate::program::coordination::action_rework_required::Row>,
    pub(in crate::lifecycle) action_blocked:
        BTreeSet<crate::program::coordination::action_blocked::Row>,
    pub(in crate::lifecycle) action_checked_out:
        BTreeSet<crate::program::coordination::action_checked_out::Row>,
    pub(in crate::lifecycle) action_return_only:
        BTreeSet<crate::program::coordination::action_return_only::Row>,
    pub(in crate::lifecycle) action_requires_resolved_findings:
        BTreeSet<crate::program::coordination::action_requires_resolved_findings::Row>,
    pub(in crate::lifecycle) candidate_review:
        BTreeSet<crate::program::coordination::candidate_review::Row>,
    pub(in crate::lifecycle) selected_revision:
        BTreeSet<crate::program::coordination::selected_revision::Row>,
    pub(in crate::lifecycle) live_attempt:
        BTreeSet<crate::program::coordination::live_attempt::Row>,
    pub(in crate::lifecycle) attempt_basis:
        BTreeSet<crate::program::coordination::attempt_basis::Row>,
    pub(in crate::lifecycle) attempt_basis_complete:
        BTreeSet<crate::program::coordination::attempt_basis_complete::Row>,
    pub(in crate::lifecycle) live_effect: BTreeSet<crate::program::coordination::live_effect::Row>,
    pub(in crate::lifecycle) blocking_finding:
        BTreeSet<crate::program::coordination::blocking_finding::Row>,
    pub(in crate::lifecycle) project_blocking_finding:
        BTreeSet<crate::program::coordination::project_blocking_finding::Row>,
    pub(in crate::lifecycle) resolution_declared:
        BTreeSet<crate::program::coordination::resolution_declared::Row>,
    pub(in crate::lifecycle) resolution_target:
        BTreeSet<crate::program::coordination::resolution_target::Row>,
    pub(in crate::lifecycle) resolution_retry_instance:
        BTreeSet<crate::program::coordination::resolution_retry_instance::Row>,
    pub(in crate::lifecycle) resolution_waits_for_target:
        BTreeSet<crate::program::coordination::resolution_waits_for_target::Row>,
    pub(in crate::lifecycle) finding_dismissed:
        BTreeSet<crate::program::coordination::finding_dismissed::Row>,
    pub(in crate::lifecycle) architectural_escalation:
        BTreeSet<crate::program::coordination::architectural_escalation::Row>,
    pub(in crate::lifecycle) project_target:
        BTreeSet<crate::program::coordination::project_target::Row>,
    pub(in crate::lifecycle) owners:
        BTreeMap<crate::program::coordination::InstanceKey, PrerequisiteEvidence>,
    pub(in crate::lifecycle) current_instances:
        BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    pub(in crate::lifecycle) required_revisions:
        BTreeMap<crate::program::coordination::InstanceKey, Box<[RevisionPath]>>,
    pub(in crate::lifecycle) rework_findings:
        BTreeMap<crate::program::coordination::InstanceKey, Box<[FindingReference]>>,
    pub(in crate::lifecycle) role_instances:
        BTreeMap<RoleAttemptPath, crate::program::coordination::InstanceKey>,
    pub(in crate::lifecycle) effect_instances:
        BTreeMap<EffectCheckout, crate::program::coordination::InstanceKey>,
}

impl LifecycleMachineFacts {
    pub(crate) fn empty() -> Self {
        Self {
            target_declared: BTreeSet::new(),
            target_closable: BTreeSet::new(),
            target_nonvacuous: BTreeSet::new(),
            target_required_action: BTreeSet::new(),
            action_instance: BTreeSet::new(),
            action_prerequisite: BTreeSet::new(),
            action_prerequisite_mismatch: BTreeSet::new(),
            action_basis: BTreeSet::new(),
            action_basis_complete: BTreeSet::new(),
            action_accepted: BTreeSet::new(),
            action_rework_required: BTreeSet::new(),
            action_blocked: BTreeSet::new(),
            action_checked_out: BTreeSet::new(),
            action_return_only: BTreeSet::new(),
            action_requires_resolved_findings: BTreeSet::new(),
            candidate_review: BTreeSet::new(),
            selected_revision: BTreeSet::new(),
            live_attempt: BTreeSet::new(),
            attempt_basis: BTreeSet::new(),
            attempt_basis_complete: BTreeSet::new(),
            live_effect: BTreeSet::new(),
            blocking_finding: BTreeSet::new(),
            project_blocking_finding: BTreeSet::new(),
            resolution_declared: BTreeSet::new(),
            resolution_target: BTreeSet::new(),
            resolution_retry_instance: BTreeSet::new(),
            resolution_waits_for_target: BTreeSet::new(),
            finding_dismissed: BTreeSet::new(),
            architectural_escalation: BTreeSet::new(),
            project_target: BTreeSet::new(),
            owners: BTreeMap::new(),
            current_instances: BTreeMap::new(),
            required_revisions: BTreeMap::new(),
            rework_findings: BTreeMap::new(),
            role_instances: BTreeMap::new(),
            effect_instances: BTreeMap::new(),
        }
    }

    pub(crate) fn append_canonical_frame(&self, output: &mut Vec<u8>) {
        macro_rules! frame {
            ($relation:path, $rows:expr) => {{
                use pisct_state_machine::{Relation, StateRow, Value};
                output.extend_from_slice(&<$relation>::ID.value().to_be_bytes());
                output.extend_from_slice(&($rows.len() as u64).to_be_bytes());
                for row in $rows {
                    let encoded = Value::Tuple(row.clone().into_values()).encode();
                    output.extend_from_slice(&(encoded.len() as u64).to_be_bytes());
                    output.extend_from_slice(&encoded);
                }
            }};
        }
        frame!(
            crate::program::coordination::target_declared::Relation,
            &self.target_declared
        );
        frame!(
            crate::program::coordination::target_closable::Relation,
            &self.target_closable
        );
        frame!(
            crate::program::coordination::target_nonvacuous::Relation,
            &self.target_nonvacuous
        );
        frame!(
            crate::program::coordination::target_required_action::Relation,
            &self.target_required_action
        );
        frame!(
            crate::program::coordination::action_instance::Relation,
            &self.action_instance
        );
        frame!(
            crate::program::coordination::action_prerequisite::Relation,
            &self.action_prerequisite
        );
        frame!(
            crate::program::coordination::action_prerequisite_mismatch::Relation,
            &self.action_prerequisite_mismatch
        );
        frame!(
            crate::program::coordination::action_basis::Relation,
            &self.action_basis
        );
        frame!(
            crate::program::coordination::action_basis_complete::Relation,
            &self.action_basis_complete
        );
        frame!(
            crate::program::coordination::action_accepted::Relation,
            &self.action_accepted
        );
        frame!(
            crate::program::coordination::action_rework_required::Relation,
            &self.action_rework_required
        );
        frame!(
            crate::program::coordination::action_blocked::Relation,
            &self.action_blocked
        );
        frame!(
            crate::program::coordination::action_checked_out::Relation,
            &self.action_checked_out
        );
        frame!(
            crate::program::coordination::action_return_only::Relation,
            &self.action_return_only
        );
        frame!(
            crate::program::coordination::action_requires_resolved_findings::Relation,
            &self.action_requires_resolved_findings
        );
        frame!(
            crate::program::coordination::candidate_review::Relation,
            &self.candidate_review
        );
        frame!(
            crate::program::coordination::selected_revision::Relation,
            &self.selected_revision
        );
        frame!(
            crate::program::coordination::live_attempt::Relation,
            &self.live_attempt
        );
        frame!(
            crate::program::coordination::attempt_basis::Relation,
            &self.attempt_basis
        );
        frame!(
            crate::program::coordination::attempt_basis_complete::Relation,
            &self.attempt_basis_complete
        );
        frame!(
            crate::program::coordination::live_effect::Relation,
            &self.live_effect
        );
        frame!(
            crate::program::coordination::blocking_finding::Relation,
            &self.blocking_finding
        );
        frame!(
            crate::program::coordination::project_blocking_finding::Relation,
            &self.project_blocking_finding
        );
        frame!(
            crate::program::coordination::resolution_declared::Relation,
            &self.resolution_declared
        );
        frame!(
            crate::program::coordination::resolution_target::Relation,
            &self.resolution_target
        );
        frame!(
            crate::program::coordination::resolution_retry_instance::Relation,
            &self.resolution_retry_instance
        );
        frame!(
            crate::program::coordination::resolution_waits_for_target::Relation,
            &self.resolution_waits_for_target
        );
        frame!(
            crate::program::coordination::finding_dismissed::Relation,
            &self.finding_dismissed
        );
        frame!(
            crate::program::coordination::architectural_escalation::Relation,
            &self.architectural_escalation
        );
        frame!(
            crate::program::coordination::project_target::Relation,
            &self.project_target
        );
    }

    pub(crate) fn insert_into(&self, snapshot: &mut crate::program::coordination::Snapshot) {
        macro_rules! insert {
            ($relation:path, $rows:expr) => {
                for row in $rows {
                    snapshot.insert::<$relation>(row.clone());
                }
            };
        }
        insert!(
            crate::program::coordination::target_declared::Relation,
            &self.target_declared
        );
        insert!(
            crate::program::coordination::target_closable::Relation,
            &self.target_closable
        );
        insert!(
            crate::program::coordination::target_nonvacuous::Relation,
            &self.target_nonvacuous
        );
        insert!(
            crate::program::coordination::target_required_action::Relation,
            &self.target_required_action
        );
        insert!(
            crate::program::coordination::action_instance::Relation,
            &self.action_instance
        );
        insert!(
            crate::program::coordination::action_prerequisite::Relation,
            &self.action_prerequisite
        );
        insert!(
            crate::program::coordination::action_prerequisite_mismatch::Relation,
            &self.action_prerequisite_mismatch
        );
        insert!(
            crate::program::coordination::action_basis::Relation,
            &self.action_basis
        );
        insert!(
            crate::program::coordination::action_basis_complete::Relation,
            &self.action_basis_complete
        );
        insert!(
            crate::program::coordination::action_accepted::Relation,
            &self.action_accepted
        );
        insert!(
            crate::program::coordination::action_rework_required::Relation,
            &self.action_rework_required
        );
        insert!(
            crate::program::coordination::action_blocked::Relation,
            &self.action_blocked
        );
        insert!(
            crate::program::coordination::action_checked_out::Relation,
            &self.action_checked_out
        );
        insert!(
            crate::program::coordination::action_return_only::Relation,
            &self.action_return_only
        );
        insert!(
            crate::program::coordination::action_requires_resolved_findings::Relation,
            &self.action_requires_resolved_findings
        );
        insert!(
            crate::program::coordination::candidate_review::Relation,
            &self.candidate_review
        );
        insert!(
            crate::program::coordination::selected_revision::Relation,
            &self.selected_revision
        );
        insert!(
            crate::program::coordination::live_attempt::Relation,
            &self.live_attempt
        );
        insert!(
            crate::program::coordination::attempt_basis::Relation,
            &self.attempt_basis
        );
        insert!(
            crate::program::coordination::attempt_basis_complete::Relation,
            &self.attempt_basis_complete
        );
        insert!(
            crate::program::coordination::live_effect::Relation,
            &self.live_effect
        );
        insert!(
            crate::program::coordination::blocking_finding::Relation,
            &self.blocking_finding
        );
        insert!(
            crate::program::coordination::project_blocking_finding::Relation,
            &self.project_blocking_finding
        );
        insert!(
            crate::program::coordination::resolution_declared::Relation,
            &self.resolution_declared
        );
        insert!(
            crate::program::coordination::resolution_target::Relation,
            &self.resolution_target
        );
        insert!(
            crate::program::coordination::resolution_retry_instance::Relation,
            &self.resolution_retry_instance
        );
        insert!(
            crate::program::coordination::resolution_waits_for_target::Relation,
            &self.resolution_waits_for_target
        );
        insert!(
            crate::program::coordination::finding_dismissed::Relation,
            &self.finding_dismissed
        );
        insert!(
            crate::program::coordination::architectural_escalation::Relation,
            &self.architectural_escalation
        );
        insert!(
            crate::program::coordination::project_target::Relation,
            &self.project_target
        );
    }

    pub(crate) fn machine(&self) -> Result<crate::program::coordination::Machine> {
        use pisct_state_machine::SourceBasis as MachineSourceBasis;

        let mut frame = Vec::new();
        self.append_canonical_frame(&mut frame);
        let mut snapshot =
            crate::program::coordination::Snapshot::new(MachineSourceBasis::from_bytes(&frame));
        self.insert_into(&mut snapshot);
        let machine =
            crate::program::coordination::Machine::from_snapshot(snapshot).map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Derive,
                    "compiled lifecycle rules rejected the complete normalized projection",
                    error,
                )
            })?;
        if !machine
            .query::<crate::program::coordination::invalid_action_cycle::Relation>(
                &crate::program::coordination::invalid_action_cycle::Pattern::default(),
            )
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Derive,
                    "compiled lifecycle workflow-cycle query failed",
                    error,
                )
            })?
            .is_empty()
        {
            return Err(invalid_transition(
                Phase::Derive,
                "compiled lifecycle projection contains an action cycle",
            ));
        }
        Ok(machine)
    }

    /// Applies the exact normalized lifecycle row-set difference to an
    /// already-framed coordination delta. The actor owns the aggregate source
    /// basis; this method contributes only lifecycle relations.
    pub(crate) fn apply_delta(
        &self,
        previous: &Self,
        delta: &mut crate::program::coordination::Delta,
    ) {
        macro_rules! relation_delta {
            ($relation:path, $before:expr, $after:expr) => {{
                for row in $before.difference($after) {
                    delta.retract::<$relation>(row.clone());
                }
                for row in $after.difference($before) {
                    delta.insert::<$relation>(row.clone());
                }
            }};
        }
        relation_delta!(
            crate::program::coordination::target_declared::Relation,
            &previous.target_declared,
            &self.target_declared
        );
        relation_delta!(
            crate::program::coordination::target_closable::Relation,
            &previous.target_closable,
            &self.target_closable
        );
        relation_delta!(
            crate::program::coordination::target_nonvacuous::Relation,
            &previous.target_nonvacuous,
            &self.target_nonvacuous
        );
        relation_delta!(
            crate::program::coordination::target_required_action::Relation,
            &previous.target_required_action,
            &self.target_required_action
        );
        relation_delta!(
            crate::program::coordination::action_instance::Relation,
            &previous.action_instance,
            &self.action_instance
        );
        relation_delta!(
            crate::program::coordination::action_prerequisite::Relation,
            &previous.action_prerequisite,
            &self.action_prerequisite
        );
        relation_delta!(
            crate::program::coordination::action_prerequisite_mismatch::Relation,
            &previous.action_prerequisite_mismatch,
            &self.action_prerequisite_mismatch
        );
        relation_delta!(
            crate::program::coordination::action_basis::Relation,
            &previous.action_basis,
            &self.action_basis
        );
        relation_delta!(
            crate::program::coordination::action_basis_complete::Relation,
            &previous.action_basis_complete,
            &self.action_basis_complete
        );
        relation_delta!(
            crate::program::coordination::action_accepted::Relation,
            &previous.action_accepted,
            &self.action_accepted
        );
        relation_delta!(
            crate::program::coordination::action_rework_required::Relation,
            &previous.action_rework_required,
            &self.action_rework_required
        );
        relation_delta!(
            crate::program::coordination::action_blocked::Relation,
            &previous.action_blocked,
            &self.action_blocked
        );
        relation_delta!(
            crate::program::coordination::action_checked_out::Relation,
            &previous.action_checked_out,
            &self.action_checked_out
        );
        relation_delta!(
            crate::program::coordination::action_return_only::Relation,
            &previous.action_return_only,
            &self.action_return_only
        );
        relation_delta!(
            crate::program::coordination::action_requires_resolved_findings::Relation,
            &previous.action_requires_resolved_findings,
            &self.action_requires_resolved_findings
        );
        relation_delta!(
            crate::program::coordination::candidate_review::Relation,
            &previous.candidate_review,
            &self.candidate_review
        );
        relation_delta!(
            crate::program::coordination::selected_revision::Relation,
            &previous.selected_revision,
            &self.selected_revision
        );
        relation_delta!(
            crate::program::coordination::live_attempt::Relation,
            &previous.live_attempt,
            &self.live_attempt
        );
        relation_delta!(
            crate::program::coordination::attempt_basis::Relation,
            &previous.attempt_basis,
            &self.attempt_basis
        );
        relation_delta!(
            crate::program::coordination::attempt_basis_complete::Relation,
            &previous.attempt_basis_complete,
            &self.attempt_basis_complete
        );
        relation_delta!(
            crate::program::coordination::live_effect::Relation,
            &previous.live_effect,
            &self.live_effect
        );
        relation_delta!(
            crate::program::coordination::blocking_finding::Relation,
            &previous.blocking_finding,
            &self.blocking_finding
        );
        relation_delta!(
            crate::program::coordination::project_blocking_finding::Relation,
            &previous.project_blocking_finding,
            &self.project_blocking_finding
        );
        relation_delta!(
            crate::program::coordination::resolution_declared::Relation,
            &previous.resolution_declared,
            &self.resolution_declared
        );
        relation_delta!(
            crate::program::coordination::resolution_target::Relation,
            &previous.resolution_target,
            &self.resolution_target
        );
        relation_delta!(
            crate::program::coordination::resolution_retry_instance::Relation,
            &previous.resolution_retry_instance,
            &self.resolution_retry_instance
        );
        relation_delta!(
            crate::program::coordination::resolution_waits_for_target::Relation,
            &previous.resolution_waits_for_target,
            &self.resolution_waits_for_target
        );
        relation_delta!(
            crate::program::coordination::finding_dismissed::Relation,
            &previous.finding_dismissed,
            &self.finding_dismissed
        );
        relation_delta!(
            crate::program::coordination::architectural_escalation::Relation,
            &previous.architectural_escalation,
            &self.architectural_escalation
        );
        relation_delta!(
            crate::program::coordination::project_target::Relation,
            &previous.project_target,
            &self.project_target
        );
    }

    pub(crate) fn apply_optional_delta(
        previous: Option<&Self>,
        next: Option<&Self>,
        delta: &mut crate::program::coordination::Delta,
    ) {
        let empty_previous;
        let empty_next;
        let previous = match previous {
            Some(value) => value,
            None => {
                empty_previous = Self::empty();
                &empty_previous
            }
        };
        let next = match next {
            Some(value) => value,
            None => {
                empty_next = Self::empty();
                &empty_next
            }
        };
        next.apply_delta(previous, delta);
    }

    pub(crate) fn owner(
        &self,
        instance: &crate::program::coordination::InstanceKey,
    ) -> Option<PrerequisiteEvidence> {
        self.owners.get(instance).copied()
    }

    pub(crate) fn current_instance(
        &self,
        action: ActionKind,
        target: ActionTarget,
    ) -> Option<&crate::program::coordination::InstanceKey> {
        self.current_instances.get(&(action, target))
    }

    pub(crate) fn required_revisions(
        &self,
        instance: &crate::program::coordination::InstanceKey,
    ) -> Option<&[RevisionPath]> {
        self.required_revisions.get(instance).map(Box::as_ref)
    }
}
