#![forbid(unsafe_code)]

mod conformance;

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    path::{Path, PathBuf},
};

use conformance::{
    Action, EXPECTED_RESOURCE_URI, FailureClass, LifecycleScenario, McpProcess, ScenarioFixture,
    parse_protocol_line, revision_paths, validate_discovery,
};
use serde_json::{Value, json};

macro_rules! scenario_assert {
    ($scenario:expr, $condition:expr $(,)?) => {
        assert!(
            $condition,
            "{}",
            $scenario.decorate(concat!("assertion failed: ", stringify!($condition)))
        );
    };
}

macro_rules! scenario_assert_eq {
    ($scenario:expr, $actual:expr, $expected:expr $(,)?) => {
        assert_eq!(
            $actual,
            $expected,
            "{}",
            $scenario.decorate(concat!(
                "assertion failed: ",
                stringify!($actual),
                " == ",
                stringify!($expected)
            ))
        );
    };
}

#[test]
fn fast_contract_baseline() {
    let fixture = ScenarioFixture::new("fast-baseline").expect("scenario fixture");
    let accepted_head = fixture.head().expect("fixture HEAD");
    let linked_worktree = fixture
        .add_linked_worktree("secondary")
        .expect("linked worktree");
    assert!(linked_worktree.join(".git").is_file());
    assert_eq!(
        ScenarioFixture::metadata_for(&linked_worktree)
            .pointer("/x-codex-turn-metadata/workspaces")
            .and_then(Value::as_object)
            .map(serde_json::Map::len),
        Some(1)
    );
    let process =
        McpProcess::spawn(fixture.root(), fixture.database()).expect("production MCP process");
    let client = process.client();

    let initialized = client.initialize().expect("initialize");
    assert_eq!(
        initialized.get("protocolVersion").and_then(Value::as_str),
        Some("2025-06-18")
    );

    let tools_client = client.clone();
    let resources_client = client.clone();
    let tools_thread = std::thread::spawn(move || tools_client.request("tools/list", json!({})));
    let resources_thread =
        std::thread::spawn(move || resources_client.request("resources/list", json!({})));
    let tools = tools_thread
        .join()
        .expect("tools/list thread")
        .expect("tools/list");
    let resources = resources_thread
        .join()
        .expect("resources/list thread")
        .expect("resources/list");
    validate_discovery(&tools, &resources).expect("exact discovery contract");

    let mut missing_tool = tools.clone();
    missing_tool
        .get_mut("tools")
        .and_then(Value::as_array_mut)
        .expect("tools array")
        .pop();
    assert!(
        validate_discovery(&missing_tool, &resources)
            .expect_err("inventory drift")
            .contains("tool inventory drift")
    );
    let mut malformed_schema = tools.clone();
    malformed_schema
        .get_mut("tools")
        .and_then(Value::as_array_mut)
        .and_then(|tools| tools.first_mut())
        .and_then(Value::as_object_mut)
        .expect("first tool")
        .insert("inputSchema".into(), Value::String("unknown".into()));
    assert!(
        validate_discovery(&malformed_schema, &resources)
            .expect_err("malformed schema")
            .contains("malformed inputSchema")
    );

    let resource = client
        .request("resources/read", json!({"uri": EXPECTED_RESOURCE_URI}))
        .expect("resources/read");
    assert!(
        resource
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|contents| contents.first())
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("Open dashboard"))
    );

    let help = client
        .call_tool(
            "tool_help",
            json!({"tool": "coordinator_next", "format": "json"}),
            None,
        )
        .expect("tool_help");
    assert_eq!(
        help.pointer("/structuredContent/name")
            .and_then(Value::as_str),
        Some("coordinator_next")
    );

    let validation = client
        .call_tool(
            "commit_validate",
            json!({
                "message": "test(conformance): prove raw MCP boundary",
                "format": "json"
            }),
            None,
        )
        .expect("commit_validate");
    assert_eq!(
        validation
            .pointer("/structuredContent/valid")
            .and_then(Value::as_bool),
        Some(true)
    );

    let metadata = fixture.caller_metadata();
    let started = client
        .call_tool(
            "coordinator_start",
            json!({"path": "P01", "title": "Conformance Fixture"}),
            Some(metadata.clone()),
        )
        .expect("coordinator_start");
    assert_eq!(
        started
            .pointer("/structuredContent/path")
            .and_then(Value::as_str),
        Some("P01")
    );
    let dashboard = client
        .call_tool(
            "dashboard_open",
            json!({"path": "P01", "format": "json"}),
            Some(metadata.clone()),
        )
        .expect("dashboard_open");
    let binding = dashboard
        .pointer("/structuredContent/dashboard/binding")
        .and_then(Value::as_str)
        .expect("dashboard binding")
        .parse::<SocketAddr>()
        .expect("dashboard socket address");
    assert!(binding.ip().is_loopback());
    assert_ne!(binding.port(), 0);

    let linked_metadata = ScenarioFixture::metadata_for(&linked_worktree);
    let linked_started = client
        .call_tool(
            "coordinator_start",
            json!({"path": "P02", "title": "Linked Worktree Fixture"}),
            Some(linked_metadata.clone()),
        )
        .expect("linked-worktree coordinator_start");
    assert_eq!(
        linked_started
            .pointer("/structuredContent/path")
            .and_then(Value::as_str),
        Some("P02")
    );
    let linked_status = client
        .call_tool(
            "coordinator_status",
            json!({"path": "P02", "format": "json"}),
            Some(linked_metadata),
        )
        .expect("linked-worktree coordinator_status");
    assert_eq!(
        linked_status
            .pointer("/structuredContent/scope/scope")
            .and_then(Value::as_str),
        Some("P02")
    );

    let assignment = client
        .call_tool(
            "coordinator_next",
            json!({"path": "P01"}),
            Some(metadata.clone()),
        )
        .expect("coordinator_next");
    assert_eq!(
        assignment
            .pointer("/structuredContent/repository/base_commit")
            .and_then(Value::as_str),
        Some(accepted_head.as_str())
    );
    let status = client
        .call_tool(
            "coordinator_status",
            json!({"path": "P01", "format": "json"}),
            Some(metadata),
        )
        .expect("coordinator_status");
    assert_eq!(
        status
            .pointer("/structuredContent/scope/scope")
            .and_then(Value::as_str),
        Some("P01")
    );

    let malformed = client
        .send_raw_for_response(r#"{"jsonrpc":"2.0","id":999,"method":1}"#)
        .expect("malformed JSON-RPC response");
    assert_eq!(
        malformed.pointer("/error/code").and_then(Value::as_i64),
        Some(-32600)
    );
    client
        .request("tools/list", json!({}))
        .expect("server remains usable after malformed input");

    process.close().expect("graceful EOF shutdown");
    let root = fixture.cleanup().expect("fixture cleanup");
    assert!(!root.exists(), "fixture root remained after cleanup");
}

