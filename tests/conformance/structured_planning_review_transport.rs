use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    Action, EXPECTED_TOOLS, LifecycleScenario,
    client::{ToolCallOutcome, ToolCallWireRecord},
    contract::{validate_compact_help, validate_discovery, validate_structured_review_shapes},
    error::FailureClass,
};

pub(super) const SCENARIO_ID: &str = "structured-planning-review-transport";

const RERUN: &str = "SURGEIST_CONFORMANCE_SCENARIO=structured-planning-review-transport \
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture";

#[derive(Debug, Clone)]
struct FindingOracle {
    revision_path: String,
    section_id: String,
    severity: &'static str,
    summary: &'static str,
    detail: &'static str,
}

pub(super) fn run() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new(SCENARIO_ID, RERUN)?;
    validate_compiled_contract(&mut scenario)?;

    scenario.install_strict_import_packet()?;
    scenario.call(
        "admin_import",
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 0
        }),
    )?;
    scenario.call("coordinator_start", json!({"path": "P01"}))?;

    let review = scenario.next("P01")?;
    require_action(&scenario, &review, "reviewer", "review", "planning_review")?;
    let review_prompt = scenario.prompt(&review)?;
    let project_section = objective_section(&scenario, &review_prompt, "P01/V01")?;
    let project_oracle = FindingOracle {
        revision_path: "P01/V01".into(),
        section_id: project_section,
        severity: "high",
        summary: "Project contract mismatch",
        detail: "Project detail\nsecond line",
    };

    let authored_report = json!({
        "disposition": "changes_requested",
        "findings": [
            authored_finding(
                &project_oracle,
                "  Project contract mismatch  ",
                "Project detail\r\nsecond line",
            )
        ]
    });
    let returned = scenario.submit_review_recorded(&review, "returned", authored_report.clone())?;
    let returned_structured = successful_structured(&scenario, &returned)?;
    let returned_receipt =
        closed_review_result(&scenario, returned_structured, "changes_requested", 1)?;
    let evidence_id = required_string(&scenario, returned_receipt, "evidence_id")?;
    let snapshot_id = String::new();
    let finding_ids = string_array(&scenario, returned_receipt, "finding_ids")?;
    require_canonical_uuid(&scenario, &evidence_id)?;
    for finding_id in &finding_ids {
        require_canonical_uuid(&scenario, finding_id)?;
    }

    let reordered_report = json!({
        "disposition": "changes_requested",
        "findings": [
            authored_finding(
                &project_oracle,
                "Project contract mismatch",
                "Project detail\nsecond line",
            ),
        ]
    });
    let retry = scenario.submit_review_recorded(&review, "returned", reordered_report.clone())?;
    let retry_structured = successful_structured(&scenario, &retry)?;
    if serde_json::to_vec(retry_structured).map_err(|error| error.to_string())?
        != serde_json::to_vec(returned_structured).map_err(|error| error.to_string())?
    {
        return Err(scenario.decorate(format!(
            "semantic retry changed structured content: original={returned_structured}, retry={retry_structured}"
        )));
    }

    let first_page = status_page(&mut scenario, None, None, 1, None)?;
    let records = required_pointer(
        &scenario,
        &first_page,
        "/structuredContent/scope/review_records",
    )?;
    require_u64(&scenario, records, "/findings/total", 1)?;
    require_u64(&scenario, records, "/evidence/total", 1)?;
    if records
        .get("review_cursor")
        .and_then(Value::as_u64)
        .is_none()
    {
        return Err(scenario.decorate("review page omitted review_cursor"));
    }
    let finding_after = records
        .pointer("/findings/next_after")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if !records
        .pointer("/evidence/next_after")
        .is_some_and(Value::is_null)
    {
        return Err(scenario.decorate("one-item evidence page unexpectedly had a continuation"));
    }
    if finding_after.is_some() {
        return Err(scenario.decorate("single-finding page unexpectedly had a continuation"));
    }

    let mut rows = BTreeMap::new();
    let items = required_pointer(
        &scenario,
        &first_page,
        "/structuredContent/scope/review_records/findings/items",
    )?
    .as_array()
    .ok_or_else(|| scenario.decorate("finding page items are not an array"))?;
    if items.len() != 1 {
        return Err(scenario.decorate(format!(
            "one-item finding page returned {} rows",
            items.len()
        )));
    }
    let row = items.first().expect("one finding row");
    validate_finding_row(&scenario, row, &evidence_id, &snapshot_id)?;
    let revision_path = required_string(&scenario, row, "revision_path")?;
    if rows.insert(revision_path.clone(), row.clone()).is_some() {
        return Err(scenario.decorate(format!("paged findings repeated revision {revision_path}")));
    }
    validate_authored_row(
        &scenario,
        rows.get(&project_oracle.revision_path)
            .ok_or_else(|| scenario.decorate("page omitted project finding"))?,
        &project_oracle,
        &finding_ids[0],
    )?;
    let evidence = required_pointer(
        &scenario,
        &first_page,
        "/structuredContent/scope/review_records/evidence/items/0",
    )?;
    validate_evidence_row(
        &scenario,
        evidence,
        &evidence_id,
        &snapshot_id,
        &finding_ids,
    )?;
    require_u64(
        &scenario,
        required_pointer(&scenario, &first_page, "/structuredContent/scope")?,
        "/finding_count",
        1,
    )?;
    require_u64(
        &scenario,
        required_pointer(&scenario, &first_page, "/structuredContent/scope")?,
        "/current_changes_requested_evidence_count",
        1,
    )?;

    let compact_record = scenario.call_recorded(
        "coordinator_status",
        json!({"concern": "scope", "path": "P01"}),
    )?;
    let compact = successful_tool_result(&scenario, &compact_record, "coordinator_status")?;
    if compact.get("structuredContent").is_some() {
        return Err(scenario.decorate("compact status returned authored structured detail"));
    }
    let compact_text = compact
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("compact status omitted text content"))?;
    for expected in [
        "findings=1/1 findings_truncated=false",
        "clean_evidence=0 changes_requested_evidence=1",
    ] {
        if !compact_text.contains(expected) {
            return Err(scenario.decorate(format!(
                "compact status omitted {expected:?}: {compact_text}"
            )));
        }
    }
    for summary in [project_oracle.summary] {
        if !compact_text.contains(summary) {
            return Err(scenario.decorate(format!(
                "compact status omitted its bounded current-finding summary {summary:?}"
            )));
        }
    }
    for authored in [project_oracle.detail] {
        if compact_text.contains(authored) {
            return Err(scenario.decorate(format!(
                "compact status leaked authored review detail {authored:?}"
            )));
        }
    }

    let mut changed_severity = reordered_report.clone();
    changed_severity["findings"][0]["severity"] = json!("critical");
    reject_changed_retry_without_public_effect(
        &mut scenario,
        &review,
        "returned",
        changed_severity,
        "changed-severity retry",
    )?;

    let mut changed_text = reordered_report.clone();
    changed_text["findings"][0]["detail"] = json!("Changed project detail");
    reject_changed_retry_without_public_effect(
        &mut scenario,
        &review,
        "returned",
        changed_text,
        "changed-text retry",
    )?;

    reject_changed_retry_without_public_effect(
        &mut scenario,
        &review,
        "accepted",
        json!({"disposition": "clean", "findings": []}),
        "changed-outcome retry",
    )?;

    scenario.finish()
}

