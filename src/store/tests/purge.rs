use turso::Value;

use uuid::Uuid;

use crate::model::{
    CreateProjectRequest, EventRecord, NormalizedPurgeWorkspaceRequest, PublishCandidateRequest,
    PurgeWorkspaceRequest, RecordGitCommitRequest, RecordResult, SetTaskStateRequest,
    TaskTransition, TimelineRequest, WorkQueue, WorkspaceCursor, WorkspacePurgeResult,
};

use super::super::{StoreError, TelemetryStore, scalar_i64, scalar_text, workspace_parameter};

use super::support::{
    checkout_task, create_active_coordination_handoff, create_cycle, create_fixture, digest,
};

fn normalized_purge(cursor: &WorkspaceCursor) -> NormalizedPurgeWorkspaceRequest {
    PurgeWorkspaceRequest {
        workspace_id: cursor.workspace_id.clone(),
        workspace_incarnation: cursor.workspace_incarnation.clone(),
        expected_workspace_sequence: cursor.as_of_sequence,
        confirmation: format!(
            "purge:{}#{}@{}",
            cursor.workspace_id, cursor.workspace_incarnation, cursor.as_of_sequence
        ),
    }
    .normalize()
    .expect("purge request")
}

async fn partition_counts(store: &TelemetryStore, workspace: &str) -> [i64; 14] {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_events WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_task_dependency_closure WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
                (SELECT COUNT(*) FROM coordination_task_dependencies WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
                (SELECT COUNT(*) FROM coordination_run_participants WHERE run_id IN (SELECT run_id FROM coordination_runs WHERE workspace_id = ?)),
                (SELECT COUNT(*) FROM coordination_candidates WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_handoffs WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_runs WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_git_commits WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_tasks WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_cycles WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_sequences WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_spec_revisions WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_initiatives WHERE workspace_id = ?),
                (SELECT COUNT(*) FROM coordination_projects WHERE workspace_id = ?)",
            (0..14)
                .map(|_| Value::Text(workspace.into()))
                .collect::<Vec<_>>(),
        )
        .await
        .expect("partition count query");
    let row = rows
        .next()
        .await
        .expect("partition count row")
        .expect("partition counts");
    std::array::from_fn(|index| row.get::<i64>(index).expect("partition count"))
}

async fn projection_marker(store: &TelemetryStore) -> i64 {
    let connection = store.database.connect().expect("connection");
    scalar_i64(
        &connection,
        "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
        Vec::new(),
    )
    .await
    .expect("projection marker")
}

async fn retained_state(
    store: &TelemetryStore,
    workspace: &str,
) -> (WorkQueue, WorkspaceCursor, Vec<EventRecord>) {
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("retained queue");
    let cursor = store
        .workspace_cursor(workspace)
        .await
        .expect("retained cursor");
    let events = store
        .timeline(
            &TimelineRequest {
                workspace_id: workspace.into(),
                subject_path: None,
                limit: Some(100),
                format: None,
            }
            .normalize()
            .expect("timeline request"),
        )
        .await
        .expect("retained timeline");
    (queue, cursor, events)
}

async fn create_purge_hierarchy(store: &TelemetryStore, workspace: &str) -> i64 {
    let (_, _, sequence_id) = create_fixture(store, workspace).await;
    let cursor = store
        .workspace_cursor(workspace)
        .await
        .expect("hierarchy cursor")
        .as_of_sequence;
    let producer = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-purge-project-b".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                path: "P02".into(),
                title: "Producer".into(),
                repository: "/purge-producer".into(),
            }
            .normalize()
            .expect("producer command"),
        )
        .await
        .expect("producer project");
    create_cycle(store, workspace, &sequence_id, producer.workspace_sequence).await;
    store
        .workspace_cursor(workspace)
        .await
        .expect("cycle cursor")
        .as_of_sequence
}

async fn complete_and_attribute_purge_task(
    store: &TelemetryStore,
    workspace: &str,
    cursor: i64,
) -> i64 {
    let recorded = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-purge-git".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                target_path: "P01/I01/S01/C01/T01".into(),
                repository: workspace.into(),
                commit_sha: "a".repeat(40),
            }
            .normalize()
            .expect("Git attribution command"),
        )
        .await
        .expect("Git attribution");
    let checked_out = checkout_task(store, workspace, "/purge-worker", "cmd-purge-check-in").await;
    assert!(checked_out.workspace_sequence > recorded.workspace_sequence);
    store
        .execute(
            &SetTaskStateRequest {
                command_id: "cmd-purge-complete".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: Some("/purge-worker".into()),
                expected_workspace_sequence: checked_out.workspace_sequence,
                task_path: "P01/I01/S01/C01/T01".into(),
                transition: TaskTransition::Complete,
                note: None,
            }
            .normalize()
            .expect("complete command"),
        )
        .await
        .expect("completed task")
        .workspace_sequence
}

