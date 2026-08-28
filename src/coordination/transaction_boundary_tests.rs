use turso::{Builder, Error as TursoError};

use super::StoreSql as _;

fn assert_transaction_control_error(error: TursoError) {
    assert!(
        matches!(
            error,
            TursoError::Misuse(ref message)
                if message
                    == "transaction control must use the classified coordination boundary"
        ),
        "unexpected SQL boundary error: {error:?}"
    );
}

#[expect(
    clippy::disallowed_methods,
    reason = "compile probe proves direct pragma-query calls are denied"
)]
async fn direct_pragma_query_compile_probe(connection: &turso::Connection) {
    let _ = connection.pragma_query("schema_version", |_| Ok(())).await;
}

#[expect(
    clippy::disallowed_methods,
    reason = "compile probe proves direct pragma-update calls are denied"
)]
async fn direct_pragma_update_compile_probe(connection: &turso::Connection) {
    let _ = connection.pragma_update("user_version", 1).await;
}

type TursoConnectionAlias = turso::Connection;

#[expect(
    clippy::disallowed_methods,
    reason = "compile probe proves aliases cannot bypass the pragma-query policy"
)]
async fn aliased_pragma_query_compile_probe(connection: &TursoConnectionAlias) {
    let _ = connection.pragma_query("schema_version", |_| Ok(())).await;
}

#[expect(
    clippy::disallowed_methods,
    reason = "compile probe proves aliases cannot bypass the pragma-update policy"
)]
async fn aliased_pragma_update_compile_probe(connection: &TursoConnectionAlias) {
    let _ = connection.pragma_update("user_version", 1).await;
}

#[test]
fn compiler_resolves_direct_and_aliased_pragma_calls() {
    let _ = direct_pragma_query_compile_probe;
    let _ = direct_pragma_update_compile_probe;
    let _ = aliased_pragma_query_compile_probe;
    let _ = aliased_pragma_update_compile_probe;
}

#[test]
fn review_graph_mutations_use_their_dedicated_transaction_boundary() {
    assert_eq!(
        super::MutationClassification::LifecycleReviewGraphMutation.procedure(),
        super::MutationProcedure::PersistReviewGraph
    );
}

#[test]
fn direct_reopen_uses_its_dedicated_transaction_boundary() {
    assert_eq!(
        super::MutationClassification::LifecycleDirectReopen.procedure(),
        super::MutationProcedure::PersistDirectReopen
    );
}

#[tokio::test]
async fn formatted_and_line_continuation_begin_are_rejected() {
    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("in-memory database");
    let connection = database.connect().expect("connection");

    let formatted = format!("{}{}", "BE", "GIN IMMEDIATE");
    let formatted_error = connection
        .sql_execute(formatted, ())
        .await
        .expect_err("formatted BEGIN bypassed the runtime SQL boundary");
    assert_transaction_control_error(formatted_error);

    let continued = "BE\
        GIN IMMEDIATE";
    let continued_error = connection
        .sql_execute(continued, ())
        .await
        .expect_err("line-continuation BEGIN bypassed the runtime SQL boundary");
    assert_transaction_control_error(continued_error);
}

#[tokio::test]
async fn every_executable_sql_path_rejects_transaction_control() {
    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("in-memory database");
    let connection = database.connect().expect("connection");

    let query_error = match connection
        .sql_query("/* boundary */ BEGIN DEFERRED", ())
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("query admitted BEGIN"),
    };
    assert_transaction_control_error(query_error);
    assert_transaction_control_error(
        connection
            .sql_execute("-- boundary\nbEgIn eXcLuSiVe", ())
            .await
            .expect_err("execute admitted BEGIN"),
    );
    assert_transaction_control_error(
        connection
            .sql_execute_batch("CREATE TABLE before_guard(value TEXT); SAVEPOINT hidden;")
            .await
            .expect_err("batch admitted transaction-opening SAVEPOINT"),
    );

    let missing = connection
        .sql_query(
            "SELECT name FROM sqlite_schema WHERE name = 'before_guard'",
            (),
        )
        .await
        .expect("schema query")
        .next()
        .await
        .expect("schema row");
    assert!(
        missing.is_none(),
        "batch validation must reject before executing an earlier statement"
    );
}

