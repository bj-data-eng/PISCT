//! Generic derived-state program for workflow instances.

pisct_state_machine::program! {
    pub mod coordination {
        newtype ProjectKey(String);
        newtype TargetKey(String);
        newtype ActionKey(String);
        newtype InstanceKey(String);
        newtype PathKey(String);
        newtype AttemptKey(String);
        newtype EvidenceKey(String);
        newtype CandidateKey(String);
        newtype FindingKey(String);
        newtype BlockerKey(String);

        // Current authoritative inputs. Immutable historical records are kept
        // by the database adapter and are not mistaken for selected state.
        input relation target_declared(target: TargetKey, project: ProjectKey);
        input relation target_closable(target: TargetKey);
        input relation target_nonvacuous(target: TargetKey);
        input relation target_required_action(target: TargetKey, instance: InstanceKey);
        input relation action_instance(instance: InstanceKey, target: TargetKey, action: ActionKey);
        input relation action_prerequisite(instance: InstanceKey, predecessor: InstanceKey);
        input relation action_prerequisite_mismatch(instance: InstanceKey);
        input relation action_basis(instance: InstanceKey, path: PathKey, revision: u64);
        input relation action_basis_complete(instance: InstanceKey);
        input relation action_accepted(instance: InstanceKey);
        input relation action_rework_required(instance: InstanceKey);
        input relation action_blocked(instance: InstanceKey, blocker: BlockerKey);
        input relation action_checked_out(instance: InstanceKey);
        input relation action_return_only(instance: InstanceKey);
        input relation action_requires_resolved_findings(instance: InstanceKey, project: ProjectKey);

        input relation selected_revision(path: PathKey, revision: u64);
        input relation live_attempt(attempt: AttemptKey, path: PathKey);
        input relation attempt_basis(attempt: AttemptKey, path: PathKey, revision: u64);
        input relation attempt_basis_complete(attempt: AttemptKey);
        input relation live_effect(instance: InstanceKey, path: PathKey);

        input relation evidence_declared(evidence: EvidenceKey);
        input relation evidence_basis(evidence: EvidenceKey, path: PathKey, revision: u64);
        input relation evidence_basis_complete(evidence: EvidenceKey);

        input relation candidate_declared(candidate: CandidateKey, project: ProjectKey);
        input relation candidate_basis(candidate: CandidateKey, path: PathKey, revision: u64);
        input relation candidate_basis_complete(candidate: CandidateKey);
        input relation candidate_review(candidate: CandidateKey, instance: InstanceKey);
        input relation candidate_blocked(candidate: CandidateKey, blocker: BlockerKey);
        input relation candidate_affects(candidate: CandidateKey, path: PathKey);

        input relation blocking_finding(finding: FindingKey, instance: InstanceKey);
        input relation project_blocking_finding(finding: FindingKey, project: ProjectKey);
        input relation resolution_declared(finding: FindingKey);
        input relation resolution_target(finding: FindingKey, target: TargetKey);
        input relation resolution_retry_instance(finding: FindingKey, instance: InstanceKey);
        input relation resolution_waits_for_target(finding: FindingKey);
        input relation finding_dismissed(finding: FindingKey);
        input relation architectural_escalation(finding: FindingKey, project: ProjectKey);
        input relation project_target(project: ProjectKey, target: TargetKey);

        derived relation action_precedes(before: InstanceKey, after: InstanceKey);
        derived relation invalid_action_cycle(instance: InstanceKey);
        derived relation action_has_pending_predecessor(instance: InstanceKey);
        derived relation action_has_blocker(instance: InstanceKey);
        derived relation action_has_basis(instance: InstanceKey);
        derived relation action_stale(instance: InstanceKey);
        derived relation action_invalidated(instance: InstanceKey);
        derived relation unresolved_finding(finding: FindingKey, instance: InstanceKey);
        derived relation unbound_finding(finding: FindingKey, instance: InstanceKey);
        derived relation action_has_open_finding(instance: InstanceKey);
        derived relation action_has_open_resolution(instance: InstanceKey);
        derived relation action_has_unresolved_architectural_review(instance: InstanceKey);
        derived relation action_has_unresolved_project_finding(instance: InstanceKey);
        derived relation action_current_accepted(instance: InstanceKey);
        derived relation action_ready(instance: InstanceKey, target: TargetKey, action: ActionKey);

        derived relation target_incomplete(target: TargetKey);
        derived relation target_closed(target: TargetKey, project: ProjectKey);

        derived relation attempt_basis_current(attempt: AttemptKey, path: PathKey, revision: u64);
        derived relation attempt_has_basis(attempt: AttemptKey);
        derived relation attempt_stale(attempt: AttemptKey);
        derived relation attempt_current(attempt: AttemptKey, path: PathKey);

        derived relation evidence_basis_current(evidence: EvidenceKey, path: PathKey, revision: u64);
        derived relation evidence_has_basis(evidence: EvidenceKey);
        derived relation evidence_stale(evidence: EvidenceKey);
        derived relation evidence_current(evidence: EvidenceKey);

        derived relation resolution_has_target(finding: FindingKey);
        derived relation resolution_has_open_target(finding: FindingKey);
        derived relation finding_resolved(finding: FindingKey);

        derived relation candidate_basis_current(candidate: CandidateKey, path: PathKey, revision: u64);
        derived relation candidate_has_basis(candidate: CandidateKey);
        derived relation candidate_stale(candidate: CandidateKey);
        derived relation candidate_has_live_conflict(candidate: CandidateKey);
        derived relation candidate_has_blocker(candidate: CandidateKey);
        derived relation candidate_current(candidate: CandidateKey);
        derived relation candidate_confirmable(candidate: CandidateKey, project: ProjectKey);

        derived relation unresolved_escalation(finding: FindingKey, project: ProjectKey);
        derived relation project_has_unresolved_escalation(project: ProjectKey);
        derived relation unresolved_project_finding(finding: FindingKey, project: ProjectKey);
        derived relation project_has_unresolved_finding(project: ProjectKey);
        derived relation project_admission_blocking_finding(finding: FindingKey, project: ProjectKey);
        derived relation project_has_admission_blocking_finding(project: ProjectKey);
        derived relation project_complete(project: ProjectKey);

        mod ordering {
            rule direct {
                action_precedes(before, after) :- action_prerequisite(after, before);
            }
            rule transitive {
                action_precedes(before, after)
                    :- action_precedes(before, middle), action_prerequisite(after, middle);
            }
            rule cycle {
                invalid_action_cycle(instance) :- action_precedes(instance, instance);
            }
        }

        mod readiness {
            rule pending_predecessor {
                action_has_pending_predecessor(instance)
                    :- action_prerequisite(instance, predecessor),
                       not action_current_accepted(predecessor);
            }
            rule explicit_blocker {
                action_has_blocker(instance) :- action_blocked(instance, _);
            }
            rule stale_basis {
                action_stale(instance)
                    :- action_basis(instance, path, revision), not selected_revision(path, revision);
            }
            rule has_basis {
                action_has_basis(instance) :- action_basis(instance, _, _);
            }
            rule directly_invalidated {
                action_invalidated(instance) :- action_stale(instance);
            }
            rule prerequisite_mismatch {
                action_invalidated(instance) :- action_prerequisite_mismatch(instance);
            }
            rule rework_invalidates_prior_instance {
                action_invalidated(instance) :- action_rework_required(instance);
            }
            rule prerequisite_invalidated {
                action_invalidated(instance)
                    :- action_prerequisite(instance, predecessor),
                       action_invalidated(predecessor);
            }
            rule open_finding {
                unresolved_finding(finding, instance)
                    :- blocking_finding(finding, instance), not finding_resolved(finding);
            }
            rule unbound_finding {
                unbound_finding(finding, instance)
                    :- blocking_finding(finding, instance),
                       not resolution_declared(finding), not finding_dismissed(finding);
            }
            rule finding_blocks_action {
                action_has_open_finding(instance) :- unbound_finding(_, instance);
            }
            rule open_resolution_blocks_action {
                action_has_open_resolution(instance)
                    :- blocking_finding(finding, instance),
                       resolution_waits_for_target(finding),
                       resolution_has_open_target(finding);
            }
            rule architectural_review_blocks_action {
                action_has_unresolved_architectural_review(instance)
                    :- action_requires_resolved_findings(instance, project),
                       project_has_unresolved_escalation(project);
            }
            rule project_finding_blocks_action {
                action_has_unresolved_project_finding(instance)
                    :- action_requires_resolved_findings(instance, project),
                       project_has_admission_blocking_finding(project);
            }
            rule ready {
                action_ready(instance, target, action)
                    :- action_instance(instance, target, action),
                       not action_current_accepted(instance),
                       action_basis_complete(instance),
                       not action_has_pending_predecessor(instance),
                       not action_has_blocker(instance),
                       not action_invalidated(instance),
                       not action_has_open_finding(instance),
                       not action_has_open_resolution(instance),
                       not action_has_unresolved_architectural_review(instance),
                       not action_has_unresolved_project_finding(instance),
                       not action_checked_out(instance),
                       not action_return_only(instance),
                       not invalid_action_cycle(instance);
            }
            rule current_accepted {
                action_current_accepted(instance)
                    :- action_accepted(instance), action_basis_complete(instance),
                       not action_invalidated(instance),
                       not action_rework_required(instance);
            }
        }

        mod closure {
            rule incomplete {
                target_incomplete(target)
                    :- target_required_action(target, instance),
                       not action_current_accepted(instance);
            }
            rule closed {
                target_closed(target, project)
                    :- target_declared(target, project),
                       target_closable(target),
                       target_nonvacuous(target),
                       not target_incomplete(target);
            }
        }

        mod currentness {
            rule exact_attempt_basis {
                attempt_basis_current(attempt, path, revision)
                    :- attempt_basis(attempt, path, revision), selected_revision(path, revision);
            }
            rule attempt_has_basis {
                attempt_has_basis(attempt) :- attempt_basis(attempt, _, _);
            }
            rule stale_attempt {
                attempt_stale(attempt)
                    :- attempt_basis(attempt, path, revision),
                       not attempt_basis_current(attempt, path, revision);
            }
            rule current_attempt {
                attempt_current(attempt, path)
                    :- live_attempt(attempt, path), attempt_basis_complete(attempt),
                       not attempt_stale(attempt);
            }

            rule exact_evidence_basis {
                evidence_basis_current(evidence, path, revision)
                    :- evidence_basis(evidence, path, revision), selected_revision(path, revision);
            }
            rule evidence_has_basis {
                evidence_has_basis(evidence) :- evidence_basis(evidence, _, _);
            }
            rule stale_evidence {
                evidence_stale(evidence)
                    :- evidence_basis(evidence, path, revision),
                       not evidence_basis_current(evidence, path, revision);
            }
            rule current_evidence {
                evidence_current(evidence)
                    :- evidence_declared(evidence), evidence_basis_complete(evidence),
                       not evidence_stale(evidence);
            }

            rule exact_candidate_basis {
                candidate_basis_current(candidate, path, revision)
                    :- candidate_basis(candidate, path, revision), selected_revision(path, revision);
            }
            rule candidate_has_basis {
                candidate_has_basis(candidate) :- candidate_basis(candidate, _, _);
            }
            rule stale_candidate {
                candidate_stale(candidate)
                    :- candidate_basis(candidate, path, revision),
                       not candidate_basis_current(candidate, path, revision);
            }
            rule current_candidate {
                candidate_current(candidate)
                    :- candidate_declared(candidate, _), candidate_basis_complete(candidate),
                       not candidate_stale(candidate);
            }
        }

        mod confirmation {
            rule live_attempt_conflict {
                candidate_has_live_conflict(candidate)
                    :- candidate_affects(candidate, path), live_attempt(_, path);
            }
            rule live_effect_conflict {
                candidate_has_live_conflict(candidate)
                    :- candidate_affects(candidate, path), live_effect(_, path);
            }
            rule explicit_candidate_blocker {
                candidate_has_blocker(candidate) :- candidate_blocked(candidate, _);
            }
            rule confirmable {
                candidate_confirmable(candidate, project)
                    :- candidate_declared(candidate, project),
                       candidate_review(candidate, review),
                       action_current_accepted(review),
                       candidate_current(candidate),
                       not candidate_has_live_conflict(candidate),
                       not candidate_has_blocker(candidate);
            }
        }

        mod completion {
            rule resolution_has_target {
                resolution_has_target(finding) :- resolution_target(finding, _);
            }
            rule resolution_open_target {
                resolution_has_open_target(finding)
                    :- resolution_target(finding, target), not target_closed(target, _);
            }
            rule dismissed_finding {
                finding_resolved(finding) :- finding_dismissed(finding);
            }
            rule completed_resolution {
                finding_resolved(finding)
                    :- resolution_declared(finding), resolution_has_target(finding),
                       not resolution_has_open_target(finding);
            }
            rule accepted_retry_resolution {
                finding_resolved(finding)
                    :- resolution_declared(finding),
                       resolution_retry_instance(finding, instance),
                       action_accepted(instance);
            }
            rule unresolved_architectural_review {
                unresolved_escalation(finding, project)
                    :- architectural_escalation(finding, project), not finding_resolved(finding);
            }
            rule project_blocked_by_architectural_review {
                project_has_unresolved_escalation(project)
                    :- unresolved_escalation(_, project);
            }
            rule unresolved_project_finding {
                unresolved_project_finding(finding, project)
                    :- project_blocking_finding(finding, project), not finding_resolved(finding);
            }
            rule project_blocked_by_finding {
                project_has_unresolved_finding(project)
                    :- unresolved_project_finding(_, project);
            }
            rule unbound_project_finding_blocks_admission {
                project_admission_blocking_finding(finding, project)
                    :- project_blocking_finding(finding, project),
                       not resolution_declared(finding), not finding_dismissed(finding);
            }
            rule open_non_project_resolution_blocks_admission {
                project_admission_blocking_finding(finding, project)
                    :- project_blocking_finding(finding, project),
                       resolution_target(finding, target), not project_target(project, target),
                       not target_closed(target, _);
            }
            rule project_blocked_from_admission {
                project_has_admission_blocking_finding(project)
                    :- project_admission_blocking_finding(_, project);
            }
            rule complete {
                project_complete(project)
                    :- project_target(project, target), target_closed(target, project),
                       not project_has_unresolved_escalation(project),
                       not project_has_unresolved_finding(project);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::coordination;
    use pisct_state_machine::SourceBasis;

    fn basis(label: &str) -> SourceBasis {
        SourceBasis::from_bytes(label.as_bytes())
    }

    fn instance(value: &str) -> coordination::InstanceKey {
        coordination::InstanceKey(value.to_owned())
    }

    fn target(value: &str) -> coordination::TargetKey {
        coordination::TargetKey(value.to_owned())
    }

    fn action(value: &str) -> coordination::ActionKey {
        coordination::ActionKey(value.to_owned())
    }

    fn path(value: &str) -> coordination::PathKey {
        coordination::PathKey(value.to_owned())
    }

    fn candidate(value: &str) -> coordination::CandidateKey {
        coordination::CandidateKey(value.to_owned())
    }

    fn project(value: &str) -> coordination::ProjectKey {
        coordination::ProjectKey(value.to_owned())
    }

    #[test]
    fn readiness_and_closure_follow_generic_prerequisite_facts() {
        let task = target("P01/I01/S01/C01/T01/V01");
        let implementation = instance("task-implementation");
        let review = instance("task-review");
        let mut snapshot = coordination::Snapshot::new(basis("one"));
        snapshot.insert::<coordination::target_declared::Relation>(
            coordination::target_declared::Row {
                target: task.clone(),
                project: project("P01"),
            },
        );
        snapshot.insert::<coordination::target_closable::Relation>(
            coordination::target_closable::Row {
                target: task.clone(),
            },
        );
        snapshot.insert::<coordination::target_nonvacuous::Relation>(
            coordination::target_nonvacuous::Row {
                target: task.clone(),
            },
        );
        snapshot.insert::<coordination::target_required_action::Relation>(
            coordination::target_required_action::Row {
                target: task.clone(),
                instance: review.clone(),
            },
        );
        for (key, kind) in [
            (implementation.clone(), "task_implementation"),
            (review.clone(), "task_review"),
        ] {
            snapshot.insert::<coordination::action_instance::Relation>(
                coordination::action_instance::Row {
                    instance: key.clone(),
                    target: task.clone(),
                    action: action(kind),
                },
            );
            snapshot.insert::<coordination::action_basis::Relation>(
                coordination::action_basis::Row {
                    instance: key.clone(),
                    path: path("P01/I01/S01/C01/T01"),
                    revision: 1,
                },
            );
            snapshot.insert::<coordination::action_basis_complete::Relation>(
                coordination::action_basis_complete::Row { instance: key },
            );
        }
        snapshot.insert::<coordination::selected_revision::Relation>(
            coordination::selected_revision::Row {
                path: path("P01/I01/S01/C01/T01"),
                revision: 1,
            },
        );
        snapshot.insert::<coordination::action_prerequisite::Relation>(
            coordination::action_prerequisite::Row {
                instance: review.clone(),
                predecessor: implementation.clone(),
            },
        );

        let mut machine = coordination::Machine::from_snapshot(snapshot).unwrap();
        assert_eq!(
            machine
                .query::<coordination::action_ready::Relation>(
                    &coordination::action_ready::Pattern::default()
                )
                .unwrap(),
            vec![coordination::action_ready::Row {
                instance: implementation.clone(),
                target: task.clone(),
                action: action("task_implementation"),
            }]
        );
        assert!(
            !machine
                .query::<coordination::target_closed::Relation>(
                    &coordination::target_closed::Pattern::default()
                )
                .unwrap()
                .iter()
                .any(|row| row.target == task)
        );

        let mut delta = coordination::Delta::between(basis("one"), basis("two"));
        delta.insert::<coordination::action_accepted::Relation>(
            coordination::action_accepted::Row {
                instance: implementation,
            },
        );
        machine.apply(delta).unwrap();
        assert_eq!(
            machine
                .query::<coordination::action_ready::Relation>(
                    &coordination::action_ready::Pattern::default()
                )
                .unwrap()
                .as_slice(),
            &[coordination::action_ready::Row {
                instance: review.clone(),
                target: task.clone(),
                action: action("task_review"),
            }]
        );

        let mut delta = coordination::Delta::between(basis("two"), basis("three"));
        delta.insert::<coordination::action_accepted::Relation>(
            coordination::action_accepted::Row { instance: review },
        );
        machine.apply(delta).unwrap();
        assert_eq!(
            machine
                .query::<coordination::target_closed::Relation>(
                    &coordination::target_closed::Pattern::default()
                )
                .unwrap(),
            vec![coordination::target_closed::Row {
                target: task,
                project: project("P01"),
            }]
        );
    }

    #[test]
    fn confirmation_is_affected_scope_current_and_quiescent() {
        let plan = candidate("candidate-2");
        let review = instance("planning-review");
        let affected = path("P01/I01/S01/C01/T01");
        let unrelated = path("P01/I02/S01/C01/T01");
        let mut snapshot = coordination::Snapshot::new(basis("candidate"));
        snapshot.insert::<coordination::candidate_declared::Relation>(
            coordination::candidate_declared::Row {
                candidate: plan.clone(),
                project: project("P01"),
            },
        );
        snapshot.insert::<coordination::candidate_basis::Relation>(
            coordination::candidate_basis::Row {
                candidate: plan.clone(),
                path: affected.clone(),
                revision: 1,
            },
        );
        snapshot.insert::<coordination::candidate_basis_complete::Relation>(
            coordination::candidate_basis_complete::Row {
                candidate: plan.clone(),
            },
        );
        snapshot.insert::<coordination::selected_revision::Relation>(
            coordination::selected_revision::Row {
                path: affected.clone(),
                revision: 1,
            },
        );
        snapshot.insert::<coordination::candidate_affects::Relation>(
            coordination::candidate_affects::Row {
                candidate: plan.clone(),
                path: affected.clone(),
            },
        );
        snapshot.insert::<coordination::candidate_review::Relation>(
            coordination::candidate_review::Row {
                candidate: plan.clone(),
                instance: review.clone(),
            },
        );
        snapshot.insert::<coordination::action_accepted::Relation>(
            coordination::action_accepted::Row { instance: review },
        );
        snapshot.insert::<coordination::action_basis_complete::Relation>(
            coordination::action_basis_complete::Row {
                instance: instance("planning-review"),
            },
        );
        snapshot.insert::<coordination::live_attempt::Relation>(coordination::live_attempt::Row {
            attempt: coordination::AttemptKey("unrelated-worker".to_owned()),
            path: unrelated,
        });

        let mut machine = coordination::Machine::from_snapshot(snapshot).unwrap();
        assert_eq!(
            machine
                .query::<coordination::candidate_confirmable::Relation>(
                    &coordination::candidate_confirmable::Pattern::default()
                )
                .unwrap(),
            vec![coordination::candidate_confirmable::Row {
                candidate: plan.clone(),
                project: project("P01"),
            }]
        );

        let mut delta = coordination::Delta::between(basis("candidate"), basis("conflict"));
        delta.insert::<coordination::live_attempt::Relation>(coordination::live_attempt::Row {
            attempt: coordination::AttemptKey("affected-worker".to_owned()),
            path: affected,
        });
        machine.apply(delta).unwrap();
        assert!(
            machine
                .query::<coordination::candidate_confirmable::Relation>(
                    &coordination::candidate_confirmable::Pattern::default()
                )
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn completion_is_withdrawn_while_architectural_escalation_is_unresolved() {
        let publication = instance("project-publication");
        let target = target("P01/V01");
        let finding = coordination::FindingKey("architectural-review-1".to_owned());
        let project = project("P01");
        let mut snapshot = coordination::Snapshot::new(basis("published"));
        snapshot.insert::<coordination::target_declared::Relation>(
            coordination::target_declared::Row {
                target: target.clone(),
                project: project.clone(),
            },
        );
        snapshot.insert::<coordination::target_closable::Relation>(
            coordination::target_closable::Row {
                target: target.clone(),
            },
        );
        snapshot.insert::<coordination::target_nonvacuous::Relation>(
            coordination::target_nonvacuous::Row {
                target: target.clone(),
            },
        );
        snapshot.insert::<coordination::project_target::Relation>(
            coordination::project_target::Row {
                project: project.clone(),
                target: target.clone(),
            },
        );
        snapshot.insert::<coordination::target_required_action::Relation>(
            coordination::target_required_action::Row {
                target: target.clone(),
                instance: publication.clone(),
            },
        );
        snapshot.insert::<coordination::action_instance::Relation>(
            coordination::action_instance::Row {
                instance: publication.clone(),
                target,
                action: action("project_publication"),
            },
        );
        snapshot.insert::<coordination::action_basis_complete::Relation>(
            coordination::action_basis_complete::Row {
                instance: publication.clone(),
            },
        );
        snapshot.insert::<coordination::action_accepted::Relation>(
            coordination::action_accepted::Row {
                instance: publication,
            },
        );
        snapshot.insert::<coordination::architectural_escalation::Relation>(
            coordination::architectural_escalation::Row {
                finding: finding.clone(),
                project: project.clone(),
            },
        );
        let mut machine = coordination::Machine::from_snapshot(snapshot).unwrap();
        assert!(
            machine
                .query::<coordination::project_complete::Relation>(
                    &coordination::project_complete::Pattern::default()
                )
                .unwrap()
                .is_empty()
        );

        let mut delta = coordination::Delta::between(basis("published"), basis("resolved"));
        delta.insert::<coordination::finding_dismissed::Relation>(
            coordination::finding_dismissed::Row { finding },
        );
        machine.apply(delta).unwrap();
        assert_eq!(
            machine
                .query::<coordination::project_complete::Relation>(
                    &coordination::project_complete::Pattern::default()
                )
                .unwrap(),
            vec![coordination::project_complete::Row { project }]
        );
    }

    #[test]
    fn initial_candidate_uses_an_explicit_complete_empty_basis() {
        let candidate = candidate("initial");
        let project = project("P01");
        let mut snapshot = coordination::Snapshot::new(basis("initial"));
        snapshot.insert::<coordination::candidate_declared::Relation>(
            coordination::candidate_declared::Row {
                candidate: candidate.clone(),
                project,
            },
        );
        snapshot.insert::<coordination::candidate_basis_complete::Relation>(
            coordination::candidate_basis_complete::Row {
                candidate: candidate.clone(),
            },
        );
        let machine = coordination::Machine::from_snapshot(snapshot).unwrap();
        assert_eq!(
            machine
                .query::<coordination::candidate_current::Relation>(
                    &coordination::candidate_current::Pattern::default()
                )
                .unwrap(),
            vec![coordination::candidate_current::Row { candidate }]
        );
    }
}
