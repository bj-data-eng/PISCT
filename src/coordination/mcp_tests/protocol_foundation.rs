use super::support::*;
use super::*;

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

fn request_meta() -> serde_json::Value {
    serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    })
}

async fn raw_session(
    requests: &[serde_json::Value],
) -> (
    Vec<serde_json::Value>,
    tokio::task::JoinHandle<Result<(), String>>,
) {
    let service = provenance_bound_test_service().await;
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (server_read, server_write) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let running = service
            .serve((server_read, server_write))
            .await
            .map_err(|error| error.to_string())?;
        running
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    });

    let (client_read, mut client_write) = tokio::io::split(client);
    let mut client_read = BufReader::new(client_read);
    let mut responses = Vec::with_capacity(requests.len());
    for request in requests {
        let mut encoded = serde_json::to_vec(request).expect("raw request JSON");
        encoded.push(b'\n');
        client_write
            .write_all(&encoded)
            .await
            .expect("write raw MCP request");

        if request.get("id").is_some() {
            let mut line = String::new();
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                client_read.read_line(&mut line),
            )
            .await
            .expect("raw MCP response deadline")
            .expect("read raw MCP response");
            assert!(
                !line.is_empty(),
                "server closed before returning a response"
            );
            responses.push(serde_json::from_str(&line).expect("raw MCP response JSON"));
        }
    }
    drop(client_write);
    (responses, server)
}

fn assert_method_not_found(response: &serde_json::Value, id: u64) {
    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], id);
    assert_eq!(response["error"]["code"], -32601, "{response}");
}

pub(crate) async fn verify_server_discover_matches_modern_closed_contract() {
    let requests = [
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {"_meta": request_meta()}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "server/discover",
            "params": {"_meta": request_meta(), "unexpected": true}
        }),
    ];
    let (responses, server) = raw_session(&requests).await;

    assert_eq!(
        responses[0],
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "resultType": "complete",
                "supportedVersions": ["2026-07-28"],
                "capabilities": {
                    "tools": {"listChanged": false},
                    "resources": {"subscribe": false, "listChanged": false},
                    "extensions": {
                        "io.modelcontextprotocol/ui": {
                            "mimeTypes": ["text/html;profile=mcp-app"]
                        }
                    }
                },
                "_meta": {
                    "io.modelcontextprotocol/serverInfo": {
                        "name": "surgeist-agent-coordination",
                        "version": "0.8.0",
                        "title": "Surgeist Coordination Plane",
                        "description": "Local path-driven role coordination and verification"
                    }
                },
                "instructions": "Use tools/list for operation schemas. Stateful coordination requires one trusted Codex workspace; carry returned guards across calls.",
                "ttlMs": 0,
                "cacheScope": "private"
            }
        })
    );
    assert_eq!(responses[1]["id"], 2);
    assert_eq!(responses[1]["error"]["code"], -32602, "{}", responses[1]);

    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

pub(crate) async fn verify_legacy_session_methods_are_unavailable() {
    let requests = [
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "legacy-client", "version": "1.0.0"}
            }
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "ping",
            "params": {"_meta": request_meta()}
        }),
    ];
    let (responses, server) = raw_session(&requests).await;

    assert_method_not_found(&responses[0], 1);
    assert_method_not_found(&responses[1], 2);

    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

pub(crate) async fn verify_existing_registry_results_add_only_complete_result_type() {
    let service = provenance_bound_test_service().await;
    let compact = service
        .tool_help(Parameters(ToolHelpRequest {
            tool: ToolName::CoordinatorPublish,
        }))
        .await
        .expect("compact tool result");
    let failure = ToolError::Domain(ToolFailure {
        code: "expected_failure",
        message: "expected domain failure".into(),
        retryable: false,
        path: None,
        expected_generation: None,
        observed_generation: None,
    })
    .into_call_tool_result()
    .expect("domain failure result");
    let resource = Resource::new(WIDGET_URI, "surgeist-coordination-dashboard-launcher");
    let resource_list = ListResourcesResult::with_all_items(vec![resource]);
    let resource_read =
        ReadResourceResult::new(vec![ResourceContents::text(WIDGET_HTML, WIDGET_URI)]);
    let discovery = discovery_result();

    for (kind, result) in [
        (
            "compact tool",
            serde_json::to_value(compact).expect("compact JSON"),
        ),
        (
            "tool error",
            serde_json::to_value(failure).expect("error JSON"),
        ),
        (
            "resource list",
            serde_json::to_value(resource_list).expect("resource list JSON"),
        ),
        (
            "resource read",
            serde_json::to_value(resource_read).expect("resource read JSON"),
        ),
        (
            "discovery",
            serde_json::to_value(discovery).expect("discovery JSON"),
        ),
    ] {
        assert_eq!(result["resultType"], "complete", "{kind}: {result}");
    }

    let requests = [
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {"_meta": request_meta()}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {"_meta": request_meta()}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/list",
            "params": {"_meta": request_meta()}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "resources/read",
            "params": {"_meta": request_meta(), "uri": WIDGET_URI}
        }),
    ];
    let (responses, server) = raw_session(&requests).await;
    for (kind, response) in [
        ("discovery", &responses[0]),
        ("tool list", &responses[1]),
        ("resource list", &responses[2]),
        ("resource read", &responses[3]),
    ] {
        assert_eq!(response["result"]["resultType"], "complete", "{kind}");
    }
    assert_eq!(
        responses[1]["result"]["tools"].as_array().map(Vec::len),
        Some(28)
    );
    let raw_create = responses[1]["result"]["tools"]
        .as_array()
        .and_then(|tools| {
            tools
                .iter()
                .find(|tool| tool["name"] == "coordinator_create")
        })
        .expect("raw tools/list coordinator_create descriptor");
    let compiled_create = CoordinationService::describe_tool(ToolName::CoordinatorCreate)
        .expect("compiled coordinator_create descriptor");
    assert_eq!(
        raw_create["inputSchema"],
        serde_json::Value::Object(compiled_create.tool().input_schema.as_ref().clone())
    );
    assert_eq!(raw_create["inputSchema"]["type"], "object");
    assert!(
        raw_create["inputSchema"]
            .get("additionalProperties")
            .is_none()
    );
    let create_branches = raw_create["inputSchema"]
        .get("oneOf")
        .or_else(|| raw_create["inputSchema"].get("anyOf"))
        .and_then(serde_json::Value::as_array)
        .expect("raw closed create union");
    assert_eq!(create_branches.len(), 2);
    assert!(
        create_branches.iter().all(|branch| {
            branch["type"] == "object" && branch["additionalProperties"] == false
        })
    );
    for response in &responses[1..] {
        assert_eq!(response["result"]["ttlMs"], 0);
        assert_eq!(response["result"]["cacheScope"], "private");
    }
    assert_eq!(
        responses[2]["result"]["resources"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        responses[3]["result"]["contents"].as_array().map(Vec::len),
        Some(1)
    );
    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

#[tokio::test]
async fn server_discover_matches_modern_closed_contract() {
    verify_server_discover_matches_modern_closed_contract().await;
}

#[tokio::test]
async fn legacy_session_methods_are_unavailable() {
    verify_legacy_session_methods_are_unavailable().await;
}

#[tokio::test]
async fn existing_registry_results_add_only_complete_result_type() {
    verify_existing_registry_results_add_only_complete_result_type().await;
}
