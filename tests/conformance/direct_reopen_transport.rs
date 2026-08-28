use std::{collections::BTreeSet, path::Path};

use serde_json::{Value, json};

use super::{Action, LifecycleScenario, validate_discovery};

pub(super) const SCENARIO_ID: &str = "direct-pisct-reopen-transport";

const RERUN: &str = "PISCT_CONFORMANCE_SCENARIO=direct-pisct-reopen-transport \
cargo test --offline --locked --test mcp_conformance fast -- --exact --nocapture";

const PROJECT: &str = "P01";
const INITIATIVE: &str = "P01/I01";
const SEQUENCE: &str = "P01/I01/S01";
const CYCLE: &str = "P01/I01/S01/C01";
const FIRST_TASK: &str = "P01/I01/S01/C01/T01";
const SECOND_TASK: &str = "P01/I01/S01/C01/T02";
const SPECIFICATION_SECTION_ID: &str = "01890f4e-7b6a-7001-8000-000000000001";

pub(super) fn run() -> Result<(), String> {
    for (path, kind, generation, opened) in [
        (PROJECT, "project", 4, &[][..]),
        (INITIATIVE, "initiative", 1, &[PROJECT][..]),
        (SEQUENCE, "sequence", 1, &[PROJECT, INITIATIVE][..]),
        (CYCLE, "cycle", 1, &[PROJECT, INITIATIVE][..]),
        (FIRST_TASK, "task", 1, &[PROJECT, INITIATIVE, CYCLE][..]),
    ] {
        exercise_scope(path, kind, generation, opened)?;
    }
    Ok(())
}

