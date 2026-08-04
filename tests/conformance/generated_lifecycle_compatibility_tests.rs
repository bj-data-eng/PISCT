use std::{collections::BTreeSet, str::FromStr};

use serde_json::json;

use super::{
    generated_lifecycle_compatibility::{
        CompatibilityBuildError, compatibility_inputs_for_test,
        compatibility_inputs_from_templates_for_test, completion_evaluations_for_test,
        derive_pair_inventories, derive_pair_inventories_from, evaluate_authored_tuple,
    },
    generated_lifecycle_covering::derive_generated_covering,
    generated_lifecycle_model::{
        AuthorityMode, Axis, AxisValue, FrozenSeed, GeneratedLifecycleAxes, Incompatibility,
        LifecycleAction, PathKind, PublicSetupAvailability, ResultClass, Role, Stage,
        TemplateFamily, all_cross_axis_pairs,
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

#[test]
fn correction_prefixes_before_request_correction_remain_available_and_executable() {
    let expected = [
        (
            "return-assignment-call",
            1,
            LifecycleAction::RequestCorrection,
            PublicSetupAvailability::Available,
            true,
        ),
        (
            "returned-review-call",
            2,
            LifecycleAction::ReturnAssignment,
            PublicSetupAvailability::Available,
            true,
        ),
        (
            "request-correction-call",
            3,
            LifecycleAction::RequestCorrection,
            PublicSetupAvailability::DeferredPlanningFinding,
            false,
        ),
        (
            "invalidate-call",
            4,
            LifecycleAction::Invalidate,
            PublicSetupAvailability::DeferredPlanningFinding,
            false,
        ),
    ];
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    let covering = derive_generated_covering().expect("generated covering");
    let inputs = compatibility_inputs_for_test().expect("compatibility inputs");

    for (call_id, ordinal, expected_action, expected_availability, expected_executable) in expected
    {
        let capability = inventory
            .authored_capabilities()
            .iter()
            .find(|capability| {
                capability.prefix().family() == TemplateFamily::CorrectionAndInvalidation
                    && capability.prefix().ordinal() == ordinal
                    && capability.call_id() == call_id
            })
            .unwrap_or_else(|| panic!("authored correction prefix {ordinal}: {call_id}"));
        assert_eq!(
            capability.authored().values()[0],
            AxisValue::LifecycleAction(expected_action),
            "correction prefix {ordinal}: {call_id} authored action"
        );
        assert_eq!(
            capability.public_setup(),
            expected_availability,
            "correction prefix {ordinal}: {call_id} public setup availability"
        );
        assert_eq!(
            inventory.available_capabilities().contains(capability),
            expected_availability == PublicSetupAvailability::Available,
            "correction prefix {ordinal}: {call_id} available admission"
        );
        assert_eq!(
            inventory.deferred_capabilities().contains(capability),
            expected_availability == PublicSetupAvailability::DeferredPlanningFinding,
            "correction prefix {ordinal}: {call_id} deferred admission"
        );

        let mut family_inputs = inputs.clone();
        family_inputs.retain_family_for_test(TemplateFamily::CorrectionAndInvalidation);
        let admitted = evaluate_authored_tuple(capability.authored(), &family_inputs)
            .is_ok_and(|case| case.prefix() == capability.prefix());
        assert_eq!(
            admitted, expected_executable,
            "correction prefix {ordinal}: {call_id} executable admission"
        );
        if !expected_executable {
            assert!(
                covering
                    .selected()
                    .iter()
                    .all(|selected| selected.case().prefix() != capability.prefix()),
                "deferred correction prefix {ordinal}: {call_id} cannot reach execution, receipt, or coverage"
            );
        }
    }
}

#[test]
fn request_correction_without_public_finding_setup_is_deferred_without_receipt() {
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    let request_correction = inventory
        .authored_capabilities()
        .iter()
        .find(|capability| capability.call_id() == "request-correction-call")
        .expect("authored request-correction capability");

    assert_eq!(
        request_correction.public_setup(),
        PublicSetupAvailability::DeferredPlanningFinding
    );
    assert_eq!(
        request_correction.public_setup().deferral_reason(),
        Some("public planning-finding setup is unavailable until C10")
    );
    assert!(
        inventory
            .deferred_capabilities()
            .contains(request_correction)
    );
    assert!(!inventory.compatible_cases().iter().any(|case| {
        case.authored() == request_correction.authored()
            && case.prefix() == request_correction.prefix()
    }));
    assert!(
        derive_generated_covering()
            .expect("generated covering")
            .selected()
            .iter()
            .all(|selected| selected.case().prefix() != request_correction.prefix()),
        "a deferred definition cannot reach generated execution or receipt construction"
    );
}

#[test]
fn deferred_public_setup_cases_remain_authored_but_unexecuted() {
    let templates = generated_templates().expect("generated templates");
    let authored_count = templates
        .families()
        .iter()
        .map(|template| template.capabilities().len())
        .sum::<usize>();
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    let deferred = inventory.deferred_capabilities();

    assert_eq!(inventory.authored_capabilities().len(), authored_count);
    assert!(!deferred.is_empty());
    assert!(deferred.iter().all(|capability| {
        capability.public_setup() == PublicSetupAvailability::DeferredPlanningFinding
            && capability.public_setup().deferral_reason()
                == Some("public planning-finding setup is unavailable until C10")
    }));

    let covering = derive_generated_covering().expect("generated covering");
    assert!(covering.selected().iter().all(|selected| {
        deferred
            .iter()
            .all(|deferred| selected.case().prefix() != deferred.prefix())
    }));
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
fn reviewer_role_mutation_removes_matching_compatible_witness() {
    let authored = axes()
        .author([
            AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
            AxisValue::Role(Role::Reviewer),
            AxisValue::Stage(Stage::TaskReview),
            AxisValue::PathKind(PathKind::SecondTask),
            AxisValue::AuthorityMode(AuthorityMode::Authorized),
            AxisValue::ResultClass(ResultClass::Success),
        ])
        .expect("closed tuple");
    let mut inputs = compatibility_inputs_for_test().expect("compatibility inputs");
    assert!(
        inputs.mutate_matrix_role_for_test(
            TemplateFamily::PostHolisticPublication,
            LifecycleAction::RecordCompletion,
            OracleRole::Coordinator,
        ) > 0
    );
    inputs.retain_family_for_test(TemplateFamily::PostHolisticPublication);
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
fn authored_axis_values_have_executable_or_deferred_witnesses() {
    let inventory = derive_pair_inventories().expect("compatibility inventory");
    let available_axis_values = inventory
        .available_capabilities()
        .iter()
        .flat_map(|capability| capability.authored().values())
        .collect::<BTreeSet<_>>();
    let compatible_axis_values = inventory
        .compatible_cases()
        .iter()
        .flat_map(|case| case.authored().values())
        .collect::<BTreeSet<_>>();
    assert_eq!(compatible_axis_values, available_axis_values);
    for axis in Axis::ALL {
        for value in AxisValue::all_for(axis) {
            assert!(
                inventory
                    .compatible_cases()
                    .iter()
                    .any(|case| case.authored().values().contains(value))
                    || inventory
                        .deferred_capabilities()
                        .iter()
                        .any(|case| case.authored().values().contains(value)),
                "missing executable or deferred witness for {value:?}"
            );
        }
    }

    assert!(inventory.deferred_capabilities().iter().any(|case| {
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
