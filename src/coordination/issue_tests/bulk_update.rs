use std::collections::BTreeMap;

use serde_json::{Value, json};
use turso::Value as SqlValue;

use super::issue_store;
use crate::coordination::{
    issue_mutation::IssueReferenceAuthority,
    issue_tests::bulk_create,
    issues::NormalizedIssueUpdate,
    lifecycle::LifecycleError,
    role::{
        IssuePriorityInput,
        issue_contract::{
            IssueCreateRequest, IssueCreateRowInput, IssueUpdateRequest, IssueUpdateResult,
        },
    },
    transaction_boundary::StoreSql as _,
};

pub(in crate::coordination) fn create_row(index: usize) -> IssueCreateRowInput {
    IssueCreateRowInput {
        path: "P01".into(),
        title: format!("Update issue {index}"),
        body: format!("Original body {index}"),
        priority: IssuePriorityInput::Normal,
        labels: Vec::new(),
        attributes: BTreeMap::from([("index".into(), json!(index))]),
        references: Vec::new(),
    }
}

pub(super) fn update_request(value: Value) -> IssueUpdateRequest {
    serde_json::from_value(value).expect("closed update request")
}

pub(super) async fn update(
    store: &crate::coordination::store::CoordinationStore,
    repository: &str,
    request: IssueUpdateRequest,
) -> Result<IssueUpdateResult, LifecycleError> {
    let runtime = store
        .workspace_for_repository(repository)
        .await?
        .expect("issue workspace");
    let reference_authority = IssueReferenceAuthority::for_test(repository);
    store
        .update_issues(
            &runtime,
            &reference_authority,
            NormalizedIssueUpdate::try_from(request)?,
        )
        .await
}

