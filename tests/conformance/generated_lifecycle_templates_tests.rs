use serde_json::Value;

use super::{
    generated_lifecycle_model::{
        AuthorityMode, Axis, AxisValue, LifecycleAction, PathKind, ResultClass, Role, Stage,
        TemplateFamily,
    },
    generated_lifecycle_templates::{
        GenerationError, authored_templates_for_test, build_templates, generated_templates,
    },
    lifecycle_oracle::{
        ActionKind, LifecycleAction as OracleLifecycleAction, LifecycleOracle, OracleStage,
        ReservationState, Role as OracleRole, lower_mcp_intent,
    },
    scenario_model::MAX_STEPS,
    scenario_model::Step,
    scenario_runner::run_validated_scenario_for_generated_test,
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

fn materialize_assignment_authority(
    tool: &str,
    arguments: &serde_json::Map<String, Value>,
    before: &LifecycleOracle,
) -> Value {
    let mut arguments = Value::Object(arguments.clone());
    let Some(current) = before.observation().eligible_action().cloned() else {
        return arguments;
    };
    let authority = if tool == "admin_correct" {
        &mut arguments["correction"]
    } else {
        &mut arguments
    };
    if authority["path"].is_object() {
        authority["path"] = serde_json::json!(current.path().normalized());
    }
    if authority["generation"].is_object() {
        authority["generation"] = serde_json::json!(current.generation());
    }
    if authority["context_digest"].is_object() {
        authority["context_digest"] = serde_json::json!(
            "sha256:0000000000000000000000000000000000000000000000000000000000000000"
        );
    }
    arguments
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
            run_validated_scenario_for_generated_test(prefix).unwrap_or_else(|error| {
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
fn p04_c04_t02_request_correction_capability_matches_actual_request_and_pre_state() {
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
    let mut before = LifecycleOracle::fixtures_for_each_stage()
        .into_iter()
        .find(|oracle| {
            let observation = oracle.observation();
            oracle.is_imported_candidate() && observation.stage() == OracleStage::NotStarted
        })
        .expect("imported candidate fixture state");
    let mut saw_import = false;
    let mut actual_call = None;
    for step in prefix.document().steps() {
        let Step::McpCall {
            id,
            tool,
            arguments,
            ..
        } = step
        else {
            continue;
        };
        if id == capability.call_id() {
            actual_call = Some((
                tool.clone(),
                materialize_assignment_authority(tool, arguments, &before),
            ));
            break;
        }
        if tool == "admin_import" {
            saw_import = true;
            continue;
        }
        let actual_arguments = materialize_assignment_authority(tool, arguments, &before);
        let lowered = lower_mcp_intent(tool, &actual_arguments, &before)
            .expect_action("prefix setup call must lower through the lifecycle oracle");
        if let Some(action) = lowered.lifecycle_action() {
            before = before
                .transition(action.clone())
                .expect_accepted("prefix setup transition must be reachable");
        }
    }
    assert!(saw_import, "correction prefix must retain imported setup");
    let (tool, actual_arguments) = actual_call.expect("capability call in executable prefix");
    let observation = before.observation();
    let current = observation
        .eligible_action()
        .expect("capability pre-state assignment")
        .clone();

    assert_eq!(capability.operation().tool(), tool);
    assert!(
        capability
            .axis_values()
            .contains(&AxisValue::Role(match current.role() {
                OracleRole::Coordinator => Role::Coordinator,
                OracleRole::Worker => Role::Worker,
                OracleRole::Reviewer => Role::Reviewer,
            }))
    );
    assert!(
        capability
            .axis_values()
            .contains(&AxisValue::Stage(match observation.stage() {
                OracleStage::NotStarted => Stage::NotStarted,
                OracleStage::AuthoredPlanning => Stage::AuthoredPlanning,
                OracleStage::PlanningReview => Stage::PlanningReview,
                OracleStage::Implementation => Stage::Implementation,
                OracleStage::TaskReview => Stage::TaskReview,
                OracleStage::HolisticReview => Stage::HolisticReview,
                OracleStage::PublicationEligible => Stage::PublicationEligible,
                OracleStage::Published => Stage::Published,
            }))
    );
    assert_eq!(observation.reservation(), ReservationState::Reserved);
    assert_eq!(current.kind(), ActionKind::PlanningReview);
    let lowered = lower_mcp_intent(&tool, &actual_arguments, &before)
        .expect_action("capability request must lower in its exact reachable pre-state");
    assert_eq!(
        lowered.lifecycle_action(),
        Some(&OracleLifecycleAction::request_correction(current)),
        "the claimed request-correction capability must execute the reviewer-reserved resolve_finding transition"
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
