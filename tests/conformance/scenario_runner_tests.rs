use std::{path::Path, sync::OnceLock};

use serde_json::json;

use crate::conformance::{
    error::{FailureClass, HarnessError},
    scenario_assertion::{AssertionContext, StateObservation, apply_assertion},
    scenario_capture::{CaptureError, CaptureSource, CaptureStore},
    scenario_loader::parse_scenario_bytes,
    scenario_model::{Assertion, ExpectedResult},
    scenario_normalization::{NORMALIZED, normalize_public_value},
    scenario_report::{FailureReport, rerun_command},
    scenario_runner::{ExpectedObservation, classify_expected_result, confined_target},
    scenario_tiers::RunnerTier,
};

use super::{
    ParallelFinishOrder,
    run_checked_in_scenario_by_id_for_characterization as run_checked_in_scenario_by_id,
    run_checked_in_scenario_reversing_parallel_for_characterization as run_checked_in_scenario_reversing_parallel_for_test,
    run_failing_validated_scenario_for_characterization as run_failing_validated_scenario_for_test,
    run_validated_scenario,
};

#[test]
fn p04_c03_t01_renamed_scenario_and_steps_preserve_black_box_oracle_behavior() {
    let source =
        Path::new("tests/conformance/scenario_cases/schema-v1/canonical-lifecycle-oracle.json");
    let mut document: serde_json::Value = serde_json::from_str(include_str!(
        "scenario_cases/schema-v1/canonical-lifecycle-oracle.json"
    ))
    .expect("canonical lifecycle scenario JSON");
    document["id"] = json!("renamed-lifecycle-fixture");
    for (index, step) in document["steps"]
        .as_array_mut()
        .expect("scenario steps")
        .iter_mut()
        .enumerate()
    {
        step["id"] = json!(format!("renamed-step-{index:04}"));
    }
    let bytes = serde_json::to_vec(&document).expect("renamed scenario JSON");
    let scenario = parse_scenario_bytes(source, &bytes).expect("renamed scenario");

    let report = run_validated_scenario(&scenario, ParallelFinishOrder::Declared)
        .expect("renamed labels preserve exact rejection, successor, and receipt behavior");
    for receipt in [
        "immediate-task-review",
        "dependency-release-after-review",
        "illegal-role-stage",
        "stale-prompt",
        "correction-return",
        "holistic-and-publication-gates",
        "generation-eligible",
        "publication-eligible",
        "checked-out-same-key-retry-retained",
        "generation-divergence-2-vs-1",
        "generation-divergence-7-vs-1",
        "returned-reseed-generation-advanced",
        "same-path-generation-one",
    ] {
        assert!(
            report.oracle_receipts().contains(receipt),
            "renamed scenario lost request-derived receipt {receipt:?}: {:?}",
            report.oracle_receipts()
        );
    }
}

#[test]
fn p04_c03_t01_administrative_stdio_closes_oracle_import_seed_and_purge_receipts() {
    let report = run_checked_in_scenario_by_id("admin-import-contract")
        .expect("administrative scenario must cross the production stdio boundary");
    for receipt in [
        "administrative-import",
        "imported-review-seed",
        "administrative-purge-preview",
        "administrative-purge-apply",
    ] {
        assert!(
            report.oracle_receipts().contains(receipt),
            "real administrative stdio path omitted oracle receipt {receipt:?}: {:?}",
            report.oracle_receipts()
        );
    }
}

fn p04_c03_t02_black_box_oracle_report() -> &'static Result<super::ScenarioRunReport, String> {
    static REPORT: OnceLock<Result<super::ScenarioRunReport, String>> = OnceLock::new();
    REPORT.get_or_init(|| run_checked_in_scenario_by_id("canonical-lifecycle-oracle"))
}

fn require_p04_c03_t02_receipt(receipt: &str) {
    let report = p04_c03_t02_black_box_oracle_report()
        .as_ref()
        .unwrap_or_else(|error| panic!("production-boundary lifecycle scenario failed: {error}"));
    let receipts = report.oracle_receipts();
    assert!(
        receipts.contains(receipt),
        "missing oracle-backed production receipt {receipt:?}; observed={receipts:?}"
    );
}

#[test]
fn p04_c03_t02_missing_immediate_review_is_rejected_by_public_readback() {
    require_p04_c03_t02_receipt("immediate-task-review");
}

