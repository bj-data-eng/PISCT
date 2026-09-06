use super::*;
use super::{facts::*, helpers::*, keys::*, project::*};
use crate::lifecycle::context::{assignment_scope_matches_context, revision_scope_matches};

impl LifecycleState {
    pub(crate) fn machine_facts(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
    ) -> Result<LifecycleMachineFacts> {
        self.build_machine_facts(project, context)
    }

    pub(in crate::lifecycle) fn build_machine_facts(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
    ) -> Result<LifecycleMachineFacts> {
        use crate::program::coordination as c;

        self.validate_context(context)?;
        if project.project() != self.project {
            return Err(invalid(
                Phase::Derive,
                "machine namespace belongs to a different lifecycle project",
            ));
        }
        let mut facts = LifecycleMachineFacts::empty();
        let project_key = c::ProjectKey(format!("{}/{}", project.workspace(), project.project()));

        for revision in context.selected() {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_revision_key(project, *revision, false),
                revision: u64::from(revision.version().get()),
            });
        }
        for (path, generation) in context.impact_generations() {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_impact_key(project, *path),
                revision: u64::from(generation.get()),
            });
        }
        for (path, generation) in context.impact_aliases() {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_impact_key(project, *path),
                revision: u64::from(generation.get()),
            });
        }
        if let Some(project_revision) = context
            .selected()
            .iter()
            .find(|revision| revision.path().kind() == EntityKind::Project)
        {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_planning_revision_key(project),
                revision: u64::from(project_revision.version().get()),
            });
        }
        for (generation, _) in context.planning_reviews() {
            let candidate = CandidateReference::new(context.project(), *generation);
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_planning_review_basis_key(project, candidate),
                revision: u64::from(generation.get()),
            });
        }
        if let Some(candidate) = context.candidate() {
            for revision in candidate.revisions() {
                facts.selected_revision.insert(c::selected_revision::Row {
                    path: machine_revision_key(project, *revision, true),
                    revision: u64::from(revision.version().get()),
                });
            }
        }
        if let Some(basis) = self.basis() {
            insert_selected_authority_basis(
                &mut facts,
                project,
                basis,
                context.current_source_basis(),
            );
        }

        let findings = self.findings()?;
        let actionable_findings = self.actionable_findings()?;
        let mut current_targets = context
            .selected()
            .iter()
            .copied()
            .filter(|revision| {
                declaration().any(|spec| spec.target().matches(revision.path().kind()))
            })
            .map(ActionTarget::Revision)
            .chain(
                actionable_findings
                    .keys()
                    .copied()
                    .map(ActionTarget::Finding),
            )
            .collect::<BTreeSet<_>>();
        if let Some(candidate) = context.candidate() {
            current_targets.insert(ActionTarget::Candidate(candidate.candidate()));
        }

        let mut role_groups =
            BTreeMap::<(ActionKind, ActionTarget), Vec<&RoleAttemptRecord>>::new();
        for record in self.role_attempts.values() {
            role_groups
                .entry((record.assignment().action(), record.assignment().target()))
                .or_default()
                .push(record);
        }
        let mut effect_groups = BTreeMap::<(ActionKind, ActionTarget), Vec<&EffectRecord>>::new();
        for record in self.effects.values() {
            effect_groups
                .entry((
                    record.assignment().action(),
                    ActionTarget::Revision(record.assignment().checkout().target()),
                ))
                .or_default()
                .push(record);
        }
        let mut attestation_groups = BTreeMap::<
            (ActionKind, ActionTarget),
            Vec<(&ExecutionReference, &AttestationRecord)>,
        >::new();
        for (reference, record) in &self.attestations {
            attestation_groups
                .entry((
                    record.assignment().prompt().action(),
                    record.assignment().prompt().target(),
                ))
                .or_default()
                .push((reference, record));
        }
        let role_acceptance = self
            .role_attempts
            .values()
            .map(|record| {
                Ok((
                    record.assignment().attempt(),
                    role_record_claims(record)?.is_some_and(|claims| claims.accepted()),
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let role_current = self
            .role_attempts
            .values()
            .map(|record| {
                Ok((
                    record.assignment().attempt(),
                    self.role_assignment_is_actionable(record.assignment())?,
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let effect_acceptance = self
            .effects
            .values()
            .map(|record| {
                Ok((
                    record.assignment().checkout(),
                    effect_record_claims(record)?.is_some_and(|claims| claims.accepted()),
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let effect_current = self
            .effects
            .values()
            .map(|record| {
                Ok((
                    record.assignment().checkout(),
                    self.effect_assignment_is_actionable(record.assignment())?,
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let attestation_acceptance = self
            .attestations
            .iter()
            .map(|(reference, record)| {
                Ok((
                    reference.clone(),
                    attestation_record_semantically_accepted(record)?,
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let attestation_current = self
            .attestations
            .iter()
            .map(|(reference, record)| {
                Ok((
                    reference.clone(),
                    attestation_assignment_is_actionable(self, record.assignment())?,
                ))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let (role_generations, effect_generations, attestation_generations) =
            completion_provider_generations(
                self,
                &role_groups,
                &effect_groups,
                &attestation_groups,
            )?;

        let accepted_rework = self
            .role_attempts
            .values()
            .filter(|record| {
                role_current[&record.assignment().attempt()]
                    && role_acceptance[&record.assignment().attempt()]
            })
            .flat_map(|record| record.assignment().evidence().rework_findings())
            .chain(
                self.effects
                    .values()
                    .filter(|record| {
                        effect_current[&record.assignment().checkout()]
                            && effect_acceptance[&record.assignment().checkout()]
                    })
                    .flat_map(|record| record.assignment().evidence().rework_findings()),
            )
            .chain(
                self.attestations
                    .iter()
                    .filter(|(reference, _)| {
                        attestation_current[*reference] && attestation_acceptance[*reference]
                    })
                    .flat_map(|(_, record)| record.assignment().evidence().rework_findings()),
            )
            .filter(|finding| actionable_findings.contains_key(finding))
            .copied()
            .collect::<BTreeSet<_>>();
        let mut forced_rework =
            BTreeMap::<(ActionKind, ActionTarget), Vec<FindingReference>>::new();
        let mut candidate_rework =
            BTreeMap::<(ActionKind, ActionTarget), Vec<FindingReference>>::new();
        for resolution in self
            .resolutions
            .values()
            .filter(|resolution| resolution.kind() == ResolutionKind::SameVersionRetry)
        {
            if !actionable_findings.contains_key(&resolution.finding()) {
                continue;
            }
            if accepted_rework.contains(&resolution.finding()) {
                continue;
            }
            let finding = findings.get(&resolution.finding()).ok_or_else(|| {
                corrupt("same-version resolution references missing finding evidence")
            })?;
            let origin = self
                .role_attempts
                .get(&resolution.finding().review())
                .ok_or_else(|| corrupt("same-version resolution origin is missing"))?;
            if let ActionTarget::Candidate(candidate) = origin.assignment().target() {
                if context
                    .candidate()
                    .is_some_and(|current| current.candidate() == candidate)
                {
                    candidate_rework
                        .entry((
                            candidate_package_action(),
                            ActionTarget::Candidate(candidate),
                        ))
                        .or_default()
                        .push(resolution.finding());
                }
                continue;
            }
            if !current_targets.contains(&ActionTarget::Revision(finding.subject())) {
                continue;
            }
            let Ok(action) =
                declaration_rework_entry(origin.assignment().action(), finding.subject())
            else {
                // A retained finding may outlive the action route which issued
                // it. Its history and project blocker remain authoritative,
                // but a removed route cannot grant a new checkout.
                continue;
            };
            forced_rework
                .entry((action, ActionTarget::Revision(finding.subject())))
                .or_default()
                .push(resolution.finding());
        }
        for references in forced_rework.values_mut() {
            references.sort_unstable();
            references.dedup();
        }
        for references in candidate_rework.values_mut() {
            references.sort_unstable();
            references.dedup();
        }

        let mut review_blockers =
            BTreeMap::<(ActionKind, ActionTarget), Vec<FindingReference>>::new();
        for ((review_action, target), records) in &role_groups {
            if !current_targets.contains(target) {
                continue;
            }
            let Some(record) = records.last() else {
                continue;
            };
            if !role_current[&record.assignment().attempt()] {
                continue;
            }
            let Some(claims) = role_record_claims(record)? else {
                continue;
            };
            let allow_same_version = known_action_spec(*review_action).is_some_and(|spec| {
                matches!(
                    spec.resolution(),
                    ResolutionPolicy::Findings {
                        allow_same_version: true,
                        ..
                    }
                )
            });
            if !allow_same_version || claims.accepted() {
                continue;
            }
            let references = claims
                .findings()
                .iter()
                .filter(|claim| claim.finding().severity() == crate::FindingSeverity::Blocking)
                .map(|claim| claim.reference())
                .collect::<Vec<_>>();
            review_blockers
                .entry((*review_action, *target))
                .or_default()
                .extend(references);
        }

        let active_pairs = current_targets
            .iter()
            .flat_map(|target| {
                declaration()
                    .filter(move |spec| target_matches_spec(spec.target(), *target))
                    .map(move |spec| (spec.action(), *target))
            })
            .collect::<BTreeSet<_>>();

        let mut current_instances = BTreeMap::<(ActionKind, ActionTarget), c::InstanceKey>::new();
        let mut pending_pairs = BTreeSet::<(ActionKind, ActionTarget)>::new();
        for (action, target) in &active_pairs {
            let role_records = role_groups.get(&(*action, *target));
            let effect_records = effect_groups.get(&(*action, *target));
            let attestation_records = attestation_groups.get(&(*action, *target));
            let count = role_records.map_or(0, Vec::len)
                + effect_records.map_or(0, Vec::len)
                + attestation_records.map_or(0, Vec::len);
            let latest_generation = u32::try_from(count).map_err(|_| {
                CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Derive,
                    "action-instance generation is exhausted",
                )
            })?;
            let latest_live = role_records
                .is_some_and(|records| records.iter().any(|record| record.is_live()))
                || effect_records
                    .is_some_and(|records| records.iter().any(|record| record.is_live()));
            let latest_accepted = role_records.is_some_and(|records| {
                records.iter().any(|record| {
                    role_current[&record.assignment().attempt()]
                        && role_generations.get(&record.assignment().attempt())
                            == Some(&latest_generation)
                        && role_acceptance[&record.assignment().attempt()]
                })
            }) || effect_records.is_some_and(|records| {
                records.iter().any(|record| {
                    effect_current[&record.assignment().checkout()]
                        && effect_generations.get(&record.assignment().checkout())
                            == Some(&latest_generation)
                        && effect_acceptance[&record.assignment().checkout()]
                })
            }) || attestation_records.is_some_and(|records| {
                records.iter().any(|(reference, _)| {
                    attestation_current[*reference]
                        && attestation_generations.get(*reference) == Some(&latest_generation)
                        && attestation_acceptance[*reference]
                })
            });
            let needs_new = count == 0
                || (!latest_live
                    && (!latest_accepted || forced_rework.contains_key(&(*action, *target))));
            if needs_new {
                pending_pairs.insert((*action, *target));
            }
            let generation = if count == 0 {
                1
            } else if needs_new {
                u32::try_from(count)
                    .ok()
                    .and_then(|count| count.checked_add(1))
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Derive,
                            "action-instance generation is exhausted",
                        )
                    })?
            } else {
                latest_generation
            };
            current_instances.insert(
                (*action, *target),
                machine_instance_key(project, *action, *target, generation),
            );
        }

        // Accepted actions are immutable history, but their current instance is
        // replaced whenever their exact frozen prerequisite chain no longer
        // matches the newest declaration-derived chain. Iterate to a fixed
        // point so a lower-path rework propagates through every downstream
        // action without a stage-specific branch.
        let mut provisional_role_instances = BTreeMap::new();
        let mut provisional_effect_instances = BTreeMap::new();
        let mut provisional_attestation_instances = BTreeMap::new();
        let mut provisional_owner_instances = BTreeMap::new();
        for ((action, target), records) in &role_groups {
            for record in records {
                let generation = role_generations
                    .get(&record.assignment().attempt())
                    .copied()
                    .ok_or_else(|| corrupt("role history lacks its execution generation"))?;
                let instance = machine_instance_key(project, *action, *target, generation);
                provisional_role_instances.insert(record.assignment().attempt(), instance.clone());
                if role_acceptance[&record.assignment().attempt()] {
                    let owner = PrerequisiteEvidence::from_role_assignment(record.assignment())?;
                    provisional_owner_instances.insert(owner, instance);
                }
            }
        }
        for ((action, target), records) in &effect_groups {
            for record in records {
                let generation = effect_generations
                    .get(&record.assignment().checkout())
                    .copied()
                    .ok_or_else(|| corrupt("effect history lacks its execution generation"))?;
                let instance = machine_instance_key(project, *action, *target, generation);
                provisional_effect_instances
                    .insert(record.assignment().checkout(), instance.clone());
                if effect_acceptance[&record.assignment().checkout()] {
                    let owner = PrerequisiteEvidence::from_effect_assignment(record.assignment())?;
                    provisional_owner_instances.insert(owner, instance);
                }
            }
        }
        for ((action, target), records) in &attestation_groups {
            for (reference, record) in records {
                let generation = attestation_generations
                    .get(*reference)
                    .copied()
                    .ok_or_else(|| corrupt("attestation history lacks its execution generation"))?;
                let instance = machine_instance_key(project, *action, *target, generation);
                provisional_attestation_instances.insert((*reference).clone(), instance.clone());
                if attestation_acceptance[*reference] {
                    let owner = PrerequisiteEvidence::from_attestation_assignment(
                        record.assignment(),
                        CompletionReference::new((*reference).clone()),
                        record.assignment().completion_contract(),
                    )?;
                    provisional_owner_instances.insert(owner, instance);
                }
            }
        }
        let mut consumed_instances = BTreeSet::new();
        let lifecycle_source_is_current = self.basis().is_none_or(|authority| {
            lifecycle_source_matches_current(authority, context.current_source_basis())
        });
        loop {
            consumed_instances.clear();
            for (pair, records) in &role_groups {
                for record in records.iter().copied().filter(|record| {
                    role_current[&record.assignment().attempt()]
                        && (record.is_live() || role_acceptance[&record.assignment().attempt()])
                        && provisional_role_instances
                            .get(&record.assignment().attempt())
                            .is_some_and(|instance| {
                                action_instance_is_current(&current_instances, pair, instance)
                            })
                }) {
                    for prerequisite in record.assignment().evidence().prerequisites() {
                        consumed_instances.insert(
                            provisional_owner_instances
                                .get(prerequisite)
                                .cloned()
                                .ok_or_else(|| {
                                    corrupt("current role has an unknown frozen prerequisite owner")
                                })?,
                        );
                    }
                }
            }
            for (pair, records) in &effect_groups {
                for record in records.iter().copied().filter(|record| {
                    effect_current[&record.assignment().checkout()]
                        && (record.is_live() || effect_acceptance[&record.assignment().checkout()])
                        && provisional_effect_instances
                            .get(&record.assignment().checkout())
                            .is_some_and(|instance| {
                                action_instance_is_current(&current_instances, pair, instance)
                            })
                }) {
                    for prerequisite in record.assignment().evidence().prerequisites() {
                        consumed_instances.insert(
                            provisional_owner_instances
                                .get(prerequisite)
                                .cloned()
                                .ok_or_else(|| {
                                    corrupt(
                                        "current effect has an unknown frozen prerequisite owner",
                                    )
                                })?,
                        );
                    }
                }
            }
            for (pair, records) in &attestation_groups {
                for (_, record) in records.iter().copied().filter(|(reference, _)| {
                    attestation_current[*reference]
                        && attestation_acceptance[*reference]
                        && provisional_attestation_instances
                            .get(*reference)
                            .is_some_and(|instance| {
                                action_instance_is_current(&current_instances, pair, instance)
                            })
                }) {
                    for prerequisite in record.assignment().evidence().prerequisites() {
                        consumed_instances.insert(
                            provisional_owner_instances
                                .get(prerequisite)
                                .cloned()
                                .ok_or_else(|| {
                                    corrupt(
                                        "current attestation has an unknown frozen prerequisite owner",
                                    )
                                })?,
                        );
                    }
                }
            }
            let mut newly_pending = Vec::new();
            for pair in &active_pairs {
                if pending_pairs.contains(pair) {
                    continue;
                }
                let role_records = role_groups.get(pair);
                let effect_records = effect_groups.get(pair);
                let attestation_records = attestation_groups.get(pair);
                if role_records.is_some_and(|records| records.iter().any(|record| record.is_live()))
                    || effect_records
                        .is_some_and(|records| records.iter().any(|record| record.is_live()))
                {
                    continue;
                }
                let role_latest =
                    latest_current_role(role_records.map(Vec::as_slice), &role_current);
                let effect_latest =
                    latest_current_effect(effect_records.map(Vec::as_slice), &effect_current);
                let attestation_latest = latest_current_attestation(
                    attestation_records.map(Vec::as_slice),
                    &attestation_current,
                );
                let exact = if let Some(record) = role_latest {
                    if !role_acceptance[&record.assignment().attempt()] {
                        true
                    } else {
                        match current_prerequisites_and_revisions(
                            self,
                            context,
                            &current_instances,
                            &provisional_role_instances,
                            pair.0,
                            pair.1,
                            role_record_basis(record).map(EvidenceBasis::target_impact_generation),
                        ) {
                            Ok((expected, required_revisions)) => {
                                let frozen = frozen_predecessor_instances(
                                    record.assignment().evidence(),
                                    &provisional_owner_instances,
                                )?;
                                let instance = current_instances.get(pair).ok_or_else(|| {
                                    corrupt("accepted role has no current action instance")
                                })?;
                                let source_is_current =
                                    !source_currentness_required(
                                        lifecycle_source_is_current,
                                        &consumed_instances,
                                        instance,
                                    ) || role_record_basis(record).is_none_or(|basis| {
                                        self.basis().is_some_and(|authority| {
                                            evidence_source_matches_current(
                                                authority,
                                                context.current_source_basis(),
                                                basis,
                                            )
                                        })
                                    });
                                frozen == expected
                                    && assignment_scope_matches_context(
                                        record.assignment().evidence(),
                                        pair.1,
                                        &required_revisions,
                                        context,
                                    )
                                    && source_is_current
                            }
                            Err(error) if prerequisite_is_unavailable(&error) => false,
                            Err(error) => return Err(error),
                        }
                    }
                } else if let Some(record) = effect_latest {
                    if !effect_acceptance[&record.assignment().checkout()] {
                        true
                    } else {
                        match current_prerequisites_and_revisions(
                            self,
                            context,
                            &current_instances,
                            &provisional_role_instances,
                            pair.0,
                            pair.1,
                            Some(
                                record
                                    .assignment()
                                    .evidence()
                                    .basis()
                                    .target_impact_generation(),
                            ),
                        ) {
                            Ok((expected, required_revisions)) => {
                                let frozen = frozen_predecessor_instances(
                                    &AssignmentEvidence::Lifecycle(
                                        record.assignment().evidence().clone(),
                                    ),
                                    &provisional_owner_instances,
                                )?;
                                let instance = current_instances.get(pair).ok_or_else(|| {
                                    corrupt("accepted effect has no current action instance")
                                })?;
                                let source_is_current =
                                    !source_currentness_required(
                                        lifecycle_source_is_current,
                                        &consumed_instances,
                                        instance,
                                    ) || self.basis().is_some_and(|authority| {
                                        evidence_source_matches_current(
                                            authority,
                                            context.current_source_basis(),
                                            effect_record_basis(record),
                                        )
                                    });
                                frozen == expected
                                    && revision_scope_matches(
                                        record.assignment().evidence().basis().revisions(),
                                        &required_revisions,
                                    )
                                    && context.selected_revision(pair.1.revision().path())
                                        == Some(pair.1.revision())
                                    && context.impact_generation_matches(
                                        pair.1.revision().path(),
                                        record
                                            .assignment()
                                            .evidence()
                                            .basis()
                                            .target_impact_generation(),
                                    )
                                    && source_is_current
                            }
                            Err(error) if prerequisite_is_unavailable(&error) => false,
                            Err(error) => return Err(error),
                        }
                    }
                } else if let Some((reference, record)) = attestation_latest {
                    if !attestation_acceptance[reference] {
                        true
                    } else {
                        match current_prerequisites_and_revisions(
                            self,
                            context,
                            &current_instances,
                            &provisional_role_instances,
                            pair.0,
                            pair.1,
                            Some(
                                record
                                    .assignment()
                                    .evidence()
                                    .basis()
                                    .target_impact_generation(),
                            ),
                        ) {
                            Ok((expected, required_revisions)) => {
                                let frozen = frozen_predecessor_instances(
                                    &AssignmentEvidence::Lifecycle(
                                        record.assignment().evidence().clone(),
                                    ),
                                    &provisional_owner_instances,
                                )?;
                                let instance = current_instances.get(pair).ok_or_else(|| {
                                    corrupt("accepted attestation has no current action instance")
                                })?;
                                let source_is_current =
                                    !source_currentness_required(
                                        lifecycle_source_is_current,
                                        &consumed_instances,
                                        instance,
                                    ) || self.basis().is_some_and(|authority| {
                                        attestation_source_matches_current(
                                            authority,
                                            context.current_source_basis(),
                                            record,
                                        )
                                    });
                                frozen == expected
                                    && revision_scope_matches(
                                        record.assignment().evidence().basis().revisions(),
                                        &required_revisions,
                                    )
                                    && context.selected_revision(pair.1.revision().path())
                                        == Some(pair.1.revision())
                                    && context.impact_generation_matches(
                                        pair.1.revision().path(),
                                        record
                                            .assignment()
                                            .evidence()
                                            .basis()
                                            .target_impact_generation(),
                                    )
                                    && source_is_current
                            }
                            Err(error) if prerequisite_is_unavailable(&error) => false,
                            Err(error) => return Err(error),
                        }
                    }
                } else {
                    true
                };
                if !exact {
                    newly_pending.push(*pair);
                }
            }
            if newly_pending.is_empty() {
                break;
            }
            for pair in newly_pending {
                pending_pairs.insert(pair);
                let count = role_groups.get(&pair).map_or(0, Vec::len)
                    + effect_groups.get(&pair).map_or(0, Vec::len)
                    + attestation_groups.get(&pair).map_or(0, Vec::len);
                let generation = u32::try_from(count)
                    .ok()
                    .and_then(|count| count.checked_add(1))
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Derive,
                            "action-instance generation is exhausted",
                        )
                    })?;
                current_instances.insert(
                    pair,
                    machine_instance_key(project, pair.0, pair.1, generation),
                );
            }
        }
        facts.current_instances = current_instances.clone();
        for (pair, findings) in &candidate_rework {
            let instance = current_instances.get(pair).ok_or_else(|| {
                corrupt("candidate retry has no current planning-review instance")
            })?;
            facts
                .rework_findings
                .insert(instance.clone(), findings.clone().into_boxed_slice());
        }

        let mut record_instances = BTreeSet::<c::InstanceKey>::new();
        let mut owner_instances = BTreeMap::<PrerequisiteEvidence, c::InstanceKey>::new();
        for ((action, target), records) in &role_groups {
            for record in records {
                let generation = role_generations
                    .get(&record.assignment().attempt())
                    .copied()
                    .ok_or_else(|| corrupt("role history lacks its execution generation"))?;
                let instance = machine_instance_key(project, *action, *target, generation);
                if !record_instances.insert(instance.clone()) {
                    return Err(corrupt(
                        "completion-provider history produced a duplicate action instance",
                    ));
                }
                facts
                    .role_instances
                    .insert(record.assignment().attempt(), instance.clone());
                insert_action_instance(&mut facts, project, *action, *target, &instance);
                match record.assignment().evidence() {
                    AssignmentEvidence::SourceReview(_) => {
                        let ActionTarget::Finding(finding) = target else {
                            return Err(corrupt(
                                "source-review assignment has a non-finding target",
                            ));
                        };
                        insert_source_review_action_basis(&mut facts, project, &instance, *finding);
                    }
                    AssignmentEvidence::Candidate(_) => {
                        insert_candidate_action_basis(
                            &mut facts, project, context, &instance, *target,
                        )?;
                    }
                    AssignmentEvidence::Lifecycle(package) => {
                        let include_source = source_currentness_required(
                            lifecycle_source_is_current,
                            &consumed_instances,
                            &instance,
                        );
                        insert_action_basis(
                            &mut facts,
                            project,
                            &instance,
                            *target,
                            role_record_basis(record).unwrap_or_else(|| package.basis()),
                            include_source,
                        );
                    }
                }
                if record.is_live() {
                    facts.action_checked_out.insert(c::action_checked_out::Row {
                        instance: instance.clone(),
                    });
                    let attempt =
                        c::AttemptKey(machine_attempt_key(project, record.assignment().attempt()));
                    facts.live_attempt.insert(c::live_attempt::Row {
                        attempt: attempt.clone(),
                        path: machine_revision_key(
                            project,
                            record.assignment().attempt().revision(),
                            matches!(target, ActionTarget::Candidate(_)),
                        ),
                    });
                    match record.assignment().evidence() {
                        AssignmentEvidence::SourceReview(_) => {
                            let ActionTarget::Finding(finding) = target else {
                                return Err(corrupt(
                                    "source-review assignment has a non-finding target",
                                ));
                            };
                            insert_source_review_attempt_basis(
                                &mut facts, project, &attempt, *finding,
                            );
                        }
                        AssignmentEvidence::Candidate(_) => {
                            insert_candidate_attempt_basis(
                                &mut facts, project, context, &attempt, *target,
                            )?;
                        }
                        AssignmentEvidence::Lifecycle(package) => {
                            insert_attempt_basis(
                                &mut facts,
                                project,
                                &attempt,
                                *target,
                                package.basis(),
                            );
                        }
                    }
                    if !role_current[&record.assignment().attempt()] {
                        if record.assignment().contract_is_current() {
                            facts.action_prerequisite_mismatch.insert(
                                c::action_prerequisite_mismatch::Row {
                                    instance: instance.clone(),
                                },
                            );
                        } else {
                            facts.action_return_only.insert(c::action_return_only::Row {
                                instance: instance.clone(),
                            });
                        }
                    }
                }
                if role_acceptance[&record.assignment().attempt()] {
                    let claims = role_record_claims(record)?
                        .ok_or_else(|| corrupt("accepted role record has no completion claims"))?;
                    let owner = PrerequisiteEvidence::from_role_assignment(record.assignment())?;
                    owner_instances.insert(owner.clone(), instance.clone());
                    if role_current[&record.assignment().attempt()] {
                        facts.action_accepted.insert(c::action_accepted::Row {
                            instance: instance.clone(),
                        });
                        if let ActionTarget::Candidate(candidate) = target
                            && claims.candidate_review().is_some()
                        {
                            facts
                                .candidate_acceptance
                                .insert(c::candidate_acceptance::Row {
                                    candidate: machine_candidate_key(project, *candidate),
                                    instance: instance.clone(),
                                });
                        }
                        facts.owners.insert(instance, owner);
                    }
                }
            }
        }
        for ((action, target), records) in &effect_groups {
            for record in records {
                let generation = effect_generations
                    .get(&record.assignment().checkout())
                    .copied()
                    .ok_or_else(|| corrupt("effect history lacks its execution generation"))?;
                let instance = machine_instance_key(project, *action, *target, generation);
                if !record_instances.insert(instance.clone()) {
                    return Err(corrupt(
                        "completion-provider history produced a duplicate action instance",
                    ));
                }
                facts
                    .effect_instances
                    .insert(record.assignment().checkout(), instance.clone());
                insert_action_instance(&mut facts, project, *action, *target, &instance);
                insert_action_basis(
                    &mut facts,
                    project,
                    &instance,
                    *target,
                    effect_record_basis(record),
                    source_currentness_required(
                        lifecycle_source_is_current,
                        &consumed_instances,
                        &instance,
                    ),
                );
                if record.is_live() {
                    facts.action_checked_out.insert(c::action_checked_out::Row {
                        instance: instance.clone(),
                    });
                    facts.live_effect.insert(c::live_effect::Row {
                        instance: instance.clone(),
                        path: machine_revision_key(
                            project,
                            record.assignment().checkout().target(),
                            false,
                        ),
                    });
                    if !effect_current[&record.assignment().checkout()] {
                        if record.assignment().contract_is_current() {
                            facts.action_prerequisite_mismatch.insert(
                                c::action_prerequisite_mismatch::Row {
                                    instance: instance.clone(),
                                },
                            );
                        } else {
                            facts.action_return_only.insert(c::action_return_only::Row {
                                instance: instance.clone(),
                            });
                        }
                    }
                }
                if effect_acceptance[&record.assignment().checkout()] {
                    let owner = PrerequisiteEvidence::from_effect_assignment(record.assignment())?;
                    owner_instances.insert(owner.clone(), instance.clone());
                    if effect_current[&record.assignment().checkout()] {
                        facts.action_accepted.insert(c::action_accepted::Row {
                            instance: instance.clone(),
                        });
                        facts.owners.insert(instance, owner);
                    }
                }
            }
        }
        for ((action, target), records) in &attestation_groups {
            for (reference, record) in records {
                let generation = attestation_generations
                    .get(*reference)
                    .copied()
                    .ok_or_else(|| corrupt("attestation history lacks its execution generation"))?;
                let instance = machine_instance_key(project, *action, *target, generation);
                if !record_instances.insert(instance.clone()) {
                    return Err(corrupt(
                        "completion-provider history produced a duplicate action instance",
                    ));
                }
                facts
                    .attestation_instances
                    .insert((*reference).clone(), instance.clone());
                insert_action_instance(&mut facts, project, *action, *target, &instance);
                insert_attestation_action_basis(
                    &mut facts,
                    project,
                    &instance,
                    record,
                    source_currentness_required(
                        lifecycle_source_is_current,
                        &consumed_instances,
                        &instance,
                    ),
                )?;
                if attestation_acceptance[*reference] {
                    let owner = PrerequisiteEvidence::from_attestation_assignment(
                        record.assignment(),
                        CompletionReference::new((*reference).clone()),
                        record.assignment().completion_contract(),
                    )?;
                    owner_instances.insert(owner.clone(), instance.clone());
                    if attestation_current[*reference] {
                        facts.action_accepted.insert(c::action_accepted::Row {
                            instance: instance.clone(),
                        });
                        facts.owners.insert(instance, owner);
                    }
                }
            }
        }

        for ((action, target), instance) in &current_instances {
            insert_action_instance(&mut facts, project, *action, *target, instance);
            let spec = action_spec(*action).ok_or_else(|| {
                corrupt("current action instance is absent from the active declaration")
            })?;
            if spec.assignment_basis() == AssignmentBasisMode::Lifecycle
                && matches!(self.basis_state(), LifecycleBasisState::Unestablished)
            {
                facts.action_missing_lifecycle_basis.insert(
                    c::action_missing_lifecycle_basis::Row {
                        instance: instance.clone(),
                    },
                );
            }
            if !spec.optional() {
                facts
                    .target_required_action
                    .insert(c::target_required_action::Row {
                        target: machine_target_key(project, *target),
                        instance: instance.clone(),
                    });
            }
            for guard in spec.resolution_guards() {
                facts
                    .action_resolution_guard
                    .insert(c::action_resolution_guard::Row {
                        instance: instance.clone(),
                        project: project_key.clone(),
                        disposition: c::FindingDispositionKey(
                            guard.disposition().canonical_name().to_owned(),
                        ),
                        mode: c::ResolutionModeKey(guard.mode().canonical_name().to_owned()),
                        blocker: c::BlockerKey(guard.blocker().canonical_name().to_owned()),
                    });
            }
            if let ActionTarget::Revision(revision) = target
                && !target_is_nonvacuous(context, *revision)
            {
                facts
                    .action_sparse_descendants
                    .insert(c::action_sparse_descendants::Row {
                        instance: instance.clone(),
                    });
            }
            if let ActionTarget::Finding(finding) = target
                && self.resolutions.contains_key(finding)
            {
                facts.action_prerequisite_unavailable.insert(
                    c::action_prerequisite_unavailable::Row {
                        instance: instance.clone(),
                    },
                );
            }
            let resolved = current_prerequisites_and_revisions(
                self,
                context,
                &current_instances,
                &facts.role_instances,
                *action,
                *target,
                None,
            );
            match resolved {
                Ok((predecessors, required_revisions)) => {
                    facts.required_revisions.insert(
                        instance.clone(),
                        required_revisions.clone().into_boxed_slice(),
                    );
                    if !record_instances.contains(instance) {
                        for predecessor in predecessors {
                            facts
                                .action_prerequisite
                                .insert(c::action_prerequisite::Row {
                                    instance: instance.clone(),
                                    predecessor,
                                });
                        }
                        insert_pending_action_basis(
                            self, &mut facts, project, context, instance, *action, *target,
                        )?;
                    }
                }
                Err(error) if prerequisite_is_unavailable(&error) => {
                    facts.action_prerequisite_unavailable.insert(
                        c::action_prerequisite_unavailable::Row {
                            instance: instance.clone(),
                        },
                    );
                    if record_instances.contains(instance) {
                        facts.action_prerequisite_mismatch.insert(
                            c::action_prerequisite_mismatch::Row {
                                instance: instance.clone(),
                            },
                        );
                    }
                }
                Err(error) => return Err(error),
            }
        }

        let role_instance_map = facts.role_instances.clone();
        let effect_instance_map = facts.effect_instances.clone();
        project_historical_prerequisites(
            self,
            context,
            &current_instances,
            &role_instance_map,
            &effect_instance_map,
            &owner_instances,
            &mut facts,
        )?;
        project_current_targets(
            self,
            project,
            context,
            &current_targets,
            &project_key,
            &mut facts,
        );
        let mut prior_counts = BTreeMap::new();
        for (pair, records) in &role_groups {
            prior_counts.insert(*pair, records.len());
        }
        for (pair, records) in &effect_groups {
            *prior_counts.entry(*pair).or_insert(0) += records.len();
        }
        for (pair, records) in &attestation_groups {
            *prior_counts.entry(*pair).or_insert(0) += records.len();
        }
        project_current_rework_findings(
            self,
            project,
            context,
            CurrentReworkProjection {
                forced: &forced_rework,
                review_blockers: &review_blockers,
                current: &current_instances,
                prior_counts: &prior_counts,
            },
            &mut facts,
        )?;
        project_resolutions(self, project, context, &findings, &mut facts)?;
        Ok(facts)
    }
}

#[derive(Clone, Copy)]
enum CompatibilityExecutionRecord<'a> {
    Role(&'a RoleAttemptRecord),
    ManagedEffect(&'a EffectRecord),
    Attestation(&'a ExecutionReference, &'a AttestationRecord),
}

impl CompatibilityExecutionRecord<'_> {
    fn identity(self) -> CompatibilityExecutionIdentity {
        match self {
            Self::Role(record) => {
                CompatibilityExecutionIdentity::Role(record.assignment().attempt())
            }
            Self::ManagedEffect(record) => {
                CompatibilityExecutionIdentity::ManagedEffect(record.assignment().checkout())
            }
            Self::Attestation(reference, _) => {
                CompatibilityExecutionIdentity::Attestation(reference.clone())
            }
        }
    }

    fn contract_is_current(self) -> bool {
        match self {
            Self::Role(record) => record.assignment().contract_is_current(),
            Self::ManagedEffect(record) => record.assignment().contract_is_current(),
            Self::Attestation(_, record) => {
                known_action_spec(record.assignment().prompt().action()).is_some_and(|spec| {
                    spec.completion_contract() == record.assignment().completion_contract()
                        && spec.target() == record.assignment().target_kind()
                })
            }
        }
    }

    fn fallback_cmp(self, other: Self) -> std::cmp::Ordering {
        self.contract_is_current()
            .cmp(&other.contract_is_current())
            .then_with(|| match (self, other) {
                (Self::Role(left), Self::Role(right)) => left
                    .assignment()
                    .attempt()
                    .cmp(&right.assignment().attempt()),
                (Self::ManagedEffect(left), Self::ManagedEffect(right)) => left
                    .assignment()
                    .checkout()
                    .cmp(&right.assignment().checkout()),
                (Self::Attestation(left, _), Self::Attestation(right, _)) => left.cmp(right),
                (Self::Role(_), Self::ManagedEffect(_)) => std::cmp::Ordering::Less,
                (Self::Role(_), Self::Attestation(_, _)) => std::cmp::Ordering::Less,
                (Self::ManagedEffect(_), Self::Role(_)) => std::cmp::Ordering::Greater,
                (Self::ManagedEffect(_), Self::Attestation(_, _)) => std::cmp::Ordering::Less,
                (Self::Attestation(_, _), Self::Role(_) | Self::ManagedEffect(_)) => {
                    std::cmp::Ordering::Greater
                }
            })
    }
}

type CompletionProviderGenerations = (
    BTreeMap<RoleAttemptPath, u32>,
    BTreeMap<EffectCheckout, u32>,
    BTreeMap<ExecutionReference, u32>,
);

fn completion_provider_generations(
    state: &LifecycleState,
    role_groups: &BTreeMap<(ActionKind, ActionTarget), Vec<&RoleAttemptRecord>>,
    effect_groups: &BTreeMap<(ActionKind, ActionTarget), Vec<&EffectRecord>>,
    attestation_groups: &BTreeMap<
        (ActionKind, ActionTarget),
        Vec<(&ExecutionReference, &AttestationRecord)>,
    >,
) -> Result<CompletionProviderGenerations> {
    let pairs = role_groups
        .keys()
        .chain(effect_groups.keys())
        .chain(attestation_groups.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    let mut role_generations = BTreeMap::new();
    let mut effect_generations = BTreeMap::new();
    let mut attestation_generations = BTreeMap::new();
    for pair in pairs {
        let mut records = role_groups
            .get(&pair)
            .into_iter()
            .flatten()
            .copied()
            .map(CompatibilityExecutionRecord::Role)
            .chain(
                effect_groups
                    .get(&pair)
                    .into_iter()
                    .flatten()
                    .copied()
                    .map(CompatibilityExecutionRecord::ManagedEffect),
            )
            .chain(
                attestation_groups
                    .get(&pair)
                    .into_iter()
                    .flatten()
                    .copied()
                    .map(|(reference, record)| {
                        CompatibilityExecutionRecord::Attestation(reference, record)
                    }),
            )
            .collect::<Vec<_>>();
        records.sort_by(|left, right| {
            let left_reference = state.execution_reference(left.identity());
            let right_reference = state.execution_reference(right.identity());
            match (left_reference, right_reference) {
                (Some(left), Some(right)) => left.opened_at().cmp(&right.opened_at()),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => left.fallback_cmp(*right),
            }
        });
        for (offset, record) in records.into_iter().enumerate() {
            let generation = offset
                .checked_add(1)
                .and_then(|generation| u32::try_from(generation).ok())
                .ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "completion action-instance generation is exhausted",
                    )
                })?;
            match record {
                CompatibilityExecutionRecord::Role(record) => {
                    if role_generations
                        .insert(record.assignment().attempt(), generation)
                        .is_some()
                    {
                        return Err(corrupt("role execution identity is duplicated"));
                    }
                }
                CompatibilityExecutionRecord::ManagedEffect(record) => {
                    if effect_generations
                        .insert(record.assignment().checkout(), generation)
                        .is_some()
                    {
                        return Err(corrupt("effect execution identity is duplicated"));
                    }
                }
                CompatibilityExecutionRecord::Attestation(reference, _) => {
                    if attestation_generations
                        .insert(reference.clone(), generation)
                        .is_some()
                    {
                        return Err(corrupt("attestation execution identity is duplicated"));
                    }
                }
            }
        }
    }
    Ok((
        role_generations,
        effect_generations,
        attestation_generations,
    ))
}

fn latest_current_role<'a>(
    records: Option<&[&'a RoleAttemptRecord]>,
    current: &BTreeMap<RoleAttemptPath, bool>,
) -> Option<&'a RoleAttemptRecord> {
    records.and_then(|records| {
        records
            .iter()
            .rev()
            .copied()
            .find(|record| current[&record.assignment().attempt()])
    })
}

fn latest_current_effect<'a>(
    records: Option<&[&'a EffectRecord]>,
    current: &BTreeMap<EffectCheckout, bool>,
) -> Option<&'a EffectRecord> {
    records.and_then(|records| {
        records
            .iter()
            .rev()
            .copied()
            .find(|record| current[&record.assignment().checkout()])
    })
}

fn latest_current_attestation<'a>(
    records: Option<&[(&'a ExecutionReference, &'a AttestationRecord)]>,
    current: &BTreeMap<ExecutionReference, bool>,
) -> Option<(&'a ExecutionReference, &'a AttestationRecord)> {
    records.and_then(|records| {
        records
            .iter()
            .rev()
            .copied()
            .find(|(reference, _)| current[*reference])
    })
}