fn exercise_scope(path: &str, kind: &str, generation: u64, opened: &[&str]) -> Result<(), String> {
    let label = format!("direct-reopen-{kind}");
    let mut scenario = LifecycleScenario::new(&label, RERUN)?;
    scenario.commit_implementation(
        Path::new("Cargo.toml"),
        "[package]\nname = \"direct-reopen-fixture\"\nversion = \"1.0.0\"\n",
        "test(conformance): establish direct reopen version",
    )?;
    validate_contract(&mut scenario)?;
    prepare_closed_hierarchy(&mut scenario)?;

    let request = json!({
        "path": path,
        "expected_generation": generation,
        "reason": format!("Reopen the {kind} through raw stdio conformance")
    });
    let before_stale = hierarchy_statuses(&mut scenario)?;
    let stale = scenario.call_rejected(
        "coordinator_reopen",
        json!({
            "path": path,
            "expected_generation": generation + 2,
            "reason": format!("Stale {kind} generation must not write")
        }),
    )?;
    let failure = stale
        .structured_tool_failure()
        .map_err(|error| scenario.decorate(error))?;
    if failure.get("code").and_then(Value::as_str) != Some("stale_generation") {
        return Err(scenario.decorate(format!(
            "stale direct reopen did not use the stale-generation partition: {failure}"
        )));
    }
    let after_stale = hierarchy_statuses(&mut scenario)?;
    if after_stale != before_stale {
        return Err(scenario.decorate(format!(
            "stale direct reopen changed hierarchy state: before={before_stale:?}, after={after_stale:?}"
        )));
    }

    let reopened = scenario.call("coordinator_reopen", request.clone())?;
    require_reopen_receipt(&scenario, &reopened, path, kind, generation, opened)?;

    let retry = scenario.call("coordinator_reopen", request.clone())?;
    if retry != reopened {
        return Err(scenario.decorate("exact reopen retry changed its byte-equivalent receipt"));
    }

    let changed = scenario.call_rejected(
        "coordinator_reopen",
        json!({
            "path": path,
            "expected_generation": generation,
            "reason": format!("Changed {kind} reopen intent")
        }),
    )?;
    let failure = changed
        .structured_tool_failure()
        .map_err(|error| scenario.decorate(error))?;
    if failure.get("code").and_then(Value::as_str) != Some("coordination_rejected") {
        return Err(scenario.decorate(format!(
            "changed occupied reopen request did not fail closed: {failure}"
        )));
    }

    if kind == "task" {
        reclose_task_in_fresh_order(&mut scenario)?;
    }

    let before_rebuild = hierarchy_statuses(&mut scenario)?;
    scenario.rebuild_projections_and_restart()?;
    let rebuilt = hierarchy_statuses(&mut scenario)?;
    if rebuilt != before_rebuild {
        return Err(scenario.decorate(format!(
            "projection rebuild changed direct-reopen state: before={before_rebuild:?}, rebuilt={rebuilt:?}"
        )));
    }
    let rebuilt_retry = scenario.call("coordinator_reopen", request)?;
    if rebuilt_retry != reopened {
        return Err(
            scenario.decorate("projection rebuild changed the durable direct-reopen receipt")
        );
    }

    if kind == "sequence" {
        let before = scenario.status(SEQUENCE)?;
        let materialized = scenario.call_rejected(
            "coordinator_edit",
            json!({
                "path": SEQUENCE,
                "expected_generation": 2,
                "document_operations": [],
                "dependency_operations": [],
                "sequence_operations": [{
                    "operation": "remove_cycle",
                    "path": CYCLE
                }]
            }),
        )?;
        let failure = materialized
            .structured_tool_failure()
            .map_err(|error| scenario.decorate(error))?;
        if failure.get("code").and_then(Value::as_str) != Some("invalid_input") {
            return Err(scenario.decorate(format!(
                "reopened sequence did not reject a materialized cycle edit: {failure}"
            )));
        }
        let after = scenario.status(SEQUENCE)?;
        if after != before {
            return Err(scenario.decorate("rejected materialized sequence edit changed status"));
        }
    }

    if kind == "task" {
        let retained = reopened
            .pointer("/structuredContent/retained_sibling_receipt_count")
            .and_then(Value::as_u64)
            .ok_or_else(|| scenario.decorate("task reopen omitted retained sibling count"))?;
        if retained == 0 {
            return Err(scenario.decorate("task reopen did not preserve its accepted sibling"));
        }
        let encoded = reopened
            .pointer("/structuredContent/reseeded_actions")
            .ok_or_else(|| scenario.decorate("task reopen omitted reseeded actions"))?
            .to_string();
        if !encoded.contains(FIRST_TASK) || encoded.contains(SECOND_TASK) {
            return Err(scenario.decorate(format!(
                "task reopen did not retain only selected task-scoped fresh work: {encoded}"
            )));
        }
    }

    purge_workspace(&mut scenario)?;
    let cleanup = scenario.finish_with_cleanup_report()?;
    if cleanup.spawned_processes != 0 || cleanup.database_residue != 0 {
        return Err(format!(
            "direct reopen cleanup retained resources: {cleanup:?}"
        ));
    }
    Ok(())
}

fn hierarchy_statuses(scenario: &mut LifecycleScenario) -> Result<Vec<Value>, String> {
    [
        PROJECT,
        INITIATIVE,
        SEQUENCE,
        CYCLE,
        FIRST_TASK,
        SECOND_TASK,
    ]
    .into_iter()
    .map(|path| scenario.status(path))
    .collect()
}

