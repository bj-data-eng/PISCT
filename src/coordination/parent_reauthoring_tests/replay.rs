use crate::coordination::{
    parent_reauthoring_storage,
    parent_reauthoring_tests::opening::{command, complete_project, completed_fixture},
    role_tests::lifecycle_store_isolated,
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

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
