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
    role::{AssignmentStateInput, direct_reopen_contract::CoordinatorReopenRequest},
    role_tests::{
        PolicyRepository, accept_initial_imported_planning, complete_project,
        lifecycle_store_isolated_with_task_count,
    },
    sha256,
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
    workflow::{InvalidationClass, active_workflow},
};

#[tokio::test]
async fn fabricated_direct_reopen_receipt_is_rejected_without_mutation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("current exact family");
    let (workspace, repository) = import_workspace(&store, "fabricated-authority").await;
    let receipt = fixture_receipt(&store, &workspace, &repository, "fabricated", 7).await;
    let before = direct_counts(&store, &workspace).await;

    let error = store
        .persist_direct_reopen_receipt(&workspace, receipt)
        .await
        .expect_err("self-consistent receipt without C05 closure authority must fail");

    assert!(
        error.to_string().contains("historical closure authority"),
        "unexpected fabricated receipt error: {error}"
    );
    assert_eq!(direct_counts(&store, &workspace).await, before);
}

#[tokio::test]
async fn direct_reopen_replays_exact_receipt_and_closure() {
    let family = TestDatabaseFamily::new("exact-replay");
    let (store, workspace, _repository) = complete_workspace(&family.database).await;
    let receipt = coherent_fixture_receipt(&store, &workspace, "exact").await;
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
    assert_eq!(
        direct_event_count(&store, &workspace).await,
        1,
        "exact retry appended no direct reopen event"
    );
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
        let (store, workspace, _repository) = complete_workspace(&family.database).await;
        let receipt = coherent_fixture_receipt(&store, &workspace, corruption).await;
        store
            .persist_direct_reopen_receipt(&workspace, receipt.clone())
            .await
            .expect("direct reopen receipt persists");
        corrupt_authority(&store, &workspace, &receipt, corruption).await;
        drop(store);

        let error = CoordinationStore::open_isolated(&family.database)
            .await
            .expect_err("malformed direct reopen authority must fail before a store is published");
        assert!(
            matches!(error, CoordinationStoreError::DatabaseFamily(_)),
            "unexpected {corruption} authority error: {error}"
        );
    }

    let family = TestDatabaseFamily::new("projection-divergence");
    let (store, workspace, _repository) = complete_workspace(&family.database).await;
    let receipt = coherent_fixture_receipt(&store, &workspace, "projection").await;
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
async fn direct_reopen_rejects_historical_action_substitution_on_rebuild_and_startup_without_mutation()
 {
    let family = TestDatabaseFamily::new("historical-action-substitution");
    let (store, workspace, _repository) = complete_workspace(&family.database).await;
    let receipt = coherent_fixture_receipt(&store, &workspace, "historical-substitution").await;
    store
        .persist_direct_reopen_receipt(&workspace, receipt.clone())
        .await
        .expect("coherent direct reopen receipt");
    let before = projection_bytes(&store).await;
    let connection = store.database.connect().expect("substitution connection");
    connection
        .sql_execute(
            "UPDATE coordination_action_projection SET state = 'returned'
             WHERE workspace_id = ? AND action_id = ?",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(receipt.result().invalidated_reviews[0].action_id.clone()),
            ],
        )
        .await
        .expect("substitute historical action state");
    drop(connection);

    let error = store
        .rebuild_projections()
        .await
        .expect_err("historical action substitution must reject rebuild");
    assert!(
        error.to_string().contains("historical closure authority"),
        "unexpected historical substitution error: {error}"
    );
    assert_eq!(projection_bytes(&store).await, before);
    drop(store);

    CoordinationStore::open_isolated(&family.database)
        .await
        .expect_err("historical action substitution must reject startup");
}

