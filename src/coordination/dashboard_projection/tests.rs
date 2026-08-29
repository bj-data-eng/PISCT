use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use tokio::{
    sync::{Barrier, mpsc},
    time::timeout,
};
use turso::Value;

use super::{
    loading::{FINDINGS_PER_PROJECT, PROJECTS_PER_WORKSPACE},
    model::{CappedSnapshotWriter, SNAPSHOT_OUTPUT_BYTE_LIMIT},
    test_support::*,
    *,
};
use crate::coordination::{
    dashboard::DashboardServer,
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::StoreSql as _,
};

#[tokio::test]
async fn four_concurrent_projection_boundaries_are_deterministic() {
    let barrier = Arc::new(Barrier::new(4));
    let scenarios = [
        ConcurrentProjectionScenario::ProjectsExact,
        ConcurrentProjectionScenario::ProjectsFirstExcess,
        ConcurrentProjectionScenario::HistoryExact,
        ConcurrentProjectionScenario::HistoryFirstExcess,
    ];
    let mut tasks = scenarios.map(|scenario| {
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move { run_concurrent_projection_scenario(scenario, barrier).await })
    });

    let observed = timeout(Duration::from_secs(30), async {
        let mut observed = Vec::with_capacity(tasks.len());
        for task in &mut tasks {
            observed.push(task.await.expect("concurrent projection task"));
        }
        observed
    })
    .await
    .unwrap_or_else(|error| {
        for task in tasks {
            task.abort();
        }
        panic!("concurrent projection diagnostic watchdog expired: {error}");
    });

    assert_eq!(
        observed,
        vec![
            ConcurrentProjectionOutcome::ProjectCount(PROJECTS_PER_WORKSPACE.maximum),
            ConcurrentProjectionOutcome::Limit {
                collection: PROJECTS_PER_WORKSPACE.collection,
                limit: PROJECTS_PER_WORKSPACE.maximum,
            },
            ConcurrentProjectionOutcome::FindingCount(FINDINGS_PER_PROJECT.maximum),
            ConcurrentProjectionOutcome::Limit {
                collection: FINDINGS_PER_PROJECT.collection,
                limit: FINDINGS_PER_PROJECT.maximum,
            },
        ]
    );
}

#[test]
fn snapshot_serializer_stops_at_first_byte_beyond_cap() {
    let mut snapshot = escaped_snapshot_at_output_cap();
    snapshot.workspaces[0].title.push('x');
    let mut sink = CappedSnapshotWriter::new(SNAPSHOT_OUTPUT_BYTE_LIMIT);

    let result = sink.serialize(&snapshot);

    assert!(matches!(
        result,
        Err(DashboardSnapshotError::SnapshotOutputLimitExceeded)
    ));
    assert_eq!(sink.retained_len(), SNAPSHOT_OUTPUT_BYTE_LIMIT);
}

#[test]
fn snapshot_serializer_accepts_exact_output_cap() {
    let snapshot = escaped_snapshot_at_output_cap();

    let serialized = serialize_json_with_output_cap(&snapshot).expect("exact output cap");

    assert_eq!(serialized.len(), SNAPSHOT_OUTPUT_BYTE_LIMIT);
}

#[tokio::test]
async fn ordinary_fixture_preserves_dashboard_json_meaning_after_extraction() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let projected =
        serde_json::to_value(snapshot(&store).await.expect("projection")).expect("projection JSON");
    let server = DashboardServer::bind(store, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
        .await
        .expect("dashboard");

    let routed = request_snapshot(&server).await;

    assert_eq!(routed, projected);
    assert_eq!(
        routed,
        serde_json::json!({
            "schema": "pisct:coordination:dashboard:v1",
            "workspaces": [],
        })
    );
}

#[tokio::test]
async fn dashboard_projection_exposes_empty_current_planning_and_closure_state() {
    let store = empty_store_with_projects(1).await;

    let projected =
        serde_json::to_value(expect_snapshot(&store).await).expect("dashboard unified state JSON");
    let project = &projected["workspaces"][0]["projects"][0];

    assert_eq!(
        project["planning"],
        serde_json::json!({
            "accepted": null,
            "candidate": null,
            "interrupted_stage": null,
            "session": null,
        })
    );
    assert_eq!(
        project["closure"],
        serde_json::json!({
            "sprawl": [],
            "resolutions": [],
            "cleanup": [],
            "finalization": null,
        })
    );
}

#[tokio::test]
async fn dashboard_projection_exposes_current_planning_sprawl_resolution_cleanup_and_finalization()
{
    let store = empty_store_with_projects(1).await;
    let connection = store.database.connect().expect("fixture connection");
    connection
        .sql_execute_batch(
            "INSERT INTO coordination_project_planning_projection (
                 workspace_id, project_path, accepted_snapshot_id, accepted_snapshot_digest,
                 candidate_snapshot_id, candidate_snapshot_digest, interrupted_stage,
                 candidate_origin, resume_stage, last_sequence
             ) VALUES (
                 'workspace-0000', 'P01', 'accepted-snapshot', 'sha256:accepted',
                 'candidate-snapshot', 'sha256:candidate', 'implementation',
                 'active_replan', 'implementation', 40
             );
             INSERT INTO coordination_planning_session_projection (
                 workspace_id, project_path, session_id, generation, context_digest, state,
                 opened_stage, accepted_snapshot_id, accepted_snapshot_digest,
                 candidate_snapshot_id, candidate_snapshot_digest, repository_basis_digest,
                 allocation_cursor, reopen_authority_json, last_sequence
             ) VALUES (
                 'workspace-0000', 'P01', 'planning-session', 2, 'sha256:context',
                 'candidate_review', 'implementation', 'accepted-snapshot', 'sha256:accepted',
                 'candidate-snapshot', 'sha256:candidate', 'sha256:repository', 7, NULL, 40
             );
             INSERT INTO coordination_sprawl_results (
                 result_id, workspace_id, initiative_path, initiative_generation, action_id,
                 action_generation, verdict, normalized_result, result_digest,
                 correctness_receipt_id, correctness_receipt_digest,
                 repository_basis_digest, planning_basis_digest, workflow_basis_digest,
                 checks_basis_digest, constraints_basis_digest, context_digest, current,
                 recorded_sequence
             ) VALUES
                 ('source-sprawl', 'workspace-0000', 'P01/I01', 1, 'source-sprawl', 1,
                  'report_with_escalations', X'01', 'sha256:source-sprawl', 'correctness-1',
                  'sha256:correctness-1', 'sha256:repository', 'sha256:planning',
                  'sha256:workflow', 'sha256:checks', 'sha256:constraints', 'sha256:context', 1, 41),
                 ('target-sprawl', 'workspace-0000', 'P01/I02', 1, 'target-sprawl', 1,
                  'clean', X'02', 'sha256:target-sprawl', 'correctness-2',
                  'sha256:correctness-2', 'sha256:repository', 'sha256:planning',
                  'sha256:workflow', 'sha256:checks', 'sha256:constraints', 'sha256:context', 1, 42);
             INSERT INTO coordination_planning_resolution_links (
                 link_id, workspace_id, project_path, source_evidence_id,
                 source_evidence_digest, source_initiative_path, source_initiative_generation,
                 planning_project_generation, planning_snapshot_id, planning_snapshot_digest,
                 planning_review_receipt_id, planning_review_receipt_digest, link_digest,
                 current, recorded_sequence
             ) VALUES (
                 'resolution-1', 'workspace-0000', 'P01', 'source-sprawl',
                 'sha256:source-sprawl', 'P01/I01', 1, 1, 'accepted-snapshot',
                 'sha256:accepted', 'planning-review', 'sha256:planning-review',
                 'sha256:resolution', 1, 43
             );
             INSERT INTO coordination_planning_resolution_targets (
                 link_id, target_path, target_generation, target_kind, ordinal
             ) VALUES ('resolution-1', 'P01/I02', 1, 'new', 1);
             INSERT INTO coordination_cycle_publication_receipts (
                 publication_id, workspace_id, cycle_path, cycle_generation,
                 correctness_receipt_id, correctness_receipt_digest, remote_readback_sha,
                 publication_digest, current, recorded_sequence
             ) VALUES (
                 'publication-1', 'workspace-0000', 'P01/I01/S01/C01', 1,
                 'cycle-correctness', 'sha256:cycle-correctness',
                 '1111111111111111111111111111111111111111', 'sha256:publication', 1, 44
             );
             INSERT INTO coordination_cycle_cleanup_attempts (
                 attempt_id, workspace_id, cycle_path, cycle_generation, action_generation,
                 publication_id, outcome, request_digest, attempt_digest, result_json,
                 recorded_sequence
             ) VALUES (
                 'cleanup-1', 'workspace-0000', 'P01/I01/S01/C01', 1, 1,
                 'publication-1', 'accepted', 'sha256:cleanup-request',
                 'sha256:cleanup', '{}', 45
             );
             INSERT INTO coordination_version_decisions (
                 decision_id, workspace_id, project_path, project_generation, classification,
                 prior_version, result_version, included_evidence_json,
                 repository_basis_digest, planning_basis_digest, workflow_basis_digest,
                 checks_basis_digest, constraints_basis_digest, decision_digest, current,
                 recorded_sequence
             ) VALUES (
                 'version-1', 'workspace-0000', 'P01', 1, 'minor', '0.9.0', '0.10.0',
                 '[\"initiative-1\"]', 'sha256:repository', 'sha256:planning',
                 'sha256:workflow', 'sha256:checks', 'sha256:constraints',
                 'sha256:version', 1, 46
             );
             INSERT INTO coordination_project_finalization_receipts (
                 finalization_id, workspace_id, project_path, project_generation, decision_id,
                 git_span_id, version_path, prior_version_commit, prior_version_tree,
                 prior_version_blob, prior_version_content_digest, result_version_commit,
                 result_version_tree, result_version_blob, result_version_content_digest,
                 changed_paths_json, closure_evidence_json, repository_basis_digest,
                 planning_basis_digest, workflow_basis_digest, checks_basis_digest,
                 constraints_basis_digest, version_files_digest, lockfile_digest,
                 plugin_manifest_digest, generated_plan_digest, git_integrity_digest,
                 finalization_digest, current, recorded_sequence
             ) VALUES (
                 'finalization-1', 'workspace-0000', 'P01', 1, 'version-1', 'span-1',
                 'Cargo.toml', 'prior-commit', 'prior-tree', 'prior-blob', 'sha256:prior',
                 'result-commit', 'result-tree', 'result-blob', 'sha256:result',
                 '[\"Cargo.toml\"]', '[\"initiative-1\"]', 'sha256:repository',
                 'sha256:planning', 'sha256:workflow', 'sha256:checks', 'sha256:constraints',
                 'sha256:version-files', 'sha256:lockfile', 'sha256:plugin',
                 'sha256:generated', 'sha256:git', 'sha256:finalization', 1, 46
             );",
        )
        .await
        .expect("unified closure fixture");

    let projected =
        serde_json::to_value(expect_snapshot(&store).await).expect("dashboard unified state JSON");
    let project = &projected["workspaces"][0]["projects"][0];
    assert_eq!(project["planning"]["session"]["state"], "candidate_review");
    assert_eq!(
        project["planning"]["candidate"]["snapshot_id"],
        "candidate-snapshot"
    );
    assert_eq!(project["closure"]["sprawl"].as_array().unwrap().len(), 2);
    assert_eq!(project["closure"]["resolutions"][0]["state"], "resolved");
    assert_eq!(project["closure"]["cleanup"][0]["state"], "accepted");
    assert_eq!(
        project["closure"]["cleanup"][0]["remote_readback_sha"],
        "1111111111111111111111111111111111111111"
    );
    assert_eq!(
        project["closure"]["finalization"]["version_decision"]["classification"],
        "minor"
    );
    assert_eq!(
        project["closure"]["finalization"]["version_decision"]["result_version"],
        "0.10.0"
    );
}

