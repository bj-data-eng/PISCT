use turso::Value;

use uuid::Uuid;

use crate::model::WorkspaceCursor;

use super::super::{StoreError, TelemetryStore};

use super::support::{create_cycle, create_fixture};

#[tokio::test]
async fn workspace_cursor_incarnation_is_first_event_stable_and_distinct() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let first_workspace = "/workspace-incarnation-first";
    let second_workspace = "/workspace-incarnation-second";
    let (_, _, first_sequence) = create_fixture(&store, first_workspace).await;
    create_fixture(&store, second_workspace).await;

    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .query(
            "SELECT event_id FROM coordination_events WHERE workspace_id = ? ORDER BY sequence LIMIT 1",
            vec![Value::Text(first_workspace.into())],
        )
        .await
        .expect("first event query");
    let expected_first_event_id = rows
        .next()
        .await
        .expect("first event row")
        .expect("first event")
        .get::<String>(0)
        .expect("event ID");
    drop(rows);
    drop(connection);

    let before_write = store
        .workspace_cursor(first_workspace)
        .await
        .expect("first cursor");
    let second = store
        .workspace_cursor(second_workspace)
        .await
        .expect("second cursor");
    create_cycle(
        &store,
        first_workspace,
        &first_sequence,
        before_write.as_of_sequence,
    )
    .await;
    let after_write = store
        .workspace_cursor(first_workspace)
        .await
        .expect("updated cursor");

    let incarnation = |cursor: WorkspaceCursor| {
        serde_json::to_value(cursor)
            .expect("cursor JSON")
            .get("workspace_incarnation")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .expect("workspace incarnation")
    };
    let before_incarnation = incarnation(before_write);
    assert_eq!(before_incarnation, expected_first_event_id);
    assert_eq!(
        Uuid::parse_str(&before_incarnation)
            .expect("UUID incarnation")
            .to_string(),
        before_incarnation
    );
    assert_eq!(incarnation(after_write), before_incarnation);
    assert_ne!(incarnation(second), before_incarnation);
}

#[tokio::test]
async fn workspace_reads_are_compact_and_reject_unknown_ids() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_fixture(&store, "/workspace-discovery").await;

    let summaries = store.workspace_summaries(10).await.expect("summaries");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].workspace_id, "/workspace-discovery");
    assert_eq!(summaries[0].project_count, 1);
    assert_eq!(summaries[0].project_paths, ["P01"]);

    let cursor = store
        .workspace_cursor("/workspace-discovery")
        .await
        .expect("cursor");
    assert_eq!(cursor.workspace_id, "/workspace-discovery");
    assert!(cursor.as_of_sequence > 0);
    assert!(matches!(
        store.workspace_cursor("/missing").await,
        Err(StoreError::UnknownWorkspace(workspace)) if workspace == "/missing"
    ));
}
