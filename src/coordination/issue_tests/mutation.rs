use turso::Value;

use super::{comment, create, edit, hierarchy_issue_store, issue_store, mutate, transition};
use crate::coordination::transaction_boundary::StoreSql as _;
use crate::coordination::{
    role::{IssueMutationOperationView, IssuePriorityInput, IssueStateInput},
    transaction_boundary::{InterruptionPoint, MutationClassification, with_interruption},
};

#[tokio::test]
async fn issue_mutations_commit_event_current_history_receipt_and_cursor_atomically() {
    let repository = "/workspace/issue-atomic";
    let store = issue_store(repository).await;

    let created = mutate(&store, repository, create("P01", 0)).await;
    assert_eq!(created.operation, IssueMutationOperationView::Created);
    assert_eq!(created.revision, 1);
    assert_eq!(created.issue_cursor, 1);
    assert_eq!(created.state, IssueStateInput::Open);
    assert_eq!(created.priority, IssuePriorityInput::High);

    let edited = mutate(&store, repository, edit("P01", &created.issue_id, 1, 1)).await;
    let commented = mutate(&store, repository, comment("P01", &created.issue_id, 2, 2)).await;
    let transitioned = mutate(
        &store,
        repository,
        transition("P01", &created.issue_id, 3, 3, IssueStateInput::Resolved),
    )
    .await;
    assert_eq!((edited.revision, edited.issue_cursor), (2, 2));
    assert_eq!((commented.revision, commented.issue_cursor), (3, 3));
    assert_eq!((transitioned.revision, transitioned.issue_cursor), (4, 4));

    let connection = store.database.connect().expect("issue readback");
    let mut rows = connection
        .sql_query(
            "SELECT issue.revision, issue.comment_count, issue.state, metadata.issue_cursor,
                    (SELECT COUNT(*) FROM coordination_issue_activity history
                     WHERE history.issue_id = issue.issue_id),
                    (SELECT COUNT(*) FROM coordination_issue_receipts receipt
                     WHERE receipt.workspace_id = issue.workspace_id),
                    (SELECT COUNT(*) FROM coordination_role_events event
                     WHERE event.command_kind LIKE 'issue_%')
             FROM coordination_issue_current issue
             JOIN coordination_issue_metadata metadata USING (workspace_id)
             WHERE issue.issue_id = ?",
            vec![Value::Text(created.issue_id)],
        )
        .await
        .expect("atomic issue query");
    let row = rows.next().await.expect("atomic row").expect("issue row");
    assert_eq!(row.get::<i64>(0).unwrap(), 4);
    assert_eq!(row.get::<i64>(1).unwrap(), 1);
    assert_eq!(row.get::<String>(2).unwrap(), "resolved");
    assert_eq!(row.get::<i64>(3).unwrap(), 4);
    assert_eq!(row.get::<i64>(4).unwrap(), 4);
    assert_eq!(row.get::<i64>(5).unwrap(), 4);
    assert_eq!(row.get::<i64>(6).unwrap(), 4);
}

#[tokio::test]
async fn issue_retry_is_byte_equal_and_changed_stale_intent_has_no_effect() {
    let repository = "/workspace/issue-retry";
    let store = issue_store(repository).await;
    let command = create("P01", 0);
    let first = mutate(&store, repository, command.clone()).await;
    let retry = mutate(&store, repository, command).await;
    assert_eq!(retry, first);

    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    let changed = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: crate::coordination::role::CoordinatorIssueCommandInput::Create {
                path: "P01".into(),
                expected_issue_cursor: 0,
                title: "Changed stale intent".into(),
                detail: "Must have no effect".into(),
                priority: IssuePriorityInput::Low,
            },
        },
    )
    .unwrap();
    assert!(store.mutate_issue(&runtime, changed).await.is_err());

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT (SELECT COUNT(*) FROM coordination_issue_current),
                    (SELECT COUNT(*) FROM coordination_issue_activity),
                    (SELECT COUNT(*) FROM coordination_issue_receipts),
                    (SELECT issue_cursor FROM coordination_issue_metadata LIMIT 1)",
            (),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(
        (
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<i64>(2).unwrap(),
            row.get::<i64>(3).unwrap()
        ),
        (1, 1, 1, 1)
    );
}

#[tokio::test]
async fn issue_interruption_and_lost_ack_recover_without_duplicates() {
    let repository = "/workspace/issue-interruption";
    let store = issue_store(repository).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    let request = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: create("P01", 0),
        },
    )
    .unwrap();

    with_interruption(
        MutationClassification::LifecycleIssueMutation,
        InterruptionPoint::BeforeCommit,
        store.mutate_issue(&runtime, request.clone()),
    )
    .await
    .expect_err("pre-commit interruption");

    with_interruption(
        MutationClassification::LifecycleIssueMutation,
        InterruptionPoint::AfterCommitBeforeAcknowledge,
        store.mutate_issue(&runtime, request.clone()),
    )
    .await
    .expect_err("lost acknowledgement");

    let recovered: crate::coordination::role::IssueMutationResult = store
        .mutate_issue(&runtime, request)
        .await
        .map(Into::into)
        .expect("receipt recovery");
    assert_eq!((recovered.revision, recovered.issue_cursor), (1, 1));
}

