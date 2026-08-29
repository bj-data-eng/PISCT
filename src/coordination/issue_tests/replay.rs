use std::{fs, path::PathBuf};

use turso::{Builder, Connection, Value};
use uuid::Uuid;

use super::{bulk_create, bulk_update, issue_store};
use crate::coordination::{
    issue_mutation::IssueReferenceAuthority,
    issues::NormalizedIssueUpdate,
    path::HierarchyPath,
    role::issue_contract::{IssueCreateRequest, IssueCreateResult},
    store::CoordinationStore,
    store::CoordinationStoreError,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

async fn seed_final_issue(store: &CoordinationStore, repository: &str) -> IssueCreateResult {
    bulk_create::create(
        store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![bulk_update::create_row(0)],
        },
    )
    .await
    .expect("seed final issue batch")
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
        seed_final_issue(&store, repository).await;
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
async fn file_backed_restart_rejects_self_consistent_legacy_single_issue_payload_without_mutation()
{
    let repository = "/workspace/issue-legacy-single-event-restart";
    let database = FileBackedDatabase::new();
    {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed legacy issue store");
        crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Legacy single-event restart project",
            0,
        )
        .await;
        seed_final_issue(&store, repository).await;
    }

    let direct = Builder::new_local(database.path().to_str().expect("UTF-8 database path"))
        .build()
        .await
        .expect("direct legacy database");
    let connection = direct.connect().expect("legacy database connection");
    install_legacy_single_issue_fixture(&connection).await;
    let before_open = legacy_issue_ledger_bytes(&connection).await;
    drop(connection);
    drop(direct);

    let error = CoordinationStore::open_isolated(database.path())
        .await
        .expect_err("exact v10 must reject a self-consistent legacy single-issue payload");
    assert!(matches!(
        error,
        CoordinationStoreError::CorruptLedger { .. }
    ));

    let direct = Builder::new_local(database.path().to_str().expect("UTF-8 database path"))
        .build()
        .await
        .expect("direct rejected legacy database");
    let connection = direct
        .connect()
        .expect("rejected legacy database connection");
    assert_eq!(
        legacy_issue_ledger_bytes(&connection).await,
        before_open,
        "rejected exact-v10 startup must not mutate the legacy role event, issue ledger, receipt, or projections"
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
        seed_final_issue(&store, repository).await;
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
        seed_final_issue(&store, repository).await;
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
        seed_final_issue(&store, repository).await;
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
async fn issue_update_retry_and_guards_survive_restart() {
    let repository = "/workspace/issue-update-durable-restart";
    let database = FileBackedDatabase::new();
    let (issue_id, request, committed) = {
        let store = CoordinationStore::open_isolated(database.path())
            .await
            .expect("file-backed update store");
        crate::coordination::bootstrap_tests::canonical_project(
            &store,
            repository,
            "Durable update project",
            0,
        )
        .await;
        let created = bulk_create::create(
            &store,
            repository,
            IssueCreateRequest {
                expected_issue_cursor: 0,
                rows: vec![bulk_update::create_row(0)],
            },
        )
        .await
        .expect("seed update issue");
        let issue_id = created.items[0].summary.issue_id.clone();
        let request = bulk_update::update_request(serde_json::json!({
            "expected_issue_cursor": 1,
            "rows": [{
                "issue_id": issue_id,
                "expected_revision": 1,
                "actions": [
                    {"action": "comment", "body": "durable update comment"},
                    {"action": "transition", "state": "resolved", "reason": "restart proof"}
                ]
            }]
        }));
        let before = store.issue_projection_bytes().await.unwrap();
        let runtime = store
            .workspace_for_repository(repository)
            .await
            .unwrap()
            .unwrap();
        let reference_authority = IssueReferenceAuthority::for_test(repository);
        with_interruption(
            MutationClassification::LifecycleIssueMutation,
            InterruptionPoint::BeforeCommit,
            store.update_issues(
                &runtime,
                &reference_authority,
                NormalizedIssueUpdate::try_from(request.clone()).unwrap(),
            ),
        )
        .await
        .expect_err("before-commit update rollback");
        assert_eq!(store.issue_projection_bytes().await.unwrap(), before);
        with_interruption(
            MutationClassification::LifecycleIssueMutation,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
            store.update_issues(
                &runtime,
                &reference_authority,
                NormalizedIssueUpdate::try_from(request.clone()).unwrap(),
            ),
        )
        .await
        .expect_err("lost update acknowledgement");
        let committed = store.issue_projection_bytes().await.unwrap();
        (issue_id, request, committed)
    };

    let reopened = CoordinationStore::open_isolated(database.path())
        .await
        .expect("reopened update store");
    assert_eq!(reopened.issue_projection_bytes().await.unwrap(), committed);
    let recovered = bulk_update::update(&reopened, repository, request.clone())
        .await
        .expect("receipt-first recovery after restart");
    let recovered_bytes = serde_json::to_vec(&recovered).unwrap();
    assert_eq!(
        (recovered.issue_cursor, recovered.items[0].revision),
        (2, 3)
    );

    bulk_create::create(
        &reopened,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 2,
            rows: vec![bulk_update::create_row(1)],
        },
    )
    .await
    .expect("later issue progress");
    let progressed = reopened.issue_projection_bytes().await.unwrap();
    let retry = bulk_update::update(&reopened, repository, request.clone())
        .await
        .expect("receipt retry after progress");
    assert_eq!(serde_json::to_vec(&retry).unwrap(), recovered_bytes);
    assert_eq!(reopened.issue_projection_bytes().await.unwrap(), progressed);

    let changed_stale_cursor = bulk_update::update_request(serde_json::json!({
        "expected_issue_cursor": 1,
        "rows": [{
            "issue_id": issue_id,
            "expected_revision": 1,
            "actions": [{"action": "comment", "body": "changed stale request"}]
        }]
    }));
    assert!(matches!(
        bulk_update::update(&reopened, repository, changed_stale_cursor).await,
        Err(
            crate::coordination::lifecycle::LifecycleError::StaleIssueCursor {
                expected: 3,
                observed: 1
            }
        )
    ));
    assert_eq!(reopened.issue_projection_bytes().await.unwrap(), progressed);

    let changed_stale_revision = bulk_update::update_request(serde_json::json!({
        "expected_issue_cursor": 3,
        "rows": [{
            "issue_id": issue_id,
            "expected_revision": 1,
            "actions": [{"action": "comment", "body": "changed stale revision"}]
        }]
    }));
    assert!(matches!(
        bulk_update::update(&reopened, repository, changed_stale_revision).await,
        Err(
            crate::coordination::lifecycle::LifecycleError::StaleIssueRevision {
                issue_cursor: 3,
                expected: 3,
                observed: 1
            }
        )
    ));
    assert_eq!(reopened.issue_projection_bytes().await.unwrap(), progressed);
}

#[tokio::test]
async fn issue_rebuild_purge_and_corruption_are_exact() {
    let repository = "/workspace/issue-update-replay";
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
    .expect("seed replay issue");
    let request = bulk_update::update_request(serde_json::json!({
        "expected_issue_cursor": 1,
        "rows": [{
            "issue_id": created.items[0].summary.issue_id,
            "expected_revision": 1,
            "actions": [
                {"action": "edit", "title": "Rebuilt update"},
                {"action": "comment", "body": "replayed comment"}
            ]
        }]
    }));
    bulk_update::update(&store, repository, request.clone())
        .await
        .expect("seed replay update");
    let exact = store.issue_projection_bytes().await.unwrap();
    store
        .rebuild_projections()
        .await
        .expect("full issue rebuild");
    assert_eq!(store.issue_projection_bytes().await.unwrap(), exact);

    let old_runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    store
        .purge_workspace(old_runtime.workspace_id())
        .await
        .unwrap();
    crate::coordination::bootstrap_tests::canonical_project(
        &store,
        repository,
        "Reincarnated update project",
        0,
    )
    .await;
    assert_ne!(
        store
            .workspace_for_repository(repository)
            .await
            .unwrap()
            .unwrap()
            .workspace_id(),
        old_runtime.workspace_id()
    );
    assert!(
        bulk_update::update(&store, repository, request)
            .await
            .is_err()
    );
    let reincarnated = bulk_create::create(
        &store,
        repository,
        IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![bulk_update::create_row(2)],
        },
    )
    .await
    .expect("fresh reincarnated cursor");
    assert_eq!(reincarnated.issue_cursor, 1);

    for (label, corruption) in [
        (
            "event",
            "DROP TRIGGER coordination_issue_events_no_update;
             UPDATE coordination_issue_events SET event_json = '{}' WHERE action_kind = 'comment';
             CREATE TRIGGER coordination_issue_events_no_update
             BEFORE UPDATE ON coordination_issue_events BEGIN
                 SELECT RAISE(ABORT, 'coordination issue events are append-only');
             END;",
        ),
        (
            "projection",
            "UPDATE coordination_issue_current SET title = 'projection drift';",
        ),
        (
            "receipt",
            "DROP TRIGGER coordination_issue_receipts_no_update;
             UPDATE coordination_issue_receipts SET result_json = '{}' WHERE operation = 'update';
             CREATE TRIGGER coordination_issue_receipts_no_update
             BEFORE UPDATE ON coordination_issue_receipts BEGIN
                 SELECT RAISE(ABORT, 'coordination issue receipts are immutable');
             END;",
        ),
        (
            "search",
            "UPDATE coordination_issue_search_projection
             SET value_text = 'search drift' WHERE source_kind = 'title';",
        ),
    ] {
        let database = FileBackedDatabase::new();
        let corrupt_repository = format!("/workspace/issue-update-corrupt-{label}");
        {
            let corrupt_store = CoordinationStore::open_isolated(database.path())
                .await
                .expect("corruption store");
            crate::coordination::bootstrap_tests::canonical_project(
                &corrupt_store,
                &corrupt_repository,
                "Corrupt update project",
                0,
            )
            .await;
            let created = bulk_create::create(
                &corrupt_store,
                &corrupt_repository,
                IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![bulk_update::create_row(0)],
                },
            )
            .await
            .unwrap();
            bulk_update::update(
                &corrupt_store,
                &corrupt_repository,
                bulk_update::update_request(serde_json::json!({
                    "expected_issue_cursor": 1,
                    "rows": [{
                        "issue_id": created.items[0].summary.issue_id,
                        "expected_revision": 1,
                        "actions": [
                            {"action": "edit", "title": "Durable updated title"},
                            {"action": "comment", "body": "durable updated comment"}
                        ]
                    }]
                })),
            )
            .await
            .unwrap();
        }
        let direct = Builder::new_local(database.path().to_str().unwrap())
            .build()
            .await
            .unwrap();
        let connection = direct.connect().unwrap();
        connection.sql_execute_batch(corruption).await.unwrap();
        let before_open = crate::coordination::issue_storage::projection_bytes(&connection)
            .await
            .unwrap();
        drop(connection);
        drop(direct);

        let error = CoordinationStore::open_isolated(database.path())
            .await
            .expect_err("corrupt update state must fail startup");
        assert!(matches!(
            error,
            CoordinationStoreError::CorruptLedger { .. }
        ));
        let direct = Builder::new_local(database.path().to_str().unwrap())
            .build()
            .await
            .unwrap();
        let connection = direct.connect().unwrap();
        assert_eq!(
            crate::coordination::issue_storage::projection_bytes(&connection)
                .await
                .unwrap(),
            before_open,
            "failed startup mutated corrupt {label} state"
        );
    }
}

