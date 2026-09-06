use super::*;
use super::{facts::*, helpers::*, keys::*};
use crate::lifecycle::{
    context::{assignment_scope_matches_context, assignment_source_planes, revision_scope_matches},
    state::dispatch::target_revision_of_kind,
};

pub(in crate::lifecycle) fn insert_action_instance(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    action: ActionKind,
    target: ActionTarget,
    instance: &crate::program::coordination::InstanceKey,
) {
    use crate::program::coordination as c;
    facts.action_instance.insert(c::action_instance::Row {
        instance: instance.clone(),
        target: machine_target_key(project, target),
        action: c::ActionKey(machine_action_name(action)),
    });
}

pub(in crate::lifecycle) fn candidate_basis_is_current(
    context: &LifecycleContext,
    candidate: CandidateReference,
) -> bool {
    context
        .candidate()
        .is_some_and(|current| current.candidate() == candidate)
        || context
            .planning_reviews()
            .iter()
            .any(|(generation, attempt)| {
                *generation == candidate.revision()
                    && attempt.revision().path() == PlanningPath::Project(candidate.project())
            })
}

pub(in crate::lifecycle) fn insert_candidate_action_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    instance: &crate::program::coordination::InstanceKey,
    target: ActionTarget,
) -> Result<()> {
    use crate::program::coordination as c;
    let ActionTarget::Candidate(candidate) = target else {
        return Err(corrupt(
            "basis-free role assignment is not a candidate review",
        ));
    };
    if !candidate_basis_is_current(context, candidate) {
        return Ok(());
    }
    let revision = target.revision();
    let current_candidate = context
        .candidate()
        .is_some_and(|current| current.candidate() == candidate);
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path: if current_candidate {
            machine_revision_key(project, revision, true)
        } else {
            machine_planning_review_basis_key(project, candidate)
        },
        revision: u64::from(revision.version().get()),
    });
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
    Ok(())
}

pub(in crate::lifecycle) fn insert_candidate_attempt_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    attempt: &crate::program::coordination::AttemptKey,
    target: ActionTarget,
) -> Result<()> {
    use crate::program::coordination as c;
    let ActionTarget::Candidate(candidate) = target else {
        return Err(corrupt("basis-free attempt is not a candidate review"));
    };
    if !candidate_basis_is_current(context, candidate) {
        return Ok(());
    }
    let revision = target.revision();
    let current_candidate = context
        .candidate()
        .is_some_and(|current| current.candidate() == candidate);
    facts.attempt_basis.insert(c::attempt_basis::Row {
        attempt: attempt.clone(),
        path: if current_candidate {
            machine_revision_key(project, revision, true)
        } else {
            machine_planning_review_basis_key(project, candidate)
        },
        revision: u64::from(revision.version().get()),
    });
    facts
        .attempt_basis_complete
        .insert(c::attempt_basis_complete::Row {
            attempt: attempt.clone(),
        });
    Ok(())
}

pub(in crate::lifecycle) fn insert_source_review_action_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    instance: &crate::program::coordination::InstanceKey,
    finding: FindingReference,
) {
    use crate::program::coordination as c;
    let path = machine_source_review_basis_key(project, finding.review());
    facts.selected_revision.insert(c::selected_revision::Row {
        path: path.clone(),
        revision: 1,
    });
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path,
        revision: 1,
    });
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
}

pub(in crate::lifecycle) fn insert_source_review_attempt_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    attempt: &crate::program::coordination::AttemptKey,
    finding: FindingReference,
) {
    use crate::program::coordination as c;
    let path = machine_source_review_basis_key(project, finding.review());
    facts.selected_revision.insert(c::selected_revision::Row {
        path: path.clone(),
        revision: 1,
    });
    facts.attempt_basis.insert(c::attempt_basis::Row {
        attempt: attempt.clone(),
        path,
        revision: 1,
    });
    facts
        .attempt_basis_complete
        .insert(c::attempt_basis_complete::Row {
            attempt: attempt.clone(),
        });
}

