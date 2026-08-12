use std::{fs, path::PathBuf};

use turso::{Builder, Connection, Value};
use uuid::Uuid;

use super::{create, edit, issue_store, mutate};
use crate::coordination::{
    issues::IssueMutationReceipt, path::HierarchyPath, role::IssueMutationResult,
    store::CoordinationStore, store::CoordinationStoreError, transaction_boundary::StoreSql as _,
};

#[tokio::test]
async fn file_backed_post_create_mutation_survives_restart_and_exact_retry_has_no_effect() {
    let repository = "/workspace/issue-durable-restart";
    let database = FileBackedDatabase::new();
    let (edited, edit_command) = {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed issue store");
        crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Durable restart project",
            0,
        )
        .await;
        let created = mutate(&store, repository, create("P01", 0)).await;
        let edit_command = edit("P01", &created.issue_id, 1, 1);
        let edited = mutate(&store, repository, edit_command.clone()).await;
        (edited, edit_command)
    };

    let reopened = CoordinationStore::open_isolated(database.path())
        .await
        .expect("reopened file-backed issue store");
    let connection = reopened.database.connect().expect("restart readback");
    let mut current = connection
        .sql_query(
            "SELECT title, body, priority, state, revision, comment_count,
                    (SELECT issue_cursor FROM coordination_issue_metadata
                     WHERE workspace_id = coordination_issue_current.workspace_id)
             FROM coordination_issue_current WHERE issue_id = ?",
            vec![Value::Text(edited.issue_id.clone())],
        )
        .await
        .expect("restarted current projection query");
    let row = current
        .next()
        .await
        .expect("restarted current row")
        .expect("durable current projection");
    assert_eq!(row.get::<String>(0).unwrap(), "Durable issue, edited");
    assert_eq!(
        row.get::<String>(1).unwrap(),
        "Persist the replacement atomically"
    );
    assert_eq!(row.get::<String>(2).unwrap(), "critical");
    assert_eq!(row.get::<String>(3).unwrap(), "open");
    assert_eq!(row.get::<i64>(4).unwrap(), 2);
    assert_eq!(row.get::<i64>(5).unwrap(), 0);
    assert_eq!(row.get::<i64>(6).unwrap(), 2);
    assert!(current.next().await.unwrap().is_none());

    let mut history = connection
        .sql_query(
            "SELECT revision, action_kind,
                    json_extract(payload_json, '$.content.priority')
             FROM coordination_issue_activity WHERE issue_id = ? ORDER BY revision",
            vec![Value::Text(edited.issue_id.clone())],
        )
        .await
        .expect("restarted history query");
    let mut history_rows = Vec::new();
    while let Some(row) = history.next().await.expect("restarted history row") {
        history_rows.push((
            row.get::<i64>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
        ));
    }
    assert_eq!(
        history_rows,
        vec![
            (1, "create".into(), "high".into()),
            (2, "edit".into(), "critical".into()),
        ]
    );

    let mut receipts = connection
        .sql_query(
            "SELECT receipt.result_json FROM coordination_issue_receipts receipt
             JOIN coordination_issue_events event
               ON event.workspace_id = receipt.workspace_id
              AND event.issue_cursor = receipt.result_issue_cursor
             WHERE event.issue_id = ? AND event.action_kind = 'edit'",
            vec![Value::Text(edited.issue_id.clone())],
        )
        .await
        .expect("restarted receipt query");
    let result_json = receipts
        .next()
        .await
        .expect("restarted receipt row")
        .expect("durable edit receipt")
        .get::<String>(0)
        .expect("durable receipt result");
    assert!(receipts.next().await.unwrap().is_none());
    let durable_result: IssueMutationResult =
        serde_json::from_str::<IssueMutationReceipt>(&result_json)
            .expect("durable receipt shape")
            .into();
    assert_eq!(durable_result, edited);

    drop(connection);
    let before_retry = reopened
        .issue_projection_bytes()
        .await
        .expect("projection before exact retry");
    let retry = mutate(&reopened, repository, edit_command).await;
    assert_eq!(retry, edited);
    assert_eq!(
        reopened.issue_projection_bytes().await.unwrap(),
        before_retry
    );

    let connection = reopened.database.connect().expect("retry readback");
    let mut counts = connection
        .sql_query(
            "SELECT (SELECT COUNT(*) FROM coordination_role_events
                     WHERE command_kind LIKE 'issue_%'),
                    (SELECT COUNT(*) FROM coordination_issue_current),
                    (SELECT COUNT(*) FROM coordination_issue_activity),
                    (SELECT COUNT(*) FROM coordination_issue_receipts),
                    (SELECT issue_cursor FROM coordination_issue_metadata LIMIT 1)",
            (),
        )
        .await
        .expect("retry effect counts");
    let row = counts.next().await.unwrap().unwrap();
    assert_eq!(
        (
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<i64>(2).unwrap(),
            row.get::<i64>(3).unwrap(),
            row.get::<i64>(4).unwrap(),
        ),
        (2, 1, 2, 2, 2)
    );
}

