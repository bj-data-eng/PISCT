use std::path::Path;

use serde_json::{Value, json};

use super::LifecycleScenario;

pub(super) const SCENARIO_ID: &str = "selectable-multilevel-review-transport";

const RERUN: &str = "PISCT_CONFORMANCE_SCENARIO=selectable-multilevel-review-transport \
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture";

pub(super) fn run() -> Result<(), String> {
    let mut scenario = LifecycleScenario::new(SCENARIO_ID, RERUN)?;
    scenario.commit_implementation(
        Path::new("Cargo.toml"),
        "[package]\nname = \"selectable-conformance\"\nversion = \"1.0.0\"\n",
        "test(conformance): establish selectable version",
    )?;
    scenario.install_strict_import_packet()?;

    let workspace = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    require_concise(
        &scenario,
        &workspace,
        "registered=false allocation_cursor=- projects=0",
    )?;
    let imported = scenario.call(
        "admin_import",
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 0
        }),
    )?;
    require_exact_json_mirror(&scenario, &imported)?;
    require_pointer(
        &scenario,
        &imported,
        "/structuredContent/packet_digest",
        "sha256:c5b479af911e1c27154dd00ebe9d5c12c8817232b3d926b3f15c608254b8dc8d",
    )?;
    if imported
        .pointer("/structuredContent/document_count")
        .and_then(Value::as_u64)
        != Some(6)
    {
        return Err(scenario.decorate(format!(
            "selectable import did not contain both exact task documents: {imported}"
        )));
    }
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

    let first_task_inspection = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01"}),
    )?;
    let repeated_task_inspection = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01"}),
    )?;
    if first_task_inspection != repeated_task_inspection {
        return Err(scenario.decorate("repeated task inspection changed the read-only inventory"));
    }
    let eligible_tasks = first_task_inspection
        .pointer("/structuredContent/eligible_tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("task inspection omitted eligible_tasks"))?;
    let task_paths = eligible_tasks
        .iter()
        .map(|task| task.get("path").and_then(Value::as_str))
        .collect::<Vec<_>>();
    if task_paths != [Some("P01/I01/S01/C01/T01"), Some("P01/I01/S01/C01/T02")] {
        return Err(scenario.decorate(format!(
            "task inspection did not return both independent actions: {first_task_inspection}"
        )));
    }
    let first_checkout = eligible_tasks[0]
        .get("checkout_request")
        .cloned()
        .ok_or_else(|| scenario.decorate("first task omitted its checkout request"))?;
    let first_reserved = scenario.call("coordinator_next", first_checkout.clone())?;
    require_exact_json_mirror(&scenario, &first_reserved)?;
    require_pointer(
        &scenario,
        &first_reserved,
        "/structuredContent/checkout/disposition",
        "reserved",
    )?;
    let first_retry = scenario.call("coordinator_next", first_checkout)?;
    if first_retry != first_reserved {
        return Err(scenario.decorate("first exact checkout retry changed its reserved receipt"));
    }
    let worker =
        super::Action::from_result(&first_reserved).map_err(|error| scenario.decorate(error))?;
    require_action(&scenario, &worker, "worker", "implement", "implementation")?;
    scenario.prompt(&worker)?;
    let first_commit = scenario.commit_implementation(
        Path::new("src/selectable_transport_fixture.rs"),
        "pub fn selectable_transport_fixture() {}\n",
        "test(conformance): implement first imported task",
    )?;

    let second_worktree = scenario.add_linked_worktree("second-independent-task")?;
    let second_inspection = scenario.call_from(
        &second_worktree,
        "coordinator_next",
        json!({"mode": "inspect", "scope": "P01"}),
    )?;
    require_exact_json_mirror(&scenario, &second_inspection)?;
    require_pointer(
        &scenario,
        &second_inspection,
        "/structuredContent/assignment/path",
        "P01/I01/S01/C01/T01",
    )?;
    let second_tasks = second_inspection
        .pointer("/structuredContent/eligible_tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("second worktree inspection omitted eligible_tasks"))?;
    if second_tasks.len() != 1
        || second_tasks[0].get("path").and_then(Value::as_str) != Some("P01/I01/S01/C01/T02")
    {
        return Err(scenario.decorate(format!(
            "second worktree did not retain the independent second task: {second_inspection}"
        )));
    }
    let second_checkout = second_tasks[0]
        .get("checkout_request")
        .cloned()
        .ok_or_else(|| scenario.decorate("second task omitted its checkout request"))?;
    let second_reserved = scenario.call_from(
        &second_worktree,
        "coordinator_next",
        second_checkout.clone(),
    )?;
    require_exact_json_mirror(&scenario, &second_reserved)?;
    require_pointer(
        &scenario,
        &second_reserved,
        "/structuredContent/checkout/disposition",
        "reserved",
    )?;
    let second_retry = scenario.call_from(&second_worktree, "coordinator_next", second_checkout)?;
    if second_retry != second_reserved {
        return Err(scenario.decorate("second exact checkout retry changed its reserved receipt"));
    }
    let second_worker =
        super::Action::from_result(&second_reserved).map_err(|error| scenario.decorate(error))?;
    require_action(
        &scenario,
        &second_worker,
        "worker",
        "implement",
        "implementation",
    )?;
    if second_worker.base_commit != first_commit {
        return Err(scenario.decorate(format!(
            "second independent checkout did not serialize after the first task commit: {second_reserved}"
        )));
    }
    let second_prompt = scenario.call_from(
        &second_worktree,
        "worker_prompt",
        action_guard(&second_worker),
    )?;
    require_concise(
        &scenario,
        &second_prompt,
        "role=worker action=implement stage=implementation",
    )?;
    scenario.commit_implementation_from(
        &second_worktree,
        Path::new("src/selectable_transport_fixture_second.rs"),
        "pub fn selectable_transport_fixture_second() {}\n",
        "test(conformance): implement second imported task",
    )?;

    verify_and_complete_worker(&mut scenario, None, &worker)?;
    verify_and_complete_worker(&mut scenario, Some(&second_worktree), &second_worker)?;

    let first_review = checkout_task_from(&mut scenario, None, "P01/I01/S01/C01/T01", "review")?;
    let second_review = checkout_task_from(
        &mut scenario,
        Some(&second_worktree),
        "P01/I01/S01/C01/T02",
        "review",
    )?;
    accept_review_from(&mut scenario, None, &first_review)?;
    accept_review_from(&mut scenario, Some(&second_worktree), &second_review)?;

    let (_, cycle_review) =
        checkout_scope_from_with_response(&mut scenario, &second_worktree, "P01/I01/S01/C01")?;
    accept_boundary_from(
        &mut scenario,
        &second_worktree,
        &cycle_review,
        "holistic_cycle_review",
    )?;
    complete_cycle_closure(&mut scenario, &second_worktree)?;

    let (_, initiative_review) =
        checkout_scope_from_with_response(&mut scenario, &second_worktree, "P01/I01")?;
    accept_boundary_from(
        &mut scenario,
        &second_worktree,
        &initiative_review,
        "initiative_review",
    )?;
    complete_sprawl(&mut scenario, &second_worktree)?;
    complete_finalization(&mut scenario, &second_worktree)?;

    let (_, project_review) =
        checkout_scope_from_with_response(&mut scenario, &second_worktree, "P01")?;
    accept_boundary_from(
        &mut scenario,
        &second_worktree,
        &project_review,
        "project_review",
    )?;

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

    scenario.finish()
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

fn action_guard(action: &super::Action) -> Value {
    json!({
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest
    })
}

fn accepted_review_request(action: &super::Action) -> Value {
    json!({
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest,
        "outcome": {
            "disposition": "accepted",
            "report": {
                "kind": if action.stage == "planning_review" { "planning" } else { "boundary" },
                "disposition": "clean"
            }
        }
    })
}

fn require_exact_json_mirror(scenario: &LifecycleScenario, result: &Value) -> Result<(), String> {
    if result.get("resultType").and_then(Value::as_str) != Some("complete")
        || result.get("isError").and_then(Value::as_bool) != Some(false)
    {
        return Err(scenario.decorate(format!(
            "result omitted the complete success envelope: {result}"
        )));
    }
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .filter(|content| content.len() == 1)
        .ok_or_else(|| {
            scenario.decorate(format!(
                "result omitted its single JSON text item: {result}"
            ))
        })?;
    let text = content[0]
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            scenario.decorate(format!("result JSON text item is malformed: {result}"))
        })?;
    let parsed: Value = serde_json::from_str(text).map_err(|error| {
        scenario.decorate(format!("result text was not JSON: {error}: {result}"))
    })?;
    if result.get("structuredContent") != Some(&parsed) {
        return Err(scenario.decorate(format!(
            "result text and structured content diverged: {result}"
        )));
    }
    Ok(())
}