#[test]
fn forced_process_termination_is_bounded_and_fixture_cleanup_is_complete() {
    let fixture = ScenarioFixture::new("forced-cleanup").expect("scenario fixture");
    let process =
        McpProcess::spawn(fixture.root(), fixture.database()).expect("production MCP process");
    process.client().initialize().expect("initialize");

    let status = process.terminate().expect("forced MCP termination");
    assert!(!status.success());
    let root = fixture.cleanup().expect("fixture cleanup");
    assert!(!root.exists(), "fixture root remained after forced cleanup");
}

#[test]
fn protocol_parser_rejects_non_json_and_non_rpc_stdout() {
    let non_json = parse_protocol_line("server ready").expect_err("non-JSON stdout");
    assert_eq!(non_json.class, FailureClass::Protocol);
    assert!(non_json.detail.contains("non-JSON"));

    let non_rpc = parse_protocol_line(r#"{"status":"ready"}"#).expect_err("non-RPC JSON");
    assert_eq!(non_rpc.class, FailureClass::Protocol);
    assert!(non_rpc.detail.contains("jsonrpc 2.0"));

    let empty_rpc = parse_protocol_line(r#"{"jsonrpc":"2.0"}"#).expect_err("empty RPC message");
    assert_eq!(empty_rpc.class, FailureClass::Protocol);
    assert!(empty_rpc.detail.contains("exactly one"));

    let string_id = parse_protocol_line(r#"{"jsonrpc":"2.0","id":"one","result":{}}"#)
        .expect_err("string response ID");
    assert_eq!(string_id.class, FailureClass::Protocol);
    assert!(string_id.detail.contains("unsigned request ID"));

    let conflicting = parse_protocol_line(
        r#"{"jsonrpc":"2.0","id":1,"result":{},"error":{"code":-1,"message":"bad"}}"#,
    )
    .expect_err("conflicting response");
    assert_eq!(conflicting.class, FailureClass::Protocol);
    assert!(conflicting.detail.contains("exactly one"));

    let invalid_notification = parse_protocol_line(r#"{"jsonrpc":"2.0","method":1}"#)
        .expect_err("invalid notification method");
    assert_eq!(invalid_notification.class, FailureClass::Protocol);
    assert!(invalid_notification.detail.contains("invalid method"));
}

#[test]
fn fast_two_task_lifecycle_reviews_before_unlocking_dependencies() {
    const RERUN: &str = "cargo test --offline --locked --test mcp_conformance \
fast_two_task_lifecycle_reviews_before_unlocking_dependencies -- --exact --nocapture";

    let mut scenario = LifecycleScenario::new("fast-two-task", RERUN).expect("lifecycle scenario");
    let author = scenario
        .start("P01", "Immediate Review Fixture")
        .expect("initial author checkout");
    assert_action(
        &scenario,
        &author,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    author_project(&mut scenario, "P01", 2).expect("author two-task project");
    scenario
        .submit(&author, "completed")
        .expect("author completion");
    scenario
        .submit(&author, "accepted")
        .expect("author acceptance");

    let first_worker =
        accept_initial_planning(&mut scenario, "P01").expect("accepted initial planning");
    assert_action(
        &scenario,
        &first_worker,
        "P01/I01/S01/C01/T01",
        "worker",
        "implement",
        "implementation",
    );
    let first_prompt = scenario.prompt(&first_worker).expect("first worker prompt");
    let first_write_path =
        authorized_fixture_path(&scenario, &first_prompt, "T01.txt").expect("first write path");
    let first_commit = scenario
        .commit_implementation(
            &first_write_path,
            "first task implementation\n",
            "implement first task",
        )
        .expect("first task commit");
    scenario_assert!(scenario, first_commit != first_worker.base_commit);
    scenario.verify(&first_worker).expect("first worker gate");
    scenario
        .submit(&first_worker, "completed")
        .expect("first worker completion");

    let first_review = scenario.next("P01").expect("immediate first review");
    assert_action(
        &scenario,
        &first_review,
        "P01/I01/S01/C01/T01",
        "reviewer",
        "review",
        "task_review",
    );
    scenario
        .prompt(&first_review)
        .expect("first reviewer prompt");
    scenario.verify(&first_review).expect("first reviewer gate");
    scenario
        .submit(&first_review, "completed")
        .expect("first review completion");
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_next",
        json!({"path": "P01"}),
    )
    .expect("completed but unaccepted review blocks dependency");
    scenario
        .submit(&first_review, "accepted")
        .expect("first review acceptance");

    let returned_worker = scenario.next("P01").expect("second worker checkout");
    assert_action(
        &scenario,
        &returned_worker,
        "P01/I01/S01/C01/T02",
        "worker",
        "implement",
        "implementation",
    );
    let returned_prompt = scenario
        .prompt(&returned_worker)
        .expect("returned worker prompt");
    let returned_write_paths =
        prompt_write_paths(&scenario, &returned_prompt).expect("returned JSON write paths");
    let returned_compact = scenario
        .compact_prompt(&returned_worker)
        .expect("returned compact worker prompt");
    let returned_compact_paths =
        compact_write_paths(&scenario, &returned_compact).expect("returned compact write paths");
    scenario_assert_eq!(scenario, returned_compact_paths, returned_write_paths);
    let unauthorized_path = Path::new("outside-authorized-write-scope.txt");
    scenario_assert!(
        scenario,
        !is_authorized_path(&returned_write_paths, unauthorized_path)
    );
    scenario
        .commit_implementation(
            unauthorized_path,
            "must not be attributed\n",
            "commit outside assignment scope",
        )
        .expect("out-of-scope commit");
    scenario
        .verify(&returned_worker)
        .expect("out-of-scope worker gate");
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_submit",
        json!({
            "path": returned_worker.path,
            "generation": returned_worker.generation,
            "context_digest": returned_worker.context_digest,
            "outcome": "completed"
        }),
    )
    .expect("out-of-scope terminal submission is atomic");
    scenario
        .submit(&returned_worker, "returned")
        .expect("worker return");
    scenario.restart().expect("restart after worker return");
    let second_worker = scenario.next("P01").expect("replayed second worker");
    scenario_assert_eq!(scenario, second_worker.path, returned_worker.path);
    scenario_assert_eq!(
        scenario,
        second_worker.generation,
        returned_worker.generation + 1
    );
    scenario_assert!(
        scenario,
        second_worker.context_digest != returned_worker.context_digest
    );
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_verify",
        json!({
            "path": returned_worker.path,
            "generation": returned_worker.generation,
            "context_digest": returned_worker.context_digest,
            "format": "json"
        }),
    )
    .expect("stale returned worker fails closed");
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_verify",
        json!({
            "path": second_worker.path,
            "generation": second_worker.generation,
            "context_digest": returned_worker.context_digest,
            "format": "json"
        }),
    )
    .expect("current worker generation rejects stale context");

    let second_prompt = scenario
        .prompt(&second_worker)
        .expect("second worker prompt");
    let second_write_paths =
        prompt_write_paths(&scenario, &second_prompt).expect("replayed JSON write paths");
    let second_compact = scenario
        .compact_prompt(&second_worker)
        .expect("replayed compact worker prompt");
    let second_compact_paths =
        compact_write_paths(&scenario, &second_compact).expect("replayed compact write paths");
    scenario_assert_eq!(scenario, second_compact_paths, second_write_paths);
    scenario_assert_eq!(scenario, second_write_paths, returned_write_paths);
    let second_write_path =
        authorized_fixture_path(&scenario, &second_prompt, "T02.txt").expect("second write path");
    scenario
        .commit_implementation(
            &second_write_path,
            "second task implementation\n",
            "implement second task",
        )
        .expect("second task commit");
    scenario.verify(&second_worker).expect("second worker gate");
    scenario
        .submit(&second_worker, "completed")
        .expect("second worker completion");

    let returned_review = scenario.next("P01").expect("second review checkout");
    assert_action(
        &scenario,
        &returned_review,
        "P01/I01/S01/C01/T02",
        "reviewer",
        "review",
        "task_review",
    );
    scenario
        .prompt(&returned_review)
        .expect("returned reviewer prompt");
    scenario
        .verify(&returned_review)
        .expect("returned reviewer gate");
    scenario
        .submit(&returned_review, "returned")
        .expect("reviewer return");
    let second_review = scenario.next("P01").expect("second reviewer replay");
    scenario_assert_eq!(scenario, second_review.path, returned_review.path);
    scenario_assert_eq!(
        scenario,
        second_review.generation,
        returned_review.generation + 1
    );
    scenario_assert!(
        scenario,
        second_review.context_digest != returned_review.context_digest
    );
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_submit",
        json!({
            "path": returned_review.path,
            "generation": returned_review.generation,
            "context_digest": returned_review.context_digest,
            "outcome": "accepted"
        }),
    )
    .expect("stale returned reviewer fails closed");
    scenario
        .prompt(&second_review)
        .expect("second reviewer prompt");
    scenario
        .verify(&second_review)
        .expect("second reviewer gate");
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_submit",
        json!({
            "path": second_review.path,
            "generation": second_review.generation,
            "context_digest": returned_review.context_digest,
            "outcome": "completed"
        }),
    )
    .expect("current reviewer generation rejects stale context");
    scenario
        .submit(&second_review, "completed")
        .expect("second review completion");
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_next",
        json!({"path": "P01"}),
    )
    .expect("second completed review remains unaccepted");
    scenario
        .submit(&second_review, "accepted")
        .expect("second review acceptance");
    scenario.finish().expect("lifecycle scenario cleanup");
}