#[tokio::test]
async fn issue_update_batch_rolls_back_first_failing_action() {
    let repository = "/workspace/issue-update-rollback";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![create_row(0), create_row(1)],
        },
    )
    .await
    .expect("seed issues");
    let first = &created.items[0].summary.issue_id;
    let second = &created.items[1].summary.issue_id;
    let before = store.issue_projection_bytes().await.expect("before update");

    let first_failure = update_request(json!({
        "expected_issue_cursor": 1,
        "rows": [
            {
                "issue_id": first,
                "expected_revision": 1,
                "actions": [
                    {"action": "edit", "title": "Provisionally changed"},
                    {"action": "comment", "body": "provisional comment"}
                ]
            },
            {
                "issue_id": second,
                "expected_revision": 1,
                "actions": [
                    {"action": "comment", "body": "also provisional"},
                    {"action": "transition", "state": "open", "reason": "self transition"}
                ]
            }
        ]
    }));
    assert!(update(&store, repository, first_failure).await.is_err());
    assert_eq!(
        store.issue_projection_bytes().await.expect("failed update"),
        before,
        "the first illegal action must roll back every provisional row and action"
    );

    let successful = update_request(json!({
        "expected_issue_cursor": 1,
        "rows": [
            {
                "issue_id": first,
                "expected_revision": 1,
                "actions": [
                    {
                        "action": "edit",
                        "title": "Updated title",
                        "priority": "critical",
                        "labels": ["Backend", "blocked"]
                    },
                    {"action": "comment", "body": "classification stays current"},
                    {"action": "transition", "state": "blocked", "reason": "dependency pending"}
                ]
            },
            {
                "issue_id": second,
                "expected_revision": 1,
                "actions": [
                    {"action": "comment", "body": "second issue comment"},
                    {"action": "transition", "state": "resolved", "reason": "verified"}
                ]
            }
        ]
    }));
    let result = update(&store, repository, successful)
        .await
        .expect("atomic multi-row update");
    assert_eq!(result.issue_cursor, 2);
    assert_eq!(result.items.len(), 2);
    assert_eq!(
        (result.items[0].revision, result.items[0].comment_count),
        (4, 1)
    );
    assert_eq!(
        (result.items[1].revision, result.items[1].comment_count),
        (3, 1)
    );
    assert_eq!(result.items[0].title, "Updated title");
    assert_eq!(result.items[0].priority, IssuePriorityInput::Critical);

    let connection = store.database.connect().expect("update readback");
    let mut rows = connection
        .sql_query(
            "SELECT title, body, priority, state, labels_json, attributes_json,
                    revision, comment_count, updated_sequence
             FROM coordination_issue_current WHERE issue_id = ?",
            vec![SqlValue::Text(first.clone())],
        )
        .await
        .expect("current update query");
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), "Updated title");
    assert_eq!(row.get::<String>(1).unwrap(), "Original body 0");
    assert_eq!(row.get::<String>(2).unwrap(), "critical");
    assert_eq!(row.get::<String>(3).unwrap(), "blocked");
    assert_eq!(row.get::<String>(4).unwrap(), r#"["backend","blocked"]"#);
    assert_eq!(row.get::<String>(5).unwrap(), r#"{"index":0}"#);
    assert_eq!(
        (row.get::<i64>(6).unwrap(), row.get::<i64>(7).unwrap()),
        (4, 1)
    );
    let update_sequence = row.get::<i64>(8).unwrap();

    let mut activity = connection
        .sql_query(
            "SELECT revision, action_kind, payload_json, role_event_sequence
             FROM coordination_issue_activity WHERE issue_id = ? ORDER BY revision",
            vec![SqlValue::Text(first.clone())],
        )
        .await
        .expect("immutable activity query");
    let mut observed = Vec::new();
    while let Some(row) = activity.next().await.unwrap() {
        observed.push((
            row.get::<i64>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<i64>(3).unwrap(),
        ));
    }
    assert_eq!(observed.len(), 4);
    assert_eq!(
        observed.iter().map(|row| row.0).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert_eq!(
        observed
            .iter()
            .skip(1)
            .map(|row| row.1.as_str())
            .collect::<Vec<_>>(),
        vec!["edit", "comment", "transition"]
    );
    assert!(observed[2].2.contains("classification stays current"));
    assert!(observed.iter().skip(1).all(|row| row.3 == update_sequence));

    drop(activity);
    drop(rows);
    drop(connection);
    let before_noop = store.issue_projection_bytes().await.unwrap();
    let noop = update_request(json!({
        "expected_issue_cursor": 2,
        "rows": [{
            "issue_id": first,
            "expected_revision": 4,
            "actions": [{"action": "edit", "title": "Updated title"}]
        }]
    }));
    assert!(update(&store, repository, noop).await.is_err());
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before_noop);
}

#[tokio::test]
async fn issue_update_accepts_closed_row_and_action_maxima() {
    let repository = "/workspace/issue-update-maxima";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: (0..128).map(create_row).collect(),
        },
    )
    .await
    .expect("seed maximum update rows");
    let rows = created
        .items
        .iter()
        .map(|item| {
            json!({
                "issue_id": item.summary.issue_id,
                "expected_revision": 1,
                "actions": (0..16)
                    .map(|action| json!({
                        "action": "comment",
                        "body": format!("bounded comment {action}")
                    }))
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();
    let result = update(
        &store,
        repository,
        update_request(json!({"expected_issue_cursor": 1, "rows": rows})),
    )
    .await
    .expect("maximum bounded update");
    assert_eq!(result.issue_cursor, 2);
    assert_eq!(result.items.len(), 128);
    assert!(
        result
            .items
            .iter()
            .all(|item| item.revision == 17 && item.comment_count == 16)
    );

    let connection = store.database.connect().unwrap();
    let mut counts = connection
        .sql_query(
            "SELECT COUNT(*), COUNT(DISTINCT issue_cursor),
                    COUNT(DISTINCT role_event_sequence),
                    COUNT(DISTINCT role_workspace_sequence)
             FROM coordination_issue_events WHERE action_kind = 'comment'",
            (),
        )
        .await
        .unwrap();
    let row = counts.next().await.unwrap().unwrap();
    assert_eq!(row.get::<i64>(0).unwrap(), 2_048);
    assert_eq!(
        (
            row.get::<i64>(1).unwrap(),
            row.get::<i64>(2).unwrap(),
            row.get::<i64>(3).unwrap()
        ),
        (1, 1, 1),
        "the full update batch must advance one workspace cursor and use one role event"
    );
}