#[tokio::test]
async fn dashboard_projects_final_p09_facts_are_bounded_current_and_read_only() {
    let store = empty_store_with_projects(1).await;
    let connection = store.database.connect().expect("fixture connection");
    let first_declaration = serde_json::json!({
        "path": "P01/I01/S01/C01",
        "title": "Awaiting materialization",
        "outcome": "First outcome",
        "repository": "pisct",
        "specification_sections": [{
            "revision_path": "P01/V01",
            "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
        }],
        "entry_conditions": ["reviewed"],
        "exit_evidence": ["materialized"],
        "handoff": "none"
    });
    let second_declaration = serde_json::json!({
        "path": "P01/I01/S01/C02",
        "title": "Already materialized",
        "outcome": "Second outcome",
        "repository": "pisct",
        "specification_sections": [{
            "revision_path": "P01/V01",
            "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
        }],
        "entry_conditions": ["reviewed"],
        "exit_evidence": ["materialized"],
        "handoff": "none"
    });
    let candidate = serde_json::json!({
        "sequence_path": "P01/I01/S01",
        "generation": 3,
        "revision_path": "P01/I01/S01/V03",
        "sequence_digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "declarations": [first_declaration, second_declaration],
        "edges": [],
        "markdown": "reviewed sequence"
    });
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES (
                 'dashboard-current-review', 'workspace-0000', 'P01',
                 'P01/I01/S01/C01/T01', 4, 'reviewer', 'review', 'task_review',
                 'pending', 1, NULL, NULL, NULL, NULL, 7
             )",
            Vec::<Value>::new(),
        )
        .await
        .expect("current review action fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_sequence_candidate_projection (
                 workspace_id, sequence_path, generation, revision_id, sequence_digest,
                 candidate_json, review_status, last_event_sequence
             ) VALUES (
                 'workspace-0000', 'P01/I01/S01', 3, 'sequence-revision',
                 'sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
                 ?, 'accepted', 8
             )",
            vec![Value::Text(candidate.to_string())],
        )
        .await
        .expect("accepted sequence candidate fixture");
    for (declaration, status, cycle_generation, publication_basis) in [
        (&first_declaration, "declared", None, None),
        (
            &second_declaration,
            "materialized",
            Some(Value::Integer(1)),
            Some(Value::Text("{}".to_owned())),
        ),
    ] {
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_declaration_projection (
                     workspace_id, sequence_path, cycle_path, declaration_json, status,
                     sequence_generation, sequence_digest, materialized_cycle_generation,
                     publication_basis_json, last_event_sequence
                 ) VALUES (
                     'workspace-0000', 'P01/I01/S01', ?, ?, ?, 3,
                     'sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
                     ?, ?, 8
                 )",
                vec![
                    Value::Text(declaration["path"].as_str().unwrap().to_owned()),
                    Value::Text(declaration.to_string()),
                    Value::Text(status.to_owned()),
                    cycle_generation.unwrap_or(Value::Null),
                    publication_basis.unwrap_or(Value::Null),
                ],
            )
            .await
            .expect("reviewed declaration fixture");
    }
    let mut before_rows = connection
        .sql_query(
            "SELECT COUNT(*),
                    SUM(CASE WHEN status = 'materialized' THEN 1 ELSE 0 END)
             FROM coordination_sequence_declaration_projection",
            Vec::<Value>::new(),
        )
        .await
        .expect("declaration census before projection");
    let before_row = before_rows
        .next()
        .await
        .expect("declaration census row")
        .expect("declaration census value");
    let before = (
        before_row.get::<i64>(0).expect("declaration count"),
        before_row.get::<i64>(1).expect("materialized count"),
    );

    let projected = serde_json::to_value(expect_snapshot(&store).await).expect("dashboard JSON");
    let project = &projected["workspaces"][0]["projects"][0];

    assert_eq!(project["assignments"][0]["eligible"], true);
    assert_eq!(project["assignments"][0]["review_level"], "task");
    assert_eq!(project["assignments"][0]["path"], "P01/I01/S01/C01/T01");
    assert_eq!(project["assignments"][0]["generation"], 4);
    assert_eq!(project["assignments"][0]["state"], "pending");
    assert_eq!(
        project["cycle_declarations"],
        serde_json::json!([
            {
                "path": "P01/I01/S01/C01",
                "sequence_path": "P01/I01/S01",
                "sequence_generation": "3",
                "specification_sections": [{
                    "revision_path": "P01/V01",
                    "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
                }],
                "materialized": false,
                "cycle_generation": null
            },
            {
                "path": "P01/I01/S01/C02",
                "sequence_path": "P01/I01/S01",
                "sequence_generation": "3",
                "specification_sections": [{
                    "revision_path": "P01/V01",
                    "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
                }],
                "materialized": true,
                "cycle_generation": "1"
            }
        ])
    );
    let mut after_rows = connection
        .sql_query(
            "SELECT COUNT(*),
                    SUM(CASE WHEN status = 'materialized' THEN 1 ELSE 0 END)
             FROM coordination_sequence_declaration_projection",
            Vec::<Value>::new(),
        )
        .await
        .expect("declaration census after projection");
    let after_row = after_rows
        .next()
        .await
        .expect("declaration census row")
        .expect("declaration census value");
    let after = (
        after_row.get::<i64>(0).expect("declaration count"),
        after_row.get::<i64>(1).expect("materialized count"),
    );
    assert_eq!(
        before, after,
        "dashboard projection must not write declaration state"
    );
    let (counted, queries) = record_projection_queries(non_expiring_snapshot(&store)).await;
    counted.expect("fixed-query dashboard projection");
    assert_eq!(queries.reconciliation_receipts, 1);
    assert_eq!(queries.reconciliation_actions, 1);
}