pub(in crate::lifecycle) fn selected_ancestor_revisions(
    context: &LifecycleContext,
    target: RevisionPath,
) -> Vec<RevisionPath> {
    let mut revisions = vec![target];
    let mut parent = target.path().parent();
    while let Some(path) = parent {
        if let Some(revision) = context.selected_revision(path) {
            revisions.push(revision);
        }
        parent = path.parent();
    }
    revisions
}

pub(in crate::lifecycle) fn current_prerequisites_and_revisions(
    state: &LifecycleState,
    context: &LifecycleContext,
    current: &BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    role_instances: &BTreeMap<RoleAttemptPath, crate::program::coordination::InstanceKey>,
    action: ActionKind,
    target: ActionTarget,
    compatibility_generation: Option<ProjectRevision>,
) -> Result<(
    Vec<crate::program::coordination::InstanceKey>,
    Vec<RevisionPath>,
)> {
    let spec = action_spec(action)
        .ok_or_else(|| invalid_transition(Phase::Derive, "action is not active"))?;
    let mut predecessors = Vec::new();
    let mut revisions = selected_ancestor_revisions(context, target.revision());
    if spec.target() == TargetKind::Finding {
        let ActionTarget::Finding(finding) = target else {
            return Err(corrupt("finding action has a non-finding target"));
        };
        let _instance = role_instances.get(&finding.review()).ok_or_else(|| {
            invalid(
                Phase::Derive,
                "adjudication source review attempt is missing",
            )
        })?;
        let evidence = state
            .findings()?
            .get(&finding)
            .cloned()
            .ok_or_else(|| invalid(Phase::Derive, "adjudication finding is missing"))?;
        // The source review is immutable provenance, not an accepted
        // prerequisite: changes-requested is precisely what creates the
        // adjudicable finding.
        revisions.extend(selected_ancestor_revisions(
            context,
            finding.review().revision(),
        ));
        revisions.extend(selected_ancestor_revisions(context, evidence.subject()));
    } else {
        for requirement in spec.prerequisites() {
            if requirement.scope() == PrerequisiteScope::SelectedPlanning {
                let generation = compatibility_generation
                    .filter(|generation| {
                        context.impact_generation_matches(target.revision().path(), *generation)
                    })
                    .or_else(|| context.impact_generation(target.revision().path()));
                let review = generation
                    .and_then(|generation| context.planning_review_for_generation(generation))
                    .ok_or_else(|| {
                        invalid(Phase::Derive, "selected planning review is unavailable")
                    })?;
                let instance = role_instances.get(&review).ok_or_else(|| {
                    invalid(
                        Phase::Derive,
                        "selected planning review action instance is missing",
                    )
                })?;
                let record = state.role_attempts.get(&review).ok_or_else(|| {
                    invalid(Phase::Derive, "selected planning review record is missing")
                })?;
                if !role_submission_semantically_accepted(
                    record.assignment().completion_contract(),
                    record.submission(),
                )? {
                    return Err(invalid_transition(
                        Phase::Derive,
                        "selected planning review is not accepted",
                    ));
                }
                predecessors.push(instance.clone());
                continue;
            }
            let targets = match requirement.scope() {
                PrerequisiteScope::SelectedPlanning => unreachable!(
                    "selected planning is handled through its exact historical attempt"
                ),
                PrerequisiteScope::SameTarget => vec![target],
                PrerequisiteScope::Descendants(kind) => {
                    let values = context
                        .selected()
                        .iter()
                        .copied()
                        .filter(|revision| {
                            kind.matches(revision.path().kind())
                                && revision.path().is_descendant_of(target.revision().path())
                        })
                        .map(ActionTarget::Revision)
                        .collect::<Vec<_>>();
                    if values.is_empty() {
                        return Err(invalid_transition(
                            Phase::Derive,
                            "required descendant set is sparse",
                        ));
                    }
                    values
                }
                PrerequisiteScope::Dependencies(kind) => {
                    let Some(anchor) = target_revision_of_kind(context, target.revision(), kind)
                    else {
                        return Err(invalid(Phase::Derive, "dependency anchor is missing"));
                    };
                    context
                        .dependencies()
                        .iter()
                        .filter(|dependency| dependency.dependent() == anchor)
                        .map(|dependency| ActionTarget::Revision(dependency.predecessor()))
                        .collect()
                }
            };
            for predecessor_target in targets {
                let predecessor = current
                    .get(&(requirement.action(), predecessor_target))
                    .ok_or_else(|| {
                        invalid(Phase::Derive, "required current prerequisite is missing")
                    })?;
                predecessors.push(predecessor.clone());
                let (_, predecessor_revisions) = current_prerequisites_and_revisions(
                    state,
                    context,
                    current,
                    role_instances,
                    requirement.action(),
                    predecessor_target,
                    compatibility_generation,
                )?;
                revisions.extend(predecessor_revisions);
            }
        }
    }
    predecessors.sort();
    predecessors.dedup();
    revisions.sort_by_key(|revision| revision.path());
    revisions.dedup_by_key(|revision| revision.path());
    Ok((predecessors, revisions))
}

