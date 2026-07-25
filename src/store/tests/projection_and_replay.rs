use turso::Value;

use uuid::Uuid;

use crate::model::{CreateInitiativeRequest, CreateProjectRequest, TaskStatus};

use super::super::{StoreError, TelemetryStore, scalar_text};

use super::support::{checkout_task, create_cycle, create_fixture};

#[tokio::test]
async fn schema_eight_upgrade_fresh_database_starts_at_eight() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let connection = store.database.connect().expect("connection");
    let version = scalar_text(
        &connection,
        "SELECT value FROM telemetry_meta WHERE key = 'schema_version'",
        Vec::new(),
    )
    .await
    .expect("schema version");

    assert_eq!(version, "8");
}

#[tokio::test]
async fn same_command_id_can_create_distinct_events_in_two_workspaces() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let command_id = "cmd-shared-idempotency-key";
    let first = store
        .execute(
            &CreateProjectRequest {
                command_id: command_id.into(),
                workspace_id: "/workspace-command-a".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Project A".into(),
                repository: "/repository-command-a".into(),
            }
            .normalize()
            .expect("first command"),
        )
        .await
        .expect("first workspace event");
    let second = store
        .execute(
            &CreateProjectRequest {
                command_id: command_id.into(),
                workspace_id: "/workspace-command-b".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Project B".into(),
                repository: "/repository-command-b".into(),
            }
            .normalize()
            .expect("second command"),
        )
        .await
        .expect("second workspace event");

    assert_ne!(first.event.event_id, second.event.event_id);
    assert_ne!(first.event.subject_id, second.event.subject_id);
    assert!(first.event.sequence < second.event.sequence);
    assert_eq!(first.workspace_sequence, first.event.sequence);
    assert_eq!(second.workspace_sequence, second.event.sequence);
    assert_eq!(
        store
            .work_queue_for_workspace("/workspace-command-a")
            .await
            .expect("first workspace queue")
            .as_of_sequence,
        first.event.sequence
    );
    assert_eq!(
        store
            .work_queue_for_workspace("/workspace-command-b")
            .await
            .expect("second workspace queue")
            .as_of_sequence,
        second.event.sequence
    );
}

#[tokio::test]
async fn identical_command_id_reuse_in_one_workspace_returns_immutable_original_response() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let command = CreateProjectRequest {
        command_id: "cmd-idempotent".into(),
        workspace_id: "/repo-idempotent".into(),
        actor_workspace_id: None,
        expected_workspace_sequence: 0,
        path: "P01".into(),
        title: "Project".into(),
        repository: "/repo-idempotent".into(),
    }
    .normalize()
    .expect("command");

    let first = store.execute(&command).await.expect("first execution");
    let later = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-later-project".into(),
                workspace_id: "/repo-idempotent".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.workspace_sequence,
                path: "P02".into(),
                title: "Later project".into(),
                repository: "/repo-idempotent-later".into(),
            }
            .normalize()
            .expect("later command"),
        )
        .await
        .expect("later event");
    let second = store.execute(&command).await.expect("replay");

    assert!(later.workspace_sequence > first.workspace_sequence);
    assert_eq!(first.event, second.event);
    assert_eq!(first, second);
}

#[tokio::test]
async fn differing_command_id_reuse_in_one_workspace_is_an_idempotency_conflict() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-idempotency-conflict";
    let first = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-conflict".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Original project".into(),
                repository: "/original-project".into(),
            }
            .normalize()
            .expect("original command"),
        )
        .await
        .expect("original event");
    let conflicting = CreateProjectRequest {
        command_id: "cmd-conflict".into(),
        workspace_id: workspace.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: first.workspace_sequence,
        path: "P02".into(),
        title: "Different project".into(),
        repository: "/different-project".into(),
    }
    .normalize()
    .expect("conflicting command");

    let error = store
        .execute(&conflicting)
        .await
        .expect_err("different reuse in one workspace must conflict");
    assert!(matches!(&error, StoreError::IdempotencyConflict { .. }));
    assert!(error.to_string().contains("this workspace"));
}

#[tokio::test]
async fn stale_same_workspace_writer_is_rejected() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-project-stale".into(),
                workspace_id: "/repo-stale".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Project".into(),
                repository: "/repo-stale".into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("project");
    let first = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-first".into(),
                workspace_id: "/repo-stale".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                path: "P01/I01".into(),
                title: "First".into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("first");
    store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-second".into(),
                workspace_id: "/repo-stale".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.workspace_sequence,
                path: "P01/I02".into(),
                title: "Second".into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect("second");
    let error = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-third".into(),
                workspace_id: "/repo-stale".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.workspace_sequence,
                path: "P01/I03".into(),
                title: "Third".into(),
            }
            .normalize()
            .expect("command"),
        )
        .await
        .expect_err("stale command");

    assert!(matches!(error, StoreError::StaleWorkspace { .. }));
}

#[tokio::test]
async fn checkout_semantics_projection_rebuild_replays_current_events() {
    let root = std::env::temp_dir().join(format!("surgeist-replay-{}", Uuid::now_v7()));
    let database_path = root.join("telemetry.db");
    let workspace = "/repo-replay";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let check_in = checkout_task(
        &store,
        workspace,
        "/source-workspace",
        "cmd-replay-check-in",
    )
    .await;
    let connection = store.database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("invalidate projection cursor");
    drop(connection);
    drop(store);

    let rebuilt = TelemetryStore::open(&database_path)
        .await
        .expect("rebuilt store");
    let queue = rebuilt
        .work_queue_for_workspace(workspace)
        .await
        .expect("rebuilt queue");
    assert_eq!(queue.projects[0].path, "P01");
    assert_eq!(queue.projects[0].initiatives[0].path, "P01/I01");
    assert_eq!(
        queue.projects[0].initiatives[0].sequences[0].path,
        "P01/I01/S01"
    );
    let task = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];
    assert_eq!(task.status, TaskStatus::CheckedOut);
    assert_eq!(
        task.checked_out_by_workspace_id.as_deref(),
        Some("/source-workspace")
    );
    assert_eq!(task.blocked_reason, None);
    assert_eq!(queue.as_of_sequence, check_in.workspace_sequence);
    drop(rebuilt);
    std::fs::remove_dir_all(root).expect("remove replay fixture");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn seventeen_concurrent_workspace_writes_are_retained() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let mut writers = Vec::new();
    for index in 0..17 {
        let store = store.clone();
        writers.push(tokio::spawn(async move {
            store
                .execute(
                    &CreateProjectRequest {
                        command_id: format!("cmd-{index}"),
                        workspace_id: format!("/repo-{index}"),
                        actor_workspace_id: None,
                        expected_workspace_sequence: 0,
                        path: "P01".into(),
                        title: "Project".into(),
                        repository: format!("/repo-{index}"),
                    }
                    .normalize()
                    .expect("command"),
                )
                .await
        }));
    }
    for writer in writers {
        writer.await.expect("writer task").expect("execute");
    }
    assert_eq!(store.recent_events(20).await.expect("events").len(), 17);
}
