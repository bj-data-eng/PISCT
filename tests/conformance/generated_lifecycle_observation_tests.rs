use serde_json::{Value, json};

use super::{
    generated_lifecycle_compatibility::derive_pair_inventories,
    generated_lifecycle_model::{
        AuthorityMode, AxisValue, CompatibleLifecycleCase, LifecycleAction, ObservedLifecycleTuple,
        PathKind, ResultClass, Role, Stage,
    },
    generated_lifecycle_observation::{
        DerivedCoverage, ReceiptAudit, ReceiptMismatch, canonical_semantic_json_for_test,
        derive_action_for_test, sha256_hex,
    },
    generated_lifecycle_receipt::{GeneratedReceiptSelection, receipt_from_values_for_test},
    generated_lifecycle_receipt_projection::ReceiptObservationProjection,
    generated_lifecycle_templates::generated_templates,
    scenario_runner::run_validated_scenario_for_generated_receipt_test,
};

#[test]
fn planning_review_admin_returns_derive_request_correction_without_rewriting_other_returns() {
    let expected = [
        (
            "return_assignment",
            "planning_review",
            "reviewer",
            LifecycleAction::RequestCorrection,
        ),
        (
            "release_reservation",
            "planning_review",
            "reviewer",
            LifecycleAction::RequestCorrection,
        ),
        (
            "return_assignment",
            "author",
            "coordinator",
            LifecycleAction::ReturnAssignment,
        ),
        (
            "release_reservation",
            "author",
            "coordinator",
            LifecycleAction::ReturnAssignment,
        ),
    ];

    for (operation, before_kind, before_role, expected_action) in expected {
        let semantic = json!({
            "actual_tool": "admin_correct",
            "normalized_request_arguments": {
                "correction": {
                    "operation": operation,
                    "path": "P01",
                    "generation": 1,
                    "context_digest": "sha256:assignment-key",
                    "reason": "return generated assignment"
                }
            },
            "oracle_transition": {
                "before": {
                    "eligible_action": {
                        "generation": 1,
                        "kind": before_kind,
                        "path": "P01",
                        "role": before_role,
                        "state": "reserved"
                    }
                },
                "selected": {
                    "action": match expected_action {
                        LifecycleAction::RequestCorrection => "request_correction",
                        LifecycleAction::ReturnAssignment => "return_assignment",
                        _ => unreachable!("closed expected admin-return actions"),
                    },
                    "role": before_role,
                    "target": "P01"
                }
            }
        });

        assert_eq!(
            derive_action_for_test(&semantic),
            Ok(expected_action),
            "admin_correct {operation} from {before_kind}"
        );
    }
}

#[test]
fn p04_c04_t06_real_closed_receipt_derives_without_diagnostic_authority() {
    let templates = generated_templates().expect("generated templates");
    let template = &templates.families()[0];
    let capability = template.capabilities()[0];
    let prefix = &template.prefixes()[0];
    let selection = GeneratedReceiptSelection::for_capability(
        super::generated_lifecycle_model::FrozenSeed::from_compatibility(),
        1,
        template.family(),
        prefix.document().id(),
        &capability,
    );
    let report = run_validated_scenario_for_generated_receipt_test(prefix, selection)
        .expect("real generated prefix");
    let receipt = &report.generated_lifecycle_receipts()[0];
    let projection = receipt.observation_projection();
    let expected = compatible_case(capability.axis_values());
    let observed =
        ObservedLifecycleTuple::try_from(audit(projection, &expected)).unwrap_or_else(|error| {
            panic!(
                "real authoritative receipt derives: {error:?}\n{}",
                receipt.semantic_value()
            )
        });
    assert_eq!(observed.values(), &capability.axis_values());
}

#[test]
fn accepted_request_correction_projection_matches_strict_transition() {
    assert_real_capability_projection(LifecycleAction::RequestCorrection, "return-assignment-call");
}

#[test]
fn accepted_publication_attestation_projection_matches_strict_transition() {
    assert_real_capability_projection(
        LifecycleAction::AttestPublication,
        "publication-attest-call",
    );
}

fn assert_real_capability_projection(action: LifecycleAction, call_id: &str) {
    let templates = generated_templates().expect("generated templates");
    let (template, index, capability) = templates
        .families()
        .iter()
        .find_map(|template| {
            template
                .capabilities()
                .iter()
                .enumerate()
                .find(|(_, capability)| {
                    capability.axis_values()[0] == AxisValue::LifecycleAction(action)
                        && capability.call_id() == call_id
                })
                .map(|(index, capability)| (template, index, *capability))
        })
        .expect("generated action capability");
    let prefix = &template.prefixes()[index];
    let selection = GeneratedReceiptSelection::for_capability(
        super::generated_lifecycle_model::FrozenSeed::from_compatibility(),
        1,
        template.family(),
        prefix.document().id(),
        &capability,
    );
    let report = run_validated_scenario_for_generated_receipt_test(prefix, selection)
        .expect("generated action prefix");
    let receipt = &report.generated_lifecycle_receipts()[0];
    let expected = compatible_case(capability.axis_values());
    ObservedLifecycleTuple::try_from(audit(receipt.observation_projection(), &expected))
        .unwrap_or_else(|error| {
            panic!(
                "{action:?} projection matches strict transition: {error:?}\n{}",
                receipt.semantic_value()["oracle_transition"]
            )
        });
}