#[tokio::test]
async fn dashboard_projection_exposes_bounded_current_reconciliation_read_only() {
    use crate::coordination::{
        direct_reopen_tests::{completed_fixture, document_generations},
        role::direct_reopen_contract::CoordinatorReopenRequest,
    };

    let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
    let selected = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[selected];
    let receipt = store
        .direct_reopen(
            &actor,
            &workspace,
            CoordinatorReopenRequest {
                path: selected.to_owned(),
                expected_generation: generation,
                reason: "dashboard reconciliation".to_owned(),
            },
        )
        .await
        .expect("direct reopen fixture");
    let before = store
        .role_projection_bytes()
        .await
        .expect("role bytes before");

    let projected = serde_json::to_value(expect_snapshot(&store).await).expect("dashboard JSON");
    let reconciliation = projected["workspaces"]
        .as_array()
        .expect("dashboard workspaces")
        .iter()
        .flat_map(|workspace| {
            workspace["projects"]
                .as_array()
                .expect("dashboard projects")
        })
        .find(|project| project["path"] == "P02")
        .expect("reconciliation project")
        .get("reconciliation")
        .expect("dashboard reconciliation");
    assert_eq!(reconciliation["selected_path"], selected);
    assert_eq!(
        reconciliation["selected_generation"],
        receipt.to_generation.to_string()
    );
    assert_eq!(
        reconciliation["opened_reconciliation"]
            .as_array()
            .expect("opened reconciliation rows")
            .len(),
        receipt.opened_reconciliation.len()
    );
    assert_eq!(
        reconciliation["affected_pending_actions"]
            .as_array()
            .expect("affected pending actions")
            .len(),
        receipt.reseeded_actions.len()
    );
    assert_eq!(
        store
            .role_projection_bytes()
            .await
            .expect("role bytes after"),
        before,
        "dashboard projection must remain read-only"
    );
}

#[tokio::test]
async fn dashboard_reconciliation_rejects_divergent_current_action_identity() {
    use crate::coordination::{
        direct_reopen_tests::{completed_fixture, document_generations},
        role::direct_reopen_contract::CoordinatorReopenRequest,
    };

    let (store, workspace, _project, _repository, actor) = completed_fixture(2).await;
    let selected = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[selected];
    let receipt = store
        .direct_reopen(
            &actor,
            &workspace,
            CoordinatorReopenRequest {
                path: selected.to_owned(),
                expected_generation: generation,
                reason: "dashboard identity validation".to_owned(),
            },
        )
        .await
        .expect("direct reopen fixture");
    let action_id = receipt
        .reseeded_actions
        .first()
        .expect("reseeded action")
        .action_id
        .clone();
    store
        .database
        .connect()
        .expect("corruption fixture connection")
        .sql_execute(
            "UPDATE coordination_action_projection
                SET target_path = 'P02/I01/S01/C01/T99'
              WHERE action_id = ?",
            vec![Value::Text(action_id)],
        )
        .await
        .expect("divergent current action fixture");

    assert!(matches!(
        non_expiring_snapshot(&store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));
}

#[tokio::test]
async fn dashboard_reviewed_cycle_declarations_fail_at_first_excess_row() {
    let store = empty_store_with_projects(1).await;
    let connection = store.database.connect().expect("fixture connection");
    let mut declarations = Vec::new();
    for number in 1..=257 {
        let declaration = serde_json::json!({
            "path": format!("P01/I01/S01/C{number:02}"),
            "title": format!("Cycle {number}"),
            "outcome": "Bounded dashboard projection",
            "repository": "pisct",
            "specification_sections": [{
                "revision_path": "P01/V01",
                "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
            }],
            "entry_conditions": ["reviewed"],
            "exit_evidence": ["materialized"],
            "handoff": "none"
        });
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_declaration_projection (
                     workspace_id, sequence_path, cycle_path, declaration_json, status,
                     sequence_generation, sequence_digest, materialized_cycle_generation,
                     publication_basis_json, last_event_sequence
                 ) VALUES (
                     'workspace-0000', 'P01/I01/S01', ?, ?, 'declared', 1,
                     'sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
                     NULL, NULL, 1
                 )",
                vec![
                    Value::Text(declaration["path"].as_str().unwrap().to_owned()),
                    Value::Text(declaration.to_string()),
                ],
            )
            .await
            .expect("reviewed declaration bound fixture");
        declarations.push(declaration);
    }
    let candidate = serde_json::json!({
        "sequence_path": "P01/I01/S01",
        "generation": 1,
        "revision_path": "P01/I01/S01/V01",
        "sequence_digest": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "declarations": declarations,
        "edges": [],
        "markdown": "oversized reviewed sequence"
    });
    connection
        .sql_execute(
            "INSERT INTO coordination_sequence_candidate_projection (
                 workspace_id, sequence_path, generation, revision_id, sequence_digest,
                 candidate_json, review_status, last_event_sequence
             ) VALUES (
                 'workspace-0000', 'P01/I01/S01', 1, 'sequence-revision',
                 'sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
                 ?, 'accepted', 1
             )",
            vec![Value::Text(candidate.to_string())],
        )
        .await
        .expect("accepted sequence bound fixture");

    assert!(matches!(
        non_expiring_snapshot(&store).await,
        Err(DashboardSnapshotError::SnapshotLimitExceeded {
            collection: "reviewed cycle declarations per project",
            limit: 256,
        })
    ));
}

#[tokio::test]
async fn dashboard_rejects_projection_disagreement_without_history_inference() {
    let store = empty_store_with_projects(1).await;
    let connection = store.database.connect().expect("fixture connection");
    let reviewed = serde_json::json!({
        "path": "P01/I01/S01/C01",
        "title": "Reviewed cycle",
        "outcome": "Exact current projection",
        "repository": "pisct",
        "specification_sections": [{
            "revision_path": "P01/V01",
            "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
        }],
        "entry_conditions": ["reviewed"],
        "exit_evidence": ["materialized"],
        "handoff": "none"
    });
    let extra = serde_json::json!({
        "path": "P01/I01/S01/C02",
        "title": "Unreviewed extra cycle",
        "outcome": "Must fail closed",
        "repository": "pisct",
        "specification_sections": [{
            "revision_path": "P01/V01",
            "section_id": "01890f4e-7b6a-7c5d-8e9f-0123456789ab"
        }],
        "entry_conditions": ["reviewed"],
        "exit_evidence": ["materialized"],
        "handoff": "none"
    });
    let digest = "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    let candidate = serde_json::json!({
        "sequence_path": "P01/I01/S01",
        "generation": 1,
        "revision_path": "P01/I01/S01/V01",
        "sequence_digest": digest,
        "declarations": [reviewed],
        "edges": [],
        "markdown": "reviewed sequence"
    });
    connection
        .sql_execute(
            "INSERT INTO coordination_sequence_candidate_projection (
                 workspace_id, sequence_path, generation, revision_id, sequence_digest,
                 candidate_json, review_status, last_event_sequence
             ) VALUES ('workspace-0000', 'P01/I01/S01', 1, 'sequence-revision', ?, ?,
                       'accepted', 1)",
            vec![
                Value::Text(digest.to_owned()),
                Value::Text(candidate.to_string()),
            ],
        )
        .await
        .expect("accepted sequence fixture");
    for declaration in [&reviewed, &extra] {
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_declaration_projection (
                     workspace_id, sequence_path, cycle_path, declaration_json, status,
                     sequence_generation, sequence_digest, materialized_cycle_generation,
                     publication_basis_json, last_event_sequence
                 ) VALUES ('workspace-0000', 'P01/I01/S01', ?, ?, 'declared', 1, ?,
                           NULL, NULL, 1)",
                vec![
                    Value::Text(declaration["path"].as_str().unwrap().to_owned()),
                    Value::Text(declaration.to_string()),
                    Value::Text(digest.to_owned()),
                ],
            )
            .await
            .expect("declaration projection fixture");
    }

    assert!(matches!(
        non_expiring_snapshot(&store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));
}

