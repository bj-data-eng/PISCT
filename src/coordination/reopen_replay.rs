use std::{fs, path::PathBuf};

use turso::Value;

use super::{
    bootstrap_tests::{child_entry, project_entry, strict_packet},
    direct_reopen_storage::{self, DirectReopenReceiptLookup},
    domain::{
        CanonicalRepositoryRoot, WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey,
    },
    reopen_contracts::{
        InvalidatedReview, NormalizedReopenCommand, OpenedReconciliation, ReseededAction,
        SelectiveReopenClosure, StoredReopenReceipt,
    },
    role::direct_reopen_contract::CoordinatorReopenRequest,
    sha256,
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

#[tokio::test]
async fn direct_reopen_replays_exact_receipt_and_closure() {
    let family = TestDatabaseFamily::new("exact-replay");
    let store = CoordinationStore::open_isolated(&family.database)
        .await
        .expect("current exact family");
    let (workspace, repository) = import_workspace(&store, "exact-replay").await;
    let receipt = fixture_receipt(&store, &workspace, &repository, "exact", 7).await;
    let live = store
        .persist_direct_reopen_receipt(&workspace, receipt.clone())
        .await
        .expect("direct reopen receipt persists");
    assert_eq!(
        serde_json::to_vec(&live).expect("live receipt bytes"),
        serde_json::to_vec(&receipt).expect("expected receipt bytes")
    );
    let retried = store
        .persist_direct_reopen_receipt(&workspace, receipt.clone())
        .await
        .expect("exact retry returns historical receipt");
    assert_eq!(
        serde_json::to_vec(&retried).expect("retry receipt bytes"),
        serde_json::to_vec(&receipt).expect("original receipt bytes")
    );
    let before = projection_bytes(&store).await;
    let authority_count = table_count(&store, "coordination_role_events", &workspace).await;
    assert_eq!(authority_count, 1, "exact retry appended no role event");
    drop(store);

    let reopened = CoordinationStore::open_isolated(&family.database)
        .await
        .expect("direct reopen authority validates on restart");
    assert_eq!(projection_bytes(&reopened).await, before);
    let connection = reopened
        .database
        .connect()
        .expect("receipt lookup connection");
    let historical = direct_reopen_storage::exact_receipt(
        &connection,
        &DirectReopenReceiptLookup::for_receipt(&receipt),
    )
    .await
    .expect("historical receipt validates independently")
    .expect("historical receipt exists");
    assert_eq!(
        serde_json::to_vec(&historical).expect("historical receipt bytes"),
        serde_json::to_vec(&receipt).expect("expected historical bytes")
    );
    drop(connection);
    reopened
        .rebuild_projections()
        .await
        .expect("direct reopen projection rebuilds from the lifecycle ledger");
    assert_eq!(projection_bytes(&reopened).await, before);
    assert_eq!(
        table_count(&reopened, "coordination_role_events", &workspace).await,
        authority_count,
        "rebuild preserves append-only authority"
    );
}

#[tokio::test]
async fn direct_reopen_rejects_missing_extra_or_divergent_authority() {
    for corruption in ["missing", "extra", "divergent"] {
        let family = TestDatabaseFamily::new(corruption);
        let store = CoordinationStore::open_isolated(&family.database)
            .await
            .expect("current exact family");
        let (workspace, repository) = import_workspace(&store, corruption).await;
        let receipt = fixture_receipt(&store, &workspace, &repository, corruption, 2).await;
        store
            .persist_direct_reopen_receipt(&workspace, receipt.clone())
            .await
            .expect("direct reopen receipt persists");
        corrupt_authority(&store, &workspace, &repository, &receipt, corruption).await;
        drop(store);

        let error = CoordinationStore::open_isolated(&family.database)
            .await
            .expect_err("malformed direct reopen authority must fail before a store is published");
        assert!(
            matches!(error, CoordinationStoreError::DatabaseFamily(_)),
            "unexpected {corruption} authority error: {error}"
        );
    }

    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("current exact family");
    let (workspace, repository) = import_workspace(&store, "projection-divergence").await;
    let receipt = fixture_receipt(&store, &workspace, &repository, "projection", 2).await;
    store
        .persist_direct_reopen_receipt(&workspace, receipt)
        .await
        .expect("direct reopen receipt persists");
    let connection = store
        .database
        .connect()
        .expect("projection corruption connection");
    connection
        .sql_execute(
            "DELETE FROM coordination_direct_reopen_review_projection
             WHERE workspace_id = ? AND ordinal = 1",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("remove one derived review row");
    drop(connection);
    let rebuild_error = store
        .rebuild_projections()
        .await
        .expect_err("projection disagreement must fail before rebuild mutation");
    assert!(
        matches!(
            rebuild_error,
            CoordinationStoreError::CorruptLedger { ref reason, .. }
                if reason.contains("direct reopen authority and projection differ")
        ),
        "unexpected projection disagreement: {rebuild_error}"
    );
}

#[tokio::test]
async fn direct_reopen_purge_is_atomic_and_workspace_isolated() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("current exact family");
    let (first, first_repository) = import_workspace(&store, "purge-first").await;
    let (second, second_repository) = import_workspace(&store, "purge-second").await;
    let first_receipt = fixture_receipt(&store, &first, &first_repository, "first", 3).await;
    let second_receipt = fixture_receipt(&store, &second, &second_repository, "second", 5).await;
    store
        .persist_direct_reopen_receipt(&first, first_receipt)
        .await
        .expect("first workspace receipt");
    store
        .persist_direct_reopen_receipt(&second, second_receipt)
        .await
        .expect("second workspace receipt");
    let before = direct_counts(&store, &first).await;
    let second_before = direct_counts(&store, &second).await;

    let interrupted = with_interruption(
        MutationClassification::LifecyclePurgeWorkspace,
        InterruptionPoint::BeforeCommit,
        store.purge_workspace(&first),
    )
    .await;
    assert!(interrupted.is_err(), "purge interruption is observable");
    assert_eq!(direct_counts(&store, &first).await, before);
    assert_eq!(direct_counts(&store, &second).await, second_before);

    store
        .purge_workspace(&first)
        .await
        .expect("whole-workspace purge commits");
    assert_eq!(direct_counts(&store, &first).await, [0; 7]);
    assert_eq!(direct_counts(&store, &second).await, second_before);
    direct_reopen_storage::validate_read_only(
        &store
            .database
            .connect()
            .expect("post-purge validation connection"),
    )
    .await
    .expect("remaining workspace authority and projection agree");
}

async fn fixture_receipt(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    repository: &CanonicalRepositoryRoot,
    label: &str,
    retained_siblings: u64,
) -> StoredReopenReceipt {
    let command = NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
        path: "P09/I01/S01/C01/T01".to_owned(),
        expected_generation: 1,
        reason: format!("Reuse task {label}"),
    })
    .expect("normalized reopen command");
    let paths = ["P09", "P09/I01", "P09/I01/S01/C01", "P09/I01/S01/C01/T01"];
    let invalidated = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            InvalidatedReview::new(
                path,
                u64::try_from(index + 1).expect("generation"),
                &format!("review-{label}-{index}"),
                Some(&format!("receipt-{label}-{index}")),
            )
            .expect("invalidated review")
        })
        .collect::<Vec<_>>();
    let reseeded = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            ReseededAction::new(
                path,
                u64::try_from(index + 2).expect("generation"),
                &format!("reseed-{label}-{index}"),
                vec![format!("prerequisite-{label}-{index}")],
            )
            .expect("reseeded action")
        })
        .collect::<Vec<_>>();
    let closure = SelectiveReopenClosure::close(
        &command,
        2,
        store
            .workspace_cursor(workspace)
            .await
            .expect("workspace cursor"),
        vec![
            OpenedReconciliation::new("P09", 1).expect("project reconciliation"),
            OpenedReconciliation::new("P09/I01", 1).expect("initiative reconciliation"),
            OpenedReconciliation::new("P09/I01/S01/C01", 1).expect("cycle reconciliation"),
        ],
        invalidated,
        reseeded,
        retained_siblings,
    )
    .expect("selective reopen closure");
    let incarnation = workspace_incarnation(store, workspace).await;
    let provenance = WorkspaceProvenanceKey::for_repository(repository);
    StoredReopenReceipt::bind(
        &format!("direct-reopen-{label}"),
        provenance.clone(),
        provenance,
        incarnation,
        command,
        closure,
    )
    .expect("stored reopen receipt")
}