fn expected_values() -> [AxisValue; 6] {
    [
        AxisValue::LifecycleAction(LifecycleAction::Complete),
        AxisValue::Role(Role::Worker),
        AxisValue::Stage(Stage::Implementation),
        AxisValue::PathKind(PathKind::FirstTask),
        AxisValue::AuthorityMode(AuthorityMode::Authorized),
        AxisValue::ResultClass(ResultClass::Success),
    ]
}

fn expected_case() -> CompatibleLifecycleCase {
    derive_pair_inventories()
        .expect("compatible inventory")
        .compatible_cases()
        .iter()
        .find(|case| case.authored().values() == &expected_values())
        .expect("worker completion witness")
        .clone()
}

fn semantic_fixture() -> Value {
    json!({
        "actual_tool": "coordinator_submit",
        "normalized_request_arguments": {
            "context_digest": "sha256:assignment-key",
            "generation": 1,
            "outcome": "completed",
            "path": "P01/I01/S01/C01/T01"
        },
        "client_workspace": "repo-sha256:worker",
        "target": "P01/I01/S01/C01/T01",
        "normalized_public_pre_state": {
            "lifecycle_revision": 7,
            "stage": "implementation",
            "task_order": ["P01/I01/S01/C01/T01", "P01/I01/S01/C01/T02"]
        },
        "oracle_revision_before": 7,
        "raw_result": {
            "content": [],
            "isError": false,
            "structuredContent": {
                "context_digest": "sha256:assignment-key",
                "detail": "Completed",
                "operation": "coordinator_submit",
                "path": "P01/I01/S01/C01/T01",
                "workspace_cursor": 1
            }
        },
        "normalized_public_post_state": {
            "lifecycle_revision": 8,
            "stage": "implementation",
            "task_order": ["P01/I01/S01/C01/T01", "P01/I01/S01/C01/T02"]
        },
        "oracle_transition": {
            "after": {
                "cursor_effect": "unchanged",
                "eligible_action": {"generation":1,"kind":"task_review","path":"P01/I01/S01/C01/T01","role":"reviewer","state":"pending"},
                "eligible_dependencies": [],
                "invalidated_paths": [],
                "last_error": null,
                "lifecycle_revision": 8,
                "public_readback_stage": "implementation",
                "reservation": "available",
                "stage": "task_review",
                "task_one": {"implementation_accepted":true,"review_accepted":false},
                "task_two": {"implementation_accepted":false,"review_accepted":false},
                "task_two_readiness": "blocked"
            },
            "before": {
                "cursor_effect": "unchanged",
                "eligible_action": {"generation":1,"kind":"implement","path":"P01/I01/S01/C01/T01","role":"worker","state":"reserved"},
                "eligible_dependencies": [],
                "invalidated_paths": [],
                "last_error": null,
                "lifecycle_revision": 7,
                "public_readback_stage": "implementation",
                "reservation": "reserved",
                "stage": "implementation",
                "task_one": {"implementation_accepted":false,"review_accepted":false},
                "task_two": {"implementation_accepted":false,"review_accepted":false},
                "task_two_readiness": "blocked"
            },
            "normalized_public_after": {
                "lifecycle_revision": 8,
                "stage": "implementation",
                "task_order": ["P01/I01/S01/C01/T01", "P01/I01/S01/C01/T02"]
            },
            "normalized_public_before": {
                "lifecycle_revision": 7,
                "stage": "implementation",
                "task_order": ["P01/I01/S01/C01/T01", "P01/I01/S01/C01/T02"]
            },
            "outcome": "accepted",
            "selected": {"action": "complete", "role": "worker", "target": "P01/I01/S01/C01/T01"},
            "selection_basis": {"imported_candidate":false}
        },
        "closed_assignment_ledger": [{
            "action": "implement",
            "assignment_key": "sha256:assignment-key",
            "generation": 1,
            "path": "P01/I01/S01/C01/T01",
            "workspace": "repo-sha256:worker"
        }],
        "pending_expectation_closed": true
    })
}

fn receipt() -> ReceiptObservationProjection {
    receipt_from_semantic(semantic_fixture())
}

fn receipt_from_semantic(semantic: Value) -> ReceiptObservationProjection {
    ReceiptObservationProjection::from_values_for_test(semantic)
        .expect("authoritative observation projection fixture")
}

fn audit<'a>(
    receipt: &'a ReceiptObservationProjection,
    expected: &'a CompatibleLifecycleCase,
) -> ReceiptAudit<'a> {
    ReceiptAudit { receipt, expected }
}

fn mutate(
    receipt: &ReceiptObservationProjection,
    pointer: &str,
    value: Value,
) -> ReceiptObservationProjection {
    receipt
        .with_semantic_mutation_for_test(pointer, value)
        .expect("valid receipt-shaped mutation")
}

fn remove(receipt: &ReceiptObservationProjection, pointer: &str) -> ReceiptObservationProjection {
    let mut semantic = receipt.semantic_value();
    let (parent, key) = pointer.rsplit_once('/').expect("JSON pointer has a parent");
    semantic
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .and_then(|object| object.remove(key))
        .expect("receipt fixture field exists");
    receipt_from_semantic(semantic)
}

