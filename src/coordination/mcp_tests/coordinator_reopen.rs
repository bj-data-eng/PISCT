use super::*;

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use crate::coordination::{
    direct_reopen_tests::{
        accepted_sequence_fixture, completed_fixture, document_generations, durable_state,
    },
    role::direct_reopen_contract::{CoordinatorReopenRequest, DirectReopenKind},
};

fn service(store: CoordinationStore) -> CoordinationService {
    CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("direct reopen service")
}

fn request(path: &str, expected_generation: u64) -> CoordinatorReopenRequest {
    CoordinatorReopenRequest {
        path: path.to_owned(),
        expected_generation,
        reason: "reuse this exact closed generation".to_owned(),
    }
}

fn raw_meta(repository: &std::path::Path) -> serde_json::Value {
    serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "x-codex-turn-metadata": {
            "workspaces": {
                repository.to_string_lossy(): {
                    "associated_remote_urls": {},
                    "has_changes": false
                }
            }
        }
    })
}

async fn raw_reopen(
    service: CoordinationService,
    repository: &std::path::Path,
    requests: &[serde_json::Value],
) -> Vec<serde_json::Value> {
    let (client, server) = tokio::io::duplex(2 * 1_048_576);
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
    for (index, arguments) in requests.iter().enumerate() {
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": index + 1,
            "method": "tools/call",
            "params": {
                "name": "coordinator_reopen",
                "arguments": arguments,
                "_meta": raw_meta(repository)
            }
        });
        let mut encoded = serde_json::to_vec(&request).expect("raw reopen request");
        encoded.push(b'\n');
        client_write
            .write_all(&encoded)
            .await
            .expect("write raw reopen request");
        let mut line = String::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            client_read.read_line(&mut line),
        )
        .await
        .expect("raw reopen response deadline")
        .expect("read raw reopen response");
        responses.push(serde_json::from_str(&line).expect("raw reopen response JSON"));
    }
    drop(client_write);
    drop(client_read);
    server
        .await
        .expect("raw reopen server join")
        .expect("raw reopen server");
    responses
}

pub(crate) async fn verify_coordinator_reopen_routes_all_pisct_and_returns_complete_receipt() {
    for (path, expected_kind) in [
        ("P02", DirectReopenKind::Project),
        ("P02/I01", DirectReopenKind::Initiative),
        ("P02/I01/S01", DirectReopenKind::Sequence),
        ("P02/I01/S01/C01", DirectReopenKind::Cycle),
        ("P02/I01/S01/C01/T01", DirectReopenKind::Task),
    ] {
        let (store, workspace, _project, repository, actor) = if path.ends_with("/S01") {
            accepted_sequence_fixture(false).await
        } else {
            completed_fixture(2).await
        };
        let generation = if path.ends_with("/S01") {
            1
        } else {
            document_generations(&store, &workspace).await[path]
        };
        let authored = request(path, generation);
        let direct = store
            .direct_reopen(&actor, &workspace, authored.clone())
            .await
            .expect("direct reopen service");
        assert_eq!(direct.kind, expected_kind);
        assert_eq!(direct.path, path);
        assert_eq!(direct.from_generation, generation);
        assert_eq!(direct.to_generation, generation + 1);
        assert!(!direct.invalidated_reviews.is_empty());
        assert_eq!(
            direct.invalidated_reviews.len(),
            direct.reseeded_actions.len()
        );

        let expected = serde_json::to_value(&direct).expect("direct receipt JSON");
        let raw = raw_reopen(
            service(store),
            &repository.path().canonicalize().unwrap(),
            &[serde_json::to_value(authored).expect("raw authored request")],
        )
        .await;
        assert_eq!(raw[0]["result"]["resultType"], "complete");
        assert_eq!(raw[0]["result"]["isError"], false);
        assert_eq!(raw[0]["result"]["structuredContent"], expected);
        assert_eq!(raw[0]["result"]["content"], serde_json::json!([]));
    }
}

pub(crate) async fn verify_reopen_boundary_rejects_unknown_null_overflow_without_writes() {
    let (store, workspace, _project, repository, _actor) = completed_fixture(1).await;
    let before = store
        .role_projection_bytes()
        .await
        .expect("role projection before");
    let generation = document_generations(&store, &workspace).await["P02/I01/S01/C01/T01"];
    let invalid = [
        serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "expected_generation": generation,
            "reason": "unknown field",
            "extra": true
        }),
        serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "expected_generation": null,
            "reason": "null guard"
        }),
        serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "expected_generation": 9_223_372_036_854_775_808_u64,
            "reason": "overflowing guard"
        }),
    ];
    let responses = raw_reopen(
        service(store.clone()),
        &repository.path().canonicalize().unwrap(),
        &invalid,
    )
    .await;
    for response in responses {
        assert_eq!(response["result"]["resultType"], "complete", "{response}");
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_eq!(
            response["result"]["structuredContent"]["code"], "invalid_input",
            "{response}"
        );
        assert_eq!(
            response["result"]["content"],
            serde_json::json!([]),
            "{response}"
        );
    }
    assert_eq!(
        store
            .role_projection_bytes()
            .await
            .expect("role projection after"),
        before,
        "invalid raw requests must not mutate coordination state"
    );
}

pub(crate) async fn verify_changed_occupied_reopen_retry_is_coordination_rejected_without_writes() {
    let (store, workspace, _project, repository, actor) = completed_fixture(1).await;
    let path = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[path];
    let original = request(path, generation);
    store
        .direct_reopen(&actor, &workspace, original.clone())
        .await
        .expect("occupy direct reopen retry key");
    let committed = durable_state(&store, &workspace).await;
    let changed = CoordinatorReopenRequest {
        reason: "changed occupied retry".to_owned(),
        ..original
    };

    let direct_error = store
        .direct_reopen(&actor, &workspace, changed.clone())
        .await
        .expect_err("changed direct retry must reject");
    assert_eq!(
        durable_state(&store, &workspace).await,
        committed,
        "changed direct retry must not mutate the durable census"
    );

    let responses = raw_reopen(
        service(store.clone()),
        &repository.path().canonicalize().unwrap(),
        &[serde_json::to_value(changed).expect("changed raw request")],
    )
    .await;
    assert_eq!(
        durable_state(&store, &workspace).await,
        committed,
        "changed raw retry must not mutate the durable census"
    );
    assert_eq!(responses[0]["result"]["resultType"], "complete");
    assert_eq!(responses[0]["result"]["isError"], true);
    assert_eq!(
        responses[0]["result"]["structuredContent"]["code"],
        "coordination_rejected"
    );
    assert_eq!(
        responses[0]["result"]["structuredContent"]["message"],
        direct_error.to_string(),
        "direct and raw boundaries must preserve the same changed-retry reason"
    );
    assert_eq!(
        responses[0]["result"]["structuredContent"]["retryable"],
        false
    );
    assert_eq!(responses[0]["result"]["structuredContent"]["path"], path);
    assert_eq!(responses[0]["result"]["content"], serde_json::json!([]));
}