#[tokio::test]
async fn direct_reopen_lookup_uses_exact_authority_index_and_rejects_key_collision() {
    let family = TestDatabaseFamily::new("lookup-index");
    let (store, workspace, _repository) = complete_workspace(&family.database).await;
    let receipt = coherent_fixture_receipt(&store, &workspace, "lookup-index").await;
    store
        .persist_direct_reopen_receipt(&workspace, receipt)
        .await
        .expect("coherent direct reopen receipt");
    let connection = store.database.connect().expect("lookup plan connection");
    let mut plan = connection
        .sql_query(
            "EXPLAIN QUERY PLAN
             SELECT event_sequence, event_id, workspace_id
             FROM coordination_direct_reopen_receipt_projection
             WHERE actor_workspace = ? AND target_workspace = ?
               AND target_incarnation = ? AND command_digest = ?",
            vec![
                Value::Text("actor".into()),
                Value::Text("target".into()),
                Value::Text("incarnation".into()),
                Value::Text("digest".into()),
            ],
        )
        .await
        .expect("lookup query plan");
    let mut details = Vec::new();
    while let Some(row) = plan.next().await.expect("query plan row") {
        details.push(row.get::<String>(3).expect("query plan detail"));
    }
    assert!(
        details.iter().any(|detail| {
            detail.contains(
                "SEARCH coordination_direct_reopen_receipt_projection USING INDEX",
            ) && detail.contains(
                "(actor_workspace=? AND target_workspace=? AND target_incarnation=? AND command_digest=?)",
            )
        }),
        "exact receipt lookup did not use its authority index: {details:?}"
    );

    let before = table_count(
        &store,
        "coordination_direct_reopen_receipt_projection",
        &workspace,
    )
    .await;
    connection
        .sql_execute(
            "INSERT INTO coordination_direct_reopen_receipt_projection (
                workspace_id, receipt_id, actor_workspace, target_workspace,
                target_incarnation, command_digest, command_json, result_digest,
                result_json, event_id, event_sequence, workspace_sequence,
                retained_sibling_receipt_count
             )
             SELECT 'collision-workspace', 'collision-receipt', actor_workspace,
                    target_workspace, target_incarnation, command_digest,
                    command_json, result_digest, result_json, 'collision-event',
                    event_sequence + 1, workspace_sequence + 1,
                    retained_sibling_receipt_count
             FROM coordination_direct_reopen_receipt_projection
             WHERE workspace_id = ?",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect_err("complete authority-key collision must be rejected");
    assert_eq!(
        table_count(
            &store,
            "coordination_direct_reopen_receipt_projection",
            &workspace,
        )
        .await,
        before
    );
}

#[tokio::test]
async fn direct_reopen_purge_is_atomic_and_workspace_isolated() {
    let family = TestDatabaseFamily::new("purge");
    let (store, first, _repository) = complete_workspace(&family.database).await;
    let (second, _) = import_workspace(&store, "purge-second").await;
    let first_receipt = coherent_fixture_receipt(&store, &first, "first").await;
    store
        .persist_direct_reopen_receipt(&first, first_receipt)
        .await
        .expect("first workspace receipt");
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

async fn complete_workspace(
    database: &std::path::Path,
) -> (CoordinationStore, WorkspaceId, PolicyRepository) {
    let (store, workspace, project, repository) =
        lifecycle_store_isolated_with_task_count(database, 2).await;
    accept_initial_imported_planning(&store, &workspace, &project, &repository).await;
    complete_project(&store, &workspace, &project, &repository).await;
    (store, workspace, repository)
}

async fn coherent_fixture_receipt(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    label: &str,
) -> StoredReopenReceipt {
    let connection = store
        .database
        .connect()
        .expect("closure authority connection");
    let selected_path = "P02/I01/S01/C01/T01";
    let selected_generation = accepted_generation(&connection, workspace, selected_path).await;
    let command = NormalizedReopenCommand::normalize(CoordinatorReopenRequest {
        path: selected_path.to_owned(),
        expected_generation: selected_generation,
        reason: format!("Reuse task {label}"),
    })
    .expect("normalized reopen command");
    let mut opened = Vec::new();
    for path in ["P02", "P02/I01", "P02/I01/S01/C01"] {
        opened.push(
            OpenedReconciliation::new(
                path,
                accepted_generation(&connection, workspace, path).await,
            )
            .expect("opened reconciliation"),
        );
    }

    let affected_paths =
        serde_json::to_string(&["P02", "P02/I01", "P02/I01/S01/C01", selected_path])
            .expect("affected paths");
    let affected_stages = active_workflow()
        .expect("active workflow")
        .stages()
        .iter()
        .filter(|stage| {
            !matches!(
                stage.invalidation_class,
                InvalidationClass::None | InvalidationClass::Planning
            )
        })
        .map(|stage| stage.stage().as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let mut rows = connection
        .sql_query(
            "SELECT action.target_path, action.generation, action.action_id,
                    action.state, receipt.receipt_id, action.lifecycle_stage,
                    action.action_kind,
                    (SELECT MAX(other.generation)
                     FROM coordination_action_projection AS other
                     WHERE other.workspace_id = action.workspace_id
                       AND other.target_path = action.target_path
                       AND other.action_kind = action.action_kind)
             FROM coordination_action_projection AS action
             LEFT JOIN coordination_review_receipt_projection AS receipt
               ON receipt.workspace_id = action.workspace_id
              AND receipt.action_id = action.action_id
              AND receipt.disposition = 'accepted' AND receipt.current = 1
             WHERE action.workspace_id = ? AND action.invalidated_sequence IS NULL
               AND action.target_path IN (SELECT value FROM json_each(?))
             ORDER BY action.target_path, action.generation, action.action_id",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(affected_paths.clone()),
            ],
        )
        .await
        .expect("affected action query");
    let mut invalidated = Vec::new();
    let mut reseeded = Vec::new();
    let mut reserved_generations = std::collections::BTreeMap::new();
    let mut index = 0_u64;
    while let Some(row) = rows.next().await.expect("affected action row") {
        let lifecycle_stage = row.get::<String>(5).expect("action lifecycle stage");
        if !affected_stages.contains(lifecycle_stage.as_str()) {
            continue;
        }
        index += 1;
        let path = row.get::<String>(0).expect("action path");
        let generation = u64::try_from(row.get::<i64>(1).expect("action generation"))
            .expect("positive action generation");
        let action_id = row.get::<String>(2).expect("action ID");
        assert_eq!(row.get::<String>(3).expect("action state"), "accepted");
        invalidated.push(
            InvalidatedReview::with_state(
                &path,
                generation,
                &action_id,
                row.get::<Option<String>>(4)
                    .expect("optional review receipt")
                    .as_deref(),
                AssignmentStateInput::Accepted,
            )
            .expect("invalidated action"),
        );
        let action_kind = row.get::<String>(6).expect("action kind");
        let generation_key = (path.clone(), action_kind);
        let replacement_generation =
            if let Some(previous) = reserved_generations.get(&generation_key) {
                previous + 1
            } else {
                u64::try_from(row.get::<i64>(7).expect("maximum action generation"))
                    .expect("positive maximum action generation")
                    + 1
            };
        reserved_generations.insert(generation_key, replacement_generation);
        reseeded.push(
            ReseededAction::new(
                &path,
                replacement_generation,
                &format!("reseed-{label}-{index}"),
                Vec::new(),
            )
            .expect("reseeded action"),
        );
    }
    let mut retained_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND disposition = 'accepted' AND current = 1
               AND review_path NOT IN (SELECT value FROM json_each(?))",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(affected_paths),
            ],
        )
        .await
        .expect("retained sibling query");
    let retained = u64::try_from(
        retained_rows
            .next()
            .await
            .expect("retained sibling row")
            .expect("retained sibling count")
            .get::<i64>(0)
            .expect("retained sibling value"),
    )
    .expect("nonnegative retained siblings");
    let closure = SelectiveReopenClosure::close(
        &command,
        selected_generation + 1,
        store
            .workspace_cursor(workspace)
            .await
            .expect("workspace cursor"),
        opened,
        invalidated,
        reseeded,
        retained,
    )
    .expect("selective reopen closure");
    let provenance = workspace_provenance(store, workspace).await;
    StoredReopenReceipt::bind(
        &format!("direct-reopen-{label}"),
        provenance.clone(),
        provenance,
        workspace_incarnation(store, workspace).await,
        command,
        closure,
    )
    .expect("stored reopen receipt")
}