pub(in crate::lifecycle) fn prerequisite_is_unavailable(error: &CoreError) -> bool {
    matches!(
        error.kind(),
        ErrorKind::InvalidInput | ErrorKind::InvalidTransition | ErrorKind::NotFound
    )
}

pub(in crate::lifecycle) fn insert_pending_action_basis(
    state: &LifecycleState,
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    instance: &crate::program::coordination::InstanceKey,
    action: ActionKind,
    target: ActionTarget,
) -> Result<()> {
    use crate::program::coordination as c;
    if matches!(
        action_spec(action).map(|spec| spec.assignment_basis()),
        Some(AssignmentBasisMode::SourceReview)
    ) {
        let ActionTarget::Finding(finding) = target else {
            return Err(corrupt("source-review action has a non-finding target"));
        };
        insert_source_review_action_basis(facts, project, instance, finding);
        return Ok(());
    }
    if matches!(target, ActionTarget::Candidate(_)) {
        return insert_candidate_action_basis(facts, project, context, instance, target);
    }
    let Some(authority) = state.basis() else {
        return Ok(());
    };
    let target_revision = target.revision();
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path: machine_revision_key(project, target_revision, false),
        revision: u64::from(target_revision.version().get()),
    });
    let generation = context
        .impact_generation(target.revision().path())
        .ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "pending action lacks its target planning-impact generation",
            )
        })?;
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path: machine_impact_key(project, target.revision().path()),
        revision: u64::from(generation.get()),
    });
    for (kind, value) in [
        ("check", authority.check_policy().as_str()),
        ("toolchain", authority.toolchain().as_str()),
        ("configuration", authority.configuration().as_str()),
    ] {
        facts.action_basis.insert(c::action_basis::Row {
            instance: instance.clone(),
            path: machine_basis_key(project, kind, value),
            revision: 1,
        });
    }
    let required_revisions = facts
        .required_revisions
        .get(instance)
        .ok_or_else(|| corrupt("pending action lacks required revision evidence"))?
        .clone();
    let mut target_scopes = Vec::new();
    for revision in &required_revisions {
        target_scopes.extend(
            context
                .git_scopes_for(revision.path())
                .ok_or_else(|| {
                    invalid_transition(
                        Phase::Derive,
                        "pending action lacks required authored Git scopes",
                    )
                })?
                .iter()
                .cloned(),
        );
    }
    target_scopes.sort();
    target_scopes.dedup();
    let (implementation, finalization) =
        assignment_source_planes(authority, context.current_source_basis());
    for source in implementation.subset(&target_scopes)?.revisions() {
        facts.action_basis.insert(c::action_basis::Row {
            instance: instance.clone(),
            path: machine_source_scope_key(project, "implementation", source.scope()),
            revision: source.repository_revision().get(),
        });
    }
    if let Some(finalization) = finalization {
        for source in finalization.subset(&target_scopes)?.revisions() {
            facts.action_basis.insert(c::action_basis::Row {
                instance: instance.clone(),
                path: machine_source_scope_key(project, "finalization", source.scope()),
                revision: source.repository_revision().get(),
            });
        }
    }
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
    Ok(())
}

