use std::{fs, path::PathBuf};

use turso::Value;

use super::{
    bootstrap_tests::{child_entry, project_entry, strict_packet},
    domain::{AssignmentId, CanonicalRepositoryRoot, GitOperationId, WorkspaceId},
    git_publication::{PublicationTarget, RemoteName},
    path::HierarchyPath,
    role::{SequenceEditInput, SequenceEditResult},
    sequence::{AuthoredSequenceEdits, NormalizedSequenceEdits},
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::StoreSql as _,
};

#[tokio::test]
async fn rebuild_restores_publication_projection_before_role_replay() {
    use crate::coordination::transaction_boundary::{
        InterruptionPoint, MutationClassification, with_interruption,
    };

    let family = TestDatabaseFamily::new("publication-before-role");
    let store = CoordinationStore::open_isolated(&family.database)
        .await
        .unwrap();
    let (workspace, sequence) = import_sequence(&store, "P09", "publication-before-role").await;
    author_graph(&store, &workspace, &sequence).await;
    let connection = store.database.connect().unwrap();
    let operation_id = GitOperationId::generate().to_string();
    let prepared_digest = digest('1');
    let snapshot_digest = digest('2');
    let expected_head = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let target_json = serde_json::to_string(
        &PublicationTarget::push(RemoteName::new("origin").unwrap(), "refs/heads/main").unwrap(),
    )
    .unwrap();
    connection
        .sql_execute(
            "INSERT INTO coordination_git_operations (
                operation_id, workspace_id, assignment_id, project_path,
                operation_kind, state, prepared_digest, expected_head,
                resulting_commit, worktree_root, git_directory, head_reference,
                snapshot_digest, project_folder, target_json, external_before, failure
             ) VALUES (?, ?, ?, 'P09', 'publication', 'recorded', ?, ?, ?,
                       '/repo', '/repo/.git', 'refs/heads/main', ?, NULL, ?, NULL, NULL)",
            vec![
                Value::Text(operation_id.clone()),
                Value::Text(workspace.to_string()),
                Value::Text(AssignmentId::generate().to_string()),
                Value::Text(prepared_digest.clone()),
                Value::Text(expected_head.into()),
                Value::Text(expected_head.into()),
                Value::Text(snapshot_digest.clone()),
                Value::Text(target_json.clone()),
            ],
        )
        .await
        .unwrap();
    connection
        .sql_execute(
            "INSERT INTO coordination_publication_attestations (
                attestation_digest, operation_id, project_path, publication_kind,
                target_json, snapshot_digest, expected_head,
                prepared_operation_digest, state
             ) VALUES (?, ?, 'P09', 'push', ?, ?, ?, ?, 'consumed')",
            vec![
                Value::Text(digest('3')),
                Value::Text(operation_id.clone()),
                Value::Text(target_json),
                Value::Text(snapshot_digest),
                Value::Text(expected_head.into()),
                Value::Text(prepared_digest),
            ],
        )
        .await
        .unwrap();
    crate::coordination::git_journal::append_checkpoint(
        &connection,
        &operation_id,
        &workspace,
        &sequence,
        "publication_recorded",
    )
    .await
    .unwrap();
    drop(connection);

    let expected_sequence = sequence_projection_bytes(&store).await;
    let expected_git = store
        .git_projection_snapshot()
        .await
        .unwrap()
        .canonical_bytes()
        .unwrap();
    drop(store);
    let store = CoordinationStore::open_isolated(&family.database)
        .await
        .expect("publication projection reopens before full rebuild");
    assert_eq!(sequence_projection_bytes(&store).await, expected_sequence);
    assert_eq!(
        store
            .git_projection_snapshot()
            .await
            .unwrap()
            .canonical_bytes()
            .unwrap(),
        expected_git
    );

    let connection = store.database.connect().unwrap();
    connection
        .sql_execute_batch(&format!(
            "CREATE TRIGGER test_publication_precedes_role_replay
             BEFORE INSERT ON coordination_role_projection_metadata
             WHEN NOT EXISTS (
                 SELECT 1 FROM coordination_publication_attestations
                 WHERE operation_id = '{operation_id}' AND state = 'consumed'
             )
             BEGIN
                 SELECT RAISE(ABORT, 'publication projection missing during role replay');
             END;"
        ))
        .await
        .unwrap();
    drop(connection);
    store
        .rebuild_projections()
        .await
        .expect("publication basis is available during role replay");
    assert_eq!(sequence_projection_bytes(&store).await, expected_sequence);
    assert_eq!(
        store
            .git_projection_snapshot()
            .await
            .unwrap()
            .canonical_bytes()
            .unwrap(),
        expected_git
    );

    let interrupted = with_interruption(
        MutationClassification::RebuildProjections,
        InterruptionPoint::BeforeCommit,
        store.rebuild_projections(),
    )
    .await;
    assert!(interrupted.is_err());
    assert_eq!(sequence_projection_bytes(&store).await, expected_sequence);
    assert_eq!(
        store
            .git_projection_snapshot()
            .await
            .unwrap()
            .canonical_bytes()
            .unwrap(),
        expected_git
    );
}

