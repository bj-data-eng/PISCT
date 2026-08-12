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
    dependency_topology_legacy_characterization::execute_fresh_legacy_characterization,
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

const IMPERATIVE_OVERLAYS: [ImperativeScenario; 10] = [
    ImperativeScenario {
        id: super::generated_lifecycle_runner::GENERATED_SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-comprehensive-observability",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-comprehensive-replanning",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "legacy-comprehensive-topology",
        minimum_tier: super::scenario_model::Tier::Comprehensive,
    },
    ImperativeScenario {
        id: "replanning-dependency-topology",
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
        id: super::structured_planning_review_transport::SCENARIO_ID,
        minimum_tier: super::scenario_model::Tier::Fast,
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
                super::generated_lifecycle_model::FrozenSeed::from_compatibility().as_str(),
                report.executed_cases()
            );
        }
        "legacy-fast-production-boundary" => {
            run_legacy_fast_production_boundary();
            protocol_parser_rejects_non_json_and_non_rpc_stdout();
        }
        "stateless-protocol-transport" => run_stateless_protocol_transport(),
        "concise-document-evidence-transport" => run_concise_document_evidence_transport(),
        super::structured_planning_review_transport::SCENARIO_ID => {
            super::structured_planning_review_transport::run()
                .unwrap_or_else(|error| panic!("{error}"));
        }
        "legacy-comprehensive-observability" => {
            run_comprehensive_return_replay_lifecycle();
            run_comprehensive_observability_generation_and_recovery();
        }
        "legacy-comprehensive-topology" => run_comprehensive_repository_topology_is_isolated(),
        "legacy-comprehensive-replanning" => {
            run_comprehensive_replanning_and_correction_preserve_only_unaffected_work();
        }
        "replanning-dependency-topology" => {
            let characterization = execute_fresh_legacy_characterization()
                .unwrap_or_else(|error| panic!("{error:?}\nrerun: {DEPENDENCY_TOPOLOGY_COMMAND}"));
            assert_eq!(
                characterization.len(),
                28,
                "the pre-cutover overlay retains only fresh product characterization",
            );
        }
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
                "arguments": {"format": "json"},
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
                "arguments": {"format": "json"},
                "_meta": workspace_meta
            }
        }),
    );
    validate_complete_result(&admitted_workspace["result"], "admitted workspace status")
        .expect("admitted status resultType");
    assert_eq!(admitted_workspace["result"]["isError"], false);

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
    run_fast_issue_transport();
    run_fast_normal_hierarchy_and_workspace_isolation();
    run_fast_strict_import_and_exclusivity();
    run_fast_candidate_and_immediate_task_review();
    run_fast_authorized_cross_workspace_actor_target();
    run_fast_non_allocation_public_cursor_stability();
}

fn run_fast_issue_transport() {
    let mut scenario =
        LifecycleScenario::new("fast-issue-transport", FAST_COMMAND).expect("issue scenario");
    let _author = scenario
        .start("P01", "Issue Transport")
        .expect("issue author checkout");
    author_project(&mut scenario, "P01", 1).expect("issue hierarchy");
    let lifecycle_before = scenario
        .status("P01")
        .expect("lifecycle before issue traffic");
    let paths = [
        "P01",
        "P01/I01",
        "P01/I01/S01",
        "P01/I01/S01/C01",
        "P01/I01/S01/C01/T01",
    ];
    let mut expected_issues = Vec::new();
    for (cursor, path) in paths.into_iter().enumerate() {
        let arguments = json!({
            "command": {
                "operation": "create",
                "path": path,
                "expected_issue_cursor": cursor,
                "title": format!("Transport issue for {path}"),
                "detail": "Raw MCP mutation and readback",
                "priority": "high"
            }
        });
        let result = scenario
            .call("coordinator_issue", arguments.clone())
            .expect("coordinator_issue create");
        assert_strict_success_marker(&scenario, &result);
        let receipt = result
            .get("structuredContent")
            .expect("structured issue receipt");
        scenario_assert_eq!(scenario, receipt["path"], path);
        scenario_assert_eq!(scenario, receipt["revision"], 1);
        scenario_assert_eq!(scenario, receipt["issue_cursor"], cursor + 1);
        if cursor == 0 {
            let retry = scenario
                .call("coordinator_issue", arguments)
                .expect("exact issue retry");
            scenario_assert_eq!(scenario, retry, result);
        }
        let issue_id = receipt["issue_id"]
            .as_str()
            .expect("server issue identity")
            .to_owned();
        expected_issues.push((issue_id, path.to_owned()));
    }
    expected_issues.sort();
    let initial_pages = read_all_descendant_issue_pages(&mut scenario, "P01", 2)
        .expect("initial issue continuation pages");
    scenario_assert_eq!(scenario, initial_pages.issue_cursor, 5);
    scenario_assert_eq!(scenario, initial_pages.total, 5);
    scenario_assert_eq!(scenario, initial_pages.items, expected_issues);
    scenario_assert_eq!(scenario, initial_pages.page_lengths, vec![2, 2, 1]);
    let first_cursor = initial_pages.issue_cursor;
    let first_after = initial_pages
        .first_continuation
        .expect("first page continuation");
    let issue_id = expected_issues
        .iter()
        .find(|(_, path)| path == "P01")
        .expect("project issue identity")
        .0
        .clone();

    let exact_list_arguments = json!({
        "path": "P01",
        "query": {
            "kind": "list",
            "include_descendants": false,
            "states": null,
            "priorities": null,
            "after": null,
            "limit": 2,
            "issue_cursor": null
        }
    });
    let compact = scenario
        .call("issue_read", exact_list_arguments.clone())
        .expect("compact issue list");
    scenario_assert!(scenario, compact.get("structuredContent").is_none());
    let compact_text = compact
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .expect("compact issue text");
    scenario_assert!(
        scenario,
        compact_text.contains("path=P01 issue_cursor=5")
            && compact_text.contains("list total=1 shown=1 next=-")
            && compact_text.contains(&issue_id)
    );
    let mut exact_json_arguments = exact_list_arguments;
    exact_json_arguments["format"] = json!("json");
    let exact_json = scenario
        .call("issue_read", exact_json_arguments)
        .expect("JSON exact-scope issue list");
    scenario_assert_eq!(
        scenario,
        exact_json.pointer("/structuredContent/issue_cursor"),
        Some(&json!(5))
    );
    scenario_assert_eq!(
        scenario,
        exact_json.pointer("/structuredContent/result/total"),
        Some(&json!(1))
    );
    scenario_assert_eq!(
        scenario,
        exact_json.pointer("/structuredContent/result/items/0/issue_id"),
        Some(&json!(issue_id.clone()))
    );

    let detail = scenario
        .call(
            "issue_read",
            json!({
                "path": "P01",
                "query": {
                    "kind": "detail",
                    "issue_id": issue_id,
                    "history_after_revision": null,
                    "limit": 1,
                    "issue_cursor": null
                },
                "format": "json"
            }),
        )
        .expect("JSON issue detail");
    scenario_assert_eq!(
        scenario,
        detail
            .pointer("/structuredContent/result/history/0/event/operation")
            .and_then(Value::as_str),
        Some("created")
    );
    scenario_assert!(
        scenario,
        detail
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
    );
    for (issue_id, path) in expected_issues
        .iter()
        .filter(|(_, path)| path.ends_with("/I01") || path.ends_with("/T01"))
    {
        let detail = scenario
            .call(
                "issue_read",
                json!({
                    "path": path,
                    "query": {
                        "kind": "detail",
                        "issue_id": issue_id,
                        "history_after_revision": null,
                        "limit": 2,
                        "issue_cursor": null
                    },
                    "format": "json"
                }),
            )
            .expect("non-project exact-scope issue detail");
        scenario_assert_eq!(
            scenario,
            detail.pointer("/structuredContent/result/issue/summary/issue_id"),
            Some(&json!(issue_id))
        );
        scenario_assert_eq!(
            scenario,
            detail.pointer("/structuredContent/result/issue/summary/path"),
            Some(&json!(path))
        );
        scenario_assert_eq!(
            scenario,
            detail.pointer("/structuredContent/result/history/0/event/operation"),
            Some(&json!("created"))
        );
    }

    let edited = scenario
        .call(
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "edit",
                    "path": "P01",
                    "issue_id": issue_id,
                    "expected_issue_cursor": 5,
                    "expected_revision": 1,
                    "title": "Edited transport issue",
                    "detail": "Edited over raw MCP",
                    "priority": "critical"
                }
            }),
        )
        .expect("raw issue edit");
    assert_strict_success_marker(&scenario, &edited);
    scenario_assert_eq!(
        scenario,
        edited.pointer("/structuredContent/revision"),
        Some(&json!(2))
    );
    let commented = scenario
        .call(
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "comment",
                    "path": "P01",
                    "issue_id": issue_id,
                    "expected_issue_cursor": 6,
                    "expected_revision": 2,
                    "body": "Raw transport comment"
                }
            }),
        )
        .expect("raw issue comment");
    scenario_assert_eq!(
        scenario,
        commented.pointer("/structuredContent/revision"),
        Some(&json!(3))
    );
    let transitioned = scenario
        .call(
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "transition",
                    "path": "P01",
                    "issue_id": issue_id,
                    "expected_issue_cursor": 7,
                    "expected_revision": 3,
                    "state": "resolved",
                    "reason": "Raw transport resolution"
                }
            }),
        )
        .expect("raw issue transition");
    scenario_assert_eq!(
        scenario,
        transitioned.pointer("/structuredContent/state"),
        Some(&json!("resolved"))
    );

    let advanced_pages = read_all_descendant_issue_pages(&mut scenario, "P01", 2)
        .expect("post-mutation issue continuation pages");
    scenario_assert_eq!(scenario, advanced_pages.issue_cursor, 8);
    scenario_assert_eq!(scenario, advanced_pages.total, 5);
    scenario_assert_eq!(scenario, advanced_pages.items, expected_issues);
    scenario_assert_eq!(scenario, advanced_pages.page_lengths, vec![2, 2, 1]);

    let stale_page = scenario
        .call_rejected(
            "issue_read",
            json!({
                "path": "P01",
                "query": {
                    "kind": "list",
                    "include_descendants": true,
                    "states": null,
                    "priorities": null,
                    "after": first_after,
                    "limit": 2,
                    "issue_cursor": first_cursor
                },
                "format": "json"
            }),
        )
        .expect("stale issue continuation");
    require_tool_failure(&scenario, &stale_page, "stale_generation", true)
        .expect("stale continuation ToolFailure");

    let task_issue = expected_issues
        .iter()
        .find(|(_, path)| path.ends_with("/T01"))
        .expect("task issue identity");
    let wrong_scope = scenario
        .call_rejected(
            "issue_read",
            json!({
                "path": "P01/I01/S01/C01",
                "query": {
                    "kind": "detail",
                    "issue_id": task_issue.0,
                    "history_after_revision": null,
                    "limit": 2,
                    "issue_cursor": null
                },
                "format": "json"
            }),
        )
        .expect("wrong-scope issue detail");
    require_tool_failure(&scenario, &wrong_scope, "coordination_rejected", false)
        .expect("wrong-scope ToolFailure");

    let stale_revision = scenario
        .call_rejected(
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "edit",
                    "path": "P01",
                    "issue_id": issue_id,
                    "expected_issue_cursor": 8,
                    "expected_revision": 3,
                    "title": "Stale edit",
                    "detail": "Must not mutate",
                    "priority": "low"
                }
            }),
        )
        .expect("stale issue revision");
    let stale_revision_failure =
        require_tool_failure(&scenario, &stale_revision, "stale_generation", true)
            .expect("stale revision ToolFailure");
    scenario_assert_eq!(scenario, stale_revision_failure["expected_generation"], 4);
    scenario_assert_eq!(scenario, stale_revision_failure["observed_generation"], 3);

    let malformed = scenario
        .call_error(
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "create",
                    "path": "P01",
                    "expected_issue_cursor": 8,
                    "title": "Malformed",
                    "detail": "Unknown fields remain closed",
                    "priority": "normal",
                    "attachment": "P01/I01"
                }
            }),
        )
        .expect("closed issue schema rejection");
    scenario_assert_eq!(scenario, malformed.class, FailureClass::McpTool);
    scenario_assert!(scenario, malformed.structured_tool_failure().is_err());

    let changed = scenario
        .call_rejected(
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "create",
                    "path": "P01",
                    "expected_issue_cursor": 5,
                    "title": "Changed transport issue",
                    "detail": "Must not replace the receipt",
                    "priority": "low"
                }
            }),
        )
        .expect("changed stale issue request");
    let failure = require_tool_failure(&scenario, &changed, "stale_generation", true)
        .expect("stale issue ToolFailure");
    scenario_assert_eq!(scenario, failure["expected_generation"], 8);
    scenario_assert_eq!(scenario, failure["observed_generation"], 5);

    let lifecycle_after = scenario
        .status("P01")
        .expect("lifecycle after issue traffic");
    for pointer in [
        "/structuredContent/scope/lifecycle_stage",
        "/structuredContent/scope/current_action",
        "/structuredContent/workspace/cursor",
    ] {
        scenario_assert_eq!(
            scenario,
            lifecycle_after.pointer(pointer),
            lifecycle_before.pointer(pointer)
        );
    }

    scenario.finish().expect("issue scenario cleanup");
}

