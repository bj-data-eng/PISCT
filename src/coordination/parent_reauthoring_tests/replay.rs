use crate::coordination::{
    parent_reauthoring_storage,
    parent_reauthoring_tests::opening::{command, complete_project, completed_fixture},
    role_tests::lifecycle_store_isolated,
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};
use turso::Builder;

async fn reauthoring_table_counts(store: &CoordinationStore) -> [i64; 3] {
    let connection = store.database.connect().unwrap();
    let mut counts = [0; 3];
    for (index, table) in [
        "coordination_parent_reauthoring_projection",
        "coordination_parent_reauthoring_entities",
        "coordination_parent_reauthoring_receipts",
    ]
    .into_iter()
    .enumerate()
    {
        let mut rows = connection
            .sql_query(
                format!("SELECT COUNT(*) FROM {table}"),
                Vec::<turso::Value>::new(),
            )
            .await
            .unwrap();
        counts[index] = rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap();
    }
    counts
}

async fn insert_unexplained_reauthoring_row(store: &CoordinationStore, table: &str) {
    let connection = store.database.connect().unwrap();
    let sql = match table {
        "coordination_parent_reauthoring_projection" => {
            "INSERT INTO coordination_parent_reauthoring_projection (
                workspace_id, project_entity_id, parent_entity_id, session_id,
                parent_path, parent_kind, generation, accepted_snapshot_id,
                accepted_snapshot_digest, interrupted_stage, author_action_id,
                state, opened_sequence, last_sequence
             ) VALUES (
                'workspace', 'project', 'parent', 'session', 'P01', 'project', 1,
                'snapshot', 'sha256:orphaned', 'complete', 'action', 'returned', 1, 1
             )"
        }
        "coordination_parent_reauthoring_entities" => {
            "INSERT INTO coordination_parent_reauthoring_entities (
                workspace_id, session_id, entity_id, canonical_path, entity_kind,
                creation_sequence
             ) VALUES ('workspace', 'session', 'entity', 'P01/I01', 'initiative', 1)"
        }
        "coordination_parent_reauthoring_receipts" => {
            "INSERT INTO coordination_parent_reauthoring_receipts (
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, parent_entity_id, session_id, event_id, event_sequence,
                workspace_sequence, result_json
             ) VALUES (
                'actor', 'actor-incarnation', 'request', 'workspace', 'incarnation',
                'parent', 'session', 'event', 1, 1, '{}'
             )"
        }
        _ => unreachable!("unexpected reauthoring table"),
    };
    connection
        .sql_execute(sql, Vec::<turso::Value>::new())
        .await
        .unwrap();
}

async fn selected_completion_action_id(store: &CoordinationStore) -> String {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE command_kind = 'parent_reauthoring_opened' LIMIT 1",
            Vec::<turso::Value>::new(),
        )
        .await
        .unwrap();
    let payload = serde_json::from_str::<serde_json::Value>(
        &rows
            .next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap(),
    )
    .unwrap();
    payload["opening"]["session"]["completion_basis"]["required_actions"][0]["action_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn corrupt_selected_completion_action(store: &CoordinationStore, corruption: &str) {
    let action_id = selected_completion_action_id(store).await;
    let connection = store.database.connect().unwrap();
    match corruption {
        "nonaccepted" => {
            connection
                .sql_execute(
                    "UPDATE coordination_action_projection SET state = 'completed'
                     WHERE action_id = ?",
                    vec![turso::Value::Text(action_id)],
                )
                .await
                .unwrap();
        }
        "invalidated" => {
            connection
                .sql_execute(
                    "UPDATE coordination_action_projection SET invalidated_sequence = 999
                     WHERE action_id = ?",
                    vec![turso::Value::Text(action_id)],
                )
                .await
                .unwrap();
        }
        "superseded" => {
            connection
                .sql_execute(
                    "INSERT INTO coordination_action_projection (
                        action_id, workspace_id, project_path, target_path, generation,
                        role, action_kind, lifecycle_stage, state, precedence,
                        assignment_id, planning_snapshot_id, planning_snapshot_digest,
                        invalidated_sequence, last_sequence
                     ) SELECT ?, workspace_id, project_path, target_path, generation + 1,
                              role, action_kind, lifecycle_stage, 'completed', precedence,
                              NULL, planning_snapshot_id, planning_snapshot_digest,
                              NULL, last_sequence
                       FROM coordination_action_projection WHERE action_id = ?",
                    vec![
                        turso::Value::Text(uuid::Uuid::now_v7().to_string()),
                        turso::Value::Text(action_id),
                    ],
                )
                .await
                .unwrap();
        }
        "snapshot" => {
            connection
                .sql_execute(
                    "UPDATE coordination_action_projection
                     SET planning_snapshot_digest = ? WHERE action_id = ?",
                    vec![
                        turso::Value::Text(format!("sha256:{}", "f".repeat(64))),
                        turso::Value::Text(action_id),
                    ],
                )
                .await
                .unwrap();
        }
        _ => unreachable!("unexpected completion corruption"),
    }
}

