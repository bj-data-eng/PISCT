#![forbid(unsafe_code)]

mod conformance;

use conformance::{
    EXPECTED_RESOURCE_URI, FailureClass, McpProcess, ScenarioFixture, parse_protocol_line,
    validate_discovery,
};
use serde_json::{Value, json};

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
fn protocol_parser_rejects_non_json_and_non_rpc_stdout() {
    let non_json = parse_protocol_line("server ready").expect_err("non-JSON stdout");
    assert_eq!(non_json.class, FailureClass::Protocol);
    assert!(non_json.detail.contains("non-JSON"));

    let non_rpc = parse_protocol_line(r#"{"status":"ready"}"#).expect_err("non-RPC JSON");
    assert_eq!(non_rpc.class, FailureClass::Protocol);
    assert!(non_rpc.detail.contains("jsonrpc 2.0"));

    let empty_rpc = parse_protocol_line(r#"{"jsonrpc":"2.0"}"#).expect_err("empty RPC message");
    assert_eq!(empty_rpc.class, FailureClass::Protocol);
    assert!(empty_rpc.detail.contains("no response ID"));
}