async fn create_purge_coordination(store: &TelemetryStore, workspace: &str, cursor: i64) -> i64 {
    let (handoff_cursor, handoff_id) =
        create_active_coordination_handoff(store, workspace, cursor, "P01", "P02").await;
    store
        .execute(
            &PublishCandidateRequest {
                command_id: "cmd-purge-candidate".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: handoff_cursor,
                handoff_id,
                repository: "/purge-producer".into(),
                commit_sha: "b".repeat(40),
                report_uri: "plans/reviews/purge.md".into(),
                report_digest: digest("b"),
            }
            .normalize()
            .expect("candidate command"),
        )
        .await
        .expect("candidate")
        .workspace_sequence
}

async fn create_complete_purge_partition(
    store: &TelemetryStore,
    workspace: &str,
) -> WorkspaceCursor {
    let cursor = create_purge_hierarchy(store, workspace).await;
    let cursor = complete_and_attribute_purge_task(store, workspace, cursor).await;
    create_purge_coordination(store, workspace, cursor).await;
    store
        .workspace_cursor(workspace)
        .await
        .expect("purge cursor")
}

async fn create_single_project(
    store: &TelemetryStore,
    workspace: &str,
    command_id: &str,
    actor_workspace_id: Option<&str>,
) -> RecordResult {
    store
        .execute(
            &CreateProjectRequest {
                command_id: command_id.into(),
                workspace_id: workspace.into(),
                actor_workspace_id: actor_workspace_id.map(str::to_owned),
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Retained project".into(),
                repository: workspace.into(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project")
}

#[tokio::test]
async fn workspace_purge_removes_complete_partition_and_preserves_another_workspace() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let target = "/workspace-purge-target";
    let retained = "/workspace-purge-retained";
    create_single_project(&store, retained, "cmd-retained-project", Some(target)).await;
    let retained_before = retained_state(&store, retained).await;
    let cursor = create_complete_purge_partition(&store, target).await;
    let before = partition_counts(&store, target).await;
    assert_eq!(before, [13, 1, 1, 2, 1, 1, 1, 1, 2, 1, 1, 1, 1, 2]);

    let result = store
        .purge_workspace(&normalized_purge(&cursor))
        .await
        .expect("purge");

    assert_eq!(
        result,
        WorkspacePurgeResult {
            workspace_id: target.into(),
            workspace_incarnation: cursor.workspace_incarnation,
            purged_through_sequence: cursor.as_of_sequence,
            deleted_events: 13,
            deleted_projection_rows: 16,
        }
    );
    assert_eq!(partition_counts(&store, target).await, [0; 14]);
    assert!(matches!(
        store.workspace_cursor(target).await,
        Err(StoreError::UnknownWorkspace(workspace)) if workspace == target
    ));
    assert_eq!(retained_state(&store, retained).await, retained_before);
    assert_eq!(
        projection_marker(&store).await,
        retained_before.1.as_of_sequence
    );
    assert_eq!(retained_before.2[0].actor_workspace_id, target);
}

#[tokio::test]
async fn workspace_purge_rejects_stale_cursor_without_writes() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/workspace-purge-stale";
    let cursor = create_complete_purge_partition(&store, workspace).await;
    let request = normalized_purge(&cursor);
    store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-purge-later".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor.as_of_sequence,
                path: "P03".into(),
                title: "Later project".into(),
                repository: "/purge-later".into(),
            }
            .normalize()
            .expect("later command"),
        )
        .await
        .expect("later event");
    let before = partition_counts(&store, workspace).await;
    let marker = projection_marker(&store).await;

    let error = store
        .purge_workspace(&request)
        .await
        .expect_err("stale purge must fail");

    assert!(matches!(
        error,
        StoreError::StaleWorkspace { expected, actual, .. }
            if expected == cursor.as_of_sequence && actual > expected
    ));
    assert_eq!(partition_counts(&store, workspace).await, before);
    assert_eq!(projection_marker(&store).await, marker);
}

#[tokio::test]
async fn workspace_purge_rejects_unknown_workspace_without_writes() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let retained = "/workspace-purge-known";
    create_single_project(&store, retained, "cmd-purge-known", None).await;
    let before = retained_state(&store, retained).await;
    let marker = projection_marker(&store).await;
    let incarnation = Uuid::now_v7().to_string();
    let cursor = WorkspaceCursor {
        workspace_id: "/workspace-purge-typo".into(),
        workspace_incarnation: incarnation,
        as_of_sequence: 1,
    };

    let error = store
        .purge_workspace(&normalized_purge(&cursor))
        .await
        .expect_err("unknown purge must fail");

    assert!(matches!(
        error,
        StoreError::UnknownWorkspace(workspace)
            if workspace == "/workspace-purge-typo"
    ));
    assert_eq!(retained_state(&store, retained).await, before);
    assert_eq!(projection_marker(&store).await, marker);
}