fn complete_public_status(action: Value) -> Value {
    json!({
        "content": [],
        "isError": false,
        "structuredContent": {
            "scope": {
                "actions": [action],
                "findings": [],
                "generated_operation": null,
                "git_evidence": {
                    "direct": {"aggregation":"direct","commits":[],"spans":[]},
                    "path": "P01/I01/S01/C01/T01",
                    "recursive": {"aggregation":"recursive","commits":[],"spans":[]}
                },
                "lifecycle_stage": "implementation",
                "planning": {
                    "accepted": null,
                    "candidate": {"snapshot_digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","snapshot_id":"candidate"},
                    "interrupted_stage": null
                },
                "publication": null,
                "scope": "P01/I01/S01/C01/T01"
            },
            "workspace": {
                "cursor": 1,
                "project_paths": ["P01"],
                "registered": true,
                "workspace_key": "repo-sha256:worker"
            }
        }
    })
}

fn complete_action(kind: &str, role: &str, stage: &str, state: &str) -> Value {
    json!({
        "action": kind,
        "assignment": null,
        "dependencies": [],
        "generation": 1,
        "path": "P01/I01/S01/C01/T01",
        "persisted_gate": null,
        "reservation": null,
        "role": role,
        "selected_snapshot": {"snapshot_digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","snapshot_id":"candidate"},
        "stage": stage,
        "state": state
    })
}

fn complete_projection_receipt() -> ReceiptObservationProjection {
    let mut semantic = semantic_fixture();
    let before = complete_public_status(complete_action(
        "implement",
        "worker",
        "implementation",
        "checked_out",
    ));
    let after = complete_public_status(complete_action(
        "review",
        "reviewer",
        "task_review",
        "pending",
    ));
    semantic["normalized_public_pre_state"] = before.clone();
    semantic["oracle_transition"]["normalized_public_before"] = before;
    semantic["normalized_public_post_state"] = after.clone();
    semantic["oracle_transition"]["normalized_public_after"] = after;
    semantic["raw_result"] = json!({
        "content": [],
        "isError": false,
        "structuredContent": {
            "context_digest": "sha256:assignment-key",
            "detail": "Completed",
            "operation": "coordinator_submit",
            "path": "P01/I01/S01/C01/T01",
            "workspace_cursor": 1
        }
    });
    receipt_from_semantic(semantic)
}

#[test]
fn complete_receipt_rejects_published_successor_with_matching_revision_and_task_bits() {
    let receipt = complete_projection_receipt();
    let receipt = mutate(
        &receipt,
        "/oracle_transition/after/stage",
        json!("published"),
    );
    let receipt = mutate(
        &receipt,
        "/oracle_transition/after/public_readback_stage",
        json!("complete"),
    );
    let receipt = mutate(
        &receipt,
        "/oracle_transition/after/eligible_action",
        Value::Null,
    );
    let receipt = mutate(
        &receipt,
        "/oracle_transition/normalized_public_after/structuredContent/scope/lifecycle_stage",
        json!("complete"),
    );
    let receipt = mutate(
        &receipt,
        "/normalized_public_post_state/structuredContent/scope/lifecycle_stage",
        json!("complete"),
    );

    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&receipt, &expected_case())),
        Err(ReceiptMismatch::Closure)
    );
}

#[test]
fn complete_receipt_rejects_action_reservation_generation_and_no_effect_successors() {
    let expected = expected_case();
    for (pointer, value) in [
        (
            "/oracle_transition/after/eligible_action/kind",
            json!("holistic_review"),
        ),
        ("/oracle_transition/after/reservation", json!("reserved")),
        (
            "/oracle_transition/after/eligible_action/generation",
            json!(2),
        ),
    ] {
        let changed = mutate(&complete_projection_receipt(), pointer, value);
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&changed, &expected)),
            Err(ReceiptMismatch::Closure),
            "impossible Complete successor at {pointer}"
        );
    }

    let mut no_effect = complete_projection_receipt().semantic_value();
    no_effect["oracle_transition"]["after"] = no_effect["oracle_transition"]["before"].clone();
    no_effect["oracle_transition"]["normalized_public_after"] =
        no_effect["oracle_transition"]["normalized_public_before"].clone();
    no_effect["normalized_public_post_state"] = no_effect["normalized_public_pre_state"].clone();
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&receipt_from_semantic(no_effect), &expected)),
        Err(ReceiptMismatch::Closure),
        "Complete cannot claim success without its exact state transition"
    );
}

