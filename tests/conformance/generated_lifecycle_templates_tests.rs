use serde_json::Value;

use super::{
    generated_lifecycle_model::{
        AuthorityMode, Axis, AxisValue, LifecycleAction, PathKind, ResultClass, Role, Stage,
        TemplateFamily,
    },
    generated_lifecycle_templates::{
        GenerationError, authored_templates_for_test, build_templates, generated_templates,
    },
    scenario_model::MAX_STEPS,
    scenario_runner::{
        run_validated_scenario_for_generated_test,
        run_validated_scenario_with_open_planning_finding_for_generated_test,
        run_validated_scenario_with_open_planning_finding_without_oracle_for_generated_test,
    },
};

fn remove_step(document: &mut Value, id: &str) {
    document["steps"]
        .as_array_mut()
        .expect("template steps")
        .retain(|step| step["id"] != id);
}

fn step_mut<'a>(document: &'a mut Value, id: &str) -> &'a mut Value {
    document["steps"]
        .as_array_mut()
        .expect("template steps")
        .iter_mut()
        .find(|step| step["id"] == id)
        .expect("named template step")
}

#[test]
fn p04_c04_t02_all_six_families_validate_through_schema_v1_parser() {
    let templates = generated_templates().expect("all generated templates must validate");
    assert_eq!(
        templates
            .families()
            .iter()
            .map(|template| template.family())
            .collect::<Vec<_>>(),
        TemplateFamily::ALL
    );
    for template in templates.families() {
        assert_eq!(
            template.scenario().document().tier().as_str(),
            "comprehensive"
        );
        assert!(!template.capabilities().is_empty());
        assert!(template.max_steps() <= MAX_STEPS);
        for cell in template.capabilities() {
            assert_eq!(
                cell.axis_values().map(|value| value.axis()),
                Axis::ALL,
                "capability cells retain one typed value per closed axis"
            );
            assert!(!cell.operation().tool().is_empty());
            assert!(!cell.client().id().is_empty());
            assert!(!cell.path().is_empty());
            assert!(!cell.call_id().is_empty());
            assert!(!cell.readback_id().is_empty());
        }
        assert!(
            template
                .capabilities()
                .windows(2)
                .all(|cells| cells[0].prefix_len() < cells[1].prefix_len())
        );
    }
    assert_eq!(
        templates.validated_max_steps(),
        templates
            .families()
            .iter()
            .map(|template| template.scenario().document().steps().len())
            .max()
            .expect("six templates")
    );
    assert!(templates.validated_max_steps() <= MAX_STEPS);
}

#[test]
fn p04_c04_t02_all_six_family_programs_execute_through_ordinary_stdio_runner() {
    let templates = generated_templates().expect("all generated templates must validate");
    for template in templates.families() {
        assert_eq!(template.prefixes().len(), template.capabilities().len());
        for (prefix, capability) in template.prefixes().iter().zip(template.capabilities()) {
            let contains_request_correction = prefix
                .document()
                .steps()
                .iter()
                .any(|step| step.id() == "request-correction-call");
            let execution = if capability
                .axis_values()
                .contains(&AxisValue::LifecycleAction(
                    LifecycleAction::RequestCorrection,
                )) {
                run_validated_scenario_with_open_planning_finding_for_generated_test(
                    prefix,
                    "request-correction-call",
                    "finding-request-correction",
                    "P01",
                )
            } else if contains_request_correction {
                run_validated_scenario_with_open_planning_finding_without_oracle_for_generated_test(
                    prefix,
                    "request-correction-call",
                    "finding-request-correction",
                    "P01",
                )
            } else {
                run_validated_scenario_for_generated_test(prefix)
            };
            execution.unwrap_or_else(|error| {
                panic!(
                    "generated {:?} {:?} prefix failed ordinary execution: {error}",
                    template.family(),
                    capability.axis_values()
                )
            });
        }
    }
}