#[tokio::test]
async fn sequence_ledger_replays_exact_projection() {
    let family = TestDatabaseFamily::new("replay");
    let store = CoordinationStore::open_isolated(&family.database)
        .await
        .unwrap();
    let (workspace, sequence) = import_sequence(&store, "P09", "replay").await;
    let live_results = author_graph_results(&store, &workspace, &sequence).await;
    let receipt_results_before = sequence_receipt_results(&store).await;
    assert_eq!(live_results.len(), receipt_results_before.len());
    for (live, stored) in live_results.iter().zip(&receipt_results_before) {
        assert_eq!(
            serde_json::to_vec(live).unwrap(),
            stored.as_bytes(),
            "live sequence result and persisted canonical receipt bytes differ"
        );
    }
    let before = sequence_projection_bytes(&store).await;
    let allocation_before =
        table_count(&store, "coordination_allocation_history", &workspace).await;
    let cursor_before = store.workspace_cursor(&workspace).await.unwrap();
    let authority_before = table_count(&store, "coordination_sequence_events", &workspace).await;
    let receipts_before = table_count(&store, "coordination_sequence_receipts", &workspace).await;
    drop(store);

    let restarted = CoordinationStore::open_isolated(&family.database)
        .await
        .expect("exact sequence ledger reopens");
    assert_eq!(
        sequence_receipt_results(&restarted).await,
        receipt_results_before
    );
    assert_eq!(sequence_projection_bytes(&restarted).await, before);
    restarted
        .rebuild_projections()
        .await
        .expect("exact sequence ledger rebuilds");
    assert_eq!(
        sequence_receipt_results(&restarted).await,
        receipt_results_before
    );
    assert_eq!(sequence_projection_bytes(&restarted).await, before);
    assert_eq!(
        table_count(&restarted, "coordination_allocation_history", &workspace).await,
        allocation_before,
        "sequence replay must restore the exact allocated cycle history"
    );
    assert_eq!(
        restarted.workspace_cursor(&workspace).await.unwrap(),
        cursor_before,
        "sequence replay must restore the exact workspace allocation cursor"
    );
    assert_eq!(
        table_count(&restarted, "coordination_sequence_events", &workspace).await,
        authority_before
    );
    assert_eq!(
        table_count(&restarted, "coordination_sequence_receipts", &workspace).await,
        receipts_before
    );
}

