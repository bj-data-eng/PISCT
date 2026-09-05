mod support;

use pisct_ledger::{
    Column, ColumnKey, ColumnLabel, ColumnType, Command, CreateLedger, LedgerDefinition,
    LedgerSchema, LedgerTitle, WorkspaceGuard, WorkspaceName, WorkspaceRevision,
};
use serde_json::json;

use support::{HostProcess, inspect_value, ledger_created, ledger_input, structured};

fn tool<'a>(listing: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    listing["result"]["tools"]
        .as_array()
        .expect("tool listing")
        .iter()
        .find(|tool| tool["name"] == name)
        .unwrap_or_else(|| panic!("{name} tool"))
}

fn action_tool(listing: &serde_json::Value) -> &serde_json::Value {
    tool(listing, "action")
}

fn tagged_variants(schema: &serde_json::Value, tag: &str) -> Vec<String> {
    schema["oneOf"]
        .as_array()
        .expect("closed tagged union")
        .iter()
        .map(|variant| {
            variant["properties"][tag]["const"]
                .as_str()
                .expect("constant variant tag")
                .to_owned()
        })
        .collect()
}

fn assert_local_refs(root: &serde_json::Value, value: &serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref").and_then(serde_json::Value::as_str) {
                assert!(
                    root.pointer(reference.strip_prefix('#').expect("local reference"))
                        .is_some(),
                    "unresolved {reference}"
                );
            }
            for child in fields.values() {
                assert_local_refs(root, child);
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                assert_local_refs(root, child);
            }
        }
        _ => {}
    }
}

#[test]
fn real_stdio_discovery_lists_exactly_six_typed_tools_and_closes_cleanly() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let mut host = HostProcess::spawn(&state);

    let discovery = host.discover();
    assert_eq!(
        discovery["result"]["supportedVersions"],
        json!(["2026-07-28"])
    );
    assert_eq!(
        discovery["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "pisct-host"
    );

    let listing = host.list_tools();
    let tools = listing["result"]["tools"]
        .as_array()
        .expect("tool listing is an array");
    let names = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        ["action", "inspect", "ledger", "plan", "purge", "repository"]
    );
    assert!(
        tools
            .iter()
            .all(|tool| tool["inputSchema"]["type"] == "object")
    );
    assert!(
        tools
            .iter()
            .all(|tool| tool["outputSchema"].get("anyOf").is_some())
    );

    let action = action_tool(&listing);
    assert_eq!(
        tagged_variants(&action["inputSchema"], "op"),
        [
            "checkout_role",
            "submit_role",
            "return_role",
            "answer_attestation",
        ]
    );
    assert_eq!(
        tagged_variants(&action["outputSchema"]["$defs"]["ActionOutput"], "op"),
        [
            "checkout_role",
            "submit_role",
            "return_role",
            "answer_attestation",
        ]
    );
    assert_eq!(
        tagged_variants(&action["inputSchema"]["$defs"]["Outcome"], "kind"),
        [
            "implementation",
            "review",
            "architectural_review",
            "adjudication",
        ]
    );
    assert_eq!(
        action["inputSchema"]["$defs"]["RoleSubmissionInput"]["properties"]["outcome"]["$ref"],
        "#/$defs/Outcome"
    );
    assert!(action["inputSchema"]["$defs"]["ReturnInput"]["properties"]["reason"].is_object());
    let action_schema = serde_json::to_string(action).expect("action schema JSON");
    assert!(!action_schema.contains("ObjectPayload"));
    assert!(!action_schema.contains("ObjectResult"));

    let expected = [
        ("inspect", vec!["status", "read", "preview"]),
        (
            "plan",
            vec![
                "create_project_draft",
                "start_draft",
                "patch_draft",
                "rebase_draft",
                "abandon_draft",
                "publish_draft",
                "establish_lifecycle_basis",
                "resolve_finding",
                "confirm_candidate",
                "abandon_candidate",
                "set_project_archived",
                "generate",
            ],
        ),
        ("ledger", vec!["create", "apply_batch"]),
        ("repository", vec!["confirm"]),
        ("purge", vec!["confirm"]),
    ];
    let mut count = 4;
    for (name, operations) in expected {
        assert_eq!(
            tagged_variants(&tool(&listing, name)["inputSchema"], "op"),
            operations
        );
        count += operations.len();
    }
    assert_eq!(count, 23);
    for tool in tools {
        assert_local_refs(&tool["inputSchema"], &tool["inputSchema"]);
        assert_local_refs(&tool["outputSchema"], &tool["outputSchema"]);
        let schemas = tool.to_string();
        assert!(!schemas.contains("ObjectPayload"));
        assert!(!schemas.contains("ObjectResult"));
    }
    assert_eq!(
        tool(&listing, "inspect")["annotations"]["readOnlyHint"],
        true
    );
    assert_eq!(tool(&listing, "plan")["annotations"]["readOnlyHint"], false);
    assert_eq!(
        tool(&listing, "plan")["annotations"]["destructiveHint"],
        true
    );
    assert_eq!(tool(&listing, "plan")["annotations"]["openWorldHint"], true);
    for arguments in [
        json!({"action": "status", "request": {"kind": "workspaces", "target": {}}}),
        json!({"op": "workspaces", "request": {}}),
        json!({"op": "effect", "request": {}}),
    ] {
        let rejected = host.call("inspect", arguments);
        assert_eq!(rejected["error"]["code"], -32602);
    }

    for removed in ["role", "attest", "effect"] {
        let response = host.call(removed, json!({}));
        assert_eq!(response["error"]["code"], -32602, "{removed}: {response}");
    }

    let workspaces = host.call(
        "inspect",
        json!({"op": "status", "request": {"selector":{"kind": "workspaces", "target": {"limit": 8}}}}),
    );
    assert_eq!(structured(&workspaces)["op"], "status");
    assert_eq!(
        inspect_value(&workspaces, "workspaces")["workspaces"],
        json!([])
    );

    host.close_input_and_wait();
}