#[test]
#[ignore = "comprehensive conformance tier"]
fn comprehensive_replanning_and_correction_preserve_only_unaffected_work() {
    const RERUN: &str = "cargo test --offline --locked --test mcp_conformance \
comprehensive_replanning_and_correction_preserve_only_unaffected_work \
-- --ignored --exact --nocapture";

    let mut scenario =
        LifecycleScenario::new("comprehensive-replanning", RERUN).expect("lifecycle scenario");
    let author = scenario
        .start("P01", "Replanning Fixture")
        .expect("initial author checkout");
    author_project(&mut scenario, "P01", 3).expect("author three-task project");
    scenario
        .submit(&author, "completed")
        .expect("author completion");
    scenario
        .submit(&author, "accepted")
        .expect("author acceptance");

    let first_worker =
        accept_initial_planning(&mut scenario, "P01").expect("accepted initial planning");
    let first_review = implement_and_accept_review(&mut scenario, first_worker, "initial")
        .expect("first accepted task");
    let second_worker = scenario.next("P01").expect("second worker");
    implement_and_accept_review(&mut scenario, second_worker, "initial")
        .expect("second accepted task");

    let before_correction = scenario.status("P01").expect("status before correction");
    let first_before = current_action(
        &scenario,
        &before_correction,
        "P01/I01/S01/C01/T01",
        "implement",
    )
    .expect("first action before correction");
    let second_before = current_action(
        &scenario,
        &before_correction,
        "P01/I01/S01/C01/T02",
        "implement",
    )
    .expect("second action before correction");
    let third_before = current_action(
        &scenario,
        &before_correction,
        "P01/I01/S01/C01/T03",
        "implement",
    )
    .expect("third action before correction");
    scenario_assert_eq!(scenario, first_before.state, "accepted");
    scenario_assert_eq!(scenario, second_before.state, "accepted");
    scenario_assert_eq!(scenario, third_before.state, "pending");

    scenario
        .reopen(&first_review, "recheck accepted dependency")
        .expect("reopen first accepted task");
    let after_correction = scenario.status("P01").expect("status after correction");
    let first_reopened = current_action(
        &scenario,
        &after_correction,
        "P01/I01/S01/C01/T01",
        "implement",
    )
    .expect("first reopened action");
    let second_reopened = current_action(
        &scenario,
        &after_correction,
        "P01/I01/S01/C01/T02",
        "implement",
    )
    .expect("second reopened action");
    let third_after_correction = current_action(
        &scenario,
        &after_correction,
        "P01/I01/S01/C01/T03",
        "implement",
    )
    .expect("third action after correction");
    scenario_assert!(
        scenario,
        first_reopened.generation > first_before.generation,
    );
    scenario_assert!(
        scenario,
        second_reopened.generation > second_before.generation,
    );
    scenario_assert_eq!(scenario, third_after_correction, third_before,);

    let repaired_first = scenario.next("P01").expect("repaired first worker");
    scenario_assert_eq!(scenario, repaired_first.path, "P01/I01/S01/C01/T01");
    implement_and_accept_review(&mut scenario, repaired_first, "corrected")
        .expect("corrected first task");
    let repaired_second = scenario.next("P01").expect("repaired second worker");
    scenario_assert_eq!(scenario, repaired_second.path, "P01/I01/S01/C01/T02");
    implement_and_accept_review(&mut scenario, repaired_second, "corrected")
        .expect("corrected second task");

    let accepted_before_candidate = scenario
        .status("P01")
        .expect("accepted status before candidate");
    let accepted_first = current_action(
        &scenario,
        &accepted_before_candidate,
        "P01/I01/S01/C01/T01",
        "implement",
    )
    .expect("accepted first action");
    let accepted_second = current_action(
        &scenario,
        &accepted_before_candidate,
        "P01/I01/S01/C01/T02",
        "implement",
    )
    .expect("accepted second action");
    let unaffected_third = current_action(
        &scenario,
        &accepted_before_candidate,
        "P01/I01/S01/C01/T03",
        "implement",
    )
    .expect("unaffected third action");
    scenario_assert_eq!(scenario, accepted_first.state, "accepted");
    scenario_assert_eq!(scenario, accepted_second.state, "accepted");
    scenario_assert_eq!(scenario, unaffected_third.state, "pending");
    let accepted_task_actions =
        task_actions(&scenario, &accepted_before_candidate).expect("accepted task action closure");
    scenario_assert_eq!(
        scenario,
        accepted_task_actions
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>(),
        expected_task_action_keys("P01", 3, 2)
    );

    scenario
        .create_document("P01/I01/S01/C01/T04", "Candidate Task")
        .expect("candidate task creation");
    scenario
        .insert_objective(
            "P01/I01/S01/C01/T04",
            "Seed a task only when the candidate is accepted.",
        )
        .expect("candidate task authoring");
    scenario
        .publish_revision("P01/I01/S01/C01/T04", 1)
        .expect("candidate task revision");
    revise_objective(
        &mut scenario,
        "P01/I01/S01/C01/T01",
        "Returned candidate objective.",
        2,
    )
    .expect("first candidate revision");
    let returned_revisions = revisions_with_replacement("P01", 4, "P01/I01/S01/C01/T01", 2);
    scenario
        .publish_snapshot("P01", &returned_revisions)
        .expect("returned candidate publication");
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_edit",
        json!({
            "path": "P01/I01/S01/C01/T03",
            "expected_generation": unaffected_third.generation,
            "document_operations": [],
            "dependency_operations": [{
                "operation": "add",
                "depends_on": "P01/I01/S01/C01/T01"
            }]
        }),
    )
    .expect("candidate freezes dependency edits");
    revise_objective(
        &mut scenario,
        "P01/I01/S01/C01/T01",
        "Nested candidate objective.",
        3,
    )
    .expect("nested candidate revision");
    let nested_revisions = revisions_with_replacement("P01", 4, "P01/I01/S01/C01/T01", 3);
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_publish",
        json!({
            "command": {
                "operation": "planning_snapshot",
                "path": "P01",
                "revisions": nested_revisions
            }
        }),
    )
    .expect("nested candidate is atomic");

    let returned_review = scenario.next("P01").expect("returned candidate review");
    assert_action(
        &scenario,
        &returned_review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );
    scenario
        .prompt(&returned_review)
        .expect("returned candidate prompt");
    scenario
        .submit(&returned_review, "returned")
        .expect("candidate return");
    let after_return = scenario.status("P01").expect("status after return");
    let returned_task_actions =
        task_actions(&scenario, &after_return).expect("returned task action closure");
    scenario_assert_eq!(scenario, returned_task_actions, accepted_task_actions);
    assert_rejected_without_cursor_change(
        &mut scenario,
        "P01",
        "coordinator_submit",
        json!({
            "path": returned_review.path,
            "generation": returned_review.generation,
            "context_digest": returned_review.context_digest,
            "outcome": "returned"
        }),
    )
    .expect("returned candidate result becomes stale");

    let accepted_revisions = revisions_with_replacement("P01", 4, "P01/I01/S01/C01/T01", 3);
    scenario
        .publish_snapshot("P01", &accepted_revisions)
        .expect("accepted candidate publication");
    scenario.restart().expect("candidate restart");
    let accepted_review = scenario.next("P01").expect("accepted candidate review");
    assert_action(
        &scenario,
        &accepted_review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );
    scenario
        .prompt(&accepted_review)
        .expect("accepted candidate prompt");
    scenario
        .submit(&accepted_review, "completed")
        .expect("accepted candidate completion");
    scenario
        .submit(&accepted_review, "accepted")
        .expect("candidate acceptance");

    let after_acceptance = scenario.status("P01").expect("status after acceptance");
    let invalidated_task_actions =
        task_actions(&scenario, &after_acceptance).expect("invalidated task action closure");
    scenario_assert_eq!(
        scenario,
        invalidated_task_actions
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>(),
        expected_task_action_keys("P01", 4, 0)
    );
    let accepted_snapshot = after_acceptance
        .pointer("/structuredContent/scope/planning/accepted/snapshot_digest")
        .and_then(Value::as_str)
        .expect("accepted candidate snapshot digest");
    for task in ["T01", "T02"] {
        let path = format!("P01/I01/S01/C01/{task}");
        let before = current_task_action(&scenario, &accepted_task_actions, &path, "implement")
            .expect("affected implementation before candidate");
        let after = current_task_action(&scenario, &invalidated_task_actions, &path, "implement")
            .expect("affected implementation after candidate");
        scenario_assert!(scenario, after.generation > before.generation);
        scenario_assert_eq!(scenario, after.state, "pending");
        scenario_assert_eq!(
            scenario,
            after.snapshot_digest.as_deref(),
            Some(accepted_snapshot)
        );
        scenario_assert!(
            scenario,
            accepted_task_actions.contains_key(&(path.clone(), "review".to_owned()))
        );
        scenario_assert!(
            scenario,
            !invalidated_task_actions.contains_key(&(path, "review".to_owned()))
        );
    }
    let preserved = current_task_action(
        &scenario,
        &accepted_task_actions,
        "P01/I01/S01/C01/T03",
        "implement",
    )
    .expect("preserved implementation before candidate");
    let after = current_task_action(
        &scenario,
        &invalidated_task_actions,
        "P01/I01/S01/C01/T03",
        "implement",
    )
    .expect("preserved implementation after candidate");
    scenario_assert_eq!(scenario, after, preserved);
    let seeded = current_task_action(
        &scenario,
        &invalidated_task_actions,
        "P01/I01/S01/C01/T04",
        "implement",
    )
    .expect("seeded implementation");
    scenario_assert_eq!(scenario, seeded.state, "pending");
    scenario_assert_eq!(
        scenario,
        seeded.snapshot_digest.as_deref(),
        Some(accepted_snapshot)
    );
    scenario.restart().expect("post-acceptance restart");
    let after_restart = scenario
        .status("P01")
        .expect("status after candidate acceptance restart");
    scenario_assert_eq!(scenario, after_restart, after_acceptance);
    let restarted_task_actions =
        task_actions(&scenario, &after_restart).expect("restarted task action closure");
    scenario_assert_eq!(scenario, restarted_task_actions, invalidated_task_actions);
    let invalidated_first = current_task_action(
        &scenario,
        &restarted_task_actions,
        "P01/I01/S01/C01/T01",
        "implement",
    )
    .expect("restarted first invalidated action");
    let resumed = scenario.next("P01").expect("resumed affected work");
    scenario_assert_eq!(scenario, resumed.path, "P01/I01/S01/C01/T01");
    scenario_assert_eq!(scenario, resumed.generation, invalidated_first.generation);
    scenario.finish().expect("comprehensive scenario cleanup");
}