#[tokio::test]
async fn exact_v12_multi_workspace_equal_section_ids_reopen_and_rebuild_byte_exact() {
    let family = TestDatabaseFamily::new("v12-equal-section-targets");
    let store = CoordinationStore::open_isolated(&family.database)
        .await
        .unwrap();
    let (first_workspace, first_sequence) =
        import_sequence(&store, "P09", "v12-equal-section-targets-first").await;
    let (second_workspace, second_sequence) =
        import_sequence(&store, "P09", "v12-equal-section-targets-second").await;
    let first_section = active_section_id(&store, &first_workspace, "P09").await;
    let second_section = active_section_id(&store, &second_workspace, "P09").await;
    assert_eq!(
        first_section, second_section,
        "the two exact packets must exercise equal workspace-scoped section UUIDs"
    );
    author_graph(&store, &first_workspace, &first_sequence).await;
    author_graph(&store, &second_workspace, &second_sequence).await;

    for workspace in [&first_workspace, &second_workspace] {
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT fact_json FROM coordination_sequence_events
                 WHERE workspace_id = ? AND kind = 'edited' ORDER BY sequence LIMIT 1",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        let fact = serde_json::from_str::<serde_json::Value>(
            &rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap(),
        )
        .unwrap();
        let target = &fact["declarations"][0]["specification_sections"][0];
        assert!(
            target.is_object(),
            "sequence authority retained authored prose"
        );
        for field in [
            "revision_path",
            "section_id",
            "path",
            "document_id",
            "generation",
            "basis_digest",
            "section_digest",
        ] {
            assert!(target.get(field).is_some(), "typed binding omitted {field}");
        }
        assert_eq!(target["section_id"], first_section);
    }

    let planning_before = store.planning_state_bytes().await.unwrap();
    let sequence_before = sequence_projection_bytes(&store).await;
    drop(store);
    let reopened = CoordinationStore::open_isolated(&family.database)
        .await
        .expect("complete exact-v12 multi-workspace ledger reopens");
    assert_eq!(
        reopened.planning_state_bytes().await.unwrap(),
        planning_before
    );
    assert_eq!(sequence_projection_bytes(&reopened).await, sequence_before);
    reopened.rebuild_projections().await.unwrap();
    assert_eq!(
        reopened.planning_state_bytes().await.unwrap(),
        planning_before
    );
    assert_eq!(sequence_projection_bytes(&reopened).await, sequence_before);
}

#[tokio::test]
async fn sequence_rebuild_rejects_corrupt_graph_or_status() {
    for (label, corruption) in [
        (
            "graph",
            "UPDATE coordination_sequence_projection
             SET declarations_json = '[]'",
        ),
        (
            "status",
            "UPDATE coordination_sequence_declaration_projection
             SET status = 'removed' WHERE status = 'declared'",
        ),
    ] {
        let store = CoordinationStore::open_memory_isolated().await.unwrap();
        let (workspace, sequence) = import_sequence(&store, "P09", label).await;
        author_graph(&store, &workspace, &sequence).await;
        let connection = store.database.connect().unwrap();
        connection.sql_execute_batch(corruption).await.unwrap();
        let error = store
            .rebuild_projections()
            .await
            .expect_err("divergent sequence projection must fail closed");
        assert!(
            matches!(
                error,
                CoordinationStoreError::CorruptLedger { ref reason, .. }
                    if reason.contains("sequence authority and projection differ")
            ),
            "unexpected {label} corruption error: {error}"
        );
    }
}

#[tokio::test]
async fn sequence_authority_missing_extra_divergent_and_impossible_order_fail_closed() {
    for corruption in ["missing", "extra", "divergent", "impossible_order"] {
        let store = CoordinationStore::open_memory_isolated().await.unwrap();
        let (workspace, sequence) = import_sequence(&store, "P09", corruption).await;
        author_graph(&store, &workspace, &sequence).await;
        let projection_before = sequence_projection_bytes(&store).await;
        corrupt_authority(&store, &workspace, corruption).await;

        let error = store
            .rebuild_projections()
            .await
            .expect_err("malformed sequence authority must fail closed");
        assert!(
            matches!(error, CoordinationStoreError::CorruptLedger { .. }),
            "unexpected {corruption} error: {error}"
        );
        assert_eq!(
            sequence_projection_bytes(&store).await,
            projection_before,
            "{corruption} authority was repaired into the projection"
        );
    }
}

#[tokio::test]
async fn sequence_purge_removes_authority_projection_and_receipts() {
    let store = CoordinationStore::open_memory_isolated().await.unwrap();
    let (first, first_sequence) = import_sequence(&store, "P09", "purge-first").await;
    let (second, second_sequence) = import_sequence(&store, "P10", "purge-second").await;
    author_graph(&store, &first, &first_sequence).await;
    author_graph(&store, &second, &second_sequence).await;

    store
        .purge_workspace(&first)
        .await
        .expect("workspace purge");

    for table in [
        "coordination_sequence_events",
        "coordination_sequence_receipts",
        "coordination_sequence_projection",
        "coordination_sequence_declaration_projection",
        "coordination_sequence_edge_projection",
        "coordination_sequence_candidate_projection",
    ] {
        assert_eq!(table_count(&store, table, &first).await, 0, "{table}");
    }
    for table in [
        "coordination_sequence_events",
        "coordination_sequence_receipts",
        "coordination_sequence_projection",
        "coordination_sequence_declaration_projection",
        "coordination_sequence_edge_projection",
    ] {
        assert!(
            table_count(&store, table, &second).await > 0,
            "other workspace lost {table}"
        );
    }
}