#[test]
fn p04_c03_t02_premature_dependency_release_is_rejected_by_public_readback() {
    require_p04_c03_t02_receipt("dependency-release-after-review");
}

#[test]
fn p04_c03_t02_illegal_role_stage_action_is_rejected_by_public_readback() {
    require_p04_c03_t02_receipt("illegal-role-stage");
}

#[test]
fn p04_c03_t02_stale_prompt_is_rejected_by_public_readback() {
    require_p04_c03_t02_receipt("stale-prompt");
}

#[test]
fn p04_c03_t02_correction_return_preserves_the_oracle_target() {
    require_p04_c03_t02_receipt("correction-return");
}

#[test]
fn p04_c03_t02_premature_holistic_and_publication_are_rejected() {
    require_p04_c03_t02_receipt("holistic-and-publication-gates");
}

#[test]
fn p04_c03_t02_all_public_role_prompt_and_verify_paths_are_observed() {
    for receipt in [
        "coordinator-prompt",
        "coordinator-verify",
        "worker-prompt",
        "worker-verify",
        "reviewer-prompt",
        "reviewer-verify",
    ] {
        require_p04_c03_t02_receipt(receipt);
    }
}

#[test]
fn p04_c03_t02_post_holistic_generation_and_publication_are_eligible() {
    require_p04_c03_t02_receipt("generation-eligible");
    require_p04_c03_t02_receipt("publication-eligible");
}

#[test]
fn p04_c03_t02_checked_out_same_key_retry_retains_the_exact_assignment_envelope() {
    require_p04_c03_t02_receipt("checked-out-same-key-retry-retained");
}

#[test]
fn p04_c03_t02_same_path_action_in_distinct_stdio_workspaces_each_allocates_generation_one() {
    let first = p04_c03_t02_black_box_oracle_report()
        .as_ref()
        .unwrap_or_else(|error| {
            panic!("first production-boundary lifecycle scenario failed: {error}")
        });
    assert!(first.oracle_receipts().contains("same-path-generation-one"));
    let first = first
        .retained_readback("observe-same-path-generation-one")
        .expect("first workspace must retain its exact public generation-one readback");
    let second = run_checked_in_scenario_by_id("canonical-lifecycle-oracle")
        .expect("second production-boundary lifecycle scenario");
    assert!(
        second
            .oracle_receipts()
            .contains("same-path-generation-one")
    );
    let second = second
        .retained_readback("observe-same-path-generation-one")
        .expect("second workspace must retain its exact public generation-one readback");
    let first = first.value();
    let second = second.value();
    assert_ne!(
        first.pointer("/structuredContent/workspace/workspace_key"),
        second.pointer("/structuredContent/workspace/workspace_key"),
        "independent stdio fixtures must resolve distinct canonical workspaces"
    );
    for observed in [first, second] {
        assert_eq!(
            observed.pointer("/structuredContent/scope/actions/0/path"),
            Some(&json!("P01"))
        );
        assert_eq!(
            observed.pointer("/structuredContent/scope/actions/0/action"),
            Some(&json!("author"))
        );
        assert_eq!(
            observed.pointer("/structuredContent/scope/actions/0/generation"),
            Some(&json!(1))
        );
    }
}

#[test]
fn p04_c03_t02_stdio_receipts_close_generation_divergence_and_reseed_advancement() {
    for receipt in [
        "generation-divergence-2-vs-1",
        "generation-divergence-7-vs-1",
        "returned-reseed-generation-advanced",
    ] {
        require_p04_c03_t02_receipt(receipt);
    }
}

#[test]
fn p04_c03_t02_test_only_oracle_expectation_mismatch_is_diagnostic() {
    let raw = json!({
        "structuredContent": {
            "scope": {
                "lifecycle_stage": "authored_planning",
                "actions": [{
                    "path": "P01",
                    "generation": 1,
                    "role": "coordinator",
                    "action": "author",
                    "stage": "authored_planning",
                    "state": "checked_out",
                    "dependencies": [],
                    "reservation": {"active": true}
                }]
            }
        }
    });
    let diagnostic =
        crate::conformance::scenario_runner::deliberate_oracle_failure_report_for_test(&raw);
    for required in [
        "oracle_state",
        "expected",
        "observed",
        "expected oracle-owned wire fields and typed raw public readback differ",
        "injected-oracle-mismatch",
        "SURGEIST_CONFORMANCE_SCENARIO=canonical-lifecycle-oracle",
    ] {
        assert!(
            diagnostic.contains(required),
            "missing {required}: {diagnostic}"
        );
    }
}