#[tokio::test]
async fn file_backed_restart_rejects_malformed_issue_role_event_as_corrupt_ledger() {
    let repository = "/workspace/issue-corrupt-event-restart";
    let database = FileBackedDatabase::new();
    {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed issue store");
        crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Corrupt event restart project",
            0,
        )
        .await;
        mutate(&store, repository, create("P01", 0)).await;
    }

    let direct = Builder::new_local(database.path().to_str().expect("UTF-8 database path"))
        .build()
        .await
        .expect("direct corrupt-event database");
    let connection = direct.connect().expect("direct corrupt-event connection");
    let mut trigger_rows = connection
        .sql_query(
            "SELECT sql FROM sqlite_schema
             WHERE type = 'trigger' AND name = 'coordination_role_events_no_update'",
            Vec::<Value>::new(),
        )
        .await
        .expect("read immutable event trigger");
    let trigger_sql = trigger_rows
        .next()
        .await
        .expect("immutable event trigger row")
        .expect("immutable event trigger")
        .get::<String>(0)
        .expect("immutable event trigger SQL");
    assert!(trigger_rows.next().await.unwrap().is_none());
    drop(trigger_rows);
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("remove immutable event trigger for corruption fixture");
    let malformed = "{";
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET command_json = ?, payload_json = ?, command_digest = ?
             WHERE command_kind = 'issue_created'",
            vec![
                Value::Text(malformed.to_owned()),
                Value::Text(malformed.to_owned()),
                Value::Text(crate::coordination::sha256::digest_hex(
                    malformed.as_bytes(),
                )),
            ],
        )
        .await
        .expect("corrupt issue event payload");
    connection
        .sql_execute_batch(&trigger_sql)
        .await
        .expect("restore immutable event trigger after corruption fixture");
    drop(connection);
    drop(direct);

    let error = CoordinationStore::open_isolated(database.path())
        .await
        .expect_err("malformed historical issue event must fail startup");
    assert!(
        matches!(error, CoordinationStoreError::CorruptLedger { .. }),
        "unexpected startup failure: {error}"
    );
}

#[tokio::test]
async fn file_backed_restart_rejects_issue_projection_mismatch_as_corrupt_ledger() {
    let repository = "/workspace/issue-corrupt-projection-restart";
    let database = FileBackedDatabase::new();
    {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed issue store");
        crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Corrupt projection restart project",
            0,
        )
        .await;
        mutate(&store, repository, create("P01", 0)).await;
    }

    let direct = Builder::new_local(database.path().to_str().expect("UTF-8 database path"))
        .build()
        .await
        .expect("direct corrupt-projection database");
    let connection = direct
        .connect()
        .expect("direct corrupt-projection connection");
    connection
        .sql_execute(
            "UPDATE coordination_issue_current SET title = 'Projection drift'",
            Vec::<Value>::new(),
        )
        .await
        .expect("corrupt issue projection");
    drop(connection);
    drop(direct);

    let error = CoordinationStore::open_isolated(database.path())
        .await
        .expect_err("issue projection drift must fail startup");
    assert!(
        matches!(error, CoordinationStoreError::CorruptLedger { .. }),
        "unexpected startup failure: {error}"
    );
}

