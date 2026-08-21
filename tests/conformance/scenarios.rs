use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::contract::{
    EXPECTED_PROTOCOL_VERSION, validate_compact_help, validate_complete_result,
    validate_issue_shapes, validate_resource_read, validate_server_discovery,
};
use super::error::HarnessError;
use super::metrics::ScenarioMetrics;
use super::{
    Action, EXPECTED_RESOURCE_URI, EXPECTED_TOOLS, FailureClass, LifecycleScenario, McpProcess,
    ScenarioFixture, parse_protocol_line, revision_paths, validate_discovery,
};
use super::{
    scenario_runner::run_checked_in_scenario_by_id,
    scenario_tiers::{
        ImperativeScenario, RunnerTier, ScenarioAuthority, ScenarioRegistry, exact_filter,
    },
};
use serde_json::{Value, json};

const FAST_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=legacy-fast-production-boundary \
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture";
const STATELESS_PROTOCOL_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=stateless-protocol-transport cargo test --offline --locked \
--test mcp_conformance fast -- --exact --nocapture";
const OBSERVABILITY_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-observability \
cargo test --offline --locked --test mcp_conformance comprehensive \
-- --ignored --exact --nocapture";
const TOPOLOGY_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-topology \
cargo test --offline --locked --test mcp_conformance comprehensive \
-- --ignored --exact --nocapture";
const REPLANNING_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=legacy-comprehensive-replanning \
cargo test --offline --locked --test mcp_conformance comprehensive \
-- --ignored --exact --nocapture";
const DEPENDENCY_TOPOLOGY_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=replanning-dependency-topology \
cargo test --offline --locked --test mcp_conformance comprehensive \
-- --ignored --exact --nocapture";
const STRESS_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=legacy-stress-seventeen-processes \
cargo test --offline --locked --test mcp_conformance stress -- --ignored --exact --nocapture";

const CONCISE_DOCUMENT_EVIDENCE_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=concise-document-evidence-transport cargo test --offline \
--locked --test mcp_conformance fast -- --exact --nocapture";
const ATOMIC_ISSUE_LOG_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=atomic-issue-log-transport cargo test --offline --locked \
--test mcp_conformance fast -- --exact --nocapture";
const FINAL_STANDALONE_COMMAND: &str = "SURGEIST_CONFORMANCE_SCENARIO=final-standalone-contract cargo test --offline --locked \
--test mcp_conformance fast -- --exact --nocapture";

const IMPERATIVE_OVERLAYS: [ImperativeScenario; 15] = [
    ImperativeScenario {
        id: super::generated_lifecycle_runner::GENERATED_SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-fast-production-boundary",
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: "stateless-protocol-transport",
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: "concise-document-evidence-transport",
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: "atomic-issue-log-transport",
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: super::structured_planning_review_transport::SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: super::selectable_multilevel_review_transport::SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: super::reviewed_sequence_transport::SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: super::direct_reopen_transport::SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: "final-standalone-contract",
        minimum_tier: super::scenario_model::Tier::Fast,
    },
    ImperativeScenario {
        id: "legacy-comprehensive-observability",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-comprehensive-topology",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-comprehensive-replanning",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "replanning-dependency-topology",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-stress-seventeen-processes",
        minimum_tier: super::scenario_model::Tier::Stress,
    },
];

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

pub(crate) fn run_fast() {
    run_named_tier(RunnerTier::Fast);
}

/// Compiler-resolved authority for executing registered checked-in scenarios.
///
/// The field and constructor are private to this module, so sibling harness
/// modules may accept and forward the capability but cannot mint it.
pub(super) struct ValidatedDispatch {
    _private: (),
}

impl ValidatedDispatch {
    fn after_registry_validation() -> Self {
        Self { _private: () }
    }
}

fn run_named_tier(runner: RunnerTier) {
    let registry = ScenarioRegistry::checked_in(&IMPERATIVE_OVERLAYS)
        .unwrap_or_else(|error| panic!("scenario registry validation failed: {error}"));
    let authority = ValidatedDispatch::after_registry_validation();
    let selected = match std::env::var("SURGEIST_CONFORMANCE_SCENARIO") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => panic!(
            "SURGEIST_CONFORMANCE_SCENARIO is not valid Unicode for runner {}: {error}",
            runner.as_str()
        ),
    };
    let membership = registry
        .select(runner, selected.as_deref())
        .unwrap_or_else(|error| panic!("{error}"));
    for entry in membership {
        let filter = exact_filter(runner, &entry.id);
        eprintln!(
            "SURGEIST_CONFORMANCE_FILTER runner={} scenario={} command={filter}",
            runner.as_str(),
            entry.id
        );
        match entry.authority {
            ScenarioAuthority::Declarative => {
                run_checked_in_scenario_by_id(&authority, &entry.id)
                    .unwrap_or_else(|error| panic!("{error}\nrerun: {filter}"));
            }
            ScenarioAuthority::ImperativeOverlay => {
                run_imperative_overlay(&authority, &entry.id);
            }
        }
    }
}

fn run_imperative_overlay(_authority: &ValidatedDispatch, id: &str) {
    match id {
        super::generated_lifecycle_runner::GENERATED_SCENARIO_ID => {
            let report = super::generated_lifecycle_runner::run_from_environment()
                .unwrap_or_else(|error| panic!("{error}"));
            eprintln!(
                "GENERATED_LIFECYCLE_COMPLETE seed={} executed_cases={}",
                super::generated_lifecycle_runner::GENERATED_SEED,
                report.executed_cases()
            );
        }
        "legacy-fast-production-boundary" => {
            run_legacy_fast_production_boundary();
            protocol_parser_rejects_non_json_and_non_rpc_stdout();
        }
        "stateless-protocol-transport" => run_stateless_protocol_transport(),
        "concise-document-evidence-transport" => run_concise_document_evidence_transport(),
        "atomic-issue-log-transport" => run_atomic_issue_log_transport(),
        super::structured_planning_review_transport::SCENARIO_ID => {
            super::structured_planning_review_transport::run()
                .unwrap_or_else(|error| panic!("{error}"));
        }
        super::selectable_multilevel_review_transport::SCENARIO_ID => {
            super::selectable_multilevel_review_transport::run()
                .unwrap_or_else(|error| panic!("{error}"));
        }
        super::reviewed_sequence_transport::SCENARIO_ID => {
            super::reviewed_sequence_transport::run().unwrap_or_else(|error| panic!("{error}"));
        }
        super::direct_reopen_transport::SCENARIO_ID => {
            super::direct_reopen_transport::run().unwrap_or_else(|error| panic!("{error}"));
        }
        "final-standalone-contract" => run_final_standalone_contract(),
        "legacy-comprehensive-observability" => {
            run_v8_observability_replacement();
        }
        "legacy-comprehensive-topology" => run_comprehensive_repository_topology_is_isolated(),
        "legacy-comprehensive-replanning" => {
            super::structured_planning_review_transport::run()
                .unwrap_or_else(|error| panic!("{error}\nrerun: {REPLANNING_COMMAND}"));
        }
        "replanning-dependency-topology" => run_v8_dependency_topology_replacement(),
        "legacy-stress-seventeen-processes" => run_stress_imperative_overlay(),
        _ => panic!("unregistered imperative conformance overlay {id:?}"),
    }
}

fn raw_request(client: &super::client::McpClient, request: Value) -> Value {
    client
        .send_raw_for_response(&request.to_string())
        .unwrap_or_else(|error| {
            panic!("raw stateless MCP request failed: {error}\nrerun: {STATELESS_PROTOCOL_COMMAND}")
        })
}

fn raw_meta(client_info: Option<Value>) -> Value {
    let mut meta = serde_json::Map::from_iter([
        (
            "io.modelcontextprotocol/protocolVersion".into(),
            json!(EXPECTED_PROTOCOL_VERSION),
        ),
        (
            "io.modelcontextprotocol/clientCapabilities".into(),
            json!({}),
        ),
    ]);
    if let Some(client_info) = client_info {
        meta.insert("io.modelcontextprotocol/clientInfo".into(), client_info);
    }
    Value::Object(meta)
}

fn assert_raw_error(response: &Value, id: u64, code: i64) {
    assert_eq!(response["jsonrpc"], "2.0", "{response}");
    assert_eq!(response["id"], id, "{response}");
    assert_eq!(response["error"]["code"], code, "{response}");
}

fn raw_notification(client: &super::client::McpClient, notification: Value) {
    client
        .send_raw_notification(&notification)
        .unwrap_or_else(|error| {
            panic!(
                "raw stateless MCP notification failed: {error}\nrerun: {STATELESS_PROTOCOL_COMMAND}"
            )
        });
}

fn run_stateless_protocol_transport() {
    let metrics = ScenarioMetrics::new();
    let fixture = ScenarioFixture::new("stateless-protocol", metrics.clone())
        .expect("stateless protocol fixture");
    let process = McpProcess::spawn(&fixture).expect("stateless protocol MCP process");
    let client = process.client();

    let discovery_with_client = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "server/discover",
            "params": {"_meta": raw_meta(Some(json!({
                "name": "raw-conformance-client",
                "version": "1.0.0",
                "title": "Raw conformance client",
                "description": "Exercises stateless request metadata",
                "websiteUrl": "https://surgeist.invalid/client",
                "icons": [{"src": "data:image/png;base64,AA==", "mimeType": "image/png"}],
                "io.modelcontextprotocol/clientLabel": {"value": "raw"}
            })))}
        }),
    );
    validate_server_discovery(&discovery_with_client["result"])
        .expect("exact server/discover result");
    assert!(
        discovery_with_client["result"]["capabilities"]
            .get("prompts")
            .is_none(),
        "discovery advertised prompts: {discovery_with_client}"
    );

    let discovery_without_client = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "server/discover",
            "params": {"_meta": raw_meta(None)}
        }),
    );
    assert_eq!(
        discovery_with_client["result"], discovery_without_client["result"],
        "optional client info changed discovery"
    );

    let closed_discovery = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "server/discover",
            "params": {"_meta": raw_meta(None), "unexpected": true}
        }),
    );
    assert_raw_error(&closed_discovery, 3, -32602);

    for (id, method, params) in [
        (
            4,
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "legacy", "version": "1.0.0"}
            }),
        ),
        (5, "ping", json!({"_meta": raw_meta(None)})),
        (6, "prompts/list", json!({"_meta": raw_meta(None)})),
    ] {
        let response = raw_request(
            &client,
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        );
        assert_raw_error(&response, id, -32601);
    }

    let malformed_shape = raw_request(
        &client,
        json!({
            "jsonrpc": "1.0",
            "id": 7,
            "method": "missing/method",
            "params": {"_meta": []}
        }),
    );
    assert_raw_error(&malformed_shape, 7, -32600);
    let unavailable_method = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "missing/method",
            "params": {"_meta": []}
        }),
    );
    assert_raw_error(&unavailable_method, 8, -32601);
    let malformed_meta = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/list",
            "params": {"_meta": []}
        }),
    );
    assert_raw_error(&malformed_meta, 9, -32602);
    let unsupported_version = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/list",
            "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                "io.modelcontextprotocol/clientCapabilities": {}
            }}
        }),
    );
    assert_raw_error(&unsupported_version, 10, -32022);
    assert_eq!(
        unsupported_version["error"]["data"],
        json!({"requested": "2025-11-25", "supported": [EXPECTED_PROTOCOL_VERSION]})
    );

    let tools = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/list",
            "params": {"_meta": raw_meta(None)}
        }),
    );
    let resources = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "resources/list",
            "params": {"_meta": raw_meta(None)}
        }),
    );
    validate_discovery(&tools["result"], &resources["result"])
        .expect("raw descriptor and resource discovery");
    let resource = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "resources/read",
            "params": {"uri": EXPECTED_RESOURCE_URI, "_meta": raw_meta(None)}
        }),
    );
    validate_resource_read(&resource["result"]).expect("raw fixed resource result");

    let help = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "name": "tool_help",
                "arguments": {"tool": "coordinator_start"},
                "_meta": raw_meta(None)
            }
        }),
    );
    validate_complete_result(&help["result"], "raw tool_help").expect("raw help resultType");
    let help_text = help["result"]
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .expect("raw semantic help text");
    validate_compact_help("coordinator_start", help_text).expect("raw semantic help");
    assert!(help["result"].get("structuredContent").is_none());

    let missing_workspace = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "tools/call",
            "params": {
                "name": "coordinator_status",
                "arguments": {"concern": "workspace"},
                "_meta": raw_meta(None)
            }
        }),
    );
    validate_complete_result(&missing_workspace["result"], "workspace failure")
        .expect("workspace failure resultType");
    assert_eq!(
        missing_workspace["result"]["structuredContent"]["code"],
        "workspace_unavailable"
    );

    let mut workspace_meta = raw_meta(None);
    workspace_meta
        .as_object_mut()
        .expect("raw request metadata object")
        .extend(
            fixture
                .caller_metadata()
                .as_object()
                .expect("fixture metadata object")
                .clone(),
        );
    let admitted_workspace = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "tools/call",
            "params": {
                "name": "coordinator_status",
                "arguments": {"concern": "workspace"},
                "_meta": workspace_meta
            }
        }),
    );
    validate_complete_result(&admitted_workspace["result"], "admitted workspace status")
        .expect("admitted status resultType");
    assert_eq!(admitted_workspace["result"]["isError"], false);
    assert!(
        admitted_workspace["result"]
            .get("structuredContent")
            .is_none()
    );
    assert!(
        admitted_workspace["result"]
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.starts_with("workspace "))
    );

    raw_notification(
        &client,
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {
                "requestId": 16,
                "reason": "request authority is invalid notification metadata",
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": EXPECTED_PROTOCOL_VERSION,
                    "io.modelcontextprotocol/clientCapabilities": {},
                    "io.modelcontextprotocol/clientInfo": {
                        "name": "invalid-cancellation-client",
                        "version": "1.0.0"
                    },
                    "x-codex-turn-metadata": {"workspaces": {}}
                }
            }
        }),
    );
    let after_rejected_cancellation = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 17,
            "method": "tools/list",
            "params": {"_meta": raw_meta(None)}
        }),
    );
    validate_complete_result(
        &after_rejected_cancellation["result"],
        "request-authority cancellation rejection",
    )
    .expect("request-authority cancellation rejection keeps raw stdio usable");

    raw_notification(
        &client,
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {
                "requestId": 17,
                "reason": "valid context-free cancellation notification",
                "_meta": {"io.example/trace": "raw-stdio-cancellation"}
            }
        }),
    );
    let after_valid_cancellation = raw_request(
        &client,
        json!({
            "jsonrpc": "2.0",
            "id": 18,
            "method": "tools/list",
            "params": {"_meta": raw_meta(None)}
        }),
    );
    assert_eq!(
        after_rejected_cancellation["result"], after_valid_cancellation["result"],
        "valid context-free cancellation changed stateless descriptor discovery"
    );

    process.close().expect("stateless protocol process close");
    let root = fixture
        .cleanup()
        .expect("stateless protocol fixture cleanup");
    assert!(!root.exists(), "stateless protocol fixture remained");
    assert_eq!(metrics.snapshot().process_live, 0);
}

fn run_concise_document_evidence_transport() {
    let mut scenario = LifecycleScenario::new(
        "concise-document-evidence-transport",
        CONCISE_DOCUMENT_EVIDENCE_COMMAND,
    )
    .expect("concise document/evidence scenario");
    scenario
        .start("P01", "Concise transport")
        .expect("author checkout");
    let first_body = format!(
        "needle \"quoted\" é\n@@ P99/V99 0..4/4 \"apparent\"\ntrailing\\path\n{}",
        "é😀".repeat(220_000)
    );
    scenario
        .call(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 0,
                "document_operations": [
                    {
                        "operation": "insert",
                        "parent_section_id": null,
                        "ordinal": 1,
                        "heading": "Needle \"primary\" é",
                        "body": &first_body,
                        "section_kind": "objective"
                    },
                    {
                        "operation": "insert",
                        "parent_section_id": null,
                        "ordinal": 2,
                        "heading": "Needle secondary",
                        "body": "second needle body",
                        "section_kind": "acceptance"
                    }
                ],
                "dependency_operations": []
            }),
        )
        .expect("line-safe document fixture");
    scenario
        .publish_revision("P01", 1)
        .expect("immutable document fixture");

    let search_request = json!({
        "basis": {"kind": "drafts", "scope": "P01"},
        "scope": "P01",
        "query": {"kind": "literal", "value": "needle"},
        "fields": ["heading", "body"],
        "section_kinds": null,
        "archived": "exclude",
        "limit": 1
    });
    let first_search = scenario
        .call("document_search", search_request)
        .expect("first concise search page");
    assert_single_text_result(&scenario, &first_search, "document_search");
    let first_search_text =
        response_text(&scenario, &first_search, "document_search").expect("search text");
    scenario_assert!(scenario, first_search_text.is_ascii());
    scenario_assert!(scenario, first_search_text.contains("\\u00E9"));
    scenario_assert!(
        scenario,
        first_search_text.contains("--next document_search ")
    );
    let search_next = continuation_request(first_search_text, "document_search")
        .expect("copyable search continuation");
    let second_search = scenario
        .call("document_search", search_next)
        .expect("copied search continuation");
    assert_single_text_result(&scenario, &second_search, "document_search continuation");

    let first_row = first_search_text.lines().next().expect("first search row");
    let mut columns = first_row.splitn(3, ' ');
    let source_token = columns.next().expect("search source");
    let locator = columns.next().expect("search locator");
    let draft_source = draft_source_from_token(source_token).expect("copyable draft source");
    let read_request = json!({
        "selection": {
            "kind": "sections",
            "items": [{"source": draft_source, "locator": locator}]
        },
        "limit": 1
    });
    let draft_read = scenario
        .call("document_read", read_request.clone())
        .expect("copied draft selector");
    assert_single_text_result(&scenario, &draft_read, "document_read");
    let mut response = draft_read;
    let mut reconstructed = String::new();
    let mut expected_start = 0_usize;
    let mut chunk_count = 0_usize;
    loop {
        let text = response_text(&scenario, &response, "document_read chunk").expect("draft text");
        let chunk = counted_body_chunk(text).expect("counted draft chunk");
        scenario_assert_eq!(scenario, chunk.start, expected_start);
        scenario_assert_eq!(scenario, chunk.total, first_body.len());
        scenario_assert!(scenario, chunk.end > chunk.start);
        scenario_assert!(scenario, first_body.is_char_boundary(chunk.start));
        scenario_assert!(scenario, first_body.is_char_boundary(chunk.end));
        reconstructed.push_str(chunk.body);
        chunk_count += 1;
        expected_start = chunk.end;
        let Some(next) = chunk.continuation else {
            break;
        };
        scenario_assert!(scenario, expected_start < first_body.len());
        response = scenario
            .call("document_read", next)
            .expect("copied exact document body continuation");
        assert_single_text_result(&scenario, &response, "document_read continuation");
    }
    scenario_assert!(scenario, chunk_count > 1);
    scenario_assert_eq!(scenario, expected_start, first_body.len());
    scenario_assert_eq!(scenario, reconstructed, first_body);

    let revision_request = json!({
        "selection": {
            "kind": "sections",
            "items": [{
                "source": {"kind": "revision", "revision_path": "P01/V01"},
                "locator": locator
            }]
        },
        "limit": 1
    });
    let immutable_before = scenario
        .call("document_read", revision_request.clone())
        .expect("immutable selector before mutation");
    scenario
        .call(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 1,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 3,
                    "heading": "Changed basis",
                    "body": "basis mutation",
                    "section_kind": "constraint"
                }],
                "dependency_operations": []
            }),
        )
        .expect("mutate draft basis");
    let stale = scenario
        .call_rejected("document_read", read_request)
        .expect("mutable draft source stales");
    require_tool_failure(&scenario, &stale, "stale_generation", true)
        .expect("closed stale failure");
    let immutable_after = scenario
        .call("document_read", revision_request)
        .expect("immutable selector after mutation");
    scenario_assert_eq!(scenario, immutable_after, immutable_before);

    let empty = scenario
        .call(
            "document_search",
            json!({
                "basis": {"kind": "drafts", "scope": "P01"},
                "scope": "P01",
                "query": {"kind": "literal", "value": "absent-literal"},
                "fields": ["title", "heading", "body"],
                "section_kinds": null,
                "archived": "exclude",
                "limit": 32
            }),
        )
        .expect("empty search is useful success");
    scenario_assert_eq!(
        scenario,
        response_text(&scenario, &empty, "empty document_search").expect("empty text"),
        ""
    );

    for (label, arguments, code) in [
        (
            "duplicate selector",
            json!({
                "selection": {
                    "kind": "sections",
                    "items": [
                        {"source": {"kind": "revision", "revision_path": "P01/V01"}, "locator": locator},
                        {"source": {"kind": "revision", "revision_path": "P01/V01"}, "locator": locator}
                    ]
                },
                "limit": 2
            }),
            "invalid_input",
        ),
        (
            "missing locator",
            json!({
                "selection": {
                    "kind": "sections",
                    "items": [{
                        "source": {"kind": "revision", "revision_path": "P01/V01"},
                        "locator": "9999"
                    }]
                },
                "limit": 1
            }),
            "not_found",
        ),
    ] {
        let error = scenario
            .call_rejected("document_read", arguments)
            .unwrap_or_else(|error| panic!("{label}: {error}"));
        require_closed_tool_failure(&scenario, &error, code, false, &[])
            .unwrap_or_else(|error| panic!("{label}: {error}"));
    }

    let oversized_heading = "H".repeat(1_048_576);
    scenario
        .call(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 2,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 4,
                    "heading": &oversized_heading,
                    "body": "response-too-large-marker",
                    "section_kind": "evidence"
                }],
                "dependency_operations": []
            }),
        )
        .expect("bounded response limit fixture");
    for index in 0_u32..7 {
        let broad_body = format!("query-too-broad-marker-{index} {}", "x".repeat(1_100_000));
        scenario
            .call(
                "coordinator_edit",
                json!({
                    "path": "P01",
                    "expected_generation": 3 + u64::from(index),
                    "document_operations": [{
                        "operation": "insert",
                        "parent_section_id": null,
                        "ordinal": 5 + index,
                        "heading": format!("Broad search fixture {index}"),
                        "body": broad_body,
                        "section_kind": "evidence"
                    }],
                    "dependency_operations": []
                }),
            )
            .unwrap_or_else(|error| panic!("bounded broad-search fixture {index}: {error}"));
    }
    scenario
        .publish_revision("P01", 10)
        .expect("runtime limit fixture revision");

    let broad = scenario
        .call_rejected(
            "document_search",
            json!({
                "basis": {"kind": "drafts", "scope": "P01"},
                "scope": "P01",
                "query": {"kind": "literal", "value": "query-too-broad-marker"},
                "fields": ["body"],
                "section_kinds": null,
                "archived": "exclude",
                "limit": 1
            }),
        )
        .expect("store search bound rejects broad query");
    require_closed_tool_failure(
        &scenario,
        &broad,
        "query_too_broad",
        false,
        &["query-too-broad-marker"],
    )
    .expect("closed query-too-broad failure");

    let too_large = scenario
        .call_rejected(
            "document_read",
            json!({
                "selection": {
                    "kind": "sections",
                    "items": [{
                        "source": {"kind": "revision", "revision_path": "P01/V02"},
                        "locator": "04"
                    }]
                },
                "limit": 1
            }),
        )
        .expect("runtime response bound rejects unframeable heading");
    require_closed_tool_failure(
        &scenario,
        &too_large,
        "response_too_large",
        false,
        &["response-too-large-marker"],
    )
    .expect("closed response-too-large failure");

    let validation = scenario
        .call(
            "commit_validate",
            json!({"message": "test(conformance): prove concise transport"}),
        )
        .expect("concise validation");
    assert_single_text_result(&scenario, &validation, "commit_validate");
    scenario_assert_eq!(
        scenario,
        response_text(&scenario, &validation, "commit_validate").expect("validation text"),
        "valid\n"
    );
    let git = scenario
        .call(
            "git_evidence",
            json!({"path": "P01", "aggregation": "direct"}),
        )
        .expect("selected direct Git evidence");
    assert_single_text_result(&scenario, &git, "git_evidence");
    let help = scenario
        .call("tool_help", json!({"tool": "document_read"}))
        .expect("semantic help");
    assert_single_text_result(&scenario, &help, "tool_help");
    let help_text = response_text(&scenario, &help, "tool_help").expect("help text");
    scenario_assert!(scenario, help_text.contains("\nPurpose\n"));
    scenario_assert!(scenario, !help_text.contains("inputSchema"));
    scenario_assert!(scenario, !help_text.contains("next action"));

    let cleanup = scenario
        .finish_with_cleanup_report()
        .expect("concise transport cleanup");
    assert_eq!(cleanup.spawned_processes, 0);
    assert_eq!(cleanup.database_residue, 0);
}

