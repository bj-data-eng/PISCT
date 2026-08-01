use std::str::FromStr;

use serde_json::json;

use super::{
    generated_lifecycle_compatibility::{
        CompatibilityBuildError, compatibility_inputs_for_test,
        compatibility_inputs_from_templates_for_test, completion_evaluations_for_test,
        derive_pair_inventories, derive_pair_inventories_from, evaluate_authored_tuple,
    },
    generated_lifecycle_model::{
        AuthorityMode, Axis, AxisValue, FrozenSeed, GeneratedLifecycleAxes, Incompatibility,
        LifecycleAction, PathKind, ResultClass, Role, Stage, TemplateFamily, all_cross_axis_pairs,
    },
    generated_lifecycle_templates::{GeneratedTemplates, generated_templates},
    lifecycle_oracle::{LifecycleAction as OracleAction, LifecycleOracle, Role as OracleRole},
    scenario_model::{Assertion, StateEffect},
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

fn returned_assignment_tuple() -> super::generated_lifecycle_model::AuthoredLifecycleTuple {
    axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::ReturnAssignment),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::AuthoredPlanning),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple")
}

fn public_step_mut<'a>(
    templates: &'a mut GeneratedTemplates,
    family: TemplateFamily,
    prefix_call: &str,
    step_id: &str,
) -> &'a mut super::scenario_model::Step {
    templates
        .prefix_mut_for_test(family, prefix_call)
        .document_mut_for_test()
        .steps_mut_for_test()
        .iter_mut()
        .find(|step| step.id() == step_id)
        .expect("exact public step")
}

fn inputs_from_templates(
    templates: GeneratedTemplates,
) -> super::generated_lifecycle_compatibility::CompatibilityInputs {
    compatibility_inputs_from_templates_for_test(templates).expect("compatibility inputs")
}

#[test]
fn p04_c04_t03_exact_request_tool_and_argument_mutations_fail_action_predicate() {
    for mutation in ["tool", "argument"] {
        let authored = fresh_tuple();
        let mut templates = generated_templates().expect("generated templates");
        let parts = public_step_mut(
            &mut templates,
            TemplateFamily::FreshLifecycle,
            "fresh-start-call",
            "fresh-start-call",
        )
        .public_call_parts_mut_for_test()
        .expect("public call");
        match mutation {
            "tool" => *parts.tool = "coordinator_next".to_owned(),
            "argument" => {
                parts.arguments.insert("path".to_owned(), json!("P01/I01"));
            }
            _ => unreachable!(),
        }
        assert_eq!(
            evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
            Err(Incompatibility::ActionMismatch),
            "real request {mutation} mutation must fail predicate 2"
        );
    }
}

#[test]
fn p04_c04_t03_captured_authority_relation_mutation_fails_authority_predicate() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::AuthoredPlanning),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::StaleGeneration),
            AxisValue::ResultClass(ResultClass::StaleGeneration),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::CrossWorkspaceAuthority,
        "cross-stale-call",
        "cross-stale-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts.arguments.insert(
        "generation".to_owned(),
        json!({"$ref": "cross-reseed-current-generation"}),
    );

    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::AuthorityUnconstructible)
    );
}

#[test]
fn p04_c04_t03_synthetic_context_digest_cannot_certify_authorized_assignment() {
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::ReservationAndReturn,
        "return-call",
        "return-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts.arguments.insert(
        "context_digest".to_owned(),
        json!("sha256:2535265d31cc2535265d31cc2535265d31cc2535265d31cc2535265d31cc2535"),
    );

    let mut inputs = inputs_from_templates(templates);
    inputs.retain_family_for_test(TemplateFamily::ReservationAndReturn);
    assert_eq!(
        evaluate_authored_tuple(&returned_assignment_tuple(), &inputs),
        Err(Incompatibility::AuthorityUnconstructible),
        "a literal digest cannot replace the declared assignment-context reference"
    );
}

#[test]
fn p04_c04_t03_missing_assignment_context_capture_cannot_use_ledger_fallback() {
    let mut templates = generated_templates().expect("generated templates");
    let step = public_step_mut(
        &mut templates,
        TemplateFamily::ReservationAndReturn,
        "return-call",
        "reserve-call",
    );
    assert!(step.remove_capture_for_test("reserve-call-context"));

    assert!(
        matches!(
            compatibility_inputs_from_templates_for_test(templates),
            Err(CompatibilityBuildError::OracleCellMissing {
                family: TemplateFamily::ReservationAndReturn,
                ..
            })
        ),
        "an incomplete captured assignment key must fail instead of selecting by path or last entry"
    );
}