async fn import_workspace(
    store: &CoordinationStore,
    label: &str,
) -> (WorkspaceId, CanonicalRepositoryRoot) {
    let repository = CanonicalRepositoryRoot::normalize(format!("/test/repositories/{label}"))
        .expect("canonical repository");
    let workspace = store
        .import_test_packet(
            strict_packet(
                "P09",
                vec![
                    project_entry("P09"),
                    child_entry("P09/I01", "Initiative"),
                    child_entry("P09/I01/S01", "Sequence"),
                    child_entry("P09/I01/S01/C01", "Cycle"),
                    child_entry("P09/I01/S01/C01/T01", "Task"),
                ],
                vec![
                    ("P01", "archived"),
                    ("P02", "archived"),
                    ("P03", "archived"),
                    ("P04", "archived"),
                    ("P05", "archived"),
                    ("P06", "archived"),
                    ("P07", "archived"),
                    ("P08", "archived"),
                ],
            ),
            repository.clone(),
        )
        .await
        .expect("workspace import");
    (workspace, repository)
}

async fn workspace_incarnation(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
) -> WorkspaceIncarnationId {
    let connection = store.database.connect().expect("incarnation connection");
    let mut rows = connection
        .sql_query(
            "SELECT incarnation FROM coordination_workspace_runtime WHERE workspace_id = ?",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("incarnation query");
    WorkspaceIncarnationId::parse(
        rows.next()
            .await
            .expect("incarnation row")
            .expect("workspace incarnation")
            .get::<String>(0)
            .expect("incarnation text"),
    )
    .expect("canonical incarnation")
}

async fn projection_bytes(store: &CoordinationStore) -> Vec<u8> {
    direct_reopen_storage::projection_bytes(
        &store.database.connect().expect("projection connection"),
    )
    .await
    .expect("direct reopen projection bytes")
}

async fn table_count(store: &CoordinationStore, table: &str, workspace: &WorkspaceId) -> u64 {
    let connection = store.database.connect().expect("table count connection");
    let mut rows = connection
        .sql_query(
            format!("SELECT COUNT(*) FROM {table} WHERE workspace_id = ?"),
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("table count query");
    u64::try_from(
        rows.next()
            .await
            .expect("table count row")
            .expect("table count")
            .get::<i64>(0)
            .expect("table count value"),
    )
    .expect("nonnegative table count")
}

async fn direct_counts(store: &CoordinationStore, workspace: &WorkspaceId) -> [u64; 7] {
    let mut counts = Vec::new();
    for table in [
        "coordination_role_events",
        "coordination_direct_reopen_receipt_projection",
        "coordination_direct_reopen_document_projection",
        "coordination_direct_reopen_review_projection",
        "coordination_direct_reopen_action_projection",
        "coordination_direct_reopen_action_prerequisite_projection",
        "coordination_direct_reopen_currentness_projection",
    ] {
        counts.push(table_count(store, table, workspace).await);
    }
    counts.try_into().expect("closed direct reopen census")
}

async fn corrupt_authority(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    repository: &CanonicalRepositoryRoot,
    receipt: &StoredReopenReceipt,
    corruption: &str,
) {
    let connection = store.database.connect().expect("corruption connection");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("drop append-only update trigger");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_delete;")
        .await
        .expect("drop append-only delete trigger");
    match corruption {
        "missing" => {
            connection
                .sql_execute(
                    "DELETE FROM coordination_role_events
                     WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .expect("remove authority event");
        }
        "extra" => {
            let extra = fixture_receipt(store, workspace, repository, "extra-authority", 2).await;
            let lookup = DirectReopenReceiptLookup::for_receipt(&extra);
            let command_json = serde_json::to_string(&lookup).expect("extra command JSON");
            let payload_json = serde_json::to_string(&serde_json::json!({
                "event": "direct_reopened",
                "receipt": extra,
            }))
            .expect("extra payload JSON");
            let mut rows = connection
                .sql_query(
                    "SELECT historical_allocation_cursor, historical_allocation_source,
                            historical_allocation_event_sequence
                     FROM coordination_role_events WHERE workspace_id = ? LIMIT 1",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .expect("historical allocation query");
            let row = rows
                .next()
                .await
                .expect("historical allocation row")
                .expect("historical allocation authority");
            connection
                .sql_execute(
                    "INSERT INTO coordination_role_events (
                        sequence, event_id, workspace_sequence, workspace_id,
                        historical_allocation_cursor, historical_allocation_source,
                        historical_allocation_event_sequence, command_digest, command_kind,
                        subject_path, command_json, payload_json
                     ) VALUES (
                        (SELECT MAX(sequence) + 1 FROM coordination_role_events), ?,
                        (SELECT MAX(workspace_sequence) + 1 FROM coordination_role_events
                         WHERE workspace_id = ?), ?, ?, ?, ?, ?, 'direct_reopened',
                        'P09/I01/S01/C01/T01', ?, ?
                     )",
                    vec![
                        Value::Text(uuid::Uuid::now_v7().to_string()),
                        Value::Text(workspace.to_string()),
                        Value::Text(workspace.to_string()),
                        Value::Integer(row.get::<i64>(0).expect("allocation cursor")),
                        Value::Text(row.get::<String>(1).expect("allocation source")),
                        Value::Integer(row.get::<i64>(2).expect("allocation sequence")),
                        Value::Text(sha256::digest_hex(command_json.as_bytes())),
                        Value::Text(command_json),
                        Value::Text(payload_json),
                    ],
                )
                .await
                .expect("insert extra authority event");
        }
        "divergent" => {
            let divergent = fixture_receipt(store, workspace, repository, "divergent", 9).await;
            let payload_json = serde_json::to_string(&serde_json::json!({
                "event": "direct_reopened",
                "receipt": divergent,
            }))
            .expect("divergent payload JSON");
            connection
                .sql_execute(
                    "UPDATE coordination_role_events SET payload_json = ?
                     WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
                    vec![
                        Value::Text(payload_json),
                        Value::Text(workspace.to_string()),
                    ],
                )
                .await
                .expect("diverge authority payload");
        }
        _ => unreachable!("closed corruption cases"),
    }
    let _ = receipt;
}

struct TestDatabaseFamily {
    database: PathBuf,
}

impl TestDatabaseFamily {
    fn new(label: &str) -> Self {
        Self {
            database: std::env::temp_dir().join(format!(
                "surgeist-agent-direct-reopen-{label}-{}.db",
                uuid::Uuid::now_v7()
            )),
        }
    }
}

impl Drop for TestDatabaseFamily {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.database.as_os_str().to_os_string();
            path.push(suffix);
            let _ = fs::remove_file(PathBuf::from(path));
        }
    }
}