fn validate_compiled_contract(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let tools = scenario.request("tools/list", json!({}))?;
    let resources = scenario.request("resources/list", json!({}))?;
    validate_discovery(&tools, &resources).map_err(|error| scenario.decorate(error))?;
    validate_structured_review_shapes(&tools).map_err(|error| scenario.decorate(error))?;
    let descriptors = tools
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("tools/list omitted descriptors"))?;
    let mut help_drift = Vec::new();
    for expected in EXPECTED_TOOLS {
        if !descriptors
            .iter()
            .any(|tool| tool.get("name").and_then(Value::as_str) == Some(expected.name))
        {
            return Err(scenario.decorate(format!("tools/list omitted {}", expected.name)));
        }
        let compact = scenario.call("tool_help", json!({"tool": expected.name}))?;
        if compact.get("structuredContent").is_some() {
            return Err(scenario.decorate(format!(
                "{} compact help returned structured content",
                expected.name
            )));
        }
        let text = compact
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                scenario.decorate(format!("{} compact help omitted text", expected.name))
            })?;
        if let Err(error) = validate_compact_help(expected.name, text) {
            help_drift.push(error);
        }
    }
    if !help_drift.is_empty() {
        return Err(scenario.decorate(format!(
            "compact help fingerprint drift:\n{}",
            help_drift.join("\n")
        )));
    }
    Ok(())
}