#[tokio::test]
async fn file_backed_restart_rejects_global_role_sequence_gap_with_matching_issue_projection() {
    let repository = "/workspace/issue-global-sequence-gap-restart";
    let database = FileBackedDatabase::new();
    {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed issue store");
        let workspace_id = crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Global sequence gap restart project",
            0,
        )
        .await;
        store
            .start_project_lifecycle(
                &workspace_id,
                &HierarchyPath::parse("P01").expect("project path"),
            )
            .await
            .expect("start project lifecycle");
        mutate(&store, repository, create("P01", 0)).await;
    }

    let direct = Builder::new_local(database.path().to_str().expect("UTF-8 database path"))
        .build()
        .await
        .expect("direct global-gap database");
    let connection = direct.connect().expect("direct global-gap connection");
    let before = crate::coordination::issue_storage::projection_bytes(&connection)
        .await
        .expect("issue projection before global sequence tampering");
    let trigger_sql = role_event_update_trigger(&connection).await;
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("remove immutable event trigger for global-gap fixture");
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET sequence = (SELECT MAX(sequence) + 1 FROM coordination_role_events)
             WHERE sequence = 1 AND command_kind NOT LIKE 'issue_%'",
            Vec::<Value>::new(),
        )
        .await
        .expect("create global role sequence gap");
    connection
        .sql_execute_batch(&trigger_sql)
        .await
        .expect("restore immutable event trigger after global-gap fixture");
    let after = crate::coordination::issue_storage::projection_bytes(&connection)
        .await
        .expect("issue projection after global sequence tampering");
    assert_eq!(after, before, "role sequence tampering changed issue state");
    drop(connection);
    drop(direct);

    let error = CoordinationStore::open_isolated(database.path())
        .await
        .expect_err("global role sequence gap must fail startup");
    assert!(
        matches!(error, CoordinationStoreError::CorruptLedger { .. }),
        "unexpected startup failure: {error}"
    );
}

#[tokio::test]
async fn file_backed_restart_rejects_workspace_role_sequence_regression_with_matching_issue_projection()
 {
    let repository = "/workspace/issue-workspace-sequence-regression-restart";
    let database = FileBackedDatabase::new();
    {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed issue store");
        let workspace_id = crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Workspace sequence regression restart project",
            0,
        )
        .await;
        crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Second workspace sequence restart project",
            1,
        )
        .await;
        store
            .start_project_lifecycle(
                &workspace_id,
                &HierarchyPath::parse("P01").expect("first project path"),
            )
            .await
            .expect("start first project lifecycle");
        store
            .start_project_lifecycle(
                &workspace_id,
                &HierarchyPath::parse("P02").expect("second project path"),
            )
            .await
            .expect("start second project lifecycle");
        mutate(&store, repository, create("P01", 0)).await;
    }

    let direct = Builder::new_local(database.path().to_str().expect("UTF-8 database path"))
        .build()
        .await
        .expect("direct workspace-regression database");
    let connection = direct
        .connect()
        .expect("direct workspace-regression connection");
    let before = crate::coordination::issue_storage::projection_bytes(&connection)
        .await
        .expect("issue projection before workspace sequence tampering");
    let mut role_rows = connection
        .sql_query(
            "SELECT sequence, workspace_sequence, command_kind
             FROM coordination_role_events ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await
        .expect("read role events before workspace sequence tampering");
    let mut role_events = Vec::new();
    while let Some(row) = role_rows.next().await.expect("role event row") {
        role_events.push((
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<String>(2).unwrap(),
        ));
    }
    assert_eq!(
        role_events,
        vec![
            (1, 1, "project_started".into()),
            (2, 2, "project_started".into()),
            (3, 3, "issue_created".into()),
        ]
    );
    let trigger_sql = role_event_update_trigger(&connection).await;
    connection
        .sql_execute_batch(
            "DROP TRIGGER coordination_role_events_no_update;
             PRAGMA ignore_check_constraints = ON;
             UPDATE coordination_role_events SET workspace_sequence = 0 WHERE sequence = 1;
             UPDATE coordination_role_events SET workspace_sequence = 1 WHERE sequence = 2;
             UPDATE coordination_role_events SET workspace_sequence = 2 WHERE sequence = 1;
             PRAGMA ignore_check_constraints = OFF;",
        )
        .await
        .expect("swap first workspace role sequences");
    connection
        .sql_execute_batch(&trigger_sql)
        .await
        .expect("restore immutable event trigger after workspace-regression fixture");
    let after = crate::coordination::issue_storage::projection_bytes(&connection)
        .await
        .expect("issue projection after workspace sequence tampering");
    assert_eq!(
        after, before,
        "workspace sequence tampering changed issue state"
    );
    drop(connection);
    drop(direct);

    let error = CoordinationStore::open_isolated(database.path())
        .await
        .expect_err("workspace role sequence regression must fail startup");
    assert!(
        matches!(error, CoordinationStoreError::CorruptLedger { .. }),
        "unexpected startup failure: {error}"
    );
}

