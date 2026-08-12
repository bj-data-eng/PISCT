use std::collections::BTreeMap;

use super::{bulk_create, bulk_update, issue_store};
use crate::coordination::{
    issue_status::IssueReadError,
    issues::NormalizedFinalIssueRead,
    lifecycle::LifecycleError,
    role::{
        IssuePriorityInput,
        issue_contract::{
            IssueCreateRequest, IssueLabelInput, IssueReadRequest as FinalIssueReadRequest,
            IssueReadResult as FinalIssueReadResult, IssueReferenceInput,
        },
    },
    store::CoordinationStore,
    transaction_boundary::StoreSql as _,
};
use serde_json::json;

async fn read_complete(
    store: &CoordinationStore,
    repository: &str,
    request: FinalIssueReadRequest,
) -> Result<FinalIssueReadResult, IssueReadError> {
    let runtime = store
        .workspace_for_repository(repository)
        .await?
        .expect("issue read workspace");
    store
        .read_complete_issue(&runtime, NormalizedFinalIssueRead::try_from(request)?)
        .await
}

#[tokio::test]
async fn issue_read_returns_complete_current_and_activity() {
    let repository = "/workspace/issue-complete-reader";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![
                crate::coordination::role::issue_contract::IssueCreateRowInput {
                    path: "P01".into(),
                    title: "Complete issue".into(),
                    body: "Complete body".into(),
                    priority: IssuePriorityInput::High,
                    labels: vec![
                        IssueLabelInput::parse("Reader").unwrap(),
                        IssueLabelInput::parse("complete").unwrap(),
                    ],
                    attributes: BTreeMap::from([
                        ("owner".into(), json!("coordination")),
                        ("rank".into(), json!(7)),
                    ]),
                    references: vec![IssueReferenceInput::Url {
                        value: "https://example.test/evidence".into(),
                    }],
                },
            ],
        },
    )
    .await
    .expect("seed complete issue");
    let issue_id = created.items[0].summary.issue_id.clone();
    let large_comment = "c".repeat(16_384);
    let mut cursor = 1_u64;
    let mut revision = 1_u64;
    for batch in 0..4 {
        let actions = (0..16)
            .map(|index| {
                json!({
                    "action": "comment",
                    "body": format!("{batch:02}{index:02}{}", &large_comment[4..])
                })
            })
            .collect::<Vec<_>>();
        let result = bulk_update::update(
            &store,
            repository,
            bulk_update::update_request(json!({
                "expected_issue_cursor": cursor,
                "rows": [{
                    "issue_id": issue_id,
                    "expected_revision": revision,
                    "actions": actions
                }]
            })),
        )
        .await
        .expect("seed immutable activity");
        cursor = result.issue_cursor;
        revision = result.items[0].revision;
    }
    assert_eq!((cursor, revision), (5, 65));
    let before = store.issue_projection_bytes().await.unwrap();

    let first = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: issue_id.clone(),
            activity_after: None,
            limit: 128,
            issue_cursor: None,
        },
    )
    .await
    .expect("first complete issue page");
    assert_eq!(first.issue.issue_id, issue_id);
    assert_eq!(first.issue.path, "P01");
    assert_eq!(first.issue.title, "Complete issue");
    assert_eq!(first.issue.body, "Complete body");
    assert_eq!(
        first
            .issue
            .labels
            .iter()
            .map(|label| label.as_str())
            .collect::<Vec<_>>(),
        ["complete", "reader"]
    );
    assert_eq!(first.issue.attributes["owner"], json!("coordination"));
    assert_eq!(first.issue.attributes["rank"], json!(7));
    assert_eq!(
        first.issue.references,
        vec![IssueReferenceInput::Url {
            value: "https://example.test/evidence".into()
        }]
    );
    assert_eq!(
        (
            first.mutation_guard.expected_issue_cursor,
            first.mutation_guard.expected_revision
        ),
        (5, 65)
    );
    assert!(!first.activity.is_empty());
    assert!(
        first.activity.len() < 65,
        "the response byte ceiling must page"
    );
    assert_eq!(first.activity[0].revision, 1);
    assert!(serde_json::to_vec(&first).unwrap().len() <= 1_048_576);
    let next = first.next.clone().expect("byte-bounded continuation");
    assert_eq!(next.issue_id, issue_id);
    assert_eq!(next.activity_after, first.activity.last().unwrap().revision);
    assert_eq!((next.limit, next.issue_cursor), (128, 5));

    let second = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: next.issue_id,
            activity_after: Some(next.activity_after),
            limit: next.limit,
            issue_cursor: Some(next.issue_cursor),
        },
    )
    .await
    .expect("continued complete issue page");
    let revisions = first
        .activity
        .iter()
        .chain(&second.activity)
        .map(|activity| activity.revision)
        .collect::<Vec<_>>();
    assert_eq!(revisions, (1..=65).collect::<Vec<_>>());
    assert!(second.next.is_none());
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);
}