#[tokio::test]
async fn trigger_body_begin_remains_executable_ddl() {
    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("in-memory database");
    let connection = database.connect().expect("connection");

    connection
        .sql_execute_batch(super::super::schema::CORE_SCHEMA)
        .await
        .expect("schema trigger BEGIN tokens are not transaction openers");

    let batch = "CREATE TABLE guarded(value INTEGER);
        CREATE TRIGGER guarded_insert
        BEFORE INSERT ON guarded
        BEGIN
            SELECT CASE WHEN NEW.value < 0 THEN RAISE(ABORT, 'negative') END;
        END;";
    connection
        .sql_execute_batch(batch)
        .await
        .expect("standalone trigger body is valid executable DDL");
}

#[tokio::test]
async fn sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation() {
    verify_sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation().await;
}

pub(crate) async fn verify_sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation()
 {
    use crate::coordination::{
        bootstrap_tests::{child_entry, project_entry, strict_packet},
        domain::CanonicalRepositoryRoot,
        path::HierarchyPath,
        role::SequenceEditInput,
        sequence::AuthoredSequenceEdits,
        store::CoordinationStore,
    };

    let store = CoordinationStore::open_memory_isolated().await.unwrap();
    let workspace_id = store
        .import_test_packet(
            strict_packet(
                "P09",
                vec![
                    project_entry("P09"),
                    child_entry("P09/I01", "Initiative"),
                    child_entry("P09/I01/S01", "Sequence"),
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
            CanonicalRepositoryRoot::normalize("/test/repositories/sequence-transaction").unwrap(),
        )
        .await
        .unwrap();
    let sequence = HierarchyPath::parse("P09/I01/S01").unwrap();
    let cursor = store.workspace_cursor(&workspace_id).await.unwrap();
    let before = sequence_transaction_census(&store, &workspace_id, &sequence).await;
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = 'P09'
               AND section.archived = 0
             ORDER BY section.ordinal LIMIT 1",
            vec![turso::Value::Text(workspace_id.to_string())],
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
    let operation = serde_json::from_value::<SequenceEditInput>(serde_json::json!({
        "operation": "declare_cycle",
        "title": "Atomic",
        "outcome": "Outcome",
        "repository": "pisct",
        "specification_sections": [{"path":"P09","section_id":specification_section_id}],
        "entry_conditions": ["Reviewed plan"],
        "exit_evidence": ["Focused tests"],
        "handoff": "Candidate"
    }))
    .unwrap();
    let edits = AuthoredSequenceEdits::new(vec![operation])
        .unwrap()
        .normalize(&sequence)
        .unwrap();

    let interrupted = super::with_interruption(
        super::MutationClassification::LifecycleSequenceEdited,
        super::InterruptionPoint::BeforeCommit,
        store.edit_sequence(
            &workspace_id,
            &sequence,
            0,
            Some(cursor),
            edits,
            None,
            Vec::new(),
            Vec::new(),
        ),
    )
    .await;
    assert!(interrupted.is_err());
    assert_eq!(
        sequence_transaction_census(&store, &workspace_id, &sequence).await,
        before
    );
}

async fn sequence_transaction_census(
    store: &crate::coordination::store::CoordinationStore,
    workspace_id: &crate::coordination::domain::WorkspaceId,
    path: &crate::coordination::path::HierarchyPath,
) -> (u64, u64, u64, u64) {
    let connection = store.database.connect().unwrap();
    let role_events = scalar_with_values(
        &connection,
        "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
        vec![turso::Value::Text(workspace_id.to_string())],
    )
    .await;
    let allocations = scalar_with_values(
        &connection,
        "SELECT COUNT(*) FROM coordination_allocation_history WHERE workspace_id = ?",
        vec![turso::Value::Text(workspace_id.to_string())],
    )
    .await;
    let cursor = scalar_with_values(
        &connection,
        "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
        vec![turso::Value::Text(workspace_id.to_string())],
    )
    .await;
    let generation = scalar_with_values(
        &connection,
        "SELECT document.generation FROM coordination_document_projection document
         JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
         WHERE document.workspace_id = ? AND entity.canonical_path = ?",
        vec![
            turso::Value::Text(workspace_id.to_string()),
            turso::Value::Text(path.to_string()),
        ],
    )
    .await;
    (role_events, allocations, cursor, generation)
}

async fn scalar_with_values(
    connection: &turso::Connection,
    sql: &str,
    values: Vec<turso::Value>,
) -> u64 {
    let mut rows = connection.sql_query(sql, values).await.unwrap();
    u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
}