fn author_project(
    scenario: &mut LifecycleScenario,
    project: &str,
    task_count: usize,
) -> Result<(), String> {
    let documents = [
        (format!("{project}/I01"), "Lifecycle"),
        (format!("{project}/I01/S01"), "Immediate Review"),
        (format!("{project}/I01/S01/C01"), "Two Task Cycle"),
    ];
    scenario.insert_objective(project, "Prove the lifecycle.")?;
    for (path, title) in &documents {
        scenario.create_document(path, title)?;
        scenario.insert_objective(path, &format!("Complete {path}."))?;
    }
    for task in 1..=task_count {
        let path = format!("{project}/I01/S01/C01/T{task:02}");
        scenario.create_document(&path, &format!("Task {task:02}"))?;
        scenario.insert_objective(&path, &format!("Complete {path}."))?;
    }
    if task_count > 1 {
        scenario.insert_dependency_section(&format!("{project}/I01/S01"), 1, "T01 -> T02")?;
    }
    let mut document_paths = vec![project.to_owned()];
    document_paths.extend(documents.into_iter().map(|(path, _)| path));
    document_paths.extend((1..=task_count).map(|task| format!("{project}/I01/S01/C01/T{task:02}")));
    for path in document_paths {
        let generation = if path.ends_with("/S01") { 2 } else { 1 };
        scenario.publish_revision(&path, generation)?;
    }
    scenario.publish_snapshot(project, &revision_paths(project, task_count, 1))
}