#[tokio::test]
async fn dashboard_issue_projection_orders_bounds_and_separates_findings() {
    let store = empty_store_with_projects(11).await;
    insert_linked_assignments(&store, 0, 1).await;
    insert_findings(&store, 0, 0, 1).await;
    let findings_before = serde_json::to_value(expect_snapshot(&store).await)
        .expect("before issue JSON")["workspaces"][0]["projects"][0]["findings"]
        .clone();

    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 1,
            path: "P01",
            title: "Blocked tie one",
            priority: "critical",
            state: "blocked",
            revision: 2,
            comment_count: 1,
            updated_sequence: 8,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 2,
            path: "P01",
            title: "Blocked tie two",
            priority: "critical",
            state: "blocked",
            revision: 3,
            comment_count: 2,
            updated_sequence: 8,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 3,
            path: "P01",
            title: "Newest blocked critical",
            priority: "critical",
            state: "blocked",
            revision: 4,
            comment_count: 3,
            updated_sequence: 9,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 4,
            path: "P01",
            title: "Blocked high",
            priority: "high",
            state: "blocked",
            revision: 1,
            comment_count: 0,
            updated_sequence: 99,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 5,
            path: "P01",
            title: "Blocked low",
            priority: "low",
            state: "blocked",
            revision: 1,
            comment_count: 0,
            updated_sequence: 100,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 6,
            path: "P01",
            title: "In progress",
            priority: "critical",
            state: "in_progress",
            revision: 1,
            comment_count: 0,
            updated_sequence: 1_000,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 7,
            path: "P01",
            title: "Open",
            priority: "critical",
            state: "open",
            revision: 1,
            comment_count: 0,
            updated_sequence: 2_000,
        },
    )
    .await;
    insert_project_issue_batch(
        &store,
        ProjectIssueBatch {
            workspace_index: 0,
            project_index: 0,
            serial_start: 8,
            count: 98,
            state: "closed",
            priority: "low",
            updated_sequence_start: 1,
        },
    )
    .await;
    let per_project_bound =
        serde_json::to_value(expect_snapshot(&store).await).expect("per-project issue JSON");
    assert_eq!(
        per_project_bound["workspaces"][0]["projects"][0]["issues"]
            .as_array()
            .unwrap()
            .len(),
        100
    );
    assert_eq!(
        per_project_bound["workspaces"][0]["projects"][0]["issue_total"],
        "105"
    );
    assert_eq!(
        per_project_bound["workspaces"][0]["projects"][0]["issues_truncated"],
        true
    );
    for project in 1..11 {
        insert_project_issue_batch(
            &store,
            ProjectIssueBatch {
                workspace_index: 0,
                project_index: project,
                serial_start: 10_000 + project * 1_000,
                count: 100,
                state: "closed",
                priority: "low",
                updated_sequence_start: 1,
            },
        )
        .await;
    }
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 999_999,
            path: "P11",
            title: "Globally ranked blocked issue",
            priority: "critical",
            state: "blocked",
            revision: 1,
            comment_count: 0,
            updated_sequence: 1,
        },
    )
    .await;

    let projected = serde_json::to_value(expect_snapshot(&store).await).expect("issue JSON");
    let projects = projected["workspaces"][0]["projects"]
        .as_array()
        .expect("projects");
    let first = &projects[0];
    let first_issues = first["issues"].as_array().expect("bounded issues");

    assert_eq!(first["issue_total"], "105");
    assert_eq!(first["issues_truncated"], true);
    assert!(first_issues.len() <= 100);
    assert_eq!(
        first_issues
            .iter()
            .take(7)
            .map(|issue| issue["issue_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            issue_id(3),
            issue_id(1),
            issue_id(2),
            issue_id(4),
            issue_id(5),
            issue_id(6),
            issue_id(7),
        ]
    );
    assert_eq!(first["findings"], findings_before);
    assert_eq!(first_issues[0]["attachment"], "P01");
    assert_eq!(first_issues[0]["revision"], "4");
    assert_eq!(first_issues[0]["comment_count"], "3");
    assert_eq!(first_issues[0]["updated_sequence"], "9");
    assert!(first_issues[0].get("detail").is_none());
    assert!(first_issues[0].get("history").is_none());

    assert_eq!(
        projects
            .iter()
            .map(|project| project["issue_total"]
                .as_str()
                .unwrap()
                .parse::<u64>()
                .unwrap())
            .sum::<u64>(),
        1_106
    );
    assert_eq!(
        projects
            .iter()
            .map(|project| project["issues"].as_array().unwrap().len())
            .sum::<usize>(),
        1_024
    );
    assert_eq!(projects[10]["issue_total"], "101");
    assert!(projects[10]["issues"].as_array().unwrap().len() <= 100);
    assert_eq!(projects[10]["issues_truncated"], true);
    assert!(
        projects[10]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["issue_id"] == issue_id(999_999))
    );
}

#[tokio::test]
async fn dashboard_issue_projection_isolates_projects_and_hierarchy_scope() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&store, 0, 2).await;
    insert_projects(&store, 0, 0, 2).await;
    insert_projects(&store, 1, 0, 1).await;
    insert_issue_hierarchy(&store, 0, 0).await;
    insert_issue_hierarchy(&store, 0, 1).await;
    insert_issue_hierarchy(&store, 1, 0).await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 201,
            path: "P01/I01/S01/C01/T01",
            title: "Workspace zero task",
            priority: "normal",
            state: "open",
            revision: 1,
            comment_count: 0,
            updated_sequence: 1,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 202,
            path: "P02/I01",
            title: "Workspace zero project two",
            priority: "normal",
            state: "open",
            revision: 1,
            comment_count: 0,
            updated_sequence: 2,
        },
    )
    .await;
    insert_issue(
        &store,
        1,
        IssueFixture {
            serial: 203,
            path: "P01/I01/S01",
            title: "Workspace one sequence",
            priority: "normal",
            state: "open",
            revision: 1,
            comment_count: 0,
            updated_sequence: 3,
        },
    )
    .await;

    let projected = serde_json::to_value(expect_snapshot(&store).await).expect("issue JSON");
    let workspaces = projected["workspaces"].as_array().unwrap();
    let workspace_zero = workspaces
        .iter()
        .find(|workspace| workspace["workspace_id"] == "workspace-0000")
        .unwrap();
    let workspace_one = workspaces
        .iter()
        .find(|workspace| workspace["workspace_id"] == "workspace-0001")
        .unwrap();

    assert_eq!(
        workspace_zero["projects"][0]["issues"][0]["attachment"],
        "P01/I01/S01/C01/T01"
    );
    assert_eq!(workspace_zero["projects"][0]["issue_total"], "1");
    assert_eq!(
        workspace_zero["projects"][1]["issues"][0]["attachment"],
        "P02/I01"
    );
    assert_eq!(workspace_zero["projects"][1]["issue_total"], "1");
    assert_eq!(
        workspace_one["projects"][0]["issues"][0]["attachment"],
        "P01/I01/S01"
    );
    assert_eq!(workspace_one["projects"][0]["issue_total"], "1");
}

#[tokio::test]
async fn dashboard_issue_projection_rejects_corrupt_rows_without_partial_output() {
    for corruption in ["issue_id", "path", "title", "revision"] {
        let store = empty_store_with_projects(1).await;
        insert_issue(
            &store,
            0,
            IssueFixture {
                serial: 301,
                path: "P01",
                title: "Valid title",
                priority: "normal",
                state: "open",
                revision: 1,
                comment_count: 0,
                updated_sequence: 1,
            },
        )
        .await;
        let sql = match corruption {
            "issue_id" => {
                "PRAGMA ignore_check_constraints = ON; \
                 UPDATE coordination_issue_current SET issue_id = 'not-a-uuid'"
            }
            "path" => {
                "DROP TRIGGER coordination_issue_current_attachment_update; \
                 UPDATE coordination_issue_current SET canonical_path = 'P0001'"
            }
            "title" => "UPDATE coordination_issue_current SET title = '  not normalized  '",
            "revision" => {
                "PRAGMA ignore_check_constraints = ON; \
                 UPDATE coordination_issue_current SET revision = -1"
            }
            _ => unreachable!(),
        };
        store
            .database
            .connect()
            .expect("corruption fixture connection")
            .sql_execute_batch(sql)
            .await
            .expect("corruption fixture");

        assert!(
            matches!(
                non_expiring_snapshot(&store).await,
                Err(DashboardSnapshotError::Store(
                    CoordinationStoreError::CorruptPlanningData(_)
                ))
            ),
            "dashboard accepted corrupt issue {corruption}"
        );
        timeout(
            DIAGNOSTIC_DEADLINE,
            store
                .database
                .connect()
                .expect("post-corruption writer connection")
                .sql_execute(
                    "UPDATE coordination_workspace_projection SET title = 'released'",
                    Vec::<Value>::new(),
                ),
        )
        .await
        .expect("corrupt projection failure must release its transaction")
        .expect("post-corruption writer");
    }
}

