use crate::*;

fn workspace() -> WorkspaceName {
    WorkspaceName::new("navigation").unwrap()
}

fn definition(title: &str) -> LedgerDefinition {
    LedgerDefinition::new(
        LedgerTitle::new(title).unwrap(),
        LedgerSchema::new(vec![
            Column::new(
                ColumnKey::new("name").unwrap(),
                ColumnLabel::new("Name").unwrap(),
                ColumnType::Text,
                true,
            ),
            Column::new(
                ColumnKey::new("state").unwrap(),
                ColumnLabel::new("State").unwrap(),
                ColumnType::choice(vec![
                    ChoiceValue::new("open").unwrap(),
                    ChoiceValue::new("closed").unwrap(),
                ])
                .unwrap(),
                true,
            ),
            Column::new(
                ColumnKey::new("count").unwrap(),
                ColumnLabel::new("Count").unwrap(),
                ColumnType::Integer,
                true,
            ),
            Column::new(
                ColumnKey::new("source").unwrap(),
                ColumnLabel::new("Source").unwrap(),
                ColumnType::Reference,
                false,
            ),
            Column::new(
                ColumnKey::new("verified").unwrap(),
                ColumnLabel::new("Verified").unwrap(),
                ColumnType::Boolean,
                false,
            ),
        ])
        .unwrap(),
    )
}

fn row(name: &str, state: &str) -> DefectRow {
    DefectRow::new(vec![
        Cell::new(ColumnKey::new("count").unwrap(), CellValue::Integer(17)),
        Cell::new(
            ColumnKey::new("name").unwrap(),
            CellValue::Text(name.into()),
        ),
        Cell::new(
            ColumnKey::new("source").unwrap(),
            CellValue::Reference(ReferenceValue::new("P01/I01").unwrap()),
        ),
        Cell::new(
            ColumnKey::new("state").unwrap(),
            CellValue::Choice(ChoiceValue::new(state).unwrap()),
        ),
        Cell::new(
            ColumnKey::new("verified").unwrap(),
            CellValue::Boolean(state == "closed"),
        ),
    ])
    .unwrap()
}