#[test]
fn p04_c04_t03_exact_target_mutation_fails_target_predicate() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::Invalidate),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::Implementation),
            AxisValue::PathKind(PathKind::FirstTask),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::CorrectionAndInvalidation,
        "invalidate-call",
        "invalidate-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts.arguments["correction"]["path"] = json!("P01/I01/S01/C01/T02");

    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::TargetUnavailable)
    );
}

#[test]
fn p04_c04_t03_success_contract_mutation_fails_result_predicate() {
    let authored = fresh_tuple();
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::FreshLifecycle,
        "fresh-start-call",
        "fresh-start-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts.assertions.clear();

    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::ResultMismatch)
    );
}

#[test]
fn p04_c04_t03_error_contract_mutation_fails_result_predicate() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::AuthoredPlanning),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::WrongWorkspace),
            AxisValue::ResultClass(ResultClass::AuthorizationDenied),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::CrossWorkspaceAuthority,
        "cross-wrong-workspace-call",
        "cross-wrong-workspace-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts.assertions.clear();
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::ResultMismatch)
    );
}

#[test]
fn p04_c04_t03_readback_scope_stage_and_effect_mutations_fail_closure_predicate() {
    for mutation in ["scope", "stage", "effect"] {
        let authored = fresh_tuple();
        let mut templates = generated_templates().expect("generated templates");
        let parts = public_step_mut(
            &mut templates,
            TemplateFamily::FreshLifecycle,
            "fresh-start-call",
            "fresh-start-readback",
        )
        .public_call_parts_mut_for_test()
        .expect("public readback");
        match mutation {
            "scope" => {
                parts.arguments.insert("path".to_owned(), json!("P01/I01"));
            }
            "stage" => {
                assert!(parts.assertions.iter_mut().any(|assertion| {
                    assertion.replace_pointer_equals_value_for_test(
                        "/structuredContent/scope/lifecycle_stage",
                        json!("complete"),
                    )
                }));
            }
            "effect" => *parts.state_effect = StateEffect::Unchanged,
            _ => unreachable!(),
        }
        assert_eq!(
            evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
            Err(Incompatibility::MissingReadbackClosure),
            "real readback {mutation} mutation must fail predicate 7"
        );
    }
}

#[test]
fn p04_c04_t03_oracle_expected_result_and_prestate_mutations_fail_their_predicates() {
    let authored = fresh_tuple();
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert_eq!(
        inputs.mutate_matrix_expected_result_for_test(
            TemplateFamily::FreshLifecycle,
            LifecycleAction::FreshStart,
        ),
        1
    );
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs),
        Err(Incompatibility::ResultMismatch)
    );

    let imported_before = LifecycleOracle::initial_for_fixture("fixture-workspace/matrix")
        .exact_matrix_case_for_compatibility(OracleAction::StartImportedCandidate)
        .before()
        .clone();
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert_eq!(
        inputs.replace_matrix_before_for_test(
            TemplateFamily::FreshLifecycle,
            LifecycleAction::FreshStart,
            imported_before,
        ),
        1
    );
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs),
        Err(Incompatibility::ActionMismatch)
    );
}

#[test]
fn p04_c04_t03_lifecycle_revision_relaxation_cannot_select_matrix_prestate() {
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert_eq!(
        inputs.mutate_matrix_lifecycle_revision_for_test(
            TemplateFamily::FreshLifecycle,
            LifecycleAction::FreshStart,
        ),
        1
    );

    assert_eq!(
        evaluate_authored_tuple(&fresh_tuple(), &inputs),
        Err(Incompatibility::ActionMismatch),
        "lifecycle revision is part of the exact oracle pre-state"
    );
}

#[test]
fn p04_c04_t03_matrix_prestate_requires_exact_workspace_identity() {
    let foreign = LifecycleOracle::initial_for_fixture("fixture-workspace/foreign")
        .exact_matrix_case_for_compatibility(OracleAction::StartFresh)
        .before()
        .clone();
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert_eq!(
        inputs.replace_matrix_before_for_test(
            TemplateFamily::FreshLifecycle,
            LifecycleAction::FreshStart,
            foreign,
        ),
        1
    );

    assert_eq!(
        evaluate_authored_tuple(&fresh_tuple(), &inputs),
        Err(Incompatibility::ActionMismatch),
        "a behaviorally similar matrix row from another workspace is not the exact oracle pre-state"
    );
}

