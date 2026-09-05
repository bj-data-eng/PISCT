//! Independent, hand-authored protocol shapes—not a generated schema oracle.
//! Stateful success paths live in agent_journeys; these fixtures cover typed admission.

#[allow(
    dead_code,
    reason = "shared raw client also supports longer stateful journeys"
)]
mod raw_support;

use std::collections::{BTreeMap, BTreeSet};

use raw_support::{RawHost, assert_protocol_rejection, structured};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    id: String,
    tool: String,
    arguments: Value,
}

fn fixtures() -> Vec<Fixture> {
    let mut result: Vec<Fixture> = serde_json::from_str(include_str!("fixtures/operations.json"))
        .expect("hand-authored operation fixtures are JSON");
    result.extend(
        serde_json::from_str::<Vec<Fixture>>(include_str!("fixtures/selectors.json"))
            .expect("hand-authored selector fixtures are JSON"),
    );
    assert_eq!(
        result
            .iter()
            .map(|fixture| &fixture.id)
            .collect::<BTreeSet<_>>()
            .len(),
        result.len()
    );
    result
}

fn tags(schema: &Value, key: &str) -> BTreeSet<String> {
    schema["oneOf"]
        .as_array()
        .expect("declared tagged branches")
        .iter()
        .map(|branch| {
            branch["properties"][key]["const"]
                .as_str()
                .expect("one exact branch tag")
                .to_owned()
        })
        .collect()
}

fn assert_catalog_coverage(listing: &Value, fixtures: &[Fixture]) {
    let tools = listing["result"]["tools"]
        .as_array()
        .expect("six tool catalog");
    let catalog: BTreeMap<_, _> = tools
        .iter()
        .map(|tool| (tool["name"].as_str().expect("tool name"), tool))
        .collect();
    let mut fixture_ops: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for fixture in fixtures {
        fixture_ops.entry(&fixture.tool).or_default().insert(
            fixture.arguments["op"]
                .as_str()
                .expect("fixture op")
                .to_owned(),
        );
    }
    assert_eq!(fixture_ops.values().map(BTreeSet::len).sum::<usize>(), 23);
    assert_eq!(
        catalog.keys().copied().collect::<Vec<_>>(),
        fixture_ops.keys().copied().collect::<Vec<_>>()
    );
    for (name, tool) in &catalog {
        assert_eq!(
            tags(&tool["inputSchema"], "op"),
            fixture_ops[name],
            "{name} operations lack fixture coverage"
        );
    }

    let inspect = &catalog["inspect"]["inputSchema"];
    for (op, definition, expected_count) in [
        ("status", "Status", 4),
        ("read", "Read", 12),
        ("preview", "Preview", 4),
    ] {
        let covered: BTreeSet<String> = fixtures
            .iter()
            .filter(|fixture| fixture.tool == "inspect" && fixture.arguments["op"] == op)
            .map(|fixture| {
                fixture.arguments["request"]["selector"]["kind"]
                    .as_str()
                    .expect("fixture selector")
                    .to_owned()
            })
            .collect();
        assert_eq!(covered.len(), expected_count, "{op} selector inventory");
        assert_eq!(
            tags(&inspect["$defs"][definition], "kind"),
            covered,
            "{op} selectors lack fixtures"
        );
    }
    let outcomes: BTreeSet<String> = fixtures
        .iter()
        .filter_map(|fixture| {
            fixture.arguments["request"]["outcome"]["kind"]
                .as_str()
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(
        tags(
            &catalog["action"]["inputSchema"]["$defs"]["Outcome"],
            "kind"
        ),
        outcomes
    );
}

#[test]
fn all_operations_and_selectors_have_independent_raw_typed_admission_fixtures() {
    let directory = tempfile::tempdir().expect("private fixture state");
    let mut host = RawHost::start(&directory.path().join("fixture.db"));
    let fixtures = fixtures();
    let catalog = host.request("tools/list", json!({}));
    assert_catalog_coverage(&catalog, &fixtures);
    let before = host.inspect("status", "workspaces", json!({}));

    // Every fixture proves closed envelopes and closed operation requests before
    // any valid fixture can mutate state. Actual MCP decoding is the sole oracle.
    for fixture in &fixtures {
        let mut envelope = fixture.arguments.clone();
        envelope["unexpected"] = true.into();
        assert_protocol_rejection(&host.call(&fixture.tool, envelope));
        let mut request = fixture.arguments.clone();
        request["request"]["unexpected"] = true.into();
        assert_protocol_rejection(&host.call(&fixture.tool, request));
        let mut legacy = fixture.arguments.clone();
        let op = legacy
            .as_object_mut()
            .expect("fixture envelope")
            .remove("op")
            .expect("op");
        legacy["action"] = op;
        assert_protocol_rejection(&host.call(&fixture.tool, legacy));
    }
    assert_eq!(
        host.inspect("status", "workspaces", json!({})),
        before,
        "malformed requests must not admit planning or ledger mutations"
    );

    for fixture in &fixtures {
        let response = host.call(&fixture.tool, fixture.arguments.clone());
        assert!(
            response.get("error").is_none(),
            "{} did not reach typed domain admission: {response}",
            fixture.id
        );
        let is_error = response["result"]["isError"]
            .as_bool()
            .expect("typed tool result");
        let content = structured(&response, is_error);
        if is_error {
            assert!(content["domain"].is_string(), "{}: {content}", fixture.id);
            assert!(content["kind"].is_string(), "{}: {content}", fixture.id);
            assert!(
                !matches!(
                    content["kind"].as_str(),
                    Some("corrupt_state" | "commit_outcome_unknown")
                ),
                "{}: absent-scope input must not poison an owner: {content}",
                fixture.id
            );
        } else {
            assert_eq!(
                content["op"], fixture.arguments["op"],
                "{}: {content}",
                fixture.id
            );
            assert_eq!(content.as_object().expect("one response envelope").len(), 2);
        }
    }
    for (tool, op) in [
        ("inspect", "accepted_planning"),
        ("inspect", "planning_outline"),
        ("inspect", "action_authority"),
        ("inspect", "effect"),
        ("plan", "replace_draft"),
        ("ledger", "create_ledger"),
        ("repository", "preview"),
        ("purge", "planning"),
    ] {
        assert_protocol_rejection(&host.call(tool, json!({"op":op,"request":{}})));
    }
    let metrics = host.close();
    eprintln!(
        "raw-fixture coverage: fixtures={} operations=23 calls={} request_bytes={} response_bytes={}",
        fixtures.len(),
        metrics.calls,
        metrics.request_bytes,
        metrics.response_bytes
    );
}
