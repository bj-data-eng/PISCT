use std::collections::BTreeMap;

use serde_json::json;
use turso::Value;

use super::{bulk_create, bulk_update, hierarchy_issue_store, issue_store};
use crate::coordination::{
    role::{
        IssuePriorityInput, IssueStateInput,
        issue_contract::{IssueCreateRequest, IssueCreateRowInput},
    },
    transaction_boundary::StoreSql as _,
};

fn create_row(path: &str, title: impl Into<String>) -> IssueCreateRowInput {
    IssueCreateRowInput {
        path: path.into(),
        title: title.into(),
        body: "Persist every atomic effect".into(),
        priority: IssuePriorityInput::High,
        labels: Vec::new(),
        attributes: BTreeMap::new(),
        references: Vec::new(),
    }
}

#[tokio::test]
async fn final_issue_mutations_commit_batch_events_activity_receipts_and_cursor_atomically() {
    let repository = "/workspace/issue-atomic";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![create_row("P01", "Durable issue")],
        },
    )
    .await
    .expect("final issue create");
    let issue_id = created.items[0].summary.issue_id.clone();
    let updated = bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 1,
            "rows": [{
                "issue_id": issue_id,
                "expected_revision": 1,
                "actions": [
                    {
                        "action": "edit",
                        "title": "Durable issue, edited",
                        "body": "Persist the replacement atomically",
                        "priority": "critical"
                    },
                    {"action": "comment", "body": "The durable comment"},
                    {"action": "transition", "state": "resolved", "reason": "State evidence changed"}
                ]
            }]
        })),
    )
    .await
    .expect("final issue update");
    assert_eq!((updated.issue_cursor, updated.items[0].revision), (2, 4));
    assert_eq!(updated.items[0].comment_count, 1);
    assert_eq!(updated.items[0].state, IssueStateInput::Resolved);
    assert_eq!(updated.items[0].priority, IssuePriorityInput::Critical);

    let connection = store.database.connect().expect("issue readback");
    let mut rows = connection
        .sql_query(
            "SELECT issue.revision, issue.comment_count, issue.state, metadata.issue_cursor,
                    (SELECT COUNT(*) FROM coordination_issue_events event
                     WHERE event.issue_id = issue.issue_id),
                    (SELECT COUNT(*) FROM coordination_issue_receipts receipt
                     WHERE receipt.workspace_id = issue.workspace_id),
                    (SELECT COUNT(*) FROM coordination_role_events event
                     WHERE event.command_kind IN ('issue_created', 'issue_updated'))
             FROM coordination_issue_current issue
             JOIN coordination_issue_metadata metadata USING (workspace_id)
             WHERE issue.issue_id = ?",
            vec![Value::Text(issue_id)],
        )
        .await
        .expect("atomic issue query");
    let row = rows.next().await.expect("atomic row").expect("issue row");
    assert_eq!(
        (
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<i64>(3).unwrap(),
            row.get::<i64>(4).unwrap(),
            row.get::<i64>(5).unwrap(),
            row.get::<i64>(6).unwrap(),
        ),
        (4, 1, "resolved".into(), 2, 4, 2, 2)
    );
}

#[tokio::test]
async fn final_issue_exact_retry_is_byte_equal_and_changed_stale_intent_has_no_effect() {
    let repository = "/workspace/issue-retry";
    let store = issue_store(repository).await;
    let request = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![create_row("P01", "Durable issue")],
    };
    let first = bulk_create::create(&store, repository, request.clone())
        .await
        .expect("initial create");
    let retry = bulk_create::create(&store, repository, request)
        .await
        .expect("exact retry");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&first).unwrap()
    );

    let before = store.issue_projection_bytes().await.unwrap();
    let changed = IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![create_row("P01", "Changed stale intent")],
    };
    assert!(
        bulk_create::create(&store, repository, changed)
            .await
            .is_err()
    );
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);
}

#[tokio::test]
async fn final_issue_create_accepts_every_entity_state_without_lifecycle_effect() {
    let repository = "/workspace/issue-entity-states";
    let store = hierarchy_issue_store(repository).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    let paths = [
        "P01",
        "P01/I01",
        "P01/I01/S01",
        "P01/I01/S01/C01",
        "P01/I01/S01/C01/T01",
    ];
    store
        .start_project_lifecycle(
            runtime.workspace_id(),
            &crate::coordination::path::HierarchyPath::parse("P01").unwrap(),
        )
        .await
        .unwrap();
    let lifecycle_before = lifecycle_projection_counts(&store).await;
    let first = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: paths
                .iter()
                .enumerate()
                .map(|(index, path)| create_row(path, format!("Entity issue {index}")))
                .collect(),
        },
    )
    .await
    .expect("issues attached across hierarchy");
    assert_eq!(first.items.len(), paths.len());
    assert_eq!(lifecycle_projection_counts(&store).await, lifecycle_before);

    let connection = store.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_lifecycle_decisions SET to_stage = 'complete'
             WHERE workspace_id = ?",
            vec![Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_entity_projection SET archived = 1 WHERE workspace_id = ?",
            vec![Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    let archived = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 1,
            rows: paths
                .iter()
                .enumerate()
                .map(|(index, path)| create_row(path, format!("Archived issue {index}")))
                .collect(),
        },
    )
    .await
    .expect("issues attached to completed archived entities");
    assert_eq!(archived.issue_cursor, 2);
    assert_eq!(lifecycle_projection_counts(&store).await, lifecycle_before);
}

#[tokio::test]
async fn planning_review_invalidation_does_not_modify_final_issue_state_or_cursor() {
    let repository = "/workspace/issue-planning-independent";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![create_row("P01", "Planning-independent issue")],
        },
    )
    .await
    .expect("seed final issue");
    let before = store.issue_projection_bytes().await.unwrap();
    let workspace = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    store
        .start_project_lifecycle(
            workspace.workspace_id(),
            &crate::coordination::path::HierarchyPath::parse("P01").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);
    store.rebuild_projections().await.unwrap();
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);
    assert_eq!(
        (
            created.items[0].summary.revision,
            created.issue_cursor,
            created.items[0].summary.state
        ),
        (1, 1, IssueStateInput::Open)
    );
}

async fn lifecycle_projection_counts(
    store: &crate::coordination::store::CoordinationStore,
) -> (i64, i64, i64, i64) {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT (SELECT COUNT(*) FROM coordination_lifecycle_decisions),
                    (SELECT COUNT(*) FROM coordination_action_projection),
                    (SELECT COUNT(*) FROM coordination_assignments),
                    (SELECT COUNT(*) FROM coordination_findings)",
            (),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    (
        row.get::<i64>(0).unwrap(),
        row.get::<i64>(1).unwrap(),
        row.get::<i64>(2).unwrap(),
        row.get::<i64>(3).unwrap(),
    )
}