#[test]
fn p04_c04_t03_assignment_generation_replacement_cannot_select_matrix_prestate() {
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert_eq!(
        inputs.mutate_matrix_assignment_generation_for_test(
            TemplateFamily::ReservationAndReturn,
            LifecycleAction::ReturnAssignment,
        ),
        1
    );
    inputs.retain_family_for_test(TemplateFamily::ReservationAndReturn);

    assert_eq!(
        evaluate_authored_tuple(&returned_assignment_tuple(), &inputs),
        Err(Incompatibility::ActionMismatch),
        "assignment generation is part of the exact oracle pre-state"
    );
}

#[test]
fn p04_c04_t03_oracle_assignment_role_mutation_fails_role_predicate() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RequestCorrection),
            AxisValue::Role(Role::Reviewer),
            AxisValue::Stage(Stage::PlanningReview),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple");
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert!(
        inputs.mutate_matrix_role_for_test(
            TemplateFamily::CorrectionAndInvalidation,
            LifecycleAction::RequestCorrection,
            OracleRole::Coordinator,
        ) > 0
    );
    inputs.retain_family_for_test(TemplateFamily::CorrectionAndInvalidation);
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs),
        Err(Incompatibility::RoleMismatch)
    );
}

#[test]
fn p04_c04_t03_authority_precedence_uses_static_reference_ledger() {
    let wrong_workspace = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::AuthoredPlanning),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::WrongWorkspace),
            AxisValue::ResultClass(ResultClass::AuthorizationDenied),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    public_step_mut(
        &mut templates,
        TemplateFamily::CrossWorkspaceAuthority,
        "cross-wrong-workspace-call",
        "cross-wrong-workspace-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call")
    .arguments
    .insert("context_digest".to_owned(), json!("not-an-assignment-key"));
    assert!(
        evaluate_authored_tuple(&wrong_workspace, &inputs_from_templates(templates)).is_ok(),
        "wrong workspace must take precedence over a malformed assignment-key relation"
    );

    let wrong_key = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::AuthoredPlanning),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::WrongAssignmentKey),
            AxisValue::ResultClass(ResultClass::CoordinationRejected),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    public_step_mut(
        &mut templates,
        TemplateFamily::CrossWorkspaceAuthority,
        "cross-wrong-key-call",
        "cross-wrong-key-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call")
    .arguments
    .insert("generation".to_owned(), json!(0));
    assert!(
        evaluate_authored_tuple(&wrong_key, &inputs_from_templates(templates)).is_ok(),
        "wrong assignment key must take precedence over a stale generation"
    );
}

#[test]
fn p04_c04_t03_omitted_full_readback_fields_fail_closure_predicate() {
    let authored = fresh_tuple();
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::FreshLifecycle,
        "fresh-start-call",
        "fresh-start-readback",
    )
    .public_call_parts_mut_for_test()
    .expect("public readback");
    parts.assertions.truncate(2);
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::MissingReadbackClosure),
        "scope and lifecycle stage fragments cannot replace the full normalized readback"
    );
}

#[test]
fn p04_c04_t03_contradictory_readback_contract_fails_closure_predicate() {
    let authored = fresh_tuple();
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::FreshLifecycle,
        "fresh-start-call",
        "fresh-start-readback",
    )
    .public_call_parts_mut_for_test()
    .expect("public readback");
    parts.assertions.push(Assertion::PointerEquals {
        pointer: "/structuredContent/scope/planning".to_owned(),
        value: Some(json!({"candidate": "wrong"})),
        capture: None,
    });
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::MissingReadbackClosure),
        "field presence cannot override a divergent normalized readback value"
    );
}

#[test]
fn p04_c04_t03_nested_normalized_readback_divergence_fails_closure_predicate() {
    let authored = fresh_tuple();
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::FreshLifecycle,
        "fresh-start-call",
        "fresh-start-readback",
    )
    .public_call_parts_mut_for_test()
    .expect("public readback");
    parts.assertions.push(Assertion::PointerEquals {
        pointer: "/structuredContent/scope/planning/candidate".to_owned(),
        value: Some(json!({"revision": "divergent"})),
        capture: None,
    });

    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::MissingReadbackClosure),
        "complete normalized readback values cannot be replaced by presence assertions"
    );
}