#[test]
fn p04_c03_t02_invalid_prompts_have_exact_rejection_and_public_no_effect_proof() {
    let document: serde_json::Value = serde_json::from_str(include_str!(
        "scenario_cases/schema-v1/canonical-lifecycle-oracle.json"
    ))
    .expect("canonical lifecycle scenario JSON");
    let steps = document["steps"].as_array().expect("scenario steps");
    for (before_id, rejection_id, after_id, capture, code, path) in [
        (
            "observe-before-illegal-worker-prompt",
            "reject-illegal-worker-prompt-during-planning-review",
            "observe-after-illegal-worker-prompt",
            "before-illegal-worker-prompt",
            "coordination_rejected",
            None,
        ),
        (
            "observe-before-stale-coordinator-prompt",
            "reject-stale-coordinator-prompt-after-author",
            "observe-after-stale-coordinator-prompt",
            "before-stale-coordinator-prompt",
            "authorization_denied",
            Some("P01"),
        ),
        (
            "observe-before-stale-reviewer-prompt",
            "reject-stale-reviewer-prompt-after-correction-return",
            "observe-after-stale-reviewer-prompt",
            "before-stale-reviewer-prompt",
            "coordination_rejected",
            None,
        ),
    ] {
        let before = steps
            .iter()
            .position(|step| step["id"] == json!(before_id))
            .expect("before read");
        let rejection = steps
            .iter()
            .position(|step| step["id"] == json!(rejection_id))
            .expect("rejection");
        let after = steps
            .iter()
            .position(|step| step["id"] == json!(after_id))
            .expect("after read");
        assert_eq!((rejection, after), (before + 1, before + 2));
        assert_eq!(steps[before]["tool"], json!("coordinator_status"));
        assert_eq!(steps[before]["captures"][0]["id"], json!(capture));
        assert_eq!(steps[rejection]["expected"], json!("tool_error"));
        assert_eq!(
            steps[rejection]["assertions"][0]["kind"],
            json!("tool_error")
        );
        assert_eq!(steps[rejection]["assertions"][0]["code"], json!(code));
        assert_eq!(steps[rejection]["assertions"][0]["retryable"], json!(false));
        assert_eq!(
            steps[rejection]["assertions"][0]
                .get("path")
                .and_then(serde_json::Value::as_str),
            path
        );
        assert_eq!(steps[after]["tool"], json!("coordinator_status"));
        assert_eq!(
            steps[after]["assertions"][0]["kind"],
            json!("pointer_equals")
        );
        assert_eq!(
            steps[after]["assertions"][0]["pointer"],
            json!("/structuredContent")
        );
        assert_eq!(steps[after]["assertions"][0]["capture"], json!(capture));
    }

    for id in [
        "reject-premature-dependency-release-before-review-acceptance",
        "reject-premature-publication-before-holistic-review",
    ] {
        let step = steps
            .iter()
            .find(|step| step["id"] == json!(id))
            .expect("mutating rejection");
        assert_eq!(step["state_effect"]["kind"], json!("unchanged"));
        assert_eq!(step["assertions"][0]["kind"], json!("tool_error"));
        assert_eq!(
            step["assertions"][0]["code"],
            json!("coordination_rejected")
        );
        assert_eq!(step["assertions"][0]["retryable"], json!(false));
    }
}

#[test]
fn p04_c02_t03_whole_value_references_preserve_types_and_capture_sources() {
    let mut captures = CaptureStore::new();
    captures
        .publish(
            "fixture-path",
            json!("/tmp/repository"),
            CaptureSource::FixturePath,
        )
        .expect("fixture capture");
    captures
        .capture_pointer(
            "response-number",
            "/structuredContent/value",
            &json!({"structuredContent":{"value":7}}),
            CaptureSource::Response,
        )
        .expect("response capture");
    captures
        .publish("commit-id", json!("abc123"), CaptureSource::GitCommit)
        .expect("Git control capture");
    captures
        .publish("fixture-head", json!("def456"), CaptureSource::FixtureHead)
        .expect("fixture-head capture");

    assert_eq!(
        captures
            .substitute(&json!({
                "path":{"$ref":"fixture-path"},
                "count":{"$ref":"response-number"},
                "commit":{"$ref":"commit-id"},
                "head":{"$ref":"fixture-head"},
                "literal":"prefix-$ref-response-number"
            }))
            .expect("whole-value substitution"),
        json!({
            "path":"/tmp/repository",
            "count":7,
            "commit":"abc123",
            "head":"def456",
            "literal":"prefix-$ref-response-number"
        })
    );
    assert_eq!(
        captures.source("response-number"),
        Some(CaptureSource::Response)
    );
    assert_eq!(
        captures.source("fixture-head"),
        Some(CaptureSource::FixtureHead)
    );
}

