use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{
    Action, EXPECTED_TOOLS, LifecycleScenario,
    client::{ToolCallOutcome, ToolCallWireRecord},
    contract::{
        validate_compact_help, validate_discovery, validate_help_descriptor,
        validate_structured_review_shapes,
    },
    error::FailureClass,
    revision_paths,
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

    let author = scenario.start("P01", "Structured Review Transport")?;
    require_action(
        &scenario,
        &author,
        "coordinator",
        "author",
        "authored_planning",
    )?;
    author_fixture(&mut scenario, "P01")?;
    scenario.submit(&author, "completed")?;
    scenario.submit(&author, "accepted")?;

    let project_section = objective_section(&mut scenario, "P01/V01")?;
    let task_section = objective_section(&mut scenario, "P01/I01/S01/C01/T01/V01")?;
    let project_oracle = FindingOracle {
        revision_path: "P01/V01".into(),
        section_id: project_section,
        severity: "high",
        summary: "Project contract mismatch",
        detail: "Project detail\nsecond line",
    };
    let task_oracle = FindingOracle {
        revision_path: "P01/I01/S01/C01/T01/V01".into(),
        section_id: task_section,
        severity: "medium",
        summary: "Task contract mismatch",
        detail: "Task detail\nsecond line",
    };

    let review = scenario.next("P01")?;
    require_action(&scenario, &review, "reviewer", "review", "planning_review")?;
    scenario.prompt(&review)?;
    let authored_report = json!({
        "disposition": "changes_requested",
        "findings": [
            authored_finding(&task_oracle, "  Task contract mismatch  ", "Task detail\r\nsecond line"),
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
        closed_review_result(&scenario, returned_structured, "changes_requested", 2)?;
    let evidence_id = required_string(&scenario, returned_receipt, "evidence_id")?;
    let snapshot_id = required_string(&scenario, returned_receipt, "snapshot_id")?;
    let finding_ids = string_array(&scenario, returned_receipt, "finding_ids")?;
    require_canonical_uuid(&scenario, &evidence_id)?;
    require_canonical_uuid(&scenario, &snapshot_id)?;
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
            authored_finding(
                &task_oracle,
                "Task contract mismatch",
                "Task detail\nsecond line",
            )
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
    require_u64(&scenario, records, "/findings/total", 2)?;
    require_u64(&scenario, records, "/evidence/total", 1)?;
    let review_cursor = records
        .get("review_cursor")
        .and_then(Value::as_u64)
        .ok_or_else(|| scenario.decorate("review page omitted review_cursor"))?;
    let finding_after = records
        .pointer("/findings/next_after")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("first finding page omitted continuation cursor"))?
        .to_owned();
    if !records
        .pointer("/evidence/next_after")
        .is_some_and(Value::is_null)
    {
        return Err(scenario.decorate("one-item evidence page unexpectedly had a continuation"));
    }
    let second_page = status_page(
        &mut scenario,
        Some(finding_after),
        None,
        1,
        Some(review_cursor),
    )?;
    let second_records = required_pointer(
        &scenario,
        &second_page,
        "/structuredContent/scope/review_records",
    )?;
    require_u64(&scenario, second_records, "/review_cursor", review_cursor)?;
    require_u64(&scenario, second_records, "/findings/total", 2)?;
    require_u64(&scenario, second_records, "/evidence/total", 1)?;

    let mut rows = BTreeMap::new();
    for page in [&first_page, &second_page] {
        let items = required_pointer(
            &scenario,
            page,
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
            return Err(
                scenario.decorate(format!("paged findings repeated revision {revision_path}"))
            );
        }
    }
    validate_authored_row(
        &scenario,
        rows.get(&project_oracle.revision_path)
            .ok_or_else(|| scenario.decorate("page omitted project finding"))?,
        &project_oracle,
        &finding_ids[0],
    )?;
    validate_authored_row(
        &scenario,
        rows.get(&task_oracle.revision_path)
            .ok_or_else(|| scenario.decorate("page omitted task finding"))?,
        &task_oracle,
        &finding_ids[1],
    )?;
    for page in [&first_page, &second_page] {
        let evidence = required_pointer(
            &scenario,
            page,
            "/structuredContent/scope/review_records/evidence/items/0",
        )?;
        validate_evidence_row(
            &scenario,
            evidence,
            &evidence_id,
            &snapshot_id,
            &finding_ids,
        )?;
    }
    require_u64(
        &scenario,
        required_pointer(&scenario, &first_page, "/structuredContent/scope")?,
        "/finding_count",
        2,
    )?;
    require_u64(
        &scenario,
        required_pointer(&scenario, &first_page, "/structuredContent/scope")?,
        "/current_changes_requested_evidence_count",
        1,
    )?;

    let compact_record = scenario.call_recorded("coordinator_status", json!({"path": "P01"}))?;
    let compact = successful_tool_result(&scenario, &compact_record, "coordinator_status")?;
    if compact.get("structuredContent").is_some() {
        return Err(scenario.decorate("compact status returned authored structured detail"));
    }
    let compact_text = compact
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("compact status omitted text content"))?;
    for expected in [
        "findings current=2 shown=2 truncated=false",
        "evidence current_clean=0 current_changes_requested=1",
    ] {
        if !compact_text.contains(expected) {
            return Err(scenario.decorate(format!(
                "compact status omitted {expected:?}: {compact_text}"
            )));
        }
    }
    for summary in [project_oracle.summary, task_oracle.summary] {
        if !compact_text.contains(summary) {
            return Err(scenario.decorate(format!(
                "compact status omitted its bounded current-finding summary {summary:?}"
            )));
        }
    }
    for authored in [project_oracle.detail, task_oracle.detail] {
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

    let before_invalid = scenario.status("P01")?;
    let invalid = scenario.submit_review_recorded(
        &review,
        "returned",
        json!({"disposition": "changes_requested", "findings": []}),
    )?;
    validate_tool_failure(&scenario, &invalid, "invalid_input")?;
    let after_invalid = scenario.status("P01")?;
    require_unchanged_status(&scenario, &before_invalid, &after_invalid, "invalid report")?;

    let revised_author = scenario.next("P01")?;
    require_action(
        &scenario,
        &revised_author,
        "coordinator",
        "author",
        "authored_planning",
    )?;
    scenario.prompt(&revised_author)?;
    scenario.replace_objective(
        "P01",
        1,
        &project_oracle.section_id,
        "Resolve the project review contract.",
    )?;
    scenario.publish_revision("P01", 2)?;
    scenario.replace_objective(
        "P01/I01/S01/C01/T01",
        1,
        &task_oracle.section_id,
        "Resolve the task review contract.",
    )?;
    scenario.publish_revision("P01/I01/S01/C01/T01", 2)?;
    let revised = revision_paths("P01", 1, 1)
        .into_iter()
        .map(|path| match path.as_str() {
            "P01/V01" => "P01/V02".to_owned(),
            "P01/I01/S01/C01/T01/V01" => "P01/I01/S01/C01/T01/V02".to_owned(),
            _ => path,
        })
        .collect::<Vec<_>>();
    scenario.publish_snapshot("P01", &revised)?;
    scenario.submit(&revised_author, "completed")?;
    scenario.submit(&revised_author, "accepted")?;

    let clean_review = scenario.next("P01")?;
    require_action(
        &scenario,
        &clean_review,
        "reviewer",
        "review",
        "planning_review",
    )?;
    scenario.prompt(&clean_review)?;
    scenario.submit(&clean_review, "completed")?;
    let clean = scenario.submit_review_recorded(
        &clean_review,
        "accepted",
        json!({"disposition": "clean", "findings": []}),
    )?;
    let clean_structured = successful_structured(&scenario, &clean)?;
    let clean_receipt = closed_review_result(&scenario, clean_structured, "clean", 0)?;
    require_canonical_uuid(
        &scenario,
        &required_string(&scenario, clean_receipt, "evidence_id")?,
    )?;
    require_canonical_uuid(
        &scenario,
        &required_string(&scenario, clean_receipt, "snapshot_id")?,
    )?;
    let final_status = scenario.status("P01")?;
    let final_scope = required_pointer(&scenario, &final_status, "/structuredContent/scope")?;
    require_u64(&scenario, final_scope, "/finding_count", 0)?;
    require_u64(&scenario, final_scope, "/current_clean_evidence_count", 1)?;
    require_u64(
        &scenario,
        final_scope,
        "/current_changes_requested_evidence_count",
        0,
    )?;
    if final_scope.get("findings_truncated") != Some(&Value::Bool(false)) {
        return Err(scenario.decorate(format!(
            "final status omitted false truncation state: {final_scope}"
        )));
    }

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
    for expected in EXPECTED_TOOLS {
        let descriptor = descriptors
            .iter()
            .find(|tool| tool.get("name").and_then(Value::as_str) == Some(expected.name))
            .ok_or_else(|| scenario.decorate(format!("tools/list omitted {}", expected.name)))?;
        let compact = scenario.call(
            "tool_help",
            json!({"tool": expected.name, "format": "summary"}),
        )?;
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
        validate_compact_help(expected.name, text).map_err(|error| scenario.decorate(error))?;
        let json_help = scenario.call(
            "tool_help",
            json!({"tool": expected.name, "format": "json"}),
        )?;
        if json_help
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|content| !content.is_empty())
        {
            return Err(
                scenario.decorate(format!("{} JSON help returned text content", expected.name))
            );
        }
        validate_help_descriptor(
            descriptor,
            json_help.get("structuredContent").unwrap_or(&Value::Null),
        )
        .map_err(|error| scenario.decorate(format!("{}: {error}", expected.name)))?;
    }
    Ok(())
}

fn author_fixture(scenario: &mut LifecycleScenario, project: &str) -> Result<(), String> {
    scenario.insert_objective(project, "Exercise the structured review transport.")?;
    for (path, title) in [
        (format!("{project}/I01"), "Review Initiative"),
        (format!("{project}/I01/S01"), "Review Sequence"),
        (format!("{project}/I01/S01/C01"), "Review Cycle"),
        (format!("{project}/I01/S01/C01/T01"), "Review Task"),
    ] {
        scenario.create_document(&path, title)?;
        scenario.insert_objective(&path, &format!("Complete {path}."))?;
    }
    for path in [
        project.to_owned(),
        format!("{project}/I01"),
        format!("{project}/I01/S01"),
        format!("{project}/I01/S01/C01"),
        format!("{project}/I01/S01/C01/T01"),
    ] {
        scenario.publish_revision(&path, 1)?;
    }
    scenario.publish_snapshot(project, &revision_paths(project, 1, 1))
}

fn objective_section(scenario: &mut LifecycleScenario, revision: &str) -> Result<String, String> {
    let document = scenario.document(revision)?;
    document
        .pointer("/structuredContent/sections")
        .and_then(Value::as_array)
        .and_then(|sections| {
            sections
                .iter()
                .find(|section| section.get("kind").and_then(Value::as_str) == Some("objective"))
        })
        .and_then(|section| section.get("section_id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| scenario.decorate(format!("revision {revision} omitted objective section")))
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
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("submit success omitted its JSON text result"))?;
    let parsed = serde_json::from_str::<Value>(text)
        .map_err(|error| scenario.decorate(format!("submit text is not JSON: {error}")))?;
    if &parsed != structured {
        return Err(scenario.decorate(format!(
            "submit text and structured content disagree: text={parsed}, structured={structured}"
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
            "context_digest",
            "detail",
            "operation",
            "path",
            "review_report",
            "workspace_cursor",
        ],
        "planning-review result",
    )?;
    if result.get("path").and_then(Value::as_str) != Some("P01")
        || result.get("operation").and_then(Value::as_str) != Some("coordinator_submit")
        || result.get("detail").and_then(Value::as_str) != Some(disposition)
        || result
            .get("context_digest")
            .and_then(Value::as_str)
            .is_none()
        || result
            .get("workspace_cursor")
            .and_then(Value::as_u64)
            .is_none()
    {
        return Err(scenario.decorate(format!("planning-review result fields drifted: {result}")));
    }
    let receipt = result
        .get("review_report")
        .ok_or_else(|| scenario.decorate("planning-review result omitted receipt"))?;
    require_fields(
        scenario,
        receipt,
        &["disposition", "evidence_id", "finding_ids", "snapshot_id"],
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
            "path": "P01",
            "format": "json",
            "review_page": {
                "finding_after": finding_after,
                "evidence_after": evidence_after,
                "limit": limit,
                "review_cursor": review_cursor
            }
        }),
    )?;
    successful_tool_result(scenario, &record, "coordinator_status").cloned()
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
        || row.get("snapshot_id").and_then(Value::as_str) != Some(snapshot_id)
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
        || row.get("snapshot_id").and_then(Value::as_str) != Some(snapshot_id)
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
    use super::*;

    #[test]
    fn success_is_error_accepts_only_absent_or_boolean_false() {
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