#[test]
fn p04_c04_t02_request_correction_executes_with_exact_oracle_result_and_readback() {
    let templates = generated_templates().expect("all generated templates must validate");
    let template = templates
        .families()
        .iter()
        .find(|template| template.family() == TemplateFamily::CorrectionAndInvalidation)
        .expect("correction template");
    let (capability, prefix) = template
        .capabilities()
        .iter()
        .zip(template.prefixes())
        .find(|(cell, _)| {
            cell.axis_values().contains(&AxisValue::LifecycleAction(
                LifecycleAction::RequestCorrection,
            ))
        })
        .expect("request-correction capability");
    assert!(
        capability
            .axis_values()
            .contains(&AxisValue::ResultClass(ResultClass::Success))
    );
    let report = run_validated_scenario_with_open_planning_finding_for_generated_test(
        prefix,
        capability.call_id(),
        "finding-request-correction",
        capability.path(),
    )
    .expect("request correction must succeed and close its exact oracle readback");
    assert!(
        report.oracle_receipts().contains("request-correction"),
        "successful raw result and public readback must match the oracle transition: {:?}",
        report.oracle_receipts()
    );
}

#[test]
fn p04_c04_t02_closed_stage_path_and_result_values_have_executable_prefixes() {
    let templates = generated_templates().expect("all generated templates must validate");
    let cells = templates
        .families()
        .iter()
        .flat_map(|template| {
            template
                .capabilities()
                .iter()
                .copied()
                .zip(template.prefixes())
        })
        .collect::<Vec<_>>();

    for stage in Stage::ALL {
        assert!(
            cells
                .iter()
                .any(|(cell, _)| cell.axis_values().contains(&AxisValue::Stage(stage))),
            "missing executable stage capability {stage:?}"
        );
    }
    for path_kind in PathKind::ALL {
        assert!(
            cells
                .iter()
                .any(|(cell, _)| cell.axis_values().contains(&AxisValue::PathKind(path_kind))),
            "missing executable path-kind capability {path_kind:?}"
        );
    }
    for result_class in ResultClass::ALL {
        assert!(
            cells.iter().any(|(cell, _)| cell
                .axis_values()
                .contains(&AxisValue::ResultClass(result_class))),
            "missing executable result-class capability {result_class:?}"
        );
    }

    let (_, stale_prefix) = cells
        .iter()
        .find(|(cell, _)| {
            let values = cell.axis_values();
            values.contains(&AxisValue::AuthorityMode(AuthorityMode::StaleGeneration))
                && values.contains(&AxisValue::ResultClass(ResultClass::StaleGeneration))
        })
        .expect("stale authority must execute as stale_generation");
    run_validated_scenario_for_generated_test(stale_prefix)
        .expect("stale-generation prefix must pass through ordinary stdio");
}

#[test]
fn p04_c04_t02_missing_family_is_typed_error_without_canonical_fallback() {
    let mut authored = authored_templates_for_test();
    authored.remove(TemplateFamily::ImportedCandidate);
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::MissingFamily(
            TemplateFamily::ImportedCandidate
        ))
    ));
}

#[test]
fn p04_c04_t02_missing_capability_or_required_call_and_readback_rejects() {
    let mut authored = authored_templates_for_test();
    authored
        .template_mut(TemplateFamily::ReservationAndReturn)
        .capabilities_mut()
        .clear();
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::MissingCapability {
            family: TemplateFamily::ReservationAndReturn
        })
    ));

    let mut authored = authored_templates_for_test();
    remove_step(
        authored
            .template_mut(TemplateFamily::FreshLifecycle)
            .document_mut(),
        "fresh-start-call",
    );
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::MissingOperation {
            family: TemplateFamily::FreshLifecycle,
            action: LifecycleAction::FreshStart
        })
    ));

    let mut authored = authored_templates_for_test();
    remove_step(
        authored
            .template_mut(TemplateFamily::FreshLifecycle)
            .document_mut(),
        "fresh-start-readback",
    );
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::MissingReadback {
            family: TemplateFamily::FreshLifecycle,
            action: LifecycleAction::FreshStart
        })
    ));
}