fn assert_single_text_result(scenario: &LifecycleScenario, result: &Value, label: &str) {
    scenario_assert!(scenario, result.get("structuredContent").is_none());
    scenario_assert_eq!(
        scenario,
        result
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    scenario_assert_eq!(
        scenario,
        result.pointer("/content/0/type"),
        Some(&json!("text"))
    );
    scenario_assert_eq!(scenario, result.get("isError"), Some(&json!(false)));
    let _ = label;
}

fn response_text<'a>(
    scenario: &LifecycleScenario,
    result: &'a Value,
    label: &str,
) -> Result<&'a str, String> {
    result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("{label} omitted concise text: {result}")))
}

fn continuation_request(text: &str, tool: &str) -> Result<Value, String> {
    let prefix = format!("--next {tool} ");
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .ok_or_else(|| format!("missing {tool} continuation"))?;
    serde_json::from_str(line).map_err(|error| format!("invalid {tool} continuation: {error}"))
}

fn generation_apply_basis(text: &str) -> Result<Value, String> {
    let mut drift = Vec::new();
    let mut basis = None;
    for line in text.lines() {
        if let Some(raw_basis) = line.strip_prefix("--basis ") {
            if basis.is_some() {
                return Err("generation preview repeated its exact basis".into());
            }
            let components = raw_basis.split_whitespace().collect::<Vec<_>>();
            if components.len() != 3 {
                return Err("generation preview basis must contain exactly three digests".into());
            }
            basis = Some((
                components[0].to_owned(),
                components[1].to_owned(),
                components[2].to_owned(),
            ));
            continue;
        }
        if basis.is_some() {
            return Err("generation preview emitted drift after its exact basis".into());
        }
        let (kind, path) = line
            .split_once(' ')
            .ok_or_else(|| "generation drift row omitted its path".to_owned())?;
        let kind = match kind {
            "A" => "added",
            "M" => "modified",
            "D" => "deleted",
            "?" => "unexpected",
            _ => return Err(format!("generation drift row has invalid kind {kind:?}")),
        };
        let path = serde_json::from_str::<String>(path)
            .map_err(|error| format!("generation drift path is invalid: {error}"))?;
        drift.push(json!({"kind": kind, "path": path}));
    }
    let (snapshot_digest, candidate_digest, drift_digest) =
        basis.ok_or_else(|| "generation preview omitted its exact basis".to_owned())?;
    Ok(json!({
        "snapshot_digest": snapshot_digest,
        "candidate_digest": candidate_digest,
        "drift_digest": drift_digest,
        "drift": drift
    }))
}

fn concise_git_commit_ids(text: &str) -> Vec<String> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let (token, _) = line.split_once(' ')?;
            (token.len() == 40
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
            .then_some(token.to_owned())
        })
        .collect()
}

fn draft_source_from_token(token: &str) -> Result<Value, String> {
    let draft = token
        .strip_prefix("draft:")
        .ok_or_else(|| format!("not a draft source token: {token}"))?;
    let (path, guard) = draft
        .rsplit_once("/G")
        .ok_or_else(|| format!("draft source omitted generation: {token}"))?;
    let (generation, basis_digest) = guard
        .split_once('@')
        .ok_or_else(|| format!("draft source omitted basis digest: {token}"))?;
    Ok(json!({
        "kind": "draft",
        "path": path,
        "generation": generation.parse::<u64>().map_err(|error| error.to_string())?,
        "basis_digest": basis_digest
    }))
}

fn unique_draft_body(
    scenario: &mut LifecycleScenario,
    path: &str,
    query: &str,
) -> Result<String, String> {
    let search = scenario.call(
        "document_search",
        json!({
            "basis": {"kind": "drafts", "scope": path},
            "scope": path,
            "query": {"kind": "literal", "value": query},
            "fields": ["body"],
            "section_kinds": ["objective"],
            "archived": "exclude",
            "limit": 2
        }),
    )?;
    assert_single_text_result(scenario, &search, "unique draft search");
    let search_text = response_text(scenario, &search, "unique draft search")?;
    let rows = search_text.lines().collect::<Vec<_>>();
    if rows.len() != 1 {
        return Err(scenario.decorate(format!(
            "draft search for {path} returned {} rows instead of one: {search_text:?}",
            rows.len()
        )));
    }
    let mut columns = rows[0].splitn(3, ' ');
    let source = draft_source_from_token(
        columns
            .next()
            .ok_or_else(|| scenario.decorate("draft search row omitted its source"))?,
    )?;
    let locator = columns
        .next()
        .ok_or_else(|| scenario.decorate("draft search row omitted its locator"))?;
    if columns.next().is_none() {
        return Err(scenario.decorate("draft search row omitted its preview"));
    }
    let read = scenario.call(
        "document_read",
        json!({
            "selection": {
                "kind": "sections",
                "items": [{"source": source, "locator": locator}]
            },
            "limit": 1
        }),
    )?;
    assert_single_text_result(scenario, &read, "unique draft read");
    counted_body(response_text(scenario, &read, "unique draft read")?)
        .map(str::to_owned)
        .map_err(|error| scenario.decorate(error))
}

struct CountedBodyChunk<'a> {
    start: usize,
    end: usize,
    total: usize,
    body: &'a str,
    continuation: Option<Value>,
}

fn counted_body_chunk(text: &str) -> Result<CountedBodyChunk<'_>, String> {
    let header_end = text
        .find('\n')
        .ok_or_else(|| "body frame omitted header LF".to_owned())?;
    let range = text[..header_end]
        .split_whitespace()
        .nth(3)
        .ok_or_else(|| "body frame omitted byte range".to_owned())?;
    let (range, total) = range
        .split_once('/')
        .ok_or_else(|| "body frame omitted total".to_owned())?;
    let (start, end) = range
        .split_once("..")
        .ok_or_else(|| "body frame omitted half-open range".to_owned())?;
    let start = start.parse::<usize>().map_err(|error| error.to_string())?;
    let end = end.parse::<usize>().map_err(|error| error.to_string())?;
    let total = total.parse::<usize>().map_err(|error| error.to_string())?;
    if start >= end || end > total {
        return Err(format!("invalid body frame range {start}..{end}/{total}"));
    }
    let body_start = header_end + 1;
    let body_end = body_start + (end - start);
    if text.as_bytes().get(body_end) != Some(&b'\n') {
        return Err("body frame length does not locate its exact framing LF".to_owned());
    }
    let suffix = &text[body_end + 1..];
    let continuation = if suffix.is_empty() {
        None
    } else {
        let continuation = suffix
            .strip_prefix("--next document_read ")
            .and_then(|line| line.strip_suffix('\n'))
            .ok_or_else(|| "body frame has invalid trailing content".to_owned())?;
        let continuation = serde_json::from_str::<Value>(continuation)
            .map_err(|error| format!("body frame continuation is invalid: {error}"))?;
        if !continuation.is_object() {
            return Err("body frame continuation is not an object".to_owned());
        }
        Some(continuation)
    };
    let body = text
        .get(body_start..body_end)
        .ok_or_else(|| "body frame split UTF-8".to_owned())?;
    Ok(CountedBodyChunk {
        start,
        end,
        total,
        body,
        continuation,
    })
}

fn counted_body(text: &str) -> Result<&str, String> {
    let chunk = counted_body_chunk(text)?;
    if chunk.start != 0 || chunk.end != chunk.total {
        return Err(format!(
            "expected one complete body frame, got {}..{}/{}",
            chunk.start, chunk.end, chunk.total
        ));
    }
    Ok(chunk.body)
}

fn run_legacy_fast_production_boundary() {
    run_fast_contract_baseline();
}

fn issue_create_row(index: usize) -> Value {
    let mut body = format!("Recognizable census body {index:03}");
    if index < 2 {
        body.push_str(" literal %_needle");
    }
    json!({
        "path": "P01",
        "title": format!("Census issue {index:03}"),
        "body": body,
        "priority": if index == 0 { "high" } else { "normal" },
        "labels": ["census", format!("row-{index:03}")],
        "attributes": {"index": index, "source": "conformance"},
        "references": []
    })
}

fn issue_failure(scenario: &LifecycleScenario, error: &HarnessError, expected_code: &str) -> Value {
    let failure = error
        .structured_tool_failure()
        .unwrap_or_else(|detail| panic!("{}", scenario.decorate(detail)));
    scenario_assert_eq!(scenario, failure["code"], expected_code);
    scenario_assert_eq!(
        scenario,
        failure["retryable"],
        expected_code == "stale_generation"
    );
    failure.clone()
}

fn search_continuation(text: &str) -> Value {
    let request = text
        .lines()
        .find_map(|line| line.strip_prefix("--next issue_search "))
        .expect("issue search page has one continuation");
    serde_json::from_str(request).expect("issue search continuation is copyable JSON")
}

fn run_atomic_issue_log_transport() {
    let mut scenario = LifecycleScenario::new("atomic-issue-log", ATOMIC_ISSUE_LOG_COMMAND)
        .expect("atomic issue-log scenario");
    scenario
        .create_project("P01", "Atomic Issue Log")
        .expect("issue attachment project");
    scenario
        .call("coordinator_start", json!({"path": "P01"}))
        .expect("start issue attachment project");
    let lifecycle_before = scenario
        .status("P01")
        .expect("lifecycle before issue traffic");
    let follower = scenario.spawn_peer().expect("follower MCP process");

    let request_oversized = json!({
        "expected_issue_cursor": 0,
        "rows": (0..512).map(|index| json!({
            "path": "P01",
            "title": format!("Request overflow {index:03}"),
            "body": "x".repeat(3_000),
            "priority": "normal",
            "labels": [],
            "attributes": {},
            "references": []
        })).collect::<Vec<_>>()
    });
    let request_error = scenario
        .call_rejected("issue_create", request_oversized)
        .expect("request byte limit");
    issue_failure(&scenario, &request_error, "request_too_large");

    let large_labels = (0..13)
        .map(|index| format!("l{index:02}{}", "x".repeat(61)))
        .collect::<Vec<_>>();
    let response_oversized = json!({
        "expected_issue_cursor": 0,
        "rows": (0..512).map(|index| json!({
            "path": "P01",
            "title": format!("{index:03}{}", "t".repeat(509)),
            "body": "b".repeat(512),
            "priority": "normal",
            "labels": large_labels,
            "attributes": {},
            "references": []
        })).collect::<Vec<_>>()
    });
    let response_error = scenario
        .call_rejected("issue_create", response_oversized)
        .expect("response byte limit");
    issue_failure(&scenario, &response_error, "response_too_large");

    let census_request = json!({
        "expected_issue_cursor": 0,
        "rows": (0..388).map(issue_create_row).collect::<Vec<_>>()
    });
    let census = scenario
        .call("issue_create", census_request.clone())
        .expect("388-row atomic create");
    assert_strict_success_marker(&scenario, &census);
    scenario_assert!(
        scenario,
        census
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
    );
    scenario_assert_eq!(
        scenario,
        census.pointer("/structuredContent/operation"),
        Some(&json!("created"))
    );
    scenario_assert_eq!(
        scenario,
        census.pointer("/structuredContent/issue_cursor"),
        Some(&json!(1))
    );
    let items = census
        .pointer("/structuredContent/items")
        .and_then(Value::as_array)
        .expect("census receipt items");
    scenario_assert_eq!(scenario, items.len(), 388);
    for (index, item) in items.iter().enumerate() {
        scenario_assert_eq!(scenario, item["input_index"], index);
        scenario_assert_eq!(scenario, item["title"], format!("Census issue {index:03}"));
        scenario_assert_eq!(scenario, item["path"], "P01");
        scenario_assert_eq!(scenario, item["revision"], 1);
        scenario_assert_eq!(scenario, item["expected_revision"], 1);
    }
    let first_id = items[0]["issue_id"]
        .as_str()
        .expect("first census issue id")
        .to_owned();
    let second_id = items[1]["issue_id"]
        .as_str()
        .expect("second census issue id")
        .to_owned();

    let before_rollback = scenario
        .call("issue_read", json!({"issue_id": first_id, "limit": 8}))
        .expect("read before rollback");
    let second_before_rollback = scenario
        .call("issue_read", json!({"issue_id": second_id, "limit": 8}))
        .expect("read second issue before rollback");
    let rejected_update = scenario
        .call_rejected(
            "issue_update",
            json!({
                "expected_issue_cursor": 1,
                "rows": [
                    {
                        "issue_id": first_id,
                        "expected_revision": 1,
                        "actions": [
                            {"action": "edit", "title": "Must roll back"},
                            {"action": "comment", "body": "Must also roll back"}
                        ]
                    },
                    {
                        "issue_id": second_id,
                        "expected_revision": 1,
                        "actions": [
                            {"action": "comment", "body": "Provisional second row"},
                            {"action": "transition", "state": "open", "reason": "Illegal self transition"}
                        ]
                    }
                ]
            }),
        )
        .expect("multi-action rollback");
    scenario_assert_eq!(scenario, rejected_update.class, FailureClass::McpTool);
    let after_rollback = scenario
        .call("issue_read", json!({"issue_id": first_id, "limit": 8}))
        .expect("read after rollback");
    scenario_assert_eq!(scenario, after_rollback, before_rollback);
    let second_after_rollback = scenario
        .call("issue_read", json!({"issue_id": second_id, "limit": 8}))
        .expect("read second issue after rollback");
    scenario_assert_eq!(scenario, second_after_rollback, second_before_rollback);

    let updated = scenario
        .peer_call(
            &follower,
            "issue_update",
            json!({
                "expected_issue_cursor": 1,
                "rows": [{
                    "issue_id": first_id,
                    "expected_revision": 1,
                    "actions": [
                        {"action": "edit", "title": "Atomic transport issue", "priority": "critical"},
                        {"action": "comment", "body": "Follower-routed immutable activity"}
                    ]
                }]
            }),
        )
        .expect("follower-routed atomic update");
    assert_strict_success_marker(&scenario, &updated);
    scenario_assert_eq!(
        scenario,
        updated.pointer("/structuredContent/issue_cursor"),
        Some(&json!(2))
    );
    scenario_assert_eq!(
        scenario,
        updated.pointer("/structuredContent/items/0/revision"),
        Some(&json!(3))
    );
    follower.close().expect("follower exits after stdin close");

    let search = scenario
        .call(
            "issue_search",
            json!({
                "scope": "P01",
                "include_descendants": false,
                "query": "%_needle",
                "sort": "relevance",
                "limit": 1
            }),
        )
        .expect("literal issue search");
    scenario_assert!(scenario, search.get("structuredContent").is_none());
    let search_text = search
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .expect("one concise issue search result");
    scenario_assert_eq!(
        scenario,
        search
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    scenario_assert!(scenario, search_text.contains("--cursor 2\n"));
    let search_next = search_continuation(search_text);
    let second_search = scenario
        .call("issue_search", search_next.clone())
        .expect("copyable issue search continuation");
    scenario_assert!(
        scenario,
        second_search
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains(&second_id))
    );

    let read = scenario
        .call("issue_read", json!({"issue_id": first_id, "limit": 1}))
        .expect("expanded issue read");
    assert_strict_success_marker(&scenario, &read);
    scenario_assert!(
        scenario,
        read.get("content")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
    );
    scenario_assert_eq!(
        scenario,
        read.pointer("/structuredContent/issue/title"),
        Some(&json!("Atomic transport issue"))
    );
    scenario_assert_eq!(
        scenario,
        read.pointer("/structuredContent/mutation_guard"),
        Some(&json!({"expected_issue_cursor": 2, "expected_revision": 3}))
    );
    scenario_assert_eq!(
        scenario,
        read.pointer("/structuredContent/activity/0/revision"),
        Some(&json!(1))
    );
    let read_next = read
        .pointer("/structuredContent/next")
        .cloned()
        .expect("expanded activity continuation");
    let activity = scenario
        .call("issue_read", read_next.clone())
        .expect("expanded activity continuation");
    scenario_assert_eq!(
        scenario,
        activity.pointer("/structuredContent/activity/0/revision"),
        Some(&json!(2))
    );
    scenario_assert_eq!(
        scenario,
        activity.pointer("/structuredContent/activity/0/event/action"),
        Some(&json!("edited"))
    );

    let stale_update = scenario
        .call_error(
            "issue_update",
            json!({
                "expected_issue_cursor": 1,
                "rows": [{
                    "issue_id": second_id,
                    "expected_revision": 1,
                    "actions": [{"action": "comment", "body": "stale guard"}]
                }]
            }),
        )
        .expect("stale mutation guard");
    let failure = issue_failure(&scenario, &stale_update, "stale_generation");
    scenario_assert_eq!(
        scenario,
        failure["mutation_guard"],
        json!({"expected_issue_cursor": 2})
    );

    scenario
        .call(
            "issue_update",
            json!({
                "expected_issue_cursor": 2,
                "rows": [{
                    "issue_id": second_id,
                    "expected_revision": 1,
                    "actions": [{"action": "comment", "body": "advance issue cursor"}]
                }]
            }),
        )
        .expect("advance issue cursor");
    let stale_search = scenario
        .call_error("issue_search", search_next)
        .expect("stale search continuation");
    issue_failure(&scenario, &stale_search, "stale_generation");
    let stale_read = scenario
        .call_error("issue_read", read_next)
        .expect("stale read continuation");
    issue_failure(&scenario, &stale_read, "stale_generation");

    let retry = scenario
        .call("issue_create", census_request)
        .expect("receipt-first exact retry after progress");
    scenario_assert_eq!(scenario, retry, census);

    let foreign = scenario
        .add_repository("isolated-issue-workspace")
        .expect("foreign repository");
    scenario
        .create_project_from(&foreign, "P01", "Foreign Issue Workspace")
        .expect("foreign attachment project");
    let foreign_create = scenario
        .call_from(
            &foreign,
            "issue_create",
            json!({"expected_issue_cursor": 0, "rows": [issue_create_row(999)]}),
        )
        .expect("workspace-isolated issue create");
    scenario_assert_eq!(
        scenario,
        foreign_create.pointer("/structuredContent/issue_cursor"),
        Some(&json!(1))
    );
    let foreign_id = foreign_create
        .pointer("/structuredContent/items/0/issue_id")
        .and_then(Value::as_str)
        .expect("foreign issue identity")
        .to_owned();
    let foreign_cannot_read_main = scenario
        .call_from_error(
            &foreign,
            "issue_read",
            json!({"issue_id": first_id, "limit": 8}),
        )
        .expect("foreign workspace cannot read main issue");
    issue_failure(&scenario, &foreign_cannot_read_main, "authorization_denied");
    let main_cannot_read_foreign = scenario
        .call_rejected("issue_read", json!({"issue_id": foreign_id, "limit": 8}))
        .expect("main workspace cannot read foreign issue");
    issue_failure(&scenario, &main_cannot_read_foreign, "authorization_denied");
    let main_read = scenario
        .call("issue_read", json!({"issue_id": first_id, "limit": 8}))
        .expect("main workspace remains isolated");
    scenario_assert_eq!(
        scenario,
        main_read.pointer("/structuredContent/mutation_guard/expected_issue_cursor"),
        Some(&json!(3))
    );

    scenario.restart().expect("issue ledger restart");
    let restarted = scenario
        .call("issue_read", json!({"issue_id": first_id, "limit": 8}))
        .expect("expanded issue read after restart");
    scenario_assert_eq!(
        scenario,
        restarted.pointer("/structuredContent/issue/revision"),
        Some(&json!(3))
    );
    scenario_assert_eq!(
        scenario,
        restarted
            .pointer("/structuredContent/activity")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(3)
    );

    let lifecycle_after = scenario
        .status("P01")
        .expect("lifecycle after issue traffic");
    for pointer in [
        "/structuredContent/scope/lifecycle_stage",
        "/structuredContent/scope/current_action",
    ] {
        scenario_assert_eq!(
            scenario,
            lifecycle_after.pointer(pointer),
            lifecycle_before.pointer(pointer)
        );
    }

    let cleanup = scenario
        .finish_with_cleanup_report()
        .expect("issue scenario cleanup");
    assert_eq!(cleanup.spawned_processes, 0);
    assert_eq!(cleanup.database_residue, 0);
}