#[test]
fn p04_c02_t03_forward_and_incomplete_parallel_references_are_typed_failures() {
    let mut captures = CaptureStore::new();
    assert_eq!(
        captures
            .substitute(&json!({"$ref":"future"}))
            .expect_err("forward reference"),
        CaptureError::Unknown {
            id: "future".to_owned()
        }
    );

    captures
        .reserve_parallel(["parallel-result"])
        .expect("parallel reservation");
    assert_eq!(
        captures
            .substitute(&json!({"$ref":"parallel-result"}))
            .expect_err("incomplete parallel reference"),
        CaptureError::IncompleteParallel {
            id: "parallel-result".to_owned()
        }
    );
    captures
        .publish_parallel(
            "parallel-result",
            json!({"ok":true}),
            CaptureSource::ParallelResponse,
        )
        .expect("barrier publication");
    assert_eq!(
        captures
            .substitute(&json!({"$ref":"parallel-result"}))
            .expect("completed parallel reference"),
        json!({"ok":true})
    );
}

#[test]
fn p04_c02_t03_every_assertion_variant_uses_closed_observations() {
    let observed = json!({
        "structuredContent": {
            "value": 7,
            "present": null,
            "items": [1, 2],
            "text": "prefix-middle-suffix",
            "path": "P01/I01/S01/C01/T01",
            "role": "worker",
            "stage": "implementation",
            "generation": 2,
            "state": "eligible",
            "dashboard": {
                "url": "http://127.0.0.1:49152/workspaces/repo-sha256:abc/projects/P01?path=P01%2FI01"
            },
            "git": {
                "commits": [
                    {"commit_id":"aaa"},
                    {"commit_id":"bbb"}
                ]
            }
        },
        "content": [{"type":"text","text":"first line\nsecond line"}]
    });
    let mut captures = CaptureStore::new();
    for (id, value) in [
        ("literal-seven", json!(7)),
        ("equal-left", json!({"stable":true})),
        ("equal-right", json!({"stable":true})),
        ("restart-before", json!({"pid":1,"stable":true})),
        ("restart-after", json!({"pid":2,"stable":true})),
        ("commit-a", json!("aaa")),
        ("commit-b", json!("bbb")),
        ("converged-a", json!({"ok":true})),
        ("converged-b", json!({"ok":true})),
    ] {
        captures
            .publish(id, value, CaptureSource::Response)
            .expect("assertion capture");
    }
    let tool_error =
        HarnessError::new(FailureClass::McpTool, "expected rejection").with_response(json!({
            "isError":true,
            "structuredContent":{
                "code":"stale_generation",
                "message":"stale",
                "retryable":true,
                "path":"P01",
                "expected_generation":1,
                "observed_generation":2
            }
        }));
    let state = StateObservation::new(
        json!({"workspace":{"cursor":1},"stable":true}),
        json!({"workspace":{"cursor":2},"stable":true}),
        Some(1),
        Some(2),
    );
    let context = AssertionContext {
        observed: &observed,
        error: Some(&tool_error),
        captures: &captures,
        state: Some(&state),
    };
    let assertions = vec![
        Assertion::Exact {
            value: observed.clone(),
        },
        Assertion::PointerEquals {
            pointer: "/structuredContent/value".to_owned(),
            value: None,
            capture: Some("literal-seven".to_owned()),
        },
        Assertion::PointerPresent {
            pointer: "/structuredContent/present".to_owned(),
        },
        Assertion::PointerAbsent {
            pointer: "/structuredContent/missing".to_owned(),
        },
        Assertion::PointerNull {
            pointer: "/structuredContent/present".to_owned(),
        },
        Assertion::ArrayLength {
            pointer: "/structuredContent/items".to_owned(),
            length: 2,
        },
        Assertion::ArrayMembers {
            pointer: "/structuredContent/items".to_owned(),
            members: vec![json!(1), json!(2)],
        },
        Assertion::ObjectKeys {
            pointer: "/structuredContent".to_owned(),
            keys: vec![
                "dashboard".to_owned(),
                "generation".to_owned(),
                "git".to_owned(),
                "items".to_owned(),
                "path".to_owned(),
                "present".to_owned(),
                "role".to_owned(),
                "stage".to_owned(),
                "state".to_owned(),
                "text".to_owned(),
                "value".to_owned(),
            ],
        },
        Assertion::StringEquals {
            pointer: "/structuredContent/text".to_owned(),
            value: "prefix-middle-suffix".to_owned(),
        },
        Assertion::StringContains {
            pointer: "/structuredContent/text".to_owned(),
            value: "middle".to_owned(),
        },
        Assertion::StringStartsWith {
            pointer: "/structuredContent/text".to_owned(),
            value: "prefix".to_owned(),
        },
        Assertion::StringEndsWith {
            pointer: "/structuredContent/text".to_owned(),
            value: "suffix".to_owned(),
        },
        Assertion::ToolError {
            code: "stale_generation".to_owned(),
            retryable: true,
            path: Some("P01".to_owned()),
            generation: Some(2),
            expected_generation: Some(1),
            observed_generation: Some(2),
        },
        Assertion::CompactLines {
            lines: vec!["first line".to_owned(), "second line".to_owned()],
        },
        Assertion::CapturedEqual {
            left: "equal-left".to_owned(),
            right: "equal-right".to_owned(),
        },
        Assertion::StateUnchanged,
        Assertion::CursorDelta { delta: 1 },
        Assertion::SelectedAction {
            path: "P01/I01/S01/C01/T01".to_owned(),
            role: "worker".to_owned(),
            stage: "implementation".to_owned(),
            generation: 2,
            state: "eligible".to_owned(),
        },
        Assertion::DashboardUrl {
            workspace: "repo-sha256:abc".to_owned(),
            project: "P01".to_owned(),
            path: "P01/I01".to_owned(),
        },
        Assertion::GitSpan {
            commits: vec!["commit-a".to_owned(), "commit-b".to_owned()],
        },
        Assertion::RestartEqual {
            before: "restart-before".to_owned(),
            after: "restart-after".to_owned(),
        },
        Assertion::Converges {
            captures: vec!["converged-a".to_owned(), "converged-b".to_owned()],
            result: json!({"ok":true}),
        },
    ];

    for assertion in assertions {
        if matches!(assertion, Assertion::StateUnchanged) {
            let unchanged = StateObservation::new(
                json!({"stable":true}),
                json!({"stable":true}),
                Some(1),
                Some(1),
            );
            let unchanged_context = AssertionContext {
                state: Some(&unchanged),
                ..context
            };
            apply_assertion(&assertion, &unchanged_context)
                .unwrap_or_else(|error| panic!("{assertion:?}: {error}"));
        } else {
            apply_assertion(&assertion, &context)
                .unwrap_or_else(|error| panic!("{assertion:?}: {error}"));
        }
    }
}

