use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use turso::{Builder, Error as TursoError};

use super::{
    InterruptionApplicability, InterruptionEffect, InterruptionPoint, MutationClassification,
    MutationProcedure, ReplayEquivalence, StoreSql as _, interruption_catalog,
};

const CATALOG_JSON: &str = include_str!("../../tests/conformance/catalog/mutation-procedures.json");
const CLIPPY_CONFIG: &str = include_str!("../../clippy.toml");
const CARGO_MANIFEST: &str = include_str!("../../Cargo.toml");
const INTERRUPTION_HARNESS_SOURCE: &str = include_str!("interruption_tests.rs");
const LIFECYCLE_SOURCE: &str = include_str!("lifecycle.rs");
const GUARDED_TURSO_SQL_ENTRYPOINTS_0_8_0_PRE_1: &[&str] = &[
    "turso::Connection::execute",
    "turso::Connection::execute_batch",
    "turso::Connection::pragma_query",
    "turso::Connection::pragma_update",
    "turso::Connection::prepare",
    "turso::Connection::prepare_cached",
    "turso::Connection::query",
    "turso::Connection::transaction",
    "turso::Connection::transaction_with_behavior",
    "turso::Connection::unchecked_transaction",
    "turso::transaction::Transaction::new",
    "turso::transaction::Transaction::new_unchecked",
    "turso::transaction::Transaction::prepare",
];

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ProcedureSource {
    id: String,
    path: String,
    module: String,
    function: String,
    variant: String,
    cfg_test: bool,
}

impl ProcedureSource {
    fn new(
        id: &str,
        path: &str,
        module: &str,
        function: &str,
        variant: &str,
        cfg_test: bool,
    ) -> Self {
        Self {
            id: id.to_owned(),
            path: path.to_owned(),
            module: module.to_owned(),
            function: function.to_owned(),
            variant: variant.to_owned(),
            cfg_test,
        }
    }
}

