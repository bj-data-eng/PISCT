use super::support::*;

use crate::coordination::protocol_transport::StatelessIoTransport;
use rmcp::transport::Transport as _;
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
    let mut responses = Vec::new();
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

async fn malformed_json_session() -> (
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
    let valid = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {"_meta": request_meta()}
    });
    client_write
        .write_all(b"{\"jsonrpc\":\"2.0\",\n")
        .await
        .expect("write malformed MCP request");
    client_write
        .write_all(&serde_json::to_vec(&valid).expect("valid raw request JSON"))
        .await
        .expect("write valid MCP request");
    client_write
        .write_all(b"\n")
        .await
        .expect("terminate valid MCP request");

    let mut responses = Vec::new();
    for _ in 0..2 {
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
            "server closed before returning both malformed and valid responses"
        );
        responses.push(serde_json::from_str(&line).expect("raw MCP response JSON"));
    }
    drop(client_write);
    (responses, server)
}

fn assert_error(response: &serde_json::Value, code: i64) {
    assert_eq!(response["jsonrpc"], "2.0", "{response}");
    assert_eq!(response["error"]["code"], code, "{response}");
}

pub(crate) async fn verify_protocol_errors_follow_shape_method_meta_version_order() {
    let requests = [
        serde_json::json!({
            "jsonrpc": "1.0",
            "id": 1,
            "method": "missing/method",
            "params": {"_meta": []}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "missing/method",
            "params": {"_meta": {}}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/list",
            "params": {"_meta": []}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                "io.modelcontextprotocol/clientCapabilities": {},
                "io.modelcontextprotocol/clientInfo": {"name": "client"}
            }}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                "io.modelcontextprotocol/clientCapabilities": []
            }}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                "io.modelcontextprotocol/clientCapabilities": {}
            }}
        }),
    ];
    let (responses, server) = raw_session(&requests).await;

    assert_error(&responses[0], -32600);
    assert_error(&responses[1], -32601);
    assert_error(&responses[2], -32602);
    assert_error(&responses[3], -32602);
    assert_error(&responses[4], -32602);
    assert_error(&responses[5], -32022);
    assert_eq!(
        responses[5]["error"]["data"],
        serde_json::json!({
            "requested": "2025-11-25",
            "supported": ["2026-07-28"]
        })
    );

    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

pub(crate) async fn verify_request_authority_is_not_inherited() {
    let requests = [
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {"_meta": request_meta()}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/list",
            "params": {"_meta": request_meta()}
        }),
    ];
    let (responses, server) = raw_session(&requests).await;

    assert_eq!(
        responses[0]["result"]["tools"].as_array().map(Vec::len),
        Some(28)
    );
    assert_error(&responses[1], -32602);
    assert_eq!(
        responses[2]["result"]["tools"].as_array().map(Vec::len),
        Some(28)
    );

    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

pub(crate) async fn verify_client_info_never_selects_authority() {
    let worktree = env!("CARGO_MANIFEST_DIR");
    let valid_client = serde_json::json!({
        "name": worktree,
        "version": "1.0.0",
        "title": "Test client",
        "description": "Request-local test identity",
        "websiteUrl": "https://example.invalid/client",
        "icons": [{"src": "data:image/png;base64,AA==", "mimeType": "image/png"}],
        "io.modelcontextprotocol/clientLabel": {"value": "round-trip"}
    });
    let requests = [
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
                "io.modelcontextprotocol/clientInfo": valid_client
            }}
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
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
                "io.modelcontextprotocol/clientInfo": {
                    "name": "client",
                    "version": "1.0.0",
                    "website_url": "https://example.invalid/misspelled"
                }
            }}
        }),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "coordinator_status",
                "arguments": {"concern": "workspace"},
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                    "io.modelcontextprotocol/clientInfo": {
                        "name": worktree,
                        "version": "1.0.0"
                    }
                }
            }
        }),
    ];
    let (responses, server) = raw_session(&requests).await;

    assert_eq!(responses[0]["result"], responses[1]["result"]);
    assert_error(&responses[2], -32602);
    assert_eq!(
        responses[3]["result"]["structuredContent"]["code"], "workspace_unavailable",
        "{}",
        responses[3]
    );

    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

pub(crate) async fn verify_cancellation_uses_distinct_notification_metadata() {
    let (mut client_write, server_read) = tokio::io::duplex(4096);
    let (server_write, _client_read) = tokio::io::duplex(4096);
    let invalid = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {
            "requestId": "request-with-invalid-authority",
            "reason": "request authority is invalid notification metadata",
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
                "io.modelcontextprotocol/clientInfo": {
                    "name": "invalid-cancellation-client",
                    "version": "1.0.0"
                },
                "x-codex-turn-metadata": {"workspaces": {}}
            }
        }
    });
    let valid = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {
            "requestId": "context-free-request",
            "reason": "valid notification metadata",
            "_meta": {"io.example/trace": "accepted"}
        }
    });
    let mut encoded = serde_json::to_vec(&invalid).expect("invalid cancel notification JSON");
    encoded.push(b'\n');
    encoded.extend(
        serde_json::to_vec(&valid)
            .expect("valid cancel notification JSON")
            .as_slice(),
    );
    encoded.push(b'\n');
    client_write
        .write_all(&encoded)
        .await
        .expect("write cancellation notification");
    drop(client_write);

    let mut transport = StatelessIoTransport::new(server_read, server_write);
    let received = transport
        .receive()
        .await
        .expect("valid context-free cancellation must enter request dispatch");
    let received = serde_json::to_value(received).expect("accepted cancellation JSON");
    assert_eq!(received, valid);
    assert!(
        transport.receive().await.is_none(),
        "request-authority cancellation must have been rejected before the valid notification"
    );
}

#[tokio::test]
async fn protocol_errors_follow_shape_method_meta_version_order() {
    verify_protocol_errors_follow_shape_method_meta_version_order().await;
}

#[tokio::test]
async fn request_authority_is_not_inherited() {
    verify_request_authority_is_not_inherited().await;
}

#[tokio::test]
async fn client_info_never_selects_authority() {
    verify_client_info_never_selects_authority().await;
}

#[tokio::test]
async fn cancellation_uses_distinct_notification_metadata() {
    verify_cancellation_uses_distinct_notification_metadata().await;
}

pub(crate) async fn verify_malformed_json_returns_parse_error_and_preserves_session() {
    let (responses, server) = malformed_json_session().await;

    assert_eq!(
        responses[0],
        serde_json::json!({
            "jsonrpc": "2.0",
            "error": {
                "code": -32700,
                "message": "Parse error"
            }
        })
    );
    assert_eq!(responses[1]["id"], 1, "{}", responses[1]);
    assert_eq!(
        responses[1]["result"]["tools"].as_array().map(Vec::len),
        Some(28),
        "{}",
        responses[1]
    );

    server
        .await
        .expect("raw MCP server join")
        .expect("raw MCP server");
}

#[tokio::test]
async fn malformed_json_returns_parse_error_and_preserves_session() {
    verify_malformed_json_returns_parse_error_and_preserves_session().await;
}