#[test]
fn p04_c02_t03_normalization_removes_only_cataloged_volatile_classes() {
    let normalized = normalize_public_value(&json!({
        "workspace_id":"018f47cb-8ea0-7e92-8000-000000000001",
        "dashboard":{"binding":"127.0.0.1:49152"},
        "_meta":{"x-codex-turn-metadata":{"workspaces":{
            "/tmp/surgeist-fixture-018f47cb-8ea0-7e92-8000-000000000001/repository":{},
            "/stable/repository":{}
        }}},
        "process_id":4242,
        "measured_at":"2026-07-30T12:34:56.123Z",
        "stable_timestamp":"keep-me",
        "stable_port":49152,
        "commit_id":"0123456789abcdef"
    }));

    assert_eq!(normalized["workspace_id"], json!(NORMALIZED.uuid));
    assert_eq!(
        normalized["dashboard"]["binding"],
        json!(NORMALIZED.loopback_port)
    );
    assert_eq!(normalized["process_id"], json!(NORMALIZED.process_id));
    assert_eq!(
        normalized["_meta"]["x-codex-turn-metadata"]["workspaces"],
        json!({
            format!("/tmp/surgeist-fixture-{}/repository", NORMALIZED.uuid):{},
            "/stable/repository":{}
        })
    );
    assert_eq!(
        normalized["measured_at"],
        json!(NORMALIZED.measured_timestamp)
    );
    assert_eq!(normalized["stable_timestamp"], json!("keep-me"));
    assert_eq!(normalized["stable_port"], json!(49152));
    assert_eq!(normalized["commit_id"], json!("0123456789abcdef"));
    assert_eq!(
        normalize_public_value(&normalized),
        normalized,
        "normalization must be idempotent"
    );
}

