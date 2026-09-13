use std::path::PathBuf;

use pisct_db::{Database, DocumentId, Revision};

use crate::*;

#[path = "snapshot_tests.rs"]
mod snapshots;

struct TestDatabase {
    directory: tempfile::TempDir,
    path: PathBuf,
}

impl TestDatabase {
    async fn open() -> (Self, Database) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("ledger.db");
        let database = Database::open(&path).await.expect("database opens");
        (Self { directory, path }, database)
    }
}

fn workspace() -> WorkspaceName {
    WorkspaceName::new("smoke").expect("workspace")
}
fn key(value: &str) -> ColumnKey {
    ColumnKey::new(value).expect("column key")
}
fn label(value: &str) -> ColumnLabel {
    ColumnLabel::new(value).expect("column label")
}
fn title(value: &str) -> LedgerTitle {
    LedgerTitle::new(value).expect("ledger title")
}
fn choice(value: &str) -> ChoiceValue {
    ChoiceValue::new(value).expect("choice")
}

fn schema() -> LedgerSchema {
    LedgerSchema::new(vec![
        Column::new(key("name"), label("Name"), ColumnType::Text, true),
        Column::new(
            key("status"),
            label("Status"),
            ColumnType::choice(vec![choice("open"), choice("closed")]).expect("choices"),
            true,
        ),
        Column::new(
            key("verified"),
            label("Verified"),
            ColumnType::Boolean,
            false,
        ),
        Column::new(key("source"), label("Source"), ColumnType::Reference, false),
    ])
    .expect("schema")
}

fn row(name: &str, status: &str, verified: Option<bool>) -> DefectRow {
    let mut cells = vec![
        Cell::new(key("name"), CellValue::Text(name.to_owned())),
        Cell::new(key("status"), CellValue::Choice(choice(status))),
    ];
    if let Some(value) = verified {
        cells.push(Cell::new(key("verified"), CellValue::Boolean(value)));
    }
    DefectRow::new(cells).expect("sorted row")
}

#[test]
fn multiline_evidence_preserves_line_breaks_and_rejects_other_controls() {
    let evidence = row("First observation\nSecond observation", "open", None);
    evidence
        .validate_against(&schema())
        .expect("LF text is valid");
    assert_eq!(
        evidence.cells()[0].value(),
        &CellValue::Text("First observation\nSecond observation".into())
    );
    for text in ["carriage\rreturn", "escape\u{1b}", "tab\there", "nul\0here"] {
        let error = row(text, "open", None)
            .validate_against(&schema())
            .unwrap_err();
        assert!(error.to_string().contains("control character"), "{error}");
    }
    let error = row("plain", "unknown", None)
        .validate_against(&schema())
        .unwrap_err();
    assert!(error.to_string().contains("choice"), "{error}");
}

fn row_with_scalar_values() -> DefectRow {
    DefectRow::new(vec![
        Cell::new(key("count"), CellValue::Integer(17)),
        Cell::new(
            key("source"),
            CellValue::Reference(ReferenceValue::new("P02/I03@1.4").expect("reference")),
        ),
    ])
    .expect("sorted scalar row")
}

async fn workspace_anchor_bytes(database: &Database) -> usize {
    let fact = database
        .input_facts()
        .await
        .expect("facts load")
        .into_iter()
        .find(|fact| fact.key().relation().as_str() == "pisct.ledger.v2.workspace")
        .expect("workspace fact");
    let value: serde_json::Value = serde_json::from_slice(fact.key().tuple().as_bytes()).unwrap();
    let document = DocumentId::new(value["document"]["document_id"].as_i64().unwrap()).unwrap();
    let revision = Revision::new(value["document"]["revision"].as_i64().unwrap()).unwrap();
    database
        .document_revision(document, revision)
        .await
        .expect("anchor load")
        .expect("anchor exists")
        .body()
        .as_bytes()
        .len()
}

async fn create(handle: &LedgerHandle) -> (LedgerRevisionPath, WorkspaceGuard) {
    let result = handle
        .command(Command::CreateLedger(CreateLedger::new(
            WorkspaceGuard::new(workspace(), WorkspaceRevision::ABSENT),
            LedgerDefinition::new(title("Parity"), schema()),
        )))
        .await
        .expect("ledger created");
    match result {
        CommandResult::LedgerCreated { ledger, guard } => (ledger, guard),
        _ => panic!("unexpected create result"),
    }
}