#[derive(Debug)]
struct IssuePageReadback {
    issue_cursor: u64,
    total: u64,
    first_continuation: Option<String>,
    page_lengths: Vec<usize>,
    items: Vec<(String, String)>,
}

fn read_all_descendant_issue_pages(
    scenario: &mut LifecycleScenario,
    path: &str,
    limit: u64,
) -> Result<IssuePageReadback, String> {
    let mut issue_cursor = None;
    let mut total = None;
    let mut after = None;
    let mut first_continuation = None;
    let mut page_lengths = Vec::new();
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        let page = scenario.call(
            "issue_read",
            json!({
                "path": path,
                "query": {
                    "kind": "list",
                    "include_descendants": true,
                    "states": null,
                    "priorities": null,
                    "after": after,
                    "limit": limit,
                    "issue_cursor": issue_cursor
                },
                "format": "json"
            }),
        )?;
        assert_strict_success_marker(scenario, &page);
        let page_cursor = page
            .pointer("/structuredContent/issue_cursor")
            .and_then(Value::as_u64)
            .ok_or_else(|| scenario.decorate("issue list page omitted its cursor"))?;
        if issue_cursor.is_some_and(|cursor| cursor != page_cursor) {
            return Err(scenario.decorate(format!(
                "issue list continuation changed cursor from {issue_cursor:?} to {page_cursor}"
            )));
        }
        issue_cursor = Some(page_cursor);
        let page_total = page
            .pointer("/structuredContent/result/total")
            .and_then(Value::as_u64)
            .ok_or_else(|| scenario.decorate("issue list page omitted its total"))?;
        if total.is_some_and(|expected| expected != page_total) {
            return Err(scenario.decorate(format!(
                "issue list continuation changed total from {total:?} to {page_total}"
            )));
        }
        total = Some(page_total);
        let page_items = page
            .pointer("/structuredContent/result/items")
            .and_then(Value::as_array)
            .ok_or_else(|| scenario.decorate("issue list page omitted its items"))?;
        let mut page_pairs = Vec::with_capacity(page_items.len());
        for item in page_items {
            let issue_id = item
                .get("issue_id")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("issue summary omitted its issue_id"))?
                .to_owned();
            let attachment = item
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| scenario.decorate("issue summary omitted its attachment path"))?
                .to_owned();
            if items
                .last()
                .is_some_and(|(previous, _)| previous >= &issue_id)
            {
                return Err(scenario.decorate(format!(
                    "issue continuation is not strictly ordered: previous={:?} next={issue_id}",
                    items.last()
                )));
            }
            if !seen.insert(issue_id.clone()) {
                return Err(
                    scenario.decorate(format!("issue continuation repeated issue {issue_id}"))
                );
            }
            page_pairs.push((issue_id, attachment));
        }
        let next = page
            .pointer("/structuredContent/result/next_issue_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if next.as_ref()
            != page_pairs
                .last()
                .map(|(issue_id, _)| issue_id)
                .filter(|_| items.len() + page_pairs.len() < page_total as usize)
        {
            return Err(scenario.decorate(format!(
                "issue continuation token does not identify the last non-final item: next={next:?} page={page_pairs:?} total={page_total}"
            )));
        }
        if page_lengths.is_empty() {
            first_continuation = next.clone();
        }
        page_lengths.push(page_pairs.len());
        items.extend(page_pairs);
        match next {
            Some(next) => after = Some(next),
            None => break,
        }
        if page_lengths.len() > page_total as usize {
            return Err(scenario.decorate("issue continuation did not terminate within its total"));
        }
    }
    let issue_cursor = issue_cursor
        .ok_or_else(|| scenario.decorate("issue pagination returned no first-page cursor"))?;
    let total = total.ok_or_else(|| scenario.decorate("issue pagination returned no total"))?;
    if items.len() != total as usize {
        return Err(scenario.decorate(format!(
            "issue continuation returned {} items for total {total}",
            items.len()
        )));
    }
    Ok(IssuePageReadback {
        issue_cursor,
        total,
        first_continuation,
        page_lengths,
        items,
    })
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
    let create_properties = create_descriptor
        .pointer("/inputSchema/properties")
        .and_then(Value::as_object)
        .expect("coordinator_create input properties")
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        create_properties,
        BTreeSet::from([
            "authorization",
            "expected_workspace_cursor",
            "parent",
            "title"
        ])
    );
    assert_eq!(
        create_descriptor
            .pointer("/inputSchema/additionalProperties")
            .and_then(Value::as_bool),
        Some(false)
    );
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
    assert_eq!(
        create_properties,
        BTreeSet::from([
            "authorization",
            "expected_workspace_cursor",
            "parent",
            "title"
        ])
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
    let second_create = client
        .call_tool(
            "coordinator_create",
            json!({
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

    let tool_failure = client
        .call_tool(
            "coordinator_create",
            json!({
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
        .call("coordinator_status", json!({"format": "json"}))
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
            .call("coordinator_status", json!({"format": "json"}))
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
            json!({"format": "json"}),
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
        .call("coordinator_status", json!({"format": "json"}))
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
        .call("coordinator_status", json!({"format": "json"}))
        .expect("primary workspace status");
    let peer_status = scenario
        .call_from(
            &second_repository,
            "coordinator_status",
            json!({"format": "json"}),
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
            json!({"format": "json"}),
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
            json!({"format": "json"}),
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
        .call("coordinator_status", json!({"format": "json"}))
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
        .call("coordinator_status", json!({"format": "json"}))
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
        authorized_fixture_path(&scenario, &worker_prompt, "cursor.txt").expect("write path");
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
        .call("coordinator_status", json!({"format": "json"}))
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
    scenario
        .submit(&author, "accepted")
        .expect("author acceptance");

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
            .submit(&planning_review, "completed")
            .expect("planning review completion");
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
    let second_write_paths =
        prompt_write_paths(scenario, &second_prompt).expect("second JSON write paths");
    let second_compact = scenario
        .compact_prompt(second_worker)
        .expect("second compact worker prompt");
    let second_compact_paths =
        compact_write_paths(scenario, &second_compact).expect("second compact write paths");
    scenario_assert_eq!(scenario, second_compact_paths, second_write_paths);
    let second_write_path =
        authorized_fixture_path(scenario, &second_prompt, "T02.txt").expect("second write path");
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
        .submit(&second_review, "completed")
        .expect("second review completion");
    assert_rejected_without_cursor_change(
        scenario,
        "P01",
        "coordinator_next",
        json!({"path": "P01"}),
    )
    .expect("second completed review remains unaccepted");
    scenario
        .submit(&second_review, "accepted")
        .expect("second review acceptance");
}

fn run_comprehensive_return_replay_lifecycle() {
    let (mut scenario, returned_worker) =
        prepare_two_task_lifecycle("comprehensive-return-replay", OBSERVABILITY_COMMAND);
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
        .expect("replayed second worker prompt");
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
    scenario.finish().expect("return/replay scenario cleanup");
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
    let local_creation = local_prompt
        .pointer("/structuredContent/creation_context")
        .and_then(Value::as_object)
        .expect("local creation context");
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
        .call("coordinator_status", json!({"format": "json"}))
        .expect("actor state before rejected calls");
    let owner_documents_before = owners
        .iter()
        .map(|(repository, _)| {
            scenario.call_from(repository, "coordinator_status", json!({"format": "json"}))
        })
        .collect::<Result<Vec<_>, _>>()
        .expect("owner state before rejected calls");

    let prompt_error = scenario.call_error(
        "coordinator_prompt",
        json!({"path": "P01", "format": "json"}),
    );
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
        .call("coordinator_status", json!({"format": "json"}))
        .expect("actor state after rejected calls");
    let owner_documents_after = owners
        .iter()
        .map(|(repository, _)| {
            scenario.call_from(repository, "coordinator_status", json!({"format": "json"}))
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
            json!({"path": "P01", "format": "json"}),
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
                .call_from(repository, "coordinator_status", json!({"format": "json"}))
                .expect("same-path target state before rejected authoring"),
        );
    }
    let ambiguous = scenario
        .call_rejected(
            "coordinator_status",
            json!({"path": "P01", "format": "json"}),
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
            .call_from(repository, "coordinator_status", json!({"format": "json"}))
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
            json!({"path": "P01", "format": "json"}),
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
            json!({"path": "P01", "format": "json"}),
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
            json!({"path": "P01", "format": "json"}),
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
            json!({"path": "P01", "format": "json"}),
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
            json!({"path": "P01", "format": "json"}),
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
    let creation = prompt
        .pointer("/structuredContent/creation_context")
        .and_then(Value::as_object)
        .expect("cross-workspace creation context");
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
        .call("coordinator_status", json!({"format": "json"}))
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
            json!({"path": "P01", "format": "json"}),
        )
        .expect("executor resolves the foreign lifecycle");
    let target_status = scenario
        .call_from(
            &target_repository,
            "coordinator_status",
            json!({"path": "P01", "format": "json"}),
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
                json!({"path": "P01", "format": "json"}),
                Some(metadata.clone()),
            )
            .unwrap_or_else(|error| {
                panic!(
                    "stress process {index} status failed: {error}\n{}\nrerun: {STRESS_COMMAND}",
                    metrics.report("stress-seventeen-processes")
                )
            });
        assert_eq!(
            status
                .pointer("/structuredContent/scope/lifecycle_stage")
                .and_then(Value::as_str),
            Some("authored_planning"),
            "stress process {index} observed divergent state: {status}\n{}\nrerun: {STRESS_COMMAND}",
            metrics.report("stress-seventeen-processes")
        );
        let dashboard = client
            .call_tool(
                "dashboard_open",
                json!({"path": "P01", "format": "json"}),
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

fn run_comprehensive_observability_generation_and_recovery() {
    run_comprehensive_observability_generation_and_recovery_mode(false);
    run_comprehensive_observability_generation_and_recovery_mode(true);
}

fn run_comprehensive_observability_generation_and_recovery_mode(reopen_transport: bool) {
    let label = if reopen_transport {
        "comprehensive-parent-reopen"
    } else {
        "comprehensive-observability"
    };
    let mut scenario =
        LifecycleScenario::new(label, OBSERVABILITY_COMMAND).expect("lifecycle scenario");
    let author = scenario
        .start("P01", "Observability Fixture")
        .expect("initial author checkout");
    assert_public_rejection_contract(&mut scenario).expect("public rejection contract");

    let (author_compact, author_json) = read_pair(
        &mut scenario,
        "coordinator_prompt",
        json!({"path": author.path}),
        true,
    )
    .expect("coordinator prompt pair");
    scenario_assert!(scenario, author_compact.contains("Path: P01"));
    scenario_assert_eq!(
        scenario,
        author_json.pointer("/prompt/path").and_then(Value::as_str),
        Some("P01")
    );

    let help = scenario
        .call("tool_help", json!({"tool": "git_evidence"}))
        .expect("concise tool help");
    assert_single_text_result(&scenario, &help, "tool_help");
    let help_text = response_text(&scenario, &help, "tool_help").expect("tool help text");
    scenario_assert!(scenario, help_text.contains("git_evidence"));
    scenario_assert!(scenario, help_text.contains("\nPurpose\n"));

    let validation = scenario
        .call(
            "commit_validate",
            json!({"message": "test(conformance): prove topology recovery"}),
        )
        .expect("concise commit validation");
    assert_single_text_result(&scenario, &validation, "commit_validate");
    scenario_assert_eq!(
        scenario,
        response_text(&scenario, &validation, "commit_validate").expect("commit validation text"),
        "valid\n"
    );

    let (dashboard_compact, dashboard_json) = read_pair(
        &mut scenario,
        "dashboard_open",
        json!({"path": "P01"}),
        false,
    )
    .expect("dashboard pair");
    let dashboard_url = dashboard_json
        .pointer("/dashboard/dashboard_url")
        .and_then(Value::as_str)
        .expect("dashboard URL");
    scenario_assert!(scenario, dashboard_compact.contains(dashboard_url));
    scenario_assert!(scenario, dashboard_url.contains("project=P01"));
    scenario_assert!(scenario, dashboard_url.contains("path=P01"));

    author_project(&mut scenario, "P01", 1).expect("author one-task project");

    let document_request = json!({
        "selection": {
            "kind": "sections",
            "items": [
                {
                    "source": {
                        "kind": "revision",
                        "revision_path": "P01/I01/S01/C01/T01/V01"
                    },
                    "locator": "01"
                },
                {
                    "source": {
                        "kind": "revision",
                        "revision_path": "P01/I01/S01/C01/V01"
                    },
                    "locator": "01"
                }
            ]
        },
        "limit": 1
    });
    let first_document = scenario
        .call("document_read", document_request.clone())
        .expect("first concise document page");
    assert_single_text_result(&scenario, &first_document, "document_read first page");
    let first_document_text = response_text(&scenario, &first_document, "document_read first page")
        .expect("first document page text");
    scenario_assert_eq!(
        scenario,
        counted_body(first_document_text).expect("first counted document body"),
        "Complete P01/I01/S01/C01/T01."
    );
    let document_next = continuation_request(first_document_text, "document_read")
        .expect("copyable document continuation");
    scenario_assert_eq!(
        scenario,
        document_next["selection"],
        document_request["selection"]
    );
    scenario_assert_eq!(scenario, document_next["limit"], json!(1));
    scenario_assert!(scenario, document_next["continuation"].is_object());
    let second_document = scenario
        .call("document_read", document_next)
        .expect("copied document continuation");
    assert_single_text_result(&scenario, &second_document, "document_read continuation");
    scenario_assert_eq!(
        scenario,
        counted_body(
            response_text(&scenario, &second_document, "document_read continuation")
                .expect("second document page text")
        )
        .expect("second counted document body"),
        "Complete P01/I01/S01/C01."
    );

    let search = scenario
        .call(
            "document_search",
            json!({
                "basis": {"kind": "drafts", "scope": "P01"},
                "scope": "P01",
                "query": {"kind": "literal", "value": "Complete"},
                "fields": ["body"],
                "section_kinds": null,
                "archived": "exclude",
                "limit": 32
            }),
        )
        .expect("concise document search");
    assert_single_text_result(&scenario, &search, "document_search");
    let search_text =
        response_text(&scenario, &search, "document_search").expect("document search text");
    scenario_assert!(
        scenario,
        search_text.contains("draft:P01/I01/S01/C01/T01/G1@sha256:")
    );
    scenario_assert!(
        scenario,
        search_text.contains("Complete P01/I01/S01/C01/T01.")
    );

    scenario
        .submit(&author, "completed")
        .expect("author completion");
    scenario
        .submit(&author, "accepted")
        .expect("author acceptance");

    let worker = accept_initial_planning(&mut scenario, "P01").expect("accepted planning");
    let (worker_compact, worker_json) = read_pair(
        &mut scenario,
        "worker_prompt",
        json!({"path": worker.path}),
        true,
    )
    .expect("worker prompt pair");
    scenario_assert!(scenario, worker_compact.contains(&worker.context_digest));
    scenario_assert_eq!(
        scenario,
        worker_json.get("context_digest").and_then(Value::as_str),
        Some(worker.context_digest.as_str())
    );
    let worker_prompt = json_result(worker_json.clone());
    let worker_write_path =
        authorized_fixture_path(&scenario, &worker_prompt, "T01-observability.txt")
            .expect("worker write path");
    let first_implementation_commit = scenario
        .commit_implementation(
            &worker_write_path,
            "observable task implementation, part one\n",
            "implement observable task part one",
        )
        .expect("first implementation commit");
    let second_write_path =
        authorized_fixture_path(&scenario, &worker_prompt, "T01-observability-followup.txt")
            .expect("second worker write path");
    let second_implementation_commit = scenario
        .commit_implementation(
            &second_write_path,
            "observable task implementation, part two\n",
            "implement observable task part two",
        )
        .expect("second implementation commit");

    let verify_arguments = json!({
        "path": worker.path,
        "generation": worker.generation,
        "context_digest": worker.context_digest
    });
    let (worker_verify_compact, worker_verify_json) =
        read_pair(&mut scenario, "worker_verify", verify_arguments, true)
            .expect("worker verification pair");
    scenario_assert!(
        scenario,
        worker_verify_compact.contains("required_gate=passed")
    );
    scenario_assert_eq!(
        scenario,
        worker_verify_json
            .get("required_gate")
            .and_then(Value::as_str),
        Some("passed")
    );
    scenario.verify(&worker).expect("persist worker gate");
    scenario
        .submit(&worker, "completed")
        .expect("worker completion");

    let review = scenario.next("P01").expect("task review");
    let (review_compact, review_json) = read_pair(
        &mut scenario,
        "reviewer_prompt",
        json!({"path": review.path}),
        true,
    )
    .expect("reviewer prompt pair");
    scenario_assert!(
        scenario,
        review_compact.contains(&first_implementation_commit)
    );
    scenario_assert!(
        scenario,
        review_compact.contains(&second_implementation_commit)
    );
    scenario_assert_eq!(
        scenario,
        review_json
            .pointer("/git_evidence/aggregation")
            .and_then(Value::as_str),
        Some("direct")
    );

    let review_verify_arguments = json!({
        "path": review.path,
        "generation": review.generation,
        "context_digest": review.context_digest
    });
    let (review_verify_compact, review_verify_json) = read_pair(
        &mut scenario,
        "reviewer_verify",
        review_verify_arguments,
        true,
    )
    .expect("review verification pair");
    scenario_assert!(
        scenario,
        review_verify_compact.contains("required_gate=passed")
    );
    scenario_assert_eq!(
        scenario,
        review_verify_json
            .get("required_gate")
            .and_then(Value::as_str),
        Some("passed")
    );
    scenario.verify(&review).expect("persist reviewer gate");
    scenario
        .submit(&review, "completed")
        .expect("review completion");
    scenario
        .submit(&review, "accepted")
        .expect("review acceptance");

    for aggregation in ["direct", "recursive"] {
        let task_evidence = scenario
            .call(
                "git_evidence",
                json!({
                    "path": "P01/I01/S01/C01/T01",
                    "aggregation": aggregation
                }),
            )
            .expect("selected task Git evidence");
        assert_single_text_result(&scenario, &task_evidence, "task git_evidence");
        let task_evidence_text = response_text(&scenario, &task_evidence, "task git_evidence")
            .expect("task Git evidence text");
        scenario_assert_eq!(
            scenario,
            concise_git_commit_ids(task_evidence_text),
            vec![
                first_implementation_commit.clone(),
                second_implementation_commit.clone()
            ]
        );
    }

    let cycle_direct = scenario
        .call(
            "git_evidence",
            json!({"path": "P01/I01/S01/C01", "aggregation": "direct"}),
        )
        .expect("direct cycle Git evidence");
    assert_single_text_result(&scenario, &cycle_direct, "direct cycle git_evidence");
    let cycle_direct_text = response_text(&scenario, &cycle_direct, "direct cycle git_evidence")
        .expect("direct cycle Git evidence text");
    scenario_assert_eq!(
        scenario,
        concise_git_commit_ids(cycle_direct_text),
        Vec::<String>::new()
    );

    let cycle_recursive = scenario
        .call(
            "git_evidence",
            json!({"path": "P01/I01/S01/C01", "aggregation": "recursive"}),
        )
        .expect("recursive cycle Git evidence");
    assert_single_text_result(&scenario, &cycle_recursive, "recursive cycle git_evidence");
    let cycle_recursive_text =
        response_text(&scenario, &cycle_recursive, "recursive cycle git_evidence")
            .expect("recursive cycle Git evidence text");
    scenario_assert_eq!(
        scenario,
        concise_git_commit_ids(cycle_recursive_text),
        vec![first_implementation_commit, second_implementation_commit]
    );

    let (status_compact, status_json) = read_pair(
        &mut scenario,
        "coordinator_status",
        json!({"path": "P01"}),
        true,
    )
    .expect("status pair");
    scenario_assert!(scenario, status_compact.contains("gate=Passed"));
    scenario_assert_eq!(
        scenario,
        status_json.pointer("/scope/scope").and_then(Value::as_str),
        Some("P01")
    );

    let holistic = scenario.next("P01").expect("holistic review");
    complete_lifecycle_action(
        &mut scenario,
        &holistic,
        "P01/I01/S01/C01",
        "reviewer",
        "review",
        "holistic_cycle_review",
    )
    .expect("complete holistic review");
    let sprawl = scenario.next("P01").expect("sprawl review");
    complete_lifecycle_action(
        &mut scenario,
        &sprawl,
        "P01/I01",
        "reviewer",
        "review",
        "initiative_sprawl_review",
    )
    .expect("complete sprawl review");
    let semver = scenario.next("P01").expect("semver classification");
    complete_lifecycle_action(
        &mut scenario,
        &semver,
        "P01/I01",
        "coordinator",
        "verify",
        "semver_classification",
    )
    .expect("complete semver classification");

    let generation = scenario.next("P01").expect("generation action");
    assert_action(
        &scenario,
        &generation,
        "P01",
        "coordinator",
        "generate",
        "generated_planning_snapshot",
    );
    scenario.prompt(&generation).expect("generation prompt");
    let preview = scenario
        .call(
            "coordinator_generate",
            json!({"path": "P01", "mode": "preview"}),
        )
        .expect("generation preview");
    assert_single_text_result(&scenario, &preview, "generation preview");
    let preview_text =
        response_text(&scenario, &preview, "generation preview").expect("generation preview text");
    let generation_basis =
        generation_apply_basis(preview_text).expect("generation preview exact basis");
    let snapshot_digest = generation_basis["snapshot_digest"]
        .as_str()
        .expect("generation snapshot digest")
        .to_owned();
    scenario.capture("generation_snapshot_digest", snapshot_digest.clone());

    let peer_one = scenario.spawn_peer().expect("first shared-runtime peer");
    let peer_two = scenario.spawn_peer().expect("second shared-runtime peer");
    let pending_generation = scenario
        .begin_call(
            "coordinator_generate",
            json!({"path": "P01", "mode": "apply", "basis": generation_basis}),
        )
        .expect("withheld generation apply");
    let observed_generation =
        await_recorded_generation(&mut scenario, &peer_one, "P01").expect("peer readback barrier");
    let second_peer_status = scenario
        .peer_call(
            &peer_two,
            "coordinator_status",
            json!({"path": "P01", "format": "json"}),
        )
        .expect("second peer status");
    scenario_assert_eq!(
        scenario,
        second_peer_status.pointer("/structuredContent/scope/generated_operation/resulting_commit"),
        observed_generation
            .pointer("/structuredContent/scope/generated_operation/resulting_commit")
    );
    let generated_commit = required_response_str(
        &scenario,
        &observed_generation,
        "/structuredContent/scope/generated_operation/resulting_commit",
    )
    .expect("generated commit")
    .to_owned();
    scenario.capture("generated_commit", generated_commit.clone());

    scenario
        .terminate_for_recovery()
        .expect("terminate leader after public readback");
    drop(pending_generation);
    drop(peer_one);
    drop(peer_two);
    scenario.recover_process().expect("recover shared runtime");

    let recovered_generation = scenario.status("P01").expect("recovered generation status");
    scenario_assert_eq!(
        scenario,
        recovered_generation.pointer("/structuredContent/scope/generated_operation"),
        observed_generation.pointer("/structuredContent/scope/generated_operation")
    );
    scenario_assert_eq!(
        scenario,
        scenario.repository_head().expect("repository HEAD"),
        generated_commit
    );
    let clean_preview = scenario
        .call(
            "coordinator_generate",
            json!({"path": "P01", "mode": "preview"}),
        )
        .expect("post-recovery generation preview");
    assert_single_text_result(&scenario, &clean_preview, "clean generation preview");
    let clean_preview_text = response_text(&scenario, &clean_preview, "clean generation preview")
        .expect("clean generation preview text");
    let clean_basis =
        generation_apply_basis(clean_preview_text).expect("clean generation preview exact basis");
    scenario_assert_eq!(scenario, clean_basis["drift"], json!([]));
    scenario.verify(&generation).expect("generation gate");
    scenario
        .submit(&generation, "completed")
        .expect("generation completion");
    scenario
        .submit(&generation, "accepted")
        .expect("generation acceptance");

    let publication = scenario.next("P01").expect("publication action");
    assert_action(
        &scenario,
        &publication,
        "P01",
        "coordinator",
        "publish",
        "authorized_publication",
    );
    scenario.prompt(&publication).expect("publication prompt");
    let preparation = scenario
        .call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "publication_prepare",
                    "path": "P01",
                    "target": {"target": "fsck"},
                    "snapshot_digest": snapshot_digest
                }
            }),
        )
        .expect("publication prepare");
    let expected_head = required_response_str(
        &scenario,
        &preparation,
        "/structuredContent/publication_preparation/expected_head",
    )
    .expect("publication expected HEAD")
    .to_owned();
    let prepared_digest = required_response_str(
        &scenario,
        &preparation,
        "/structuredContent/publication_preparation/prepared_operation_digest",
    )
    .expect("publication prepared digest")
    .to_owned();
    let prepared_status = scenario.status("P01").expect("prepared publication status");
    scenario_assert_eq!(
        scenario,
        prepared_status
            .pointer("/structuredContent/scope/publication/recovery")
            .and_then(Value::as_str),
        Some("await_attestation")
    );
    scenario
        .call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "publication_attestation",
                    "path": "P01",
                    "target": {"target": "fsck"},
                    "snapshot_digest": snapshot_digest,
                    "expected_head": expected_head,
                    "prepared_operation_digest": prepared_digest,
                    "one_use_proof": "fixture-proof-observability-01"
                }
            }),
        )
        .expect("publication attestation");
    let published_status = scenario.status("P01").expect("recorded publication status");
    scenario_assert_eq!(
        scenario,
        published_status
            .pointer("/structuredContent/scope/publication/state")
            .and_then(Value::as_str),
        Some("recorded")
    );
    scenario_assert_eq!(
        scenario,
        published_status
            .pointer("/structuredContent/scope/publication/attestation_state")
            .and_then(Value::as_str),
        Some("consumed")
    );
    scenario.verify(&publication).expect("publication gate");
    scenario
        .submit(&publication, "completed")
        .expect("publication completion");
    scenario
        .submit(&publication, "accepted")
        .expect("publication acceptance");
    let complete_status = scenario.status("P01").expect("complete status");
    scenario_assert_eq!(
        scenario,
        complete_status
            .pointer("/structuredContent/scope/lifecycle_stage")
            .and_then(Value::as_str),
        Some("complete")
    );

    if reopen_transport {
        close_completed_parent_reopen_transport(&mut scenario)
            .expect("completed-parent reopen transport");
        scenario.finish().expect("parent reopen scenario cleanup");
        return;
    }

    scenario
        .create_project("P02", "Second Fixture Project")
        .expect("second project creation");
    scenario
        .call("coordinator_start", json!({"path": "P02"}))
        .expect("second project in repository");
    scenario
        .call_rejected("dashboard_open", json!({}))
        .expect("ambiguous dashboard requires a path");
    let second_dashboard = scenario
        .call("dashboard_open", json!({"path": "P02", "format": "json"}))
        .expect("second project dashboard");
    scenario_assert!(
        scenario,
        required_response_str(
            &scenario,
            &second_dashboard,
            "/structuredContent/dashboard/dashboard_url"
        )
        .expect("second project URL")
        .contains("project=P02")
    );

    let purge_preview = scenario
        .call("admin_purge", json!({"path": "P01"}))
        .expect("purge preview");
    let confirmation =
        required_response_str(&scenario, &purge_preview, "/structuredContent/confirmation")
            .expect("purge confirmation")
            .to_owned();
    scenario
        .call_rejected(
            "admin_purge",
            json!({"path": "P01", "confirmation": "wrong-confirmation"}),
        )
        .expect("wrong purge confirmation");
    scenario
        .call(
            "admin_purge",
            json!({"path": "P01", "confirmation": confirmation}),
        )
        .expect("confirmed workspace purge");
    let absent = scenario
        .call("coordinator_status", json!({"format": "json"}))
        .expect("non-creating absent status");
    scenario_assert_eq!(
        scenario,
        absent
            .pointer("/structuredContent/workspace/registered")
            .and_then(Value::as_bool),
        Some(false)
    );
    scenario
        .call(
            "admin_import",
            json!({
                "project_folder": "plans/P01-observability-fixture",
                "expected_workspace_cursor": 0
            }),
        )
        .expect("re-import generated project");
    scenario
        .call_rejected(
            "coordinator_status",
            json!({"path": "P01", "format": "json"}),
        )
        .expect("imported project requires an explicit lifecycle start");
    scenario
        .call("coordinator_start", json!({"path": "P01"}))
        .expect("start re-imported project");
    let reimported = scenario.status("P01").expect("re-imported status");
    scenario_assert_eq!(
        scenario,
        reimported.pointer("/structuredContent/workspace/project_paths"),
        Some(&json!(["P01"]))
    );

    scenario.finish().expect("observability scenario cleanup");
}

fn close_completed_parent_reopen_transport(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let before_start = scenario.status("P01")?;
    scenario.call("coordinator_start", json!({"path": "P01"}))?;
    let after_start = scenario.status("P01")?;
    scenario_assert_eq!(
        scenario,
        after_start.pointer("/structuredContent/scope/lifecycle_stage"),
        before_start.pointer("/structuredContent/scope/lifecycle_stage")
    );
    scenario
        .call_rejected("coordinator_next", json!({"path": "P01"}))
        .map_err(|error| scenario.decorate(error))?;
    let task_reopen = scenario.call_rejected(
        "coordinator_reopen",
        json!({
            "path": "P01/I01/S01/C01/T01",
            "expected_generation": 0,
            "reason": "reject a task as a parent reauthoring scope"
        }),
    )?;
    require_tool_failure(scenario, &task_reopen, "invalid_input", false)?;
    let after_task_reopen = scenario.status("P01")?;
    scenario_assert_eq!(scenario, after_task_reopen, after_start);

    let mut revisions = revision_paths("P01", 1, 1);
    close_completed_parent_reopen_case(
        scenario,
        &mut revisions,
        ReopenTransportCase {
            parent: "P01/I01/S01/C01",
            suffix_paths: &["P01/I01/S01/C01/T02"],
            tasks_to_execute: &[
                ("P01/I01/S01/C01/T01", "cycle-original"),
                ("P01/I01/S01/C01/T02", "cycle-added"),
            ],
            affected_cycles: &["P01/I01/S01/C01"],
            affected_initiatives: &["P01/I01"],
            publication_proof: "raw-reopen-cycle-publication-proof-01",
        },
    )?;
    close_completed_parent_reopen_case(
        scenario,
        &mut revisions,
        ReopenTransportCase {
            parent: "P01/I01/S01",
            suffix_paths: &["P01/I01/S01/C02", "P01/I01/S01/C02/T01"],
            tasks_to_execute: &[
                ("P01/I01/S01/C01/T01", "sequence-existing-1"),
                ("P01/I01/S01/C01/T02", "sequence-existing-2"),
                ("P01/I01/S01/C02/T01", "sequence-added"),
            ],
            affected_cycles: &["P01/I01/S01/C01", "P01/I01/S01/C02"],
            affected_initiatives: &["P01/I01"],
            publication_proof: "raw-reopen-sequence-publication-proof-01",
        },
    )?;
    close_completed_parent_reopen_case(
        scenario,
        &mut revisions,
        ReopenTransportCase {
            parent: "P01/I01",
            suffix_paths: &["P01/I01/S02", "P01/I01/S02/C01", "P01/I01/S02/C01/T01"],
            tasks_to_execute: &[
                ("P01/I01/S01/C01/T01", "initiative-existing-1"),
                ("P01/I01/S01/C01/T02", "initiative-existing-2"),
                ("P01/I01/S01/C02/T01", "initiative-existing-3"),
                ("P01/I01/S02/C01/T01", "initiative-added"),
            ],
            affected_cycles: &["P01/I01/S01/C01", "P01/I01/S01/C02", "P01/I01/S02/C01"],
            affected_initiatives: &["P01/I01"],
            publication_proof: "raw-reopen-initiative-publication-proof-01",
        },
    )?;
    close_completed_parent_reopen_case(
        scenario,
        &mut revisions,
        ReopenTransportCase {
            parent: "P01",
            suffix_paths: &[
                "P01/I02",
                "P01/I02/S01",
                "P01/I02/S01/C01",
                "P01/I02/S01/C01/T01",
            ],
            tasks_to_execute: &[
                ("P01/I01/S01/C01/T01", "project-existing-1"),
                ("P01/I01/S01/C01/T02", "project-existing-2"),
                ("P01/I01/S01/C02/T01", "project-existing-3"),
                ("P01/I01/S02/C01/T01", "project-existing-4"),
                ("P01/I02/S01/C01/T01", "project-added"),
            ],
            affected_cycles: &[
                "P01/I01/S01/C01",
                "P01/I01/S01/C02",
                "P01/I01/S02/C01",
                "P01/I02/S01/C01",
            ],
            affected_initiatives: &["P01/I01", "P01/I02"],
            publication_proof: "raw-reopen-project-publication-proof-01",
        },
    )?;
    Ok(())
}

struct ReopenTransportCase<'a> {
    parent: &'a str,
    suffix_paths: &'a [&'a str],
    tasks_to_execute: &'a [(&'a str, &'a str)],
    affected_cycles: &'a [&'a str],
    affected_initiatives: &'a [&'a str],
    publication_proof: &'a str,
}