#[test]
fn p04_c02_t03_workspace_key_collisions_preserve_stable_values_deterministically() {
    let first = normalize_public_value(&json!({
        "workspaces": {
            "/tmp/018f47cb-8ea0-7e92-8000-000000000001/repository": {
                "label": "alpha",
                "stable": 1
            },
            "/tmp/018f47cb-8ea0-7e92-8000-000000000002/repository": {
                "label": "beta",
                "stable": 2
            }
        }
    }));
    let second = normalize_public_value(&json!({
        "workspaces": {
            "/tmp/018f47cb-8ea0-7e92-8000-000000000003/repository": {
                "label": "beta",
                "stable": 2
            },
            "/tmp/018f47cb-8ea0-7e92-8000-000000000004/repository": {
                "label": "alpha",
                "stable": 1
            }
        }
    }));
    let normalized_path = format!("/tmp/{}/repository", NORMALIZED.uuid);
    let collision_path = format!("{normalized_path}<normalized-collision-2>");

    assert_eq!(
        first["workspaces"],
        json!({
            normalized_path: {
                "label": "alpha",
                "stable": 1
            },
            collision_path: {
                "label": "beta",
                "stable": 2
            }
        }),
        "normalization must preserve every colliding workspace entry"
    );
    assert_eq!(
        first, second,
        "collision ordering must depend on normalized stable values, not UUID keys"
    );
    assert_eq!(
        normalize_public_value(&first),
        first,
        "collision-preserving normalization must be idempotent"
    );
}

#[test]
fn p04_c02_t03_expected_result_classes_are_distinct() {
    let success = Ok(json!({"ok":true}));
    assert_eq!(
        classify_expected_result(&success),
        ExpectedObservation::Success
    );
    for (class, expected) in [
        (FailureClass::McpTool, ExpectedObservation::ToolError),
        (FailureClass::Protocol, ExpectedObservation::ProtocolError),
        (FailureClass::JsonRpc, ExpectedObservation::ProtocolError),
        (FailureClass::Process, ExpectedObservation::ProcessExit),
        (FailureClass::Timeout, ExpectedObservation::Timeout),
    ] {
        let result = Err(HarnessError::new(class, "classified"));
        assert_eq!(classify_expected_result(&result), expected);
    }
    assert!(
        classify_expected_result(&Err(HarnessError::new(
            FailureClass::Harness,
            "harness defects are never scenario outcomes",
        )))
        .is_harness_failure()
    );
    assert!(ExpectedObservation::Success.matches(ExpectedResult::Success));
    assert!(ExpectedObservation::ToolError.matches(ExpectedResult::ToolError));
    assert!(ExpectedObservation::ProtocolError.matches(ExpectedResult::ProtocolError));
    assert!(ExpectedObservation::ProcessExit.matches(ExpectedResult::ProcessExit));
    assert!(ExpectedObservation::Timeout.matches(ExpectedResult::Timeout));
}

#[test]
fn p04_c02_t03_manifest_root_parent_traversal_is_an_invalid_report_source() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outside-scenario.json");
    let report = FailureReport::builder(
        "diagnostic-scenario",
        RunnerTier::Fast,
        &source,
        "assert-value",
        3,
    )
    .finish()
    .to_string();
    let report: serde_json::Value =
        serde_json::from_str(&report).expect("invalid-source report is JSON");

    assert_eq!(
        report["source"],
        json!("<invalid-scenario-source>"),
        "manifest-root-relative traversal must not be rendered"
    );
}