fn verify_and_complete_worker(
    scenario: &mut LifecycleScenario,
    worktree: Option<&Path>,
    action: &super::Action,
) -> Result<(), String> {
    let call = |scenario: &mut LifecycleScenario, tool: &str, arguments: Value| {
        if let Some(worktree) = worktree {
            scenario.call_from(worktree, tool, arguments)
        } else {
            scenario.call(tool, arguments)
        }
    };
    call(scenario, "worker_verify", action_guard(action))?;
    call(scenario, "coordinator_verify", action_guard(action))?;
    call(
        scenario,
        "coordinator_submit",
        json!({
            "path": action.path,
            "generation": action.generation,
            "context_digest": action.context_digest,
            "outcome": {"disposition": "completed"}
        }),
    )?;
    Ok(())
}

fn checkout_task_from(
    scenario: &mut LifecycleScenario,
    worktree: Option<&Path>,
    path: &str,
    action: &str,
) -> Result<super::Action, String> {
    let inspect = if let Some(worktree) = worktree {
        scenario.call_from(
            worktree,
            "coordinator_next",
            json!({"mode": "inspect", "scope": "P01"}),
        )?
    } else {
        scenario.call(
            "coordinator_next",
            json!({"mode": "inspect", "scope": "P01"}),
        )?
    };
    require_exact_json_mirror(scenario, &inspect)?;
    let request = inspect
        .pointer("/structuredContent/eligible_tasks")
        .and_then(Value::as_array)
        .and_then(|tasks| {
            tasks.iter().find(|task| {
                task.get("path").and_then(Value::as_str) == Some(path)
                    && task.get("action").and_then(Value::as_str) == Some(action)
            })
        })
        .and_then(|task| task.get("checkout_request"))
        .cloned()
        .ok_or_else(|| {
            scenario.decorate(format!("inspection omitted {path} {action}: {inspect}"))
        })?;
    let reserved = if let Some(worktree) = worktree {
        scenario.call_from(worktree, "coordinator_next", request)?
    } else {
        scenario.call("coordinator_next", request)?
    };
    require_exact_json_mirror(scenario, &reserved)?;
    require_pointer(
        scenario,
        &reserved,
        "/structuredContent/checkout/disposition",
        "reserved",
    )?;
    super::Action::from_result(&reserved).map_err(|error| scenario.decorate(error))
}

