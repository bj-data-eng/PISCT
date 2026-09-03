use super::*;
use crate::program::coordination;
use pisct_state_machine::SourceBasis;

const CLEANUP_AFTER_REVIEW: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::CycleReview,
    PrerequisiteScope::SameTarget,
)];

#[derive(Clone, Copy)]
struct PersistedLifecycle {
    accepted_current: &'static [ActionKind],
    historical_outcomes: &'static [ActionKind],
    live_owners: &'static [ActionKind],
}

fn instance(prefix: &str, action: ActionKind) -> coordination::InstanceKey {
    coordination::InstanceKey(format!("{prefix}:{}", action.canonical_name()))
}

fn insert_instance(
    snapshot: &mut coordination::Snapshot,
    key: coordination::InstanceKey,
    action: ActionKind,
) {
    snapshot.insert::<coordination::action_instance::Relation>(
        coordination::action_instance::Row {
            instance: key.clone(),
            target: coordination::TargetKey("P01/I01/S01/C01/V01".to_owned()),
            action: coordination::ActionKey(action.canonical_name().to_owned()),
        },
    );
    snapshot.insert::<coordination::action_basis_complete::Relation>(
        coordination::action_basis_complete::Row { instance: key },
    );
}

/// Rebuilds the generic program from persisted-style outcomes and a supplied
/// binary declaration. There is intentionally no action-specific dispatch.
fn derive_cycle_authority(
    declaration: &[ActionSpec],
    persisted: PersistedLifecycle,
) -> coordination::Machine {
    let target = coordination::TargetKey("P01/I01/S01/C01/V01".to_owned());
    let mut snapshot = coordination::Snapshot::new(SourceBasis::from_bytes(b"declaration-rebuild"));
    snapshot.insert::<coordination::target_declared::Relation>(
        coordination::target_declared::Row {
            target: target.clone(),
            project: coordination::ProjectKey("P01".to_owned()),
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

    let cycle_actions = declaration
        .iter()
        .filter(|spec| spec.active() && spec.target() == TargetKind::Cycle)
        .collect::<Vec<_>>();
    for spec in &cycle_actions {
        let current = instance("current", spec.action());
        insert_instance(&mut snapshot, current.clone(), spec.action());
        if !spec.optional() {
            snapshot.insert::<coordination::target_required_action::Relation>(
                coordination::target_required_action::Row {
                    target: target.clone(),
                    instance: current.clone(),
                },
            );
        }
        if persisted.accepted_current.contains(&spec.action()) {
            snapshot.insert::<coordination::action_accepted::Relation>(
                coordination::action_accepted::Row { instance: current },
            );
        }
    }

    for spec in cycle_actions {
        for required in spec.prerequisites().iter().filter(|required| {
            required.scope() == PrerequisiteScope::SameTarget
                && action_spec_in(declaration, required.action())
                    .is_some_and(|candidate| candidate.target() == TargetKind::Cycle)
        }) {
            snapshot.insert::<coordination::action_prerequisite::Relation>(
                coordination::action_prerequisite::Row {
                    instance: instance("current", spec.action()),
                    predecessor: instance("current", required.action()),
                },
            );
        }
    }

    for action in persisted.historical_outcomes {
        let historical = instance("history", *action);
        insert_instance(&mut snapshot, historical.clone(), *action);
        snapshot.insert::<coordination::action_accepted::Relation>(
            coordination::action_accepted::Row {
                instance: historical,
            },
        );
    }
    for action in persisted.live_owners {
        let live = instance("live", *action);
        insert_instance(&mut snapshot, live.clone(), *action);
        snapshot.insert::<coordination::action_checked_out::Relation>(
            coordination::action_checked_out::Row {
                instance: live.clone(),
            },
        );
        if action_spec_in(declaration, *action).is_none() {
            snapshot.insert::<coordination::action_return_only::Relation>(
                coordination::action_return_only::Row { instance: live },
            );
        }
    }

    coordination::Machine::from_snapshot(snapshot).expect("derive test authority")
}

fn ready_actions(machine: &coordination::Machine) -> Vec<String> {
    machine
        .query::<coordination::action_ready::Relation>(
            &coordination::action_ready::Pattern::default(),
        )
        .expect("query ready actions")
        .into_iter()
        .map(|row| row.action.0)
        .collect()
}

fn target_is_closed(machine: &coordination::Machine) -> bool {
    !machine
        .query::<coordination::target_closed::Relation>(
            &coordination::target_closed::Pattern::default(),
        )
        .expect("query closure")
        .is_empty()
}

/// Models the generic consumer projection used by lifecycle views: action
/// identity is stable, while the binary declaration owns presentation order.
fn actions_in_declaration_order(
    declaration: &[ActionSpec],
    actions: &[ActionKind],
) -> Vec<ActionKind> {
    let mut ordered = actions
        .iter()
        .map(|action| {
            action_spec_in(declaration, *action)
                .map(|_| (action_precedence_in(declaration, *action), *action))
                .expect("projected action must be active")
        })
        .collect::<Vec<_>>();
    ordered.sort_unstable_by_key(|(precedence, _)| *precedence);
    ordered.into_iter().map(|(_, action)| action).collect()
}

#[test]
fn persisted_lifecycle_rederives_when_the_binary_declaration_changes() {
    const ACCEPTED_INITIAL: &[ActionKind] =
        &[ActionKind::CycleVerification, ActionKind::CycleReview];
    const HISTORICAL: &[ActionKind] = &[ActionKind::Adjudication];
    const LIVE: &[ActionKind] = &[ActionKind::Adjudication];
    let persisted = PersistedLifecycle {
        accepted_current: ACCEPTED_INITIAL,
        historical_outcomes: HISTORICAL,
        live_owners: LIVE,
    };

    // Declaration A predates cycle publication. Cleanup follows review
    // directly, while adjudication has retained history and a live owner.
    let mut declaration_a = ACTIONS.to_vec();
    declaration_a
        .iter_mut()
        .find(|spec| spec.action() == ActionKind::CyclePublication)
        .expect("publication declaration")
        .active = false;
    let cleanup = declaration_a
        .iter_mut()
        .find(|spec| spec.action() == ActionKind::CycleCleanup)
        .expect("cleanup declaration");
    cleanup.prerequisites = CLEANUP_AFTER_REVIEW;
    cleanup.completion = completion::CompletionContractId::ManagedCycleVerification;
    assert_eq!(validate_declaration(&declaration_a), Ok(()));

    let machine_a = derive_cycle_authority(&declaration_a, persisted);
    assert_eq!(ready_actions(&machine_a), vec!["cycle_cleanup"]);
    assert!(!target_is_closed(&machine_a));
    assert!(
        machine_a
            .query::<coordination::action_current_accepted::Relation>(
                &coordination::action_current_accepted::Pattern::default(),
            )
            .expect("query retained outcome")
            .iter()
            .any(|row| row.instance == instance("history", ActionKind::Adjudication))
    );
    assert!(
        machine_a
            .query::<coordination::action_return_only::Relation>(
                &coordination::action_return_only::Pattern::default(),
            )
            .expect("query return-only owners")
            .is_empty()
    );

    // Declaration B inserts publication, makes it cleanup's prerequisite, and
    // removes adjudication. The same stored records rebuild without a
    // consumer-side action branch.
    let mut declaration_b = ACTIONS.to_vec();
    declaration_b
        .iter_mut()
        .find(|spec| spec.action() == ActionKind::Adjudication)
        .expect("adjudication declaration")
        .active = false;
    assert_eq!(validate_declaration(&declaration_b), Ok(()));

    let machine_b = derive_cycle_authority(&declaration_b, persisted);
    assert_eq!(ready_actions(&machine_b), vec!["cycle_publication"]);
    assert!(!target_is_closed(&machine_b));
    assert!(
        machine_b
            .query::<coordination::action_current_accepted::Relation>(
                &coordination::action_current_accepted::Pattern::default(),
            )
            .expect("query retained outcome")
            .iter()
            .any(|row| row.instance == instance("history", ActionKind::Adjudication))
    );
    assert_eq!(
        machine_b
            .query::<coordination::action_return_only::Relation>(
                &coordination::action_return_only::Pattern::default(),
            )
            .expect("query removed owner"),
        vec![coordination::action_return_only::Row {
            instance: instance("live", ActionKind::Adjudication),
        }]
    );
    assert!(
        !machine_b
            .query::<coordination::action_instance::Relation>(
                &coordination::action_instance::Pattern::default(),
            )
            .expect("query action instances")
            .iter()
            .any(|row| row.instance == instance("current", ActionKind::Adjudication))
    );

    // A second rebuild proves the derived graph is deterministic. Persisting
    // the newly inserted outcome then re-derives cleanup readiness and target
    // closure.
    let repeated_b = derive_cycle_authority(&declaration_b, persisted);
    assert_eq!(ready_actions(&repeated_b), ready_actions(&machine_b));
    assert_eq!(
        repeated_b
            .query::<coordination::action_precedes::Relation>(
                &coordination::action_precedes::Pattern::default(),
            )
            .expect("query repeated ordering"),
        machine_b
            .query::<coordination::action_precedes::Relation>(
                &coordination::action_precedes::Pattern::default(),
            )
            .expect("query initial ordering")
    );

    const ACCEPTED_WITH_PUBLICATION: &[ActionKind] = &[
        ActionKind::CycleVerification,
        ActionKind::CycleReview,
        ActionKind::CyclePublication,
    ];
    let after_publication = derive_cycle_authority(
        &declaration_b,
        PersistedLifecycle {
            accepted_current: ACCEPTED_WITH_PUBLICATION,
            ..persisted
        },
    );
    assert_eq!(ready_actions(&after_publication), vec!["cycle_cleanup"]);

    const ACCEPTED_COMPLETE: &[ActionKind] = &[
        ActionKind::CycleVerification,
        ActionKind::CycleReview,
        ActionKind::CyclePublication,
        ActionKind::CycleCleanup,
    ];
    let completed = derive_cycle_authority(
        &declaration_b,
        PersistedLifecycle {
            accepted_current: ACCEPTED_COMPLETE,
            ..persisted
        },
    );
    assert!(target_is_closed(&completed));
}

#[test]
fn declaration_reordering_changes_generic_consumer_order() {
    const PROJECTED: &[ActionKind] = &[
        ActionKind::PlanningReview,
        ActionKind::Adjudication,
        ActionKind::ProjectPublication,
    ];

    let declaration_a = ACTIONS.to_vec();
    assert_eq!(validate_declaration(&declaration_a), Ok(()));
    assert_eq!(
        actions_in_declaration_order(&declaration_a, PROJECTED),
        vec![
            ActionKind::PlanningReview,
            ActionKind::ProjectPublication,
            ActionKind::Adjudication,
        ]
    );

    // Move an independent optional action to the front. The consumer is
    // unchanged; only the supplied declaration differs.
    let mut declaration_b = ACTIONS.to_vec();
    let adjudication = declaration_b
        .iter()
        .position(|spec| spec.action() == ActionKind::Adjudication)
        .expect("adjudication position");
    let adjudication = declaration_b.remove(adjudication);
    declaration_b.insert(0, adjudication);
    for (index, spec) in declaration_b.iter_mut().enumerate() {
        spec.precedence = u16::try_from((index + 1) * 10).expect("test precedence");
    }
    assert_eq!(validate_declaration(&declaration_b), Ok(()));
    assert_eq!(
        actions_in_declaration_order(&declaration_b, PROJECTED),
        vec![
            ActionKind::Adjudication,
            ActionKind::PlanningReview,
            ActionKind::ProjectPublication,
        ]
    );
}