async fn accepted_generation(
    connection: &turso::Connection,
    workspace: &WorkspaceId,
    path: &str,
) -> u64 {
    let mut rows = connection
        .sql_query(
            "SELECT MAX(review_generation) FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND review_path = ?
               AND disposition = 'accepted' AND current = 1",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("accepted generation query");
    u64::try_from(
        rows.next()
            .await
            .expect("accepted generation row")
            .expect("accepted generation aggregate")
            .get::<i64>(0)
            .expect("accepted generation"),
    )
    .expect("positive accepted generation")
}

async fn workspace_provenance(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
) -> WorkspaceProvenanceKey {
    let connection = store.database.connect().expect("provenance connection");
    let mut rows = connection
        .sql_query(
            "SELECT provenance_key FROM coordination_workspace_runtime WHERE workspace_id = ?",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("provenance query");
    WorkspaceProvenanceKey::parse(
        rows.next()
            .await
            .expect("provenance row")
            .expect("workspace provenance")
            .get::<String>(0)
            .expect("provenance text"),
    )
    .expect("canonical provenance")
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

async fn direct_event_count(store: &CoordinationStore, workspace: &WorkspaceId) -> u64 {
    let connection = store
        .database
        .connect()
        .expect("direct event count connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'direct_reopened'",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("direct event count query");
    u64::try_from(
        rows.next()
            .await
            .expect("direct event count row")
            .expect("direct event count")
            .get::<i64>(0)
            .expect("direct event count value"),
    )
    .expect("nonnegative direct event count")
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
            let repository = workspace_repository(store, workspace).await;
            let extra = fixture_receipt(store, workspace, &repository, "extra-authority", 2).await;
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
            let repository = workspace_repository(store, workspace).await;
            let divergent = fixture_receipt(store, workspace, &repository, "divergent", 9).await;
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

async fn workspace_repository(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
) -> CanonicalRepositoryRoot {
    let connection = store.database.connect().expect("repository connection");
    let mut rows = connection
        .sql_query(
            "SELECT canonical_repository FROM coordination_workspace_runtime
             WHERE workspace_id = ?",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("repository query");
    CanonicalRepositoryRoot::normalize(
        rows.next()
            .await
            .expect("repository row")
            .expect("workspace repository")
            .get::<String>(0)
            .expect("repository text"),
    )
    .expect("canonical repository")
}

struct TestDatabaseFamily {
    database: PathBuf,
}

impl TestDatabaseFamily {
    fn new(label: &str) -> Self {
        Self {
            database: std::env::temp_dir().join(format!(
                "pisct-direct-reopen-{label}-{}.db",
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