fn assert_strict_success_marker(scenario: &LifecycleScenario, result: &Value) {
    scenario_assert_eq!(
        scenario,
        result.get("isError").and_then(Value::as_bool),
        Some(false)
    );
}

fn run_fast_contract_baseline() {
    let metrics = ScenarioMetrics::new();
    let fixture = ScenarioFixture::new("fast-baseline", metrics.clone()).expect("scenario fixture");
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
    let process = McpProcess::spawn(&fixture).expect("production MCP process");
    let client = process.client();

    let discovery = client.discover().expect("server/discover");
    validate_server_discovery(&discovery).expect("exact server/discover contract");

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
    validate_issue_shapes(&tools).expect("exact issue schema contract");
    assert_eq!(
        resources
            .pointer("/resources/0/mimeType")
            .and_then(Value::as_str),
        Some("text/html;profile=mcp-app")
    );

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
    validate_resource_read(&resource).expect("exact resource read contract");
    assert!(
        resource
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|contents| contents.first())
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("Open dashboard"))
    );

    let discovered_tools = tools
        .get("tools")
        .and_then(Value::as_array)
        .expect("discovered tools");
    let create_descriptor = discovered_tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("coordinator_create"))
        .expect("coordinator_create descriptor");
    let create_schema = create_descriptor
        .get("inputSchema")
        .expect("coordinator_create input schema")
        .to_string();
    for marker in [
        "allocate",
        "materialize_cycle",
        "authorization",
        "expected_workspace_cursor",
        "sequence_digest",
        "availability_digest",
    ] {
        assert!(
            create_schema.contains(marker),
            "coordinator_create schema omitted {marker}"
        );
    }
    let start_descriptor = discovered_tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("coordinator_start"))
        .expect("coordinator_start descriptor");
    let start_properties = start_descriptor
        .pointer("/inputSchema/properties")
        .and_then(Value::as_object)
        .expect("coordinator_start input properties")
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        start_properties,
        BTreeSet::from(["execution_workspace", "path"])
    );
    assert_eq!(
        start_descriptor
            .pointer("/inputSchema/required")
            .and_then(Value::as_array)
            .expect("coordinator_start required properties"),
        &[json!("path")]
    );
    assert!(
        start_descriptor
            .pointer("/inputSchema/properties/title")
            .is_none(),
        "coordinator_start retained title creation: {start_descriptor}"
    );
    let edit_descriptor = discovered_tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some("coordinator_edit"))
        .expect("coordinator_edit descriptor");
    assert!(
        edit_descriptor
            .pointer("/inputSchema/properties/create")
            .is_none(),
        "coordinator_edit retained explicit-path creation: {edit_descriptor}"
    );
    let mut help_drift = Vec::new();
    for expected in EXPECTED_TOOLS {
        let compact_help = client
            .call_tool("tool_help", json!({"tool": expected.name}), None)
            .expect("compact tool_help");
        validate_complete_result(&compact_help, "compact tool_help")
            .expect("compact tool_help resultType");
        let compact_text = compact_help
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .expect("compact tool_help text");
        if compact_help.get("structuredContent").is_some() {
            help_drift.push(format!(
                "{} compact help unexpectedly returned structuredContent",
                expected.name
            ));
        }
        if let Err(error) = validate_compact_help(expected.name, compact_text) {
            help_drift.push(error);
        }
    }
    assert!(
        help_drift.is_empty(),
        "tool help contract drift:\n{}",
        help_drift.join("\n")
    );
    validate_discovery(&tools, &resources).expect("exact discovery contract");
    assert_eq!(
        resources
            .pointer("/resources/0/mimeType")
            .and_then(Value::as_str),
        Some("text/html;profile=mcp-app")
    );
    let validation = client
        .call_tool(
            "commit_validate",
            json!({"message": "test(conformance): prove raw MCP boundary"}),
            None,
        )
        .expect("commit_validate");
    assert_eq!(
        validation
            .pointer("/content/0/text")
            .and_then(Value::as_str),
        Some("valid\n")
    );
    assert!(validation.get("structuredContent").is_none());

    let metadata = fixture.caller_metadata();
    let first_create = client
        .call_tool(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": null,
                "title": "Conformance Fixture",
                "expected_workspace_cursor": 0,
                "authorization": null
            }),
            Some(metadata.clone()),
        )
        .expect("coordinator_create");
    let first_result = first_create
        .get("structuredContent")
        .and_then(Value::as_object)
        .expect("P01 structured create result");
    assert_eq!(
        first_result
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "actor_workspace",
            "kind",
            "path",
            "target_workspace",
            "workspace_cursor"
        ])
    );
    assert_eq!(
        first_result.get("kind").and_then(Value::as_str),
        Some("project")
    );
    assert_eq!(
        first_result.get("path").and_then(Value::as_str),
        Some("P01")
    );
    assert_eq!(
        first_result.get("workspace_cursor").and_then(Value::as_u64),
        Some(1)
    );
    let first_provenance = first_result
        .get("actor_workspace")
        .and_then(Value::as_str)
        .expect("P01 actor provenance");
    assert_workspace_provenance(first_provenance).expect("canonical P01 provenance");
    assert_eq!(
        first_result.get("target_workspace").and_then(Value::as_str),
        Some(first_provenance)
    );
    let started = client
        .call_tool(
            "coordinator_start",
            json!({"path": "P01"}),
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
            json!({"path": "P01"}),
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
    let second_create = client
        .call_tool(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": null,
                "title": "Linked Worktree Fixture",
                "expected_workspace_cursor": 1,
                "authorization": null
            }),
            Some(linked_metadata.clone()),
        )
        .expect("linked-worktree coordinator_create");
    assert_eq!(
        second_create
            .pointer("/structuredContent/path")
            .and_then(Value::as_str),
        Some("P02")
    );
    assert_eq!(
        second_create
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64),
        Some(2)
    );
    assert_eq!(
        second_create
            .pointer("/structuredContent/actor_workspace")
            .and_then(Value::as_str),
        Some(first_provenance)
    );
    assert_exact_create_result(
        &first_create,
        "P01",
        "project",
        1,
        first_provenance,
        first_provenance,
    )
    .expect("exact P01 create result");
    assert_exact_create_result(
        &second_create,
        "P02",
        "project",
        2,
        first_provenance,
        first_provenance,
    )
    .expect("exact P02 create result");
    let linked_started = client
        .call_tool(
            "coordinator_start",
            json!({"path": "P02"}),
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
            json!({"concern": "scope", "path": "P02"}),
            Some(linked_metadata),
        )
        .expect("linked-worktree coordinator_status");
    assert!(
        linked_status
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.starts_with("P02 stage=authored_planning "))
    );

    let inspected = client
        .call_tool(
            "coordinator_next",
            json!({"mode": "inspect", "scope": "P01"}),
            Some(metadata.clone()),
        )
        .expect("coordinator_next inspect");
    let checkout_request = inspected
        .pointer("/structuredContent/scope_action/checkout_request")
        .cloned()
        .expect("author checkout request");
    let assignment = client
        .call_tool("coordinator_next", checkout_request, Some(metadata.clone()))
        .expect("coordinator_next checkout");
    assert_eq!(
        assignment
            .pointer("/structuredContent/assignment/repository_basis/base_commit")
            .and_then(Value::as_str),
        Some(accepted_head.as_str())
    );
    let status = client
        .call_tool(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
            Some(metadata),
        )
        .expect("coordinator_status");
    assert!(
        status
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.starts_with("P01 stage=authored_planning "))
    );

    let tool_failure = client
        .call_tool(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": null,
                "title": "",
                "expected_workspace_cursor": 2,
                "authorization": null
            }),
            Some(fixture.caller_metadata()),
        )
        .expect_err("invalid title must be a tool failure");
    assert_eq!(tool_failure.class, FailureClass::McpTool);
    let stable_failure = tool_failure
        .structured_tool_failure()
        .expect("stable tool-error shape");
    assert_eq!(
        stable_failure.get("code").and_then(Value::as_str),
        Some("invalid_input")
    );

    let unknown_method = client
        .request("surgeist/unknown", json!({}))
        .expect_err("unknown JSON-RPC method");
    assert_eq!(unknown_method.class, FailureClass::JsonRpc);
    let unknown_tool = client
        .call_tool(
            "surgeist_unknown",
            json!({}),
            Some(fixture.caller_metadata()),
        )
        .expect_err("unknown tool");
    assert_eq!(unknown_tool.class, FailureClass::JsonRpc);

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
    let oversized = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1000,\"method\":\"tools/list\",\"padding\":\"{}\"}}",
        "x".repeat(super::protocol::MAX_PROTOCOL_LINE_BYTES)
    );
    let oversized_error = client
        .send_raw_for_response(&oversized)
        .expect_err("oversized input must fail before transport");
    assert_eq!(oversized_error.class, FailureClass::Protocol);

    process.close().expect("graceful EOF shutdown");
    let after_exit = client
        .request("tools/list", json!({}))
        .expect_err("closed production process cannot answer");
    assert_eq!(after_exit.class, FailureClass::Process);
    let root = fixture.cleanup().expect("fixture cleanup");
    assert!(!root.exists(), "fixture root remained after cleanup");
    eprintln!("{}", metrics.report("fast-contract"));
}

