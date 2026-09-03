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
        snapshot.insert::<coordination::action_basis::Relation>(coordination::action_basis::Row {
            instance: key.clone(),
            path: path("P01/I01/S01/C01/T01"),
            revision: 1,
        });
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
    delta.insert::<coordination::action_accepted::Relation>(coordination::action_accepted::Row {
        instance: implementation,
    });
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
    delta.insert::<coordination::action_accepted::Relation>(coordination::action_accepted::Row {
        instance: review,
    });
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
fn readiness_is_derived_only_from_the_canonical_blocker_relation() {
    let target = target("P01/I01/S01/C01/T01/V01");
    let instance = instance("task-implementation");
    let mut snapshot = coordination::Snapshot::new(basis("blockers"));
    snapshot.insert::<coordination::action_instance::Relation>(
        coordination::action_instance::Row {
            instance: instance.clone(),
            target: target.clone(),
            action: action("task_implementation"),
        },
    );

    let mut machine = coordination::Machine::from_snapshot(snapshot).unwrap();
    assert_eq!(
        machine
            .query::<coordination::action_blocker::Relation>(
                &coordination::action_blocker::Pattern::default()
            )
            .unwrap(),
        vec![coordination::action_blocker::Row {
            instance: instance.clone(),
            blocker: coordination::BlockerKey("stale_evidence".to_owned()),
        }]
    );
    assert!(
        machine
            .query::<coordination::action_ready::Relation>(
                &coordination::action_ready::Pattern::default()
            )
            .unwrap()
            .is_empty()
    );

    let mut delta = coordination::Delta::between(basis("blockers"), basis("ready"));
    delta.insert::<coordination::action_basis_complete::Relation>(
        coordination::action_basis_complete::Row {
            instance: instance.clone(),
        },
    );
    machine.apply(delta).unwrap();
    assert!(
        machine
            .query::<coordination::action_blocker::Relation>(
                &coordination::action_blocker::Pattern::default()
            )
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        machine
            .query::<coordination::action_ready::Relation>(
                &coordination::action_ready::Pattern::default()
            )
            .unwrap(),
        vec![coordination::action_ready::Row {
            instance: instance.clone(),
            target,
            action: action("task_implementation"),
        }]
    );

    let mut delta = coordination::Delta::between(basis("ready"), basis("removed"));
    delta.insert::<coordination::action_return_only::Relation>(
        coordination::action_return_only::Row {
            instance: instance.clone(),
        },
    );
    delta.insert::<coordination::action_checked_out::Relation>(
        coordination::action_checked_out::Row {
            instance: instance.clone(),
        },
    );
    delta.insert::<coordination::action_sparse_descendants::Relation>(
        coordination::action_sparse_descendants::Row {
            instance: instance.clone(),
        },
    );
    machine.apply(delta).unwrap();
    assert_eq!(
        machine
            .query::<coordination::action_blocker::Relation>(
                &coordination::action_blocker::Pattern::default()
            )
            .unwrap(),
        vec![coordination::action_blocker::Row {
            instance,
            blocker: coordination::BlockerKey("action_removed".to_owned()),
        }]
    );
}

#[test]
fn declaration_owned_resolution_guard_blocks_any_named_action() {
    let project = project("P01");
    let target = target("P01/V01");
    let instance = instance("arbitrary-action");
    let finding = coordination::FindingKey("finding-1".to_owned());
    let mut snapshot = coordination::Snapshot::new(basis("guard"));
    snapshot.insert::<coordination::action_instance::Relation>(
        coordination::action_instance::Row {
            instance: instance.clone(),
            target,
            action: action("arbitrary_action"),
        },
    );
    snapshot.insert::<coordination::action_basis_complete::Relation>(
        coordination::action_basis_complete::Row {
            instance: instance.clone(),
        },
    );
    snapshot.insert::<coordination::action_resolution_guard::Relation>(
        coordination::action_resolution_guard::Row {
            instance: instance.clone(),
            project: project.clone(),
            disposition: coordination::FindingDispositionKey("standard".to_owned()),
            mode: coordination::ResolutionModeKey("closure".to_owned()),
            blocker: coordination::BlockerKey("unresolved_finding".to_owned()),
        },
    );
    snapshot.insert::<coordination::project_finding::Relation>(
        coordination::project_finding::Row {
            finding,
            project,
            disposition: coordination::FindingDispositionKey("standard".to_owned()),
        },
    );

    let machine = coordination::Machine::from_snapshot(snapshot).unwrap();
    assert_eq!(
        machine
            .query::<coordination::action_blocker::Relation>(
                &coordination::action_blocker::Pattern::default()
            )
            .unwrap(),
        vec![coordination::action_blocker::Row {
            instance,
            blocker: coordination::BlockerKey("unresolved_finding".to_owned()),
        }]
    );
}