#[tokio::test]
async fn issue_rebuild_purge_and_corrupt_replay_are_fail_closed() {
    let repository = "/workspace/issue-replay";
    let store = issue_store(repository).await;
    let created = mutate(&store, repository, create("P01", 0)).await;
    let before = store.issue_projection_bytes().await.expect("issue bytes");
    store.rebuild_projections().await.expect("issue replay");
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);

    store.corrupt_latest_issue_event_for_test().await.unwrap();
    let corrupt_before = store.issue_projection_bytes().await.unwrap();
    assert!(store.rebuild_projections().await.is_err());
    assert_eq!(
        store.issue_projection_bytes().await.unwrap(),
        corrupt_before
    );
    assert!(!created.issue_id.is_empty());
}

#[tokio::test]
async fn zero_cursor_first_create_succeeds_after_fresh_rebuild_purge_and_reincarnation() {
    let repository = "/workspace/issue-zero";
    let store = issue_store(repository).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    store.rebuild_projections().await.unwrap();
    let created = mutate(&store, repository, create("P01", 0)).await;
    assert_eq!(created.issue_cursor, 1);

    store.purge_workspace(runtime.workspace_id()).await.unwrap();
    crate::coordination::bootstrap_tests::canonical_project(
        &store,
        repository,
        "Reincarnated issue project",
        0,
    )
    .await;
    let reincarnated = mutate(&store, repository, create("P01", 0)).await;
    assert_eq!(reincarnated.issue_cursor, 1);
    assert_ne!(reincarnated.issue_id, created.issue_id);
}

struct FileBackedDatabase {
    root: PathBuf,
}

impl FileBackedDatabase {
    fn new() -> Self {
        Self {
            root: std::env::temp_dir().join(format!("surgeist-issue-restart-{}", Uuid::now_v7())),
        }
    }

    fn path(&self) -> PathBuf {
        self.root.join("coordination.db")
    }
}

impl Drop for FileBackedDatabase {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

async fn role_event_update_trigger(connection: &Connection) -> String {
    let mut rows = connection
        .sql_query(
            "SELECT sql FROM sqlite_schema
             WHERE type = 'trigger' AND name = 'coordination_role_events_no_update'",
            Vec::<Value>::new(),
        )
        .await
        .expect("read immutable event trigger");
    let trigger = rows
        .next()
        .await
        .expect("immutable event trigger row")
        .expect("immutable event trigger")
        .get::<String>(0)
        .expect("immutable event trigger SQL");
    assert!(rows.next().await.unwrap().is_none());
    trigger
}