fn objective_section(
    scenario: &LifecycleScenario,
    prompt: &Value,
    revision: &str,
) -> Result<String, String> {
    if prompt.get("structuredContent").is_some() {
        return Err(scenario.decorate("reviewer prompt fabricated structured content"));
    }
    let text = prompt
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("reviewer prompt omitted concise text"))?;
    text.lines()
        .filter_map(|line| line.strip_prefix("evidence "))
        .find_map(|line| {
            let mut fields = line.splitn(6, ' ');
            let observed_revision = fields.next()?;
            let _number = fields.next()?;
            let kind = fields.next()?;
            let section_id = fields.next()?;
            (observed_revision == revision && kind == "objective").then(|| section_id.to_owned())
        })
        .ok_or_else(|| scenario.decorate(format!("revision {revision} omitted objective evidence")))
}

fn authored_finding(oracle: &FindingOracle, summary: &str, detail: &str) -> Value {
    json!({
        "revision_path": oracle.revision_path,
        "section_id": oracle.section_id,
        "severity": oracle.severity,
        "summary": summary,
        "detail": detail
    })
}

fn successful_structured<'a>(
    scenario: &LifecycleScenario,
    record: &'a ToolCallWireRecord,
) -> Result<&'a Value, String> {
    let result = successful_tool_result(scenario, record, "coordinator_submit")?;
    let structured = result.get("structuredContent").ok_or_else(|| {
        scenario.decorate(format!(
            "submit success omitted structuredContent: {result}"
        ))
    })?;
    if result
        .get("content")
        .and_then(Value::as_array)
        .is_none_or(|content| !content.is_empty())
    {
        return Err(scenario.decorate(format!(
            "submit duplicated its structured receipt into content: {result}"
        )));
    }
    Ok(structured)
}

fn successful_tool_result<'a>(
    scenario: &LifecycleScenario,
    record: &'a ToolCallWireRecord,
    expected_tool: &str,
) -> Result<&'a Value, String> {
    if record.request_method != "tools/call" || record.tool_name != expected_tool {
        return Err(scenario.decorate(format!(
            "unexpected {expected_tool} wire record: {record:?}"
        )));
    }
    let result = match &record.outcome {
        ToolCallOutcome::Success(result) => result,
        ToolCallOutcome::Failure(error) => {
            return Err(scenario.decorate(format!("expected {expected_tool} success: {error}")));
        }
    };
    if record.raw_response.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || record.raw_response.get("error").is_some()
        || record.raw_response.get("result") != Some(result)
        || !has_valid_success_is_error(result)
    {
        return Err(scenario.decorate(format!(
            "{expected_tool} success escaped JSON-RPC/MCP framing: {}",
            record.raw_response
        )));
    }
    Ok(result)
}

fn closed_review_result<'a>(
    scenario: &LifecycleScenario,
    result: &'a Value,
    disposition: &str,
    finding_count: usize,
) -> Result<&'a Value, String> {
    require_fields(
        scenario,
        result,
        &[
            "after",
            "assignment_id",
            "before",
            "generation",
            "invalidated",
            "operation",
            "outcome",
            "path",
            "prompt_request",
            "reseeded",
            "review_receipt",
            "workspace_cursor",
        ],
        "planning-review result",
    )?;
    if result.get("path").and_then(Value::as_str) != Some("P01")
        || result.get("operation").and_then(Value::as_str) != Some("submitted")
        || result.get("outcome").and_then(Value::as_str)
            != Some(if disposition == "clean" {
                "accepted"
            } else {
                disposition
            })
        || result
            .get("workspace_cursor")
            .and_then(Value::as_u64)
            .is_none()
    {
        return Err(scenario.decorate(format!("planning-review result fields drifted: {result}")));
    }
    let receipt = result
        .get("review_receipt")
        .ok_or_else(|| scenario.decorate("planning-review result omitted receipt"))?;
    require_fields(
        scenario,
        receipt,
        &[
            "disposition",
            "evidence_id",
            "finding_ids",
            "finding_targets",
            "frozen_basis_digest",
            "invalidated",
            "kind",
            "reseeded",
        ],
        "planning-review receipt",
    )?;
    if receipt.get("disposition").and_then(Value::as_str) != Some(disposition)
        || receipt
            .get("finding_ids")
            .and_then(Value::as_array)
            .is_none_or(|ids| ids.len() != finding_count)
    {
        return Err(scenario.decorate(format!("planning-review receipt drifted: {receipt}")));
    }
    Ok(receipt)
}