fn close_completed_parent_reopen_case(
    scenario: &mut LifecycleScenario,
    revisions: &mut Vec<String>,
    case: ReopenTransportCase<'_>,
) -> Result<(), String> {
    let ReopenTransportCase {
        parent,
        suffix_paths,
        tasks_to_execute,
        affected_cycles,
        affected_initiatives,
        publication_proof,
    } = case;
    let reopen_arguments = json!({
        "path": parent,
        "expected_generation": 0,
        "reason": format!("add a complete raw transport suffix beneath {parent}")
    });
    let opened = scenario.call("coordinator_reopen", reopen_arguments.clone())?;
    assert_strict_success_marker(scenario, &opened);
    scenario_assert_eq!(
        scenario,
        opened.pointer("/structuredContent/operation"),
        Some(&json!("parent_reopened"))
    );
    let retry = scenario.call("coordinator_reopen", reopen_arguments)?;
    scenario_assert_eq!(scenario, retry, opened);
    let changed = scenario.call_rejected(
        "coordinator_reopen",
        json!({
            "path": parent,
            "expected_generation": 0,
            "reason": format!("change the raw transport suffix beneath {parent}")
        }),
    )?;
    let (changed_code, changed_retryable) = if parent == "P01" {
        ("coordination_rejected", false)
    } else {
        ("stale_generation", true)
    };
    let changed_failure =
        require_tool_failure(scenario, &changed, changed_code, changed_retryable)?;
    if changed_code == "stale_generation" {
        scenario_assert_eq!(scenario, changed_failure["expected_generation"], 1);
        scenario_assert_eq!(scenario, changed_failure["observed_generation"], 0);
    }

    let reopened_status = scenario.status(parent)?;
    scenario_assert_eq!(
        scenario,
        reopened_status.pointer("/structuredContent/scope/lifecycle_stage"),
        Some(&json!("reauthoring"))
    );
    scenario_assert_eq!(
        scenario,
        reopened_status.pointer("/structuredContent/scope/reopen/state"),
        Some(&json!("reauthoring"))
    );
    let author = scenario.next(parent)?;
    assert_action(
        scenario,
        &author,
        parent,
        "coordinator",
        "author",
        "reauthoring",
    );
    scenario.prompt(&author)?;
    for path in suffix_paths {
        scenario.create_document_from_author(path, &format!("Raw reopen {path}"), &author)?;
        scenario.insert_objective(
            path,
            &format!("Close completed-parent transport for {path}."),
        )?;
        scenario.publish_revision(path, 1)?;
        revisions.push(format!("{path}/V01"));
    }
    let (_, parent_section) = document_generation_and_objective(scenario, parent)?;
    scenario.replace_objective(
        parent,
        1,
        &parent_section,
        &format!("Complete the new raw transport suffix beneath {parent}."),
    )?;
    scenario.publish_revision(parent, 2)?;
    replace_revision(revisions, parent, 2)?;
    scenario.publish_snapshot("P01", revisions)?;
    scenario.submit(&author, "completed")?;
    scenario.submit(&author, "accepted")?;

    let candidate_status = scenario.status("P01")?;
    scenario_assert_eq!(
        scenario,
        candidate_status.pointer("/structuredContent/scope/lifecycle_stage"),
        Some(&json!("planning_review"))
    );
    let review = scenario.next("P01")?;
    assert_action(
        scenario,
        &review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );
    scenario.prompt(&review)?;
    scenario.submit_review_recorded(
        &review,
        "returned",
        json!({
            "disposition": "changes_requested",
            "findings": [{
                "revision_path": format!("{parent}/V02"),
                "section_id": parent_section,
                "severity": "medium",
                "summary": "Clarify raw reopen closure",
                "detail": "The replacement cycle must state the resumed closure basis."
            }]
        }),
    )?;

    let correction_author = scenario.next(parent)?;
    assert_action(
        scenario,
        &correction_author,
        parent,
        "coordinator",
        "author",
        "reauthoring",
    );
    scenario.prompt(&correction_author)?;
    scenario.replace_objective(
        parent,
        2,
        &parent_section,
        &format!(
            "Complete the new suffix beneath {parent} and repeat affected review, generation, and publication."
        ),
    )?;
    scenario.publish_revision(parent, 3)?;
    replace_revision(revisions, parent, 3)?;
    scenario.publish_snapshot("P01", revisions)?;
    scenario.submit(&correction_author, "completed")?;
    scenario.submit(&correction_author, "accepted")?;

    let clean_review = scenario.next("P01")?;
    assert_action(
        scenario,
        &clean_review,
        "P01",
        "reviewer",
        "review",
        "planning_review",
    );
    scenario.prompt(&clean_review)?;
    scenario.submit(&clean_review, "completed")?;
    scenario.submit(&clean_review, "accepted")?;

    let after_acceptance = scenario.status("P01")?;
    for (path, _) in tasks_to_execute {
        let task = current_action(scenario, &after_acceptance, path, "implement")?;
        scenario_assert_eq!(scenario, task.state, "pending");
    }
    for path in affected_cycles {
        let enclosing = current_action(scenario, &after_acceptance, path, "review")?;
        scenario_assert_eq!(scenario, enclosing.state, "pending");
    }
    for path in affected_initiatives {
        for action in ["review", "verify"] {
            let enclosing = current_action(scenario, &after_acceptance, path, action)?;
            scenario_assert_eq!(scenario, enclosing.state, "pending");
        }
    }
    for action in ["generate", "publish"] {
        let enclosing = current_action(scenario, &after_acceptance, "P01", action)?;
        scenario_assert_eq!(scenario, enclosing.state, "pending");
    }

    for (path, label) in tasks_to_execute {
        let worker = scenario.next("P01")?;
        scenario_assert_eq!(scenario, worker.path, *path);
        implement_and_accept_review(scenario, worker, label)?;
    }
    complete_reopened_project_publication(
        scenario,
        affected_cycles,
        affected_initiatives,
        publication_proof,
    )?;

    let complete = scenario.status("P01")?;
    scenario_assert_eq!(
        scenario,
        complete.pointer("/structuredContent/scope/lifecycle_stage"),
        Some(&json!("complete"))
    );
    scenario_assert_eq!(
        scenario,
        complete.pointer("/structuredContent/scope/generated_operation/state"),
        Some(&json!("recorded"))
    );
    scenario_assert_eq!(
        scenario,
        complete.pointer("/structuredContent/scope/publication/state"),
        Some(&json!("recorded"))
    );
    for (path, _) in tasks_to_execute {
        for action in ["implement", "review"] {
            let closed = current_action(scenario, &complete, path, action)?;
            scenario_assert_eq!(scenario, closed.state, "accepted");
        }
    }
    for path in affected_cycles {
        let closed = current_action(scenario, &complete, path, "review")?;
        scenario_assert_eq!(scenario, closed.state, "accepted");
    }
    for path in affected_initiatives {
        for action in ["review", "verify"] {
            let closed = current_action(scenario, &complete, path, action)?;
            scenario_assert_eq!(scenario, closed.state, "accepted");
        }
    }
    for action in ["generate", "publish"] {
        let closed = current_action(scenario, &complete, "P01", action)?;
        scenario_assert_eq!(scenario, closed.state, "accepted");
    }
    let completed_parent = scenario.status(parent)?;
    scenario_assert_eq!(
        scenario,
        completed_parent.pointer("/structuredContent/scope/reopen/state"),
        Some(&json!("eligible"))
    );
    scenario_assert_eq!(
        scenario,
        completed_parent.pointer("/structuredContent/scope/reopen/generation"),
        Some(&json!(1))
    );
    Ok(())
}