#[test]
fn p04_c02_t03_deliberate_assertion_failure_has_bounded_deterministic_diagnostics() {
    let captures = CaptureStore::new();
    let observed = json!({"structuredContent":{"value":"observed"}});
    let context = AssertionContext {
        observed: &observed,
        error: None,
        captures: &captures,
        state: None,
    };
    let assertion = Assertion::StringEquals {
        pointer: "/structuredContent/value".to_owned(),
        value: "expected".to_owned(),
    };
    let error = apply_assertion(&assertion, &context).expect_err("deliberate mismatch");
    let report = FailureReport::builder(
        "diagnostic-scenario",
        RunnerTier::Fast,
        Path::new("tests/conformance/scenario_cases/schema-v1/diagnostic.json"),
        "assert-value",
        3,
    )
    .client("primary")
    .repository("main")
    .request(json!({"name":"coordinator_status","arguments":{}}))
    .expected(json!({"assertion":format!("{assertion:?}")}))
    .observed(json!({"error":error.to_string(),"padding":"x".repeat(128 * 1024)}))
    .oracle_state(json!({"cursor":7}))
    .stderr("s".repeat(128 * 1024))
    .protocol("p".repeat(128 * 1024))
    .finish();
    let rendered = report.to_string();
    for field in [
        "\"scenario\"",
        "\"source\"",
        "\"step\"",
        "\"step_index\"",
        "\"client\"",
        "\"repo\"",
        "\"request\"",
        "\"expected\"",
        "\"observed\"",
        "\"oracle_state\"",
        "\"stderr\"",
        "\"protocol\"",
        "\"seed\"",
        "\"rerun\"",
    ] {
        assert!(rendered.contains(field), "missing {field}: {rendered}");
    }
    assert!(rendered.len() <= 64 * 1024, "report is not bounded");
    assert_eq!(rendered, report.to_string(), "report is not deterministic");
    assert_eq!(
        rerun_command(RunnerTier::Fast, "diagnostic-scenario"),
        "SURGEIST_CONFORMANCE_SCENARIO=diagnostic-scenario cargo test --offline --locked \
--test mcp_conformance fast -- --exact --nocapture"
    );

    let invalid_source = FailureReport::builder(
        "diagnostic-scenario",
        RunnerTier::Fast,
        Path::new("../outside-scenario.json"),
        "assert-value",
        3,
    )
    .finish()
    .to_string();
    let invalid_source: serde_json::Value =
        serde_json::from_str(&invalid_source).expect("invalid-source report is JSON");
    assert_eq!(
        invalid_source["source"],
        json!("<invalid-scenario-source>"),
        "diagnostics must not accept arbitrary source paths"
    );
}

#[test]
fn p04_c02_t03_real_runner_failure_is_source_relative_normalized_and_byte_stable() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/conformance/scenario_cases/runtime-failures/deterministic-diagnostics.json");
    let bytes = std::fs::read(&source).expect("read checked diagnostic scenario");
    let scenario = parse_scenario_bytes(&source, &bytes)
        .expect("diagnostic scenario validates before startup");

    let (first, first_root) =
        run_failing_validated_scenario_for_test(&scenario).expect("first failing runner execution");
    let (second, second_root) = run_failing_validated_scenario_for_test(&scenario)
        .expect("second failing runner execution");

    assert_ne!(
        first_root, second_root,
        "fixture roots must prove distinct UUID-backed executions"
    );
    assert!(
        !first_root.exists(),
        "first failing fixture was not cleaned"
    );
    assert!(
        !second_root.exists(),
        "second failing fixture was not cleaned"
    );
    assert!(first.len() <= 64 * 1024, "first report is not bounded");
    assert!(second.len() <= 64 * 1024, "second report is not bounded");

    let expected_source =
        "tests/conformance/scenario_cases/runtime-failures/deterministic-diagnostics.json";
    let first_value: serde_json::Value =
        serde_json::from_str(&first).expect("first failure report is JSON");
    let second_value: serde_json::Value =
        serde_json::from_str(&second).expect("second failure report is JSON");
    let mut leaks = Vec::new();
    if first != second {
        leaks.push("reports differ across UUID-backed fixture roots");
    }
    if first_value["source"] != json!(expected_source)
        || second_value["source"] != json!(expected_source)
    {
        leaks.push("scenario source is not repository-relative");
    }
    for root in [&first_root, &second_root] {
        if first.contains(&root.to_string_lossy().into_owned())
            || second.contains(&root.to_string_lossy().into_owned())
        {
            leaks.push("report contains a raw UUID-backed fixture root");
        }
    }
    assert!(
        leaks.is_empty(),
        "runtime diagnostic normalization failed: {leaks:?}\nfirst={first}\nsecond={second}"
    );
    assert_eq!(first_value, second_value);
}