fn status_page(
    scenario: &mut LifecycleScenario,
    finding_after: Option<String>,
    evidence_after: Option<String>,
    limit: u16,
    review_cursor: Option<u64>,
) -> Result<Value, String> {
    let record = scenario.call_recorded(
        "coordinator_status",
        json!({
            "concern": "review_records",
            "path": "P01",
            "page": {
                "finding_after": finding_after,
                "evidence_after": evidence_after,
                "limit": limit,
                "review_cursor": review_cursor
            }
        }),
    )?;
    let result = successful_tool_result(scenario, &record, "coordinator_status")?;
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("review-record concern omitted concise text"))?;
    parse_review_records_page(scenario, text)
}

fn parse_review_records_page(scenario: &LifecycleScenario, text: &str) -> Result<Value, String> {
    let mut lines = text.lines();
    let header = lines
        .next()
        .ok_or_else(|| scenario.decorate("review-record page is empty"))?;
    let mut header_tokens = header.split_whitespace();
    if header_tokens.next() != Some("P01") {
        return Err(scenario.decorate(format!("review-record header path drifted: {header}")));
    }
    let review_cursor = parse_named_u64(scenario, header_tokens.next(), "review_cursor")?;
    let findings_total = parse_named_u64(scenario, header_tokens.next(), "findings_total")?;
    let evidence_total = parse_named_u64(scenario, header_tokens.next(), "evidence_total")?;
    let mut findings = Vec::new();
    let mut evidence = Vec::new();
    for line in lines {
        if line.starts_with("--next ") {
            continue;
        }
        if line.starts_with("finding ") {
            findings.push(parse_finding_line(scenario, line)?);
        } else if line.starts_with("evidence ") {
            evidence.push(parse_evidence_line(scenario, line)?);
        } else {
            return Err(scenario.decorate(format!("unknown review-record row: {line}")));
        }
    }
    let clean = evidence
        .iter()
        .filter(|row| row.get("disposition").and_then(Value::as_str) == Some("clean"))
        .count();
    let changes = evidence
        .iter()
        .filter(|row| row.get("disposition").and_then(Value::as_str) == Some("changes_requested"))
        .count();
    Ok(json!({
        "content": [{"type": "text", "text": text}],
        "isError": false,
        "structuredContent": {"scope": {
            "finding_count": findings_total,
            "findings_truncated": false,
            "current_clean_evidence_count": clean,
            "current_changes_requested_evidence_count": changes,
            "review_records": {
                "review_cursor": review_cursor,
                "findings": {"total": findings_total, "items": findings, "next_after": null},
                "evidence": {"total": evidence_total, "items": evidence, "next_after": null}
            }
        }}
    }))
}

fn parse_named_u64(
    scenario: &LifecycleScenario,
    token: Option<&str>,
    name: &str,
) -> Result<u64, String> {
    token
        .and_then(|value| value.strip_prefix(&format!("{name}=")))
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| scenario.decorate(format!("review-record header omitted {name}")))
}