async fn stop(shutdown: LedgerShutdown, task: tokio::task::JoinHandle<Result<ServeExit>>) {
    shutdown.request();
    assert_eq!(
        task.await.expect("owner task joins").expect("owner exits"),
        ServeExit::ShutdownRequested
    );
}

#[test]
fn canonical_models_reject_ambiguous_values() {
    assert!(WorkspaceName::new(" bad").is_err());
    assert!(WorkspaceName::new("Uppercase").is_err());
    assert!(WorkspaceName::new("contains.dot").is_err());
    assert!(WorkspaceName::new("trailing-").is_err());
    assert!(WorkspaceName::new("x".repeat(65)).is_err());
    assert!(WorkspaceName::new("workspace_01").is_ok());
    assert!(ColumnKey::new("NotCanonical").is_err());
    assert!(ColumnType::choice(vec![choice("open"), choice("open")]).is_err());
    assert!(ChoiceOptions::new(Vec::new()).is_err());
    assert!(serde_json::from_str::<ChoiceOptions>("[]").is_err());
    assert!(serde_json::from_str::<ChoiceOptions>(r#"["open","open"]"#).is_err());
    assert!(matches!(
        ColumnType::Choice(ChoiceOptions::new(vec![choice("open")]).expect("valid choices")),
        ColumnType::Choice(_)
    ));
    assert!(LedgerSchema::new(vec![]).is_err());
    assert!(
        DefectRow::new(vec![
            Cell::new(key("status"), CellValue::Choice(choice("open"))),
            Cell::new(key("name"), CellValue::Text("wrong order".to_owned())),
        ])
        .is_err()
    );
    assert!("L1".parse::<LedgerCode>().is_err());
    assert_eq!("L01".parse::<LedgerCode>().expect("canonical").get(), 1);

    let mut value = serde_json::to_value(schema()).expect("serialize schema");
    value.as_array_mut().expect("schema array").push(
        serde_json::to_value(Column::new(
            key("name"),
            label("Again"),
            ColumnType::Text,
            false,
        ))
        .expect("serialize column"),
    );
    assert!(serde_json::from_value::<LedgerSchema>(value).is_err());

    let path = LedgerPath::new(workspace(), LedgerCode::INITIAL);
    let mut wire = serde_json::to_value(&path).expect("path serialization");
    wire["path"] = serde_json::Value::String("L1".to_owned());
    assert!(serde_json::from_value::<LedgerPath>(wire).is_err());

    let ledger = LedgerRevisionPath::new(path, LogicalRevision::INITIAL);
    let empty_batch = serde_json::json!({
        "command": "apply_ledger_batch",
        "input": {
            "guard": { "workspace": "smoke", "revision": 0 },
            "ledger": ledger,
            "definition": null,
            "mutations": []
        }
    });
    assert!(serde_json::from_value::<Command>(empty_batch).is_err());
    let unknown = serde_json::json!({
        "command": "create_ledger",
        "input": {
            "guard": { "workspace": "smoke", "revision": 0 },
            "definition": LedgerDefinition::new(title("Strict"), schema()),
            "unexpected": true
        }
    });
    assert!(serde_json::from_value::<Command>(unknown).is_err());
}

#[test]
fn rows_are_typed_against_their_schema() {
    assert!(row("one", "open", None).validate_against(&schema()).is_ok());
    let wrong = DefectRow::new(vec![
        Cell::new(key("name"), CellValue::Text("one".to_owned())),
        Cell::new(key("status"), CellValue::Boolean(true)),
    ])
    .expect("canonical cells");
    assert!(wrong.validate_against(&schema()).is_err());
    let unknown = row("one", "missing", None);
    assert!(unknown.validate_against(&schema()).is_err());

    let scalars = LedgerSchema::new(vec![
        Column::new(key("count"), label("Count"), ColumnType::Integer, true),
        Column::new(key("source"), label("Source"), ColumnType::Reference, true),
    ])
    .expect("scalar schema");
    assert!(row_with_scalar_values().validate_against(&scalars).is_ok());
}

#[tokio::test]
async fn creates_batches_pages_and_derives_progress() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;

    let result = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![
                    DefectMutation::Create {
                        row: row("one", "open", Some(false)),
                    },
                    DefectMutation::Create {
                        row: row("two", "closed", Some(true)),
                    },
                    DefectMutation::Create {
                        row: row("three", "open", None),
                    },
                ],
            )
            .expect("batch"),
        ))
        .await
        .expect("batch applies");
    let (guard, defects) = match result {
        CommandResult::BatchApplied { guard, defects, .. } => (guard, defects),
        _ => panic!("unexpected result"),
    };
    assert_eq!(
        defects
            .iter()
            .map(|path| path.path().code().get())
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );

    let page = handle
        .query(Query::TablePage(
            TablePageQuery::new(guard.clone(), ledger.path().clone(), None, 2).expect("page query"),
        ))
        .await
        .expect("page query succeeds");
    let QueryResult::TablePage(page) = page else {
        panic!("wrong result")
    };
    assert_eq!(page.rows().len(), 2);
    assert_eq!(page.next_after().expect("next cursor").get(), 2);
    assert!(
        page.progress()
            .iter()
            .any(|count| count.column().as_str() == "status"
                && count.value() == &ProgressValue::Choice(choice("open"))
                && count.count() == 2)
    );
    assert!(
        page.progress()
            .iter()
            .any(|count| count.column().as_str() == "verified"
                && count.value() == &ProgressValue::Unset
                && count.count() == 1)
    );

    let second = handle
        .query(Query::TablePage(
            TablePageQuery::new(guard, ledger.path().clone(), page.next_after(), 2)
                .expect("page query"),
        ))
        .await
        .expect("second page");
    let QueryResult::TablePage(second) = second else {
        panic!("wrong result")
    };
    assert_eq!(second.rows().len(), 1);
    assert_eq!(second.rows()[0].revision().path().code().get(), 3);
    assert_eq!(second.next_after(), None);
    stop(shutdown, task).await;
}