fn replace_revision(revisions: &mut [String], path: &str, generation: u64) -> Result<(), String> {
    let prefix = format!("{path}/V");
    let revision = revisions
        .iter_mut()
        .find(|revision| revision.starts_with(&prefix))
        .ok_or_else(|| format!("candidate omitted revision for {path}"))?;
    *revision = format!("{path}/V{generation:02}");
    Ok(())
}

fn complete_reopened_project_publication(
    scenario: &mut LifecycleScenario,
    affected_cycles: &[&str],
    affected_initiatives: &[&str],
    publication_proof: &str,
) -> Result<(), String> {
    for path in affected_cycles {
        let assignment = scenario.next("P01")?;
        complete_lifecycle_action(
            scenario,
            &assignment,
            path,
            "reviewer",
            "review",
            "holistic_cycle_review",
        )?;
    }
    for path in affected_initiatives {
        let assignment = scenario.next("P01")?;
        complete_lifecycle_action(
            scenario,
            &assignment,
            path,
            "reviewer",
            "review",
            "initiative_sprawl_review",
        )?;
    }
    for path in affected_initiatives {
        let assignment = scenario.next("P01")?;
        complete_lifecycle_action(
            scenario,
            &assignment,
            path,
            "coordinator",
            "verify",
            "semver_classification",
        )?;
    }

    let generation = scenario.next("P01")?;
    assert_action(
        scenario,
        &generation,
        "P01",
        "coordinator",
        "generate",
        "generated_planning_snapshot",
    );
    scenario.prompt(&generation)?;
    let preview = scenario.call(
        "coordinator_generate",
        json!({"path": "P01", "mode": "preview"}),
    )?;
    assert_single_text_result(scenario, &preview, "reopened generation preview");
    let preview_text = response_text(scenario, &preview, "reopened generation preview")?;
    let basis = generation_apply_basis(preview_text)?;
    let snapshot_digest = basis["snapshot_digest"]
        .as_str()
        .ok_or_else(|| scenario.decorate("reopened generation basis omitted snapshot digest"))?
        .to_owned();
    scenario.call(
        "coordinator_generate",
        json!({"path": "P01", "mode": "apply", "basis": basis}),
    )?;
    scenario.verify(&generation)?;
    scenario.submit(&generation, "completed")?;
    scenario.submit(&generation, "accepted")?;

    let publication = scenario.next("P01")?;
    assert_action(
        scenario,
        &publication,
        "P01",
        "coordinator",
        "publish",
        "authorized_publication",
    );
    scenario.prompt(&publication)?;
    let prepared = scenario.call(
        "coordinator_publish",
        json!({
            "command": {
                "operation": "publication_prepare",
                "path": "P01",
                "target": {"target": "fsck"},
                "snapshot_digest": snapshot_digest
            }
        }),
    )?;
    let expected_head = required_response_str(
        scenario,
        &prepared,
        "/structuredContent/publication_preparation/expected_head",
    )?;
    let prepared_digest = required_response_str(
        scenario,
        &prepared,
        "/structuredContent/publication_preparation/prepared_operation_digest",
    )?;
    scenario.call(
        "coordinator_publish",
        json!({
            "command": {
                "operation": "publication_attestation",
                "path": "P01",
                "target": {"target": "fsck"},
                "snapshot_digest": snapshot_digest,
                "expected_head": expected_head,
                "prepared_operation_digest": prepared_digest,
                "one_use_proof": publication_proof
            }
        }),
    )?;
    scenario.verify(&publication)?;
    scenario.submit(&publication, "completed")?;
    scenario.submit(&publication, "accepted")?;
    Ok(())
}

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
    first.capture(
        "first_repository_base_commit",
        first_assignment.base_commit.clone(),
    );
    second.capture(
        "second_repository_base_commit",
        second_assignment.base_commit.clone(),
    );
    first
        .insert_objective("P01", "First repository state.")
        .expect("first repository objective");
    second
        .insert_objective("P01", "Second repository state.")
        .expect("second repository objective");

    let first_status = first.status("P01").expect("first repository status");
    let second_status = second.status("P01").expect("second repository status");
    let first_workspace = required_response_str(
        &first,
        &first_status,
        "/structuredContent/workspace/workspace_key",
    )
    .expect("first workspace key");
    let second_workspace = required_response_str(
        &second,
        &second_status,
        "/structuredContent/workspace/workspace_key",
    )
    .expect("second workspace key");
    scenario_assert!(first, first_workspace != second_workspace);
    scenario_assert_eq!(
        first,
        first_status.pointer("/structuredContent/workspace/project_paths"),
        Some(&json!(["P01"]))
    );
    scenario_assert_eq!(
        second,
        second_status.pointer("/structuredContent/workspace/project_paths"),
        Some(&json!(["P01"]))
    );

    let first_document =
        unique_draft_body(&mut first, "P01", "First repository state.").expect("first P01 body");
    let second_document =
        unique_draft_body(&mut second, "P01", "Second repository state.").expect("second P01 body");
    scenario_assert_eq!(first, first_document, "First repository state.");
    scenario_assert_eq!(second, second_document, "Second repository state.");

    let linked_worktree = first
        .add_linked_worktree("assignment-peer")
        .expect("linked assignment worktree");
    first
        .call_from(
            &linked_worktree,
            "coordinator_start",
            json!({"path": "P01"}),
        )
        .expect("register linked worktree for P01");
    let next_rejection = first
        .call_from_rejected(&linked_worktree, "coordinator_next", json!({"path": "P01"}))
        .expect("linked worktree cannot take primary assignment");
    scenario_assert!(
        first,
        next_rejection
            .response
            .as_ref()
            .and_then(|response| response.pointer("/structuredContent/message"))
            .and_then(Value::as_str)
            == Some("assignment is reserved to a different canonical worktree")
    );
    first
        .call_from_rejected(
            &linked_worktree,
            "coordinator_prompt",
            json!({"path": "P01", "format": "json"}),
        )
        .expect("linked worktree cannot read primary assignment prompt");

    let primary_readback = first.next("P01").expect("primary assignment readback");
    scenario_assert_eq!(
        first,
        primary_readback.context_digest,
        first_assignment.context_digest
    );
    scenario_assert_eq!(
        first,
        primary_readback.generation,
        first_assignment.generation
    );
    scenario_assert!(
        first,
        first_assignment.context_digest != second_assignment.context_digest
    );

    first.finish().expect("first topology cleanup");
    second.finish().expect("second topology cleanup");
}

