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
