use turso::Value;

use crate::model::{
    CheckInTaskRequest, CheckOutNextTaskRequest, Command, CreateCycleRequest, EntityKind,
    EventPayload, SetTaskStateRequest, TaskDefinitionInput, TaskStatus, TaskTransition,
    WorkQueueRequest,
};

use super::super::{StoreError, TelemetryStore, audit_dependency_projection};

use super::support::{
    checkout_task, create_cycle, create_fixture, create_hierarchy_fixture, set_archived,
};

async fn create_task_fixture(store: &TelemetryStore, workspace: &str) -> String {
    let (_, _, sequence_id) = create_fixture(store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(store, workspace, &sequence_id, cursor).await;
    store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .projects[0]
        .initiatives[0]
        .sequences[0]
        .cycles[0]
        .tasks[0]
        .path
        .clone()
}

fn checkin_task_command(
    workspace: &str,
    task_id: &str,
    actor_workspace_id: &str,
    command_id: &str,
    cursor: i64,
) -> Command {
    CheckInTaskRequest {
        command_id: command_id.into(),
        workspace_id: workspace.into(),
        actor_workspace_id: Some(actor_workspace_id.into()),
        expected_workspace_sequence: cursor,
        task_path: task_id.into(),
        note: Some("Coordinator returned the task to pending work".into()),
    }
    .normalize()
    .expect("check-out command")
}

#[tokio::test]
async fn projection_exposes_deterministic_next_task() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;

    let queue = store
        .work_queue(
            &WorkQueueRequest {
                workspace_id: workspace.into(),
                format: None,
                scope: None,
                include_archived: None,
            }
            .normalize()
            .expect("request"),
        )
        .await
        .expect("queue");

    assert_eq!(queue.ready.len(), 1);
    assert_eq!(queue.next.expect("next").path, "P01/I01/S01/C01/T01");
}

#[tokio::test]
async fn cyclic_task_dependencies_are_rejected() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-cycle-dependency";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    let error = store
        .execute(
            &CreateCycleRequest {
                command_id: "cmd-cycle-loop".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                path: format!("{sequence_id}/C01"),
                title: "Cycle".into(),
                tasks: vec![
                    TaskDefinitionInput {
                        path: format!("{sequence_id}/C01/T01"),
                        title: "One".into(),
                        depends_on: vec![format!("{sequence_id}/C01/T02")],
                    },
                    TaskDefinitionInput {
                        path: format!("{sequence_id}/C01/T02"),
                        title: "Two".into(),
                        depends_on: vec![format!("{sequence_id}/C01/T01")],
                    },
                ],
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect_err("dependency cycle");

    assert!(matches!(
        error,
        StoreError::InvalidHierarchyDependency { path, .. }
            if path == format!("{sequence_id}/C01")
    ));
}

#[tokio::test]
async fn create_cycle_allows_forward_same_cycle_dependency() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-forward-dependency";
    let (_, _, sequence_path) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    store
        .execute(
            &CreateCycleRequest {
                command_id: "cmd-forward-dependency".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                path: format!("{sequence_path}/C01"),
                title: "Forward dependency".into(),
                tasks: vec![
                    TaskDefinitionInput {
                        path: format!("{sequence_path}/C01/T01"),
                        title: "Depends on later task".into(),
                        depends_on: vec![format!("{sequence_path}/C01/T02")],
                    },
                    TaskDefinitionInput {
                        path: format!("{sequence_path}/C01/T02"),
                        title: "Prerequisite".into(),
                        depends_on: Vec::new(),
                    },
                ],
            }
            .normalize()
            .expect("cycle command"),
        )
        .await
        .expect("cycle");

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
    assert_eq!(tasks[0].depends_on, ["P01/I01/S01/C01/T02"]);
    assert_eq!(queue.next.expect("next task").path, "P01/I01/S01/C01/T02");
}

#[tokio::test]
async fn dependency_schema_and_audit_reject_cross_cycle_edges() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-dependency-boundary";
    let (_, _, sequence_path) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_path, cursor).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    store
        .execute(
            &CreateCycleRequest {
                command_id: "cmd-second-cycle".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                path: format!("{sequence_path}/C02"),
                title: "Second cycle".into(),
                tasks: vec![TaskDefinitionInput {
                    path: format!("{sequence_path}/C02/T01"),
                    title: "Second-cycle task".into(),
                    depends_on: Vec::new(),
                }],
            }
            .normalize()
            .expect("second cycle command"),
        )
        .await
        .expect("second cycle");
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let source = queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0]
        .entity_id
        .clone();
    let dependency = queue.projects[0].initiatives[0].sequences[0].cycles[1].tasks[0]
        .entity_id
        .clone();
    let connection = store.database.connect().expect("connection");
    let rejected = connection
        .execute(
            "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
            vec![Value::Text(source.clone()), Value::Text(dependency.clone())],
        )
        .await;
    assert!(rejected.is_err(), "schema accepted a cross-cycle edge");

    connection
        .execute_batch("DROP TRIGGER coordination_task_dependencies_same_cycle;")
        .await
        .expect("drop trigger for corruption probe");
    connection
        .execute(
            "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
            vec![Value::Text(source), Value::Text(dependency)],
        )
        .await
        .expect("inject raw projection corruption");
    assert!(matches!(
        audit_dependency_projection(&connection).await,
        Err(StoreError::CorruptProjection(_))
    ));
}