fn parse_finding_line(scenario: &LifecycleScenario, line: &str) -> Result<Value, String> {
    let mut tokens = line.splitn(15, ' ');
    let marker = tokens.next();
    let path = tokens.next();
    let finding_id = tokens.next();
    let kind = tokens.next();
    let assignment = tokens
        .next()
        .and_then(|value| value.strip_prefix("assignment="));
    let evidence = tokens
        .next()
        .and_then(|value| value.strip_prefix("evidence="));
    let severity = tokens.next();
    let disposition = tokens.next();
    let recorded = tokens
        .next()
        .and_then(|value| value.strip_prefix("recorded="))
        .and_then(|value| value.parse::<u64>().ok());
    let state = tokens.next().and_then(|value| value.strip_prefix("state="));
    let invalidated = tokens
        .next()
        .and_then(|value| value.strip_prefix("invalidated="));
    let snapshot = tokens
        .next()
        .and_then(|value| value.strip_prefix("snapshot="));
    let revision = tokens
        .next()
        .and_then(|value| value.strip_prefix("revision="));
    let section = tokens
        .next()
        .and_then(|value| value.strip_prefix("section="));
    let authored = tokens
        .next()
        .ok_or_else(|| scenario.decorate(format!("finding row omitted authored text: {line}")))?;
    let mut stream = serde_json::Deserializer::from_str(authored).into_iter::<String>();
    let summary = stream
        .next()
        .transpose()
        .map_err(|error| scenario.decorate(error.to_string()))?
        .ok_or_else(|| scenario.decorate("finding row omitted summary"))?;
    let detail = stream
        .next()
        .transpose()
        .map_err(|error| scenario.decorate(error.to_string()))?
        .ok_or_else(|| scenario.decorate("finding row omitted detail"))?;
    if marker != Some("finding")
        || [
            path,
            finding_id,
            kind,
            severity,
            disposition,
            state,
            snapshot,
            revision,
            section,
        ]
        .iter()
        .any(|value| value.is_none())
        || recorded.is_none()
    {
        return Err(scenario.decorate(format!("malformed finding row: {line}")));
    }
    Ok(json!({
        "path": path, "finding_id": finding_id, "kind": kind,
        "assignment_id": nullable_token(assignment), "evidence_id": nullable_token(evidence),
        "severity": severity, "disposition": disposition, "recorded_sequence": recorded,
        "state": state, "invalidated_sequence": nullable_u64(invalidated),
        "snapshot_id": nullable_token(snapshot), "revision_path": nullable_token(revision),
        "section_id": nullable_token(section), "summary": summary, "detail": detail
    }))
}

fn parse_evidence_line(scenario: &LifecycleScenario, line: &str) -> Result<Value, String> {
    let tokens = line.split_whitespace().collect::<Vec<_>>();
    if tokens.len() != 8 || tokens[0] != "evidence" {
        return Err(scenario.decorate(format!("malformed evidence row: {line}")));
    }
    let snapshot = tokens[2]
        .strip_prefix("snapshot=")
        .ok_or_else(|| scenario.decorate("evidence row omitted snapshot"))?;
    let recorded = tokens[4]
        .strip_prefix("recorded=")
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| scenario.decorate("evidence row omitted recorded sequence"))?;
    let state = tokens[5]
        .strip_prefix("state=")
        .ok_or_else(|| scenario.decorate("evidence row omitted state"))?;
    let invalidated = tokens[6]
        .strip_prefix("invalidated=")
        .ok_or_else(|| scenario.decorate("evidence row omitted invalidation"))?;
    let matching = tokens[7]
        .strip_prefix("findings=[")
        .and_then(|value| value.strip_suffix(']'))
        .ok_or_else(|| scenario.decorate("evidence row omitted findings"))?;
    Ok(json!({
        "evidence_id": tokens[1], "snapshot_id": snapshot, "disposition": tokens[3],
        "recorded_sequence": recorded, "state": state,
        "invalidated_sequence": nullable_u64(Some(invalidated)),
        "matching_finding_ids": if matching.is_empty() { Vec::<String>::new() } else { matching.split(',').map(str::to_owned).collect() }
    }))
}

fn nullable_token(value: Option<&str>) -> Value {
    value
        .filter(|value| *value != "-")
        .map_or(Value::Null, |value| json!(value))
}

fn nullable_u64(value: Option<&str>) -> Value {
    value
        .filter(|value| *value != "-")
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(Value::Null, |value| json!(value))
}

fn has_valid_success_is_error(result: &Value) -> bool {
    matches!(result.get("isError"), None | Some(Value::Bool(false)))
}