async fn completion_projection_bytes(database: &turso::Database) -> Vec<u8> {
    let connection = database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT action_id, generation, state, invalidated_sequence,
                    planning_snapshot_id, planning_snapshot_digest
             FROM coordination_action_projection
             ORDER BY action_id",
            Vec::<turso::Value>::new(),
        )
        .await
        .unwrap();
    let mut projection = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        projection.push((
            row.get::<String>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<Option<i64>>(3).unwrap(),
            row.get::<Option<String>>(4).unwrap(),
            row.get::<Option<String>>(5).unwrap(),
        ));
    }
    serde_json::to_vec(&projection).unwrap()
}

#[tokio::test]
async fn zero_event_rebuild_rejects_unexplained_reauthoring_rows_without_mutation() {
    for table in [
        "coordination_parent_reauthoring_projection",
        "coordination_parent_reauthoring_entities",
        "coordination_parent_reauthoring_receipts",
    ] {
        let store = CoordinationStore::open_memory_isolated().await.unwrap();
        insert_unexplained_reauthoring_row(&store, table).await;
        let before = reauthoring_table_counts(&store).await;

        let error = store
            .rebuild_projections()
            .await
            .expect_err("unexplained reauthoring row must fail rebuild");

        assert!(
            matches!(
                error,
                CoordinationStoreError::CorruptLedger { sequence: 0, ref reason }
                    if reason.contains(table)
            ),
            "unexpected rebuild failure for {table}: {error}"
        );
        assert_eq!(
            reauthoring_table_counts(&store).await,
            before,
            "failed rebuild must leave {table} unchanged"
        );
    }
}