fn accept_initial_planning(
    scenario: &mut LifecycleScenario,
    project: &str,
) -> Result<Action, String> {
    for _ in 0..16 {
        let action = scenario.next(project)?;
        if action.stage == "implementation" {
            return Ok(action);
        }
        if action.stage != "planning_review" || action.role != "reviewer" {
            return Err(
                scenario.decorate(format!("unexpected pre-implementation action: {action:?}"))
            );
        }
        scenario.prompt(&action)?;
        scenario.submit(&action, "completed")?;
        scenario.submit(&action, "accepted")?;
    }
    Err(scenario.decorate("initial planning did not reach implementation within 16 actions"))
}

fn assert_action(
    scenario: &LifecycleScenario,
    action: &Action,
    path: &str,
    role: &str,
    kind: &str,
    stage: &str,
) {
    scenario_assert_eq!(scenario, action.path, path);
    scenario_assert_eq!(scenario, action.role, role);
    scenario_assert_eq!(scenario, action.action, kind);
    scenario_assert_eq!(scenario, action.stage, stage);
}

fn assert_rejected_without_cursor_change(
    scenario: &mut LifecycleScenario,
    scope: &str,
    tool: &str,
    arguments: Value,
) -> Result<(), String> {
    let document_path = arguments
        .pointer("/path")
        .or_else(|| arguments.pointer("/command/path"))
        .or_else(|| arguments.pointer("/correction/path"))
        .and_then(Value::as_str)
        .unwrap_or(scope)
        .to_owned();
    let before_status = scenario.status(scope)?;
    let before_document = scenario.document(&document_path)?;
    let before = status_cursor(scenario, &before_status)?;
    scenario.call_rejected(tool, arguments)?;
    let after_status = scenario.status(scope)?;
    let after_document = scenario.document(&document_path)?;
    let after = status_cursor(scenario, &after_status)?;
    if after != before {
        return Err(scenario.decorate(format!(
            "{tool} rejection advanced cursor from {before} to {after}"
        )));
    }
    if after_status != before_status {
        return Err(scenario.decorate(format!(
            "{tool} rejection changed the public status projection"
        )));
    }
    if after_document != before_document {
        return Err(scenario.decorate(format!(
            "{tool} rejection changed public document {document_path}"
        )));
    }
    Ok(())
}