pub(in crate::lifecycle) fn frozen_predecessor_instances(
    evidence: &AssignmentEvidence,
    owner_instances: &BTreeMap<PrerequisiteEvidence, crate::program::coordination::InstanceKey>,
) -> Result<Vec<crate::program::coordination::InstanceKey>> {
    let mut instances = evidence
        .prerequisites()
        .iter()
        .map(|receipt| {
            owner_instances
                .get(receipt)
                .cloned()
                .ok_or_else(|| corrupt("frozen assignment prerequisite owner is missing"))
        })
        .collect::<Result<Vec<_>>>()?;
    instances.sort();
    instances.dedup();
    Ok(instances)
}

pub(in crate::lifecycle) fn project_historical_prerequisites(
    state: &LifecycleState,
    context: &LifecycleContext,
    current: &BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    role_instances: &BTreeMap<RoleAttemptPath, crate::program::coordination::InstanceKey>,
    effect_instances: &BTreeMap<EffectCheckout, crate::program::coordination::InstanceKey>,
    owner_instances: &BTreeMap<PrerequisiteEvidence, crate::program::coordination::InstanceKey>,
    facts: &mut LifecycleMachineFacts,
) -> Result<()> {
    use crate::program::coordination as c;
    for record in state.role_attempts.values() {
        let instance = role_instances
            .get(&record.assignment().attempt())
            .ok_or_else(|| corrupt("role record instance mapping is missing"))?;
        let frozen = frozen_predecessor_instances(record.assignment().evidence(), owner_instances)?;
        for predecessor in &frozen {
            facts
                .action_prerequisite
                .insert(c::action_prerequisite::Row {
                    instance: instance.clone(),
                    predecessor: predecessor.clone(),
                });
        }
        if role_submission_semantically_accepted(
            record.assignment().completion_contract(),
            record.submission(),
        )? || record.is_live()
        {
            let expected = current_prerequisites_and_revisions(
                state,
                context,
                current,
                role_instances,
                record.assignment().action(),
                record.assignment().target(),
                role_record_basis(record).map(EvidenceBasis::target_impact_generation),
            );
            let exact = match expected {
                Ok((expected_instances, expected_revisions)) => {
                    frozen == expected_instances
                        && assignment_scope_matches_context(
                            record.assignment().evidence(),
                            record.assignment().target(),
                            &expected_revisions,
                            context,
                        )
                }
                Err(error) if prerequisite_is_unavailable(&error) => false,
                Err(error) => return Err(error),
            };
            if !exact {
                facts
                    .action_prerequisite_mismatch
                    .insert(c::action_prerequisite_mismatch::Row {
                        instance: instance.clone(),
                    });
            }
        }
    }
    for record in state.effects.values() {
        let instance = effect_instances
            .get(&record.assignment().checkout())
            .ok_or_else(|| corrupt("effect record instance mapping is missing"))?;
        let evidence = AssignmentEvidence::Lifecycle(record.assignment().evidence().clone());
        let frozen = frozen_predecessor_instances(&evidence, owner_instances)?;
        for predecessor in &frozen {
            facts
                .action_prerequisite
                .insert(c::action_prerequisite::Row {
                    instance: instance.clone(),
                    predecessor: predecessor.clone(),
                });
        }
        if effect_submission_semantically_accepted(
            record.assignment().completion_contract(),
            record.submission(),
        )? || record.is_live()
        {
            let target = ActionTarget::Revision(record.assignment().checkout().target());
            let expected = current_prerequisites_and_revisions(
                state,
                context,
                current,
                role_instances,
                record.assignment().action(),
                target,
                Some(
                    record
                        .assignment()
                        .evidence()
                        .basis()
                        .target_impact_generation(),
                ),
            );
            let exact = match expected {
                Ok((expected_instances, expected_revisions)) => {
                    frozen == expected_instances
                        && revision_scope_matches(
                            record.assignment().evidence().basis().revisions(),
                            &expected_revisions,
                        )
                        && context.selected_revision(target.revision().path())
                            == Some(target.revision())
                        && context.impact_generation_matches(
                            target.revision().path(),
                            record
                                .assignment()
                                .evidence()
                                .basis()
                                .target_impact_generation(),
                        )
                }
                Err(error) if prerequisite_is_unavailable(&error) => false,
                Err(error) => return Err(error),
            };
            if !exact {
                facts
                    .action_prerequisite_mismatch
                    .insert(c::action_prerequisite_mismatch::Row {
                        instance: instance.clone(),
                    });
            }
        }
    }
    for (reference, record) in &state.attestations {
        let instance = facts
            .attestation_instances
            .get(reference)
            .cloned()
            .ok_or_else(|| corrupt("attestation record instance mapping is missing"))?;
        let evidence = AssignmentEvidence::Lifecycle(record.assignment().evidence().clone());
        let frozen = frozen_predecessor_instances(&evidence, owner_instances)?;
        for predecessor in &frozen {
            facts
                .action_prerequisite
                .insert(c::action_prerequisite::Row {
                    instance: instance.clone(),
                    predecessor: predecessor.clone(),
                });
        }
        if attestation_record_semantically_accepted(record)? {
            let target = record.assignment().prompt().target();
            let expected = current_prerequisites_and_revisions(
                state,
                context,
                current,
                role_instances,
                record.assignment().prompt().action(),
                target,
                Some(
                    record
                        .assignment()
                        .evidence()
                        .basis()
                        .target_impact_generation(),
                ),
            );
            let exact = match expected {
                Ok((expected_instances, expected_revisions)) => {
                    frozen == expected_instances
                        && revision_scope_matches(
                            record.assignment().evidence().basis().revisions(),
                            &expected_revisions,
                        )
                        && context.selected_revision(target.revision().path())
                            == Some(target.revision())
                        && context.impact_generation_matches(
                            target.revision().path(),
                            record
                                .assignment()
                                .evidence()
                                .basis()
                                .target_impact_generation(),
                        )
                }
                Err(error) if prerequisite_is_unavailable(&error) => false,
                Err(error) => return Err(error),
            };
            if !exact {
                facts
                    .action_prerequisite_mismatch
                    .insert(c::action_prerequisite_mismatch::Row { instance });
            }
        }
    }
    Ok(())
}