fn run_comprehensive_replanning_and_correction_preserve_only_unaffected_work() {
    let mut scenario = LifecycleScenario::new("comprehensive-replanning", REPLANNING_COMMAND)
        .expect("lifecycle scenario");
    let author = scenario
        .start("P01", "Replanning Fixture")
        .expect("initial author checkout");
    author_project(&mut scenario, "P01", 3).expect("author three-task project");
    scenario
        .create_document("P01/I01/S01/C01/T04", "Candidate Task")
        .expect("candidate task draft creation");
    scenario
        .insert_objective(
            "P01/I01/S01/C01/T04",
            "Seed a task only when the candidate is accepted.",
        )
        .expect("candidate task draft authoring");
    let candidate_search = scenario
        .call(
            "document_search",
            json!({
                "basis": {"kind": "drafts", "scope": "P01/I01/S01/C01/T04"},
                "scope": "P01/I01/S01/C01/T04",
                "query": {"kind": "literal", "value": "Seed a task"},
                "fields": ["body"],
                "section_kinds": ["objective"],
                "archived": "exclude",
                "limit": 1
            }),
        )
        .expect("candidate draft search");
    assert_single_text_result(&scenario, &candidate_search, "candidate draft search");
    let candidate_search_text =
        response_text(&scenario, &candidate_search, "candidate draft search")
            .expect("candidate draft search text");
    let candidate_row = candidate_search_text
        .lines()
        .next()
        .expect("candidate draft search row");
    let mut candidate_columns = candidate_row.splitn(3, ' ');
    let candidate_source = draft_source_from_token(
        candidate_columns
            .next()
            .expect("candidate draft source token"),
    )
    .expect("candidate draft source");
    let candidate_locator = candidate_columns.next().expect("candidate draft locator");
    let candidate_generation = candidate_source["generation"]
        .as_u64()
        .expect("candidate draft generation");
    scenario_assert_eq!(scenario, candidate_generation, 1);
    let candidate_read = scenario
        .call(
            "document_read",
            json!({
                "selection": {
                    "kind": "sections",
                    "items": [{
                        "source": candidate_source,
                        "locator": candidate_locator
                    }]
                },
                "limit": 1
            }),
        )
        .expect("copied candidate draft read");
    assert_single_text_result(&scenario, &candidate_read, "candidate draft read");
    scenario_assert_eq!(
        scenario,
        counted_body(
            response_text(&scenario, &candidate_read, "candidate draft read")
                .expect("candidate draft read text")
        )
        .expect("candidate counted body"),
        "Seed a task only when the candidate is accepted."
    );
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
    scenario.capture("first_reopened_generation", first_reopened.generation);
    scenario_assert!(
        scenario,
        second_reopened.generation > second_before.generation,
    );
    scenario.capture("second_reopened_generation", second_reopened.generation);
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

    let stale = scenario
        .call_rejected(
            "coordinator_edit",
            json!({
                "path": "P01/I01/S01/C01/T04",
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 2,
                    "heading": "Stale write",
                    "body": "This stale write must not be accepted.",
                    "section_kind": "constraint"
                }],
                "dependency_operations": []
            }),
        )
        .expect("stale generation rejection");
    let stale_failure = stale
        .structured_tool_failure()
        .expect("stable stale-generation failure");
    scenario_assert_eq!(
        scenario,
        stale_failure.get("code").and_then(Value::as_str),
        Some("stale_generation")
    );
    scenario_assert_eq!(
        scenario,
        stale_failure.get("retryable").and_then(Value::as_bool),
        Some(true)
    );
    scenario_assert_eq!(
        scenario,
        stale_failure
            .get("expected_generation")
            .and_then(Value::as_u64),
        Some(0)
    );
    scenario_assert_eq!(
        scenario,
        stale_failure
            .get("observed_generation")
            .and_then(Value::as_u64),
        Some(candidate_generation)
    );
    scenario
        .publish_revision("P01/I01/S01/C01/T04", 1)
        .expect("candidate task revision");
    append_candidate_change(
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
    append_candidate_change(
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
        .call(
            "admin_correct",
            json!({
                "correction": {
                    "operation": "return_assignment",
                    "path": returned_review.path.clone(),
                    "generation": returned_review.generation,
                    "context_digest": returned_review.context_digest.clone(),
                    "reason": "return candidate review"
                }
            }),
        )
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
    let domain_rejections = [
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
                "parent": invalid_path,
                "title": "Rejected child",
                "expected_workspace_cursor": 1,
                "authorization": null
            }),
        ),
        (
            "coordinator_issue",
            json!({
                "command": {
                    "operation": "create",
                    "path": invalid_path,
                    "expected_issue_cursor": 0,
                    "title": "Rejected issue",
                    "detail": "Reject a non-canonical attachment path.",
                    "priority": "normal"
                }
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
        ("coordinator_next", json!({"path": invalid_path})),
        (
            "coordinator_prompt",
            json!({"path": invalid_path, "format": "json"}),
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
            json!({"path": invalid_path, "format": "json"}),
        ),
        (
            "coordinator_submit",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": "0".repeat(64),
                "outcome": "completed"
            }),
        ),
        (
            "coordinator_verify",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": "0".repeat(64),
                "format": "json"
            }),
        ),
        (
            "dashboard_open",
            json!({"path": invalid_path, "format": "json"}),
        ),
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
                "path": invalid_path,
                "query": {
                    "kind": "list",
                    "include_descendants": false,
                    "states": null,
                    "priorities": null,
                    "after": null,
                    "limit": 1,
                    "issue_cursor": null
                },
                "format": "json"
            }),
        ),
        (
            "reviewer_prompt",
            json!({"path": invalid_path, "format": "json"}),
        ),
        (
            "reviewer_verify",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": "0".repeat(64),
                "format": "json"
            }),
        ),
        (
            "worker_prompt",
            json!({"path": invalid_path, "format": "json"}),
        ),
        (
            "worker_verify",
            json!({
                "path": invalid_path,
                "generation": 1,
                "context_digest": "0".repeat(64),
                "format": "json"
            }),
        ),
    ];
    let mut covered = BTreeSet::new();
    for (tool, arguments) in domain_rejections {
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

    let invalid_commit = scenario.call(
        "commit_validate",
        json!({"message": "not a commit message"}),
    )?;
    assert_single_text_result(scenario, &invalid_commit, "commit_validate rejection");
    let invalid_commit_text =
        response_text(scenario, &invalid_commit, "commit_validate rejection")?;
    if !invalid_commit_text.starts_with("invalid\n") || invalid_commit_text.lines().count() < 2 {
        return Err(scenario.decorate(format!(
            "commit_validate did not reject invalid input: {invalid_commit}"
        )));
    }
    covered.insert("commit_validate");

    let unknown_help = scenario.call_error("tool_help", json!({"tool": "not_registered"}))?;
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
            let response = unknown_help
                .response
                .as_ref()
                .ok_or_else(|| scenario.decorate("tool_help rejection omitted its MCP result"))?;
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
    covered.insert("tool_help");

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
    scenario.submit(action, "completed")?;
    scenario.submit(action, "accepted")?;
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
            json!({"path": project, "format": "json"}),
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
    expect_smaller: bool,
) -> Result<(String, Value), String> {
    let compact_response = scenario.call(tool, arguments.clone())?;
    let repeated_compact = scenario.call(tool, arguments.clone())?;
    if compact_response != repeated_compact {
        return Err(scenario.decorate(format!(
            "{tool} compact output changed across identical reads"
        )));
    }
    if compact_response.get("structuredContent").is_some() {
        return Err(scenario.decorate(format!(
            "{tool} compact output unexpectedly contained structuredContent"
        )));
    }
    let compact = compact_response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("{tool} compact output omitted text")))?
        .to_owned();
    if compact.is_empty() {
        return Err(scenario.decorate(format!("{tool} compact output is empty")));
    }

    let mut json_arguments = arguments;
    json_arguments
        .as_object_mut()
        .ok_or_else(|| scenario.decorate(format!("{tool} arguments are not an object")))?
        .insert("format".into(), Value::String("json".into()));
    let json_response = scenario.call(tool, json_arguments)?;
    let structured = json_response
        .get("structuredContent")
        .ok_or_else(|| scenario.decorate(format!("{tool} JSON output omitted structuredContent")))?
        .clone();
    if json_response
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|content| !content.is_empty())
    {
        return Err(scenario.decorate(format!("{tool} JSON output included redundant text")));
    }
    if expect_smaller && compact.len() >= structured.to_string().len() {
        return Err(scenario.decorate(format!(
            "{tool} compact output is not smaller than its JSON payload: {} >= {}",
            compact.len(),
            structured.to_string().len()
        )));
    }
    Ok((compact, structured))
}