#[tokio::test]
async fn schema_and_rows_change_atomically() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let created = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![DefectMutation::Create {
                    row: row("one", "open", None),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect("row created");
    let (guard, defect) = match created {
        CommandResult::BatchApplied { guard, defects, .. } => (guard, defects[0].clone()),
        _ => panic!(),
    };

    let required_verified = LedgerSchema::new(vec![
        Column::new(key("name"), label("Name"), ColumnType::Text, true),
        Column::new(
            key("status"),
            label("Status"),
            ColumnType::choice(vec![choice("open"), choice("closed")]).expect("choice"),
            true,
        ),
        Column::new(
            key("verified"),
            label("Verified"),
            ColumnType::Boolean,
            true,
        ),
    ])
    .expect("schema");
    let definition = LedgerDefinition::new(title("Parity updated"), required_verified);
    let failed = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard.clone(),
                ledger.clone(),
                Some(definition.clone()),
                vec![],
            )
            .expect("batch"),
        ))
        .await
        .expect_err("existing row prevents schema-only change");
    assert_eq!(failed.kind(), ErrorKind::InvalidInput);

    let applied = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger,
                Some(definition),
                vec![DefectMutation::Replace {
                    target: defect,
                    row: row("one", "open", Some(true)),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect("schema and row migrate together");
    let CommandResult::BatchApplied {
        ledger, defects, ..
    } = applied
    else {
        panic!()
    };
    assert_eq!(ledger.revision().get(), 2);
    assert_eq!(defects[0].revision().get(), 2);
    stop(shutdown, task).await;
}

#[tokio::test]
async fn accepts_a_388_row_parity_batch() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let mutations = (0..388)
        .map(|index| DefectMutation::Create {
            row: row(
                &format!("case-{index:03}"),
                if index % 2 == 0 { "open" } else { "closed" },
                None,
            ),
        })
        .collect();
    let result = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(guard, ledger, None, mutations).expect("large batch"),
        ))
        .await
        .expect("large batch applies");
    let CommandResult::BatchApplied { defects, .. } = result else {
        panic!()
    };
    assert_eq!(defects.len(), 388);
    assert_eq!(
        defects.last().expect("last defect").path().code().get(),
        388
    );
    stop(shutdown, task).await;
}