#[tokio::test]
async fn workspace_purge_rolls_back_when_retained_projection_audit_fails() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let retained = "/workspace-purge-corrupt-retained";
    let target = "/workspace-purge-rollback-target";
    create_complete_purge_partition(&store, retained).await;
    let cursor = create_complete_purge_partition(&store, target).await;
    let connection = store.database.connect().expect("connection");
    let retained_task = scalar_text(
        &connection,
        "SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND code = 'T02'",
        workspace_parameter(retained),
    )
    .await
    .expect("retained task");
    let target_task = scalar_text(
        &connection,
        "SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND code = 'T01'",
        workspace_parameter(target),
    )
    .await
    .expect("target task");
    connection
        .execute_batch("DROP TRIGGER coordination_task_dependencies_same_cycle;")
        .await
        .expect("drop validation trigger");
    connection
        .execute(
            "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
            vec![Value::Text(retained_task), Value::Text(target_task)],
        )
        .await
        .expect("retained corruption");
    drop(connection);
    let before = partition_counts(&store, target).await;
    let marker = projection_marker(&store).await;

    let error = store
        .purge_workspace(&normalized_purge(&cursor))
        .await
        .expect_err("audit failure must roll back");

    assert!(matches!(error, StoreError::CorruptProjection(_)));
    assert_eq!(partition_counts(&store, target).await, before);
    assert_eq!(projection_marker(&store).await, marker);
    assert!(store.workspace_cursor(target).await.is_ok());
}

#[tokio::test]
async fn workspace_purge_keeps_projection_rebuild_consistent_after_reopen() {
    let root = std::env::temp_dir().join(format!("surgeist-purge-{}", Uuid::now_v7()));
    let database_path = root.join("telemetry.db");
    let retained = "/workspace-purge-reopen-retained";
    let target = "/workspace-purge-reopen-target";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    create_single_project(&store, retained, "cmd-purge-reopen-retained", None).await;
    let retained_before = retained_state(&store, retained).await;
    let cursor = create_complete_purge_partition(&store, target).await;
    store
        .purge_workspace(&normalized_purge(&cursor))
        .await
        .expect("purge");
    let marker_before = projection_marker(&store).await;
    drop(store);

    let reopened = TelemetryStore::open(&database_path)
        .await
        .expect("reopened store");
    assert_eq!(retained_state(&reopened, retained).await, retained_before);
    assert_eq!(projection_marker(&reopened).await, marker_before);
    assert!(matches!(
        reopened.workspace_cursor(target).await,
        Err(StoreError::UnknownWorkspace(workspace)) if workspace == target
    ));
    drop(reopened);
    std::fs::remove_dir_all(root).expect("remove purge fixture");
}

#[tokio::test]
async fn workspace_id_can_be_recreated_after_purge_without_old_history() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/workspace-purge-recreated";
    create_single_project(
        &store,
        "/workspace-purge-sequence-anchor",
        "cmd-anchor",
        None,
    )
    .await;
    let old_cursor = store
        .workspace_cursor(workspace)
        .await
        .expect_err("workspace starts absent");
    assert!(matches!(old_cursor, StoreError::UnknownWorkspace(_)));
    create_single_project(&store, workspace, "cmd-old-project", None).await;
    let old_cursor = store.workspace_cursor(workspace).await.expect("old cursor");
    store
        .purge_workspace(&normalized_purge(&old_cursor))
        .await
        .expect("purge");

    let recreated = create_single_project(&store, workspace, "cmd-new-project", None).await;
    let events = retained_state(&store, workspace).await.2;

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_id, recreated.event.event_id);
    assert_eq!(events[0].command_id, "cmd-new-project");
    assert_ne!(events[0].event_id, old_cursor.workspace_incarnation);
}

#[tokio::test]
async fn old_workspace_purge_request_rejects_recreated_incarnation_with_reused_cursor() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_single_project(
        &store,
        "/workspace-purge-reuse-anchor",
        "cmd-reuse-anchor",
        None,
    )
    .await;
    let workspace = "/workspace-purge-reused-cursor";
    create_single_project(&store, workspace, "cmd-reuse-old", None).await;
    let old_cursor = store.workspace_cursor(workspace).await.expect("old cursor");
    let old_request = normalized_purge(&old_cursor);
    store
        .purge_workspace(&old_request)
        .await
        .expect("initial purge");
    create_single_project(&store, workspace, "cmd-reuse-new", None).await;
    let replacement = store
        .workspace_cursor(workspace)
        .await
        .expect("replacement cursor");
    assert_eq!(replacement.as_of_sequence, old_cursor.as_of_sequence);
    assert_ne!(
        replacement.workspace_incarnation,
        old_cursor.workspace_incarnation
    );
    let before = partition_counts(&store, workspace).await;
    let marker = projection_marker(&store).await;

    let error = store
        .purge_workspace(&old_request)
        .await
        .expect_err("old request must reject replacement");

    assert!(matches!(
        error,
        StoreError::WorkspaceIncarnationMismatch {
            expected,
            actual,
            ..
        } if expected == old_cursor.workspace_incarnation
            && actual == replacement.workspace_incarnation
    ));
    assert_eq!(partition_counts(&store, workspace).await, before);
    assert_eq!(projection_marker(&store).await, marker);
    assert_eq!(
        store
            .workspace_cursor(workspace)
            .await
            .expect("replacement remains"),
        replacement
    );
}