fn reclose_task_in_fresh_order(scenario: &mut LifecycleScenario) -> Result<(), String> {
    for blocked_ancestor in [CYCLE, INITIATIVE, PROJECT] {
        require_no_scope_action(scenario, blocked_ancestor)?;
    }

    let planning_prompt = scenario.call(
        "coordinator_prompt",
        json!({"mode": "planning", "path": PROJECT}),
    )?;
    let planning_prompt: Value = serde_json::from_str(
        planning_prompt
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| scenario.decorate("reopen planning prompt omitted concise JSON"))?,
    )
    .map_err(|error| {
        scenario.decorate(format!("reopen planning prompt JSON was invalid: {error}"))
    })?;
    let planning_session = planning_prompt
        .pointer("/creation_authority/authorization")
        .cloned()
        .ok_or_else(|| scenario.decorate("reopen planning prompt omitted session authorization"))?;

    scenario.call(
        "coordinator_edit",
        json!({
            "path": FIRST_TASK,
            "planning_session": planning_session,
            "expected_generation": 2,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 2,
                "heading": "Fresh direct reopen generation",
                "body": "Reclose the selected task through fresh ordered checkpoints.",
                "section_kind": "acceptance"
            }],
            "dependency_operations": []
        }),
    )?;
    scenario.publish_revision(FIRST_TASK, 3)?;
    scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "planning_snapshot",
            "path": PROJECT,
            "session_id": planning_session["session_id"],
            "generation": planning_session["generation"],
            "context_digest": planning_session["context_digest"],
            "repository_basis_digest": planning_prompt["session"]["repository_basis_digest"],
            "revisions": [
                "P01/V02",
                "P01/I01/V01",
                "P01/I01/S01/V02",
                "P01/I01/S01/C01/V01",
                "P01/I01/S01/C01/T01/V02",
                "P01/I01/S01/C01/T02/V01"
            ]
        }}),
    )?;

    let planning = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &planning,
        PROJECT,
        "reviewer",
        "review",
        "planning_review",
    )?;
    accept_review(scenario, &planning)?;
    for blocked_ancestor in [CYCLE, INITIATIVE, PROJECT] {
        require_no_scope_action(scenario, blocked_ancestor)?;
    }

    implement_and_review(scenario, FIRST_TASK, "src/direct_reopen_first_reclosed.rs")?;

    let cycle_review = scenario.next(CYCLE)?;
    require_action(
        scenario,
        &cycle_review,
        CYCLE,
        "reviewer",
        "review",
        "holistic_cycle_review",
    )?;
    accept_review(scenario, &cycle_review)?;
    complete_closure_protocol(scenario)?;
    complete_generation_and_publication(scenario)
}

fn require_no_scope_action(scenario: &mut LifecycleScenario, path: &str) -> Result<(), String> {
    let inspection = scenario.call(
        "coordinator_next",
        json!({"mode": "inspect", "scope": path}),
    )?;
    if !inspection
        .pointer("/structuredContent/scope_action")
        .is_some_and(Value::is_null)
    {
        return Err(scenario.decorate(format!(
            "ancestor {path} became eligible before its fresh child checkpoint: {inspection}"
        )));
    }
    Ok(())
}

fn validate_contract(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let tools = scenario.request("tools/list", json!({}))?;
    let resources = scenario.request("resources/list", json!({}))?;
    validate_discovery(&tools, &resources).map_err(|error| scenario.decorate(error))?;
    let reopen = tools
        .get("tools")
        .and_then(Value::as_array)
        .and_then(|tools| {
            tools
                .iter()
                .find(|tool| tool.get("name").and_then(Value::as_str) == Some("coordinator_reopen"))
        })
        .ok_or_else(|| scenario.decorate("tools/list omitted coordinator_reopen"))?;
    let input = reopen
        .get("inputSchema")
        .ok_or_else(|| scenario.decorate("coordinator_reopen omitted input schema"))?;
    let fields = input
        .get("properties")
        .and_then(Value::as_object)
        .ok_or_else(|| scenario.decorate("coordinator_reopen input is not an object"))?
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if fields != BTreeSet::from(["expected_generation", "path", "reason"])
        || input.get("additionalProperties") != Some(&Value::Bool(false))
        || input
            .pointer("/properties/expected_generation/minimum")
            .and_then(Value::as_u64)
            != Some(1)
    {
        return Err(scenario.decorate(format!(
            "coordinator_reopen input schema is not the exact direct contract: {input}"
        )));
    }
    let output = reopen
        .get("outputSchema")
        .ok_or_else(|| scenario.decorate("coordinator_reopen omitted output schema"))?
        .to_string();
    for marker in [
        "opened_reconciliation",
        "invalidated_reviews",
        "reseeded_actions",
        "retained_sibling_receipt_count",
    ] {
        if !output.contains(marker) {
            return Err(
                scenario.decorate(format!("coordinator_reopen output schema omitted {marker}"))
            );
        }
    }
    Ok(())
}

