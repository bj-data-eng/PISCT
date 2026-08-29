use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{
    Action, EXPECTED_TOOLS, LifecycleScenario,
    client::{ToolCallOutcome, ToolCallWireRecord},
    contract::{validate_discovery, validate_sequence_shapes},
};

pub(super) const SCENARIO_ID: &str = "reviewed-sequence-publication-availability";

const RERUN: &str = "PISCT_CONFORMANCE_SCENARIO=reviewed-sequence-publication-availability \
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture";

pub(super) fn run() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new(SCENARIO_ID, RERUN)?;
    validate_contract(&mut scenario)?;

    scenario.create_project("P01", "Reviewed Sequence Transport")?;
    scenario.call("coordinator_start", json!({"path": "P01"}))?;
    let planning_prompt = scenario.call(
        "coordinator_prompt",
        json!({"mode": "planning", "path": "P01"}),
    )?;
    let planning_prompt: Value = serde_json::from_str(
        planning_prompt
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| scenario.decorate("planning prompt omitted concise JSON"))?,
    )
    .map_err(|error| scenario.decorate(format!("planning prompt JSON was invalid: {error}")))?;
    let planning_session = planning_prompt
        .pointer("/creation_authority/authorization")
        .cloned()
        .ok_or_else(|| scenario.decorate("planning prompt omitted session authorization"))?;
    let specification_section_id = author_fixture(&mut scenario, &planning_session)?;
    scenario.publish_revision("P01", 1)?;

    let follower = scenario.spawn_peer()?;
    let edit_request = json!({
        "path": "P01/I01/S01",
        "planning_session": planning_session,
        "expected_generation": 1,
        "document_operations": [{
            "operation": "insert",
            "parent_section_id": null,
            "ordinal": 2,
            "heading": "Sequence authority",
            "body": "The declaration graph is server-owned.",
            "section_kind": "constraint"
        }],
        "dependency_operations": [],
        "sequence_operations": [
            declaration("Foundation closure", "First reviewed cycle", &specification_section_id),
            declaration("Transport closure", "First handoff", &specification_section_id),
            declaration("Availability closure", "Published predecessor handoff", &specification_section_id),
            {
                "operation": "add_predecessor",
                "cycle_path": "P01/I01/S01/C03",
                "depends_on": "P01/I01/S01/C02"
            }
        ],
        "expected_workspace_cursor": 3
    });
    let edited = scenario.peer_call(&follower, "coordinator_edit", edit_request.clone())?;
    let receipt = exact_sequence_receipt(&scenario, &edited, 2, 6)?;
    let first_digest = required_string(&scenario, receipt, "sequence_digest")?;
    if !first_digest.starts_with("sha256:") || first_digest.len() != 71 {
        return Err(scenario.decorate(format!("invalid sequence digest {first_digest:?}")));
    }
    follower
        .close()
        .map_err(|error| scenario.decorate(format!("follower close failed: {error}")))?;

    let before_stale = scenario.status("P01/I01/S01")?;
    let mut stale_request = edit_request.clone();
    stale_request["sequence_operations"][0]["title"] = json!("Changed stale declaration");
    let stale = scenario.call_recorded("coordinator_edit", stale_request)?;
    require_tool_failure(&scenario, &stale, "stale_generation")?;
    let after_stale = scenario.status("P01/I01/S01")?;
    require_equal(
        &scenario,
        &before_stale,
        &after_stale,
        "stale sequence edit",
    )?;

    let invalid_request = json!({
        "path": "P01/I01/S01",
        "planning_session": planning_session,
        "expected_generation": 2,
        "document_operations": [],
        "dependency_operations": [],
        "sequence_operations": [{
            "operation": "add_predecessor",
            "cycle_path": "P01/I01/S01/C02",
            "depends_on": "P01/I01/S01/C02"
        }]
    });
    let invalid = scenario.call_recorded("coordinator_edit", invalid_request)?;
    require_tool_failure(&scenario, &invalid, "invalid_input")?;
    let mixed_dependencies = json!({
        "path": "P01/I01/S01",
        "planning_session": planning_session,
        "expected_generation": 2,
        "document_operations": [],
        "dependency_operations": [{"operation": "add", "depends_on": "P01/I01/S01/C02"}],
        "sequence_operations": [{
            "operation": "remove_predecessor",
            "cycle_path": "P01/I01/S01/C03",
            "depends_on": "P01/I01/S01/C02"
        }]
    });
    let mixed = scenario.call_recorded("coordinator_edit", mixed_dependencies)?;
    require_tool_failure(&scenario, &mixed, "invalid_input")?;
    let after_invalid = scenario.status("P01/I01/S01")?;
    require_equal(
        &scenario,
        &before_stale,
        &after_invalid,
        "invalid sequence batches",
    )?;

    let unknown = scenario.call_recorded(
        "coordinator_edit",
        json!({
            "path": "P01/I01/S01",
            "planning_session": planning_session,
            "expected_generation": 2,
            "document_operations": [],
            "dependency_operations": [],
            "sequence_operations": [],
            "unexpected": true
        }),
    )?;
    let unknown_result = unknown
        .raw_response()
        .get("result")
        .ok_or_else(|| scenario.decorate("unknown edit field omitted its raw MCP result"))?;
    if unknown_result.get("isError").and_then(Value::as_bool) != Some(true)
        || !unknown_result
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("unknown field `unexpected`"))
    {
        return Err(scenario.decorate(format!(
            "unknown edit field did not fail in the raw closed-schema result: {}",
            unknown.raw_response()
        )));
    }

    scenario.restart()?;
    let revised = scenario.call(
        "coordinator_edit",
        json!({
            "path": "P01/I01/S01",
            "planning_session": planning_session,
            "expected_generation": 2,
            "document_operations": [],
            "dependency_operations": [],
            "sequence_operations": [{
                "operation": "revise_cycle",
                "path": "P01/I01/S01/C03",
                "title": "Availability closure after replay",
                "outcome": "Prove exact receipt-backed readiness partitions",
                "repository": "pisct",
                "specification_sections": [{
                    "path": "P01",
                    "section_id": specification_section_id
                }],
                "entry_conditions": ["Reviewed predecessor graph"],
                "exit_evidence": ["Verified publication basis"],
                "handoff": "C05 receives availability only"
            }]
        }),
    )?;
    let revised_receipt = exact_sequence_receipt(&scenario, &revised, 3, 6)?;
    let revised_digest = required_string(&scenario, revised_receipt, "sequence_digest")?;
    if revised_digest == first_digest {
        return Err(scenario.decorate("semantic revision retained the prior graph digest"));
    }

    for (path, generation) in [("P01/I01", 1), ("P01/I01/S01", 3)] {
        scenario.publish_revision(path, generation)?;
    }
    scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "planning_snapshot",
            "path": "P01",
            "session_id": planning_session["session_id"],
            "generation": planning_session["generation"],
            "context_digest": planning_session["context_digest"],
            "repository_basis_digest": planning_prompt["session"]["repository_basis_digest"],
            "revisions": ["P01/V01", "P01/I01/V01", "P01/I01/S01/V01"]
        }}),
    )?;

    let review = scenario.next("P01")?;
    require_action(&scenario, &review, "reviewer", "review", "planning_review")?;
    let prompt = scenario.prompt(&review)?;
    let frozen = sequence_candidate(&scenario, &prompt)?;
    validate_frozen_candidate(
        &scenario,
        &frozen,
        &revised_digest,
        &specification_section_id,
    )?;
    scenario.restart()?;
    let restarted_prompt = scenario.prompt(&review)?;
    let restarted = sequence_candidate(&scenario, &restarted_prompt)?;
    require_equal(
        &scenario,
        &frozen,
        &restarted,
        "restarted immutable sequence candidate",
    )?;
    scenario.submit(&review, "accepted")?;

    let availability = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01/I01/S01"}),
    )?;
    let cycles = availability
        .pointer("/structuredContent/available_cycles")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("sequence inspection omitted available_cycles"))?;
    let available_paths = cycles
        .iter()
        .filter_map(|cycle| cycle.get("path").and_then(Value::as_str))
        .collect::<Vec<_>>();
    if available_paths != ["P01/I01/S01/C01", "P01/I01/S01/C02"] {
        return Err(scenario.decorate(format!(
            "initial materialization availability drifted: {cycles:?}"
        )));
    }
    let request = cycles[0]
        .get("materialize_request")
        .cloned()
        .ok_or_else(|| scenario.decorate("available cycle omitted materialize_request"))?;
    let mut stale_request = cycles[1]
        .get("materialize_request")
        .cloned()
        .ok_or_else(|| scenario.decorate("independent cycle omitted materialize_request"))?;
    let materialized = scenario.call("coordinator_create", request.clone())?;
    let retry = scenario.call("coordinator_create", request.clone())?;
    require_equal(
        &scenario,
        &materialized,
        &retry,
        "exact materialization retry",
    )?;
    stale_request["availability_digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    let stale = scenario.call_rejected("coordinator_create", stale_request)?;
    let failure = stale
        .structured_tool_failure()
        .map_err(|error| scenario.decorate(error))?;
    if failure.get("code").and_then(Value::as_str) != Some("authorization_denied") {
        return Err(scenario.decorate(format!(
            "stale materialization did not fail closed: {failure}"
        )));
    }
    scenario.restart()?;

    for declaration_path in ["P01/I01/S01/C02", "P01/I01/S01/C03"] {
        let absent = scenario.call_rejected(
            "coordinator_status",
            json!({"concern": "scope", "path": declaration_path}),
        )?;
        let failure = absent
            .structured_tool_failure()
            .map_err(|error| scenario.decorate(error))?;
        if failure.get("code").and_then(Value::as_str) != Some("coordination_rejected")
            || !failure
                .get("message")
                .and_then(Value::as_str)
                .is_some_and(|message| message.contains("does not exist"))
        {
            return Err(scenario.decorate(format!(
                "declaration created lifecycle work at {declaration_path}: {failure}"
            )));
        }
    }

    let preview = scenario.call("admin_purge", json!({"path": "P01"}))?;
    let confirmation = preview
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("purge preview omitted confirmation"))?
        .to_owned();
    let purged = scenario.call(
        "admin_purge",
        json!({"path": "P01", "confirmation": confirmation}),
    )?;
    if purged
        .pointer("/structuredContent/purged")
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err(scenario.decorate(format!("sequence workspace purge failed: {purged}")));
    }
    scenario.restart()?;
    let absent = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    if !absent
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .is_some_and(|text| text.contains("registered=false"))
    {
        return Err(scenario.decorate(format!(
            "purged sequence authority reappeared after restart: {absent}"
        )));
    }

    scenario.finish()
}

