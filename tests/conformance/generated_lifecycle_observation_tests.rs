use serde_json::{Value, json};

use super::{
    generated_lifecycle_compatibility::derive_pair_inventories,
    generated_lifecycle_model::{
        AuthorityMode, AxisValue, CompatibleLifecycleCase, LifecycleAction, ObservedLifecycleTuple,
        PathKind, ResultClass, Role, Stage,
    },
    generated_lifecycle_observation::{
        DerivedCoverage, ReceiptAudit, ReceiptMismatch, canonical_semantic_json_for_test,
        sha256_hex,
    },
    generated_lifecycle_receipt::{
        ExecutedLifecycleReceipt, GeneratedReceiptSelection, receipt_from_values_for_test,
    },
    generated_lifecycle_templates::generated_templates,
    scenario_runner::run_validated_scenario_for_generated_receipt_test,
};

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
    let expected = compatible_case(capability.axis_values());
    let observed =
        ObservedLifecycleTuple::try_from(audit(receipt, &expected)).unwrap_or_else(|error| {
            panic!(
                "real authoritative receipt derives: {error:?}\n{}",
                receipt.semantic_value()
            )
        });
    assert_eq!(observed.values(), &capability.axis_values());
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
            "caller_capability": "worker",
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
        "raw_result": {"isError": false, "structuredContent": {"path": "P01/I01/S01/C01/T01"}},
        "normalized_public_post_state": {
            "lifecycle_revision": 8,
            "stage": "task_review",
            "task_order": ["P01/I01/S01/C01/T01", "P01/I01/S01/C01/T02"]
        },
        "oracle_transition": {
            "after": {"lifecycle_revision": 8, "stage": "task_review"},
            "before": {"lifecycle_revision": 7, "stage": "implementation"},
            "outcome": "accepted",
            "selected": {"action": "complete", "role": "worker", "target": "P01/I01/S01/C01/T01"}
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

fn receipt() -> ExecutedLifecycleReceipt {
    receipt_from_values_for_test(
        semantic_fixture(),
        json!({
            "seed":"5040342d47454e31", "ordinal":1,
            "family":"post-holistic publication", "case":"case-label",
            "step":"step-label", "label":"authored-label",
            "expected_fingerprint":"sha256:authored"
        }),
    )
    .expect("authoritative receipt fixture")
}

fn audit<'a>(
    receipt: &'a ExecutedLifecycleReceipt,
    expected: &'a CompatibleLifecycleCase,
) -> ReceiptAudit<'a> {
    ReceiptAudit { receipt, expected }
}

fn mutate(
    receipt: &ExecutedLifecycleReceipt,
    pointer: &str,
    value: Value,
) -> ExecutedLifecycleReceipt {
    receipt
        .with_semantic_mutation_for_test(pointer, value)
        .expect("valid receipt-shaped mutation")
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
    assert!(canonical.starts_with("{\"normalized_actual_request\":"));
    assert!(canonical.ends_with('}'));
    for excluded in [
        "seed",
        "ordinal",
        "family",
        "case",
        "step",
        "label",
        "expected_fingerprint",
    ] {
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
        "pending_expectation_closed",
        "observed_lifecycle_tuple",
    ];
    assert!(
        keys.windows(2)
            .all(|pair| canonical.find(&format!("\"{}\"", pair[0])).unwrap()
                < canonical.find(&format!("\"{}\"", pair[1])).unwrap())
    );
}

#[test]
fn p04_c04_t06_task_position_comes_only_from_normalized_public_order() {
    let reordered = mutate(
        &receipt(),
        "/normalized_public_pre_state/task_order",
        json!(["P01/I01/S01/C01/T02", "P01/I01/S01/C01/T01"]),
    );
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
            "/normalized_request_arguments/caller_capability",
            json!(["worker", "reviewer"]),
            ReceiptMismatch::Role,
        ),
        (
            "/oracle_transition/selected/role",
            Value::Null,
            ReceiptMismatch::Role,
        ),
        (
            "/normalized_request_arguments/caller_capability",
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
    let wrong_workspace_case = compatible_case(wrong_workspace_values);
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
        ObservedLifecycleTuple::try_from(audit(&wrong_key, &compatible_case(wrong_key_values)))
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
        ObservedLifecycleTuple::try_from(audit(&stale, &compatible_case(stale_values)))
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
        .unwrap_or_else(|| {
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
        })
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
    let other = compatible_case([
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
fn p04_c04_t06_diagnostics_never_change_digest_but_semantic_mutations_change_or_reject() {
    let expected = expected_case();
    let receipt = receipt();
    let baseline = DerivedCoverage::try_from(audit(&receipt, &expected)).expect("coverage");
    let diagnostics = receipt
        .with_diagnostics_for_test(json!({
            "seed":"ffffffffffffffff", "ordinal":99, "family":"renamed-family",
            "case":"renamed-case", "step":"renamed-step", "label":"renamed-label",
            "expected_fingerprint":"sha256:renamed"
        }))
        .expect("diagnostic mutation");
    let diagnostic_coverage =
        DerivedCoverage::try_from(audit(&diagnostics, &expected)).expect("diagnostics are inert");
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
