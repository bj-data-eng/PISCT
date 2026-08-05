use turso::{Builder, Error as TursoError};

use super::{
    InterruptionEffect, InterruptionPoint, MutationClassification, ReplayEquivalence,
    StoreSql as _, interruption_catalog,
};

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
fn p04_c02_t06_compiler_resolves_direct_and_aliased_pragma_calls() {
    let _ = direct_pragma_query_compile_probe;
    let _ = direct_pragma_update_compile_probe;
    let _ = aliased_pragma_query_compile_probe;
    let _ = aliased_pragma_update_compile_probe;
}

#[tokio::test]
async fn p04_c02_t06_formatted_and_line_continuation_begin_are_rejected() {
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
async fn p04_c02_t06_every_executable_sql_path_rejects_transaction_control() {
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
async fn p04_c02_t06_trigger_body_begin_remains_executable_ddl() {
    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("in-memory database");
    let connection = database.connect().expect("connection");

    connection
        .sql_execute_batch(super::super::schema::SCHEMA_V5)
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

#[test]
fn p04_c02_t07_each_point_owns_atomic_and_replay_predicates() {
    for row in interruption_catalog() {
        match row.point {
            InterruptionPoint::BeforeCommit => {
                assert_eq!(row.effect, InterruptionEffect::Rollback);
            }
            InterruptionPoint::AfterCommitBeforeAcknowledge => {
                assert_eq!(row.effect, InterruptionEffect::CompleteCommit);
                assert_ne!(
                    row.replay_equivalence,
                    ReplayEquivalence::NoEffectThenSingleCommit
                );
            }
        }
    }
}

#[test]
fn p04_c02_t07_pre_commit_replay_classifies_preexisting_external_outcomes() {
    let catalog = interruption_catalog();
    for (classification, expected) in [
        (
            MutationClassification::GitAdvanceGeneratedOperation,
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::GitRecordReconciledGeneratedOperation,
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::PublicationMarkExternalApplied,
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::PublicationRecord,
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::PublicationMarkKnownNoMutation,
            ReplayEquivalence::RetryConfirmsKnownNoMutation,
        ),
        (
            MutationClassification::PublicationBeginAttempt,
            ReplayEquivalence::NoEffectThenSingleCommit,
        ),
    ] {
        let classification_id = classification.catalog_entry().classification_id;
        let row = catalog
            .iter()
            .find(|row| {
                row.classification_id == classification_id
                    && row.point == InterruptionPoint::BeforeCommit
            })
            .expect("pre-commit catalog row");
        assert_eq!(
            row.replay_equivalence, expected,
            "{classification:?} pre-commit replay semantics"
        );
    }
}