#[test]
fn project_self_remediation_does_not_deadlock_an_admission_guard() {
    let project = project("P01");
    let project_target = target("P01/V01");
    let instance = instance("project-finalization");
    let finding = coordination::FindingKey("finding-1".to_owned());
    let mut snapshot = coordination::Snapshot::new(basis("unbound"));
    snapshot.insert::<coordination::action_instance::Relation>(
        coordination::action_instance::Row {
            instance: instance.clone(),
            target: project_target.clone(),
            action: action("project_finalization"),
        },
    );
    snapshot.insert::<coordination::action_basis_complete::Relation>(
        coordination::action_basis_complete::Row {
            instance: instance.clone(),
        },
    );
    snapshot.insert::<coordination::action_resolution_guard::Relation>(
        coordination::action_resolution_guard::Row {
            instance: instance.clone(),
            project: project.clone(),
            disposition: coordination::FindingDispositionKey("standard".to_owned()),
            mode: coordination::ResolutionModeKey("admission".to_owned()),
            blocker: coordination::BlockerKey("unresolved_finding".to_owned()),
        },
    );
    snapshot.insert::<coordination::project_finding::Relation>(
        coordination::project_finding::Row {
            finding: finding.clone(),
            project: project.clone(),
            disposition: coordination::FindingDispositionKey("standard".to_owned()),
        },
    );
    snapshot.insert::<coordination::project_target::Relation>(coordination::project_target::Row {
        project: project.clone(),
        target: project_target.clone(),
    });

    let mut machine = coordination::Machine::from_snapshot(snapshot).unwrap();
    assert_eq!(
        machine
            .query::<coordination::action_blocker::Relation>(
                &coordination::action_blocker::Pattern::default()
            )
            .unwrap(),
        vec![coordination::action_blocker::Row {
            instance: instance.clone(),
            blocker: coordination::BlockerKey("unresolved_finding".to_owned()),
        }]
    );

    let mut delta = coordination::Delta::between(basis("unbound"), basis("self-remediation"));
    delta.insert::<coordination::resolution_declared::Relation>(
        coordination::resolution_declared::Row {
            finding: finding.clone(),
        },
    );
    delta.insert::<coordination::resolution_target::Relation>(
        coordination::resolution_target::Row {
            finding,
            target: project_target.clone(),
        },
    );
    machine.apply(delta).unwrap();
    assert!(
        machine
            .query::<coordination::action_blocker::Relation>(
                &coordination::action_blocker::Pattern::default()
            )
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        machine
            .query::<coordination::action_ready::Relation>(
                &coordination::action_ready::Pattern::default()
            )
            .unwrap(),
        vec![coordination::action_ready::Row {
            instance,
            target: project_target,
            action: action("project_finalization"),
        }]
    );
}