#[tokio::test]
async fn issue_transition_revision_cursor_and_comment_effects_are_exact() {
    let repository = "/workspace/issue-guards";
    let store = issue_store(repository).await;
    let created = mutate(&store, repository, create("P01", 0)).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();

    let stale_revision = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: edit("P01", &created.issue_id, 1, 2),
        },
    )
    .unwrap();
    let error = store
        .mutate_issue(&runtime, stale_revision)
        .await
        .expect_err("stale revision");
    assert!(error.to_string().contains("issue revision is stale"));

    let noop = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: crate::coordination::role::CoordinatorIssueCommandInput::Edit {
                path: "P01".into(),
                issue_id: created.issue_id.clone(),
                expected_issue_cursor: 1,
                expected_revision: 1,
                title: "Durable issue".into(),
                detail: "Persist every atomic effect".into(),
                priority: IssuePriorityInput::High,
            },
        },
    )
    .unwrap();
    assert!(store.mutate_issue(&runtime, noop).await.is_err());

    let resolved = mutate(
        &store,
        repository,
        transition("P01", &created.issue_id, 1, 1, IssueStateInput::Resolved),
    )
    .await;
    let invalid = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: transition("P01", &created.issue_id, 2, 2, IssueStateInput::InProgress),
        },
    )
    .unwrap();
    assert!(store.mutate_issue(&runtime, invalid).await.is_err());
    let commented = mutate(&store, repository, comment("P01", &created.issue_id, 2, 2)).await;
    assert_eq!((resolved.revision, resolved.issue_cursor), (2, 2));
    assert_eq!((commented.revision, commented.issue_cursor), (3, 3));

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT revision, comment_count, state,
                    (SELECT COUNT(*) FROM coordination_issue_activity
                     WHERE issue_id = coordination_issue_current.issue_id)
             FROM coordination_issue_current WHERE issue_id = ?",
            vec![Value::Text(created.issue_id)],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(
        (
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<i64>(3).unwrap()
        ),
        (3, 1, "resolved".into(), 3)
    );
}

#[tokio::test]
async fn issue_mutation_accepts_every_entity_state_without_lifecycle_effect() {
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
    for (cursor, path) in paths.into_iter().enumerate() {
        let result = mutate(&store, repository, create(path, cursor as u64)).await;
        assert_eq!(result.path, path);
    }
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
    let completed = mutate(&store, repository, create("P01", 5)).await;
    assert_eq!(completed.issue_cursor, 6);
    connection
        .sql_execute(
            "UPDATE coordination_entity_projection SET archived = 1 WHERE workspace_id = ?",
            vec![Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    for (offset, path) in paths.into_iter().enumerate() {
        let result = mutate(&store, repository, create(path, 6 + offset as u64)).await;
        assert_eq!(result.path, path);
    }
    assert_eq!(lifecycle_projection_counts(&store).await, lifecycle_before);
}

#[tokio::test]
async fn planning_review_invalidation_does_not_modify_issue_state_or_cursor() {
    let repository = "/workspace/issue-planning-independent";
    let store = issue_store(repository).await;
    let created = mutate(&store, repository, create("P01", 0)).await;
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
    assert_eq!((created.revision, created.issue_cursor), (1, 1));
}

#[tokio::test]
async fn issue_attachment_guards_and_signed_overflow_have_no_effect() {
    let repository = "/workspace/issue-attachment-guards";
    let store = hierarchy_issue_store(repository).await;
    let created = mutate(&store, repository, create("P01/I01", 0)).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    let mismatched = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: edit("P01", &created.issue_id, 0, 1),
        },
    )
    .unwrap();
    let error = store
        .mutate_issue(&runtime, mismatched)
        .await
        .expect_err("attachment mismatch precedes stale cursor");
    assert!(error.to_string().contains("is not attached to scope"));

    let connection = store.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_issue_metadata SET issue_cursor = 9223372036854775807
             WHERE workspace_id = ?",
            vec![Value::Text(runtime.workspace_id().to_string())],
        )
        .await
        .unwrap();
    let overflow = crate::coordination::issues::NormalizedIssueMutation::try_from(
        crate::coordination::role::CoordinatorIssueRequest {
            command: create("P01", i64::MAX as u64),
        },
    )
    .unwrap();
    assert!(store.mutate_issue(&runtime, overflow).await.is_err());
    let mut rows = connection
        .sql_query(
            "SELECT (SELECT COUNT(*) FROM coordination_issue_current),
                    (SELECT COUNT(*) FROM coordination_issue_activity),
                    (SELECT COUNT(*) FROM coordination_issue_receipts),
                    (SELECT COUNT(*) FROM coordination_role_events
                     WHERE command_kind LIKE 'issue_%')",
            (),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(
        (
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<i64>(2).unwrap(),
            row.get::<i64>(3).unwrap()
        ),
        (1, 1, 1, 1)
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