fn accept_review_from(
    scenario: &mut LifecycleScenario,
    worktree: Option<&Path>,
    action: &super::Action,
) -> Result<(), String> {
    require_action(scenario, action, "reviewer", "review", "task_review")?;
    let call = |scenario: &mut LifecycleScenario, tool: &str, arguments: Value| {
        if let Some(worktree) = worktree {
            scenario.call_from(worktree, tool, arguments)
        } else {
            scenario.call(tool, arguments)
        }
    };
    let prompt = call(scenario, "reviewer_prompt", action_guard(action))?;
    require_concise(
        scenario,
        &prompt,
        "role=reviewer action=review stage=task_review",
    )?;
    call(scenario, "reviewer_verify", action_guard(action))?;
    call(scenario, "coordinator_verify", action_guard(action))?;
    call(
        scenario,
        "coordinator_submit",
        accepted_review_request(action),
    )?;
    Ok(())
}

fn checkout_scope_from(
    scenario: &mut LifecycleScenario,
    worktree: &Path,
    scope: &str,
) -> Result<super::Action, String> {
    checkout_scope_from_with_response(scenario, worktree, scope).map(|(_, action)| action)
}

fn checkout_scope_from_with_response(
    scenario: &mut LifecycleScenario,
    worktree: &Path,
    scope: &str,
) -> Result<(Value, super::Action), String> {
    let inspect = scenario.call_from(
        worktree,
        "coordinator_next",
        json!({"mode": "inspect", "scope": scope}),
    )?;
    require_exact_json_mirror(scenario, &inspect)?;
    let request = inspect
        .pointer("/structuredContent/scope_action/checkout_request")
        .cloned()
        .ok_or_else(|| scenario.decorate(format!("scope inspection omitted action: {inspect}")))?;
    let reserved = scenario.call_from(worktree, "coordinator_next", request)?;
    require_exact_json_mirror(scenario, &reserved)?;
    let action = super::Action::from_result(&reserved).map_err(|error| scenario.decorate(error))?;
    Ok((reserved, action))
}

fn accept_boundary_from(
    scenario: &mut LifecycleScenario,
    worktree: &Path,
    action: &super::Action,
    expected_stage: &str,
) -> Result<(), String> {
    require_action(scenario, action, "reviewer", "review", expected_stage)?;
    let prompt = scenario.call_from(worktree, "reviewer_prompt", action_guard(action))?;
    require_concise(
        scenario,
        &prompt,
        &format!("role=reviewer action=review stage={expected_stage}"),
    )?;
    scenario.call_from(worktree, "reviewer_verify", action_guard(action))?;
    scenario.call_from(worktree, "coordinator_verify", action_guard(action))?;
    scenario.call_from(
        worktree,
        "coordinator_submit",
        accepted_review_request(action),
    )?;
    Ok(())
}