fn validate_finding_row(
    scenario: &LifecycleScenario,
    row: &Value,
    evidence_id: &str,
    snapshot_id: &str,
) -> Result<(), String> {
    require_fields(
        scenario,
        row,
        &[
            "assignment_id",
            "detail",
            "disposition",
            "evidence_id",
            "finding_id",
            "invalidated_sequence",
            "kind",
            "path",
            "recorded_sequence",
            "revision_path",
            "section_id",
            "severity",
            "snapshot_id",
            "state",
            "summary",
        ],
        "review finding row",
    )?;
    if row.get("path").and_then(Value::as_str).is_none()
        || row.get("kind").and_then(Value::as_str) != Some("planning")
        || row.get("assignment_id").and_then(Value::as_str).is_none()
        || row.get("evidence_id").and_then(Value::as_str) != Some(evidence_id)
        || (!snapshot_id.is_empty()
            && row.get("snapshot_id").and_then(Value::as_str) != Some(snapshot_id))
        || row.get("disposition").and_then(Value::as_str) != Some("open")
        || row.get("state").and_then(Value::as_str) != Some("current")
        || !row.get("invalidated_sequence").is_some_and(Value::is_null)
        || row
            .get("recorded_sequence")
            .and_then(Value::as_u64)
            .is_none()
    {
        return Err(scenario.decorate(format!("review finding attribution drifted: {row}")));
    }
    Ok(())
}

fn validate_authored_row(
    scenario: &LifecycleScenario,
    row: &Value,
    oracle: &FindingOracle,
    expected_id: &str,
) -> Result<(), String> {
    let expected_path = oracle
        .revision_path
        .rsplit_once('/')
        .map(|(path, _)| path)
        .ok_or_else(|| scenario.decorate("finding oracle omitted revision owner"))?;
    if row.get("finding_id").and_then(Value::as_str) != Some(expected_id)
        || row.get("path").and_then(Value::as_str) != Some(expected_path)
        || row.get("revision_path").and_then(Value::as_str) != Some(&oracle.revision_path)
        || row.get("section_id").and_then(Value::as_str) != Some(&oracle.section_id)
        || row.get("severity").and_then(Value::as_str) != Some(oracle.severity)
        || row.get("summary").and_then(Value::as_str) != Some(oracle.summary)
        || row.get("detail").and_then(Value::as_str) != Some(oracle.detail)
    {
        return Err(scenario.decorate(format!(
            "normalized authored finding drifted for {}: {row}",
            oracle.revision_path
        )));
    }
    Ok(())
}

fn validate_evidence_row(
    scenario: &LifecycleScenario,
    row: &Value,
    evidence_id: &str,
    snapshot_id: &str,
    finding_ids: &[String],
) -> Result<(), String> {
    require_fields(
        scenario,
        row,
        &[
            "disposition",
            "evidence_id",
            "invalidated_sequence",
            "matching_finding_ids",
            "recorded_sequence",
            "snapshot_id",
            "state",
        ],
        "review evidence row",
    )?;
    if row.get("evidence_id").and_then(Value::as_str) != Some(evidence_id)
        || (!snapshot_id.is_empty()
            && row.get("snapshot_id").and_then(Value::as_str) != Some(snapshot_id))
        || row.get("disposition").and_then(Value::as_str) != Some("changes_requested")
        || row.get("matching_finding_ids") != Some(&json!(finding_ids))
        || row.get("state").and_then(Value::as_str) != Some("current")
        || !row.get("invalidated_sequence").is_some_and(Value::is_null)
        || row
            .get("recorded_sequence")
            .and_then(Value::as_u64)
            .is_none()
    {
        return Err(scenario.decorate(format!("review evidence attribution drifted: {row}")));
    }
    Ok(())
}

fn validate_tool_failure(
    scenario: &LifecycleScenario,
    record: &ToolCallWireRecord,
    expected_code: &str,
) -> Result<(), String> {
    let error = match &record.outcome {
        ToolCallOutcome::Failure(error) if error.class == FailureClass::McpTool => error,
        outcome => {
            return Err(scenario.decorate(format!(
                "expected MCP tool failure {expected_code}, observed {outcome:?}"
            )));
        }
    };
    let result = record
        .raw_response
        .get("result")
        .ok_or_else(|| scenario.decorate("tool failure escaped MCP result framing"))?;
    if record.raw_response.get("error").is_some()
        || result.get("isError").and_then(Value::as_bool) != Some(true)
        || error.response.as_ref() != Some(result)
    {
        return Err(scenario.decorate(format!(
            "tool failure escaped JSON-RPC/MCP framing: {}",
            record.raw_response
        )));
    }
    let failure = error
        .structured_tool_failure()
        .map_err(|detail| scenario.decorate(detail))?;
    require_fields(
        scenario,
        failure,
        &["code", "message", "retryable"],
        "ToolFailure",
    )?;
    if failure.get("code").and_then(Value::as_str) != Some(expected_code)
        || failure.get("retryable").and_then(Value::as_bool) != Some(false)
    {
        return Err(scenario.decorate(format!("tool failure code/retryability drifted: {failure}")));
    }
    let encoded = serde_json::to_vec(failure).map_err(|error| error.to_string())?;
    if encoded.len() > 4096 {
        return Err(scenario.decorate(format!(
            "ToolFailure exceeded the bounded diagnostic shape: {} bytes",
            encoded.len()
        )));
    }
    Ok(())
}