fn prepare_closed_hierarchy(scenario: &mut LifecycleScenario) -> Result<(), String> {
    scenario.install_strict_import_packet()?;
    scenario.call(
        "admin_import",
        json!({
            "project_folder": "plans/P01-imported-fixture",
            "expected_workspace_cursor": 0
        }),
    )?;
    scenario.call("coordinator_start", json!({"path": PROJECT}))?;
    let imported_review = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &imported_review,
        PROJECT,
        "reviewer",
        "review",
        "planning_review",
    )?;
    let imported_prompt = scenario.prompt(&imported_review)?;
    let evidence = imported_prompt
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .and_then(|text| text.lines().find_map(|line| line.strip_prefix("evidence ")))
        .ok_or_else(|| scenario.decorate("imported planning prompt omitted evidence"))?;
    let mut evidence_fields = evidence.split_whitespace();
    let revision_path = evidence_fields
        .next()
        .ok_or_else(|| scenario.decorate("imported evidence omitted revision"))?;
    let _kind = evidence_fields.next();
    let section_id = evidence_fields
        .next()
        .ok_or_else(|| scenario.decorate("imported evidence omitted section"))?;
    scenario.submit_review_recorded(
        &imported_review,
        "returned",
        json!({
            "disposition": "changes_requested",
            "findings": [{
                "revision_path": revision_path,
                "section_id": section_id,
                "severity": "high",
                "summary": "Exercise direct reopen over a replacement candidate",
                "detail": "Return the imported candidate before session-bound conformance edits"
            }]
        }),
    )?;
    let planning_prompt = scenario.call(
        "coordinator_prompt",
        json!({"mode": "planning", "path": PROJECT}),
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
    scenario.call(
        "coordinator_edit",
        json!({
            "path": PROJECT,
            "planning_session": planning_session,
            "expected_generation": 0,
            "document_operations": [{
                "operation": "insert",
                "parent_section_id": null,
                "ordinal": 2,
                "heading": "Direct reopen conformance",
                "body": "Exercise direct P/I/S/C/T reopen through raw stdio.",
                "section_kind": "acceptance"
            }],
            "dependency_operations": []
        }),
    )?;
    scenario.publish_revision(PROJECT, 1)?;
    scenario.call(
        "coordinator_edit",
        json!({
            "path": SEQUENCE,
            "planning_session": planning_session,
            "expected_generation": 0,
            "expected_workspace_cursor": 1,
            "document_operations": [],
            "dependency_operations": [],
            "sequence_operations": [{
                "operation": "declare_cycle",
                "title": "Reviewed direct reopen follow-up",
                "outcome": "Prove direct sequence reopen over accepted graph authority",
                "repository": "pisct",
                "specification_sections": [{
                    "path": PROJECT,
                    "section_id": SPECIFICATION_SECTION_ID
                }],
                "entry_conditions": ["Reviewed direct reopen conformance"],
                "exit_evidence": ["Durable direct sequence reopen receipt"],
                "handoff": "Retain the materialized imported cycle"
            }]
        }),
    )?;
    scenario.publish_revision(SEQUENCE, 1)?;
    scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "planning_snapshot",
            "path": PROJECT,
            "session_id": planning_session["session_id"],
            "generation": planning_session["generation"],
            "context_digest": planning_session["context_digest"],
            "repository_basis_digest": planning_prompt["session"]["repository_basis_digest"],
            "revisions": [
                "P01/V02",
                "P01/I01/V01",
                "P01/I01/S01/V02",
                "P01/I01/S01/C01/V01",
                "P01/I01/S01/C01/T01/V01",
                "P01/I01/S01/C01/T02/V01"
            ]
        }}),
    )?;
    let planning = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &planning,
        PROJECT,
        "reviewer",
        "review",
        "planning_review",
    )?;
    accept_review(scenario, &planning)?;

    implement_and_review(scenario, FIRST_TASK, "src/direct_reopen_first.rs")?;
    implement_and_review(scenario, SECOND_TASK, "src/direct_reopen_second.rs")?;

    let cycle_review = scenario.next(CYCLE)?;
    require_action(
        scenario,
        &cycle_review,
        CYCLE,
        "reviewer",
        "review",
        "holistic_cycle_review",
    )?;
    accept_review(scenario, &cycle_review)?;
    complete_closure_protocol(scenario)?;
    complete_generation_and_publication(scenario)?;
    Ok(())
}