fn status_cursor(scenario: &LifecycleScenario, status: &Value) -> Result<u64, String> {
    status
        .pointer("/structuredContent/workspace/cursor")
        .and_then(Value::as_u64)
        .ok_or_else(|| scenario.decorate(format!("status has no workspace cursor: {status}")))
}

fn authorized_fixture_path(
    scenario: &LifecycleScenario,
    prompt: &Value,
    file_name: &str,
) -> Result<PathBuf, String> {
    let paths = prompt_write_paths(scenario, prompt)?;
    let root = paths
        .iter()
        .find(|path| path.as_str() == "tests")
        .ok_or_else(|| scenario.decorate("fixture prompt does not authorize tests"))?;
    Ok(Path::new(root).join("conformance-fixture").join(file_name))
}

fn prompt_write_paths(scenario: &LifecycleScenario, prompt: &Value) -> Result<Vec<String>, String> {
    let paths = prompt
        .pointer("/structuredContent/repository_basis/authorized_write_paths")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("prompt omitted authorized write paths"))?;
    let paths = paths
        .iter()
        .map(|path| {
            path.as_str()
                .map(str::to_owned)
                .ok_or_else(|| scenario.decorate("prompt write path is not text"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if paths.is_empty() {
        return Err(scenario.decorate("prompt authorized write path list is empty"));
    }
    Ok(paths)
}

fn compact_write_paths(scenario: &LifecycleScenario, prompt: &str) -> Result<Vec<String>, String> {
    let mut lines = prompt.lines();
    lines
        .find(|line| *line == "Authorized write paths")
        .ok_or_else(|| scenario.decorate("compact prompt omitted authorized write paths"))?;
    let paths = lines
        .map_while(|line| line.strip_prefix("- ").map(str::to_owned))
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Err(scenario.decorate("compact prompt authorized write path list is empty"));
    }
    Ok(paths)
}

fn is_authorized_path(roots: &[String], path: &Path) -> bool {
    let candidate = path.to_string_lossy();
    roots.iter().any(|root| {
        candidate == root.as_str()
            || candidate
                .strip_prefix(root)
                .is_some_and(|suffix| suffix.starts_with('/'))
    })
}

fn implement_and_accept_review(
    scenario: &mut LifecycleScenario,
    worker: Action,
    attempt: &str,
) -> Result<Action, String> {
    if worker.role != "worker" || worker.action != "implement" || worker.stage != "implementation" {
        return Err(scenario.decorate(format!("unexpected worker action: {worker:?}")));
    }
    let prompt = scenario.prompt(&worker)?;
    let task =
        worker.path.rsplit('/').next().ok_or_else(|| {
            scenario.decorate(format!("worker path has no task: {}", worker.path))
        })?;
    let path = authorized_fixture_path(scenario, &prompt, &format!("{task}-{attempt}.txt"))?;
    scenario.commit_implementation(
        &path,
        &format!("{} {attempt}\n", worker.path),
        &format!("implement {task} {attempt}"),
    )?;
    scenario.verify(&worker)?;
    scenario.submit(&worker, "completed")?;
    let project =
        worker.path.split('/').next().ok_or_else(|| {
            scenario.decorate(format!("worker path has no project: {}", worker.path))
        })?;
    let review = scenario.next(project)?;
    if review.path != worker.path || review.role != "reviewer" || review.stage != "task_review" {
        return Err(scenario.decorate(format!(
            "worker was not followed by its task review: {review:?}"
        )));
    }
    scenario.prompt(&review)?;
    scenario.verify(&review)?;
    scenario.submit(&review, "completed")?;
    scenario.submit(&review, "accepted")?;
    Ok(review)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CurrentAction {
    generation: u64,
    state: String,
    snapshot_digest: Option<String>,
}

type TaskActionMap = BTreeMap<(String, String), CurrentAction>;

fn current_action(
    scenario: &LifecycleScenario,
    status: &Value,
    path: &str,
    action: &str,
) -> Result<CurrentAction, String> {
    let actions = status
        .pointer("/structuredContent/scope/actions")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("status omitted the action list"))?;
    let mut matches = actions.iter().filter(|entry| {
        entry.get("path").and_then(Value::as_str) == Some(path)
            && entry.get("action").and_then(Value::as_str) == Some(action)
    });
    let current = matches.next().ok_or_else(|| {
        scenario.decorate(format!(
            "status has no {action} action for {path}: {status}"
        ))
    })?;
    if matches.next().is_some() {
        return Err(scenario.decorate(format!(
            "status has duplicate current {action} actions for {path}: {status}"
        )));
    }
    current_action_value(scenario, current)
}

fn task_actions(scenario: &LifecycleScenario, status: &Value) -> Result<TaskActionMap, String> {
    let actions = status
        .pointer("/structuredContent/scope/actions")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("status omitted the action list"))?;
    let mut current = BTreeMap::new();
    for entry in actions {
        let path = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| scenario.decorate("status action omitted its path"))?;
        let action = entry
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| scenario.decorate("status action omitted its kind"))?;
        if !path
            .rsplit('/')
            .next()
            .is_some_and(|component| component.starts_with('T'))
            || !matches!(action, "implement" | "review")
        {
            continue;
        }
        let key = (path.to_owned(), action.to_owned());
        let value = current_action_value(scenario, entry)?;
        if current.insert(key.clone(), value).is_some() {
            return Err(
                scenario.decorate(format!("status has duplicate current task action {key:?}"))
            );
        }
    }
    Ok(current)
}