#[tokio::test]
async fn enforces_the_1024_batch_boundary_without_copying_batch_into_anchor() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database.clone(), LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let mutations = (0..1_024)
        .map(|index| DefectMutation::Create {
            row: row(&format!("boundary-{index:04}"), "open", None),
        })
        .collect();
    let applied = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(guard, ledger, None, mutations).expect("boundary batch"),
        ))
        .await
        .expect("1024 mutations are accepted");
    let CommandResult::BatchApplied { guard, defects, .. } = applied else {
        panic!()
    };
    assert_eq!(defects.len(), 1_024);
    assert!(
        workspace_anchor_bytes(&database).await < 512,
        "ordinary batch data must not be copied into the CAS anchor"
    );

    let second = handle
        .command(Command::CreateLedger(CreateLedger::new(
            guard,
            LedgerDefinition::new(title("Oversized"), schema()),
        )))
        .await
        .expect("second ledger");
    let CommandResult::LedgerCreated { ledger, guard } = second else {
        panic!()
    };
    let oversized = (0..1_025)
        .map(|index| DefectMutation::Create {
            row: row(&format!("oversized-{index:04}"), "closed", None),
        })
        .collect();
    let error = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(guard, ledger, None, oversized).expect("oversized batch model"),
        ))
        .await
        .expect_err("1025 mutations are rejected");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
    stop(shutdown, task).await;
}

#[tokio::test]
async fn purge_reuses_codes_and_versions_and_recovers_exact_retry() {
    let (file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database.clone(), LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let created = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![DefectMutation::Create {
                    row: row("one", "open", None),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect("row created");
    let (guard, defect) = match created {
        CommandResult::BatchApplied { guard, defects, .. } => (guard, defects[0].clone()),
        _ => panic!(),
    };
    let target = PurgeTarget::Defect(defect.path().clone());
    let preview = handle
        .query(Query::PurgePreview(target.clone()))
        .await
        .expect("preview");
    let QueryResult::PurgePreview(preview) = preview else {
        panic!()
    };
    assert_eq!(preview.defect_revisions(), 1);
    let purge = Command::Purge(PurgeLedger::new(guard, target));
    let first = handle.command(purge.clone()).await.expect("purge");
    stop(shutdown, task).await;
    let remaining_defect_facts = database
        .input_facts()
        .await
        .expect("facts load after purge")
        .into_iter()
        .filter(|fact| {
            matches!(
                fact.key().relation().as_str(),
                "pisct.ledger.v2.defect_current" | "pisct.ledger.v2.defect_revision"
            )
        })
        .count();
    assert_eq!(remaining_defect_facts, 0);
    drop(database);

    let database = Database::open(&file.path).await.expect("database reopens");
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("ledger rebuilds after purge");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let replay = handle
        .command(purge.clone())
        .await
        .expect("restart-time exact purge retry");
    assert_eq!(first, replay);
    let CommandResult::Purged { guard, .. } = first.clone() else {
        panic!()
    };

    let recreated = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![DefectMutation::Create {
                    row: row("replacement", "closed", None),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect("row recreated");
    let (guard, defect) = match recreated {
        CommandResult::BatchApplied { guard, defects, .. } => (guard, defects[0].clone()),
        _ => panic!(),
    };
    assert_eq!(defect.path().code().get(), 1);
    assert_eq!(defect.revision().get(), 1);
    let late_retry = handle
        .command(purge)
        .await
        .expect_err("a later mutation clears purge replay authority");
    assert_eq!(late_retry.kind(), ErrorKind::Stale);

    let purged = handle
        .command(Command::Purge(PurgeLedger::new(
            guard,
            PurgeTarget::Ledger(ledger.path().clone()),
        )))
        .await
        .expect("ledger purge");
    let CommandResult::Purged { guard, .. } = purged else {
        panic!()
    };
    let recreated = handle
        .command(Command::CreateLedger(CreateLedger::new(
            guard,
            LedgerDefinition::new(title("Reused"), schema()),
        )))
        .await
        .expect("ledger recreated");
    let CommandResult::LedgerCreated { ledger, .. } = recreated else {
        panic!()
    };
    assert_eq!(ledger.path().code().get(), 1);
    assert_eq!(ledger.revision().get(), 1);
    stop(shutdown, task).await;
}

#[tokio::test]
async fn allocation_fills_higher_code_gaps_deterministically() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (first, mut guard) = create(&handle).await;
    let mut ledgers = vec![first];
    for title_value in ["Second", "Third"] {
        let result = handle
            .command(Command::CreateLedger(CreateLedger::new(
                guard,
                LedgerDefinition::new(title(title_value), schema()),
            )))
            .await
            .expect("later ledger created");
        let CommandResult::LedgerCreated {
            ledger,
            guard: next,
        } = result
        else {
            panic!()
        };
        ledgers.push(ledger);
        guard = next;
    }
    assert_eq!(
        ledgers
            .iter()
            .map(|ledger| ledger.path().code().get())
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    let purged = handle
        .command(Command::Purge(PurgeLedger::new(
            guard,
            PurgeTarget::Ledger(ledgers[1].path().clone()),
        )))
        .await
        .expect("middle ledger purged");
    let CommandResult::Purged { guard, .. } = purged else {
        panic!()
    };
    let replacement = handle
        .command(Command::CreateLedger(CreateLedger::new(
            guard,
            LedgerDefinition::new(title("Gap"), schema()),
        )))
        .await
        .expect("gap ledger created");
    let CommandResult::LedgerCreated { ledger: gap, guard } = replacement else {
        panic!()
    };
    assert_eq!(gap.path().code().get(), 2);
    assert_eq!(gap.revision(), LogicalRevision::INITIAL);

    let created = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                gap.clone(),
                None,
                (1..=3)
                    .map(|number| DefectMutation::Create {
                        row: row(&format!("row-{number}"), "open", None),
                    })
                    .collect(),
            )
            .expect("row batch"),
        ))
        .await
        .expect("three rows created");
    let CommandResult::BatchApplied { defects, guard, .. } = created else {
        panic!()
    };
    let purged = handle
        .command(Command::Purge(PurgeLedger::new(
            guard,
            PurgeTarget::Defect(defects[1].path().clone()),
        )))
        .await
        .expect("middle row purged");
    let CommandResult::Purged { guard, .. } = purged else {
        panic!()
    };
    let created = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                gap,
                None,
                vec![DefectMutation::Create {
                    row: row("row-gap", "closed", None),
                }],
            )
            .expect("gap row batch"),
        ))
        .await
        .expect("gap row created");
    let CommandResult::BatchApplied { defects, .. } = created else {
        panic!()
    };
    assert_eq!(defects[0].path().code().get(), 2);
    assert_eq!(defects[0].revision(), LogicalRevision::INITIAL);
    stop(shutdown, task).await;
}