#[test]
fn p04_c04_t02_wrong_role_client_or_path_rejects_before_startup() {
    let mut authored = authored_templates_for_test();
    authored
        .template_mut(TemplateFamily::FreshLifecycle)
        .capabilities_mut()[0]
        .set_role_for_test(Role::Worker);
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::CapabilityMismatch {
            family: TemplateFamily::FreshLifecycle,
            action: LifecycleAction::FreshStart
        })
    ));

    let mut authored = authored_templates_for_test();
    step_mut(
        authored
            .template_mut(TemplateFamily::FreshLifecycle)
            .document_mut(),
        "fresh-start-call",
    )["client"] = Value::String("undeclared-client".to_owned());
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::CapabilityMismatch {
            family: TemplateFamily::FreshLifecycle,
            action: LifecycleAction::FreshStart
        })
    ));

    let mut authored = authored_templates_for_test();
    step_mut(
        authored
            .template_mut(TemplateFamily::FreshLifecycle)
            .document_mut(),
        "fresh-start-call",
    )["arguments"]["path"] = Value::String("P02".to_owned());
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::CapabilityMismatch {
            family: TemplateFamily::FreshLifecycle,
            action: LifecycleAction::FreshStart
        })
    ));
}

#[test]
fn p04_c04_t02_downstream_assignment_authority_must_use_exact_captures() {
    let mut authored = authored_templates_for_test();
    step_mut(
        authored
            .template_mut(TemplateFamily::ReservationAndReturn)
            .document_mut(),
        "return-call",
    )["arguments"]["generation"] = serde_json::json!(1);
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::CapabilityMismatch {
            family: TemplateFamily::ReservationAndReturn,
            action: LifecycleAction::ReturnAssignment
        })
    ));
}

#[test]
fn p04_c04_t02_imported_candidate_cannot_be_forced_through_fresh_setup() {
    let mut authored = authored_templates_for_test();
    authored.replace_document_from(
        TemplateFamily::ImportedCandidate,
        TemplateFamily::FreshLifecycle,
    );
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::FamilySetup {
            family: TemplateFamily::ImportedCandidate
        })
    ));
}

#[test]
fn p04_c04_t02_dropped_operation_or_reordered_prefix_rejects() {
    let mut authored = authored_templates_for_test();
    remove_step(
        authored
            .template_mut(TemplateFamily::PostHolisticPublication)
            .document_mut(),
        "publication-attest-call",
    );
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::MissingOperation {
            family: TemplateFamily::PostHolisticPublication,
            action: LifecycleAction::AttestPublication
        })
    ));

    let mut authored = authored_templates_for_test();
    let document = authored
        .template_mut(TemplateFamily::FreshLifecycle)
        .document_mut();
    let steps = document["steps"].as_array_mut().expect("template steps");
    let call = steps
        .iter()
        .position(|step| step["id"] == "fresh-start-call")
        .expect("call step");
    let readback = steps
        .iter()
        .position(|step| step["id"] == "fresh-start-readback")
        .expect("readback step");
    steps.swap(call, readback);
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::PrefixOrder {
            family: TemplateFamily::FreshLifecycle
        })
    ));
}

#[test]
fn p04_c04_t02_narrative_witness_cannot_replace_public_operation() {
    let mut authored = authored_templates_for_test();
    let document = authored
        .template_mut(TemplateFamily::FreshLifecycle)
        .document_mut();
    document["summary"] =
        Value::String("fresh-start-call happened and its readback succeeded".to_owned());
    remove_step(document, "fresh-start-call");
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::MissingOperation {
            family: TemplateFamily::FreshLifecycle,
            action: LifecycleAction::FreshStart
        })
    ));
}

#[test]
fn p04_c04_t02_builder_has_no_filter_map_or_dependency_shape_content() {
    let source = include_str!("generated_lifecycle_templates.rs");
    assert!(!source.contains("filter_map"));

    let mut authored = authored_templates_for_test();
    step_mut(
        authored
            .template_mut(TemplateFamily::FreshLifecycle)
            .document_mut(),
        "fresh-start-call",
    )["arguments"]["dependency"] = Value::String("fan-in".to_owned());
    assert!(matches!(
        build_templates(authored),
        Err(GenerationError::DependencyContent {
            family: TemplateFamily::FreshLifecycle
        })
    ));
}