fn current_task_action<'a>(
    scenario: &LifecycleScenario,
    actions: &'a TaskActionMap,
    path: &str,
    action: &str,
) -> Result<&'a CurrentAction, String> {
    actions
        .get(&(path.to_owned(), action.to_owned()))
        .ok_or_else(|| scenario.decorate(format!("task action set omitted {path} {action}")))
}

fn expected_task_action_keys(
    project: &str,
    task_count: usize,
    reviewed_task_count: usize,
) -> BTreeSet<(String, String)> {
    let mut keys = (1..=task_count)
        .map(|task| {
            (
                format!("{project}/I01/S01/C01/T{task:02}"),
                "implement".to_owned(),
            )
        })
        .collect::<BTreeSet<_>>();
    keys.extend((1..=reviewed_task_count).map(|task| {
        (
            format!("{project}/I01/S01/C01/T{task:02}"),
            "review".to_owned(),
        )
    }));
    keys
}

fn current_action_value(
    scenario: &LifecycleScenario,
    current: &Value,
) -> Result<CurrentAction, String> {
    Ok(CurrentAction {
        generation: current
            .get("generation")
            .and_then(Value::as_u64)
            .ok_or_else(|| scenario.decorate("status action omitted its generation"))?,
        state: current
            .get("state")
            .and_then(Value::as_str)
            .ok_or_else(|| scenario.decorate("status action omitted its state"))?
            .to_owned(),
        snapshot_digest: current
            .pointer("/selected_snapshot/snapshot_digest")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn revise_objective(
    scenario: &mut LifecycleScenario,
    path: &str,
    body: &str,
    expected_revision: u64,
) -> Result<(), String> {
    let document = scenario.document(path)?;
    let content = document.get("structuredContent").ok_or_else(|| {
        scenario.decorate(format!("document has no structuredContent: {document}"))
    })?;
    let generation = content
        .get("generation")
        .and_then(Value::as_u64)
        .ok_or_else(|| scenario.decorate(format!("document has no generation: {content}")))?;
    let section_id = content
        .get("sections")
        .and_then(Value::as_array)
        .and_then(|sections| {
            sections
                .iter()
                .find(|section| section.get("kind").and_then(Value::as_str) == Some("objective"))
        })
        .and_then(|section| section.get("section_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("document has no objective section: {content}")))?
        .to_owned();
    scenario.replace_objective(path, generation, &section_id, body)?;
    scenario.publish_revision(path, generation + 1)?;
    if generation + 1 != expected_revision {
        return Err(scenario.decorate(format!(
            "expected revision V{expected_revision:02}, document reached V{:02}",
            generation + 1
        )));
    }
    Ok(())
}

fn revisions_with_replacement(
    project: &str,
    task_count: usize,
    replacement_path: &str,
    version: u64,
) -> Vec<String> {
    revision_paths(project, task_count, 1)
        .into_iter()
        .map(|path| {
            if path.starts_with(&format!("{replacement_path}/V")) {
                format!("{replacement_path}/V{version:02}")
            } else {
                path
            }
        })
        .collect()
}
