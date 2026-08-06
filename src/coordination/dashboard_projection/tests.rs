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
    let store = CoordinationStore::open_memory().await.expect("store");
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
            "schema": "surgeist-agent:coordination:dashboard:v1",
            "workspaces": [],
        })
    );
}

#[tokio::test]
async fn dependency_query_count_is_constant_with_assignment_count() {
    let zero = CoordinationStore::open_memory().await.expect("store");
    insert_workspaces(&zero, 0, 2).await;
    insert_projects(&zero, 0, 0, 2).await;
    insert_projects(&zero, 1, 0, 1).await;
    let one = empty_store_with_projects(1).await;
    insert_actions(&one, 0, 0, 1).await;
    let many = CoordinationStore::open_memory().await.expect("store");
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
    let maximum = CoordinationStore::open_memory()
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
            findings: 1,
            verification: 1,
            git_bases: 1,
            git_spans: 1,
            generation: 1,
            lifecycle_stage: 1,
            payload_queries: 10,
        }
    );
    assert_eq!(one_queries, maximum_queries);
}

#[tokio::test]
async fn batched_payloads_preserve_project_identity_and_numeric_order() {
    let store = CoordinationStore::open_memory().await.expect("store");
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
    let store = CoordinationStore::open_memory().await.expect("store");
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
    let store = CoordinationStore::open_memory().await.expect("store");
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
    let store = CoordinationStore::open_memory().await.expect("store");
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
    let store = CoordinationStore::open_memory().await.expect("store");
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
    let store = CoordinationStore::open_memory().await.expect("store");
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

    let total = CoordinationStore::open_memory().await.expect("store");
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
    let store = empty_store_with_projects(1).await;
    let action_id = "a".repeat(SNAPSHOT_FIELD_BYTE_BUDGET / 2 + 1);
    let connection = store.database.connect().expect("fixture connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_action_projection (
                 action_id, workspace_id, project_path, target_path, generation, role,
                 action_kind, lifecycle_stage, state, precedence, assignment_id,
                 planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                 last_sequence
             ) VALUES (?, 'workspace-0000', 'P01', 'P01/I01/S01/C01/T99', 1, 'worker',
                       'implement', 'execution', 'pending', 1,
                       NULL, NULL, NULL, NULL, 0)",
            vec![Value::Text(action_id.clone())],
        )
        .await
        .expect("oversized action fixture");
    for dependency in 99..=100 {
        connection
            .sql_execute(
                "INSERT INTO coordination_action_dependencies (action_id, dependency_path)
                 VALUES (?, ?)",
                vec![
                    Value::Text(action_id.clone()),
                    Value::Text(canonical_path(format!("P01/I01/S01/C01/T{dependency}"))),
                ],
            )
            .await
            .expect("dependency fixture");
    }

    let projected = expect_snapshot(&store).await;

    assert_eq!(
        projected.workspaces[0].projects[0].assignments[0].path,
        "P01/I01/S01/C01/T99"
    );
    assert_eq!(
        projected.workspaces[0].projects[0].assignments[0].dependencies,
        ["P01/I01/S01/C01/T99", "P01/I01/S01/C01/T100"]
    );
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