fn validate_contract(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let tools = scenario.request("tools/list", json!({}))?;
    let resources = scenario.request("resources/list", json!({}))?;
    validate_discovery(&tools, &resources).map_err(|error| scenario.decorate(error))?;
    validate_sequence_shapes(&tools).map_err(|error| scenario.decorate(error))?;
    let names = tools
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("tools/list omitted descriptors"))?
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    let expected = EXPECTED_TOOLS.iter().map(|tool| tool.name).collect();
    if names != expected {
        return Err(scenario.decorate(format!(
            "sequence transport changed tool inventory: {names:?}"
        )));
    }
    let encoded = tools.to_string();
    if encoded.contains("sequence_availability") || encoded.contains("materialize_sequence") {
        return Err(scenario.decorate("C05 availability or materialization escaped discovery"));
    }
    Ok(())
}

fn author_fixture(
    scenario: &mut LifecycleScenario,
    planning_session: &Value,
) -> Result<String, String> {
    let project_edit = scenario.call(
        "coordinator_edit",
        json!({
            "path": "P01",
            "planning_session": planning_session,
            "expected_generation": 0,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 1,
                "heading": "Objective",
                "body": "Review the explicit sequence graph.",
                "section_kind": "objective"
            }],
            "dependency_operations": []
        }),
    )?;
    let specification_section_id = project_edit
        .pointer("/structuredContent/section_receipts/0/section_id")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("project edit omitted binding-ready section identity"))?
        .to_owned();
    for (parent, path, title, expected_workspace_cursor) in [
        ("P01", "P01/I01", "Sequence Initiative", 1),
        ("P01/I01", "P01/I01/S01", "Reviewed Sequence", 2),
    ] {
        let created = scenario.call(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": parent,
                "title": title,
                "expected_workspace_cursor": expected_workspace_cursor,
                "authorization": planning_session
            }),
        )?;
        if created
            .pointer("/structuredContent/path")
            .and_then(Value::as_str)
            != Some(path)
        {
            return Err(scenario.decorate(format!("planning allocation drifted: {created}")));
        }
        scenario.call(
            "coordinator_edit",
            json!({
                "path": path,
                "planning_session": planning_session,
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
        )?;
    }
    Ok(specification_section_id)
}