pub(in crate::lifecycle) fn project_current_targets(
    _state: &LifecycleState,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    targets: &BTreeSet<ActionTarget>,
    project_key: &crate::program::coordination::ProjectKey,
    facts: &mut LifecycleMachineFacts,
) {
    use crate::program::coordination as c;
    for target in targets {
        let key = machine_target_key(project, *target);
        facts.target_declared.insert(c::target_declared::Row {
            target: key.clone(),
            project: project_key.clone(),
        });
        if let ActionTarget::Revision(revision) = target {
            if facts
                .target_required_action
                .iter()
                .any(|row| row.target == key)
            {
                facts.target_closable.insert(c::target_closable::Row {
                    target: key.clone(),
                });
            }
            if target_is_nonvacuous(context, *revision) {
                facts.target_nonvacuous.insert(c::target_nonvacuous::Row {
                    target: key.clone(),
                });
            }
            if revision.path().kind() == EntityKind::Project {
                facts.project_target.insert(c::project_target::Row {
                    project: project_key.clone(),
                    target: key,
                });
            }
        }
    }
}

pub(in crate::lifecycle) struct CurrentReworkProjection<'a> {
    pub(in crate::lifecycle) forced:
        &'a BTreeMap<(ActionKind, ActionTarget), Vec<FindingReference>>,
    pub(in crate::lifecycle) review_blockers:
        &'a BTreeMap<(ActionKind, ActionTarget), Vec<FindingReference>>,
    pub(in crate::lifecycle) current:
        &'a BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    pub(in crate::lifecycle) prior_counts: &'a BTreeMap<(ActionKind, ActionTarget), usize>,
}