struct FileBackedDatabase {
    root: PathBuf,
}

impl FileBackedDatabase {
    fn new() -> Self {
        Self {
            root: std::env::temp_dir().join(format!("pisct-issue-restart-{}", Uuid::now_v7())),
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
    update_trigger(connection, "coordination_role_events_no_update").await
}

async fn update_trigger(connection: &Connection, name: &str) -> String {
    let mut rows = connection
        .sql_query(
            "SELECT sql FROM sqlite_schema
             WHERE type = 'trigger' AND name = ?",
            vec![Value::Text(name.to_owned())],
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

async fn legacy_issue_ledger_bytes(connection: &Connection) -> Vec<u8> {
    let issue_bytes = crate::coordination::issue_storage::projection_bytes(connection)
        .await
        .expect("legacy issue ledger bytes");
    let mut rows = connection
        .sql_query(
            "SELECT sequence, event_id, command_json, payload_json, command_digest
             FROM coordination_role_events
             WHERE command_kind LIKE 'issue_%'
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await
        .expect("legacy role event bytes");
    let mut role_events = Vec::new();
    while let Some(row) = rows.next().await.expect("legacy role event row") {
        role_events.push((
            row.get::<i64>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<String>(3).unwrap(),
            row.get::<String>(4).unwrap(),
        ));
    }
    serde_json::to_vec(&(issue_bytes, role_events)).expect("legacy ledger byte snapshot")
}

async fn install_legacy_single_issue_fixture(connection: &Connection) {
    let mut rows = connection
        .sql_query(
            "SELECT role.event_id, role.workspace_id, runtime.incarnation,
                    current.issue_id, current.entity_id, current.canonical_path,
                    current.entity_kind, current.title, current.body, current.priority
             FROM coordination_role_events role
             JOIN coordination_workspace_runtime runtime
               ON runtime.workspace_id = role.workspace_id
             JOIN coordination_issue_current current
               ON current.workspace_id = role.workspace_id
             WHERE role.command_kind = 'issue_created' LIMIT 2",
            Vec::<Value>::new(),
        )
        .await
        .expect("read final issue fixture");
    let row = rows
        .next()
        .await
        .expect("final issue fixture row")
        .expect("one final issue fixture");
    let role_event_id = row.get::<String>(0).unwrap();
    let workspace_id = row.get::<String>(1).unwrap();
    let incarnation = row.get::<String>(2).unwrap();
    let issue_id = row.get::<String>(3).unwrap();
    let entity_id = row.get::<String>(4).unwrap();
    let path = row.get::<String>(5).unwrap();
    let entity_kind = row.get::<String>(6).unwrap();
    let title = row.get::<String>(7).unwrap();
    let detail = row.get::<String>(8).unwrap();
    let priority = row.get::<String>(9).unwrap();
    assert!(rows.next().await.unwrap().is_none());

    let content_json = format!(
        "{{\"title\":{},\"detail\":{},\"priority\":{}}}",
        serde_json::to_string(&title).unwrap(),
        serde_json::to_string(&detail).unwrap(),
        serde_json::to_string(&priority).unwrap(),
    );
    let command_json = format!(
        "{{\"create\":{{\"path\":{},\"expected_cursor\":0,\"content\":{content_json}}}}}",
        serde_json::to_string(&path).unwrap(),
    );
    let request_key = legacy_create_request_key(&path, &title, &detail, &priority);
    let history_json = format!("{{\"operation\":\"created\",\"content\":{content_json}}}");
    let receipt_json = format!(
        "{{\"issue_id\":{},\"path\":{},\"operation\":\"create\",\"revision\":1,\"issue_cursor\":1,\"state\":\"open\",\"priority\":{}}}",
        serde_json::to_string(&issue_id).unwrap(),
        serde_json::to_string(&path).unwrap(),
        serde_json::to_string(&priority).unwrap(),
    );
    let event_json = format!(
        "{{\"request_key\":{},\"command\":{command_json},\"actor_workspace_id\":{},\"actor_incarnation\":{},\"workspace_id\":{},\"workspace_incarnation\":{},\"attachment\":{{\"entity_id\":{},\"canonical_path\":{},\"entity_kind\":{}}},\"issue_id\":{},\"result_cursor\":1,\"result_revision\":1,\"resulting_content\":{content_json},\"resulting_state\":\"open\",\"resulting_comment_count\":0,\"history\":{history_json},\"receipt\":{receipt_json}}}",
        serde_json::to_string(&request_key).unwrap(),
        serde_json::to_string(&workspace_id).unwrap(),
        serde_json::to_string(&incarnation).unwrap(),
        serde_json::to_string(&workspace_id).unwrap(),
        serde_json::to_string(&incarnation).unwrap(),
        serde_json::to_string(&entity_id).unwrap(),
        serde_json::to_string(&path).unwrap(),
        serde_json::to_string(&entity_kind).unwrap(),
        serde_json::to_string(&issue_id).unwrap(),
    );
    let payload_json = format!("{{\"event\":\"issue_created\",\"mutation\":{event_json}}}");

    let triggers = [
        "coordination_role_events_no_update",
        "coordination_issue_events_no_update",
        "coordination_issue_activity_no_update",
        "coordination_issue_receipts_no_update",
    ];
    let mut trigger_sql = Vec::new();
    for trigger in triggers {
        trigger_sql.push(update_trigger(connection, trigger).await);
        connection
            .sql_execute_batch(&format!("DROP TRIGGER {trigger};"))
            .await
            .expect("drop immutable trigger for legacy fixture");
    }
    connection
        .sql_execute(
            "UPDATE coordination_issue_events
             SET event_id = ?, activity_id = ?, event_json = ?",
            vec![
                Value::Text(role_event_id.clone()),
                Value::Text(role_event_id.clone()),
                Value::Text(event_json),
            ],
        )
        .await
        .expect("install legacy issue event");
    connection
        .sql_execute(
            "UPDATE coordination_issue_activity
             SET activity_id = ?, event_id = ?, payload_json = ?",
            vec![
                Value::Text(role_event_id.clone()),
                Value::Text(role_event_id.clone()),
                Value::Text(history_json),
            ],
        )
        .await
        .expect("install legacy issue activity");
    connection
        .sql_execute(
            "UPDATE coordination_issue_receipts
             SET receipt_id = ?, request_key = ?, request_json = ?, result_json = ?",
            vec![
                Value::Text(role_event_id.clone()),
                Value::Text(request_key),
                Value::Text(command_json),
                Value::Text(receipt_json),
            ],
        )
        .await
        .expect("install legacy issue receipt");
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET command_json = ?, payload_json = ?, command_digest = ?
             WHERE event_id = ?",
            vec![
                Value::Text(payload_json.clone()),
                Value::Text(payload_json.clone()),
                Value::Text(crate::coordination::sha256::digest_hex(
                    payload_json.as_bytes(),
                )),
                Value::Text(role_event_id),
            ],
        )
        .await
        .expect("install legacy role event payload");
    for trigger in trigger_sql {
        connection
            .sql_execute_batch(&trigger)
            .await
            .expect("restore immutable trigger after legacy fixture");
    }
}

fn legacy_create_request_key(path: &str, title: &str, detail: &str, priority: &str) -> String {
    fn field(material: &mut Vec<u8>, name: &str, value: &[u8]) {
        material.extend_from_slice(&(name.len() as u64).to_be_bytes());
        material.extend_from_slice(name.as_bytes());
        material.extend_from_slice(&(value.len() as u64).to_be_bytes());
        material.extend_from_slice(value);
    }

    let mut material = Vec::new();
    field(&mut material, "contract", b"pisct:issue:request:v1");
    field(&mut material, "operation", b"create");
    field(&mut material, "path", path.as_bytes());
    field(&mut material, "cursor", &0_u64.to_be_bytes());
    field(&mut material, "title", title.as_bytes());
    field(&mut material, "detail", detail.as_bytes());
    field(&mut material, "priority", priority.as_bytes());
    crate::coordination::sha256::digest_hex(&material)
}
