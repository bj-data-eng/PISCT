use super::*;

// One ordered inventory owns every relation field and every operation over the
// lifecycle projection. Ordering is part of the machine source-basis frame.
macro_rules! lifecycle_relation_inventory {
    ($macro:ident) => {
        $macro! {
            target_declared,
            target_closable,
            target_nonvacuous,
            target_required_action,
            action_instance,
            action_prerequisite,
            action_prerequisite_mismatch,
            action_basis,
            action_basis_complete,
            action_missing_lifecycle_basis,
            action_accepted,
            action_rework_required,
            action_sparse_descendants,
            action_prerequisite_unavailable,
            action_checked_out,
            action_return_only,
            action_resolution_guard,
            candidate_acceptance,
            selected_revision,
            live_attempt,
            attempt_basis,
            attempt_basis_complete,
            live_effect,
            blocking_finding,
            project_finding,
            resolution_declared,
            resolution_target,
            resolution_retry_instance,
            resolution_waits_for_target,
            finding_dismissed,
            project_target,
        }
    };
}

macro_rules! define_lifecycle_machine_facts {
    ($($relation:ident),* $(,)?) => {
        /// Complete lifecycle-owned input projection for the compiled rule program.
        ///
        /// The fields stay private so no consumer can construct an incomplete
        /// negative-rule world. Actor integration may frame and insert only the
        /// whole validated projection.
        #[derive(Clone, Debug, Eq, PartialEq)]
        pub(crate) struct LifecycleMachineFacts {
            $(
                pub(in crate::lifecycle) $relation:
                    BTreeSet<crate::program::coordination::$relation::Row>,
            )*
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
            pub(in crate::lifecycle) attestation_instances:
                BTreeMap<ExecutionReference, crate::program::coordination::InstanceKey>,
        }

        impl LifecycleMachineFacts {
            pub(crate) fn empty() -> Self {
                Self {
                    $($relation: BTreeSet::new(),)*
                    owners: BTreeMap::new(),
                    current_instances: BTreeMap::new(),
                    required_revisions: BTreeMap::new(),
                    rework_findings: BTreeMap::new(),
                    role_instances: BTreeMap::new(),
                    effect_instances: BTreeMap::new(),
                    attestation_instances: BTreeMap::new(),
                }
            }

            #[cfg(test)]
            pub(in crate::lifecycle) const fn relation_count_for_test() -> usize {
                0_usize $(+ {
                    let _ = stringify!($relation);
                    1_usize
                })*
            }

            pub(crate) fn append_canonical_frame(&self, output: &mut Vec<u8>) {
                use pisct_state_machine::{Relation, StateRow, Value};
                $(
                    output.extend_from_slice(
                        &<crate::program::coordination::$relation::Relation>::ID
                            .value()
                            .to_be_bytes(),
                    );
                    output.extend_from_slice(&(self.$relation.len() as u64).to_be_bytes());
                    for row in &self.$relation {
                        let encoded = Value::Tuple(row.clone().into_values()).encode();
                        output.extend_from_slice(&(encoded.len() as u64).to_be_bytes());
                        output.extend_from_slice(&encoded);
                    }
                )*
            }

            pub(crate) fn insert_into(
                &self,
                snapshot: &mut crate::program::coordination::Snapshot,
            ) {
                $(
                    for row in &self.$relation {
                        snapshot.insert::<crate::program::coordination::$relation::Relation>(
                            row.clone(),
                        );
                    }
                )*
            }

            /// Applies the exact normalized lifecycle row-set difference to an
            /// already-framed coordination delta. The actor owns the aggregate
            /// source basis; this contributes only lifecycle relations.
            pub(crate) fn apply_delta(
                &self,
                previous: &Self,
                delta: &mut crate::program::coordination::Delta,
            ) {
                $(
                    for row in previous.$relation.difference(&self.$relation) {
                        delta.retract::<crate::program::coordination::$relation::Relation>(
                            row.clone(),
                        );
                    }
                    for row in self.$relation.difference(&previous.$relation) {
                        delta.insert::<crate::program::coordination::$relation::Relation>(
                            row.clone(),
                        );
                    }
                )*
            }
        }
    };
}

lifecycle_relation_inventory!(define_lifecycle_machine_facts);

impl LifecycleMachineFacts {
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
        self.owners.get(instance).cloned()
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
