mod support;

use pisct_ledger::{
    Column, ColumnKey, ColumnLabel, ColumnType, Command, CommandResult, CreateLedger,
    LedgerDefinition, LedgerSchema, LedgerTitle, WorkspaceGuard, WorkspaceName, WorkspaceRevision,
};
use serde_json::json;

use support::{HostProcess, domain_value, ledger_input, structured};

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

fn enum_object_variants(schema: &serde_json::Value) -> Vec<String> {
    schema["oneOf"]
        .as_array()
        .expect("closed enum alternatives")
        .iter()
        .map(|variant| {
            variant["properties"]
                .as_object()
                .expect("enum object properties")
                .keys()
                .next()
                .expect("one enum variant")
                .clone()
        })
        .collect()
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
        tagged_variants(&action["inputSchema"], "action"),
        [
            "checkout_role",
            "submit_role",
            "return_role",
            "answer_attestation",
        ]
    );
    assert_eq!(
        tagged_variants(&action["outputSchema"]["$defs"]["ActionSuccess"], "action"),
        [
            "checkout_role",
            "submit_role",
            "return_role",
            "answer_attestation",
        ]
    );
    assert_eq!(
        enum_object_variants(&action["inputSchema"]["$defs"]["SubmittedRoleOutcome"]),
        [
            "implementation",
            "review",
            "architectural_review",
            "adjudication",
        ]
    );
    assert_eq!(
        enum_object_variants(&action["inputSchema"]["$defs"]["ReturnedRoleOutcome"]),
        ["returned"]
    );
    assert_eq!(
        action["inputSchema"]["$defs"]["SubmitRoleInput"]["properties"]["submission"]["$ref"],
        "#/$defs/SubmittedRoleOutcome"
    );
    assert_eq!(
        action["inputSchema"]["$defs"]["ReturnRoleInput"]["properties"]["submission"]["$ref"],
        "#/$defs/ReturnedRoleOutcome"
    );
    let action_schema = serde_json::to_string(action).expect("action schema JSON");
    assert!(!action_schema.contains("ObjectPayload"));
    assert!(!action_schema.contains("ObjectResult"));

    let inspect_variants = tagged_variants(&tool(&listing, "inspect")["inputSchema"], "action");
    for generic in ["action_authority", "execution", "completion"] {
        assert!(inspect_variants.contains(&generic.to_owned()));
    }
    assert!(!inspect_variants.contains(&"effect".to_owned()));
    let removed_effect = host.call("inspect", json!({"action": "effect", "request": {}}));
    assert_eq!(removed_effect["error"]["code"], -32602);

    for removed in ["role", "attest", "effect"] {
        let response = host.call(removed, json!({}));
        assert_eq!(response["error"]["code"], -32602, "{removed}: {response}");
    }

    let workspaces = host.call(
        "inspect",
        json!({"action": "workspaces", "request": {"limit": 8}}),
    );
    assert_eq!(structured(&workspaces)["action"], "workspaces");
    assert_eq!(structured(&workspaces)["value"]["workspaces"], json!([]));

    host.close_input_and_wait();
}

#[test]
fn authenticated_follower_uses_the_same_catalog_and_eof_does_not_stop_leader() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let mut leader = HostProcess::spawn(&state);
    support::wait_for_runtime_record(&state);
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
        json!({"action": "create", "request": ledger_input(&create)}),
    );
    assert!(matches!(
        serde_json::from_value::<CommandResult>(domain_value(&created)).expect("create result"),
        CommandResult::LedgerCreated { .. }
    ));
    let leader_view = leader.call(
        "inspect",
        json!({
            "action": "ledger_workspace",
            "request": {"workspace": workspace.as_str()}
        }),
    );
    assert_eq!(structured(&leader_view)["value"]["result"], "workspace");

    follower.close_input_and_wait();
    let still_serving = leader.call(
        "inspect",
        json!({"action": "workspaces", "request": {"limit": 1}}),
    );
    assert_eq!(structured(&still_serving)["action"], "workspaces");
    leader.close_input_and_wait();
}