#[test]
fn p04_c04_t06_sha256_matches_empty_and_abc_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn p04_c04_t06_derives_all_axes_pairs_transition_and_digest_from_authoritative_receipt() {
    let receipt = receipt();
    let expected = expected_case();
    let observed =
        ObservedLifecycleTuple::try_from(audit(&receipt, &expected)).expect("observed tuple");
    assert_eq!(observed.values(), &expected_values());

    let coverage = DerivedCoverage::try_from(audit(&receipt, &expected)).expect("derived coverage");
    assert_eq!(coverage.tuple(), &observed);
    assert_eq!(coverage.pairs().len(), 15);
    assert_eq!(coverage.transition(), "implementation|complete|success");
    assert!(coverage.semantic_digest().starts_with("sha256:"));
    assert_eq!(coverage.semantic_digest().len(), 71);
    let canonical = canonical_semantic_json_for_test(&receipt, &observed);
    const CANONICAL_RECEIPT: &str = r#"{"normalized_actual_request":{"arguments":{"context_digest":"sha256:assignment-key","generation":1,"outcome":"completed","path":"P01/I01/S01/C01/T01"},"tool":"coordinator_submit"},"client_workspace":"repo-sha256:worker","target":"P01/I01/S01/C01/T01","normalized_public_pre_state":{"lifecycle_revision":7,"stage":"implementation","task_order":["P01/I01/S01/C01/T01","P01/I01/S01/C01/T02"]},"oracle_revision_before":7,"oracle_transition":{"after":{"cursor_effect":"unchanged","eligible_action":{"generation":1,"kind":"task_review","path":"P01/I01/S01/C01/T01","role":"reviewer","state":"pending"},"eligible_dependencies":[],"invalidated_paths":[],"last_error":null,"lifecycle_revision":8,"public_readback_stage":"implementation","reservation":"available","stage":"task_review","task_one":{"implementation_accepted":true,"review_accepted":false},"task_two":{"implementation_accepted":false,"review_accepted":false},"task_two_readiness":"blocked"},"before":{"cursor_effect":"unchanged","eligible_action":{"generation":1,"kind":"implement","path":"P01/I01/S01/C01/T01","role":"worker","state":"reserved"},"eligible_dependencies":[],"invalidated_paths":[],"last_error":null,"lifecycle_revision":7,"public_readback_stage":"implementation","reservation":"reserved","stage":"implementation","task_one":{"implementation_accepted":false,"review_accepted":false},"task_two":{"implementation_accepted":false,"review_accepted":false},"task_two_readiness":"blocked"},"normalized_public_after":{"lifecycle_revision":8,"stage":"implementation","task_order":["P01/I01/S01/C01/T01","P01/I01/S01/C01/T02"]},"normalized_public_before":{"lifecycle_revision":7,"stage":"implementation","task_order":["P01/I01/S01/C01/T01","P01/I01/S01/C01/T02"]},"outcome":"accepted","selected":{"action":"complete","role":"worker","target":"P01/I01/S01/C01/T01"},"selection_basis":{"imported_candidate":false}},"raw_result":{"content":[],"isError":false,"structuredContent":{"context_digest":"sha256:assignment-key","detail":"Completed","operation":"coordinator_submit","path":"P01/I01/S01/C01/T01","workspace_cursor":1}},"normalized_public_post_state":{"lifecycle_revision":8,"stage":"implementation","task_order":["P01/I01/S01/C01/T01","P01/I01/S01/C01/T02"]},"closed_assignment_ledger":[{"action":"implement","assignment_key":"sha256:assignment-key","generation":1,"path":"P01/I01/S01/C01/T01","workspace":"repo-sha256:worker"}],"observed_lifecycle_tuple":{"authority_mode":"authorized","lifecycle_action":"complete","path_kind":"first task","result_class":"success","role":"worker","stage":"implementation"}}"#;
    assert_eq!(canonical, CANONICAL_RECEIPT);
    assert_eq!(
        coverage.semantic_digest(),
        "sha256:bdcfd671bb1d4cd87ee7e1cb3d75fc8947707ebdd0eceb14b560533ddde0e95b"
    );
    assert!(canonical.starts_with("{\"normalized_actual_request\":"));
    assert!(canonical.ends_with('}'));
    for excluded in ["seed", "ordinal", "family", "case", "step", "label"] {
        assert!(!canonical.contains(&format!("\"{excluded}\"")));
    }
    let keys = [
        "normalized_actual_request",
        "client_workspace",
        "target",
        "normalized_public_pre_state",
        "oracle_revision_before",
        "oracle_transition",
        "raw_result",
        "normalized_public_post_state",
        "closed_assignment_ledger",
        "observed_lifecycle_tuple",
    ];
    assert!(
        keys.windows(2)
            .all(|pair| canonical.find(&format!("\"{}\"", pair[0])).unwrap()
                < canonical.find(&format!("\"{}\"", pair[1])).unwrap())
    );
    assert!(!canonical.contains("\"pending_expectation_closed\""));
}

#[test]
fn p04_c04_t06_task_position_comes_only_from_normalized_public_order() {
    let mut reordered = semantic_fixture();
    let task_order = json!(["P01/I01/S01/C01/T02", "P01/I01/S01/C01/T01"]);
    reordered["normalized_public_pre_state"]["task_order"] = task_order.clone();
    reordered["oracle_transition"]["normalized_public_before"]["task_order"] = task_order.clone();
    reordered["normalized_public_post_state"]["task_order"] = task_order.clone();
    reordered["oracle_transition"]["normalized_public_after"]["task_order"] = task_order;
    let reordered = receipt_from_semantic(reordered);
    let mut values = expected_values();
    values[3] = AxisValue::PathKind(PathKind::SecondTask);
    let expected = compatible_case(values);
    let observed = ObservedLifecycleTuple::try_from(audit(&reordered, &expected))
        .expect("stable normalized order makes the target the second task");
    assert_eq!(
        observed.values()[3],
        AxisValue::PathKind(PathKind::SecondTask)
    );
}