#[test]
fn p04_c04_t03_compact_readback_cannot_certify_full_normalized_json() {
    let authored = fresh_tuple();
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::FreshLifecycle,
        "fresh-start-call",
        "fresh-start-readback",
    )
    .public_call_parts_mut_for_test()
    .expect("public readback");
    parts
        .arguments
        .insert("format".to_owned(), json!("summary"));

    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::MissingReadbackClosure),
        "a compact response cannot satisfy the explicit full JSON readback contract"
    );
}

#[test]
fn p04_c04_t03_literal_stale_generation_uses_static_assignment_ledger() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::AuthoredPlanning),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::StaleGeneration),
            AxisValue::ResultClass(ResultClass::StaleGeneration),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::CrossWorkspaceAuthority,
        "cross-stale-call",
        "cross-stale-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts.arguments.insert("generation".to_owned(), json!(1));
    assert!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)).is_ok(),
        "the literal generation must be compared with the oracle assignment-ledger generation"
    );
}

#[test]
fn p04_c04_t03_request_correction_has_no_fixture_specific_oracle_reset() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/conformance/generated_lifecycle_compatibility.rs"
    ))
    .expect("compatibility source");
    assert!(
        !source.contains("replay_generated_request_correction_setup"),
        "request correction must arise from the ordinary ordered request/oracle prefix"
    );
}

#[test]
fn p04_c04_t03_rejected_action_does_not_depend_on_unrelated_template_content() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::FreshStart),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::Published),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::PostHolisticPublication,
        "published-project-call",
        "publication-start-readback",
    )
    .public_call_parts_mut_for_test()
    .expect("public readback");
    *parts.tool = "admin_import".to_owned();
    assert!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)).is_ok(),
        "an unrelated template operation cannot rewrite the rejected request's explicit action"
    );
}

#[test]
fn p04_c04_t03_nonstable_rejection_cannot_infer_a_rejected_action() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::FreshStart),
            AxisValue::Role(Role::Coordinator),
            AxisValue::Stage(Stage::Published),
            AxisValue::PathKind(PathKind::Project),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple");
    let mut templates = generated_templates().expect("generated templates");
    let parts = public_step_mut(
        &mut templates,
        TemplateFamily::PostHolisticPublication,
        "published-project-call",
        "published-project-call",
    )
    .public_call_parts_mut_for_test()
    .expect("public call");
    parts
        .arguments
        .insert("inferred_only".to_owned(), json!(true));
    assert_eq!(
        evaluate_authored_tuple(&authored, &inputs_from_templates(templates)),
        Err(Incompatibility::ActionMismatch),
        "tool and template shape cannot infer an action after nonstable oracle rejection"
    );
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
fn p04_c04_t03_static_compatibility_contains_no_fabricated_execution_evidence() {
    let source = include_str!("generated_lifecycle_compatibility.rs");
    for forbidden in [
        "MaterializedReplayRecord",
        "MaterializedAssignmentRecord",
        "materialized_assignment_record",
        "publish_materialized_captures",
        "materialized_call_outcome",
        "materialized_context_digest",
        "authoritative_record_is_closed",
        "actual_normalized_readback",
        "ExecutedLifecycleReceipt",
        "ObservedLifecycleTuple",
        "ReceiptMismatch",
    ] {
        assert!(
            !source.contains(forbidden),
            "static T03 compatibility must not construct or claim execution evidence through {forbidden}"
        );
    }
    assert!(
        source
            .lines()
            .all(|line| !line.trim_start().starts_with("type ")),
        "T03 static compatibility must not alias a later executed or observed phase"
    );
}

#[test]
fn p04_c04_t03_static_evaluator_has_no_synthetic_assignment_or_manual_action_sources() {
    let compatibility = include_str!("generated_lifecycle_compatibility.rs");
    let templates = include_str!("generated_lifecycle_templates.rs");
    for forbidden in [
        "<captured:",
        "context_digest_capture",
        "requested_assignment_action",
        "ObservationBehavior",
        "generation_relation",
    ] {
        assert!(
            !compatibility.contains(forbidden),
            "static compatibility must not retain synthetic source {forbidden}"
        );
    }
    assert!(
        !templates.contains("assignment_source"),
        "capability metadata cannot manually select an assignment ledger record"
    );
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