fn run_fast_normal_hierarchy_and_workspace_isolation() {
    let mut scenario =
        LifecycleScenario::new("fast-normal-hierarchy", FAST_COMMAND).expect("hierarchy scenario");
    let second_repository = scenario
        .add_repository("same-path-peer")
        .expect("second repository fixture");

    let absent = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("initial non-creating status");
    scenario_assert_eq!(
        scenario,
        absent
            .pointer("/structuredContent/workspace/registered")
            .and_then(Value::as_bool),
        Some(false)
    );
    scenario_assert_eq!(
        scenario,
        absent.pointer("/structuredContent/workspace/cursor"),
        Some(&Value::Null)
    );

    let primary_repository = scenario.repository().to_owned();
    let missing_metadata = json!({});
    let empty_metadata = metadata_for_workspaces(&[]);
    let ambiguous_metadata =
        metadata_for_workspaces(&[primary_repository.as_path(), second_repository.as_path()]);
    let malformed_metadata = json!({
        "x-codex-turn-metadata": {
            "workspace_kind": "project",
            "workspaces": {"/fixture/not-details": false}
        }
    });
    let relative_metadata = json!({
        "x-codex-turn-metadata": {
            "workspace_kind": "project",
            "workspaces": {"relative/repository": {}}
        }
    });
    let missing_worktree = primary_repository.join("missing-worktree");
    let backend_metadata = metadata_for_workspaces(&[missing_worktree.as_path()]);
    for (metadata, code, retryable) in [
        (&missing_metadata, "workspace_unavailable", true),
        (&empty_metadata, "workspace_unavailable", true),
        (&ambiguous_metadata, "workspace_ambiguous", true),
        (&malformed_metadata, "workspace_untrusted", false),
        (&relative_metadata, "workspace_untrusted", false),
        (&backend_metadata, "backend_error", true),
    ] {
        let error = scenario
            .call_error_with_metadata(
                metadata,
                "coordinator_create",
                parentless_create_arguments("Rejected caller", 0),
            )
            .expect("caller workspace rejection");
        let failure = require_tool_failure(&scenario, &error, code, retryable)
            .expect("stable caller workspace failure");
        scenario_assert_eq!(
            scenario,
            failure
                .as_object()
                .expect("caller workspace failure object")
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["code", "message", "retryable"])
        );
        let after = scenario
            .call("coordinator_status", json!({"concern": "workspace"}))
            .expect("status after caller rejection");
        scenario_assert_eq!(scenario, after, absent);
    }

    let second_metadata = ScenarioFixture::metadata_for(&second_repository);
    let stale_workspace = scenario
        .call_error_with_metadata(
            &second_metadata,
            "coordinator_create",
            parentless_create_arguments("Stale bootstrap", 1),
        )
        .expect("stale bootstrap rejection");
    require_tool_failure(&scenario, &stale_workspace, "stale_workspace", true)
        .expect("stable stale-workspace failure");
    let second_absent = scenario
        .call_from(
            &second_repository,
            "coordinator_status",
            json!({"concern": "workspace"}),
        )
        .expect("second absent status");
    scenario_assert_eq!(
        scenario,
        second_absent
            .pointer("/structuredContent/workspace/registered")
            .and_then(Value::as_bool),
        Some(false)
    );
    let primary_after = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("primary status after caller rejections");
    scenario_assert_eq!(scenario, primary_after, absent);

    let author = scenario
        .start("P01", "Primary Workspace")
        .expect("primary project author");
    assert_action(
        &scenario,
        &author,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    let second_project = scenario
        .create_project("P02", "Primary Workspace Second Project")
        .expect("primary P02");
    scenario_assert_eq!(
        scenario,
        second_project
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64),
        Some(2)
    );
    let peer_project = scenario
        .create_project_from(&second_repository, "P01", "Peer Workspace")
        .expect("peer P01");

    let primary_status = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("primary workspace status");
    let peer_status = scenario
        .call_from(
            &second_repository,
            "coordinator_status",
            json!({"concern": "workspace"}),
        )
        .expect("peer workspace status");
    let primary_key = required_response_str(
        &scenario,
        &primary_status,
        "/structuredContent/workspace/workspace_key",
    )
    .expect("primary provenance")
    .to_owned();
    let peer_key = required_response_str(
        &scenario,
        &peer_status,
        "/structuredContent/workspace/workspace_key",
    )
    .expect("peer provenance")
    .to_owned();
    assert_workspace_provenance(&primary_key).expect("primary full provenance");
    assert_workspace_provenance(&peer_key).expect("peer full provenance");
    scenario_assert!(scenario, primary_key != peer_key);
    assert_exact_create_result(
        &second_project,
        "P02",
        "project",
        2,
        &primary_key,
        &primary_key,
    )
    .expect("exact primary P02 create result");
    assert_exact_create_result(&peer_project, "P01", "project", 1, &peer_key, &peer_key)
        .expect("exact peer P01 create result");
    scenario_assert_eq!(
        scenario,
        primary_status.pointer("/structuredContent/workspace/project_paths"),
        Some(&json!(["P01", "P02"]))
    );
    scenario_assert_eq!(
        scenario,
        peer_status.pointer("/structuredContent/workspace/project_paths"),
        Some(&json!(["P01"]))
    );

    for (path, kind, title, cursor) in [
        ("P01/I01", "initiative", "First Initiative", 3),
        ("P01/I02", "initiative", "Second Initiative", 4),
        ("P01/I01/S01", "sequence", "First Sequence", 5),
        ("P01/I02/S01", "sequence", "Independent First Sequence", 6),
        ("P01/I01/S01/C01", "cycle", "First Cycle", 7),
        ("P01/I01/S01/C01/T01", "task", "First Task", 8),
        ("P01/I01/S01/C01/T02", "task", "Second Task", 9),
    ] {
        let result = scenario
            .create_document(path, title)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_exact_create_result(&result, path, kind, cursor, &primary_key, &primary_key)
            .unwrap_or_else(|error| panic!("{}", scenario.decorate(error)));
    }
    let hierarchy_status = scenario.status("P01").expect("hierarchy status");
    scenario_assert_eq!(
        scenario,
        hierarchy_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(9)
    );

    let (authorization, current_cursor) = {
        let (status_compact, status_json) =
            read_pair(&mut scenario, "coordinator_status", json!({}), true)
                .expect("unscoped status compact/JSON pair");
        scenario_assert!(
            scenario,
            status_compact.contains(&format!("workspace={primary_key}"))
        );
        scenario_assert!(scenario, status_compact.contains("cursor=9"));
        scenario_assert_eq!(
            scenario,
            status_json
                .pointer("/workspace/workspace_key")
                .and_then(Value::as_str),
            Some(primary_key.as_str())
        );
        scenario_assert_eq!(
            scenario,
            status_json
                .pointer("/workspace/cursor")
                .and_then(Value::as_u64),
            Some(9)
        );

        let (scoped_compact, scoped_json) = read_pair(
            &mut scenario,
            "coordinator_status",
            json!({"path": "P01"}),
            true,
        )
        .expect("scoped status compact/JSON pair");
        scenario_assert!(
            scenario,
            scoped_compact.contains(&format!("workspace={primary_key}"))
        );
        scenario_assert!(scenario, scoped_compact.contains("cursor=9"));
        scenario_assert!(scenario, scoped_compact.contains("\nP01 stage="));
        scenario_assert_eq!(
            scenario,
            scoped_json
                .pointer("/workspace/workspace_key")
                .and_then(Value::as_str),
            Some(primary_key.as_str())
        );
        scenario_assert_eq!(
            scenario,
            scoped_json
                .pointer("/workspace/cursor")
                .and_then(Value::as_u64),
            Some(9)
        );
        scenario_assert_eq!(
            scenario,
            scoped_json.pointer("/workspace/project_paths"),
            Some(&json!(["P01", "P02"]))
        );
        scenario_assert_eq!(
            scenario,
            scoped_json.pointer("/scope/scope").and_then(Value::as_str),
            Some("P01")
        );

        let (prompt_compact, prompt_json) = read_pair(
            &mut scenario,
            "coordinator_prompt",
            json!({"path": "P01"}),
            true,
        )
        .expect("coordinator prompt compact/JSON pair");
        let creation = prompt_json
            .get("creation_context")
            .and_then(Value::as_object)
            .expect("live coordinator creation context");
        scenario_assert!(
            scenario,
            prompt_compact.contains(&format!("- target_workspace: {primary_key}"))
        );
        scenario_assert!(
            scenario,
            prompt_compact.contains("- expected_workspace_cursor: 9")
        );
        scenario_assert_eq!(
            scenario,
            creation.get("target_workspace").and_then(Value::as_str),
            Some(primary_key.as_str())
        );
        scenario_assert_eq!(
            scenario,
            creation
                .get("expected_workspace_cursor")
                .and_then(Value::as_u64),
            Some(9)
        );
        (
            creation
                .get("authorization")
                .cloned()
                .expect("current creation authorization"),
            creation
                .get("expected_workspace_cursor")
                .and_then(Value::as_u64)
                .expect("current creation cursor"),
        )
    };

    scenario
        .insert_objective("P01", "Primary workspace revision.")
        .expect("primary objective");
    scenario
        .publish_revision("P01", 1)
        .expect("primary P01/V01");
    scenario
        .call_from(
            &second_repository,
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 1,
                    "heading": "Objective",
                    "body": "Peer workspace revision.",
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )
        .expect("peer objective");
    scenario
        .call_from(
            &second_repository,
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": "P01",
                    "expected_generation": 1
                }
            }),
        )
        .expect("peer P01/V01");
    let revision_arguments = json!({
        "selection": {
            "kind": "sections",
            "items": [{
                "source": {"kind": "revision", "revision_path": "P01/V01"},
                "locator": "01"
            }]
        },
        "limit": 1
    });
    let primary_revision_response = scenario
        .call("document_read", revision_arguments.clone())
        .expect("primary revision read");
    let peer_revision_response = scenario
        .call_from(&second_repository, "document_read", revision_arguments)
        .expect("peer revision read");
    let primary_revision_compact = response_text(
        &scenario,
        &primary_revision_response,
        "primary revision read",
    )
    .expect("primary revision text");
    let peer_revision_compact =
        response_text(&scenario, &peer_revision_response, "peer revision read")
            .expect("peer revision text");
    scenario_assert!(
        scenario,
        primary_revision_compact.contains("Primary workspace revision.")
    );
    scenario_assert!(
        scenario,
        peer_revision_compact.contains("Peer workspace revision.")
    );

    let (primary_dashboard_compact, primary_dashboard) = read_pair(
        &mut scenario,
        "dashboard_open",
        json!({"path": "P01"}),
        false,
    )
    .expect("primary dashboard pair");
    let (peer_dashboard_compact, peer_dashboard) = read_pair_from(
        &mut scenario,
        &second_repository,
        "dashboard_open",
        json!({"path": "P01"}),
        false,
    )
    .expect("peer dashboard pair");
    let primary_dashboard_url = primary_dashboard
        .pointer("/dashboard/dashboard_url")
        .and_then(Value::as_str)
        .expect("primary dashboard URL");
    let peer_dashboard_url = peer_dashboard
        .pointer("/dashboard/dashboard_url")
        .and_then(Value::as_str)
        .expect("peer dashboard URL");
    scenario_assert!(
        scenario,
        primary_dashboard_url.contains(&format!(
            "workspace={}&project=P01&path=P01",
            encode_query_value(&primary_key)
        ))
    );
    scenario_assert!(
        scenario,
        peer_dashboard_url.contains(&format!(
            "workspace={}&project=P01&path=P01",
            encode_query_value(&peer_key)
        ))
    );
    scenario_assert!(scenario, primary_dashboard_url != peer_dashboard_url);
    scenario_assert!(
        scenario,
        primary_dashboard_compact.contains(primary_dashboard_url)
    );
    scenario_assert!(
        scenario,
        peer_dashboard_compact.contains(peer_dashboard_url)
    );

    for (arguments, code, retryable) in [
        (
            parentless_create_arguments("Stale Project", 0),
            "stale_generation",
            true,
        ),
        (
            json!({
                "parent": "P01",
                "title": "Missing Authorization",
                "expected_workspace_cursor": current_cursor,
                "authorization": null
            }),
            "invalid_input",
            false,
        ),
        (
            json!({
                "parent": "P01",
                "title": "Denied Authorization",
                "expected_workspace_cursor": current_cursor,
                "authorization": {
                    "path": "P01",
                    "generation": author.generation + 100,
                    "context_digest": author.context_digest
                }
            }),
            "authorization_denied",
            false,
        ),
        (
            json!({
                "parent": "P01/I99",
                "title": "Unknown Parent",
                "expected_workspace_cursor": current_cursor,
                "authorization": authorization.clone()
            }),
            "coordination_rejected",
            false,
        ),
        (
            json!({
                "parent": "P01/I01/S01/C01/T02",
                "title": "Impossible Child",
                "expected_workspace_cursor": current_cursor,
                "authorization": authorization.clone()
            }),
            "invalid_input",
            false,
        ),
    ] {
        assert_normal_rejection_without_state_change(
            &mut scenario,
            "coordinator_create",
            arguments,
            code,
            retryable,
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }

    let peer_before = scenario
        .call_from(
            &second_repository,
            "coordinator_status",
            json!({"concern": "workspace"}),
        )
        .expect("peer state before denied cross-workspace create");
    let denied_cross_workspace = scenario
        .call_from_rejected(
            &second_repository,
            "coordinator_create",
            json!({
                "parent": "P01",
                "title": "Wrong Actor",
                "expected_workspace_cursor": 1,
                "authorization": authorization
            }),
        )
        .expect("wrong actor authorization rejection");
    require_tool_failure(
        &scenario,
        &denied_cross_workspace,
        "authorization_denied",
        false,
    )
    .expect("stable wrong-actor rejection");
    let peer_after = scenario
        .call_from(
            &second_repository,
            "coordinator_status",
            json!({"concern": "workspace"}),
        )
        .expect("peer state after denied cross-workspace create");
    scenario_assert_eq!(scenario, peer_after, peer_before);

    for (tool, removed_field, arguments) in [
        (
            "coordinator_create",
            "path",
            json!({
                "path": "P03",
                "parent": null,
                "title": "Caller Authored Path",
                "expected_workspace_cursor": current_cursor,
                "authorization": null
            }),
        ),
        (
            "coordinator_start",
            "title",
            json!({"path": "P01", "title": "Legacy Start Create"}),
        ),
        (
            "coordinator_edit",
            "create",
            json!({
                "path": "P01",
                "expected_generation": 1,
                "create": {"path": "P03", "title": "Legacy Edit Create"},
                "document_operations": [],
                "dependency_operations": []
            }),
        ),
    ] {
        assert_input_schema_rejection_without_state_change(
            &mut scenario,
            tool,
            removed_field,
            arguments,
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }
    let final_status = scenario
        .status("P01")
        .expect("status after create rejections");
    scenario_assert_eq!(
        scenario,
        final_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(9)
    );

    scenario.finish().expect("hierarchy scenario cleanup");
}

fn run_fast_strict_import_and_exclusivity() {
    let mut scenario =
        LifecycleScenario::new("fast-strict-import", FAST_COMMAND).expect("import scenario");
    scenario
        .install_strict_import_packet()
        .expect("strict manifest-v2 packet");

    let initial = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("initial import status");
    scenario_assert_eq!(
        scenario,
        initial
            .pointer("/structuredContent/workspace/registered")
            .and_then(Value::as_bool),
        Some(false)
    );
    scenario_assert_eq!(
        scenario,
        initial.pointer("/structuredContent/workspace/cursor"),
        Some(&Value::Null)
    );

    assert_import_rejection_without_state_change(
        &mut scenario,
        json!({
            "project_folder": "../outside-repository",
            "expected_workspace_cursor": 0
        }),
        "invalid_input",
        false,
    )
    .expect("out-of-root import rejection");
    assert_import_rejection_without_state_change(
        &mut scenario,
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 1
        }),
        "stale_workspace",
        true,
    )
    .expect("nonzero bootstrap import rejection");
    let after_rejections = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("status after import rejections");
    scenario_assert_eq!(scenario, after_rejections, initial);

    let imported = scenario
        .call(
            "admin_import",
            json!({
                "project_folder": "plans/P01-imported-fixture",
                "expected_workspace_cursor": 0
            }),
        )
        .expect("strict import");
    let result = imported
        .get("structuredContent")
        .and_then(Value::as_object)
        .expect("structured import result");
    scenario_assert_eq!(
        scenario,
        result.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "document_count",
            "packet_digest",
            "project_path",
            "retired_allocation_count",
            "workspace",
            "workspace_cursor"
        ])
    );
    scenario_assert_eq!(
        scenario,
        result.get("project_path").and_then(Value::as_str),
        Some("P01")
    );
    scenario_assert_eq!(
        scenario,
        result.get("workspace_cursor").and_then(Value::as_u64),
        Some(1)
    );
    scenario_assert_eq!(
        scenario,
        result.get("document_count").and_then(Value::as_u64),
        Some(1)
    );
    scenario_assert_eq!(
        scenario,
        result
            .get("retired_allocation_count")
            .and_then(Value::as_u64),
        Some(0)
    );
    assert_workspace_provenance(
        result
            .get("workspace")
            .and_then(Value::as_str)
            .expect("import workspace provenance"),
    )
    .expect("full import provenance");

    let imported_revision = scenario
        .call(
            "document_read",
            json!({
                "selection": {
                    "kind": "sections",
                    "items": [{
                        "source": {"kind": "revision", "revision_path": "P01/V01"},
                        "locator": "01"
                    }]
                },
                "limit": 1
            }),
        )
        .expect("imported immutable revision");
    scenario_assert!(
        scenario,
        imported_revision
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("Prove strict manifest v2 import through MCP."))
    );
    scenario
        .call("coordinator_start", json!({"path": "P01"}))
        .expect("start imported candidate");
    let initial_review = scenario.next("P01").expect("import planning review");
    assert_action(
        &scenario,
        &initial_review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );

    assert_import_rejection_without_state_change(
        &mut scenario,
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 2
        }),
        "stale_generation",
        true,
    )
    .expect("stale active import rejection");
    assert_import_rejection_without_state_change(
        &mut scenario,
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 1
        }),
        "coordination_rejected",
        false,
    )
    .expect("committed import collision");
    let final_status = scenario.status("P01").expect("status after strict import");
    scenario_assert_eq!(
        scenario,
        final_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(1)
    );
    assert_action(
        &scenario,
        &initial_review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );

    scenario.finish().expect("strict import scenario cleanup");
}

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

fn run_fast_candidate_and_immediate_task_review() {
    let (mut scenario, second_worker) = prepare_two_task_lifecycle("fast-two-task", FAST_COMMAND);
    complete_second_task_normally(&mut scenario, &second_worker);
    scenario_assert_eq!(scenario, scenario.process_startup_count(), 1);
    scenario.finish().expect("lifecycle scenario cleanup");
}

fn run_fast_non_allocation_public_cursor_stability() {
    let mut scenario = LifecycleScenario::new("fast-allocation-cursor", FAST_COMMAND)
        .expect("allocation cursor scenario");

    let project = scenario
        .create_project("P01", "Allocation Cursor Fixture")
        .expect("initial project");
    let started = scenario
        .call("coordinator_start", json!({"path": "P01"}))
        .expect("project lifecycle start");
    assert_public_workspace_cursor(&mut scenario, "P01", &project, 1, "coordinator_create")
        .expect("project allocation cursor");
    assert_public_workspace_cursor(&mut scenario, "P01", &started, 1, "coordinator_start")
        .expect("start allocation cursor");
    let author = scenario.next("P01").expect("initial author checkout");
    assert_action(
        &scenario,
        &author,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    assert_status_workspace_cursor(&mut scenario, "P01", 1)
        .expect("checkout leaves allocation cursor unchanged");

    let project_edit = scenario
        .call(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 1,
                    "heading": "Objective",
                    "body": "Prove allocation-only public cursors.",
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )
        .expect("project document edit");
    assert_public_workspace_cursor(&mut scenario, "P01", &project_edit, 1, "coordinator_edit")
        .expect("edit allocation cursor");
    let project_revision = scenario
        .call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": "P01",
                    "expected_generation": 1
                }
            }),
        )
        .expect("project revision");
    assert_public_workspace_cursor(
        &mut scenario,
        "P01",
        &project_revision,
        1,
        "document_revision",
    )
    .expect("revision allocation cursor");

    for (path, title, expected_cursor) in [
        ("P01/I01", "Cursor Initiative", 2),
        ("P01/I01/S01", "Cursor Sequence", 3),
        ("P01/I01/S01/C01", "Cursor Cycle", 4),
        ("P01/I01/S01/C01/T01", "Cursor Task", 5),
    ] {
        let created = scenario
            .create_document(path, title)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_public_workspace_cursor(
            &mut scenario,
            "P01",
            &created,
            expected_cursor,
            "coordinator_create",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let edited = scenario
            .call(
                "coordinator_edit",
                json!({
                    "path": path,
                    "expected_generation": 0,
                    "document_operations": [{
                        "operation": "insert",
                        "parent_section_id": null,
                        "ordinal": 1,
                        "heading": "Objective",
                        "body": format!("Complete {path}."),
                        "section_kind": "objective"
                    }],
                    "dependency_operations": []
                }),
            )
            .unwrap_or_else(|error| panic!("{error}"));
        assert_public_workspace_cursor(
            &mut scenario,
            "P01",
            &edited,
            expected_cursor,
            "coordinator_edit",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let revision = scenario
            .call(
                "coordinator_publish",
                json!({
                    "command": {
                        "operation": "document_revision",
                        "path": path,
                        "expected_generation": 1
                    }
                }),
            )
            .unwrap_or_else(|error| panic!("{error}"));
        assert_public_workspace_cursor(
            &mut scenario,
            "P01",
            &revision,
            expected_cursor,
            "document_revision",
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }

    let snapshot = scenario
        .call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "planning_snapshot",
                    "path": "P01",
                    "revisions": revision_paths("P01", 1, 1)
                }
            }),
        )
        .expect("planning snapshot");
    assert_public_workspace_cursor(&mut scenario, "P01", &snapshot, 5, "planning_snapshot")
        .expect("snapshot allocation cursor");

    for outcome in ["completed", "accepted"] {
        let submitted = scenario
            .submit(&author, outcome)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_public_workspace_cursor(&mut scenario, "P01", &submitted, 5, "coordinator_submit")
            .unwrap_or_else(|error| panic!("{error}"));
    }

    let planning_review = scenario.next("P01").expect("planning review checkout");
    assert_action(
        &scenario,
        &planning_review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );
    assert_status_workspace_cursor(&mut scenario, "P01", 5)
        .expect("planning review checkout leaves allocation cursor unchanged");
    scenario
        .prompt(&planning_review)
        .expect("planning review prompt");
    for outcome in ["completed", "accepted"] {
        let submitted = scenario
            .submit(&planning_review, outcome)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_public_workspace_cursor(&mut scenario, "P01", &submitted, 5, "coordinator_submit")
            .unwrap_or_else(|error| panic!("{error}"));
    }

    let worker = scenario.next("P01").expect("worker checkout");
    assert_action(
        &scenario,
        &worker,
        "P01/I01/S01/C01/T01",
        "worker",
        "implement",
        "implementation",
    );
    let worker_prompt = scenario.prompt(&worker).expect("worker prompt");
    let write_path =
        fixture_path_from_prompt(&scenario, &worker_prompt, "cursor.txt").expect("write path");
    scenario
        .commit_implementation(
            &write_path,
            "allocation cursor verification\n",
            "implement allocation cursor fixture",
        )
        .expect("worker implementation");
    let verification = scenario.verify(&worker).expect("worker verification");
    scenario_assert_eq!(
        scenario,
        verification
            .pointer("/structuredContent/required_gate")
            .and_then(Value::as_str),
        Some("passed")
    );
    assert_status_workspace_cursor(&mut scenario, "P01", 5)
        .expect("verification leaves allocation cursor unchanged");
    let completed = scenario
        .submit(&worker, "completed")
        .expect("worker completion");
    assert_public_workspace_cursor(&mut scenario, "P01", &completed, 5, "coordinator_submit")
        .expect("worker completion allocation cursor");

    let preview = scenario
        .call("admin_purge", json!({"path": "P01"}))
        .expect("purge preview");
    assert_purge_allocation_cursor(&mut scenario, "P01", &preview, 5)
        .expect("purge preview allocation cursor");
    let confirmation = preview
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .expect("purge confirmation")
        .to_owned();
    let purged = scenario
        .call(
            "admin_purge",
            json!({"path": "P01", "confirmation": confirmation}),
        )
        .expect("confirmed purge");
    scenario_assert_eq!(
        scenario,
        purged
            .pointer("/structuredContent/cursor")
            .and_then(Value::as_u64),
        Some(5)
    );
    scenario_assert_eq!(
        scenario,
        purged
            .pointer("/structuredContent/confirmation")
            .and_then(Value::as_str),
        preview
            .pointer("/structuredContent/confirmation")
            .and_then(Value::as_str)
    );
    scenario_assert_eq!(
        scenario,
        purged
            .pointer("/structuredContent/purged")
            .and_then(Value::as_bool),
        Some(true)
    );
    let absent = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("post-purge status");
    scenario_assert_eq!(
        scenario,
        absent.pointer("/structuredContent/workspace/cursor"),
        Some(&Value::Null)
    );
    scenario
        .finish()
        .expect("allocation cursor scenario cleanup");
}