#[test]
fn p04_c04_t06_rules_one_to_four_reject_request_role_stage_and_target_ambiguity() {
    let expected = expected_case();
    for (pointer, value, error) in [
        (
            "/actual_tool",
            json!("Coordinator_Submit"),
            ReceiptMismatch::Action,
        ),
        (
            "/normalized_request_arguments/outcome",
            json!("COMPLETED"),
            ReceiptMismatch::Action,
        ),
        (
            "/oracle_transition/selected/action",
            Value::Null,
            ReceiptMismatch::Action,
        ),
        (
            "/oracle_transition/selected",
            json!([{"action":"complete"}, {"action":"accept_review"}]),
            ReceiptMismatch::Action,
        ),
        (
            "/oracle_transition/before/eligible_action/role",
            json!(["worker", "reviewer"]),
            ReceiptMismatch::Role,
        ),
        (
            "/oracle_transition/selected/role",
            Value::Null,
            ReceiptMismatch::Role,
        ),
        (
            "/oracle_transition/before/eligible_action/role",
            json!("reviewer"),
            ReceiptMismatch::Role,
        ),
        (
            "/normalized_public_pre_state/stage",
            json!("task_review"),
            ReceiptMismatch::Stage,
        ),
        (
            "/oracle_transition/before/stage",
            Value::Null,
            ReceiptMismatch::Stage,
        ),
        (
            "/normalized_public_pre_state/oracle_stage",
            json!("holistic_review"),
            ReceiptMismatch::Stage,
        ),
        (
            "/normalized_public_pre_state/task_order",
            json!(["P01/I01/S01/C01/T01", "P01/I01/S01/C01/T01"]),
            ReceiptMismatch::Target,
        ),
        (
            "/target",
            json!("p01/i01/s01/c01/t01"),
            ReceiptMismatch::Target,
        ),
        ("/target", Value::Null, ReceiptMismatch::Target),
    ] {
        let changed = mutate(&receipt(), pointer, value);
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&changed, &expected)),
            Err(error),
            "mutation {pointer}"
        );
    }
}

#[test]
fn p04_c04_t06_action_role_and_target_are_reconstructed_without_oracle_labels() {
    let expected = expected_case();
    let mut record_completion_values = expected_values();
    record_completion_values[0] = AxisValue::LifecycleAction(LifecycleAction::RecordCompletion);
    let relabeled = mutate(
        &receipt(),
        "/oracle_transition/selected/action",
        json!("record_completion"),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(
            &relabeled,
            &synthetic_case(record_completion_values)
        )),
        Err(ReceiptMismatch::Action),
        "a completed implementation assignment selects complete, not record completion"
    );

    let mut missing_capability = semantic_fixture();
    missing_capability["oracle_transition"]["before"]["eligible_action"]
        .as_object_mut()
        .expect("eligible action")
        .remove("role");
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(
            &receipt_from_semantic(missing_capability),
            &expected
        )),
        Err(ReceiptMismatch::Role),
        "a multi-role request needs an independently recorded caller capability"
    );

    let mut unknown = semantic_fixture();
    let unknown_path = json!("P99/I99/S99/C99/T99");
    unknown["target"] = unknown_path.clone();
    unknown["normalized_request_arguments"]["path"] = unknown_path.clone();
    unknown["oracle_transition"]["selected"]["target"] = unknown_path.clone();
    unknown["normalized_public_pre_state"]["task_order"] =
        json!(["P99/I99/S99/C99/T99", "P99/I99/S99/C99/T98"]);
    unknown["normalized_public_post_state"]["task_order"] =
        json!(["P99/I99/S99/C99/T99", "P99/I99/S99/C99/T98"]);
    unknown["closed_assignment_ledger"][0]["path"] = unknown_path;
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&receipt_from_semantic(unknown), &expected)),
        Err(ReceiptMismatch::Target),
        "syntactically shaped paths outside the typed fixture hierarchy are not targets"
    );
}

#[test]
fn p04_c04_t06_authority_precedence_is_workspace_then_key_then_generation_then_authorized() {
    let base = receipt();
    let wrong_workspace = mutate(
        &mutate(
            &mutate(
                &base,
                "/closed_assignment_ledger/0/workspace",
                json!("repo-sha256:other"),
            ),
            "/closed_assignment_ledger/0/assignment_key",
            json!("sha256:other"),
        ),
        "/closed_assignment_ledger/0/generation",
        json!(99),
    );
    let wrong_workspace = mutate(
        &wrong_workspace,
        "/raw_result",
        json!({"isError":true,"structuredContent":{"code":"authorization_denied"}}),
    );
    let mut wrong_workspace_values = expected_values();
    wrong_workspace_values[4] = AxisValue::AuthorityMode(AuthorityMode::WrongWorkspace);
    wrong_workspace_values[5] = AxisValue::ResultClass(ResultClass::AuthorizationDenied);
    let wrong_workspace_case = synthetic_case(wrong_workspace_values);
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&wrong_workspace, &wrong_workspace_case))
            .expect("wrong workspace")
            .authority_mode(),
        AuthorityMode::WrongWorkspace
    );

    let wrong_key = mutate(
        &mutate(
            &base,
            "/closed_assignment_ledger/0/assignment_key",
            json!("sha256:other"),
        ),
        "/closed_assignment_ledger/0/generation",
        json!(99),
    );
    let wrong_key = mutate(
        &wrong_key,
        "/raw_result",
        json!({"isError":true,"structuredContent":{"code":"coordination_rejected"}}),
    );
    let mut wrong_key_values = expected_values();
    wrong_key_values[4] = AxisValue::AuthorityMode(AuthorityMode::WrongAssignmentKey);
    wrong_key_values[5] = AxisValue::ResultClass(ResultClass::CoordinationRejected);
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&wrong_key, &synthetic_case(wrong_key_values)))
            .expect("wrong key")
            .authority_mode(),
        AuthorityMode::WrongAssignmentKey
    );

    let stale = mutate(&base, "/closed_assignment_ledger/0/generation", json!(2));
    let stale = mutate(
        &stale,
        "/raw_result",
        json!({"isError":true,"structuredContent":{"code":"stale_generation"}}),
    );
    let mut stale_values = expected_values();
    stale_values[4] = AxisValue::AuthorityMode(AuthorityMode::StaleGeneration);
    stale_values[5] = AxisValue::ResultClass(ResultClass::StaleGeneration);
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&stale, &synthetic_case(stale_values)))
            .expect("stale")
            .authority_mode(),
        AuthorityMode::StaleGeneration
    );
}