#[tokio::test]
async fn nonzero_event_restart_and_rebuild_reject_unexplained_entity_without_mutation() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-reauthoring-entity-authority-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (store, workspace, project, repository) = lifecycle_store_isolated(&database_path).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let open = command(
        &store,
        workspace,
        &repository,
        "P02/I01/S01/C01",
        0,
        "entity authority",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    insert_unexplained_reauthoring_row(&store, "coordination_parent_reauthoring_entities").await;
    let before_rebuild =
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();
    let rebuild_error = store
        .rebuild_projections()
        .await
        .expect_err("unexplained entity must fail nonzero-event rebuild");
    assert!(matches!(
        rebuild_error,
        CoordinationStoreError::CorruptLedger { sequence: 0, ref reason }
            if reason.contains("coordination_parent_reauthoring_entities")
    ));
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        before_rebuild
    );
    drop(store);

    let startup_error = CoordinationStore::open_isolated(&database_path)
        .await
        .expect_err("unexplained entity must fail exact-v7 restart");
    assert!(
        startup_error
            .to_string()
            .contains("coordination_parent_reauthoring_entities")
    );
    let direct = Builder::new_local(database_path.to_str().unwrap())
        .build()
        .await
        .unwrap();
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&direct)
            .await
            .unwrap(),
        before_rebuild
    );
    drop(repository);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn completion_evidence_drift_fails_restart_and_rebuild_without_mutation() {
    for corruption in ["nonaccepted", "invalidated", "superseded", "snapshot"] {
        let root = std::env::temp_dir().join(format!(
            "surgeist-parent-completion-evidence-{corruption}-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let database_path = root.join("coordination.db");
        let (store, workspace, project, repository) =
            lifecycle_store_isolated(&database_path).await;
        complete_project(&store, &workspace, &project, &repository).await;
        let open = command(
            &store,
            workspace,
            &repository,
            "P02/I01/S01/C01",
            0,
            corruption,
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        corrupt_selected_completion_action(&store, corruption).await;
        let before_rebuild = completion_projection_bytes(&store.database).await;
        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(CoordinationStoreError::CorruptLedger { .. })
            ),
            "{corruption} evidence drift must fail rebuild"
        );
        assert_eq!(
            completion_projection_bytes(&store.database).await,
            before_rebuild
        );
        drop(store);

        let startup_error = CoordinationStore::open_isolated(&database_path)
            .await
            .expect_err("completion evidence drift must fail exact-v7 restart");
        assert!(
            startup_error
                .to_string()
                .contains("parent reauthoring ledger is corrupt"),
            "unexpected {corruption} startup failure: {startup_error}"
        );
        let direct = Builder::new_local(database_path.to_str().unwrap())
            .build()
            .await
            .unwrap();
        assert_eq!(completion_projection_bytes(&direct).await, before_rebuild);
        drop(repository);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn open_interruption_lost_ack_restart_and_rebuild_are_deterministic() {
    let (store, workspace, _project, repository) = completed_fixture().await;
    let open = command(
        &store,
        workspace,
        &repository,
        "P02/I01/S01/C01",
        0,
        "interrupted open",
    )
    .await;
    assert!(
        with_interruption(
            MutationClassification::LifecycleParentReauthoringOpened,
            InterruptionPoint::BeforeCommit,
            store.open_parent_reauthoring(open.clone()),
        )
        .await
        .is_err()
    );
    assert!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        with_interruption(
            MutationClassification::LifecycleParentReauthoringOpened,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
            store.open_parent_reauthoring(open.clone()),
        )
        .await
        .is_err()
    );
    let recovered = store.open_parent_reauthoring(open).await.unwrap();
    let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    store.rebuild_projections().await.unwrap();
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        before
    );
    assert_eq!(recovered.generation().get(), 1);

    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-reauthoring-restart-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (persistent, workspace, project, repository) =
        lifecycle_store_isolated(&database_path).await;
    complete_project(&persistent, &workspace, &project, &repository).await;
    let open = command(
        &persistent,
        workspace,
        &repository,
        "P02/I01/S01/C01",
        0,
        "restart",
    )
    .await;
    persistent.open_parent_reauthoring(open).await.unwrap();
    let persisted =
        parent_reauthoring_storage::projection_bytes_from_database(&persistent.database)
            .await
            .unwrap();
    drop(persistent);
    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("exact-v7 restart");
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        persisted
    );
    let connection = reopened.database.connect().unwrap();
    connection
        .sql_execute_batch(
            "DROP TRIGGER coordination_parent_reauthoring_receipts_no_update;
             UPDATE coordination_parent_reauthoring_receipts
             SET result_json = '{\"generation\":999}';
             CREATE TRIGGER coordination_parent_reauthoring_receipts_no_update
             BEFORE UPDATE ON coordination_parent_reauthoring_receipts
             BEGIN
                 SELECT RAISE(ABORT, 'coordination parent reauthoring receipts are immutable');
             END;",
        )
        .await
        .unwrap();
    drop(connection);
    drop(reopened);
    let error = CoordinationStore::open_isolated(&database_path)
        .await
        .expect_err("corrupt parent receipt must fail exact-v7 startup");
    assert!(
        error
            .to_string()
            .contains("parent reauthoring ledger is corrupt"),
        "unexpected startup failure: {error}"
    );
    drop(repository);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn open_replay_rejects_identity_completion_stage_action_and_receipt_drift() {
    for corruption in ["identity", "completion", "stage", "action", "receipt"] {
        let (store, workspace, _project, repository) = completed_fixture().await;
        let open = command(
            &store,
            workspace,
            &repository,
            "P02/I01/S01/C01",
            0,
            corruption,
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        let connection = store.database.connect().unwrap();
        if corruption == "receipt" {
            connection
                .sql_execute_batch(
                    "DROP TRIGGER coordination_parent_reauthoring_receipts_no_update;
                     UPDATE coordination_parent_reauthoring_receipts
                     SET result_json = '{\"generation\":999}';",
                )
                .await
                .unwrap();
        } else {
            let mut rows = connection
                .sql_query(
                    "SELECT payload_json FROM coordination_role_events
                     WHERE command_kind = 'parent_reauthoring_opened' LIMIT 1",
                    Vec::<turso::Value>::new(),
                )
                .await
                .unwrap();
            let mut payload = serde_json::from_str::<serde_json::Value>(
                &rows
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .get::<String>(0)
                    .unwrap(),
            )
            .unwrap();
            match corruption {
                "identity" => {
                    payload["opening"]["session"]["parent_entity_id"] =
                        uuid::Uuid::now_v7().to_string().into();
                }
                "completion" => {
                    payload["opening"]["session"]["completion_basis"]["snapshot_digest"] =
                        format!("sha256:{}", "f".repeat(64)).into();
                }
                "stage" => {
                    payload["opening"]["session"]["interrupted_stage"] = "implementation".into();
                }
                "action" => {
                    payload["opening"]["author_action"]["action_id"] =
                        uuid::Uuid::now_v7().to_string().into();
                }
                _ => unreachable!(),
            }
            connection
                .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
                .await
                .unwrap();
            connection
                .sql_execute(
                    "UPDATE coordination_role_events SET payload_json = ?
                     WHERE command_kind = 'parent_reauthoring_opened'",
                    vec![turso::Value::Text(payload.to_string())],
                )
                .await
                .unwrap();
        }
        let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();
        assert!(
            store.rebuild_projections().await.is_err(),
            "{corruption} drift must fail closed"
        );
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap(),
            before,
            "{corruption} drift must not partially rebuild"
        );
    }
}