#[tokio::test]
async fn issue_read_cursor_stales_without_partial_rows() {
    let repository = "/workspace/issue-reader-stale";
    let store = issue_store(repository).await;
    let created = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![bulk_update::create_row(0)],
        },
    )
    .await
    .expect("seed issue");
    let issue_id = created.items[0].summary.issue_id.clone();
    bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 1,
            "rows": [{
                "issue_id": issue_id,
                "expected_revision": 1,
                "actions": [{"action": "comment", "body": "continuation seed"}]
            }]
        })),
    )
    .await
    .expect("seed continuation");
    let first = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: issue_id.clone(),
            activity_after: None,
            limit: 1,
            issue_cursor: None,
        },
    )
    .await
    .expect("first issue page");
    let next = first.next.expect("one-row continuation");
    bulk_update::update(
        &store,
        repository,
        bulk_update::update_request(json!({
            "expected_issue_cursor": 2,
            "rows": [{
                "issue_id": issue_id,
                "expected_revision": 2,
                "actions": [{"action": "comment", "body": "intervening mutation"}]
            }]
        })),
    )
    .await
    .expect("intervening issue mutation");
    let before = store.issue_projection_bytes().await.unwrap();

    let error = read_complete(
        &store,
        repository,
        FinalIssueReadRequest {
            issue_id: next.issue_id,
            activity_after: Some(next.activity_after),
            limit: next.limit,
            issue_cursor: Some(next.issue_cursor),
        },
    )
    .await
    .expect_err("stale activity continuation");
    let IssueReadError::Stale { recovery } = error else {
        panic!("expected stale issue read, observed {error}");
    };
    assert_eq!(recovery.issue_id, issue_id);
    assert_eq!(recovery.activity_after, None);
    assert_eq!(recovery.limit, 1);
    assert_eq!(recovery.issue_cursor, None);
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);

    let foreign_repository = "/workspace/issue-reader-stale-foreign";
    let foreign_store = issue_store(foreign_repository).await;
    assert!(matches!(
        read_complete(
            &foreign_store,
            foreign_repository,
            FinalIssueReadRequest {
                issue_id: issue_id.clone(),
                activity_after: None,
                limit: 1,
                issue_cursor: None,
            }
        )
        .await,
        Err(IssueReadError::NotFound)
    ));

    store
        .database
        .connect()
        .unwrap()
        .sql_execute_batch(format!(
            "DROP TRIGGER coordination_issue_activity_no_update;
             UPDATE coordination_issue_activity SET payload_json = '{{}}'
             WHERE issue_id = '{}' AND revision = 2",
            issue_id
        ))
        .await
        .unwrap();
    assert!(matches!(
        read_complete(
            &store,
            repository,
            FinalIssueReadRequest {
                issue_id,
                activity_after: None,
                limit: 128,
                issue_cursor: None,
            }
        )
        .await,
        Err(IssueReadError::Lifecycle(LifecycleError::Corrupt(_)))
    ));
}