#[tokio::test]
async fn directory_and_table_navigation_use_snapshot_guards_and_preserve_exact_reads() {
    let directory = tempfile::tempdir().unwrap();
    let database = pisct_db::Database::open(directory.path().join("ledger.db"))
        .await
        .unwrap();
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .unwrap();
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let actor = tokio::spawn(owner.run());
    let NavigationResult::Directory(empty) = handle
        .navigate(NavigationQuery::Directory(
            LedgerDirectoryQuery::new(workspace(), None, NavigationPageSize::default()).unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("directory result")
    };
    assert_eq!(empty.guard().revision(), WorkspaceRevision::ABSENT);
    assert!(empty.ledgers().is_empty());
    let CommandResult::LedgerCreated { ledger, guard } = handle
        .command(Command::CreateLedger(CreateLedger::new(
            empty.guard().clone(),
            definition("Parity"),
        )))
        .await
        .unwrap()
    else {
        panic!("created ledger")
    };
    let CommandResult::BatchApplied { defects, guard, .. } = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                None,
                vec![
                    DefectMutation::Create {
                        row: row("one", "open"),
                    },
                    DefectMutation::Create {
                        row: row("two", "closed"),
                    },
                ],
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("batch applied")
    };
    let NavigationResult::Table(first) = handle
        .navigate(NavigationQuery::Table(
            LedgerTableQuery::new(
                ledger.path().clone(),
                None,
                NavigationPageSize::new(1).unwrap(),
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("table first page")
    };
    assert_eq!(first.guard(), &guard);
    assert_eq!(first.definition(), &definition("Parity"));
    assert_eq!(first.rows()[0].row(), &row("one", "open"));
    assert_eq!(
        first
            .progress()
            .iter()
            .map(ProgressCount::count)
            .sum::<usize>(),
        4
    );
    let cursor = first.next().cloned().expect("second page");
    let NavigationResult::Table(second) = handle
        .navigate(NavigationQuery::Table(
            LedgerTableQuery::new(
                ledger.path().clone(),
                Some(cursor.clone()),
                NavigationPageSize::new(1).unwrap(),
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("table continuation")
    };
    assert_eq!(second.rows()[0].row(), &row("two", "closed"));
    assert!(second.next().is_none());
    assert_eq!(second.ledger(), first.ledger());

    let mut changed_columns = definition("Renamed").schema().columns().to_vec();
    changed_columns.push(Column::new(
        ColumnKey::new("checked").unwrap(),
        ColumnLabel::new("Checked").unwrap(),
        ColumnType::Boolean,
        false,
    ));
    let changed = LedgerDefinition::new(
        LedgerTitle::new("Renamed").unwrap(),
        LedgerSchema::new(changed_columns).unwrap(),
    );
    let CommandResult::BatchApplied {
        ledger: revised, ..
    } = handle
        .command(Command::ApplyLedgerBatch(
            ApplyLedgerBatch::new(
                guard,
                ledger.clone(),
                Some(changed.clone()),
                vec![DefectMutation::Replace {
                    target: defects[0].clone(),
                    row: row("one revised", "closed"),
                }],
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("updated schema and row")
    };
    let error = handle
        .navigate(NavigationQuery::Table(
            LedgerTableQuery::new(
                ledger.path().clone(),
                Some(cursor),
                NavigationPageSize::default(),
            )
            .unwrap(),
        ))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Stale);

    let NavigationResult::Definition(old_definition) = handle
        .navigate(NavigationQuery::Definition(LedgerQuery::new(
            ledger.path().clone(),
            Some(ledger.revision()),
        )))
        .await
        .unwrap()
    else {
        panic!("exact definition")
    };
    assert_eq!(old_definition.definition(), &definition("Parity"));
    let NavigationResult::Defect(old_row) = handle
        .navigate(NavigationQuery::Defect(DefectQuery::new(
            defects[0].path().clone(),
            Some(defects[0].revision()),
        )))
        .await
        .unwrap()
    else {
        panic!("exact row")
    };
    assert_eq!(old_row.row(), &row("one", "open"));
    let NavigationResult::Defect(current_row) = handle
        .navigate(NavigationQuery::Defect(DefectQuery::new(
            defects[0].path().clone(),
            None,
        )))
        .await
        .unwrap()
    else {
        panic!("current row")
    };
    assert_eq!(current_row.row(), &row("one revised", "closed"));
    let NavigationResult::Status(status) = handle
        .navigate(NavigationQuery::Status(ledger.path().clone()))
        .await
        .unwrap()
    else {
        panic!("current status")
    };
    assert_eq!(status.ledger(), &revised);
    assert_eq!(status.rows(), 2);
    let forged =
        LedgerTableCursor::new(status.guard().clone(), ledger.clone(), DefectCode::INITIAL)
            .unwrap();
    let error = handle
        .navigate(NavigationQuery::Table(
            LedgerTableQuery::new(
                ledger.path().clone(),
                Some(forged),
                NavigationPageSize::default(),
            )
            .unwrap(),
        ))
        .await
        .unwrap_err();
    assert_eq!(
        error.kind(),
        ErrorKind::Stale,
        "same workspace epoch cannot authorize a different schema revision"
    );
    let NavigationResult::Definition(current_definition) = handle
        .navigate(NavigationQuery::Definition(LedgerQuery::new(
            ledger.path().clone(),
            None,
        )))
        .await
        .unwrap()
    else {
        panic!("current definition")
    };
    assert_eq!(current_definition.definition(), &changed);
    shutdown.request();
    assert_eq!(actor.await.unwrap().unwrap(), ServeExit::ShutdownRequested);
}

#[tokio::test]
async fn ledger_directory_pages_are_ordered_and_reject_mutation_between_pages() {
    let directory = tempfile::tempdir().unwrap();
    let database = pisct_db::Database::open(directory.path().join("directory.db"))
        .await
        .unwrap();
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .unwrap();
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let actor = tokio::spawn(owner.run());
    let mut guard = WorkspaceGuard::new(workspace(), WorkspaceRevision::ABSENT);
    for title in ["First", "Second", "Third"] {
        let CommandResult::LedgerCreated { guard: next, .. } = handle
            .command(Command::CreateLedger(CreateLedger::new(
                guard,
                definition(title),
            )))
            .await
            .unwrap()
        else {
            panic!("create ledger")
        };
        guard = next;
    }
    let NavigationResult::Directory(first) = handle
        .navigate(NavigationQuery::Directory(
            LedgerDirectoryQuery::new(workspace(), None, NavigationPageSize::new(2).unwrap())
                .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("directory first page")
    };
    assert_eq!(
        first
            .ledgers()
            .iter()
            .map(|summary| summary.title().as_str())
            .collect::<Vec<_>>(),
        ["First", "Second"]
    );
    assert_eq!(first.guard(), &guard);
    let cursor = first.next().cloned().unwrap();
    let NavigationResult::Directory(last) = handle
        .navigate(NavigationQuery::Directory(
            LedgerDirectoryQuery::new(
                workspace(),
                Some(cursor.clone()),
                NavigationPageSize::new(2).unwrap(),
            )
            .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("directory continuation")
    };
    assert_eq!(last.ledgers().len(), 1);
    assert_eq!(last.ledgers()[0].ledger().address(), "L03/V01");
    assert!(last.next().is_none());
    handle
        .command(Command::CreateLedger(CreateLedger::new(
            guard,
            definition("Fourth"),
        )))
        .await
        .unwrap();
    let error = handle
        .navigate(NavigationQuery::Directory(
            LedgerDirectoryQuery::new(workspace(), Some(cursor), NavigationPageSize::default())
                .unwrap(),
        ))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Stale);
    shutdown.request();
    actor.await.unwrap().unwrap();
}

#[test]
fn navigation_constructor_and_json_reject_foreign_cursors_and_invalid_limits() {
    assert_eq!(NavigationPageSize::default().get(), 32);
    assert!(NavigationPageSize::new(128).is_some());
    assert!(NavigationPageSize::new(0).is_none());
    assert!(NavigationPageSize::new(129).is_none());
    let other = WorkspaceName::new("other").unwrap();
    let cursor = LedgerDirectoryCursor::new(
        WorkspaceGuard::new(other, WorkspaceRevision::new(1)),
        LedgerCode::INITIAL,
    );
    assert!(
        LedgerDirectoryQuery::new(workspace(), Some(cursor), NavigationPageSize::default())
            .is_err()
    );
    let ledger = LedgerRevisionPath::new(
        LedgerPath::new(workspace(), LedgerCode::INITIAL),
        LogicalRevision::INITIAL,
    );
    assert!(
        LedgerTableCursor::new(
            WorkspaceGuard::new(
                WorkspaceName::new("other").unwrap(),
                WorkspaceRevision::new(1)
            ),
            ledger.clone(),
            DefectCode::INITIAL,
        )
        .is_err()
    );
    let table_cursor = LedgerTableCursor::new(
        WorkspaceGuard::new(workspace(), WorkspaceRevision::new(1)),
        ledger,
        DefectCode::INITIAL,
    )
    .unwrap();
    assert!(
        LedgerTableQuery::new(
            LedgerPath::new(workspace(), LedgerCode::new(2).unwrap()),
            Some(table_cursor),
            NavigationPageSize::default(),
        )
        .is_err()
    );
    let valid = serde_json::json!({"workspace": "navigation"});
    let query: LedgerDirectoryQuery = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(query.limit().get(), 32);
    for limit in [0, 129] {
        let mut invalid = valid.clone();
        invalid["limit"] = limit.into();
        assert!(serde_json::from_value::<LedgerDirectoryQuery>(invalid).is_err());
    }
    let mut invalid = valid;
    invalid["unknown"] = true.into();
    assert!(serde_json::from_value::<LedgerDirectoryQuery>(invalid).is_err());
}

#[cfg(feature = "json-schema")]
#[test]
fn schema_feature_exposes_closed_canonical_wires_without_changing_serialization() {
    fn resolved<'a>(
        root: &'a serde_json::Value,
        value: &'a serde_json::Value,
    ) -> &'a serde_json::Value {
        match value.get("$ref").and_then(serde_json::Value::as_str) {
            Some(reference) => resolved(
                root,
                root.pointer(reference.strip_prefix('#').unwrap()).unwrap(),
            ),
            None => value,
        }
    }
    let schema = serde_json::to_value(schemars::schema_for!(LedgerDirectoryQuery)).unwrap();
    let query = resolved(&schema, &schema);
    assert_eq!(query["additionalProperties"], false);
    let limit = resolved(&schema, &query["properties"]["limit"]);
    assert_eq!(limit["minimum"], 1);
    assert_eq!(limit["maximum"], 128);
    assert_eq!(query["properties"]["limit"]["default"], 32);
    let schema = serde_json::to_value(schemars::schema_for!(LedgerPath)).unwrap();
    let path = resolved(&schema, &schema);
    assert_eq!(path["additionalProperties"], false);
    assert!(path["properties"].get("workspace").is_some());
    assert!(path["properties"].get("path").is_some());
    assert!(path["properties"].get("code").is_none());
    let wire = serde_json::json!({"workspace": "navigation", "path": "L01"});
    assert_eq!(
        serde_json::to_value(serde_json::from_value::<LedgerPath>(wire.clone()).unwrap()).unwrap(),
        wire
    );
    let schema = serde_json::to_value(schemars::schema_for!(Command)).unwrap();
    assert_eq!(schema["oneOf"].as_array().unwrap().len(), 3);
    let schema = serde_json::to_value(schemars::schema_for!(NavigationResult)).unwrap();
    assert_eq!(schema["oneOf"].as_array().unwrap().len(), 6);
    assert!(serde_json::from_value::<ApplyLedgerBatch>(serde_json::json!({"extra":true})).is_err());
}

#[tokio::test]
async fn workspace_name_navigation_is_guarded_without_content_revision_coupling() {
    let directory = tempfile::tempdir().unwrap();
    let database = pisct_db::Database::open(directory.path().join("names.db"))
        .await
        .unwrap();
    let owner = LedgerOwner::open(database, LedgerConfig::default())
        .await
        .unwrap();
    let handle = owner.handle();
    let shutdown = owner.shutdown();
    let actor = tokio::spawn(owner.run());
    let NavigationResult::Workspaces(empty) = handle
        .navigate(NavigationQuery::Workspaces(
            WorkspaceNamesNavigationQuery::new(),
        ))
        .await
        .unwrap()
    else {
        panic!("workspace names")
    };
    assert!(empty.workspaces().is_empty());
    assert!(empty.guard().workspaces().is_empty());
    assert!(empty.next().is_none());
    let names = ["bravo", "alpha", "charlie"];
    let mut alpha_guard = None;
    for name in names {
        let CommandResult::LedgerCreated { guard, .. } = handle
            .command(Command::CreateLedger(CreateLedger::new(
                WorkspaceGuard::new(WorkspaceName::new(name).unwrap(), WorkspaceRevision::ABSENT),
                definition(name),
            )))
            .await
            .unwrap()
        else {
            panic!("created ledger")
        };
        if name == "alpha" {
            alpha_guard = Some(guard);
        }
    }
    let NavigationResult::Workspaces(first) = handle
        .navigate(NavigationQuery::Workspaces(
            WorkspaceNamesNavigationQuery::new().with_limit(NavigationPageSize::new(2).unwrap()),
        ))
        .await
        .unwrap()
    else {
        panic!("first names page")
    };
    assert_eq!(
        first
            .workspaces()
            .iter()
            .map(WorkspaceName::as_str)
            .collect::<Vec<_>>(),
        ["alpha", "bravo"]
    );
    let cursor = first.next().unwrap().clone();
    assert_eq!(cursor.after().as_str(), "bravo");
    assert_eq!(first.guard().workspaces().len(), 3);
    handle
        .command(Command::CreateLedger(CreateLedger::new(
            alpha_guard.unwrap(),
            definition("Other ledger"),
        )))
        .await
        .unwrap();
    let continued = WorkspaceNamesNavigationQuery::new()
        .continuing(cursor.clone())
        .unwrap();
    let NavigationResult::Workspaces(last) = handle
        .navigate(NavigationQuery::Workspaces(continued.clone()))
        .await
        .unwrap()
    else {
        panic!("last names page")
    };
    assert_eq!(last.guard(), first.guard());
    assert_eq!(
        last.workspaces()
            .iter()
            .map(WorkspaceName::as_str)
            .collect::<Vec<_>>(),
        ["charlie"]
    );
    assert!(last.next().is_none());
    let NavigationResult::Workspaces(guarded_start) = handle
        .navigate(NavigationQuery::Workspaces(
            WorkspaceNamesNavigationQuery::new()
                .with_guard(first.guard().clone())
                .unwrap(),
        ))
        .await
        .unwrap()
    else {
        panic!("guarded restart")
    };
    assert_eq!(guarded_start.workspaces().len(), 3);
    handle
        .command(Command::CreateLedger(CreateLedger::new(
            WorkspaceGuard::new(
                WorkspaceName::new("delta").unwrap(),
                WorkspaceRevision::ABSENT,
            ),
            definition("New workspace"),
        )))
        .await
        .unwrap();
    assert_eq!(
        handle
            .navigate(NavigationQuery::Workspaces(continued))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::Stale
    );
    assert_eq!(
        handle
            .navigate(NavigationQuery::Workspaces(
                WorkspaceNamesNavigationQuery::new()
                    .with_guard(empty.guard().clone())
                    .unwrap(),
            ))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::Stale
    );
    shutdown.request();
    assert_eq!(actor.await.unwrap().unwrap(), ServeExit::ShutdownRequested);
}

#[test]
fn workspace_name_guards_reject_noncanonical_and_over_limit_inputs() {
    let names = (0..WorkspaceNamesGuard::MAX_WORKSPACES)
        .map(|index| WorkspaceName::new(format!("w{index:04}")).unwrap())
        .collect::<Vec<_>>();
    let guard = WorkspaceNamesGuard::new(names.clone().into_boxed_slice()).unwrap();
    let mut over_limit = names;
    over_limit.push(WorkspaceName::new("w4096").unwrap());
    assert_eq!(
        WorkspaceNamesGuard::new(over_limit.into_boxed_slice())
            .unwrap_err()
            .kind(),
        ErrorKind::ResourceLimit
    );
    let alpha = WorkspaceName::new("alpha").unwrap();
    let bravo = WorkspaceName::new("bravo").unwrap();
    for names in [
        vec![alpha.clone(), alpha.clone()],
        vec![bravo, alpha.clone()],
    ] {
        assert!(WorkspaceNamesGuard::new(names.into_boxed_slice()).is_err());
    }
    assert!(WorkspaceNamesCursor::new(guard.clone(), alpha).is_err());
    let after = WorkspaceNamesCursor::new(guard, WorkspaceName::new("w0000").unwrap()).unwrap();
    let empty_guard = WorkspaceNamesGuard::new(Box::new([])).unwrap();
    assert!(
        WorkspaceNamesNavigationQuery::new()
            .with_guard(empty_guard)
            .unwrap()
            .continuing(after)
            .is_err()
    );
    assert!(serde_json::from_str::<WorkspaceNamesGuard>(r#"{"workspaces":["z","a"]}"#).is_err());
    assert!(
        serde_json::from_str::<WorkspaceNamesCursor>(
            r#"{"guard":{"workspaces":["a"]},"after":"b"}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<WorkspaceNamesNavigationQuery>(r#"{"unexpected":true}"#).is_err()
    );
    let query: WorkspaceNamesNavigationQuery = serde_json::from_str("{}").unwrap();
    assert_eq!(query.limit(), NavigationPageSize::default());
}