fn compatible_case(values: [AxisValue; 6]) -> CompatibleLifecycleCase {
    derive_pair_inventories()
        .expect("inventory")
        .compatible_cases()
        .iter()
        .find(|case| case.authored().values() == &values)
        .cloned()
        .unwrap_or_else(|| synthetic_case(values))
}

fn synthetic_case(values: [AxisValue; 6]) -> CompatibleLifecycleCase {
    use super::generated_lifecycle_model::{
        FrozenSeed, GeneratedLifecycleAxes, TemplateFamily, TemplatePrefix,
    };
    let authored = GeneratedLifecycleAxes::new(FrozenSeed::from_compatibility())
        .author(values)
        .expect("ordered tuple");
    CompatibleLifecycleCase::from_compatibility(
        authored,
        TemplatePrefix::from_compatibility(
            TemplateFamily::CrossWorkspaceAuthority,
            1,
            "test-audit",
        ),
    )
}

#[test]
fn p04_c04_t06_rules_five_to_seven_reject_result_revision_transition_closure_and_tuple_mismatch() {
    let expected = expected_case();
    for (pointer, value, error) in [
        (
            "/raw_result/structuredContent/code",
            json!("unknown_result"),
            ReceiptMismatch::Result,
        ),
        (
            "/raw_result/structuredContent/code",
            json!("Coordination_Rejected"),
            ReceiptMismatch::Result,
        ),
        ("/raw_result/isError", Value::Null, ReceiptMismatch::Result),
        (
            "/closed_assignment_ledger",
            Value::Null,
            ReceiptMismatch::Authority,
        ),
        (
            "/client_workspace",
            json!("repo-sha256:other"),
            ReceiptMismatch::Authority,
        ),
        ("/oracle_revision_before", json!(9), ReceiptMismatch::Stage),
        (
            "/oracle_transition/selected/action",
            json!("accept_review"),
            ReceiptMismatch::Action,
        ),
        (
            "/oracle_transition/after/stage",
            json!("holistic_review"),
            ReceiptMismatch::Closure,
        ),
        (
            "/normalized_public_post_state/stage",
            json!("holistic_review"),
            ReceiptMismatch::Closure,
        ),
        (
            "/pending_expectation_closed",
            json!(false),
            ReceiptMismatch::Closure,
        ),
    ] {
        let changed = mutate(&receipt(), pointer, value);
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&changed, &expected)),
            Err(error),
            "mutation {pointer}"
        );
    }
    let other = synthetic_case([
        AxisValue::LifecycleAction(LifecycleAction::Complete),
        AxisValue::Role(Role::Worker),
        AxisValue::Stage(Stage::Implementation),
        AxisValue::PathKind(PathKind::SecondTask),
        AxisValue::AuthorityMode(AuthorityMode::Authorized),
        AxisValue::ResultClass(ResultClass::Success),
    ]);
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&receipt(), &other)),
        Err(ReceiptMismatch::Closure)
    );

    let inconsistent = mutate(
        &receipt(),
        "/closed_assignment_ledger/0/workspace",
        json!("repo-sha256:other"),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&inconsistent, &expected)),
        Err(ReceiptMismatch::Authority)
    );

    let action_and_later_rules = mutate(
        &mutate(&receipt(), "/actual_tool", json!("unknown_lifecycle_tool")),
        "/pending_expectation_closed",
        json!(false),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&action_and_later_rules, &expected)),
        Err(ReceiptMismatch::Action),
        "rule one must reject before the later closure mismatch"
    );
}

#[test]
fn p04_c04_t06_ledger_result_envelope_and_full_readback_closure_fail_closed() {
    let expected = expected_case();

    let mut duplicate_ledger = semantic_fixture();
    let duplicate = duplicate_ledger["closed_assignment_ledger"][0].clone();
    duplicate_ledger["closed_assignment_ledger"]
        .as_array_mut()
        .expect("ledger array")
        .push(duplicate);
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(
            &receipt_from_semantic(duplicate_ledger),
            &expected
        )),
        Err(ReceiptMismatch::Authority),
        "duplicate authority facts are ambiguity, not wrong authority"
    );

    let malformed_ledger = mutate(
        &receipt(),
        "/closed_assignment_ledger/0/action",
        json!(["implement"]),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&malformed_ledger, &expected)),
        Err(ReceiptMismatch::Authority),
        "every ledger entry must be a fully typed authority fact"
    );

    let malformed_success = mutate(
        &receipt(),
        "/raw_result/structuredContent",
        json!("not-an-object"),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&malformed_success, &expected)),
        Err(ReceiptMismatch::Result),
        "isError false still requires the exact structured success envelope"
    );

    for (pointer, value) in [
        (
            "/normalized_public_post_state/lifecycle_revision",
            json!(99),
        ),
        (
            "/normalized_public_post_state/task_order/1",
            json!("P01/I01/S01/C01/T99"),
        ),
        ("/oracle_transition/after/lifecycle_revision", json!(99)),
    ] {
        let changed = mutate(&receipt(), pointer, value);
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&changed, &expected)),
            Err(ReceiptMismatch::Closure),
            "full transition/readback closure mutation {pointer}"
        );
    }
}

