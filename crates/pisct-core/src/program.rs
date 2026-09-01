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
        input relation target_required_action(target: TargetKey, instance: InstanceKey);
        input relation action_instance(instance: InstanceKey, target: TargetKey, action: ActionKey);
        input relation action_prerequisite(instance: InstanceKey, predecessor: InstanceKey);
        input relation action_basis(instance: InstanceKey, path: PathKey, revision: u64);
        input relation action_accepted(instance: InstanceKey);
        input relation action_blocked(instance: InstanceKey, blocker: BlockerKey);
        input relation action_checked_out(instance: InstanceKey);
        input relation action_return_only(instance: InstanceKey);

        input relation selected_revision(path: PathKey, revision: u64);
        input relation live_attempt(attempt: AttemptKey, path: PathKey);
        input relation attempt_basis(attempt: AttemptKey, path: PathKey, revision: u64);
        input relation live_effect(instance: InstanceKey, path: PathKey);

        input relation evidence_declared(evidence: EvidenceKey);
        input relation evidence_basis(evidence: EvidenceKey, path: PathKey, revision: u64);

        input relation candidate_declared(candidate: CandidateKey, project: ProjectKey);
        input relation candidate_basis(candidate: CandidateKey, path: PathKey, revision: u64);
        input relation candidate_review(candidate: CandidateKey, instance: InstanceKey);
        input relation candidate_blocked(candidate: CandidateKey, blocker: BlockerKey);
        input relation candidate_affects(candidate: CandidateKey, path: PathKey);

        input relation blocking_finding(finding: FindingKey, instance: InstanceKey);
        input relation finding_resolved(finding: FindingKey);
        input relation sprawl_escalation(finding: FindingKey, project: ProjectKey);
        input relation project_publication(project: ProjectKey, instance: InstanceKey);

        derived relation action_precedes(before: InstanceKey, after: InstanceKey);
        derived relation invalid_action_cycle(instance: InstanceKey);
        derived relation action_has_pending_predecessor(instance: InstanceKey);
        derived relation action_has_blocker(instance: InstanceKey);
        derived relation action_stale(instance: InstanceKey);
        derived relation unresolved_finding(finding: FindingKey, instance: InstanceKey);
        derived relation action_has_open_finding(instance: InstanceKey);
        derived relation action_ready(instance: InstanceKey, target: TargetKey, action: ActionKey);

        derived relation target_incomplete(target: TargetKey);
        derived relation target_closed(target: TargetKey, project: ProjectKey);

        derived relation attempt_basis_current(attempt: AttemptKey, path: PathKey, revision: u64);
        derived relation attempt_stale(attempt: AttemptKey);
        derived relation attempt_current(attempt: AttemptKey, path: PathKey);

        derived relation evidence_basis_current(evidence: EvidenceKey, path: PathKey, revision: u64);
        derived relation evidence_stale(evidence: EvidenceKey);
        derived relation evidence_current(evidence: EvidenceKey);

        derived relation candidate_basis_current(candidate: CandidateKey, path: PathKey, revision: u64);
        derived relation candidate_stale(candidate: CandidateKey);
        derived relation candidate_has_live_conflict(candidate: CandidateKey);
        derived relation candidate_has_blocker(candidate: CandidateKey);
        derived relation candidate_current(candidate: CandidateKey);
        derived relation candidate_confirmable(candidate: CandidateKey, project: ProjectKey);

        derived relation unresolved_escalation(finding: FindingKey, project: ProjectKey);
        derived relation project_has_unresolved_escalation(project: ProjectKey);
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
                    :- action_prerequisite(instance, predecessor), not action_accepted(predecessor);
            }
            rule explicit_blocker {
                action_has_blocker(instance) :- action_blocked(instance, _);
            }
            rule stale_basis {
                action_stale(instance)
                    :- action_basis(instance, path, revision), not selected_revision(path, revision);
            }
            rule open_finding {
                unresolved_finding(finding, instance)
                    :- blocking_finding(finding, instance), not finding_resolved(finding);
            }
            rule finding_blocks_action {
                action_has_open_finding(instance) :- unresolved_finding(_, instance);
            }
            rule ready {
                action_ready(instance, target, action)
                    :- action_instance(instance, target, action),
                       not action_accepted(instance),
                       not action_has_pending_predecessor(instance),
                       not action_has_blocker(instance),
                       not action_stale(instance),
                       not action_has_open_finding(instance),
                       not action_checked_out(instance),
                       not action_return_only(instance),
                       not invalid_action_cycle(instance);
            }
        }

        mod closure {
            rule incomplete {
                target_incomplete(target)
                    :- target_required_action(target, instance), not action_accepted(instance);
            }
            rule closed {
                target_closed(target, project)
                    :- target_declared(target, project),
                       target_closable(target),
                       not target_incomplete(target);
            }
        }

        mod currentness {
            rule exact_attempt_basis {
                attempt_basis_current(attempt, path, revision)
                    :- attempt_basis(attempt, path, revision), selected_revision(path, revision);
            }
            rule stale_attempt {
                attempt_stale(attempt)
                    :- attempt_basis(attempt, path, revision),
                       not attempt_basis_current(attempt, path, revision);
            }
            rule current_attempt {
                attempt_current(attempt, path)
                    :- live_attempt(attempt, path), not attempt_stale(attempt);
            }

            rule exact_evidence_basis {
                evidence_basis_current(evidence, path, revision)
                    :- evidence_basis(evidence, path, revision), selected_revision(path, revision);
            }
            rule stale_evidence {
                evidence_stale(evidence)
                    :- evidence_basis(evidence, path, revision),
                       not evidence_basis_current(evidence, path, revision);
            }
            rule current_evidence {
                evidence_current(evidence)
                    :- evidence_declared(evidence), not evidence_stale(evidence);
            }

            rule exact_candidate_basis {
                candidate_basis_current(candidate, path, revision)
                    :- candidate_basis(candidate, path, revision), selected_revision(path, revision);
            }
            rule stale_candidate {
                candidate_stale(candidate)
                    :- candidate_basis(candidate, path, revision),
                       not candidate_basis_current(candidate, path, revision);
            }
            rule current_candidate {
                candidate_current(candidate)
                    :- candidate_declared(candidate, _), not candidate_stale(candidate);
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
                       action_accepted(review),
                       candidate_current(candidate),
                       not candidate_has_live_conflict(candidate),
                       not candidate_has_blocker(candidate);
            }
        }

        mod completion {
            rule unresolved_sprawl {
                unresolved_escalation(finding, project)
                    :- sprawl_escalation(finding, project), not finding_resolved(finding);
            }
            rule project_blocked_by_sprawl {
                project_has_unresolved_escalation(project)
                    :- unresolved_escalation(_, project);
            }
            rule complete {
                project_complete(project)
                    :- project_publication(project, publication),
                       action_accepted(publication),
                       not project_has_unresolved_escalation(project);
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
                    instance: key,
                    target: task.clone(),
                    action: action(kind),
                },
            );
        }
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
    fn completion_is_withdrawn_while_sprawl_escalation_is_unresolved() {
        let publication = instance("project-publication");
        let finding = coordination::FindingKey("sprawl-1".to_owned());
        let project = project("P01");
        let mut snapshot = coordination::Snapshot::new(basis("published"));
        snapshot.insert::<coordination::project_publication::Relation>(
            coordination::project_publication::Row {
                project: project.clone(),
                instance: publication.clone(),
            },
        );
        snapshot.insert::<coordination::action_accepted::Relation>(
            coordination::action_accepted::Row {
                instance: publication,
            },
        );
        snapshot.insert::<coordination::sprawl_escalation::Relation>(
            coordination::sprawl_escalation::Row {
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
        delta.insert::<coordination::finding_resolved::Relation>(
            coordination::finding_resolved::Row { finding },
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
}