fn complete_closure_protocol(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let (publication_result, publication) = scenario.next_with_response(CYCLE)?;
    require_action(
        scenario,
        &publication,
        CYCLE,
        "coordinator",
        "publish",
        "cycle_publication",
    )?;
    let snapshot_digest = publication_result
        .pointer("/structuredContent/assignment/planning_snapshot_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("cycle publication omitted planning snapshot digest"))?
        .to_owned();
    scenario.prompt(&publication)?;
    let prepared = scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_prepare",
            "path": CYCLE,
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
    scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_attestation",
            "path": CYCLE,
            "target": {"target": "fsck"},
            "snapshot_digest": snapshot_digest,
            "expected_head": expected_head,
            "prepared_operation_digest": prepared_operation_digest,
            "one_use_proof": "direct-reopen-cycle-publication"
        }}),
    )?;
    scenario.verify(&publication)?;
    scenario.submit(&publication, "completed")?;

    let cleanup = scenario.next(CYCLE)?;
    require_action(
        scenario,
        &cleanup,
        CYCLE,
        "coordinator",
        "verify",
        "cycle_cleanup",
    )?;
    scenario.verify(&cleanup)?;
    scenario.submit_cleanup(&cleanup)?;

    let initiative_review = scenario.next(INITIATIVE)?;
    require_action(
        scenario,
        &initiative_review,
        INITIATIVE,
        "reviewer",
        "review",
        "initiative_review",
    )?;
    accept_review(scenario, &initiative_review)?;

    let sprawl = scenario.next(INITIATIVE)?;
    require_action(
        scenario,
        &sprawl,
        INITIATIVE,
        "reviewer",
        "review",
        "sprawl_review",
    )?;
    scenario.prompt(&sprawl)?;
    scenario.call("reviewer_verify", action_guard(&sprawl))?;
    scenario.verify(&sprawl)?;
    scenario.submit(&sprawl, "completed")?;

    let finalization = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &finalization,
        PROJECT,
        "coordinator",
        "publish",
        "project_finalization",
    )?;
    scenario.prompt(&finalization)?;
    let manifest = format!(
        "[package]\nname = \"direct-reopen-fixture\"\nversion = \"1.0.{}\"\n",
        finalization.generation
    );
    scenario.commit_implementation(
        Path::new("Cargo.toml"),
        &manifest,
        "test(conformance): finalize direct reopen fixture",
    )?;
    scenario.verify(&finalization)?;
    scenario.submit(&finalization, "completed")?;

    let project_review = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &project_review,
        PROJECT,
        "reviewer",
        "review",
        "project_review",
    )?;
    accept_review(scenario, &project_review)
}

fn complete_generation_and_publication(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let generation = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &generation,
        PROJECT,
        "coordinator",
        "generate",
        "generated_planning_snapshot",
    )?;
    scenario.prompt(&generation)?;
    let preview = scenario.call(
        "coordinator_generate",
        json!({"path": PROJECT, "mode": "preview", "basis": null}),
    )?;
    let text = preview
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("generation preview omitted concise drift"))?;
    let basis = generation_basis(text).map_err(|error| scenario.decorate(error))?;
    let snapshot_digest = basis
        .get("snapshot_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("generation basis omitted snapshot digest"))?
        .to_owned();
    scenario.call(
        "coordinator_generate",
        json!({"path": PROJECT, "mode": "apply", "basis": basis}),
    )?;
    scenario.verify(&generation)?;
    scenario.submit(&generation, "completed")?;

    let publication = scenario.next(PROJECT)?;
    require_action(
        scenario,
        &publication,
        PROJECT,
        "coordinator",
        "publish",
        "authorized_publication",
    )?;
    scenario.prompt(&publication)?;
    let prepared = scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_prepare",
            "path": PROJECT,
            "target": {"target": "fsck"},
            "snapshot_digest": snapshot_digest
        }}),
    )?;
    let preparation = prepared
        .pointer("/structuredContent/publication_preparation")
        .ok_or_else(|| scenario.decorate("publication omitted preparation receipt"))?;
    let expected_head = preparation
        .get("expected_head")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("publication preparation omitted expected head"))?;
    let prepared_operation_digest = preparation
        .get("prepared_operation_digest")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("publication preparation omitted digest"))?;
    scenario.call(
        "coordinator_publish",
        json!({"command": {
            "operation": "publication_attestation",
            "path": PROJECT,
            "target": {"target": "fsck"},
            "snapshot_digest": snapshot_digest,
            "expected_head": expected_head,
            "prepared_operation_digest": prepared_operation_digest,
            "one_use_proof": "direct-reopen-conformance"
        }}),
    )?;
    scenario.verify(&publication)?;
    scenario.submit(&publication, "completed")?;
    Ok(())
}