#[test]
fn sibling_sequence_cycle_closure_resolves_a_cycle_review_finding() {
    let project = project("P01");
    let origin_cycle = target("P01/I01/S01/C01/V01");
    let remediation_cycle = target("P01/I01/S02/C01/V01");
    let origin_review = instance("origin-cycle-review");
    let remediation_cleanup = instance("remediation-cycle-cleanup");
    let finding = coordination::FindingKey("cycle-review-finding".to_owned());
    let mut snapshot = coordination::Snapshot::new(basis("sibling-open"));
    snapshot.insert::<coordination::action_instance::Relation>(
        coordination::action_instance::Row {
            instance: origin_review.clone(),
            target: origin_cycle,
            action: action("cycle_review"),
        },
    );
    snapshot.insert::<coordination::action_basis_complete::Relation>(
        coordination::action_basis_complete::Row {
            instance: origin_review.clone(),
        },
    );
    snapshot.insert::<coordination::project_finding::Relation>(
        coordination::project_finding::Row {
            finding: finding.clone(),
            project: project.clone(),
            disposition: coordination::FindingDispositionKey("standard".to_owned()),
        },
    );
    snapshot.insert::<coordination::resolution_declared::Relation>(
        coordination::resolution_declared::Row {
            finding: finding.clone(),
        },
    );
    snapshot.insert::<coordination::resolution_target::Relation>(
        coordination::resolution_target::Row {
            finding: finding.clone(),
            target: remediation_cycle.clone(),
        },
    );
    snapshot.insert::<coordination::blocking_finding::Relation>(
        coordination::blocking_finding::Row {
            finding: finding.clone(),
            instance: origin_review.clone(),
        },
    );
    snapshot.insert::<coordination::resolution_waits_for_target::Relation>(
        coordination::resolution_waits_for_target::Row {
            finding: finding.clone(),
        },
    );
    snapshot.insert::<coordination::target_declared::Relation>(
        coordination::target_declared::Row {
            target: remediation_cycle.clone(),
            project: project.clone(),
        },
    );
    snapshot.insert::<coordination::target_closable::Relation>(
        coordination::target_closable::Row {
            target: remediation_cycle.clone(),
        },
    );
    snapshot.insert::<coordination::target_nonvacuous::Relation>(
        coordination::target_nonvacuous::Row {
            target: remediation_cycle.clone(),
        },
    );
    snapshot.insert::<coordination::target_required_action::Relation>(
        coordination::target_required_action::Row {
            target: remediation_cycle,
            instance: remediation_cleanup.clone(),
        },
    );

    let mut machine = coordination::Machine::from_snapshot(snapshot).unwrap();
    assert!(
        machine
            .query::<coordination::invalid_action_cycle::Relation>(
                &coordination::invalid_action_cycle::Pattern::default()
            )
            .unwrap()
            .is_empty()
    );
    assert!(
        machine
            .query::<coordination::finding_resolved::Relation>(
                &coordination::finding_resolved::Pattern::default()
            )
            .unwrap()
            .is_empty()
    );

    let mut delta = coordination::Delta::between(basis("sibling-open"), basis("sibling-closed"));
    delta.insert::<coordination::action_basis_complete::Relation>(
        coordination::action_basis_complete::Row {
            instance: remediation_cleanup.clone(),
        },
    );
    delta.insert::<coordination::action_accepted::Relation>(coordination::action_accepted::Row {
        instance: remediation_cleanup,
    });
    machine.apply(delta).unwrap();
    assert_eq!(
        machine
            .query::<coordination::finding_resolved::Relation>(
                &coordination::finding_resolved::Pattern::default()
            )
            .unwrap(),
        vec![coordination::finding_resolved::Row { finding }]
    );

    let mut delta = coordination::Delta::between(basis("sibling-closed"), basis("dependent"));
    delta.insert::<coordination::action_prerequisite::Relation>(
        coordination::action_prerequisite::Row {
            instance: instance("remediation-cycle-cleanup"),
            predecessor: instance("origin-cycle-review"),
        },
    );
    machine.apply(delta).unwrap();
    assert_eq!(
        machine
            .query::<coordination::invalid_action_cycle::Relation>(
                &coordination::invalid_action_cycle::Pattern::default()
            )
            .unwrap(),
        vec![
            coordination::invalid_action_cycle::Row {
                instance: instance("origin-cycle-review"),
            },
            coordination::invalid_action_cycle::Row {
                instance: instance("remediation-cycle-cleanup"),
            },
        ]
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
    assert!(
        machine
            .query::<coordination::candidate_confirmable::Relation>(
                &coordination::candidate_confirmable::Pattern::default()
            )
            .unwrap()
            .is_empty(),
        "accepted action evidence alone is not a provider candidate-acceptance claim"
    );

    let mut delta = coordination::Delta::between(basis("candidate"), basis("accepted"));
    delta.insert::<coordination::candidate_acceptance::Relation>(
        coordination::candidate_acceptance::Row {
            candidate: plan.clone(),
            instance: instance("planning-review"),
        },
    );
    machine.apply(delta).unwrap();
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

    let mut delta = coordination::Delta::between(basis("accepted"), basis("conflict"));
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
    snapshot.insert::<coordination::project_target::Relation>(coordination::project_target::Row {
        project: project.clone(),
        target: target.clone(),
    });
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
    snapshot.insert::<coordination::project_finding::Relation>(
        coordination::project_finding::Row {
            finding: finding.clone(),
            project: project.clone(),
            disposition: coordination::FindingDispositionKey("escalation".to_owned()),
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