fn read_pair_from(
    scenario: &mut LifecycleScenario,
    worktree: &Path,
    tool: &str,
    arguments: Value,
    expect_smaller: bool,
) -> Result<(String, Value), String> {
    let compact_response = scenario.call_from(worktree, tool, arguments.clone())?;
    let repeated_compact = scenario.call_from(worktree, tool, arguments.clone())?;
    if compact_response != repeated_compact {
        return Err(scenario.decorate(format!(
            "{tool} compact output changed across identical reads"
        )));
    }
    if compact_response.get("structuredContent").is_some() {
        return Err(scenario.decorate(format!(
            "{tool} compact output unexpectedly contained structuredContent"
        )));
    }
    let compact = compact_response
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("{tool} compact output omitted text")))?
        .to_owned();
    if compact.is_empty() {
        return Err(scenario.decorate(format!("{tool} compact output is empty")));
    }

    let mut json_arguments = arguments;
    json_arguments
        .as_object_mut()
        .ok_or_else(|| scenario.decorate(format!("{tool} arguments are not an object")))?
        .insert("format".into(), Value::String("json".into()));
    let json_response = scenario.call_from(worktree, tool, json_arguments)?;
    let structured = json_response
        .get("structuredContent")
        .ok_or_else(|| scenario.decorate(format!("{tool} JSON output omitted structuredContent")))?
        .clone();
    if json_response
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|content| !content.is_empty())
    {
        return Err(scenario.decorate(format!("{tool} JSON output included redundant text")));
    }
    if expect_smaller && compact.len() >= structured.to_string().len() {
        return Err(scenario.decorate(format!(
            "{tool} compact output is not smaller than its JSON payload: {} >= {}",
            compact.len(),
            structured.to_string().len()
        )));
    }
    Ok((compact, structured))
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
    let before_status = scenario.call("coordinator_status", json!({"format": "json"}))?;
    let before_document = before_status
        .pointer("/structuredContent/workspace/registered")
        .and_then(Value::as_bool)
        .is_some_and(|registered| registered)
        .then(|| concise_document_snapshot(scenario, "P01"))
        .transpose()?;
    let error = scenario.call_rejected("admin_import", arguments)?;
    require_tool_failure(scenario, &error, expected_code, expected_retryable)?;
    let after_status = scenario.call("coordinator_status", json!({"format": "json"}))?;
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
    let unscoped = scenario.call("coordinator_status", json!({"format": "json"}))?;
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

fn document_generation_and_objective(
    scenario: &mut LifecycleScenario,
    path: &str,
) -> Result<(u64, String), String> {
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
    Ok((generation, section_id))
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