#[tokio::test]
async fn dashboard_issue_projection_rejects_cross_project_attachment_beyond_retained_prefix() {
    let store = empty_store_with_projects(1).await;
    insert_project_issue_batch(
        &store,
        ProjectIssueBatch {
            workspace_index: 0,
            project_index: 0,
            serial_start: 400,
            count: 100,
            state: "closed",
            priority: "low",
            updated_sequence_start: 2,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 500,
            path: "P01",
            title: "Corrupt attachment outside retained prefix",
            priority: "low",
            state: "closed",
            revision: 1,
            comment_count: 0,
            updated_sequence: 1,
        },
    )
    .await;

    let before = expect_snapshot(&store).await;
    let project = &before.workspaces[0].projects[0];
    assert_eq!(project.issue_total, 101);
    assert_eq!(project.issues.len(), 100);
    assert!(
        project
            .issues
            .iter()
            .all(|issue| issue.issue_id != issue_id(500)),
        "fixture issue must rank after the retained prefix"
    );

    store
        .database
        .connect()
        .expect("corruption fixture connection")
        .sql_execute_batch(format!(
            "INSERT INTO coordination_entity_projection (
                 entity_id, workspace_id, kind, parent_entity_id, owner_key,
                 canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES (
                 'cross-project-entity', 'workspace-0000', 'project', NULL, 'workspace',
                 'P02', 2, 'Cross-project entity', 0, 0
             );
             DROP TRIGGER coordination_issue_current_attachment_update;
             UPDATE coordination_issue_current
                SET entity_id = 'cross-project-entity'
              WHERE issue_id = '{}';",
            issue_id(500)
        ))
        .await
        .expect("cross-project attachment corruption fixture");

    assert!(matches!(
        non_expiring_snapshot(&store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));
}

#[tokio::test]
async fn dashboard_issue_projection_rejects_control_character_title_at_rank_101() {
    let store = empty_store_with_projects(1).await;
    insert_project_issue_batch(
        &store,
        ProjectIssueBatch {
            workspace_index: 0,
            project_index: 0,
            serial_start: 600,
            count: 100,
            state: "closed",
            priority: "low",
            updated_sequence_start: 2,
        },
    )
    .await;
    insert_issue(
        &store,
        0,
        IssueFixture {
            serial: 700,
            path: "P01",
            title: "Valid title outside retained prefix",
            priority: "low",
            state: "closed",
            revision: 1,
            comment_count: 0,
            updated_sequence: 1,
        },
    )
    .await;

    let before = expect_snapshot(&store).await;
    let project = &before.workspaces[0].projects[0];
    assert_eq!(project.issue_total, 101);
    assert_eq!(project.issues.len(), 100);
    assert!(
        project
            .issues
            .iter()
            .all(|issue| issue.issue_id != issue_id(700)),
        "fixture issue must rank 101 after the retained prefix"
    );

    store
        .database
        .connect()
        .expect("corruption fixture connection")
        .sql_execute(
            "UPDATE coordination_issue_current SET title = ? WHERE issue_id = ?",
            vec![
                Value::Text("Corrupt\u{0007}title outside retained prefix".to_owned()),
                Value::Text(issue_id(700)),
            ],
        )
        .await
        .expect("control-character title corruption fixture");

    assert!(matches!(
        non_expiring_snapshot(&store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));
}

#[tokio::test]
async fn dependency_query_count_is_constant_with_assignment_count() {
    let zero = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&zero, 0, 2).await;
    insert_projects(&zero, 0, 0, 2).await;
    insert_projects(&zero, 1, 0, 1).await;
    let one = empty_store_with_projects(1).await;
    insert_actions(&one, 0, 0, 1).await;
    let many = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&many, 0, 2).await;
    insert_projects(&many, 0, 0, 2).await;
    insert_projects(&many, 1, 0, 1).await;
    insert_scoped_action(&many, 0, 0, 0, &[]).await;
    insert_scoped_action(&many, 0, 0, 1, &[]).await;
    insert_scoped_action(&many, 0, 1, 0, &[]).await;
    insert_scoped_action(&many, 1, 0, 0, &[]).await;

    let mut counts = Vec::new();
    for store in [&zero, &one, &many] {
        let (result, query_counts) = record_projection_queries(snapshot(store)).await;
        result.expect("recorded projection");
        counts.push(query_counts.dependencies);
    }

    assert_eq!(counts, vec![1, 1, 1]);
}

#[tokio::test]
async fn selected_project_payload_query_count_is_fixed_at_maximum_population() {
    let one = empty_store_with_projects(1).await;
    let maximum = CoordinationStore::open_memory_isolated()
        .await
        .expect("maximum store");
    insert_workspaces(&maximum, 0, 4).await;
    for workspace in 0..4 {
        insert_projects(&maximum, workspace, 0, 128).await;
    }

    let (one_result, one_queries) = timeout(
        Duration::from_secs(30),
        record_projection_queries(non_expiring_snapshot(&one)),
    )
    .await
    .expect("one-project diagnostic watchdog");
    one_result.expect("one-project projection");
    let (maximum_result, maximum_queries) = timeout(
        Duration::from_secs(30),
        record_projection_queries(non_expiring_snapshot(&maximum)),
    )
    .await
    .expect("maximum-project diagnostic watchdog");
    maximum_result.expect("maximum-project projection");

    assert_eq!(
        one_queries,
        RecordedProjectionQueries {
            entities: 1,
            revisions: 1,
            assignments: 1,
            dependencies: 1,
            review_receipts: 1,
            findings: 1,
            issue_validation: 2,
            issue_totals: 1,
            issues: 1,
            verification: 1,
            git_bases: 1,
            git_spans: 1,
            generation: 1,
            lifecycle_stage: 1,
            reconciliation_receipts: 1,
            reconciliation_actions: 1,
            cycle_declarations: 1,
            unified_state: 5,
            payload_queries: 23,
        }
    );
    assert_eq!(one_queries, maximum_queries);
}

#[tokio::test]
async fn batched_payloads_preserve_project_identity_and_numeric_order() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&store, 0, 1).await;
    insert_projects(&store, 0, 2, 1).await;
    insert_projects(&store, 0, 0, 2).await;
    for project in 0..3 {
        insert_scoped_action(&store, 0, project, 0, &[&task_path(project, 998)]).await;
        insert_generations(&store, project, 0, 1).await;
    }
    insert_revisions(&store, 0, 1, 1, 2).await;

    let snapshot = expect_snapshot(&store).await;
    let projects = &snapshot.workspaces[0].projects;

    assert_eq!(
        projects
            .iter()
            .map(|project| project.path.as_str())
            .collect::<Vec<_>>(),
        ["P01", "P02", "P03"]
    );
    for (index, project) in projects.iter().enumerate() {
        assert_eq!(project.assignments[0].path, task_path(index, 0));
        assert_eq!(project.assignments[0].dependencies, [task_path(index, 998)]);
        assert_eq!(project.lifecycle_stage.as_deref(), Some("execution"));
        assert_eq!(project.generation[0].snapshot_digest, "snapshot-0");
    }
    assert_eq!(projects[0].entities[0].revisions, ["P01/V02", "P01/V01"]);
    assert!(projects[1].entities[0].revisions.is_empty());
    assert!(projects[2].entities[0].revisions.is_empty());
}

mod issue {
    use std::collections::BTreeMap;

    use serde_json::json;
    use turso::Value;

    use super::{DashboardSnapshotError, expect_snapshot, non_expiring_snapshot};
    use crate::coordination::{
        issue_mutation::IssueReferenceAuthority,
        issue_tests::issue_store,
        issues::NormalizedIssueCreate,
        role::{
            IssuePriorityInput,
            issue_contract::{
                IssueCreateRequest, IssueCreateRowInput, IssueLabelInput, IssueReferenceInput,
            },
        },
        store::CoordinationStoreError,
        transaction_boundary::StoreSql as _,
    };

    #[tokio::test]
    async fn dashboard_issue_summary_survives_projection_replacement() {
        let repository = "/workspace/dashboard-final-issue-summary";
        let store = issue_store(repository).await;
        let runtime = store
            .workspace_for_repository(repository)
            .await
            .unwrap()
            .unwrap();
        let reference_authority = IssueReferenceAuthority::for_test(repository);
        let created = store
            .create_issues(
                &runtime,
                &reference_authority,
                NormalizedIssueCreate::try_from(IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![IssueCreateRowInput {
                        path: "P01".into(),
                        title: "Final projection summary".into(),
                        body: "Private complete body".into(),
                        priority: IssuePriorityInput::Critical,
                        labels: vec![IssueLabelInput::parse("Dashboard").unwrap()],
                        attributes: BTreeMap::from([("surface".into(), json!("summary"))]),
                        references: vec![IssueReferenceInput::Url {
                            value: "https://example.test/dashboard".into(),
                        }],
                    }],
                })
                .unwrap(),
            )
            .await
            .expect("seed final issue projection");