fn generation_basis(text: &str) -> Result<Value, String> {
    let mut drift = Vec::new();
    let mut basis = None;
    for line in text.lines() {
        if let Some(raw) = line.strip_prefix("--basis ") {
            let parts = raw.split_whitespace().collect::<Vec<_>>();
            if parts.len() != 3 || basis.is_some() {
                return Err("generation preview emitted an invalid basis".to_owned());
            }
            basis = Some((parts[0], parts[1], parts[2]));
            continue;
        }
        if basis.is_some() {
            return Err("generation preview emitted drift after its basis".to_owned());
        }
        let (kind, encoded_path) = line
            .split_once(' ')
            .ok_or_else(|| "generation preview emitted an invalid drift row".to_owned())?;
        let kind = match kind {
            "A" => "added",
            "M" => "modified",
            "D" => "deleted",
            "?" => "unexpected",
            _ => {
                return Err(format!(
                    "generation preview emitted unknown drift kind {kind}"
                ));
            }
        };
        let path: String = serde_json::from_str(encoded_path)
            .map_err(|error| format!("generation drift path is invalid: {error}"))?;
        drift.push(json!({"kind": kind, "path": path}));
    }
    let (snapshot_digest, candidate_digest, drift_digest) =
        basis.ok_or_else(|| "generation preview omitted its basis".to_owned())?;
    Ok(json!({
        "snapshot_digest": snapshot_digest,
        "candidate_digest": candidate_digest,
        "drift_digest": drift_digest,
        "drift": drift
    }))
}

fn implement_and_review(
    scenario: &mut LifecycleScenario,
    path: &str,
    source: &str,
) -> Result<(), String> {
    let worker = scenario.next(path)?;
    require_action(
        scenario,
        &worker,
        path,
        "worker",
        "implement",
        "implementation",
    )?;
    scenario.prompt(&worker)?;
    scenario.commit_implementation(
        Path::new(source),
        "pub fn direct_reopen_transport_fixture() {}\n",
        "test(conformance): prepare direct reopen fixture",
    )?;
    scenario.call("worker_verify", action_guard(&worker))?;
    scenario.verify(&worker)?;
    scenario.submit(&worker, "completed")?;

    let review = scenario.next(path)?;
    require_action(scenario, &review, path, "reviewer", "review", "task_review")?;
    accept_review(scenario, &review)
}

fn accept_review(scenario: &mut LifecycleScenario, action: &Action) -> Result<(), String> {
    scenario.prompt(action)?;
    scenario.call("reviewer_verify", action_guard(action))?;
    scenario.verify(action)?;
    scenario.call(
        "coordinator_submit",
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
        }),
    )?;
    Ok(())
}

fn require_action(
    scenario: &LifecycleScenario,
    action: &Action,
    path: &str,
    role: &str,
    operation: &str,
    stage: &str,
) -> Result<(), String> {
    if action.path != path
        || action.role != role
        || action.action != operation
        || action.stage != stage
    {
        return Err(scenario.decorate(format!("unexpected action: {action:?}")));
    }
    Ok(())
}

fn action_guard(action: &Action) -> Value {
    json!({
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest
    })
}