fn prepare_two_task_lifecycle(
    label: &str,
    rerun_filter: &'static str,
) -> (LifecycleScenario, Action) {
    let mut scenario = LifecycleScenario::new(label, rerun_filter).expect("lifecycle scenario");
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

    let first_worker = {
        let planning_review = scenario
            .next("P01")
            .expect("candidate planning review before implementation");
        assert_action(
            &scenario,
            &planning_review,
            "P01",
            "reviewer",
            "review",
            "planning_review",
        );
        let repeated_review = scenario
            .next("P01")
            .expect("candidate remains on planning review");
        scenario_assert_eq!(
            scenario,
            repeated_review.context_digest,
            planning_review.context_digest
        );
        scenario
            .prompt(&planning_review)
            .expect("planning reviewer prompt");
        scenario
            .call(
                "reviewer_verify",
                json!({
                    "path": planning_review.path,
                    "generation": planning_review.generation,
                    "context_digest": planning_review.context_digest
                }),
            )
            .expect("planning review verification");
        scenario
            .submit(&planning_review, "accepted")
            .expect("planning review acceptance");
        let first_worker = scenario
            .next("P01")
            .expect("first worker after accepted planning");
        assert_action(
            &scenario,
            &first_worker,
            "P01/I01/S01/C01/T01",
            "worker",
            "implement",
            "implementation",
        );
        first_worker
    };
    let first_prompt = scenario.prompt(&first_worker).expect("first worker prompt");
    let first_write_path =
        fixture_path_from_prompt(&scenario, &first_prompt, "T01.txt").expect("first write path");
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

    let second_worker = {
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
            .submit(&first_review, "accepted")
            .expect("first review acceptance");
        let second_worker = scenario.next("P01").expect("second worker checkout");
        assert_action(
            &scenario,
            &second_worker,
            "P01/I01/S01/C01/T02",
            "worker",
            "implement",
            "implementation",
        );
        second_worker
    };

    (scenario, second_worker)
}

fn complete_second_task_normally(scenario: &mut LifecycleScenario, second_worker: &Action) {
    assert_action(
        scenario,
        second_worker,
        "P01/I01/S01/C01/T02",
        "worker",
        "implement",
        "implementation",
    );
    let second_prompt = scenario
        .prompt(second_worker)
        .expect("second worker prompt");
    let second_compact = scenario
        .compact_prompt(second_worker)
        .expect("second compact worker prompt");
    scenario_assert_eq!(
        scenario,
        second_prompt
            .pointer("/content/0/text")
            .and_then(Value::as_str),
        Some(second_compact.as_str())
    );
    let second_write_path =
        fixture_path_from_prompt(scenario, &second_prompt, "T02.txt").expect("second write path");
    scenario
        .commit_implementation(
            &second_write_path,
            "second task implementation\n",
            "implement second task",
        )
        .expect("second task commit");
    scenario.verify(second_worker).expect("second worker gate");
    scenario
        .submit(second_worker, "completed")
        .expect("second worker completion");

    let second_review = scenario.next("P01").expect("immediate second review");
    assert_action(
        scenario,
        &second_review,
        "P01/I01/S01/C01/T02",
        "reviewer",
        "review",
        "task_review",
    );
    scenario
        .prompt(&second_review)
        .expect("second reviewer prompt");
    scenario
        .verify(&second_review)
        .expect("second reviewer gate");
    scenario
        .submit(&second_review, "accepted")
        .expect("second review acceptance");
}

// Migration map: `legacy-comprehensive-observability` now proves the same
// restart/readback invariant exclusively through the concise v8 status and
// guarded submission tools.
fn run_v8_observability_replacement() {
    let mut scenario = LifecycleScenario::new("v8-observability", OBSERVABILITY_COMMAND)
        .expect("v8 observability scenario");
    let author = scenario
        .start("P01", "V8 Observability")
        .expect("real author checkout");
    assert_action(
        &scenario,
        &author,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    let before = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("workspace status before restart");
    assert_exact_concise_status(
        &scenario,
        &before,
        "registered=true allocation_cursor=1 projects=1",
    );
    scenario.restart().expect("observability restart");
    let after = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("workspace status after restart");
    scenario_assert_eq!(scenario, after, before);
    let returned = scenario
        .submit(&author, "returned")
        .expect("real returned-assignment receipt");
    assert_exact_submission_receipt(&scenario, &returned, "returned_assignment");
    scenario.finish().expect("v8 observability cleanup");
}

// Migration map: `replanning-dependency-topology` now proves the superseding
// public-model invariant: reviewed sequence declarations materialize cycles,
// predecessor edges control availability, and restart preserves that topology.
fn run_v8_dependency_topology_replacement() {
    super::reviewed_sequence_transport::run()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {DEPENDENCY_TOPOLOGY_COMMAND}"));
}

fn assert_exact_concise_status(scenario: &LifecycleScenario, result: &Value, required_line: &str) {
    let expected_content = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .filter(|text| text.contains(required_line));
    scenario_assert_eq!(
        scenario,
        result.get("resultType").and_then(Value::as_str),
        Some("complete")
    );
    scenario_assert_eq!(
        scenario,
        result.get("isError").and_then(Value::as_bool),
        Some(false)
    );
    scenario_assert_eq!(scenario, result.get("structuredContent"), None);
    scenario_assert!(scenario, expected_content.is_some());
    scenario_assert_eq!(
        scenario,
        result
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
}

fn assert_exact_submission_receipt(
    scenario: &LifecycleScenario,
    result: &Value,
    expected_outcome: &str,
) {
    scenario_assert_eq!(
        scenario,
        result.get("resultType").and_then(Value::as_str),
        Some("complete")
    );
    scenario_assert_eq!(
        scenario,
        result.get("isError").and_then(Value::as_bool),
        Some(false)
    );
    scenario_assert_eq!(
        scenario,
        result.get("content").and_then(Value::as_array),
        Some(&Vec::new())
    );
    scenario_assert_eq!(
        scenario,
        result
            .pointer("/structuredContent/operation")
            .and_then(Value::as_str),
        Some("submitted")
    );
    scenario_assert_eq!(
        scenario,
        result
            .pointer("/structuredContent/outcome")
            .and_then(Value::as_str),
        Some(expected_outcome)
    );
}

#[derive(Clone, Copy)]
enum CheckedOutLocalBindingCase {
    Exact,
    Ambiguous,
    Stale,
}

impl CheckedOutLocalBindingCase {
    const fn label(self) -> &'static str {
        match self {
            Self::Exact => "fast-checked-out-local-one-foreign-binding",
            Self::Ambiguous => "fast-checked-out-local-two-foreign-bindings",
            Self::Stale => "fast-checked-out-local-stale-foreign-binding",
        }
    }

    const fn owner_count(self) -> usize {
        match self {
            Self::Exact | Self::Stale => 1,
            Self::Ambiguous => 2,
        }
    }

    const fn expected_failure(self) -> (&'static str, bool) {
        match self {
            Self::Exact | Self::Ambiguous => ("authorization_denied", false),
            Self::Stale => ("stale_workspace", true),
        }
    }
}

fn run_fast_checked_out_local_authority_is_preempted_by_foreign_bindings() {
    let failures = [
        CheckedOutLocalBindingCase::Exact,
        CheckedOutLocalBindingCase::Ambiguous,
        CheckedOutLocalBindingCase::Stale,
    ]
    .into_iter()
    .flat_map(run_checked_out_local_binding_case)
    .collect::<Vec<_>>();
    assert!(
        failures.is_empty(),
        "checked-out local authority bypasses:\n{}",
        failures.join("\n\n")
    );
}

fn run_checked_out_local_binding_case(case: CheckedOutLocalBindingCase) -> Vec<String> {
    let mut scenario =
        LifecycleScenario::new(case.label(), FAST_COMMAND).expect("local-authority scenario");
    let actor_project = scenario
        .create_project("P01", "Checked-Out Local Project")
        .expect("local project");
    let actor_workspace = actor_project
        .pointer("/structuredContent/actor_workspace")
        .and_then(Value::as_str)
        .expect("local workspace provenance")
        .to_owned();
    scenario
        .call("coordinator_start", json!({"path": "P01"}))
        .expect("local project start");
    let local_action = scenario
        .next("P01")
        .expect("pre-existing local coordinator checkout");
    let local_prompt = scenario
        .prompt(&local_action)
        .expect("pre-existing local coordinator prompt");
    let local_creation = super::lifecycle::prompt_operation(&local_prompt, "coordinator_create")
        .expect("local coordinator_create operation");
    let local_authorization = local_creation
        .get("authorization")
        .cloned()
        .expect("local create authorization");
    let local_cursor = local_creation
        .get("expected_workspace_cursor")
        .and_then(Value::as_u64)
        .expect("local allocation cursor");

    let mut owners = Vec::new();
    for index in 0..case.owner_count() {
        let owner_repository = scenario
            .add_repository(&format!("{}-owner-{index}", case.label()))
            .expect("foreign owner repository");
        let owner_project = scenario
            .create_project_from(&owner_repository, "P01", "Foreign Owner Project")
            .expect("foreign owner project");
        let owner_workspace = owner_project
            .pointer("/structuredContent/target_workspace")
            .and_then(Value::as_str)
            .expect("foreign owner workspace provenance")
            .to_owned();
        scenario
            .call_from(
                &owner_repository,
                "coordinator_start",
                json!({
                    "path": "P01",
                    "execution_workspace": actor_workspace
                }),
            )
            .expect("foreign execution binding");
        owners.push((owner_repository, owner_workspace));
    }

    if matches!(case, CheckedOutLocalBindingCase::Stale) {
        let purge_preview = scenario
            .call("admin_purge", json!({"path": "P01"}))
            .expect("execution workspace purge preview");
        let confirmation = purge_preview
            .pointer("/structuredContent/confirmation")
            .and_then(Value::as_str)
            .expect("execution workspace purge confirmation")
            .to_owned();
        scenario
            .call(
                "admin_purge",
                json!({"path": "P01", "confirmation": confirmation}),
            )
            .expect("execution workspace purge");
        let replacement = scenario
            .create_project("P01", "Replacement Local Project")
            .expect("replacement local project");
        scenario_assert_eq!(
            scenario,
            replacement
                .pointer("/structuredContent/actor_workspace")
                .and_then(Value::as_str),
            Some(actor_workspace.as_str())
        );
    }

    let actor_before = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("actor state before rejected calls");
    let owner_documents_before = owners
        .iter()
        .map(|(repository, _)| {
            scenario.call_from(
                repository,
                "coordinator_status",
                json!({"concern": "workspace"}),
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .expect("owner state before rejected calls");

    let prompt_error = scenario.call_error("coordinator_prompt", json!({"path": "P01"}));
    let create_error = scenario.call_error(
        "coordinator_create",
        json!({
            "parent": "P01",
            "title": "Must Not Use Local Authority",
            "expected_workspace_cursor": local_cursor,
            "authorization": local_authorization
        }),
    );

    let actor_after = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("actor state after rejected calls");
    let owner_documents_after = owners
        .iter()
        .map(|(repository, _)| {
            scenario.call_from(
                repository,
                "coordinator_status",
                json!({"concern": "workspace"}),
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .expect("owner state after rejected calls");

    let (expected_code, expected_retryable) = case.expected_failure();
    let expected_target = match case {
        CheckedOutLocalBindingCase::Ambiguous => None,
        CheckedOutLocalBindingCase::Exact | CheckedOutLocalBindingCase::Stale => {
            Some(owners[0].1.as_str())
        }
    };
    let mut failures = Vec::new();
    for (operation, result) in [
        ("coordinator_prompt", prompt_error),
        ("coordinator_create", create_error),
    ] {
        match result {
            Ok(error) => {
                let checked = error
                    .structured_tool_failure()
                    .map_err(|detail| scenario.decorate(detail))
                    .and_then(|failure| {
                        assert_execution_binding_failure(
                            failure,
                            expected_code,
                            expected_retryable,
                            "P01",
                            Some(&actor_workspace),
                            expected_target,
                        )
                        .map_err(|detail| scenario.decorate(detail))
                    });
                if let Err(error) = checked {
                    failures.push(format!("{}: {operation}: {error}", case.label()));
                }
            }
            Err(error) => failures.push(format!("{}: {operation}: {error}", case.label())),
        }
    }
    if actor_after != actor_before {
        failures.push(format!(
            "{}: rejected prompt/create changed actor state",
            case.label()
        ));
    }
    if owner_documents_after != owner_documents_before {
        failures.push(format!(
            "{}: rejected prompt/create changed foreign owner state",
            case.label()
        ));
    }
    if let Err(error) = scenario.finish() {
        failures.push(format!("{}: {error}", case.label()));
    }
    failures
}

fn run_fast_unbound_same_workspace_edit_and_revision_remain_local() {
    let mut scenario =
        LifecycleScenario::new("fast-unbound-same-workspace-authoring", FAST_COMMAND)
            .expect("unbound same-workspace authoring scenario");
    scenario
        .create_project("P01", "Unbound Same Workspace")
        .expect("unbound same-workspace P01");
    scenario
        .call("coordinator_start", json!({"path": "P01"}))
        .expect("unbound same-workspace project start");
    let author = scenario
        .next("P01")
        .expect("unbound same-workspace coordinator checkout");
    scenario
        .prompt(&author)
        .expect("unbound same-workspace coordinator prompt");

    let edited = scenario
        .call(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 1,
                    "heading": "Objective",
                    "body": "Remain in the unbound caller workspace.",
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )
        .expect("unbound same-workspace edit");
    scenario_assert_eq!(
        scenario,
        edited
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64),
        Some(1)
    );
    let published = scenario
        .call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": "P01",
                    "expected_generation": 1
                }
            }),
        )
        .expect("unbound same-workspace revision publication");
    scenario_assert_eq!(
        scenario,
        published
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64),
        Some(1)
    );
    let revision = scenario
        .call(
            "document_read",
            json!({
                "selection": {"kind": "sections", "items": [{
                    "source": {"kind": "revision", "revision_path": "P01/V01"},
                    "locator": "01"
                }]},
                "limit": 1
            }),
        )
        .expect("unbound same-workspace revision");
    scenario_assert!(
        scenario,
        response_text(&scenario, &revision, "unbound revision")
            .expect("unbound revision text")
            .contains("Remain in the unbound caller workspace.")
    );
    scenario
        .finish()
        .expect("unbound same-workspace authoring cleanup");
}

fn run_fast_same_path_cross_workspace_ambiguity_is_rejected() {
    let mut scenario = LifecycleScenario::new("fast-same-path-ambiguity", FAST_COMMAND)
        .expect("same-path ambiguity scenario");
    let actor_project = scenario
        .create_project("P01", "Actor Workspace")
        .expect("actor workspace P01");
    let actor_workspace = actor_project
        .pointer("/structuredContent/actor_workspace")
        .and_then(Value::as_str)
        .expect("actor workspace provenance")
        .to_owned();
    assert_exact_create_result(
        &actor_project,
        "P01",
        "project",
        1,
        &actor_workspace,
        &actor_workspace,
    )
    .expect("exact actor P01 create result");
    let actor_state_before = scenario
        .call_rejected(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("unstarted actor P01 status rejection")
        .structured_tool_failure()
        .expect("structured unstarted actor P01 failure")
        .clone();
    scenario_assert_eq!(
        scenario,
        actor_state_before.get("code").and_then(Value::as_str),
        Some("coordination_rejected")
    );

    let mut external_targets = Vec::new();
    for label in ["first-same-path-target", "second-same-path-target"] {
        let repository = scenario
            .add_repository(label)
            .expect("same-path target repository fixture");
        let project = scenario
            .create_project_from(&repository, "P01", "Same-Path Target Project")
            .expect("same-path target workspace P01");
        let workspace = project
            .pointer("/structuredContent/target_workspace")
            .and_then(Value::as_str)
            .expect("same-path target workspace provenance")
            .to_owned();
        scenario_assert!(scenario, actor_workspace != workspace);
        assert_exact_create_result(&project, "P01", "project", 1, &workspace, &workspace)
            .expect("exact same-path target P01 create result");
        external_targets.push((repository, workspace));
    }
    scenario_assert!(scenario, external_targets[0].1 != external_targets[1].1);

    for (repository, _) in &external_targets {
        scenario
            .call_from(
                repository,
                "coordinator_start",
                json!({
                    "path": "P01",
                    "execution_workspace": actor_workspace
                }),
            )
            .expect("owner-selected same-path execution binding");
    }
    let mut target_documents_before = Vec::new();
    for (repository, _) in &external_targets {
        target_documents_before.push(
            scenario
                .call_from(
                    repository,
                    "coordinator_status",
                    json!({"concern": "workspace"}),
                )
                .expect("same-path target state before rejected authoring"),
        );
    }
    let ambiguous = scenario
        .call_rejected(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("ambiguous same-path target rejection");
    let ambiguous_failure = ambiguous
        .structured_tool_failure()
        .expect("structured ambiguous same-path target failure");
    scenario_assert_eq!(
        scenario,
        ambiguous_failure.get("code").and_then(Value::as_str),
        Some("authorization_denied")
    );
    scenario_assert_eq!(
        scenario,
        ambiguous_failure.get("path").and_then(Value::as_str),
        Some("P01")
    );
    scenario_assert_eq!(
        scenario,
        ambiguous_failure
            .get("actor_workspace")
            .and_then(Value::as_str),
        Some(actor_workspace.as_str())
    );
    scenario_assert!(
        scenario,
        ambiguous_failure.get("target_workspace").is_none()
    );
    let ambiguous_edit = scenario
        .call_rejected(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 1,
                    "heading": "Objective",
                    "body": "Ambiguous edit must not land.",
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )
        .expect("ambiguous same-path edit rejection");
    let ambiguous_edit_failure = ambiguous_edit
        .structured_tool_failure()
        .expect("structured ambiguous edit failure");
    assert_ambiguous_target_failure(ambiguous_edit_failure, "P01", actor_workspace.as_str())
        .expect("ambiguous edit target failure");
    let ambiguous_revision = scenario
        .call_rejected(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": "P01",
                    "expected_generation": 0
                }
            }),
        )
        .expect("ambiguous same-path revision rejection");
    let ambiguous_revision_failure = ambiguous_revision
        .structured_tool_failure()
        .expect("structured ambiguous revision failure");
    assert_ambiguous_target_failure(ambiguous_revision_failure, "P01", actor_workspace.as_str())
        .expect("ambiguous revision target failure");
    scenario
        .call_rejected(
            "document_read",
            json!({
                "selection": {"kind":"sections","items":[{
                    "source":{"kind":"revision","revision_path":"P01/V01"},
                    "locator":"01"
                }]},
                "limit":1
            }),
        )
        .expect("ambiguous actor revision remains absent");
    for ((repository, _), before) in external_targets.iter().zip(&target_documents_before) {
        let after = scenario
            .call_from(
                repository,
                "coordinator_status",
                json!({"concern": "workspace"}),
            )
            .expect("ambiguous target state after rejected authoring");
        scenario_assert_eq!(scenario, &after, before);
        scenario
            .call_from_rejected(
                repository,
                "document_read",
                json!({
                    "selection": {"kind":"sections","items":[{
                        "source":{"kind":"revision","revision_path":"P01/V01"},
                        "locator":"01"
                    }]},
                    "limit":1
                }),
            )
            .expect("ambiguous target revision remains absent");
    }
    let actor_state_after = scenario
        .call_rejected(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("ambiguous resolution leaves actor P01 unstarted")
        .structured_tool_failure()
        .expect("structured unchanged actor P01 failure")
        .clone();
    scenario_assert_eq!(scenario, actor_state_after, ambiguous_failure.clone());
    scenario_assert_eq!(
        scenario,
        actor_state_before.get("code").and_then(Value::as_str),
        Some("coordination_rejected")
    );
    scenario.finish().expect("same-path ambiguity cleanup");
}

fn run_fast_execution_binding_replay_and_rebootstrap_staleness() {
    let mut scenario = LifecycleScenario::new("fast-execution-binding-replay", FAST_COMMAND)
        .expect("execution-binding replay scenario");
    let actor_project = scenario
        .create_project("P01", "Execution Workspace")
        .expect("execution workspace P01");
    let actor_workspace = actor_project
        .pointer("/structuredContent/actor_workspace")
        .and_then(Value::as_str)
        .expect("execution workspace provenance")
        .to_owned();
    let owner_repository = scenario
        .add_repository("execution-binding-owner")
        .expect("owner repository fixture");
    let owner_project = scenario
        .create_project_from(&owner_repository, "P01", "Owned Foreign Project")
        .expect("owner workspace P01");
    let owner_workspace = owner_project
        .pointer("/structuredContent/target_workspace")
        .and_then(Value::as_str)
        .expect("owner workspace provenance")
        .to_owned();
    scenario_assert!(scenario, actor_workspace != owner_workspace);

    let started = scenario
        .call_from(
            &owner_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": actor_workspace
            }),
        )
        .expect("owner-selected execution start");
    assert_start_result(&started, "P01", 1).expect("Git-inert owner start result");
    scenario
        .restart()
        .expect("execution binding survives first reopen");

    let checkout = scenario
        .call("coordinator_next", json!({"path": "P01"}))
        .expect("executor performs deferred checkout");
    scenario_assert_eq!(
        scenario,
        checkout
            .pointer("/structuredContent/repository/worktree_root")
            .and_then(Value::as_str),
        scenario.repository().to_str()
    );
    scenario_assert!(
        scenario,
        checkout
            .pointer("/structuredContent/context_digest")
            .and_then(Value::as_str)
            .is_some()
    );

    let purge_preview = scenario
        .call("admin_purge", json!({"path": "P01"}))
        .expect("execution workspace purge preview");
    let confirmation = purge_preview
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .expect("execution workspace purge confirmation")
        .to_owned();
    scenario
        .call(
            "admin_purge",
            json!({"path": "P01", "confirmation": confirmation}),
        )
        .expect("execution workspace purge");
    let replacement = scenario
        .create_project("P01", "Replacement Execution Workspace")
        .expect("execution workspace rebootstrap");
    scenario_assert_eq!(
        scenario,
        replacement
            .pointer("/structuredContent/actor_workspace")
            .and_then(Value::as_str),
        Some(actor_workspace.as_str())
    );

    let stale_status = scenario
        .call_rejected(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("stale foreign binding blocks local status fallback");
    assert_execution_binding_failure(
        stale_status
            .structured_tool_failure()
            .expect("structured stale status"),
        "stale_workspace",
        true,
        "P01",
        Some(&actor_workspace),
        Some(&owner_workspace),
    )
    .expect("stale foreign status fields");
    let stale_checkout = scenario
        .call_rejected("coordinator_next", json!({"path": "P01"}))
        .expect("stale foreign binding blocks checkout");
    assert_execution_binding_failure(
        stale_checkout
            .structured_tool_failure()
            .expect("structured stale checkout"),
        "stale_workspace",
        true,
        "P01",
        Some(&actor_workspace),
        Some(&owner_workspace),
    )
    .expect("stale foreign checkout fields");
    let stale_start = scenario
        .call_from_rejected(
            &owner_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": actor_workspace
            }),
        )
        .expect("repeated start rejects replacement execution incarnation");
    assert_execution_binding_failure(
        stale_start
            .structured_tool_failure()
            .expect("structured stale repeated start"),
        "stale_workspace",
        true,
        "P01",
        Some(&actor_workspace),
        Some(&owner_workspace),
    )
    .expect("stale repeated start fields");

    scenario
        .restart()
        .expect("legitimate execution staleness remains replayable");
    let reopened_stale = scenario
        .call_rejected(
            "document_search",
            json!({
                "basis":{"kind":"drafts","scope":"P01"},
                "scope":"P01",
                "query":{"kind":"literal","value":""},
                "fields":["title"],
                "section_kinds":null,
                "archived":"exclude",
                "limit":1
            }),
        )
        .expect("reopened stale binding still blocks local fallback");
    assert_execution_binding_failure(
        reopened_stale
            .structured_tool_failure()
            .expect("structured reopened stale binding"),
        "stale_workspace",
        true,
        "P01",
        Some(&actor_workspace),
        Some(&owner_workspace),
    )
    .expect("reopened stale binding fields");
    scenario
        .finish()
        .expect("execution-binding replay scenario cleanup");
}