#[tokio::test]
async fn dependency_schema_and_audit_reject_same_cycle_cycles() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-dependency-cycle";
    let (_, _, sequence_path) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_path, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
    let source = tasks[0].entity_id.clone();
    let dependency = tasks[1].entity_id.clone();
    let connection = store.database.connect().expect("connection");

    let rejected = connection
        .execute(
            "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
            vec![
                Value::Text(source.clone()),
                Value::Text(dependency.clone()),
            ],
        )
        .await;
    assert!(
        rejected.is_err(),
        "schema accepted a same-cycle dependency graph cycle"
    );

    connection
        .execute_batch("DROP TRIGGER coordination_task_dependencies_acyclic;")
        .await
        .expect("drop trigger for corruption probe");
    connection
        .execute(
            "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
            vec![Value::Text(source), Value::Text(dependency)],
        )
        .await
        .expect("inject cyclic dependency corruption");
    assert!(matches!(
        audit_dependency_projection(&connection).await,
        Err(StoreError::CorruptProjection(message))
            if message == "task dependency graph contains a cycle"
    ));
}

#[tokio::test]
async fn checkout_semantics_scope_under_archived_project_reports_ancestor() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-check-in-filter-archived-ancestor";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let archived = set_archived(
        &store,
        workspace,
        fixture.cursor,
        EntityKind::Project,
        &fixture.project_id,
        true,
        "cmd-archive-project-before-filtered-check-in",
    )
    .await
    .expect("archive project");

    let error = store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: "cmd-check-in-under-archived-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                scope: Some(fixture.initiative_id),
            }
            .normalize()
            .expect("check-in command"),
        )
        .await
        .expect_err("check in filtered beneath archived project");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Project,
            path,
        } if path == fixture.project_id
    ));
}

#[tokio::test]
async fn checkout_semantics_next_is_atomic_and_respects_dependencies() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-check-in";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let check_in = store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: "cmd-check-in".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                scope: None,
            }
            .normalize()
            .expect("check-in command"),
        )
        .await
        .expect("check in");

    let after = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    assert_eq!(check_in.event.subject, after.current[0].path);
    assert_eq!(after.current[0].status, TaskStatus::CheckedOut);
    assert_eq!(
        after.current[0].checked_out_by_workspace_id.as_deref(),
        Some(workspace)
    );
    assert!(after.ready.is_empty());
}

#[tokio::test]
async fn checkout_semantics_pending_cannot_block_without_checkout() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-pending-block";
    let task_id = create_task_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;

    let error = store
        .execute(
            &SetTaskStateRequest {
                command_id: "cmd-pending-block".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                task_path: task_id,
                transition: TaskTransition::Block,
                note: Some("Waiting for evidence".into()),
            }
            .normalize()
            .expect("block command"),
        )
        .await
        .expect_err("pending task block");

    assert!(matches!(
        error,
        StoreError::InvalidHierarchyTransition { path, .. }
            if path == "P01/I01/S01/C01/T01"
    ));
}

#[tokio::test]
async fn checkout_semantics_block_retains_cross_domain_checkout() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-cross-domain";
    let task_id = create_task_fixture(&store, workspace).await;
    let check_in = checkout_task(
        &store,
        workspace,
        "/source-workspace",
        "cmd-source-check-in",
    )
    .await;

    let blocked = store
        .execute(
            &SetTaskStateRequest {
                command_id: "cmd-target-block".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: Some("/target-workspace".into()),
                expected_workspace_sequence: check_in.workspace_sequence,
                task_path: task_id,
                transition: TaskTransition::Block,
                note: Some("Waiting for root evidence".into()),
            }
            .normalize()
            .expect("block command"),
        )
        .await
        .expect("block checked-in task");

    assert_eq!(blocked.event.actor_workspace_id, "/target-workspace");
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("blocked queue");
    assert_eq!(queue.current[0].status, TaskStatus::Blocked);
    assert_eq!(
        queue.current[0].checked_out_by_workspace_id.as_deref(),
        Some("/source-workspace")
    );
}

#[tokio::test]
async fn checkout_semantics_checkin_clears_blocked_occupancy() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-check-out";
    let task_id = create_task_fixture(&store, workspace).await;
    let check_in = checkout_task(
        &store,
        workspace,
        "/source-workspace",
        "cmd-source-check-in",
    )
    .await;
    let blocked = store
        .execute(
            &SetTaskStateRequest {
                command_id: "cmd-block-before-check-out".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: check_in.workspace_sequence,
                task_path: task_id.clone(),
                transition: TaskTransition::Block,
                note: Some("Waiting for evidence".into()),
            }
            .normalize()
            .expect("block command"),
        )
        .await
        .expect("block task");

    let checked_out = store
        .execute(&checkin_task_command(
            workspace,
            &task_id,
            "/target-workspace",
            "cmd-check-out",
            blocked.workspace_sequence,
        ))
        .await
        .expect("check out task");
    assert!(matches!(
        checked_out.event.payload,
        EventPayload::TaskCheckedIn {
            previous: TaskStatus::Blocked,
            ref checked_out_by_workspace_id,
            ..
        } if checked_out_by_workspace_id == "/source-workspace"
    ));

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("ready queue");
    assert!(queue.current.is_empty());
    assert_eq!(queue.ready[0].status, TaskStatus::Pending);
    assert_eq!(queue.ready[0].checked_out_by_workspace_id, None);
    assert_eq!(queue.ready[0].blocked_reason, None);
}