#[tokio::test]
async fn state_rebuilds_from_shared_database_without_foreign_interference() {
    let (file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database.clone(), LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let result = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![DefectMutation::Create {
                    row: row("persisted", "open", Some(true)),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect("batch");
    let guard = match result {
        CommandResult::BatchApplied { guard, .. } => guard,
        _ => panic!(),
    };
    stop(shutdown, task).await;

    let reopened_database = Database::open(&file.path).await.expect("database reopens");
    let owner = LedgerOwner::open(reopened_database, LedgerConfig::default())
        .await
        .expect("ledger rebuilds");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let page = handle
        .query(Query::TablePage(
            TablePageQuery::new(guard, ledger.path().clone(), None, 10).expect("page"),
        ))
        .await
        .expect("reloaded page");
    let QueryResult::TablePage(page) = page else {
        panic!()
    };
    assert_eq!(page.rows().len(), 1);
    assert_eq!(
        page.rows()[0].row().cells()[0].value(),
        &CellValue::Text("persisted".to_owned())
    );
    stop(shutdown, task).await;
    assert!(file.directory.path().exists());
}

#[tokio::test]
async fn stale_guards_and_batch_limit_fail_without_mutation() {
    let (_file, database) = TestDatabase::open().await;
    let limits = LedgerLimits::new(10, 10, 10, 2, 1024 * 1024, 10, 4).expect("limits");
    let owner = LedgerOwner::open(database, LedgerConfig::new(limits).expect("config"))
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let (ledger, guard) = create(&handle).await;
    let stale = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                WorkspaceGuard::new(workspace(), WorkspaceRevision::ABSENT),
                ledger.clone(),
                None,
                vec![DefectMutation::Create {
                    row: row("stale", "open", None),
                }],
            )
            .expect("batch"),
        ))
        .await
        .expect_err("stale guard");
    assert_eq!(stale.kind(), ErrorKind::Stale);
    let too_large = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard.clone(),
                ledger.clone(),
                None,
                vec![
                    DefectMutation::Create {
                        row: row("one", "open", None),
                    },
                    DefectMutation::Create {
                        row: row("two", "open", None),
                    },
                    DefectMutation::Create {
                        row: row("three", "open", None),
                    },
                ],
            )
            .expect("batch"),
        ))
        .await
        .expect_err("batch limit");
    assert_eq!(too_large.kind(), ErrorKind::ResourceLimit);
    let page = handle
        .query(Query::TablePage(
            TablePageQuery::new(guard, ledger.path().clone(), None, 10).expect("page"),
        ))
        .await
        .expect("page");
    let QueryResult::TablePage(page) = page else {
        panic!()
    };
    assert!(page.rows().is_empty());
    stop(shutdown, task).await;
}