pub(in crate::lifecycle) fn project_current_rework_findings(
    state: &LifecycleState,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    projection: CurrentReworkProjection<'_>,
    facts: &mut LifecycleMachineFacts,
) -> Result<()> {
    use crate::program::coordination as c;
    for (pair, findings) in projection.forced {
        let current_instance = projection
            .current
            .get(pair)
            .ok_or_else(|| corrupt("rework target has no current action instance"))?;
        facts.rework_findings.insert(
            current_instance.clone(),
            findings.clone().into_boxed_slice(),
        );
        let prior_count = projection.prior_counts.get(pair).copied().unwrap_or(0);
        if prior_count > 0 {
            let prior = machine_instance_key(
                project,
                pair.0,
                pair.1,
                u32::try_from(prior_count).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "rework generation overflow",
                    )
                })?,
            );
            facts
                .action_rework_required
                .insert(c::action_rework_required::Row { instance: prior });
        }
    }
    for (pair, findings) in projection.review_blockers {
        let current_instance = projection
            .current
            .get(pair)
            .ok_or_else(|| corrupt("review retry has no current action instance"))?;
        for finding in findings {
            facts.blocking_finding.insert(c::blocking_finding::Row {
                finding: machine_finding_key(project, *finding),
                instance: current_instance.clone(),
            });
        }
    }
    let project_key = c::ProjectKey(format!("{}/{}", project.workspace(), project.project()));
    for record in state.role_attempts.values() {
        let candidate_is_retired = match record.assignment().target() {
            ActionTarget::Candidate(candidate) => !candidate_basis_is_current(context, candidate),
            ActionTarget::Revision(_) | ActionTarget::Finding(_) => false,
        };
        let Some(claims) = role_record_claims(record)? else {
            continue;
        };
        if !candidate_is_retired && state.role_assignment_is_actionable(record.assignment())? {
            let disposition = action_spec(record.assignment().action()).and_then(|spec| match spec
                .resolution()
            {
                ResolutionPolicy::Findings { disposition, .. } => Some(disposition),
                ResolutionPolicy::None | ResolutionPolicy::Adjudication => None,
            });
            if let Some(disposition) = disposition {
                for finding in claims
                    .findings()
                    .iter()
                    .filter(|claim| claim.finding().severity() == crate::FindingSeverity::Blocking)
                    .filter(|claim| {
                        !state
                            .resolutions
                            .get(&claim.reference())
                            .is_some_and(|resolution| {
                                resolution.kind() == ResolutionKind::SameVersionRetry
                                    && matches!(
                                        record.assignment().target(),
                                        ActionTarget::Revision(_)
                                    )
                                    && declaration_rework_entry(
                                        record.assignment().action(),
                                        claim.finding().subject(),
                                    )
                                    .is_err()
                            })
                    })
                {
                    facts.project_finding.insert(c::project_finding::Row {
                        finding: machine_finding_key(project, finding.reference()),
                        project: project_key.clone(),
                        disposition: c::FindingDispositionKey(
                            disposition.canonical_name().to_owned(),
                        ),
                    });
                }
            }
        }
        if state.role_assignment_is_actionable(record.assignment())?
            && let Some(CompletionFindingDisposition::Dismiss(finding)) =
                claims.finding_disposition()
        {
            facts.finding_dismissed.insert(c::finding_dismissed::Row {
                finding: machine_finding_key(project, finding),
            });
        }
    }
    Ok(())
}