macro_rules! define_source_inventory {
    (
        $(
            $(#[$variant_attribute:meta])*
            $variant:ident => {
                id: $id:literal,
                path: $path:literal,
                module: $module:literal,
                function: $function:literal,
                cfg_test: $cfg_test:literal
            }
        ),+ $(,)?
    ) => {
        const MAPPED_PROCEDURES: &[MutationProcedure] = &[
            $($(#[$variant_attribute])* MutationProcedure::$variant),+
        ];

        fn mapped_procedure(procedure: MutationProcedure) -> ProcedureSource {
            match procedure {
                $(
                    $(#[$variant_attribute])*
                    MutationProcedure::$variant => ProcedureSource::new(
                        $id,
                        $path,
                        $module,
                        $function,
                        stringify!($variant),
                        $cfg_test,
                    )
                ),+
            }
        }
    };
}

define_source_inventory! {
    AdvanceGeneratedOperation => {
        id: "advance-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "advance_generated_operation",
        cfg_test: false
    },
    AppendRoleEvent => {
        id: "append-role-event",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "append_role_event",
        cfg_test: false
    },
    BeginPublicationAttempt => {
        id: "begin-publication-attempt",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "persist_consuming_attempt",
        cfg_test: false
    },
    #[cfg(test)]
    CancelGeneratedOperation => {
        id: "cancel-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "cancel_generated_operation",
        cfg_test: true
    },
    #[cfg(test)]
    CancelPublicationAttestation => {
        id: "cancel-publication-attestation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "cancel_publication_attestation",
        cfg_test: true
    },
    #[cfg(test)]
    CheckoutGitAssignment => {
        id: "checkout-git-assignment",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "checkout_git_assignment",
        cfg_test: true
    },
    CreateHierarchy => {
        id: "create-hierarchy",
        path: "src/coordination/store.rs",
        module: "store",
        function: "create",
        cfg_test: false
    },
    ExecuteCoordinationCommand => {
        id: "execute-coordination-command",
        path: "src/coordination/store.rs",
        module: "store",
        function: "execute",
        cfg_test: false
    },
    InitializeSchema => {
        id: "initialize-schema",
        path: "src/coordination/store.rs",
        module: "store",
        function: "initialize_fresh",
        cfg_test: false
    },
    MarkPublicationExternalApplied => {
        id: "mark-publication-external-applied",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "mark_external_applied",
        cfg_test: false
    },
    MarkPublicationKnownNoMutation => {
        id: "mark-publication-known-no-mutation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "mark_known_no_mutation",
        cfg_test: false
    },
    PrepareGeneratedOperation => {
        id: "prepare-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "prepare_generated_operation",
        cfg_test: false
    },
    PreparePublicationOperation => {
        id: "prepare-publication-operation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "prepare_publication_operation",
        cfg_test: false
    },
    PublishPlanningSnapshot => {
        id: "publish-planning-snapshot",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "publish_planning_snapshot",
        cfg_test: false
    },
    PurgeWorkspace => {
        id: "purge-workspace",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "purge_workspace",
        cfg_test: false
    },
    #[cfg(test)]
    RebuildProjections => {
        id: "rebuild-projections",
        path: "src/coordination/store.rs",
        module: "store",
        function: "rebuild_projections",
        cfg_test: true
    },
    RecordGitSubmission => {
        id: "record-git-submission",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "submit_git_assignment_with_status_policy",
        cfg_test: false
    },
    RecordPublication => {
        id: "record-publication",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "record_publication",
        cfg_test: false
    },
    RecordReconciledGeneratedOperation => {
        id: "record-reconciled-generated-operation",
        path: "src/coordination/git_operation.rs",
        module: "git_operation",
        function: "reconcile_generated_operation",
        cfg_test: false
    },
    RegisterAndCheckoutGitAssignment => {
        id: "register-and-checkout-git-assignment",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "register_and_checkout_git_assignment",
        cfg_test: false
    },
    #[cfg(test)]
    RegisterGitWorktree => {
        id: "register-git-worktree",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "register_git_worktree",
        cfg_test: true
    },
    RegisterPublicationAttestation => {
        id: "register-publication-attestation",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "register_publication_attestation",
        cfg_test: false
    },
    ReleaseGitReservation => {
        id: "release-git-reservation",
        path: "src/coordination/git_store.rs",
        module: "git_store",
        function: "release_git_reservation",
        cfg_test: false
    },
    ReopenAcceptedAction => {
        id: "reopen-accepted-action",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "reopen_accepted",
        cfg_test: false
    },
    StartProjectLifecycle => {
        id: "start-project-lifecycle",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "start_project_lifecycle_in",
        cfg_test: false
    },
    #[cfg(test)]
    SupersedePublicationAttestations => {
        id: "supersede-publication-attestations",
        path: "src/coordination/git_publication.rs",
        module: "git_publication",
        function: "supersede_publication_attestations",
        cfg_test: true
    },
    TransitionPlanningSnapshotReview => {
        id: "transition-planning-snapshot-review",
        path: "src/coordination/lifecycle.rs",
        module: "lifecycle",
        function: "transition_planning_snapshot_review",
        cfg_test: false
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u64,
    procedures: Vec<CatalogProcedure>,
    deferred_reads: Vec<CatalogRead>,
    immediate_opener: CatalogLocation,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogProcedure {
    id: String,
    path: String,
    module: String,
    function: String,
    variant: String,
    cfg_test: bool,
}

impl CatalogProcedure {
    fn source(&self) -> ProcedureSource {
        ProcedureSource::new(
            &self.id,
            &self.path,
            &self.module,
            &self.function,
            &self.variant,
            self.cfg_test,
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogRead {
    id: String,
    path: String,
    module: String,
    function: String,
    cfg_test: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogLocation {
    path: String,
    module: String,
    function: String,
    cfg_test: bool,
}

fn load_catalog() -> Catalog {
    serde_json::from_str(CATALOG_JSON).expect("strict independent mutation catalog")
}

fn mapped_inventory() -> Vec<ProcedureSource> {
    let mut inventory = MAPPED_PROCEDURES
        .iter()
        .copied()
        .map(mapped_procedure)
        .collect::<Vec<_>>();
    inventory.sort();
    inventory
}

fn coordination_sources() -> Vec<PathBuf> {
    let mut paths = fs::read_dir("src/coordination")
        .expect("coordination source directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter(|path| {
            path.file_name()
                .is_none_or(|name| name != "transaction_boundary_tests.rs")
        })
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

fn rust_sources_under(root: &Path, paths: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).expect("Rust source root") {
        let path = entry.expect("Rust source entry").path();
        if path.is_dir() {
            rust_sources_under(&path, paths);
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && path
                .file_name()
                .is_none_or(|name| name != "transaction_boundary_tests.rs")
        {
            paths.push(path);
        }
    }
}

fn read_source(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).expect("read coordination source")
}

fn occurrence_count(haystack: &str, needle: &str) -> usize {
    haystack.match_indices(needle).count()
}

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

#[test]
fn p04_c02_t06_mutation_procedure_catalog_is_unique_and_complete() {
    let catalog = load_catalog();
    assert_eq!(catalog.schema, 1);

    let mut expected = catalog
        .procedures
        .iter()
        .map(CatalogProcedure::source)
        .collect::<Vec<_>>();
    expected.sort();
    assert_eq!(mapped_inventory(), expected);

    let ids = catalog
        .procedures
        .iter()
        .map(|procedure| procedure.id.as_str())
        .collect::<BTreeSet<_>>();
    let variants = catalog
        .procedures
        .iter()
        .map(|procedure| procedure.variant.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        ids.len(),
        catalog.procedures.len(),
        "duplicate procedure ID"
    );
    assert_eq!(
        variants.len(),
        catalog.procedures.len(),
        "duplicate procedure variant"
    );
    assert_eq!(
        catalog.procedures.len(),
        27,
        "mutation atomic units drifted"
    );
}

#[test]
fn p04_c02_t06_each_cataloged_procedure_has_one_typed_wrapper_call() {
    let catalog = load_catalog();
    let sources = coordination_sources()
        .into_iter()
        .map(|path| {
            let source = read_source(&path);
            (path, source)
        })
        .collect::<Vec<_>>();

    for procedure in &catalog.procedures {
        let needle = format!("MutationProcedure::{}", procedure.variant);
        let occurrences = sources
            .iter()
            .map(|(_, source)| occurrence_count(source, &needle))
            .sum::<usize>();
        assert_eq!(
            occurrences, 1,
            "{} must classify exactly one wrapper call",
            procedure.id
        );
        let expected_source = read_source(&procedure.path);
        assert!(
            expected_source.contains(&needle),
            "{} escaped its independently cataloged source file",
            procedure.id
        );
        assert!(
            expected_source.contains(&format!("fn {}", procedure.function)),
            "{} lost its independently cataloged owning function",
            procedure.id
        );
    }

    let wrapper_calls = sources
        .iter()
        .map(|(_, source)| occurrence_count(source, "begin_mutation("))
        .sum::<usize>();
    assert_eq!(
        wrapper_calls,
        catalog.procedures.len() + 1,
        "one wrapper definition plus 27 typed calls must remain"
    );
}

#[test]
fn p04_c02_t06_deferred_reads_and_transaction_constructors_are_closed() {
    let catalog = load_catalog();
    assert_eq!(catalog.deferred_reads.len(), 4);
    let deferred_ids = catalog
        .deferred_reads
        .iter()
        .map(|read| read.id.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(deferred_ids.len(), catalog.deferred_reads.len());

    for read in &catalog.deferred_reads {
        assert!(!read.cfg_test, "{} unexpectedly became test-only", read.id);
        let source = read_source(&read.path);
        assert!(
            source.contains(&format!("fn {}", read.function)),
            "{}",
            read.id
        );
        assert_eq!(
            read.module,
            Path::new(&read.path)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("Rust module name"),
            "{} module drifted",
            read.id
        );
    }

    let sources = coordination_sources()
        .into_iter()
        .map(read_source)
        .collect::<Vec<_>>();
    let deferred_calls = sources
        .iter()
        .map(|source| occurrence_count(source, "begin_deferred_read("))
        .sum::<usize>();
    assert_eq!(
        deferred_calls,
        catalog.deferred_reads.len() + 1,
        "one deferred wrapper definition plus four classified reads must remain"
    );

    assert_eq!(
        catalog.immediate_opener.path,
        "src/coordination/transaction_boundary.rs"
    );
    assert_eq!(catalog.immediate_opener.module, "transaction_boundary");
    assert_eq!(catalog.immediate_opener.function, "begin_mutation");
    assert!(!catalog.immediate_opener.cfg_test);
    let boundary = read_source(&catalog.immediate_opener.path);
    assert_eq!(
        occurrence_count(&boundary, "TransactionBehavior::Immediate"),
        1
    );
    assert_eq!(
        occurrence_count(&boundary, "TransactionBehavior::Deferred"),
        1
    );
}

#[test]
fn p04_c02_t06_compiler_lint_owns_every_turso_transaction_and_sql_entrypoint() {
    assert!(
        CARGO_MANIFEST.contains("turso = { version = \"0.8.0-pre.1\""),
        "the compiler-policy inventory must be reviewed when the pinned Turso API changes"
    );
    let configured_turso_entries = CLIPPY_CONFIG
        .lines()
        .filter(|line| line.trim_start().starts_with("{ path = \"turso::"))
        .count();
    assert_eq!(
        configured_turso_entries,
        GUARDED_TURSO_SQL_ENTRYPOINTS_0_8_0_PRE_1.len(),
        "the mandatory compiler policy and pinned Turso SQL-entrypoint inventory drifted"
    );
    for method in GUARDED_TURSO_SQL_ENTRYPOINTS_0_8_0_PRE_1 {
        let entry = format!("path = \"{method}\"");
        assert_eq!(
            occurrence_count(CLIPPY_CONFIG, &entry),
            1,
            "{method} must be compiler-resolved at exactly one lint-policy entry"
        );
    }
    assert!(
        CARGO_MANIFEST.contains("disallowed_methods = \"deny\""),
        "the compiler-resolved boundary lint must be mandatory"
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

#[test]
fn p04_c02_t06_source_contract_closes_lint_exceptions() {
    let mut rust_sources = Vec::new();
    rust_sources_under(Path::new("src"), &mut rust_sources);
    rust_sources_under(Path::new("tests"), &mut rust_sources);
    rust_sources.sort();

    let exceptions = rust_sources
        .iter()
        .filter_map(|path| {
            let source = read_source(path);
            let count = occurrence_count(&source, "clippy::disallowed_methods");
            (count > 0).then_some((path, count, source))
        })
        .collect::<Vec<_>>();
    assert_eq!(exceptions.len(), 2, "unexpected lint-exception owner");
    assert_eq!(
        exceptions[0].0,
        Path::new("src/coordination/transaction_boundary.rs")
    );
    assert_eq!(
        exceptions[0].1, 5,
        "the private SQL/transaction boundary owns five exact entries"
    );
    assert_eq!(
        exceptions[1].0,
        Path::new("tests/conformance/scenario_runner.rs")
    );
    assert_eq!(
        exceptions[1].1, 1,
        "the offline corrupt-ledger fixture owns one exact exception"
    );
    assert!(
        exceptions
            .iter()
            .all(|(_, _, source)| !source.contains("allow(clippy::disallowed_methods")),
        "the fail-closed boundary permits reasoned expectations, not allowances"
    );

    let boundary = &exceptions[0].2;
    for (method, count) in [
        (".transaction_with_behavior(", 2),
        (".query(", 1),
        (".execute(", 1),
        (".execute_batch(", 1),
    ] {
        assert_eq!(
            occurrence_count(boundary, method),
            count,
            "the private boundary's direct {method} entries drifted"
        );
    }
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
fn p04_c02_t06_catalog_json_is_strict() {
    let mut value: serde_json::Value = serde_json::from_str(CATALOG_JSON).expect("catalog JSON");
    value
        .as_object_mut()
        .expect("catalog object")
        .insert("unknown".to_owned(), serde_json::Value::Bool(true));
    let error =
        serde_json::from_value::<Catalog>(value).expect_err("unknown catalog fields must fail");
    assert!(error.to_string().contains("unknown field"), "{error}");
}

#[test]
fn p04_c02_t07_interruption_catalog_exhausts_real_procedures_and_classifications() {
    let catalog = interruption_catalog();
    assert_eq!(MAPPED_PROCEDURES.len(), 27);
    assert_eq!(MutationClassification::ALL.len(), 43);
    assert_eq!(InterruptionPoint::ALL.len(), 2);
    let reachable = MutationClassification::ALL
        .iter()
        .filter(|classification| {
            classification.interruption_applicability()
                == InterruptionApplicability::ReachableOwningOperation
        })
        .count();
    assert_eq!(reachable, 42);
    assert_eq!(
        catalog.len(),
        reachable * InterruptionPoint::ALL.len(),
        "each reachable normalized classification and interruption point needs real-path evidence"
    );

    for classification in MutationClassification::ALL {
        for point in InterruptionPoint::ALL {
            let rows = catalog
                .iter()
                .filter(|row| {
                    row.classification_id == classification.catalog_entry().classification_id
                        && row.point == *point
                })
                .count();
            assert_eq!(
                rows,
                usize::from(
                    classification.interruption_applicability()
                        == InterruptionApplicability::ReachableOwningOperation
                ),
                "{classification:?}/{point:?} applicability drifted"
            );
        }
    }

    for procedure in MAPPED_PROCEDURES {
        for point in InterruptionPoint::ALL {
            assert!(
                catalog
                    .iter()
                    .any(|row| row.procedure == *procedure && row.point == *point),
                "{procedure:?}/{point:?} is absent"
            );
        }
    }

    let keys = catalog
        .iter()
        .map(|row| (row.classification_id, row.point))
        .collect::<BTreeSet<_>>();
    assert_eq!(keys.len(), catalog.len(), "duplicate interruption row");
    assert!(
        catalog.iter().all(|row| {
            !row.typed_variant.is_empty()
                && row.focused_test_id
                    == "p04_c02_t07_every_catalog_row_invokes_its_real_owning_operation"
        }),
        "every row must bind a typed variant and durable focused test"
    );
    for row in &catalog {
        assert!(
            INTERRUPTION_HARNESS_SOURCE.contains(&format!("async fn {}()", row.focused_test_id)),
            "{} must name a durable focused test",
            row.focused_test_id
        );
    }
    assert_eq!(
        occurrence_count(
            INTERRUPTION_HARNESS_SOURCE,
            "prove_store_interruption(classification"
        ),
        1,
        "the table-driven harness must dispatch store rows"
    );
}

#[test]
fn p04_c02_t07_catalog_has_no_synthetic_transaction_or_hand_maintained_enum_inventory() {
    let boundary = read_source("src/coordination/transaction_boundary.rs");
    assert_eq!(
        occurrence_count(&boundary, "begin_mutation("),
        1,
        "the real owning procedure paths, never catalog proof, open mutation transactions"
    );
    assert!(boundary.contains("macro_rules! closed_mutation_classifications"));
    assert!(boundary.contains("closed_mutation_classifications!"));
    assert!(
        !boundary.contains("impl MutationClassification {\n    pub(super) const ALL"),
        "classification enumeration must be generated with the closed enum declaration"
    );
    for source in [
        INTERRUPTION_HARNESS_SOURCE,
        include_str!("role_tests.rs"),
        include_str!("git_tests.rs"),
    ] {
        assert!(
            !source.contains("begin_mutation("),
            "interruption evidence must invoke owning operations, not synthetic transactions"
        );
    }
}

#[test]
fn p04_c02_t07_rejected_planning_outcomes_are_not_mutation_rows() {
    let boundary = read_source("src/coordination/transaction_boundary.rs");
    assert!(
        !boundary.contains("LifecyclePlanningReviewBlocked")
            && !boundary.contains("LifecyclePlanningReviewCompleted"),
        "rejected planning outcomes are not mutation classifications"
    );
}

#[test]
fn p04_c02_t07_replay_only_lifecycle_variant_is_explicitly_excluded() {
    assert_eq!(
        MutationClassification::LifecycleTransitioned.interruption_applicability(),
        InterruptionApplicability::ReplayOnly
    );
    assert_eq!(
        occurrence_count(LIFECYCLE_SOURCE, "RoleEventPayload::LifecycleTransitioned"),
        1,
        "the replay-only legacy payload must have no owning-operation producer"
    );
    assert!(
        interruption_catalog()
            .iter()
            .all(|row| { row.classification_id != "lifecycle.transitioned" })
    );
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