fn complete_cycle_closure(scenario: &mut LifecycleScenario, worktree: &Path) -> Result<(), String> {
    let (publication_result, publication) =
        checkout_scope_from_with_response(scenario, worktree, "P01/I01/S01/C01")?;
    require_action(
        scenario,
        &publication,
        "coordinator",
        "publish",
        "cycle_publication",
    )?;
    let snapshot_digest = publication_result
        .pointer("/structuredContent/assignment/planning_snapshot_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication omitted planning snapshot digest"))?
        .to_owned();
    scenario.call_from(
        worktree,
        "coordinator_prompt",
        coordinator_action_guard(&publication),
    )?;
    let prepared = scenario.call_from(
        worktree,
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_prepare",
            "path": publication.path,
            "target": {"target": "fsck"},
            "snapshot_digest": snapshot_digest
        }}),
    )?;
    let preparation = prepared
        .pointer("/structuredContent/publication_preparation")
        .ok_or_else(|| scenario.decorate("cycle publication omitted preparation receipt"))?;
    let expected_head = preparation
        .get("expected_head")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication preparation omitted expected head"))?
        .to_owned();
    let prepared_operation_digest = preparation
        .get("prepared_operation_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication preparation omitted digest"))?
        .to_owned();
    scenario.call_from(
        worktree,
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_attestation",
            "path": publication.path,
            "target": {"target": "fsck"},
            "snapshot_digest": snapshot_digest,
            "expected_head": expected_head,
            "prepared_operation_digest": prepared_operation_digest,
            "one_use_proof": "selectable-cycle-publication"
        }}),
    )?;
    scenario.call_from(worktree, "coordinator_verify", action_guard(&publication))?;
    scenario.call_from(
        worktree,
        "coordinator_submit",
        completed_request(&publication),
    )?;

    let cleanup = checkout_scope_from(scenario, worktree, "P01/I01/S01/C01")?;
    require_action(scenario, &cleanup, "coordinator", "verify", "cycle_cleanup")?;
    let cleanup_prompt = scenario.call_from(
        worktree,
        "coordinator_prompt",
        coordinator_action_guard(&cleanup),
    )?;
    scenario.call_from(worktree, "coordinator_verify", action_guard(&cleanup))?;
    scenario.call_from(
        worktree,
        "coordinator_submit",
        json!({
            "path": cleanup.path,
            "generation": cleanup.generation,
            "context_digest": cleanup.context_digest,
            "outcome": super::lifecycle::cleanup_submission_outcome(
                &cleanup,
                &cleanup_prompt,
                worktree,
            )?
        }),
    )?;
    Ok(())
}

fn complete_sprawl(scenario: &mut LifecycleScenario, worktree: &Path) -> Result<(), String> {
    let sprawl = checkout_scope_from(scenario, worktree, "P01/I01")?;
    require_action(scenario, &sprawl, "reviewer", "review", "sprawl_review")?;
    scenario.call_from(worktree, "reviewer_prompt", action_guard(&sprawl))?;
    scenario.call_from(worktree, "reviewer_verify", action_guard(&sprawl))?;
    scenario.call_from(worktree, "coordinator_verify", action_guard(&sprawl))?;
    scenario.call_from(worktree, "coordinator_submit", completed_request(&sprawl))?;
    Ok(())
}

fn complete_finalization(scenario: &mut LifecycleScenario, worktree: &Path) -> Result<(), String> {
    let finalization = checkout_scope_from(scenario, worktree, "P01")?;
    require_action(
        scenario,
        &finalization,
        "coordinator",
        "publish",
        "project_finalization",
    )?;
    scenario.call_from(
        worktree,
        "coordinator_prompt",
        coordinator_action_guard(&finalization),
    )?;
    scenario.commit_implementation_from(
        worktree,
        Path::new("Cargo.toml"),
        "[package]\nname = \"selectable-conformance\"\nversion = \"1.0.1\"\n",
        "test(conformance): finalize selectable fixture",
    )?;
    scenario.call_from(worktree, "coordinator_verify", action_guard(&finalization))?;
    scenario.call_from(
        worktree,
        "coordinator_submit",
        completed_request(&finalization),
    )?;
    Ok(())
}

fn completed_request(action: &super::Action) -> Value {
    json!({
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest,
        "outcome": {"disposition": "completed"}
    })
}

fn coordinator_action_guard(action: &super::Action) -> Value {
    json!({
        "mode": "assignment",
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest
    })
}