#[test]
fn authenticated_follower_uses_the_same_catalog_and_eof_does_not_stop_leader() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let mut leader = HostProcess::spawn(&state);
    support::wait_for_runtime_record(&mut leader, &state);
    let mut follower = HostProcess::spawn(&state);

    let leader_tools = leader.list_tools();
    let follower_tools = follower.list_tools();
    assert_eq!(
        leader_tools["result"]["tools"],
        follower_tools["result"]["tools"]
    );
    assert_eq!(
        action_tool(&leader_tools)["inputSchema"],
        action_tool(&follower_tools)["inputSchema"]
    );
    assert_eq!(
        action_tool(&leader_tools)["outputSchema"],
        action_tool(&follower_tools)["outputSchema"]
    );

    let workspace = WorkspaceName::new("shared-host").expect("workspace");
    let create = Command::CreateLedger(CreateLedger::new(
        WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::ABSENT),
        LedgerDefinition::new(
            LedgerTitle::new("Shared authority").expect("title"),
            LedgerSchema::new(vec![Column::new(
                ColumnKey::new("detail").expect("key"),
                ColumnLabel::new("Detail").expect("label"),
                ColumnType::Text,
                true,
            )])
            .expect("schema"),
        ),
    ));
    let created = follower.call(
        "ledger",
        json!({"op": "create", "request": ledger_input(&create)}),
    );
    assert_eq!(ledger_created(&created).0.address(), "L01/V01");
    let leader_view = leader.call(
        "inspect",
        json!({
            "op": "status",
            "request": {"selector":{"kind": "workspace", "target": {"collection": "ledgers", "workspace": workspace.as_str()}}}
        }),
    );
    assert_eq!(
        inspect_value(&leader_view, "ledgers")["ledgers"]
            .as_array()
            .expect("ledger directory")
            .len(),
        1
    );

    follower.close_input_and_wait();
    let still_serving = leader.call(
        "inspect",
        json!({"op": "status", "request": {"selector":{"kind": "workspaces", "target": {"limit": 1}}}}),
    );
    assert_eq!(structured(&still_serving)["op"], "status");
    leader.close_input_and_wait();
}