        let projected = serde_json::to_value(expect_snapshot(&store).await).unwrap();
        let summary = &projected["workspaces"][0]["projects"][0]["issues"][0];
        assert_eq!(summary["issue_id"], created.items[0].summary.issue_id);
        assert_eq!(summary["title"], "Final projection summary");
        assert_eq!(summary["priority"], "critical");
        for private in ["body", "labels", "attributes", "references", "activity"] {
            assert!(summary.get(private).is_none(), "dashboard leaked {private}");
        }

        store
            .database
            .connect()
            .unwrap()
            .sql_execute(
                "UPDATE coordination_issue_current SET labels_json = ? WHERE issue_id = ?",
                vec![
                    Value::Text("[\"NOT-NORMALIZED\"]".into()),
                    Value::Text(created.items[0].summary.issue_id.clone()),
                ],
            )
            .await
            .unwrap();
        assert!(matches!(
            non_expiring_snapshot(&store).await,
            Err(DashboardSnapshotError::Store(
                CoordinationStoreError::CorruptPlanningData(_)
            ))
        ));
    }
}

#[tokio::test]
async fn projects_without_actions_have_no_stage_and_latest_action_stage_wins() {
    let store = empty_store_with_projects(2).await;
    insert_lifecycle_action(&store, 0, 0, 0, "planning", 7).await;
    insert_lifecycle_action(&store, 0, 0, 1, "execution", 19).await;

    let snapshot = expect_snapshot(&store).await;
    let projects = &snapshot.workspaces[0].projects;

    assert_eq!(projects[0].path, "P01");
    assert_eq!(projects[0].lifecycle_stage.as_deref(), Some("execution"));
    assert_eq!(projects[1].path, "P02");
    assert_eq!(projects[1].lifecycle_stage, None);
}

#[tokio::test]
async fn batched_dependencies_preserve_assignment_json_meaning() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&store, 0, 2).await;
    insert_projects(&store, 0, 0, 2).await;
    insert_projects(&store, 1, 0, 1).await;
    insert_scoped_action(
        &store,
        0,
        0,
        0,
        &[
            "P01/I01/S01/C01/T03",
            "P01/I01/S01/C01/T01",
            "P01/I01/S01/C01/T02",
        ],
    )
    .await;
    insert_scoped_action(&store, 0, 1, 0, &["P02/I01/S01/C01/T09"]).await;
    insert_scoped_action(&store, 1, 0, 0, &["P01/I01/S01/C01/T999"]).await;

    let projected = expect_snapshot(&store).await;
    let workspace_zero = projected
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == "workspace-0000")
        .expect("workspace zero");
    let project_zero = workspace_zero
        .projects
        .iter()
        .find(|project| project.path == "P01")
        .expect("workspace-zero project zero");
    let project_one = workspace_zero
        .projects
        .iter()
        .find(|project| project.path == "P02")
        .expect("workspace-zero project one");
    let workspace_one = projected
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == "workspace-0001")
        .expect("workspace one");

    assert_eq!(
        project_zero.assignments[0].dependencies,
        [
            "P01/I01/S01/C01/T01",
            "P01/I01/S01/C01/T02",
            "P01/I01/S01/C01/T03"
        ]
    );
    assert_eq!(
        project_one.assignments[0].dependencies,
        ["P02/I01/S01/C01/T09"]
    );
    assert_eq!(
        workspace_one.projects[0].assignments[0].dependencies,
        ["P01/I01/S01/C01/T999"]
    );
}

#[tokio::test]
async fn canonical_width_boundary_orders_entities_assignments_and_dependencies() {
    let store = empty_store_with_projects(1).await;
    insert_child_entities(&store, 98, 2).await;
    insert_actions(&store, 0, 98, 2).await;
    insert_dependencies(&store, 0, 98, 1, 98, 2).await;

    let projected = expect_snapshot(&store).await;
    let project = &projected.workspaces[0].projects[0];

    assert_eq!(
        project
            .entities
            .iter()
            .map(|entity| entity.path.as_str())
            .collect::<Vec<_>>(),
        ["P01", "P01/I99", "P01/I100"]
    );
    assert_eq!(
        project
            .assignments
            .iter()
            .map(|assignment| assignment.path.as_str())
            .collect::<Vec<_>>(),
        ["P01/I01/S01/C01/T99", "P01/I01/S01/C01/T100"]
    );
    assert_eq!(
        project.assignments[0].dependencies,
        ["P01/I01/S01/C01/T99", "P01/I01/S01/C01/T100"]
    );
}

#[tokio::test]
async fn dashboard_rejects_noncanonical_entity_assignment_and_dependency_paths() {
    let entity_store = empty_store_with_projects(1).await;
    entity_store
        .database
        .connect()
        .expect("entity fixture connection")
        .sql_execute(
            "UPDATE coordination_entity_projection
             SET canonical_path = 'P0001'
             WHERE entity_id = 'project-w0000-p0000'",
            Vec::<Value>::new(),
        )
        .await
        .expect("noncanonical entity fixture");
    assert!(matches!(
        non_expiring_snapshot(&entity_store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));

    let assignment_store = empty_store_with_projects(1).await;
    assignment_store
        .database
        .connect()
        .expect("assignment fixture connection")
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES ('noncanonical-assignment', 'workspace-0000', 'P01',
                       'P01/I01/S01/C01/T0001', 1, 'worker', 'implement', 'execution', 'pending', 1,
                       NULL, NULL, NULL, NULL, 0)",
            Vec::<Value>::new(),
        )
        .await
        .expect("noncanonical assignment fixture");
    assert!(matches!(
        non_expiring_snapshot(&assignment_store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));

    let dependency_store = empty_store_with_projects(1).await;
    insert_actions(&dependency_store, 0, 0, 1).await;
    dependency_store
        .database
        .connect()
        .expect("dependency fixture connection")
        .sql_execute(
            "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
             VALUES ('action-p0000-a00000', 'P01/I01/S01/C01/T0001')",
            Vec::<Value>::new(),
        )
        .await
        .expect("noncanonical dependency fixture");
    assert!(matches!(
        non_expiring_snapshot(&dependency_store).await,
        Err(DashboardSnapshotError::Store(
            CoordinationStoreError::CorruptPlanningData(_)
        ))
    ));
}

#[tokio::test]
async fn revision_selection_is_bounded_to_selected_entities() {
    let store = empty_store_with_projects(1).await;
    insert_revisions(&store, 0, 1, 1, 3).await;
    insert_unselected_revisions(&store, REVISIONS_PER_ENTITY.maximum + 1).await;

    let projected = expect_snapshot(&store).await;

    assert_eq!(
        projected.workspaces[0].projects[0].entities[0].revisions,
        ["P01/V03", "P01/V02", "P01/V01"]
    );
}

#[tokio::test]
async fn concurrent_writer_cannot_mix_dashboard_snapshot_generations() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let before = serde_json::to_value(snapshot(&store).await.expect("before snapshot"))
        .expect("before JSON");
    let (task, mut checkpoints, resume) =
        controlled_snapshot(store.clone(), ProjectionBudget::non_expiring());
    reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

    import_workspace(&store).await;
    resume.send(()).expect("resume after writer");
    reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;
    resume.send(()).expect("resume construction");
    let observed = serde_json::to_value(
        timeout(DIAGNOSTIC_DEADLINE, task)
            .await
            .expect("snapshot diagnostic deadline")
            .expect("snapshot task")
            .expect("snapshot"),
    )
    .expect("observed JSON");
    let after =
        serde_json::to_value(snapshot(&store).await.expect("after snapshot")).expect("after JSON");

    assert_eq!(
        observed, before,
        "the response must remain wholly before the writer"
    );
    assert_ne!(
        after, before,
        "the committed writer must change the next response"
    );
    assert_eq!(after["workspaces"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        after["workspaces"][0]["projects"][0]["entities"][0]["revisions"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

#[tokio::test]
async fn manual_deadline_expires_after_checkpoint_and_releases_transaction() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let (budget, budget_handle) = ProjectionBudget::manual();
    let (reached_tx, mut checkpoints) = mpsc::unbounded_channel();
    let (resume, resume_rx) = mpsc::unbounded_channel();
    let task_store = store.clone();
    let mut task = tokio::spawn(async move {
        snapshot_with_budget_and_control(
            &task_store,
            budget,
            Some(SnapshotTestControl::new(reached_tx, resume_rx)),
        )
        .await
    });
    reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

    budget_handle.advance_past_deadline();
    resume.send(()).expect("resume after manual expiry");
    resume.send(()).expect("resume final construction");
    let result = match timeout(DIAGNOSTIC_DEADLINE, &mut task).await {
        Ok(result) => result.expect("snapshot task"),
        Err(error) => {
            task.abort();
            panic!("manual snapshot did not finish after expiry: {error}");
        }
    };
    assert!(matches!(
        result,
        Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
    ));

    import_workspace(&store).await;
    let after = timeout(DIAGNOSTIC_DEADLINE, non_expiring_snapshot(&store))
        .await
        .expect("post-expiry diagnostic watchdog")
        .expect("post-expiry snapshot");
    assert_eq!(after.workspaces.len(), 1);
}

#[tokio::test]
async fn manual_progress_does_not_reset_absolute_deadline() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let (budget, budget_handle) = ProjectionBudget::manual();
    let (mut task, mut checkpoints, resume) = controlled_snapshot(store, budget);
    reached(&mut checkpoints, SnapshotCheckpoint::WorkspacesSelected).await;

    budget_handle.advance_past_deadline();
    resume.send(()).expect("resume first query phase");
    reached(&mut checkpoints, SnapshotCheckpoint::RevisionsLoaded).await;
    resume.send(()).expect("resume final construction");

    let result = match timeout(DIAGNOSTIC_DEADLINE, &mut task).await {
        Ok(result) => result.expect("snapshot task"),
        Err(error) => {
            task.abort();
            panic!("manual snapshot did not finish after progress: {error}");
        }
    };
    assert!(matches!(
        result,
        Err(DashboardSnapshotError::SnapshotDeadlineExceeded)
    ));
}

#[tokio::test]
async fn workspace_first_excess_row_names_limit() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&store, 0, 32).await;
    assert_eq!(expect_snapshot(&store).await.workspaces.len(), 32);

    store
        .database
        .connect()
        .expect("fixture connection")
        .sql_execute(
            "UPDATE coordination_workspace_projection SET title = ? WHERE workspace_id = ?",
            vec![
                Value::Text("x".repeat(SNAPSHOT_FIELD_BYTE_BUDGET + 1)),
                Value::Text(workspace_id(0)),
            ],
        )
        .await
        .expect("oversized partial collection fixture");
    insert_workspaces(&store, 32, 1).await;
    expect_limit(&store, "workspaces", 32).await;

    timeout(DIAGNOSTIC_DEADLINE, insert_workspaces(&store, 33, 1))
        .await
        .expect("limit failure must release its read transaction");
}

