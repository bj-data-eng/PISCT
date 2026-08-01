use std::str::FromStr;

use super::{
    generated_lifecycle_compatibility::{
        CompatibilityBuildError, compatibility_inputs_for_test, completion_evaluations_for_test,
        derive_pair_inventories, derive_pair_inventories_from, evaluate_authored_tuple,
    },
    generated_lifecycle_model::{
        AuthorityMode, Axis, AxisValue, FrozenSeed, GeneratedLifecycleAxes, Incompatibility,
        LifecycleAction, PathKind, ResultClass, Role, Stage, all_cross_axis_pairs,
    },
};

fn axes() -> GeneratedLifecycleAxes {
    GeneratedLifecycleAxes::new(
        FrozenSeed::from_str("5040342d47454e31").expect("frozen generated seed"),
    )
}

fn fresh_tuple() -> super::generated_lifecycle_model::AuthoredLifecycleTuple {
    axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::FreshStart),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::NotStarted),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple")
}

#[test]
fn p04_c04_t03_compatible_cases_are_not_the_unconstrained_cartesian_product() {
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    let cartesian_count = Axis::ALL
        .iter()
        .map(|axis| AxisValue::all_for(*axis).len())
        .product::<usize>();
    assert!(!inventory.compatible_cases().is_empty());
    assert!(inventory.compatible_cases().len() < cartesian_count);
    assert!(
        inventory
            .compatible_cases()
            .windows(2)
            .all(|cases| { cases[0].authored().values() < cases[1].authored().values() })
    );
    for case in inventory.compatible_cases() {
        assert!(!case.prefix().id().is_empty());
        assert!(case.prefix().ordinal() > 0);
    }
}

#[test]
fn p04_c04_t03_predicates_reject_unreachable_and_changed_request_cells_in_order() {
    let authored = fresh_tuple();

    let mut unreachable = compatibility_inputs_for_test().expect("compatibility inputs");
    unreachable.make_stage_unreachable_for_test(Stage::NotStarted);
    assert_eq!(
        evaluate_authored_tuple(&authored, &unreachable),
        Err(Incompatibility::UnreachablePreState)
    );

    let mut changed = compatibility_inputs_for_test().expect("compatibility inputs");
    changed.rewrite_request_action_for_test(
        authored.values(),
        LifecycleAction::ImportedCandidateStart,
    );
    assert_eq!(
        evaluate_authored_tuple(&authored, &changed),
        Err(Incompatibility::ActionMismatch)
    );
}

#[test]
fn p04_c04_t03_predicates_reject_role_stage_target_and_authority_mismatches() {
    let authored = fresh_tuple();

    let mut role = compatibility_inputs_for_test().expect("compatibility inputs");
    role.rewrite_role_for_test(authored.values(), Role::Worker);
    assert_eq!(
        evaluate_authored_tuple(&authored, &role),
        Err(Incompatibility::RoleMismatch)
    );

    let stage_mismatch = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::FreshStart),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::PlanningReview),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple");
    assert_eq!(
        evaluate_authored_tuple(
            &stage_mismatch,
            &compatibility_inputs_for_test().expect("compatibility inputs")
        ),
        Err(Incompatibility::ActionMismatch)
    );

    let mut target = compatibility_inputs_for_test().expect("compatibility inputs");
    target.make_target_unavailable_for_test(authored.values());
    assert_eq!(
        evaluate_authored_tuple(&authored, &target),
        Err(Incompatibility::TargetUnavailable)
    );

    let mut authority = compatibility_inputs_for_test().expect("compatibility inputs");
    authority.rewrite_authority_for_test(authored.values());
    assert_eq!(
        evaluate_authored_tuple(&authored, &authority),
        Err(Incompatibility::AuthorityUnconstructible)
    );
}

#[test]
fn p04_c04_t03_predicates_reject_result_and_missing_readback_closure() {
    let authored = fresh_tuple();

    let mut result = compatibility_inputs_for_test().expect("compatibility inputs");
    result.rewrite_result_for_test(authored.values(), ResultClass::CoordinationRejected);
    assert_eq!(
        evaluate_authored_tuple(&authored, &result),
        Err(Incompatibility::ResultMismatch)
    );

    let mut closure = compatibility_inputs_for_test().expect("compatibility inputs");
    closure.remove_readback_closure_for_test(authored.values());
    assert_eq!(
        evaluate_authored_tuple(&authored, &closure),
        Err(Incompatibility::MissingReadbackClosure)
    );
}

#[test]
fn p04_c04_t03_every_axis_value_has_a_compatible_witness() {
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    for axis in Axis::ALL {
        for value in AxisValue::all_for(axis) {
            assert!(
                inventory
                    .compatible_cases()
                    .iter()
                    .any(|case| case.authored().values().contains(value)),
                "missing compatible witness for {value:?}"
            );
        }
    }

    assert!(inventory.compatible_cases().iter().any(|case| {
        let values = case.authored().values();
        values.contains(&AxisValue::LifecycleAction(
            LifecycleAction::RequestCorrection,
        )) && values.contains(&AxisValue::ResultClass(ResultClass::Success))
    }));
    assert!(inventory.compatible_cases().iter().any(|case| {
        let values = case.authored().values();
        values.contains(&AxisValue::AuthorityMode(AuthorityMode::StaleGeneration))
            && values.contains(&AxisValue::ResultClass(ResultClass::StaleGeneration))
    }));
}