async fn import_sequence(
    store: &CoordinationStore,
    project: &str,
    label: &str,
) -> (WorkspaceId, HierarchyPath) {
    let sequence = format!("{project}/I01/S01");
    let workspace = store
        .import_test_packet(
            strict_packet(
                project,
                vec![
                    project_entry(project),
                    child_entry(&format!("{project}/I01"), "Initiative"),
                    child_entry(&sequence, "Sequence"),
                ],
                retired_projects(project),
            ),
            CanonicalRepositoryRoot::normalize(format!("/test/sequence-storage/{label}")).unwrap(),
        )
        .await
        .unwrap();
    (workspace, HierarchyPath::parse(&sequence).unwrap())
}

fn retired_projects(project: &str) -> Vec<(&'static str, &'static str)> {
    let number = project
        .strip_prefix('P')
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap();
    const PROJECTS: [&str; 9] = [
        "P01", "P02", "P03", "P04", "P05", "P06", "P07", "P08", "P09",
    ];
    PROJECTS
        .into_iter()
        .take(usize::try_from(number.saturating_sub(1)).unwrap())
        .map(|prior| (prior, "archived"))
        .collect()
}

async fn author_graph(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    sequence: &HierarchyPath,
) {
    let _ = author_graph_results(store, workspace, sequence).await;
}

async fn author_graph_results(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    sequence: &HierarchyPath,
) -> Vec<SequenceEditResult> {
    let cursor = store.workspace_cursor(workspace).await.unwrap();
    let project = sequence.parent().unwrap().parent().unwrap();
    let project_path = project.to_string();
    let specification_section_id = active_section_id(store, workspace, &project_path).await;
    let first = store
        .edit_sequence(
            workspace,
            sequence,
            0,
            Some(cursor),
            edits(
                sequence,
                vec![
                    declaration("First", &project, &specification_section_id),
                    declaration("Second", &project, &specification_section_id),
                    operation(serde_json::json!({
                        "operation": "add_predecessor",
                        "cycle_path": format!("{sequence}/C02"),
                        "depends_on": format!("{sequence}/C01")
                    })),
                ],
            ),
            None,
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    let second = store
        .edit_sequence(
            workspace,
            sequence,
            1,
            None,
            edits(
                sequence,
                vec![operation(serde_json::json!({
                    "operation": "revise_cycle",
                    "path": format!("{sequence}/C02"),
                    "title": "Second revised",
                    "outcome": "Outcome",
                    "repository": "pisct",
                    "specification_sections": [{"path":project.to_string(),"section_id":specification_section_id}],
                    "entry_conditions": ["Reviewed plan"],
                    "exit_evidence": ["Focused tests"],
                    "handoff": "Candidate"
                }))],
            ),
            None,
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    vec![first, second]
}

async fn active_section_id(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> String {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
              AND document.workspace_id = section.workspace_id
             JOIN coordination_entity_projection entity
               ON entity.entity_id = document.entity_id
              AND entity.workspace_id = document.workspace_id
             WHERE section.workspace_id = ? AND entity.canonical_path = ?
               AND section.archived = 0
             ORDER BY section.ordinal, section.section_id LIMIT 1",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .unwrap();
    let specification_section_id = rows
        .next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap();
    drop(rows);
    drop(connection);
    specification_section_id
}

fn edits(sequence: &HierarchyPath, operations: Vec<SequenceEditInput>) -> NormalizedSequenceEdits {
    AuthoredSequenceEdits::new(operations)
        .unwrap()
        .normalize(sequence)
        .unwrap()
}

fn declaration(title: &str, project: &HierarchyPath, section_id: &str) -> SequenceEditInput {
    operation(serde_json::json!({
        "operation": "declare_cycle",
        "title": title,
        "outcome": "Outcome",
        "repository": "pisct",
        "specification_sections": [{"path":project.to_string(),"section_id":section_id}],
        "entry_conditions": ["Reviewed plan"],
        "exit_evidence": ["Focused tests"],
        "handoff": "Candidate"
    }))
}

fn operation(value: serde_json::Value) -> SequenceEditInput {
    serde_json::from_value(value).unwrap()
}

async fn sequence_projection_bytes(store: &CoordinationStore) -> Vec<u8> {
    let connection = store.database.connect().unwrap();
    super::sequence_storage::projection_snapshot_bytes(&connection)
        .await
        .unwrap()
}

async fn sequence_receipt_results(store: &CoordinationStore) -> Vec<String> {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT result_json FROM coordination_sequence_receipts
             ORDER BY workspace_id, workspace_sequence",
            Vec::<Value>::new(),
        )
        .await
        .unwrap();
    let mut results = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        results.push(row.get::<String>(0).unwrap());
    }
    results
}

async fn table_count(store: &CoordinationStore, table: &str, workspace: &WorkspaceId) -> u64 {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            &format!("SELECT COUNT(*) FROM {table} WHERE workspace_id = ?"),
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
}

async fn corrupt_authority(store: &CoordinationStore, workspace: &WorkspaceId, kind: &str) {
    let connection = store.database.connect().unwrap();
    match kind {
        "missing" => {
            connection
                .sql_execute(
                    "INSERT INTO coordination_purge_guard (workspace_id) VALUES (?)",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "DELETE FROM coordination_sequence_events
                     WHERE workspace_id = ? AND sequence = (
                         SELECT MAX(sequence) FROM coordination_sequence_events
                         WHERE workspace_id = ?
                     )",
                    vec![
                        Value::Text(workspace.to_string()),
                        Value::Text(workspace.to_string()),
                    ],
                )
                .await
                .unwrap();
            connection
                .sql_execute(
                    "DELETE FROM coordination_purge_guard WHERE workspace_id = ?",
                    vec![Value::Text(workspace.to_string())],
                )
                .await
                .unwrap();
        }
        "extra" => {
            connection
                .sql_execute(
                    "INSERT INTO coordination_sequence_events (
                        sequence, event_id, workspace_sequence, workspace_id, kind,
                        sequence_path, generation, sequence_digest, fact_json
                     )
                     SELECT sequence + 1, ?, workspace_sequence + 1, workspace_id,
                            kind, sequence_path, generation + 1, sequence_digest, fact_json
                     FROM coordination_sequence_events
                     WHERE workspace_id = ? ORDER BY sequence DESC LIMIT 1",
                    vec![
                        Value::Text(uuid::Uuid::now_v7().to_string()),
                        Value::Text(workspace.to_string()),
                    ],
                )
                .await
                .unwrap();
        }
        "divergent" => {
            replace_latest_authority_column(
                &connection,
                workspace,
                "fact_json",
                Value::Text("{}".into()),
            )
            .await;
        }
        "impossible_order" => {
            replace_latest_authority_column(
                &connection,
                workspace,
                "generation",
                Value::Integer(9),
            )
            .await;
        }
        _ => unreachable!(),
    }
}

