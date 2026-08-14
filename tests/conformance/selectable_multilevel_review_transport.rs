use std::path::Path;

use serde_json::{Value, json};

use super::LifecycleScenario;

pub(super) const SCENARIO_ID: &str = "selectable-multilevel-review-transport";

const RERUN: &str = "SURGEIST_CONFORMANCE_SCENARIO=selectable-multilevel-review-transport \
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture";

pub(super) fn run() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new(SCENARIO_ID, RERUN)?;
    scenario.install_strict_import_packet()?;

    let workspace = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    require_concise(
        &scenario,
        &workspace,
        "registered=false allocation_cursor=- projects=0",
    )?;
    scenario.call(
        "admin_import",
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 0
        }),
    )?;
    scenario.call("coordinator_start", json!({"path": "P01"}))?;

    let inspection = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01"}),
    )?;
    require_pointer(&scenario, &inspection, "/structuredContent/mode", "inspect")?;
    require_pointer(
        &scenario,
        &inspection,
        "/structuredContent/checkout/disposition",
        "inspected",
    )?;
    if inspection
        .pointer("/structuredContent/assignment")
        .is_some_and(|value| !value.is_null())
    {
        return Err(scenario.decorate("inspection mutated state by returning a live assignment"));
    }
    require_pointer(
        &scenario,
        &inspection,
        "/structuredContent/scope_action/role",
        "reviewer",
    )?;

    let review = scenario.next("P01")?;
    if review.role != "reviewer" || review.action != "review" || review.stage != "planning_review" {
        return Err(scenario.decorate(format!("planning review selection drifted: {review:?}")));
    }
    let guard = json!({
        "path": review.path,
        "generation": review.generation,
        "context_digest": review.context_digest
    });
    let prompt = scenario.call("reviewer_prompt", guard.clone())?;
    require_concise(
        &scenario,
        &prompt,
        "role=reviewer action=review stage=planning_review",
    )?;
    scenario.restart()?;
    let restarted_prompt = scenario.call("reviewer_prompt", guard)?;
    if prompt != restarted_prompt {
        return Err(scenario.decorate("restart changed the frozen reviewer prompt"));
    }
    scenario.call(
        "reviewer_verify",
        json!({
            "path": review.path,
            "generation": review.generation,
            "context_digest": review.context_digest
        }),
    )?;

    let accepted = scenario.submit(&review, "accepted")?;
    require_pointer(
        &scenario,
        &accepted,
        "/structuredContent/operation",
        "submitted",
    )?;
    require_pointer(
        &scenario,
        &accepted,
        "/structuredContent/outcome",
        "accepted",
    )?;
    require_pointer(
        &scenario,
        &accepted,
        "/structuredContent/review_receipt/kind",
        "planning",
    )?;
    if accepted
        .get("content")
        .and_then(Value::as_array)
        .is_none_or(|content| !content.is_empty())
    {
        return Err(scenario.decorate("submit receipt was redundantly mirrored into content"));
    }
    let retry = scenario.submit(&review, "accepted")?;
    if accepted != retry {
        return Err(scenario.decorate("exact accepted-review retry changed its durable receipt"));
    }

    let worker = scenario.next("P01")?;
    require_action(&scenario, &worker, "worker", "implement", "implementation")?;
    scenario.prompt(&worker)?;
    scenario.commit_implementation(
        Path::new("src/selectable_transport_fixture.rs"),
        "pub fn selectable_transport_fixture() {}\n",
        "test(conformance): implement imported task",
    )?;
    scenario.call(
        "worker_verify",
        json!({
            "path": worker.path,
            "generation": worker.generation,
            "context_digest": worker.context_digest
        }),
    )?;
    scenario.verify(&worker)?;
    scenario.submit(&worker, "completed")?;

    for (scope, role, operation, expected_stage) in [
        ("P01/I01/S01/C01/T01", "reviewer", "review", "task_review"),
        (
            "P01/I01/S01/C01",
            "reviewer",
            "review",
            "holistic_cycle_review",
        ),
        ("P01/I01", "reviewer", "review", "initiative_sprawl_review"),
        ("P01", "reviewer", "review", "semver_classification"),
    ] {
        let boundary = scenario.next(scope)?;
        require_action(&scenario, &boundary, role, operation, expected_stage)?;
        scenario.prompt(&boundary)?;
        scenario.call(
            "reviewer_verify",
            json!({
                "path": boundary.path,
                "generation": boundary.generation,
                "context_digest": boundary.context_digest
            }),
        )?;
        scenario.verify(&boundary)?;
        scenario.submit(&boundary, "accepted")?;
    }

    for (arguments, marker) in [
        (
            json!({"concern": "workspace"}),
            "registered=true allocation_cursor=1 projects=1",
        ),
        (
            json!({"concern": "scope", "path": "P01"}),
            "changes_requested_evidence=0",
        ),
        (
            json!({"concern": "review_records", "path": "P01"}),
            "evidence_total=1",
        ),
    ] {
        let status = scenario.call("coordinator_status", arguments)?;
        require_concise(&scenario, &status, marker)?;
    }
    let recovery = scenario.call(
        "coordinator_status",
        json!({"concern": "recovery", "path": "P01"}),
    )?;
    if recovery.get("structuredContent").is_none() || recovery.pointer("/content/0").is_some() {
        return Err(scenario.decorate("recovery concern violated its structured-only contract"));
    }

    scenario.finish()?;
    super::reviewed_sequence_transport::run()
}

fn require_action(
    scenario: &LifecycleScenario,
    action: &super::Action,
    role: &str,
    operation: &str,
    stage: &str,
) -> Result<(), String> {
    if action.role != role || action.action != operation || action.stage != stage {
        return Err(scenario.decorate(format!("unexpected selectable action: {action:?}")));
    }
    Ok(())
}

fn require_concise(
    scenario: &LifecycleScenario,
    result: &Value,
    marker: &str,
) -> Result<(), String> {
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate(format!("concise result omitted text: {result}")))?;
    if result.get("structuredContent").is_some() || !text.contains(marker) {
        return Err(scenario.decorate(format!("concise result omitted {marker:?}: {result}")));
    }
    Ok(())
}

fn require_pointer(
    scenario: &LifecycleScenario,
    result: &Value,
    pointer: &str,
    expected: &str,
) -> Result<(), String> {
    if result.pointer(pointer).and_then(Value::as_str) != Some(expected) {
        return Err(scenario.decorate(format!("{pointer} did not equal {expected:?}: {result}")));
    }
    Ok(())
}