#[test]
fn p04_c02_t03_runtime_path_confinement_rejects_escape_attempts() {
    let root = std::env::temp_dir().join(format!("surgeist-t03-path-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("path fixture root");
    assert!(
        confined_target(&root, Path::new("../outside")).is_err(),
        "lexical traversal escaped"
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(std::env::temp_dir(), root.join("link"))
            .expect("fixture symlink");
        assert!(
            confined_target(&root, Path::new("link/escape")).is_err(),
            "symlink traversal escaped"
        );
    }
    std::fs::remove_dir_all(&root).expect("path fixture cleanup");
}

#[test]
fn p04_c02_t03_every_control_state_effect_and_cleanup_path_execute() {
    let report =
        run_checked_in_scenario_by_id("runner-controls").expect("runner controls scenario");
    assert_eq!(
        report.executed_controls(),
        [
            "barrier",
            "git_clean",
            "git_commit",
            "git_dirty",
            "leader_kill",
            "mcp_call",
            "parallel",
            "readback",
            "server_restart",
        ]
    );
    assert_eq!(
        report.observed_state_effects(),
        ["cursor_delta", "none", "readback", "unchanged"]
    );
    assert!(
        !report.fixture_root().exists(),
        "successful runner retained fixture root"
    );
    assert_eq!(report.process_live_after_cleanup(), 0);
}

#[test]
fn p04_c02_t03_state_readback_assertions_execute_against_public_post_state() {
    let mut document: serde_json::Value = serde_json::from_str(include_str!(
        "scenario_cases/schema-v1/public-operation-contract.json"
    ))
    .expect("public-operation scenario");
    let blocked = document["steps"]
        .as_array_mut()
        .expect("scenario steps")
        .iter_mut()
        .find(|step| step["id"] == "success-coordinator-submit-blocked")
        .expect("blocked submission step");
    let state = blocked["state_effect"]["assertions"]
        .as_array_mut()
        .expect("state assertions")
        .iter_mut()
        .find(|assertion| assertion["pointer"] == "/structuredContent/scope/actions/1/state")
        .expect("blocked lifecycle predicate");
    state["value"] = json!("accepted");
    let source =
        Path::new("tests/conformance/scenario_cases/schema-v1/state-assertion-corruption.json");
    let bytes = serde_json::to_vec(&document).expect("serialize corrupt state scenario");
    let scenario =
        parse_scenario_bytes(source, &bytes).expect("corrupt predicate remains valid schema-v1");
    let (failure, fixture_root) =
        run_failing_validated_scenario_for_test(&scenario).expect("runner reports assertion RED");
    assert!(
        failure.contains("state readback assertion failed"),
        "{failure}"
    );
    assert!(
        failure.contains("success-coordinator-submit-blocked"),
        "{failure}"
    );
    assert!(!fixture_root.exists(), "failing state fixture leaked");
}

#[test]
fn p04_c02_t03_empty_capture_controls_retain_typed_normalized_ordered_results() {
    let report = run_checked_in_scenario_reversing_parallel_for_test("control-results")
        .expect("control-result scenario");
    let json_readback = report
        .retained_readback("json-readback")
        .expect("typed retained JSON readback");
    let compact_readback = report
        .retained_readback("compact-readback")
        .expect("typed retained compact readback");
    let barrier = report
        .ordered_barrier_result("status-reads")
        .expect("typed ordered barrier result");
    let empty_barrier = report
        .ordered_barrier_result("empty-sync")
        .expect("typed empty ordered barrier result");

    assert_eq!(
        barrier.values(),
        [
            json_readback.value().clone(),
            compact_readback.value().clone()
        ],
        "barrier order must follow declared siblings even when responses are finished in reverse"
    );
    assert_eq!(
        json_readback.value(),
        &normalize_public_value(json_readback.value()),
        "readback retention must use the closed normalizer"
    );
    assert_eq!(
        barrier.values(),
        barrier
            .values()
            .iter()
            .map(normalize_public_value)
            .collect::<Vec<_>>(),
        "barrier retention must normalize every ordered result"
    );
    assert!(
        empty_barrier.values().is_empty(),
        "an empty group must publish a typed empty ordered barrier result"
    );
    assert!(
        !report.fixture_root().exists(),
        "empty barrier scenario retained its fixture root"
    );
    assert_eq!(report.process_live_after_cleanup(), 0);
}