async fn replace_latest_authority_column(
    connection: &turso::Connection,
    workspace: &WorkspaceId,
    column: &str,
    value: Value,
) {
    let mut rows = connection
        .sql_query(
            "SELECT sql FROM sqlite_schema
             WHERE type = 'trigger' AND name = 'coordination_sequence_events_no_update'",
            Vec::<Value>::new(),
        )
        .await
        .unwrap();
    let trigger = rows
        .next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap();
    connection
        .sql_execute_batch("DROP TRIGGER coordination_sequence_events_no_update;")
        .await
        .unwrap();
    connection
        .sql_execute(
            &format!(
                "UPDATE coordination_sequence_events SET {column} = ?
                 WHERE workspace_id = ? AND sequence = (
                     SELECT MAX(sequence) FROM coordination_sequence_events
                     WHERE workspace_id = ?
                 )"
            ),
            vec![
                value,
                Value::Text(workspace.to_string()),
                Value::Text(workspace.to_string()),
            ],
        )
        .await
        .unwrap();
    connection.sql_execute_batch(&trigger).await.unwrap();
}

struct TestDatabaseFamily {
    database: PathBuf,
}

impl TestDatabaseFamily {
    fn new(label: &str) -> Self {
        let database = std::env::temp_dir().join(format!(
            "pisct-sequence-{label}-{}.db",
            uuid::Uuid::now_v7()
        ));
        Self { database }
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

fn digest(character: char) -> String {
    format!("sha256:{}", character.to_string().repeat(64))
}