#[tokio::test]
async fn fifo_shutdown_drains_and_the_caller_owns_run_cancellation() {
    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();

    let first_handle = handle.clone();
    let first = tokio::spawn(async move {
        first_handle
            .command(Command::CreateLedger(CreateLedger::new(
                WorkspaceGuard::new(workspace(), WorkspaceRevision::ABSENT),
                LedgerDefinition::new(title("First"), schema()),
            )))
            .await
    });
    tokio::task::yield_now().await;
    let second_handle = handle.clone();
    let second = tokio::spawn(async move {
        second_handle
            .command(Command::CreateLedger(CreateLedger::new(
                WorkspaceGuard::new(workspace(), WorkspaceRevision::new(1)),
                LedgerDefinition::new(title("Second"), schema()),
            )))
            .await
    });
    tokio::task::yield_now().await;
    shutdown.request();
    let run = tokio::spawn(owner.run());
    let first = first
        .await
        .expect("first caller joins")
        .expect("first command");
    let second = second
        .await
        .expect("second caller joins")
        .expect("second command");
    let CommandResult::LedgerCreated { ledger: first, .. } = first else {
        panic!()
    };
    let CommandResult::LedgerCreated { ledger: second, .. } = second else {
        panic!()
    };
    assert_eq!(first.path().code().get(), 1);
    assert_eq!(second.path().code().get(), 2);
    assert_eq!(
        run.await.expect("run task joins").expect("run exits"),
        ServeExit::ShutdownRequested
    );

    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("second owner opens");
    let handle = owner.handle();
    let run = tokio::spawn(owner.run());
    tokio::task::yield_now().await;
    run.abort();
    assert!(
        run.await
            .expect_err("caller aborts owned run")
            .is_cancelled()
    );
    let error = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        handle.query(Query::Workspace(workspace())),
    )
    .await
    .expect("dropped owner wakes handle")
    .expect_err("dropped owner closes admission");
    assert_eq!(error.kind(), ErrorKind::Shutdown);
}