#[test]
fn p04_c04_t06_raw_success_requires_the_exact_action_specific_oracle_envelope() {
    let expected = expected_case();
    let exact = mutate(
        &receipt(),
        "/raw_result",
        json!({
            "content": [],
            "isError": false,
            "structuredContent": {
                "context_digest": "sha256:assignment-key",
                "detail": "Completed",
                "operation": "coordinator_submit",
                "path": "P01/I01/S01/C01/T01",
                "workspace_cursor": 1
            }
        }),
    );
    ObservedLifecycleTuple::try_from(audit(&exact, &expected))
        .expect("the oracle-owned coordinator_submit success envelope is exact");

    let missing = remove(&exact, "/raw_result/structuredContent/workspace_cursor");
    let extra = mutate(
        &exact,
        "/raw_result/structuredContent/unexpected",
        json!(true),
    );
    let mismatched = mutate(
        &exact,
        "/raw_result/structuredContent/operation",
        json!("coordinator_start"),
    );
    for (label, changed) in [
        ("missing required field", missing),
        ("extra field", extra),
        ("mismatched field", mismatched),
    ] {
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&changed, &expected)),
            Err(ReceiptMismatch::Result),
            "{label} cannot classify as success"
        );
    }
}

#[test]
fn p04_c04_t06_joint_nested_post_copies_cannot_self_certify_public_closure() {
    let expected = expected_case();
    let baseline = complete_projection_receipt();
    ObservedLifecycleTuple::try_from(audit(&baseline, &expected))
        .expect("complete public projection fixture closes");

    let mutations = [
        (
            "/structuredContent/scope/actions/0/selected_snapshot/snapshot_digest",
            json!("sha256:joint-action-copy"),
        ),
        (
            "/structuredContent/scope/findings",
            json!([{
                "disposition":"open",
                "finding_id":"joint-finding",
                "kind":"implementation",
                "path":"P01/I01/S01/C01/T01",
                "severity":"high",
                "summary":"joint copy"
            }]),
        ),
        (
            "/structuredContent/scope/generated_operation",
            json!({"joint":"generated_operation"}),
        ),
        (
            "/structuredContent/scope/git_evidence/path",
            json!("P01/I01/S01/C01/T02"),
        ),
        (
            "/structuredContent/scope/planning/candidate/snapshot_digest",
            json!("sha256:joint-planning-copy"),
        ),
        (
            "/structuredContent/scope/publication",
            json!({"joint":"publication"}),
        ),
    ];
    for (suffix, value) in mutations {
        let post_pointer = format!("/normalized_public_post_state{suffix}");
        let oracle_pointer = format!("/oracle_transition/normalized_public_after{suffix}");
        let jointly_changed = mutate(
            &mutate(&baseline, &post_pointer, value.clone()),
            &oracle_pointer,
            value,
        );
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&jointly_changed, &expected)),
            Err(ReceiptMismatch::Closure),
            "joint post copies at {suffix} do not independently establish closure"
        );
    }
}

#[test]
fn p04_c04_t06_coordinated_public_scope_copies_cannot_rewrite_oracle_history() {
    let expected = expected_case();
    let baseline = complete_projection_receipt();
    ObservedLifecycleTuple::try_from(audit(&baseline, &expected))
        .expect("complete public projection fixture closes");

    for (suffix, value) in [
        (
            "/structuredContent/scope/actions/0/dependencies",
            json!(["P01/I01/S01/C01/T02"]),
        ),
        (
            "/structuredContent/scope/findings",
            json!([{
                "disposition":"open",
                "finding_id":"coordinated-finding",
                "kind":"implementation",
                "path":"P01/I01/S01/C01/T01",
                "severity":"high",
                "summary":"coordinated rewrite"
            }]),
        ),
        (
            "/structuredContent/scope/generated_operation",
            json!({"operation":"coordinated-rewrite"}),
        ),
        (
            "/structuredContent/scope/git_evidence/path",
            json!("P01/I01/S01/C01/T02"),
        ),
        (
            "/structuredContent/scope/planning/interrupted_stage",
            json!("coordinated-rewrite"),
        ),
        (
            "/structuredContent/scope/publication",
            json!({"state":"coordinated-rewrite"}),
        ),
        (
            "/structuredContent/scope/actions/0/selected_snapshot/snapshot_digest",
            json!("sha256:coordinated-action-snapshot"),
        ),
        (
            "/structuredContent/scope/planning/candidate/snapshot_digest",
            json!("sha256:coordinated-planning-snapshot"),
        ),
    ] {
        let mut changed = baseline.clone();
        for prefix in [
            "/normalized_public_pre_state",
            "/oracle_transition/normalized_public_before",
            "/normalized_public_post_state",
            "/oracle_transition/normalized_public_after",
        ] {
            changed = mutate(&changed, &format!("{prefix}{suffix}"), value.clone());
        }
        assert_eq!(
            ObservedLifecycleTuple::try_from(audit(&changed, &expected)),
            Err(ReceiptMismatch::Closure),
            "coordinated public copies at {suffix} cannot rewrite oracle-owned history"
        );
    }
}