#[tokio::test]
async fn project_limits_use_non_expiring_correctness_budget() {
    let per_workspace = empty_store_with_projects(128).await;
    assert_eq!(
        non_expiring_snapshot(&per_workspace)
            .await
            .expect("exact limit")
            .workspaces[0]
            .projects
            .len(),
        128
    );
    insert_projects(&per_workspace, 0, 128, 1).await;
    expect_limit(&per_workspace, "projects per workspace", 128).await;

    let total = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    insert_workspaces(&total, 0, 5).await;
    for workspace in 0..4 {
        insert_projects(&total, workspace, 0, 128).await;
    }
    let exact = non_expiring_snapshot(&total)
        .await
        .expect("exact total limit");
    assert_eq!(
        exact
            .workspaces
            .iter()
            .map(|workspace| workspace.projects.len())
            .sum::<usize>(),
        512
    );
    insert_projects(&total, 4, 0, 1).await;
    expect_limit(&total, "projects total", 512).await;
}

#[tokio::test]
async fn batched_entity_and_revision_limits_preserve_first_error() {
    let entities = empty_store_with_projects(1).await;
    insert_child_entities(&entities, 0, 4_095).await;
    assert_eq!(
        expect_snapshot(&entities).await.workspaces[0].projects[0]
            .entities
            .len(),
        4_096
    );
    insert_child_entities(&entities, 4_095, 1).await;
    expect_limit(&entities, "entities total", 4_096).await;

    let per_entity = empty_store_with_projects(1).await;
    insert_revisions(&per_entity, 0, 1, 1, 64).await;
    assert_eq!(
        expect_snapshot(&per_entity).await.workspaces[0].projects[0].entities[0]
            .revisions
            .len(),
        64
    );
    insert_revisions(&per_entity, 0, 1, 65, 1).await;
    expect_limit(&per_entity, "revisions per entity", 64).await;

    let total_revisions = empty_store_with_projects(1).await;
    insert_child_entities(&total_revisions, 0, 128).await;
    insert_revisions(&total_revisions, 0, 128, 1, 64).await;
    let exact = expect_snapshot(&total_revisions).await;
    assert_eq!(
        exact.workspaces[0].projects[0]
            .entities
            .iter()
            .map(|entity| entity.revisions.len())
            .sum::<usize>(),
        8_192
    );
    insert_revisions(&total_revisions, 128, 1, 1, 1).await;
    expect_limit(&total_revisions, "revisions total", 8_192).await;
}

#[tokio::test]
async fn batched_assignment_and_dependency_limits_preserve_first_error() {
    let per_project = empty_store_with_projects(1).await;
    insert_actions(&per_project, 0, 0, 2_048).await;
    assert_eq!(
        expect_snapshot(&per_project).await.workspaces[0].projects[0]
            .assignments
            .len(),
        2_048
    );
    insert_actions(&per_project, 0, 2_048, 1).await;
    expect_limit(&per_project, "assignments per project", 2_048).await;

    let total_assignments = empty_store_with_projects(3).await;
    insert_actions(&total_assignments, 0, 0, 2_048).await;
    insert_actions(&total_assignments, 1, 0, 2_048).await;
    let exact = expect_snapshot(&total_assignments).await;
    assert_eq!(
        exact.workspaces[0]
            .projects
            .iter()
            .map(|project| project.assignments.len())
            .sum::<usize>(),
        4_096
    );
    insert_actions(&total_assignments, 2, 0, 1).await;
    expect_limit(&total_assignments, "assignments total", 4_096).await;

    let per_assignment = empty_store_with_projects(1).await;
    insert_actions(&per_assignment, 0, 0, 1).await;
    insert_dependencies(&per_assignment, 0, 0, 1, 0, 64).await;
    assert_eq!(
        expect_snapshot(&per_assignment).await.workspaces[0].projects[0].assignments[0]
            .dependencies
            .len(),
        64
    );
    insert_dependencies(&per_assignment, 0, 0, 1, 64, 1).await;
    expect_limit(&per_assignment, "dependencies per assignment", 64).await;

    let total_dependencies = empty_store_with_projects(1).await;
    insert_actions(&total_dependencies, 0, 0, 257).await;
    insert_dependencies(&total_dependencies, 0, 0, 256, 0, 64).await;
    let exact = expect_snapshot(&total_dependencies).await;
    assert_eq!(
        exact.workspaces[0].projects[0]
            .assignments
            .iter()
            .map(|assignment| assignment.dependencies.len())
            .sum::<usize>(),
        16_384
    );
    insert_dependencies(&total_dependencies, 0, 256, 1, 0, 1).await;
    expect_limit(&total_dependencies, "dependencies total", 16_384).await;
}