fn declaration(title: &str, handoff: &str, specification_section_id: &str) -> Value {
    json!({
        "operation": "declare_cycle",
        "title": title,
        "outcome": "Implement one bounded reviewed cycle",
        "repository": "pisct",
        "specification_sections": [{
            "path": "P01",
            "section_id": specification_section_id
        }],
        "entry_conditions": ["Reviewed declaration graph"],
        "exit_evidence": ["Published authority main"],
        "handoff": handoff
    })
}

fn exact_sequence_receipt<'a>(
    scenario: &LifecycleScenario,
    response: &'a Value,
    generation: u64,
    cursor: u64,
) -> Result<&'a Value, String> {
    let result = response
        .get("structuredContent")
        .ok_or_else(|| scenario.decorate("sequence edit omitted structuredContent"))?;
    let fields = result
        .as_object()
        .ok_or_else(|| scenario.decorate("sequence receipt is not an object"))?
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let expected = BTreeSet::from([
        "allocated_paths",
        "generation",
        "operation",
        "path",
        "sequence_digest",
        "workspace_cursor",
    ]);
    if fields != expected
        || result.get("operation").and_then(Value::as_str) != Some("sequence_edited")
        || result.get("path").and_then(Value::as_str) != Some("P01/I01/S01")
        || result.get("generation").and_then(Value::as_u64) != Some(generation)
        || result.get("workspace_cursor").and_then(Value::as_u64) != Some(cursor)
    {
        return Err(scenario.decorate(format!("sequence receipt drifted: {result}")));
    }
    Ok(result)
}