#[test]
fn p04_c04_t06_joint_post_no_effect_and_max_revision_mutations_fail_closed() {
    let expected = expected_case();

    let jointly_reordered = mutate(
        &mutate(
            &receipt(),
            "/normalized_public_post_state/task_order",
            json!(["P01/I01/S01/C01/T02", "P01/I01/S01/C01/T01"]),
        ),
        "/oracle_transition/normalized_public_after/task_order",
        json!(["P01/I01/S01/C01/T02", "P01/I01/S01/C01/T01"]),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&jointly_reordered, &expected)),
        Err(ReceiptMismatch::Closure),
        "duplicated post-readback copies are not an independent oracle"
    );

    let mut rejected_with_changed_readback = semantic_fixture();
    rejected_with_changed_readback["raw_result"] =
        json!({"isError":true,"structuredContent":{"code":"coordination_rejected"}});
    rejected_with_changed_readback["oracle_transition"]["outcome"] = json!("rejected");
    rejected_with_changed_readback["oracle_transition"]["after"] =
        rejected_with_changed_readback["oracle_transition"]["before"].clone();
    let changed_no_effect = json!({
        "lifecycle_revision": 7,
        "stage": "implementation",
        "task_order": ["P01/I01/S01/C01/T02", "P01/I01/S01/C01/T01"]
    });
    rejected_with_changed_readback["normalized_public_post_state"] = changed_no_effect.clone();
    rejected_with_changed_readback["oracle_transition"]["normalized_public_after"] =
        changed_no_effect;
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(
            &receipt_from_semantic(rejected_with_changed_readback),
            &synthetic_case([
                AxisValue::LifecycleAction(LifecycleAction::Complete),
                AxisValue::Role(Role::Worker),
                AxisValue::Stage(Stage::Implementation),
                AxisValue::PathKind(PathKind::FirstTask),
                AxisValue::AuthorityMode(AuthorityMode::Authorized),
                AxisValue::ResultClass(ResultClass::CoordinationRejected),
            ]),
        )),
        Err(ReceiptMismatch::Closure),
        "a rejected transition must preserve the complete public projection"
    );

    let mut max_revision = semantic_fixture();
    for pointer in [
        "/oracle_revision_before",
        "/normalized_public_pre_state/lifecycle_revision",
        "/normalized_public_post_state/lifecycle_revision",
        "/oracle_transition/before/lifecycle_revision",
        "/oracle_transition/after/lifecycle_revision",
        "/oracle_transition/normalized_public_before/lifecycle_revision",
        "/oracle_transition/normalized_public_after/lifecycle_revision",
    ] {
        *max_revision
            .pointer_mut(pointer)
            .expect("revision fixture pointer") = json!(u64::MAX);
    }
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&receipt_from_semantic(max_revision), &expected)),
        Err(ReceiptMismatch::Closure),
        "revision overflow cannot masquerade as exact advancement"
    );

    let mutated_oracle_after = mutate(
        &receipt(),
        "/oracle_transition/after/task_one/review_accepted",
        json!(true),
    );
    assert_eq!(
        ObservedLifecycleTuple::try_from(audit(&mutated_oracle_after, &expected)),
        Err(ReceiptMismatch::Closure),
        "the complete oracle successor must come from the authoritative transition model"
    );
}

#[test]
fn p04_c04_t06_diagnostics_never_change_digest_but_semantic_mutations_change_or_reject() {
    let expected = expected_case();
    let receipt = receipt();
    let baseline = DerivedCoverage::try_from(audit(&receipt, &expected)).expect("coverage");
    let executed = receipt_from_values_for_test(
        receipt.semantic_value(),
        json!({
            "seed":"5040342d47454e31", "ordinal":1,
            "family":"post-holistic publication", "case":"case-label",
            "step":"step-label", "label":"authored-label"
        }),
    )
    .expect("executed receipt fixture");
    let diagnostics = executed
        .with_diagnostics_for_test(json!({
            "seed":"ffffffffffffffff", "ordinal":99, "family":"renamed-family",
            "case":"renamed-case", "step":"renamed-step", "label":"renamed-label"
        }))
        .expect("diagnostic mutation");
    let diagnostic_coverage =
        DerivedCoverage::try_from(audit(diagnostics.observation_projection(), &expected))
            .expect("diagnostics are inert");
    assert_eq!(baseline.pairs(), diagnostic_coverage.pairs());
    assert_eq!(baseline.transition(), diagnostic_coverage.transition());
    assert_eq!(
        baseline.semantic_digest(),
        diagnostic_coverage.semantic_digest()
    );

    for (pointer, value) in [
        ("/normalized_request_arguments/note", json!("changed")),
        ("/normalized_public_pre_state/note", json!("changed")),
        ("/raw_result/structuredContent/note", json!("changed")),
        ("/normalized_public_post_state/note", json!("changed")),
        ("/oracle_transition/note", json!("changed")),
        ("/closed_assignment_ledger/0/note", json!("changed")),
    ] {
        let changed = mutate(&receipt, pointer, value);
        if let Ok(coverage) = DerivedCoverage::try_from(audit(&changed, &expected)) {
            assert_ne!(
                baseline.semantic_digest(),
                coverage.semantic_digest(),
                "semantic mutation {pointer}"
            );
        }
    }
}