fn require_unchanged_status(
    scenario: &LifecycleScenario,
    before: &Value,
    after: &Value,
    label: &str,
) -> Result<(), String> {
    if before.get("structuredContent") != after.get("structuredContent") {
        return Err(scenario.decorate(format!(
            "{label} mutated public status: before={before}, after={after}"
        )));
    }
    Ok(())
}

fn reject_changed_retry_without_public_effect(
    scenario: &mut LifecycleScenario,
    review: &Action,
    outcome: &str,
    report: Value,
    label: &str,
) -> Result<(), String> {
    let before = scenario.status("P01")?;
    let rejected = scenario.submit_review_recorded(review, outcome, report)?;
    validate_tool_failure(scenario, &rejected, "coordination_rejected")?;
    let after = scenario.status("P01")?;
    require_unchanged_status(scenario, &before, &after, label)
}

fn require_action(
    scenario: &LifecycleScenario,
    action: &Action,
    role: &str,
    operation: &str,
    stage: &str,
) -> Result<(), String> {
    if action.path != "P01"
        || action.role != role
        || action.action != operation
        || action.stage != stage
    {
        return Err(scenario.decorate(format!("unexpected public action: {action:?}")));
    }
    Ok(())
}

fn required_pointer<'a>(
    scenario: &LifecycleScenario,
    value: &'a Value,
    pointer: &str,
) -> Result<&'a Value, String> {
    value
        .pointer(pointer)
        .ok_or_else(|| scenario.decorate(format!("response omitted {pointer}: {value}")))
}

fn require_u64(
    scenario: &LifecycleScenario,
    value: &Value,
    pointer: &str,
    expected: u64,
) -> Result<(), String> {
    if value.pointer(pointer).and_then(Value::as_u64) != Some(expected) {
        return Err(scenario.decorate(format!("expected {pointer}={expected}, observed {value}")));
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
        .ok_or_else(|| scenario.decorate(format!("response omitted string {field}: {value}")))
}

fn string_array(
    scenario: &LifecycleScenario,
    value: &Value,
    field: &str,
) -> Result<Vec<String>, String> {
    value
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate(format!("response omitted array {field}: {value}")))?
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| scenario.decorate(format!("{field} contained a non-string")))
        })
        .collect()
}

fn require_canonical_uuid(scenario: &LifecycleScenario, value: &str) -> Result<(), String> {
    let parsed = uuid::Uuid::parse_str(value)
        .map_err(|error| scenario.decorate(format!("invalid UUID {value:?}: {error}")))?;
    if parsed.to_string() != value {
        return Err(scenario.decorate(format!("UUID is not canonical lowercase: {value}")));
    }
    Ok(())
}

fn require_fields(
    scenario: &LifecycleScenario,
    value: &Value,
    expected: &[&str],
    label: &str,
) -> Result<(), String> {
    let observed = value
        .as_object()
        .ok_or_else(|| scenario.decorate(format!("{label} is not an object: {value}")))?
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if observed != expected {
        return Err(scenario.decorate(format!(
            "{label} fields drifted: expected {expected:?}, observed {observed:?}: {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn success_is_error_accepts_only_absent_or_boolean_false() {
        use super::has_valid_success_is_error;
        use serde_json::{Value, json};

        assert!(has_valid_success_is_error(&json!({})));
        assert!(has_valid_success_is_error(&json!({"isError": false})));

        for invalid in [Value::Null, Value::Bool(true), json!(0), json!("false")] {
            assert!(
                !has_valid_success_is_error(&json!({"isError": invalid})),
                "accepted invalid success isError marker {invalid}"
            );
        }
    }
}