fn require_tool_failure(
    scenario: &LifecycleScenario,
    record: &ToolCallWireRecord,
    expected_code: &str,
) -> Result<(), String> {
    let ToolCallOutcome::Failure(error) = record.outcome() else {
        return Err(scenario.decorate(format!("expected {expected_code} failure: {record:?}")));
    };
    let failure = error
        .structured_tool_failure()
        .map_err(|detail| scenario.decorate(detail))?;
    if failure.get("code").and_then(Value::as_str) != Some(expected_code) {
        return Err(scenario.decorate(format!("expected {expected_code}, observed {failure}")));
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct ConciseSequenceCandidate {
    sequence_path: String,
    generation: u64,
    revision_path: String,
    sequence_digest: String,
    markdown: String,
}

fn sequence_candidate(
    scenario: &LifecycleScenario,
    prompt: &Value,
) -> Result<ConciseSequenceCandidate, String> {
    if prompt.get("structuredContent").is_some() {
        return Err(scenario.decorate("reviewer prompt fabricated structured content"));
    }
    let text = prompt
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("reviewer prompt omitted concise text"))?;
    let candidates = text
        .lines()
        .filter_map(|line| line.strip_prefix("sequence "))
        .collect::<Vec<_>>();
    let [candidate] = candidates.as_slice() else {
        return Err(scenario.decorate(format!(
            "reviewer prompt expected one sequence candidate: {candidates:?}"
        )));
    };
    let mut fields = candidate.splitn(5, ' ');
    let sequence_path = fields.next().unwrap_or_default();
    let generation = fields
        .next()
        .and_then(|value| value.strip_prefix('g'))
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| scenario.decorate("sequence line omitted canonical generation"))?;
    let revision_path = fields.next().unwrap_or_default();
    let sequence_digest = fields.next().unwrap_or_default();
    let markdown = fields
        .next()
        .ok_or_else(|| scenario.decorate("sequence line omitted markdown"))?;
    let markdown = serde_json::from_str::<String>(markdown)
        .map_err(|error| scenario.decorate(format!("sequence markdown is not JSON: {error}")))?;
    Ok(ConciseSequenceCandidate {
        sequence_path: sequence_path.to_owned(),
        generation,
        revision_path: revision_path.to_owned(),
        sequence_digest: sequence_digest.to_owned(),
        markdown,
    })
}

fn validate_frozen_candidate(
    scenario: &LifecycleScenario,
    candidate: &ConciseSequenceCandidate,
    expected_digest: &str,
    specification_section_id: &str,
) -> Result<(), String> {
    if candidate.sequence_path != "P01/I01/S01"
        || candidate.generation != 3
        || candidate.revision_path != "P01/I01/S01/V01"
        || candidate.sequence_digest != expected_digest
    {
        return Err(scenario.decorate(format!("frozen sequence identity drifted: {candidate:?}")));
    }
    let markdown = candidate.markdown.as_str();
    let first = markdown
        .find("`P01/I01/S01/C02`")
        .ok_or_else(|| scenario.decorate("render omitted C02"))?;
    let second = markdown
        .find("`P01/I01/S01/C03`")
        .ok_or_else(|| scenario.decorate("render omitted C03"))?;
    if first >= second
        || !markdown.contains("1. `P01/I01/S01/C03` depends on `P01/I01/S01/C02`")
        || !markdown.contains(expected_digest)
        || !markdown.contains(&format!("P01/V01#{specification_section_id}"))
    {
        return Err(scenario.decorate(format!("sequence rendering drifted: {markdown}")));
    }
    Ok(())
}

fn require_action(
    scenario: &LifecycleScenario,
    action: &Action,
    role: &str,
    operation: &str,
    stage: &str,
) -> Result<(), String> {
    if action.role != role || action.action != operation || action.stage != stage {
        return Err(scenario.decorate(format!("unexpected action: {action:?}")));
    }
    Ok(())
}

fn required_string(
    scenario: &LifecycleScenario,
    value: &Value,
    field: &str,
) -> Result<String, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| scenario.decorate(format!("missing string {field}: {value}")))
}

fn require_equal<T>(
    scenario: &LifecycleScenario,
    left: &T,
    right: &T,
    label: &str,
) -> Result<(), String>
where
    T: PartialEq + std::fmt::Debug,
{
    if left != right {
        return Err(scenario.decorate(format!(
            "{label} changed observable state: before={left:?}, after={right:?}"
        )));
    }
    Ok(())
}