fn run_fast_git_inert_start_and_checkout_rollback() {
    let mut scenario = LifecycleScenario::new("fast-git-inert-start", FAST_COMMAND)
        .expect("Git-inert start scenario");
    let owner_project = scenario
        .create_project("P01", "Git-Inert Owner")
        .expect("Git-inert owner project");
    let owner_workspace = owner_project
        .pointer("/structuredContent/target_workspace")
        .and_then(Value::as_str)
        .expect("Git-inert owner provenance")
        .to_owned();
    let executor_repository = scenario
        .add_repository("git-inert-executor")
        .expect("Git-inert executor repository");
    let executor_project = scenario
        .create_project_from(&executor_repository, "P01", "Git-Inert Executor")
        .expect("Git-inert executor project");
    let executor_workspace = executor_project
        .pointer("/structuredContent/target_workspace")
        .and_then(Value::as_str)
        .expect("Git-inert executor provenance")
        .to_owned();
    scenario_assert!(scenario, owner_workspace != executor_workspace);

    scenario
        .commit_implementation(
            Path::new(".surgeist/checks.json"),
            "{invalid-owner-policy",
            "invalidate owner policy",
        )
        .expect("invalid owner policy commit");
    scenario
        .commit_implementation_from(
            &executor_repository,
            Path::new(".surgeist/checks.json"),
            "{invalid-executor-policy",
            "invalidate executor policy",
        )
        .expect("invalid executor policy commit");

    let started = scenario
        .call(
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": executor_workspace
            }),
        )
        .expect("start ignores owner and executor policy");
    assert_start_result(&started, "P01", 1).expect("Git-inert start response");
    let pending_before = scenario
        .call_from(
            &executor_repository,
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("pending foreign lifecycle before failed checkout");
    scenario_assert_eq!(
        scenario,
        current_action(&scenario, &pending_before, "P01", "author")
            .expect("pending author before failed checkout")
            .state,
        "pending"
    );
    let failed_checkout = scenario
        .call_from_error(
            &executor_repository,
            "coordinator_next",
            json!({"path": "P01"}),
        )
        .expect("invalid executor policy rejects checkout");
    scenario_assert_eq!(scenario, failed_checkout.class, FailureClass::McpTool);
    let pending_after = scenario
        .call_from(
            &executor_repository,
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("pending foreign lifecycle after failed checkout");
    scenario_assert_eq!(scenario, pending_after, pending_before);

    scenario
        .commit_implementation_from(
            &executor_repository,
            Path::new(".surgeist/checks.json"),
            include_str!("../../.surgeist/checks.json"),
            "repair executor policy",
        )
        .expect("valid executor policy commit");
    let checkout = scenario
        .call_from(
            &executor_repository,
            "coordinator_next",
            json!({"path": "P01"}),
        )
        .expect("repaired executor performs residue-free checkout");
    scenario_assert_eq!(
        scenario,
        checkout
            .pointer("/structuredContent/repository/worktree_root")
            .and_then(Value::as_str),
        executor_repository.to_str()
    );
    scenario_assert!(
        scenario,
        checkout
            .pointer("/structuredContent/context_digest")
            .and_then(Value::as_str)
            .is_some()
    );
    scenario.finish().expect("Git-inert start scenario cleanup");
}

fn run_fast_authorized_cross_workspace_actor_target() {
    run_fast_checked_out_local_authority_is_preempted_by_foreign_bindings();
    run_fast_unbound_same_workspace_edit_and_revision_remain_local();
    run_fast_same_path_cross_workspace_ambiguity_is_rejected();
    run_fast_execution_binding_replay_and_rebootstrap_staleness();
    run_fast_git_inert_start_and_checkout_rollback();
    let mut scenario = LifecycleScenario::new("fast-same-path-cross-workspace", FAST_COMMAND)
        .expect("same-path cross-workspace scenario");
    let actor_project = scenario
        .create_project("P01", "Actor Workspace")
        .expect("actor workspace P01");
    let actor_workspace = actor_project
        .pointer("/structuredContent/actor_workspace")
        .and_then(Value::as_str)
        .expect("actor workspace provenance")
        .to_owned();
    assert_exact_create_result(
        &actor_project,
        "P01",
        "project",
        1,
        &actor_workspace,
        &actor_workspace,
    )
    .expect("exact actor P01 create result");
    let actor_state_before = scenario
        .call_rejected(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("unstarted actor P01 status rejection")
        .structured_tool_failure()
        .expect("structured unstarted actor P01 failure")
        .clone();
    let target_repository = scenario
        .add_repository("cross-workspace-target")
        .expect("target repository fixture");
    let target_project = scenario
        .create_project_from(&target_repository, "P01", "Target Workspace First Project")
        .expect("target workspace P01");
    let target_workspace = target_project
        .pointer("/structuredContent/target_workspace")
        .and_then(Value::as_str)
        .expect("target workspace provenance")
        .to_owned();
    scenario_assert!(scenario, actor_workspace != target_workspace);
    assert_exact_create_result(
        &target_project,
        "P01",
        "project",
        1,
        &target_workspace,
        &target_workspace,
    )
    .expect("exact target P01 create result");
    scenario
        .create_project_from(&target_repository, "P02", "Target Workspace Second Project")
        .expect("target workspace P02");
    let inactive_repository = scenario
        .add_repository("inactive-execution-workspace")
        .expect("inactive execution repository");
    let inactive_project = scenario
        .create_project_from(&inactive_repository, "P01", "Inactive Execution Workspace")
        .expect("inactive execution project");
    let inactive_workspace = inactive_project
        .pointer("/structuredContent/target_workspace")
        .and_then(Value::as_str)
        .expect("inactive execution provenance")
        .to_owned();
    scenario_assert!(scenario, inactive_workspace != actor_workspace);
    scenario_assert!(scenario, inactive_workspace != target_workspace);
    let inactive_preview = scenario
        .call_from(&inactive_repository, "admin_purge", json!({"path": "P01"}))
        .expect("inactive execution purge preview");
    let inactive_confirmation = inactive_preview
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .expect("inactive execution purge confirmation")
        .to_owned();
    scenario
        .call_from(
            &inactive_repository,
            "admin_purge",
            json!({"path": "P01", "confirmation": inactive_confirmation}),
        )
        .expect("inactive execution workspace purge");

    let wrong_type = scenario
        .call_from_error(
            &target_repository,
            "coordinator_start",
            json!({"path": "P02", "execution_workspace": 7}),
        )
        .expect("wrong execution-workspace type rejection");
    scenario_assert_eq!(scenario, wrong_type.class, FailureClass::McpTool);
    scenario_assert_eq!(
        scenario,
        wrong_type
            .response
            .as_ref()
            .and_then(|response| response.get("isError"))
            .and_then(Value::as_bool),
        Some(true)
    );
    scenario_assert!(
        scenario,
        wrong_type
            .response
            .as_ref()
            .is_some_and(|response| response.get("structuredContent").is_none())
    );
    scenario_assert!(
        scenario,
        wrong_type
            .response
            .as_ref()
            .and_then(|response| response.pointer("/content/0/text"))
            .and_then(Value::as_str)
            .is_some_and(|diagnostic| {
                diagnostic.contains("failed to deserialize parameters")
                    && diagnostic.contains("expected a string")
            })
    );

    let malformed = scenario
        .call_from_rejected(
            &target_repository,
            "coordinator_start",
            json!({"path": "P02", "execution_workspace": "actor-display-label"}),
        )
        .expect("noncanonical execution provenance rejection");
    assert_execution_binding_failure(
        malformed
            .structured_tool_failure()
            .expect("structured malformed execution provenance"),
        "invalid_input",
        false,
        "P02",
        None,
        Some(&target_workspace),
    )
    .expect("malformed execution provenance fields");

    let unknown_workspace = format!("repo-sha256:{}", "0".repeat(64));
    scenario_assert!(scenario, unknown_workspace != actor_workspace);
    scenario_assert!(scenario, unknown_workspace != target_workspace);
    let unknown = scenario
        .call_from_rejected(
            &target_repository,
            "coordinator_start",
            json!({"path": "P02", "execution_workspace": unknown_workspace}),
        )
        .expect("unknown execution provenance rejection");
    assert_execution_binding_failure(
        unknown
            .structured_tool_failure()
            .expect("structured unknown execution provenance"),
        "stale_workspace",
        true,
        "P02",
        None,
        Some(&target_workspace),
    )
    .expect("unknown execution provenance fields");
    let inactive = scenario
        .call_from_rejected(
            &target_repository,
            "coordinator_start",
            json!({"path": "P02", "execution_workspace": inactive_workspace}),
        )
        .expect("inactive execution provenance rejection");
    assert_execution_binding_failure(
        inactive
            .structured_tool_failure()
            .expect("structured inactive execution provenance"),
        "stale_workspace",
        true,
        "P02",
        None,
        Some(&target_workspace),
    )
    .expect("inactive execution provenance fields");

    let non_owner = scenario
        .call_rejected(
            "coordinator_start",
            json!({"path": "P02", "execution_workspace": actor_workspace}),
        )
        .expect("non-owner start rejection");
    assert_execution_binding_failure(
        non_owner
            .structured_tool_failure()
            .expect("structured non-owner start"),
        "authorization_denied",
        false,
        "P02",
        Some(&actor_workspace),
        None,
    )
    .expect("non-owner start fields");

    let owner_local_start = scenario
        .call_from(
            &target_repository,
            "coordinator_start",
            json!({"path": "P02", "execution_workspace": null}),
        )
        .expect("explicit null owner execution start");
    assert_start_result(&owner_local_start, "P02", 2).expect("owner-local start result");
    let owner_local_repeat = scenario
        .call_from(
            &target_repository,
            "coordinator_start",
            json!({"path": "P02"}),
        )
        .expect("omitted owner execution start retry");
    scenario_assert_eq!(
        scenario,
        owner_local_repeat.get("structuredContent"),
        owner_local_start.get("structuredContent")
    );

    let started = scenario
        .call_from(
            &target_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": actor_workspace
            }),
        )
        .expect("owner-selected cross-workspace project start through MCP");
    assert_start_result(&started, "P01", 2).expect("foreign start result");
    let repeated = scenario
        .call_from(
            &target_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": actor_workspace
            }),
        )
        .expect("exact owner-selected start retry");
    scenario_assert_eq!(
        scenario,
        repeated.get("structuredContent"),
        started.get("structuredContent")
    );

    let changed_active = scenario
        .call_from_rejected(
            &target_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": target_workspace
            }),
        )
        .expect("changed active execution provenance rejection");
    assert_execution_binding_failure(
        changed_active
            .structured_tool_failure()
            .expect("structured changed active execution provenance"),
        "coordination_rejected",
        false,
        "P01",
        Some(&target_workspace),
        Some(&target_workspace),
    )
    .expect("changed active execution provenance fields");
    let changed_unknown = scenario
        .call_from_rejected(
            &target_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": unknown_workspace
            }),
        )
        .expect("changed unknown execution provenance rejection");
    assert_execution_binding_failure(
        changed_unknown
            .structured_tool_failure()
            .expect("structured changed unknown execution provenance"),
        "coordination_rejected",
        false,
        "P01",
        None,
        Some(&target_workspace),
    )
    .expect("changed unknown execution provenance fields");
    let changed_inactive = scenario
        .call_from_rejected(
            &target_repository,
            "coordinator_start",
            json!({
                "path": "P01",
                "execution_workspace": inactive_workspace
            }),
        )
        .expect("changed inactive execution provenance rejection");
    assert_execution_binding_failure(
        changed_inactive
            .structured_tool_failure()
            .expect("structured changed inactive execution provenance"),
        "coordination_rejected",
        false,
        "P01",
        None,
        Some(&target_workspace),
    )
    .expect("changed inactive execution provenance fields");

    scenario
        .restart()
        .expect("owner-selected execution binding survives reopen");
    let author = scenario
        .next("P01")
        .expect("cross-workspace coordinator checkout");
    assert_action(
        &scenario,
        &author,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    let prompt = scenario
        .prompt(&author)
        .expect("cross-workspace coordinator prompt");
    let creation = super::lifecycle::prompt_operation(&prompt, "coordinator_create")
        .expect("cross-workspace coordinator_create operation");
    scenario_assert_eq!(
        scenario,
        creation.get("target_workspace").and_then(Value::as_str),
        Some(target_workspace.as_str())
    );
    let authorization = creation
        .get("authorization")
        .cloned()
        .expect("cross-workspace authorization");
    let target_cursor = creation
        .get("expected_workspace_cursor")
        .and_then(Value::as_u64)
        .expect("cross-workspace target cursor");
    scenario_assert_eq!(scenario, target_cursor, 2);

    let created = scenario
        .call(
            "coordinator_create",
            json!({
                "parent": "P01",
                "title": "Cross Workspace Initiative",
                "expected_workspace_cursor": target_cursor,
                "authorization": authorization
            }),
        )
        .expect("authorized cross-workspace create");
    let result = created
        .get("structuredContent")
        .and_then(Value::as_object)
        .expect("cross-workspace create result");
    scenario_assert_eq!(
        scenario,
        result.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "actor_workspace",
            "kind",
            "path",
            "target_workspace",
            "workspace_cursor"
        ])
    );
    scenario_assert_eq!(
        scenario,
        result.get("path").and_then(Value::as_str),
        Some("P01/I01")
    );
    scenario_assert_eq!(
        scenario,
        result.get("workspace_cursor").and_then(Value::as_u64),
        Some(3)
    );
    scenario_assert_eq!(
        scenario,
        result.get("actor_workspace").and_then(Value::as_str),
        Some(actor_workspace.as_str())
    );
    scenario_assert_eq!(
        scenario,
        result.get("target_workspace").and_then(Value::as_str),
        Some(target_workspace.as_str())
    );
    assert_exact_create_result(
        &created,
        "P01/I01",
        "initiative",
        3,
        &actor_workspace,
        &target_workspace,
    )
    .expect("exact cross-workspace child create result");

    let edited = scenario
        .call(
            "coordinator_edit",
            json!({
                "path": "P01",
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 1,
                    "heading": "Objective",
                    "body": "Author only the bound target workspace.",
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )
        .expect("bound cross-workspace edit");
    scenario_assert_eq!(
        scenario,
        edited
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64),
        Some(3)
    );
    let published = scenario
        .call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": "P01",
                    "expected_generation": 1
                }
            }),
        )
        .expect("bound cross-workspace revision publication");
    scenario_assert_eq!(
        scenario,
        published
            .pointer("/structuredContent/workspace_cursor")
            .and_then(Value::as_u64),
        Some(3)
    );
    let revision_request = json!({
        "selection": {"kind":"sections","items":[{
            "source":{"kind":"revision","revision_path":"P01/V01"},
            "locator":"01"
        }]},
        "limit":1
    });
    let target_revision = scenario
        .call_from(
            &target_repository,
            "document_read",
            revision_request.clone(),
        )
        .expect("bound target revision");
    scenario_assert!(
        scenario,
        response_text(&scenario, &target_revision, "target revision")
            .expect("target revision text")
            .contains("Author only the bound target workspace.")
    );
    let actor_revision_after = scenario
        .call("document_read", revision_request)
        .expect("executor resolves the foreign revision");
    scenario_assert_eq!(scenario, actor_revision_after, target_revision);

    let actor_status = scenario
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("actor workspace status");
    scenario_assert_eq!(
        scenario,
        actor_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(1)
    );
    let actor_state_after = scenario
        .call(
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("executor resolves the foreign lifecycle");
    let target_status = scenario
        .call_from(
            &target_repository,
            "coordinator_status",
            json!({"concern": "scope", "path": "P01"}),
        )
        .expect("target workspace status");
    scenario_assert_eq!(
        scenario,
        target_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(3)
    );
    scenario_assert_eq!(
        scenario,
        target_status
            .pointer("/structuredContent/scope/scope")
            .and_then(Value::as_str),
        Some("P01")
    );
    scenario_assert_eq!(scenario, actor_state_after, target_status);
    assert_exact_create_result(
        &created,
        "P01/I01",
        "initiative",
        3,
        &actor_workspace,
        &target_workspace,
    )
    .expect("exact cross-workspace child create result");
    scenario_assert_eq!(
        scenario,
        actor_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(1)
    );
    scenario_assert_eq!(
        scenario,
        target_status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64),
        Some(3)
    );
    scenario_assert_eq!(
        scenario,
        actor_state_before.get("code").and_then(Value::as_str),
        Some("coordination_rejected")
    );
    scenario_assert_eq!(scenario, actor_state_after, target_status);
    scenario_assert_eq!(scenario, actor_revision_after, target_revision);
    scenario.finish().expect("cross-workspace scenario cleanup");
}