#[test]
fn p04_c04_t03_omitted_axis_value_fails_closed() {
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    inputs.remove_axis_value_for_test(AxisValue::AuthorityMode(AuthorityMode::WrongWorkspace));
    assert_eq!(
        derive_pair_inventories_from(inputs),
        Err(CompatibilityBuildError::AxisValueWithoutCompatibleWitness(
            AxisValue::AuthorityMode(AuthorityMode::WrongWorkspace)
        ))
    );
}

#[test]
fn p04_c04_t03_pair_inventories_are_sorted_disjoint_exhaustive_and_stable() {
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    assert!(
        inventory
            .required_pairs()
            .windows(2)
            .all(|pairs| pairs[0] < pairs[1])
    );
    assert!(
        inventory
            .excluded_pairs()
            .windows(2)
            .all(|pairs| pairs[0].pair() < pairs[1].pair())
    );
    assert_eq!(
        inventory.required_pairs().len() + inventory.excluded_pairs().len(),
        all_cross_axis_pairs().len()
    );
    assert!(inventory.required_pairs().iter().all(|pair| {
        inventory
            .excluded_pairs()
            .binary_search_by_key(pair, |excluded| excluded.pair())
            .is_err()
    }));
    for pair in inventory.required_pairs() {
        assert!(inventory.compatible_cases().iter().any(|case| {
            case.authored().values().contains(&pair.left())
                && case.authored().values().contains(&pair.right())
        }));
    }
    for excluded in inventory.excluded_pairs() {
        assert!(!inventory.compatible_cases().iter().any(|case| {
            case.authored().values().contains(&excluded.pair().left())
                && case.authored().values().contains(&excluded.pair().right())
        }));
    }
    assert_eq!(inventory.report_bytes(), inventory.report_bytes());
    assert_eq!(
        inventory.report_bytes(),
        derive_pair_inventories()
            .expect("second compatibility inventory")
            .report_bytes()
    );
}

#[test]
fn p04_c04_t03_every_excluded_pair_evaluates_all_completions_without_admission() {
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    let inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    for excluded in inventory.excluded_pairs() {
        let evaluations = completion_evaluations_for_test(excluded.pair(), &inputs);
        assert!(excluded.completion_count() > 0);
        assert_eq!(excluded.completion_count(), evaluations.len());
        assert!(excluded.compatible_completion().is_none());
        assert!(evaluations.iter().all(|(_, result)| result.is_err()));
        let (lowest_witness, lowest_reason) = evaluations
            .iter()
            .map(|(tuple, result)| {
                let reason = result
                    .as_ref()
                    .expect_err("excluded completion must fail compatibility");
                (*tuple, *reason)
            })
            .min_by_key(|(tuple, reason)| (reason.predicate(), *tuple))
            .expect("each pair has closed completions");
        assert_eq!(excluded.reason_witness(), &lowest_witness);
        assert_eq!(excluded.reason(), lowest_reason);
        assert_eq!(
            evaluate_authored_tuple(excluded.reason_witness(), &inputs),
            Err(excluded.reason())
        );
    }
}

#[test]
fn p04_c04_t03_static_evaluator_starts_no_process_and_copies_no_cardinality() {
    let source = include_str!("generated_lifecycle_compatibility.rs");
    for forbidden in [
        "McpProcess",
        "scenario_runner",
        "std::process",
        "Command::new",
        "filter_map",
    ] {
        assert!(
            !source.contains(forbidden),
            "static compatibility evaluation must not use {forbidden}"
        );
    }
    assert!(source.contains("all_cross_axis_pairs()"));
    assert!(source.contains("AxisValue::all_for"));
}

#[test]
fn p04_c04_t03_unclassified_and_double_classified_pairs_fail_validation() {
    let mut unclassified = derive_pair_inventories().expect("compatibility inventory");
    let missing = unclassified.remove_first_classification_for_test();
    assert_eq!(
        unclassified.validate_for_test(),
        Err(CompatibilityBuildError::UnclassifiedPair(missing))
    );

    let mut doubled = derive_pair_inventories().expect("compatibility inventory");
    let duplicate = doubled.double_classify_first_required_for_test();
    assert_eq!(
        doubled.validate_for_test(),
        Err(CompatibilityBuildError::DoubleClassifiedPair(duplicate))
    );
}

#[test]
fn p04_c04_t03_exclusion_reason_is_stable_under_source_order_reversal() {
    let canonical = derive_pair_inventories().expect("compatibility inventory");
    let mut reversed = compatibility_inputs_for_test().expect("compatibility inputs");
    reversed.reverse_for_test();
    let reversed =
        derive_pair_inventories_from(reversed).expect("reversed compatibility inventory");
    assert_eq!(canonical.excluded_pairs(), reversed.excluded_pairs());
    assert_eq!(canonical.report_bytes(), reversed.report_bytes());
}