#[tokio::test]
async fn discovers_ledger_only_workspaces_in_bounded_lexical_pages() {
    assert!(WorkspacePageSize::new(0).is_none());
    assert!(WorkspacePageSize::new(257).is_none());
    assert!(serde_json::from_str::<WorkspacePageSize>("0").is_err());
    assert!(serde_json::from_str::<WorkspacePageSize>("257").is_err());
    assert!(
        serde_json::from_value::<WorkspacePageQuery>(serde_json::json!({
            "after": null,
            "limit": 2,
            "unexpected": true
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<WorkspacePage>(serde_json::json!({
            "workspaces": ["beta", "alpha"],
            "next_after": null
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<WorkspacePage>(serde_json::json!({
            "workspaces": ["alpha", "beta"],
            "next_after": "alpha"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<WorkspacePage>(serde_json::json!({
            "workspaces": [],
            "next_after": "alpha"
        }))
        .is_err()
    );

    let (_file, database) = TestDatabase::open().await;
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .expect("owner opens");
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let task = tokio::spawn(owner.run());
    let two = WorkspacePageSize::new(2).expect("valid page size");

    let empty = handle
        .query(Query::WorkspacePage(WorkspacePageQuery::new(None, two)))
        .await
        .expect("empty discovery page");
    let QueryResult::WorkspacePage(empty) = empty else {
        panic!()
    };
    assert!(empty.workspaces().is_empty());
    assert_eq!(empty.next_after(), None);

    for name in ["zeta", "alpha", "beta"] {
        let workspace = WorkspaceName::new(name).expect("workspace");
        handle
            .command(Command::CreateLedger(CreateLedger::new(
                WorkspaceGuard::new(workspace, WorkspaceRevision::ABSENT),
                LedgerDefinition::new(title(name), schema()),
            )))
            .await
            .expect("workspace ledger created");
    }

    let first = handle
        .query(Query::WorkspacePage(WorkspacePageQuery::new(None, two)))
        .await
        .expect("first page");
    let QueryResult::WorkspacePage(first) = first else {
        panic!()
    };
    assert_eq!(
        first
            .workspaces()
            .iter()
            .map(WorkspaceName::as_str)
            .collect::<Vec<_>>(),
        vec!["alpha", "beta"]
    );
    assert_eq!(first.next_after().map(WorkspaceName::as_str), Some("beta"));

    let second = handle
        .query(Query::WorkspacePage(WorkspacePageQuery::new(
            first.next_after().cloned(),
            two,
        )))
        .await
        .expect("second page");
    let QueryResult::WorkspacePage(second) = second else {
        panic!()
    };
    assert_eq!(
        second
            .workspaces()
            .iter()
            .map(WorkspaceName::as_str)
            .collect::<Vec<_>>(),
        vec!["zeta"]
    );
    assert_eq!(second.next_after(), None);
    stop(shutdown, task).await;
}

#[test]
fn row_addresses_emit_r_and_accept_existing_d_references() {
    let ledger = LedgerPath::new(workspace(), LedgerCode::new(1).unwrap());
    let path = DefectPath::new(ledger, DefectCode::new(7).unwrap());
    assert_eq!(path.address(), "L01/R07");
    assert_eq!(serde_json::to_value(&path).unwrap()["path"], "R07");
    assert_eq!("R07".parse::<DefectCode>().unwrap(), path.code());
    assert_eq!("D07".parse::<DefectCode>().unwrap(), path.code());
    for invalid in ["R0", "R00", "R7", "r07", "D7", "R65536"] {
        assert!(invalid.parse::<DefectCode>().is_err(), "{invalid}");
    }
}

#[test]
fn ledger_json_uses_row_terminology_for_reads_mutations_and_purge() {
    let ledger = LedgerPath::new(workspace(), LedgerCode::new(1).unwrap());
    let path = DefectPath::new(ledger.clone(), DefectCode::new(1).unwrap());
    let revision = DefectRevisionPath::new(path.clone(), LogicalRevision::new(1).unwrap());
    let guard = WorkspaceGuard::new(workspace(), WorkspaceRevision::new(2));
    let mutation = CommandResult::BatchApplied {
        ledger: LedgerRevisionPath::new(ledger, LogicalRevision::new(1).unwrap()),
        defects: vec![revision.clone()],
        guard: guard.clone(),
    };
    let json = serde_json::to_value(mutation).unwrap();
    assert!(json["value"].get("defects").is_none());
    assert_eq!(json["value"]["rows"][0]["path"]["path"], "R01");
    let row = DefectRow::new(vec![]).unwrap();
    let view = crate::model::defect_view(revision, row);
    assert_eq!(
        serde_json::to_value(NavigationResult::Defect(view.clone())).unwrap()["result"],
        "row"
    );
    assert_eq!(
        serde_json::to_value(QueryResult::Defect(view)).unwrap()["result"],
        "row"
    );
    let preview = crate::model::purge_preview(guard, PurgeTarget::Defect(path), 0, 1, 3, 3);
    let json = serde_json::to_value(preview).unwrap();
    assert_eq!(json["target"]["kind"], "row");
    assert_eq!(json["rows"], 1);
    assert_eq!(json["row_revisions"], 3);
    assert!(json.get("defects").is_none());
    assert!(json.get("defect_revisions").is_none());
}