pub(crate) fn run_comprehensive() {
    run_named_tier(RunnerTier::Comprehensive);
}

pub(crate) fn run_stress() {
    run_named_tier(RunnerTier::Stress);
}

fn run_stress_imperative_overlay() {
    const PROCESS_COUNT: usize = 17;

    let metrics = ScenarioMetrics::new();
    let fixture = ScenarioFixture::new("stress-seventeen-processes", metrics.clone())
        .unwrap_or_else(|error| panic!("{error}\nrerun: {STRESS_COMMAND}"));
    let metadata = fixture.caller_metadata();
    let mut processes = Vec::with_capacity(PROCESS_COUNT);
    for index in 0..PROCESS_COUNT {
        let process = McpProcess::spawn(&fixture).unwrap_or_else(|error| {
            panic!(
                "stress process {index} failed to spawn: {error}\n{}\nrerun: {STRESS_COMMAND}",
                metrics.report("stress-seventeen-processes")
            )
        });
        process.client().discover().unwrap_or_else(|error| {
            panic!(
                "stress process {index} failed to discover: {error}\n{}\nrerun: {STRESS_COMMAND}",
                metrics.report("stress-seventeen-processes")
            )
        });
        processes.push(process);
    }
    processes[0]
        .client()
        .call_tool(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": null,
                "title": "Seventeen Process Stress",
                "expected_workspace_cursor": 0,
                "authorization": null
            }),
            Some(metadata.clone()),
        )
        .unwrap_or_else(|error| {
            panic!(
                "stress project creation failed: {error}\n{}\nrerun: {STRESS_COMMAND}",
                metrics.report("stress-seventeen-processes")
            )
        });

    let mut start_threads = Vec::with_capacity(PROCESS_COUNT);
    for process in &processes {
        let client = process.client();
        let metadata = metadata.clone();
        start_threads.push(std::thread::spawn(move || {
            client.call_tool("coordinator_start", json!({"path": "P01"}), Some(metadata))
        }));
    }
    let mut accepted_cursors = BTreeSet::new();
    let mut accepted_count = 0_usize;
    for thread in start_threads {
        match thread.join().expect("stress coordinator_start thread") {
            Ok(result) => {
                accepted_count += 1;
                let cursor = result
                    .pointer("/structuredContent/workspace_cursor")
                    .and_then(Value::as_u64)
                    .unwrap_or_else(|| {
                        panic!(
                            "stress coordinator_start omitted cursor: {result}\n{}\nrerun: {STRESS_COMMAND}",
                            metrics.report("stress-seventeen-processes")
                        )
                    });
                accepted_cursors.insert(cursor);
            }
            Err(error) if error.class == FailureClass::McpTool => {
                error.structured_tool_failure().unwrap_or_else(|detail| {
                    panic!(
                        "{detail}\n{}\nrerun: {STRESS_COMMAND}",
                        metrics.report("stress-seventeen-processes")
                    )
                });
            }
            Err(error) => {
                panic!(
                    "stress coordinator_start failed outside the tool contract: {error}\n{}\nrerun: {STRESS_COMMAND}",
                    metrics.report("stress-seventeen-processes")
                );
            }
        }
    }
    assert!(
        accepted_count > 0,
        "no stress start was accepted\n{}\nrerun: {STRESS_COMMAND}",
        metrics.report("stress-seventeen-processes")
    );
    assert_eq!(
        accepted_cursors.len(),
        1,
        "idempotent stress starts produced multiple cursors: {accepted_cursors:?}\n{}\nrerun: {STRESS_COMMAND}",
        metrics.report("stress-seventeen-processes")
    );

    let mut dashboard_bindings = BTreeSet::new();
    for (index, process) in processes.iter().enumerate() {
        let client = process.client();
        let status = client
            .call_tool(
                "coordinator_status",
                json!({"concern": "scope", "path": "P01"}),
                Some(metadata.clone()),
            )
            .unwrap_or_else(|error| {
                panic!(
                    "stress process {index} status failed: {error}\n{}\nrerun: {STRESS_COMMAND}",
                    metrics.report("stress-seventeen-processes")
                )
            });
        assert!(
            status
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with("P01 stage=authored_planning ")),
            "stress process {index} observed divergent state: {status}\n{}\nrerun: {STRESS_COMMAND}",
            metrics.report("stress-seventeen-processes")
        );
        let dashboard = client
            .call_tool(
                "dashboard_open",
                json!({"path": "P01"}),
                Some(metadata.clone()),
            )
            .unwrap_or_else(|error| {
                panic!(
                    "stress process {index} dashboard read failed: {error}\n{}\nrerun: {STRESS_COMMAND}",
                    metrics.report("stress-seventeen-processes")
                )
            });
        let binding = dashboard
            .pointer("/structuredContent/dashboard/binding")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "stress process {index} dashboard omitted binding: {dashboard}\n{}\nrerun: {STRESS_COMMAND}",
                    metrics.report("stress-seventeen-processes")
                )
            });
        dashboard_bindings.insert(binding.to_owned());
    }
    assert_eq!(
        dashboard_bindings.len(),
        1,
        "stress processes observed multiple dashboard leaders: {dashboard_bindings:?}\n{}\nrerun: {STRESS_COMMAND}",
        metrics.report("stress-seventeen-processes")
    );

    while let Some(process) = processes.pop() {
        process.close().unwrap_or_else(|error| {
            panic!(
                "stress process failed to close: {error}\n{}\nrerun: {STRESS_COMMAND}",
                metrics.report("stress-seventeen-processes")
            )
        });
    }
    let root = fixture.cleanup().unwrap_or_else(|error| {
        panic!(
            "{error}\n{}\nrerun: {STRESS_COMMAND}",
            metrics.report("stress-seventeen-processes")
        )
    });
    assert!(
        !root.exists(),
        "stress fixture remained at {}\n{}\nrerun: {STRESS_COMMAND}",
        root.display(),
        metrics.report("stress-seventeen-processes")
    );
    let snapshot = metrics.snapshot();
    assert_eq!(snapshot.process_total, PROCESS_COUNT as u64);
    assert_eq!(snapshot.process_peak, PROCESS_COUNT as u64);
    assert_eq!(snapshot.process_live, 0);
    eprintln!("{}", metrics.report("stress-seventeen-processes"));
}

// Migration map: `legacy-comprehensive-topology` retains its two-repository
// isolation invariant using only concise v8 status plus the real authored
// documents in each repository.
fn run_comprehensive_repository_topology_is_isolated() {
    let mut first = LifecycleScenario::new("topology-first", TOPOLOGY_COMMAND)
        .expect("first topology scenario");
    let mut second = LifecycleScenario::new("topology-second", TOPOLOGY_COMMAND)
        .expect("second topology scenario");
    let first_assignment = first
        .start("P01", "First Repository Project")
        .expect("first P01 checkout");
    let second_assignment = second
        .start("P01", "Second Repository Project")
        .expect("second P01 checkout");
    assert_action(
        &first,
        &first_assignment,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    assert_action(
        &second,
        &second_assignment,
        "P01",
        "coordinator",
        "author",
        "authored_planning",
    );
    first
        .insert_objective("P01", "First repository state.")
        .expect("first repository objective");
    second
        .insert_objective("P01", "Second repository state.")
        .expect("second repository objective");

    let first_status = first
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("first repository status");
    let second_status = second
        .call("coordinator_status", json!({"concern": "workspace"}))
        .expect("second repository status");
    assert_exact_concise_status(
        &first,
        &first_status,
        "registered=true allocation_cursor=1 projects=1",
    );
    assert_exact_concise_status(
        &second,
        &second_status,
        "registered=true allocation_cursor=1 projects=1",
    );
    let first_document =
        unique_draft_body(&mut first, "P01", "First repository state.").expect("first P01 body");
    let second_document =
        unique_draft_body(&mut second, "P01", "Second repository state.").expect("second P01 body");
    scenario_assert_eq!(first, first_document, "First repository state.");
    scenario_assert_eq!(second, second_document, "Second repository state.");

    let first_returned = first
        .submit(&first_assignment, "returned")
        .expect("first returned receipt");
    let second_returned = second
        .submit(&second_assignment, "returned")
        .expect("second returned receipt");
    assert_exact_submission_receipt(&first, &first_returned, "returned_assignment");
    assert_exact_submission_receipt(&second, &second_returned, "returned_assignment");
    first.finish().expect("first topology cleanup");
    second.finish().expect("second topology cleanup");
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
        let generation = if task_count > 1 && path.ends_with("/S01") {
            2
        } else {
            1
        };
        scenario.publish_revision(&path, generation)?;
    }
    scenario.publish_snapshot(project, &revision_paths(project, task_count, 1))
}

fn assert_public_rejection_contract(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let invalid_path = "not-a-canonical-path";
    let mut domain_rejections = BTreeMap::from([
        (
            "admin_correct",
            json!({
                "correction": {
                    "operation": "release_reservation",
                    "path": invalid_path,
                    "generation": 1,
                    "reason": "conformance rejection"
                }
            }),
        ),
        (
            "admin_import",
            json!({
                "project_folder": "../outside-repository",
                "expected_workspace_cursor": 1
            }),
        ),
        ("admin_purge", json!({"path": invalid_path})),
        (
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": invalid_path,
                "title": "Rejected child",
                "expected_workspace_cursor": 1,
                "authorization": null
            }),
        ),
        (
            "issue_create",
            json!({
                "expected_issue_cursor": 0,
                "rows": [{
                    "path": invalid_path,
                    "title": "Rejected issue",
                    "body": "Reject a non-canonical attachment path.",
                    "priority": "normal",
                    "labels": [],
                    "attributes": {},
                    "references": []
                }]
            }),
        ),
        (
            "coordinator_edit",
            json!({
                "path": invalid_path,
                "expected_generation": 0,
                "document_operations": [],
                "dependency_operations": []
            }),
        ),
        (
            "coordinator_generate",
            json!({"path": invalid_path, "mode": "preview"}),
        ),
        (
            "coordinator_next",
            json!({"mode": "inspect", "scope": invalid_path}),
        ),
        (
            "coordinator_prompt",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64))
            }),
        ),
        (
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": invalid_path,
                    "expected_generation": 0
                }
            }),
        ),
        (
            "coordinator_reopen",
            json!({
                "path": invalid_path,
                "expected_generation": 0,
                "reason": "reject non-canonical reopen scope"
            }),
        ),
        ("coordinator_start", json!({"path": invalid_path})),
        (
            "coordinator_status",
            json!({"concern": "scope", "path": invalid_path}),
        ),
        (
            "coordinator_submit",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64)),
                "outcome": {"disposition": "completed"}
            }),
        ),
        (
            "coordinator_verify",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64))
            }),
        ),
        ("dashboard_open", json!({"path": invalid_path})),
        (
            "document_read",
            json!({
                "selection": {
                    "kind": "outline",
                    "source": {"kind": "revision", "revision_path": invalid_path}
                },
                "limit": 1
            }),
        ),
        (
            "document_search",
            json!({
                "basis": {"kind": "drafts", "scope": invalid_path},
                "scope": invalid_path,
                "query": {"kind": "literal", "value": "objective"},
                "fields": ["heading"],
                "section_kinds": null,
                "archived": "exclude",
                "limit": 1
            }),
        ),
        (
            "git_evidence",
            json!({"path": invalid_path, "aggregation": "direct"}),
        ),
        (
            "issue_read",
            json!({
                "issue_id": "018f0000-0000-7000-8000-000000000000",
                "limit": 1
            }),
        ),
        (
            "issue_search",
            json!({
                "scope": invalid_path,
                "include_descendants": false,
                "sort": "updated_desc",
                "limit": 1
            }),
        ),
        (
            "issue_update",
            json!({
                "expected_issue_cursor": 0,
                "rows": [{
                    "issue_id": "018f0000-0000-7000-8000-000000000000",
                    "expected_revision": 1,
                    "actions": [{"action": "comment", "body": "Rejected unknown issue"}]
                }]
            }),
        ),
        (
            "reviewer_prompt",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64))
            }),
        ),
        (
            "reviewer_verify",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64))
            }),
        ),
        (
            "worker_prompt",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64))
            }),
        ),
        (
            "worker_verify",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": format!("sha256:{}", "0".repeat(64))
            }),
        ),
    ]);
    let mut covered = BTreeSet::new();
    for expected in EXPECTED_TOOLS {
        let tool = expected.name;
        if tool == "commit_validate" {
            let invalid_commit = scenario.call(
                "commit_validate",
                json!({"message": "not a commit message"}),
            )?;
            assert_single_text_result(scenario, &invalid_commit, "commit_validate rejection");
            let text = response_text(scenario, &invalid_commit, "commit_validate rejection")?;
            if !text.starts_with("invalid\n") || text.lines().count() < 2 {
                return Err(scenario.decorate(format!(
                    "commit_validate did not reject invalid input: {invalid_commit}"
                )));
            }
            covered.insert(tool);
            continue;
        }
        if tool == "tool_help" {
            let unknown_help =
                scenario.call_error("tool_help", json!({"tool": "not_registered"}))?;
            match unknown_help.class {
                FailureClass::JsonRpc => {
                    if unknown_help
                        .response
                        .as_ref()
                        .and_then(|response| response.pointer("/error/code"))
                        .and_then(Value::as_i64)
                        != Some(-32602)
                    {
                        return Err(scenario.decorate(format!(
                            "tool_help invalid enum lacked stable invalid-params code: {:?}",
                            unknown_help.response
                        )));
                    }
                }
                FailureClass::McpTool => {
                    let response = unknown_help.response.as_ref().ok_or_else(|| {
                        scenario.decorate("tool_help rejection omitted its MCP result")
                    })?;
                    if response.get("isError").and_then(Value::as_bool) != Some(true)
                        || response.get("structuredContent").is_some()
                        || response
                            .get("content")
                            .and_then(Value::as_array)
                            .map(Vec::len)
                            != Some(1)
                        || response
                            .pointer("/content/0/text")
                            .and_then(Value::as_str)
                            .is_none_or(str::is_empty)
                    {
                        return Err(scenario.decorate(format!(
                            "tool_help schema rejection lacked stable MCP error framing: {response}"
                        )));
                    }
                }
                class => {
                    return Err(scenario.decorate(format!(
                        "tool_help invalid enum failed as unexpected class {class:?}"
                    )));
                }
            }
            covered.insert(tool);
            continue;
        }
        let arguments = domain_rejections
            .remove(tool)
            .ok_or_else(|| scenario.decorate(format!("missing raw trace for {tool}")))?;
        if arguments.get("format").is_some() || arguments.get("summary").is_some() {
            return Err(scenario.decorate(format!(
                "final_standalone_contract_uses_every_registered_tool_once: {tool} retained a removed presentation selector in its raw trace: {arguments}"
            )));
        }
        let error = scenario.call_rejected(tool, arguments)?;
        let failure = error
            .structured_tool_failure()
            .map_err(|error| scenario.decorate(error))?;
        if failure.get("retryable").and_then(Value::as_bool) != Some(false) {
            return Err(scenario.decorate(format!(
                "{tool} invalid-input rejection was unexpectedly retryable: {failure}"
            )));
        }
        covered.insert(tool);
    }
    if !domain_rejections.is_empty() {
        return Err(scenario.decorate(format!(
            "raw trace contains unregistered tools: {:?}",
            domain_rejections.keys().collect::<Vec<_>>()
        )));
    }

    let expected = EXPECTED_TOOLS
        .iter()
        .map(|tool| tool.name)
        .collect::<BTreeSet<_>>();
    if covered != expected {
        return Err(scenario.decorate(format!(
            "rejection coverage drift: expected {expected:?}, covered {covered:?}"
        )));
    }
    Ok(())
}

fn run_final_standalone_contract() {
    final_standalone_contract_uses_every_registered_tool_once()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
    raw_requests_reject_all_removed_presentation_selectors()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
    authenticated_followers_match_direct_results_and_cleanup()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
    run_concise_document_evidence_transport();
    run_atomic_issue_log_transport();
    super::structured_planning_review_transport::run()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
    super::selectable_multilevel_review_transport::run()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
    super::reviewed_sequence_transport::run()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
    super::direct_reopen_transport::run()
        .unwrap_or_else(|error| panic!("{error}\nrerun: {FINAL_STANDALONE_COMMAND}"));
}

fn final_standalone_contract_uses_every_registered_tool_once() -> Result<(), String> {
    let mut scenario =
        LifecycleScenario::new("final-standalone-contract", FINAL_STANDALONE_COMMAND)?;
    let trace_start = scenario.tool_call_sequence().len();
    assert_public_rejection_contract(&mut scenario)?;
    let observed = scenario.tool_call_sequence();
    let observed = &observed[trace_start..];
    let expected = EXPECTED_TOOLS
        .iter()
        .map(|tool| tool.name.to_owned())
        .collect::<Vec<_>>();
    if observed != expected {
        return Err(scenario.decorate(format!(
            "final_standalone_contract_uses_every_registered_tool_once: expected {expected:?}, observed {observed:?}"
        )));
    }
    scenario.finish()
}

fn raw_requests_reject_all_removed_presentation_selectors() -> Result<(), String> {
    let metrics = ScenarioMetrics::new();
    let fixture = ScenarioFixture::new("removed-presentation-selectors", metrics.clone())?;
    let process = McpProcess::spawn(&fixture).map_err(|error| error.to_string())?;
    process
        .client()
        .discover()
        .map_err(|error| error.to_string())?;
    let requests = [
        (
            "commit_validate",
            json!({"message":"fix(test): reject selector","format":"json"}),
        ),
        (
            "coordinator_generate",
            json!({"path":"P01","mode":"preview","format":"json"}),
        ),
        (
            "coordinator_prompt",
            json!({"path":"P01","generation":1,"context_digest":format!("sha256:{}", "0".repeat(64)),"format":"json"}),
        ),
        (
            "coordinator_status",
            json!({"concern":"workspace","format":"json"}),
        ),
        (
            "coordinator_verify",
            json!({"path":"P01","generation":1,"context_digest":format!("sha256:{}", "0".repeat(64)),"format":"json"}),
        ),
        ("dashboard_open", json!({"format":"json"})),
        (
            "document_read",
            json!({"selection":{"kind":"outline","source":{"kind":"revision","revision_path":"P01/V01"}},"format":"json"}),
        ),
        (
            "document_search",
            json!({"basis":{"kind":"explicit_revisions","revision_paths":["P01/V01"]},"scope":"P01","query":{"kind":"literal","value":"x"},"fields":["body"],"format":"json"}),
        ),
        (
            "git_evidence",
            json!({"path":"P01","aggregation":"direct","format":"json"}),
        ),
        (
            "reviewer_prompt",
            json!({"path":"P01","generation":1,"context_digest":format!("sha256:{}", "0".repeat(64)),"summary":true}),
        ),
        (
            "reviewer_verify",
            json!({"path":"P01","generation":1,"context_digest":format!("sha256:{}", "0".repeat(64)),"format":"json"}),
        ),
        (
            "tool_help",
            json!({"tool":"coordinator_next","summary":true}),
        ),
        (
            "worker_prompt",
            json!({"path":"P01","generation":1,"context_digest":format!("sha256:{}", "0".repeat(64)),"summary":true}),
        ),
        (
            "worker_verify",
            json!({"path":"P01","generation":1,"context_digest":format!("sha256:{}", "0".repeat(64)),"format":"json"}),
        ),
    ];
    for (index, (tool, arguments)) in requests.into_iter().enumerate() {
        let response = raw_request(
            &process.client(),
            json!({
                "jsonrpc": "2.0",
                "id": 1000 + index,
                "method": "tools/call",
                "params": {
                    "name": tool,
                    "arguments": arguments,
                    "_meta": raw_meta(None)
                }
            }),
        );
        let result = response.get("result").ok_or_else(|| {
            format!("raw_requests_reject_all_removed_presentation_selectors: {tool} returned no MCP result: {response}")
        })?;
        let text = result.pointer("/content/0/text").and_then(Value::as_str);
        let structured_rejection = result.get("structuredContent").is_some_and(|failure| {
            failure.get("code").and_then(Value::as_str) == Some("invalid_input")
                && failure.get("retryable").and_then(Value::as_bool) == Some(false)
                && failure
                    .get("message")
                    .and_then(Value::as_str)
                    .is_some_and(|message| !message.is_empty())
        });
        let protocol_rejection = result.get("structuredContent").is_none()
            && text.is_some_and(|text| text.contains("unknown field"));
        if result.get("isError").and_then(Value::as_bool) != Some(true)
            || !(structured_rejection || protocol_rejection)
        {
            return Err(format!(
                "raw_requests_reject_all_removed_presentation_selectors: {tool} reached workspace or domain state instead of rejecting its selector: {response}"
            ));
        }
    }
    process.close().map_err(|error| error.to_string())?;
    let root = fixture.cleanup()?;
    if root.exists() || metrics.snapshot().process_live != 0 {
        return Err(format!(
            "raw_requests_reject_all_removed_presentation_selectors: cleanup retained root={} live_processes={}",
            root.display(),
            metrics.snapshot().process_live
        ));
    }
    Ok(())
}