fn require_reopen_receipt(
    scenario: &LifecycleScenario,
    result: &Value,
    path: &str,
    kind: &str,
    generation: u64,
    opened: &[&str],
) -> Result<(), String> {
    if result.get("resultType").and_then(Value::as_str) != Some("complete")
        || result.get("isError").and_then(Value::as_bool) != Some(false)
        || result
            .get("content")
            .and_then(Value::as_array)
            .is_none_or(|content| !content.is_empty())
    {
        return Err(scenario.decorate(format!(
            "direct reopen did not return one structured success: {result}"
        )));
    }
    let receipt = result
        .get("structuredContent")
        .and_then(Value::as_object)
        .ok_or_else(|| scenario.decorate("direct reopen omitted structured receipt"))?;
    let fields = receipt.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let expected_fields = BTreeSet::from([
        "from_generation",
        "invalidated_reviews",
        "kind",
        "opened_reconciliation",
        "operation",
        "path",
        "project_path",
        "reseeded_actions",
        "retained_sibling_receipt_count",
        "to_generation",
        "workspace_cursor",
    ]);
    if fields != expected_fields
        || receipt.get("operation").and_then(Value::as_str) != Some("reopened")
        || receipt.get("path").and_then(Value::as_str) != Some(path)
        || receipt.get("kind").and_then(Value::as_str) != Some(kind)
        || receipt.get("from_generation").and_then(Value::as_u64) != Some(generation)
        || receipt.get("to_generation").and_then(Value::as_u64) != generation.checked_add(1)
    {
        return Err(scenario.decorate(format!("direct reopen receipt drifted: {result}")));
    }
    let opened_paths = receipt
        .get("opened_reconciliation")
        .and_then(Value::as_array)
        .ok_or_else(|| scenario.decorate("direct reopen omitted opened reconciliation"))?
        .iter()
        .map(|row| row.get("path").and_then(Value::as_str))
        .collect::<Vec<_>>();
    let expected = opened.iter().copied().map(Some).collect::<Vec<_>>();
    if opened_paths != expected {
        return Err(scenario.decorate(format!(
            "{kind} reopen reconciliation matrix drifted: {opened_paths:?}"
        )));
    }
    Ok(())
}

fn purge_workspace(scenario: &mut LifecycleScenario) -> Result<(), String> {
    let isolated_repository = scenario.add_repository("direct-reopen-purge-isolation")?;
    scenario.create_project_from(
        &isolated_repository,
        PROJECT,
        "Direct reopen purge isolation",
    )?;
    let preview = scenario.call("admin_purge", json!({"path": PROJECT}))?;
    let confirmation = preview
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("purge preview omitted confirmation"))?;
    scenario.call(
        "admin_purge",
        json!({"path": PROJECT, "confirmation": confirmation}),
    )?;
    scenario.restart()?;
    let status = scenario.call("coordinator_status", json!({"concern": "workspace"}))?;
    let text = status
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("post-purge workspace status omitted concise text"))?;
    if !text.contains("registered=false") || !text.contains("projects=0") {
        return Err(scenario.decorate(format!("purge retained direct reopen state: {status}")));
    }
    let isolated = scenario.call_from(
        &isolated_repository,
        "coordinator_status",
        json!({"concern": "workspace"}),
    )?;
    let isolated_text = isolated
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("isolated workspace status omitted concise text"))?;
    if !isolated_text.contains("registered=true") || !isolated_text.contains("projects=1") {
        return Err(scenario.decorate(format!(
            "primary purge changed the isolated workspace: {isolated}"
        )));
    }
    let isolated_preview = scenario.call_from(
        &isolated_repository,
        "admin_purge",
        json!({"path": PROJECT}),
    )?;
    let isolated_confirmation = isolated_preview
        .pointer("/structuredContent/confirmation")
        .and_then(Value::as_str)
        .ok_or_else(|| scenario.decorate("isolated purge preview omitted confirmation"))?;
    scenario.call_from(
        &isolated_repository,
        "admin_purge",
        json!({"path": PROJECT, "confirmation": isolated_confirmation}),
    )?;
    Ok(())
}