#[tokio::test]
async fn batched_history_limits_preserve_first_error() {
    let findings_per_project = empty_store_with_projects(1).await;
    insert_linked_assignments(&findings_per_project, 0, 1).await;
    insert_findings(&findings_per_project, 0, 0, 100).await;
    assert_eq!(
        expect_snapshot(&findings_per_project).await.workspaces[0].projects[0]
            .findings
            .len(),
        100
    );
    insert_findings(&findings_per_project, 0, 100, 1).await;
    expect_limit(&findings_per_project, "findings per project", 100).await;

    let findings_total = empty_store_with_projects(11).await;
    for project in 0..11 {
        insert_linked_assignments(&findings_total, project, 1).await;
        insert_findings(
            &findings_total,
            project,
            0,
            if project < 10 { 100 } else { 24 },
        )
        .await;
    }
    let exact = expect_snapshot(&findings_total).await;
    assert_eq!(
        exact.workspaces[0]
            .projects
            .iter()
            .map(|project| project.findings.len())
            .sum::<usize>(),
        1_024
    );
    insert_findings(&findings_total, 10, 24, 1).await;
    expect_limit(&findings_total, "findings total", 1_024).await;

    let verification_per_project = empty_store_with_projects(1).await;
    insert_linked_assignments(&verification_per_project, 0, 1).await;
    insert_verification(&verification_per_project, 0, 0, 20).await;
    assert_eq!(
        expect_snapshot(&verification_per_project).await.workspaces[0].projects[0]
            .verification
            .len(),
        20
    );
    insert_verification(&verification_per_project, 0, 20, 1).await;
    expect_limit(
        &verification_per_project,
        "verification records per project",
        20,
    )
    .await;

    let verification_total = empty_store_with_projects(52).await;
    for project in 0..52 {
        insert_linked_assignments(&verification_total, project, 1).await;
        insert_verification(
            &verification_total,
            project,
            0,
            if project < 51 { 20 } else { 4 },
        )
        .await;
    }
    let exact = expect_snapshot(&verification_total).await;
    assert_eq!(
        exact.workspaces[0]
            .projects
            .iter()
            .map(|project| project.verification.len())
            .sum::<usize>(),
        1_024
    );
    insert_verification(&verification_total, 51, 4, 1).await;
    expect_limit(&verification_total, "verification records total", 1_024).await;

    let git_bases = empty_store_with_projects(1).await;
    insert_linked_assignments(&git_bases, 0, 21).await;
    insert_git_records(&git_bases, 0, 0, 20, 0, 0).await;
    assert_eq!(
        expect_snapshot(&git_bases).await.workspaces[0].projects[0]
            .git
            .bases
            .len(),
        20
    );
    insert_git_records(&git_bases, 0, 20, 1, 0, 0).await;
    expect_limit(&git_bases, "Git bases per project", 20).await;

    let git_spans = empty_store_with_projects(1).await;
    insert_linked_assignments(&git_spans, 0, 21).await;
    insert_git_records(&git_spans, 0, 0, 0, 0, 20).await;
    assert_eq!(
        expect_snapshot(&git_spans).await.workspaces[0].projects[0]
            .git
            .spans
            .len(),
        20
    );
    insert_git_records(&git_spans, 0, 0, 0, 20, 1).await;
    expect_limit(&git_spans, "Git spans per project", 20).await;

    let git_total = empty_store_with_projects(52).await;
    for project in 0..52 {
        insert_linked_assignments(&git_total, project, 20).await;
        let records = if project < 51 { 20 } else { 4 };
        insert_git_records(&git_total, project, 0, records, 0, records).await;
    }
    let exact = expect_snapshot(&git_total).await;
    assert_eq!(
        exact.workspaces[0]
            .projects
            .iter()
            .map(|project| project.git.bases.len() + project.git.spans.len())
            .sum::<usize>(),
        2_048
    );
    insert_git_records(&git_total, 51, 4, 1, 0, 0).await;
    expect_limit(&git_total, "Git records total", 2_048).await;

    let generation_per_project = empty_store_with_projects(1).await;
    insert_generations(&generation_per_project, 0, 0, 20).await;
    assert_eq!(
        expect_snapshot(&generation_per_project).await.workspaces[0].projects[0]
            .generation
            .len(),
        20
    );
    insert_generations(&generation_per_project, 0, 20, 1).await;
    expect_limit(
        &generation_per_project,
        "generation records per project",
        20,
    )
    .await;

    let generation_total = empty_store_with_projects(52).await;
    for project in 0..52 {
        insert_generations(
            &generation_total,
            project,
            0,
            if project < 51 { 20 } else { 4 },
        )
        .await;
    }
    let exact = expect_snapshot(&generation_total).await;
    assert_eq!(
        exact.workspaces[0]
            .projects
            .iter()
            .map(|project| project.generation.len())
            .sum::<usize>(),
        1_024
    );
    insert_generations(&generation_total, 51, 4, 1).await;
    expect_limit(&generation_total, "generation records total", 1_024).await;
}

#[tokio::test]
async fn batched_git_limits_preserve_basis_span_and_aggregate_precedence() {
    let basis_and_aggregate = empty_store_with_projects(103).await;
    for project in 0..101 {
        insert_linked_assignments(&basis_and_aggregate, project, 20).await;
        insert_git_records(&basis_and_aggregate, project, 0, 20, 0, 0).await;
    }
    insert_linked_assignments(&basis_and_aggregate, 101, 8).await;
    insert_git_records(&basis_and_aggregate, 101, 0, 8, 0, 0).await;
    insert_linked_assignments(&basis_and_aggregate, 102, 21).await;
    insert_git_records(&basis_and_aggregate, 102, 0, 21, 0, 0).await;
    expect_limit(&basis_and_aggregate, "Git bases per project", 20).await;

    let span_and_aggregate = empty_store_with_projects(103).await;
    for project in 0..101 {
        insert_linked_assignments(&span_and_aggregate, project, 20).await;
        insert_git_records(&span_and_aggregate, project, 0, 20, 0, 0).await;
    }
    insert_linked_assignments(&span_and_aggregate, 101, 8).await;
    insert_git_records(&span_and_aggregate, 101, 0, 8, 0, 0).await;
    insert_linked_assignments(&span_and_aggregate, 102, 21).await;
    insert_git_records(&span_and_aggregate, 102, 0, 0, 0, 21).await;
    expect_limit(&span_and_aggregate, "Git spans per project", 20).await;

    let shared_aggregate = empty_store_with_projects(52).await;
    for project in 0..52 {
        insert_linked_assignments(&shared_aggregate, project, 20).await;
        let records = if project < 51 { 20 } else { 4 };
        insert_git_records(&shared_aggregate, project, 0, records, 0, records).await;
    }
    let exact = expect_snapshot(&shared_aggregate).await;
    assert_eq!(
        exact.workspaces[0]
            .projects
            .iter()
            .map(|project| project.git.bases.len() + project.git.spans.len())
            .sum::<usize>(),
        2_048
    );
    insert_git_records(&shared_aggregate, 51, 4, 1, 0, 0).await;
    expect_limit(&shared_aggregate, "Git records total", 2_048).await;
}

#[tokio::test]
async fn field_budget_accepts_exact_limit_and_rejects_first_excess_byte() {
    let exact_title = "a".repeat(workspace_title_byte_allowance());
    let exact = store_with_workspace_title(exact_title.clone()).await;
    assert_eq!(
        expect_snapshot(&exact).await.workspaces[0].title,
        exact_title
    );

    let excess = store_with_workspace_title(format!("{exact_title}x")).await;
    assert!(matches!(
        snapshot(&excess).await,
        Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
    ));
}

#[tokio::test]
async fn multibyte_utf8_field_budget_counts_encoded_bytes() {
    let exact_title = multibyte_title_with_encoded_len(workspace_title_byte_allowance());
    assert!(exact_title.chars().count() < exact_title.len());
    let exact = store_with_workspace_title(exact_title.clone()).await;
    assert_eq!(
        expect_snapshot(&exact).await.workspaces[0].title,
        exact_title
    );

    let excess = store_with_workspace_title(format!("{exact_title}x")).await;
    assert!(matches!(
        snapshot(&excess).await,
        Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
    ));
}

#[tokio::test]
async fn field_budget_charges_canonical_emitted_width_boundary_candidates() {
    let exact = store_with_canonical_width_boundary_field_bytes(0).await;
    let projected = expect_snapshot(&exact).await;

    assert_eq!(
        projected.workspaces[0].projects[0]
            .entities
            .iter()
            .map(|entity| entity.path.as_str())
            .collect::<Vec<_>>(),
        ["P01", "P01/I99", "P01/I100"]
    );
    assert_eq!(
        projected.workspaces[0].projects[0]
            .assignments
            .iter()
            .map(|assignment| assignment.path.as_str())
            .collect::<Vec<_>>(),
        ["P01/I01/S01/C01/T99", "P01/I01/S01/C01/T100"]
    );
    assert_eq!(
        projected.workspaces[0].projects[0].assignments[0].dependencies,
        ["P01/I01/S01/C01/T99", "P01/I01/S01/C01/T100"]
    );

    let first_excess = store_with_canonical_width_boundary_field_bytes(1).await;
    assert!(matches!(
        non_expiring_snapshot(&first_excess).await,
        Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
    ));
}

#[tokio::test]
async fn field_budget_failure_releases_read_transaction() {
    let title = "a".repeat(workspace_title_byte_allowance() + 1);
    let store = store_with_workspace_title(title).await;
    assert!(matches!(
        snapshot(&store).await,
        Err(DashboardSnapshotError::SnapshotByteBudgetExceeded)
    ));

    timeout(
        DIAGNOSTIC_DEADLINE,
        store
            .database
            .connect()
            .expect("fixture writer connection")
            .sql_execute(
                "UPDATE coordination_workspace_projection SET title = ? WHERE workspace_id = ?",
                vec![
                    Value::Text("released".to_owned()),
                    Value::Text(workspace_id(0)),
                ],
            ),
    )
    .await
    .expect("byte-budget failure must release its read transaction")
    .expect("post-failure writer");
    assert_eq!(
        expect_snapshot(&store).await.workspaces[0].title,
        "released"
    );
}