fn authenticated_followers_match_direct_results_and_cleanup() -> Result<(), String> {
    let mut scenario =
        LifecycleScenario::new("authenticated-follower-parity", FINAL_STANDALONE_COMMAND)?;
    scenario.install_strict_import_packet()?;
    scenario.call(
        "admin_import",
        json!({"project_folder":"plans/P01-imported-fixture","expected_workspace_cursor":0}),
    )?;
    scenario.call("coordinator_start", json!({"path":"P01"}))?;
    let follower = scenario.spawn_peer()?;
    for (tool, arguments) in [
        ("coordinator_status", json!({"concern":"workspace"})),
        (
            "coordinator_status",
            json!({"concern":"scope","path":"P01"}),
        ),
        (
            "commit_validate",
            json!({"message":"test(conformance): follower parity"}),
        ),
        ("dashboard_open", json!({"path":"P01"})),
    ] {
        let direct = scenario.call(tool, arguments.clone())?;
        let followed = scenario.peer_call(&follower, tool, arguments)?;
        if followed != direct {
            return Err(scenario.decorate(format!(
                "authenticated_followers_match_direct_results_and_cleanup: {tool} direct={direct} follower={followed}"
            )));
        }
    }
    follower
        .close()
        .map_err(|error| scenario.decorate(error.to_string()))?;
    scenario.finish()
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

fn complete_lifecycle_action(
    scenario: &mut LifecycleScenario,
    action: &Action,
    path: &str,
    role: &str,
    kind: &str,
    stage: &str,
) -> Result<(), String> {
    assert_action(scenario, action, path, role, kind, stage);
    scenario.prompt(action)?;
    scenario.verify(action)?;
    if action.action == "review" {
        scenario.submit(action, "accepted")?;
    } else {
        scenario.submit(action, "completed")?;
    }
    Ok(())
}

fn await_recorded_generation(
    scenario: &mut LifecycleScenario,
    peer: &McpProcess,
    project: &str,
) -> Result<Value, String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = scenario.peer_call(
            peer,
            "coordinator_status",
            json!({"concern": "scope", "path": project}),
        )?;
        if status
            .pointer("/structuredContent/scope/generated_operation/state")
            .and_then(Value::as_str)
            == Some("recorded")
        {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            return Err(scenario.decorate(format!(
                "generated operation was not publicly recorded before the readback deadline: {status}"
            )));
        }
        std::thread::park_timeout(Duration::from_millis(5));
    }
}

fn required_response_str<'a>(
    scenario: &LifecycleScenario,
    response: &'a Value,
    pointer: &str,
) -> Result<&'a str, String> {
    response
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or_else(|| {
            scenario.decorate(format!("response omitted string at {pointer}: {response}"))
        })
}

fn read_pair(
    scenario: &mut LifecycleScenario,
    tool: &str,
    arguments: Value,
    _expect_smaller: bool,
) -> Result<(String, Value), String> {
    let response = scenario.call(tool, arguments.clone())?;
    let repeated = scenario.call(tool, arguments)?;
    if response != repeated {
        return Err(scenario.decorate(format!("{tool} output changed across identical reads")));
    }
    let text = response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let structured = response
        .get("structuredContent")
        .cloned()
        .unwrap_or_else(|| response.clone());
    Ok((text.unwrap_or_else(|| structured.to_string()), structured))
}

fn read_pair_from(
    scenario: &mut LifecycleScenario,
    worktree: &Path,
    tool: &str,
    arguments: Value,
    _expect_smaller: bool,
) -> Result<(String, Value), String> {
    let response = scenario.call_from(worktree, tool, arguments.clone())?;
    let repeated = scenario.call_from(worktree, tool, arguments)?;
    if response != repeated {
        return Err(scenario.decorate(format!("{tool} output changed across identical reads")));
    }
    let text = response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let structured = response
        .get("structuredContent")
        .cloned()
        .unwrap_or_else(|| response.clone());
    Ok((text.unwrap_or_else(|| structured.to_string()), structured))
}

fn metadata_for_workspaces(worktrees: &[&Path]) -> Value {
    let mut workspaces = serde_json::Map::new();
    for worktree in worktrees {
        workspaces.insert(
            worktree.to_string_lossy().into_owned(),
            Value::Object(serde_json::Map::new()),
        );
    }
    json!({
        "x-codex-turn-metadata": {
            "workspace_kind": "project",
            "workspaces": workspaces
        }
    })
}

fn parentless_create_arguments(title: &str, cursor: u64) -> Value {
    json!({
        "parent": null,
        "title": title,
        "expected_workspace_cursor": cursor,
        "authorization": null
    })
}

fn assert_ambiguous_target_failure(
    failure: &Value,
    expected_path: &str,
    expected_actor: &str,
) -> Result<(), String> {
    if failure.get("code").and_then(Value::as_str) != Some("authorization_denied")
        || failure.get("path").and_then(Value::as_str) != Some(expected_path)
        || failure.get("actor_workspace").and_then(Value::as_str) != Some(expected_actor)
        || failure.get("target_workspace").is_some()
    {
        return Err(format!(
            "ambiguous target failure drift: expected path={expected_path} \
             actor={expected_actor} and no target, observed={failure}"
        ));
    }
    Ok(())
}

fn assert_execution_binding_failure(
    failure: &Value,
    expected_code: &str,
    expected_retryable: bool,
    expected_path: &str,
    expected_actor: Option<&str>,
    expected_target: Option<&str>,
) -> Result<(), String> {
    if failure.get("code").and_then(Value::as_str) != Some(expected_code)
        || failure.get("retryable").and_then(Value::as_bool) != Some(expected_retryable)
        || failure.get("path").and_then(Value::as_str) != Some(expected_path)
        || failure.get("actor_workspace").and_then(Value::as_str) != expected_actor
        || failure.get("target_workspace").and_then(Value::as_str) != expected_target
        || failure.get("expected_generation").is_some()
        || failure.get("observed_generation").is_some()
    {
        return Err(format!(
            "execution-binding failure drift: expected code={expected_code} \
             retryable={expected_retryable} path={expected_path} actor={expected_actor:?} \
             target={expected_target:?} and no generations, observed={failure}"
        ));
    }
    Ok(())
}

fn assert_start_result(
    response: &Value,
    expected_path: &str,
    expected_cursor: u64,
) -> Result<(), String> {
    let result = response
        .get("structuredContent")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("start response has no structured result: {response}"))?;
    if result.get("path").and_then(Value::as_str) != Some(expected_path)
        || result.get("operation").and_then(Value::as_str) != Some("coordinator_start")
        || result.get("workspace_cursor").and_then(Value::as_u64) != Some(expected_cursor)
        || result
            .get("context_digest")
            .is_some_and(|context| !context.is_null())
        || result.get("expected_generation").is_some()
        || result.get("observed_generation").is_some()
    {
        return Err(format!(
            "start result drift: expected path={expected_path} cursor={expected_cursor} \
             and no Git context or generations, observed={response}"
        ));
    }
    Ok(())
}

fn assert_exact_create_result(
    response: &Value,
    expected_path: &str,
    expected_kind: &str,
    expected_cursor: u64,
    expected_actor: &str,
    expected_target: &str,
) -> Result<(), String> {
    let result = response
        .get("structuredContent")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("create response has no structured result: {response}"))?;
    let fields = result.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected_fields = BTreeSet::from([
        "actor_workspace",
        "kind",
        "path",
        "target_workspace",
        "workspace_cursor",
    ]);
    if fields != expected_fields
        || result.get("path").and_then(Value::as_str) != Some(expected_path)
        || result.get("kind").and_then(Value::as_str) != Some(expected_kind)
        || result.get("workspace_cursor").and_then(Value::as_u64) != Some(expected_cursor)
        || result.get("actor_workspace").and_then(Value::as_str) != Some(expected_actor)
        || result.get("target_workspace").and_then(Value::as_str) != Some(expected_target)
    {
        return Err(format!(
            "create result drift: expected fields={expected_fields:?} path={expected_path} \
             kind={expected_kind} cursor={expected_cursor} actor={expected_actor} \
             target={expected_target}, observed={response}"
        ));
    }
    assert_workspace_provenance(expected_actor)?;
    assert_workspace_provenance(expected_target)?;
    Ok(())
}

fn require_tool_failure(
    scenario: &LifecycleScenario,
    error: &HarnessError,
    expected_code: &str,
    expected_retryable: bool,
) -> Result<Value, String> {
    let failure = error
        .structured_tool_failure()
        .map_err(|detail| scenario.decorate(detail))?;
    if failure.get("code").and_then(Value::as_str) != Some(expected_code)
        || failure.get("retryable").and_then(Value::as_bool) != Some(expected_retryable)
    {
        return Err(scenario.decorate(format!(
            "tool failure drift: expected code={expected_code} retryable={expected_retryable}, \
             observed {failure}"
        )));
    }
    Ok(failure.clone())
}

fn require_closed_tool_failure(
    scenario: &LifecycleScenario,
    error: &HarnessError,
    expected_code: &str,
    expected_retryable: bool,
    forbidden_fragments: &[&str],
) -> Result<Value, String> {
    let failure = require_tool_failure(scenario, error, expected_code, expected_retryable)?;
    let response = error
        .response
        .as_ref()
        .ok_or_else(|| scenario.decorate("MCP tool failure omitted its closed result"))?;
    if response.get("resultType").and_then(Value::as_str) != Some("complete")
        || response.get("isError").and_then(Value::as_bool) != Some(true)
        || response
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::len)
            != Some(1)
        || response.pointer("/content/0/type").and_then(Value::as_str) != Some("text")
    {
        return Err(scenario.decorate(format!(
            "MCP tool failure was not one closed complete text result: {response}"
        )));
    }
    let text = response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("MCP tool failure omitted its text result"))?;
    if ["@@ ", "--next "]
        .into_iter()
        .chain(forbidden_fragments.iter().copied())
        .any(|fragment| text.contains(fragment))
    {
        return Err(scenario.decorate(format!(
            "MCP tool failure leaked partial result data: {text:?}"
        )));
    }
    Ok(failure)
}

fn assert_workspace_provenance(value: &str) -> Result<(), String> {
    let Some(digest) = value.strip_prefix("repo-sha256:") else {
        return Err(format!(
            "workspace provenance omitted repo-sha256 prefix: {value}"
        ));
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(format!(
            "workspace provenance is not 64 lowercase hexadecimal digits: {value}"
        ));
    }
    Ok(())
}

fn encode_query_value(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";

    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

fn assert_normal_rejection_without_state_change(
    scenario: &mut LifecycleScenario,
    tool: &str,
    arguments: Value,
    expected_code: &str,
    expected_retryable: bool,
) -> Result<(), String> {
    let before_status = scenario.status("P01")?;
    let before_document = concise_document_snapshot(scenario, "P01")?;
    let error = scenario.call_rejected(tool, arguments)?;
    require_tool_failure(scenario, &error, expected_code, expected_retryable)?;
    let after_status = scenario.status("P01")?;
    let after_document = concise_document_snapshot(scenario, "P01")?;
    if after_status != before_status || after_document != before_document {
        return Err(scenario.decorate(format!(
            "{tool} {expected_code} rejection changed public state"
        )));
    }
    Ok(())
}

fn concise_document_snapshot(
    scenario: &mut LifecycleScenario,
    path: &str,
) -> Result<Value, String> {
    let search = scenario.call(
        "document_search",
        json!({
            "basis": {"kind": "drafts", "scope": path},
            "scope": path,
            "query": {"kind": "literal", "value": "Objective"},
            "fields": ["heading"],
            "section_kinds": null,
            "archived": "include",
            "limit": 1
        }),
    )?;
    let text = response_text(scenario, &search, "document snapshot search")?;
    let Some(row) = text.lines().find(|line| !line.starts_with("--next ")) else {
        return Ok(search);
    };
    let mut columns = row.splitn(3, ' ');
    let source = draft_source_from_token(
        columns
            .next()
            .ok_or_else(|| scenario.decorate("document snapshot omitted source"))?,
    )
    .map_err(|error| scenario.decorate(error))?;
    let locator = columns
        .next()
        .ok_or_else(|| scenario.decorate("document snapshot omitted locator"))?;
    scenario.call(
        "document_read",
        json!({
            "selection": {
                "kind": "sections",
                "items": [{"source": source, "locator": locator}]
            },
            "limit": 1
        }),
    )
}

fn assert_input_schema_rejection_without_state_change(
    scenario: &mut LifecycleScenario,
    tool: &str,
    removed_field: &str,
    arguments: Value,
) -> Result<(), String> {
    let before_status = scenario.status("P01")?;
    let before_document = concise_document_snapshot(scenario, "P01")?;
    let error = scenario.call_error(tool, arguments)?;
    let response = error.response.as_ref();
    let diagnostic = response
        .and_then(|response| response.pointer("/content/0/text"))
        .and_then(Value::as_str);
    if error.class != FailureClass::McpTool
        || response
            .and_then(|response| response.get("isError"))
            .and_then(Value::as_bool)
            != Some(true)
        || response.is_some_and(|response| response.get("structuredContent").is_some())
        || diagnostic.is_none_or(|diagnostic| {
            !diagnostic.contains("failed to deserialize parameters")
                || !diagnostic.contains(&format!("unknown field `{removed_field}`"))
        })
    {
        return Err(scenario.decorate(format!(
            "{tool} retained removed input field {removed_field}: {error:?}"
        )));
    }
    let after_status = scenario.status("P01")?;
    let after_document = concise_document_snapshot(scenario, "P01")?;
    if after_status != before_status || after_document != before_document {
        return Err(scenario.decorate(format!(
            "{tool} input-schema rejection changed public state"
        )));
    }
    Ok(())
}

fn assert_import_rejection_without_state_change(
    scenario: &mut LifecycleScenario,
    arguments: Value,
    expected_code: &str,
    expected_retryable: bool,
) -> Result<(), String> {
    let before_status = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    let before_document = before_status
        .pointer("/structuredContent/workspace/registered")
        .and_then(Value::as_bool)
        .is_some_and(|registered| registered)
        .then(|| concise_document_snapshot(scenario, "P01"))
        .transpose()?;
    let error = scenario.call_rejected("admin_import", arguments)?;
    require_tool_failure(scenario, &error, expected_code, expected_retryable)?;
    let after_status = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    let after_document = before_document
        .as_ref()
        .map(|_| concise_document_snapshot(scenario, "P01"))
        .transpose()?;
    if after_status != before_status || after_document != before_document {
        return Err(scenario.decorate(format!(
            "admin_import {expected_code} rejection changed public state"
        )));
    }
    Ok(())
}

fn json_result(structured: Value) -> Value {
    json!({"structuredContent": structured})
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
    let before_document = concise_document_snapshot(scenario, &document_path)?;
    let before = status_cursor(scenario, &before_status)?;
    scenario.call_rejected(tool, arguments)?;
    let after_status = scenario.status(scope)?;
    let after_document = concise_document_snapshot(scenario, &document_path)?;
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

fn assert_status_workspace_cursor(
    scenario: &mut LifecycleScenario,
    scope: &str,
    expected: u64,
) -> Result<(), String> {
    let unscoped = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    let scoped = scenario.status(scope)?;
    for (label, status) in [("unscoped", &unscoped), ("scoped", &scoped)] {
        let observed = status_cursor(scenario, status)?;
        if observed != expected {
            return Err(scenario.decorate(format!(
                "{label} status cursor {observed} did not equal allocation cursor {expected}"
            )));
        }
    }
    Ok(())
}

fn assert_public_workspace_cursor(
    scenario: &mut LifecycleScenario,
    scope: &str,
    result: &Value,
    expected: u64,
    operation: &str,
) -> Result<(), String> {
    let observed = result
        .pointer("/structuredContent/workspace_cursor")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            scenario.decorate(format!(
                "{operation} result omitted its public workspace cursor: {result}"
            ))
        })?;
    if observed != expected {
        return Err(scenario.decorate(format!(
            "{operation} returned workspace cursor {observed}, expected allocation cursor {expected}"
        )));
    }
    assert_status_workspace_cursor(scenario, scope, expected)
}

fn assert_purge_allocation_cursor(
    scenario: &mut LifecycleScenario,
    scope: &str,
    result: &Value,
    expected: u64,
) -> Result<(), String> {
    let observed = result
        .pointer("/structuredContent/cursor")
        .and_then(Value::as_u64)
        .ok_or_else(|| scenario.decorate(format!("purge result omitted its cursor: {result}")))?;
    let confirmation = result
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            scenario.decorate(format!("purge result omitted its confirmation: {result}"))
        })?;
    if observed != expected || !confirmation.ends_with(&format!("@{expected}")) {
        return Err(scenario.decorate(format!(
            "purge preview did not bind allocation cursor {expected}: {result}"
        )));
    }
    assert_status_workspace_cursor(scenario, scope, expected)
}

fn fixture_path_from_prompt(
    scenario: &LifecycleScenario,
    prompt: &Value,
    file_name: &str,
) -> Result<PathBuf, String> {
    if prompt.get("structuredContent").is_some() {
        return Err(scenario.decorate("worker prompt fabricated structured content"));
    }
    let text = prompt
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("worker prompt omitted concise text"))?;
    let repository = text
        .lines()
        .find_map(|line| line.strip_prefix("repository "))
        .ok_or_else(|| scenario.decorate("worker prompt omitted repository evidence"))?;
    let mut fields = repository.splitn(4, ' ');
    let base_commit = fields.next().unwrap_or_default();
    let base_tree = fields.next().unwrap_or_default();
    let status_digest = fields.next().unwrap_or_default();
    let worktree = fields.next().unwrap_or_default();
    if base_commit.len() != 40
        || base_tree.len() != 40
        || !status_digest.starts_with("sha256:")
        || serde_json::from_str::<String>(worktree).is_err()
    {
        return Err(scenario.decorate(format!(
            "worker prompt repository evidence is malformed: {repository}"
        )));
    }
    Ok(Path::new("tests")
        .join("conformance-fixture")
        .join(file_name))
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
    let path = fixture_path_from_prompt(scenario, &prompt, &format!("{task}-{attempt}.txt"))?;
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

fn append_candidate_change(
    scenario: &mut LifecycleScenario,
    path: &str,
    body: &str,
    expected_revision: u64,
) -> Result<(), String> {
    let expected_generation = expected_revision
        .checked_sub(1)
        .ok_or_else(|| scenario.decorate("candidate revision cannot precede V01"))?;
    scenario.call(
        "coordinator_edit",
        json!({
            "path": path,
            "expected_generation": expected_generation,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": expected_revision,
                "heading": format!("Candidate change V{expected_revision:02}"),
                "body": body,
                "section_kind": "constraint"
            }],
            "dependency_operations": []
        }),
    )?;
    scenario.publish_revision(path, expected_revision)?;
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
