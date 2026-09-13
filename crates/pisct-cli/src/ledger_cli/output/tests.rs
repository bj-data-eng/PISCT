use super::*;
use pisct_ledger::*;

fn created() -> Response {
    let workspace = WorkspaceName::new("example").unwrap();
    Response::LedgerMutation(CommandResult::LedgerCreated {
        ledger: LedgerRevisionPath::new(
            LedgerPath::new(workspace.clone(), LedgerCode::INITIAL),
            LogicalRevision::INITIAL,
        ),
        guard: WorkspaceGuard::new(workspace, WorkspaceRevision::new(7)),
    })
}

fn rendered(response: &Response, json: bool) -> String {
    let mut bytes = Vec::new();
    write_to(response, json, None, &mut bytes).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn ledger_creation_default_shows_address_and_reusable_guard() {
    let text = rendered(&created(), false);
    assert!(text.contains("Created ledger L01/V01"), "{text}");
    assert!(text.contains("Workspace: example"), "{text}");
    assert!(text.contains("Guard: 7"), "{text}");
    assert!(!text.contains("\"result\""), "{text}");
}

#[test]
fn json_creation_preserves_machine_response() {
    let text = rendered(&created(), true);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["result"], "ledger_created");
    assert_eq!(value["value"]["guard"]["revision"], 7);
    assert_eq!(text.lines().count(), 1);
}

#[test]
fn row_default_keeps_multiline_values_readable() {
    let row: DefectView = serde_json::from_value(serde_json::json!({
        "revision": {"path": {"ledger": {"workspace": "example", "path": "L01"}, "path": "D01"}, "revision": 1},
        "row": [{"key": "notes", "value": {"kind": "text", "value": "First line\nSecond line"}}]
    })).unwrap();
    let text = rendered(
        &Response::LedgerNavigation(NavigationResult::Defect(row)),
        false,
    );
    assert!(
        text.contains("  notes:\n    First line\n    Second line\n"),
        "{text}"
    );
    assert!(!text.contains("\\n"), "{text}");
}

#[tokio::test]
async fn ledger_reads_show_schema_sparse_values_progress_and_continuation() {
    use crate::ledger_cli::{input::Inputs, ledger};
    use pisct_host::{Application, Registry};

    let directory = tempfile::tempdir().unwrap();
    let app = Application::new(Registry::new(directory.path().join("registry.db")).unwrap());
    let workspace = WorkspaceName::new("example").unwrap();
    app.create_workspace(workspace.clone(), None, None)
        .await
        .unwrap();
    let schema: LedgerSchema = serde_json::from_value(serde_json::json!([
        {"key":"notes", "label":"Notes", "column_type":{"kind":"text"}, "required":true},
        {"key":"done", "label":"Done", "column_type":{"kind":"boolean"}, "required":false},
        {"key":"count", "label":"Count", "column_type":{"kind":"integer"}, "required":false},
        {"key":"state", "label":"State", "column_type":{"kind":"choice", "options":["open","closed"]}, "required":false},
        {"key":"source", "label":"Source", "column_type":{"kind":"reference"}, "required":false}
    ])).unwrap();
    let mut current = WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::ABSENT);
    let mut first = None;
    for title in ["Plans", "Archive"] {
        let result = app
            .command_ledger(
                &workspace,
                Command::CreateLedger(CreateLedger::new(
                    current,
                    LedgerDefinition::new(LedgerTitle::new(title).unwrap(), schema.clone()),
                )),
            )
            .await
            .unwrap();
        let CommandResult::LedgerCreated { ledger, guard } = result else {
            panic!("creation")
        };
        first.get_or_insert(ledger);
        current = guard;
    }
    let first = first.unwrap();
    let values: DefectRow = serde_json::from_value(serde_json::json!([
        {"key":"count","value":{"kind":"integer","value":-4}},
        {"key":"done","value":{"kind":"boolean","value":true}},
        {"key":"notes","value":{"kind":"text","value":"First\nSecond"}},
        {"key":"source","value":{"kind":"reference","value":"docs/design.md"}},
        {"key":"state","value":{"kind":"choice","value":"open"}}
    ]))
    .unwrap();
    let sparse = DefectRow::new(vec![Cell::new(
        ColumnKey::new("notes").unwrap(),
        CellValue::Text(String::new()),
    )])
    .unwrap();
    let applied = app
        .command_ledger(
            &workspace,
            Command::ApplyLedgerBatch(
                ApplyLedgerBatch::new(
                    current,
                    first.clone(),
                    None,
                    vec![
                        DefectMutation::Create { row: values },
                        DefectMutation::Create { row: sparse },
                    ],
                )
                .unwrap(),
            ),
        )
        .await
        .unwrap();
    let batch_text = rendered(&Response::LedgerMutation(applied.clone()), false);
    assert!(
        batch_text.contains("Applied batch to L01/V01 (2 rows)"),
        "{batch_text}"
    );
    assert!(batch_text.contains("L01/R02/V01"), "{batch_text}");
    let read = app.read_workspace(&workspace).await.unwrap();
    let one = NavigationPageSize::new(1).unwrap();
    let queries = [
        (
            NavigationQuery::Directory(
                LedgerDirectoryQuery::new(workspace.clone(), None, one).unwrap(),
            ),
            vec![
                "L01/V01  Plans  (2 rows)",
                "Guard: 3",
                "More results available.",
            ],
        ),
        (
            NavigationQuery::Status(first.path().clone()),
            vec!["Rows: 2", "done: true = 1", "done: (unset) = 1"],
        ),
        (
            NavigationQuery::Definition(LedgerQuery::new(first.path().clone(), None)),
            vec![
                "Ledger L01/V01  Plans",
                "notes (Notes)  text  required",
                "state (State)  choice: open, closed  optional",
            ],
        ),
        (
            NavigationQuery::Table(LedgerTableQuery::new(first.path().clone(), None, one).unwrap()),
            vec![
                "Row L01/R01/V01",
                "count: -4",
                "done: true",
                "source: docs/design.md",
                "state: open",
                "More results available.",
            ],
        ),
        (
            NavigationQuery::Table(
                LedgerTableQuery::new(first.path().clone(), None, NavigationPageSize::default())
                    .unwrap(),
            ),
            vec!["Row L01/R02/V01", "notes: (empty text)", "done: (unset)"],
        ),
    ];
    for (query, expected) in queries {
        let response = Response::LedgerNavigation(read.navigate_ledger(query).unwrap());
        let text = rendered(&response, false);
        for part in expected {
            assert!(text.contains(part), "missing {part}: {text}");
        }
        assert!(!text.contains("\"result\""), "{text}");
        assert!(serde_json::from_str::<serde_json::Value>(&rendered(&response, true)).is_ok());
    }
    let target = PurgeTarget::Defect(DefectPath::new(first.path().clone(), DefectCode::INITIAL));
    let QueryResult::PurgePreview(preview) = read
        .query_ledger(Query::PurgePreview(target.clone()))
        .unwrap()
    else {
        panic!("preview")
    };
    let text = rendered(&Response::LedgerPurgePreview(preview), false);
    for part in [
        "Purge preview: L01/R01",
        "Rows: 1",
        "Row revisions: 1",
        "Orphaned documents:",
    ] {
        assert!(text.contains(part), "{text}");
    }
    read.shutdown().await.unwrap();

    let response = ledger::execute(
        &app,
        &workspace,
        &ledger::Command::Table {
            ledger: "L01".into(),
            limit: 1,
            continuation: None,
            after: None,
            filters: vec![],
            columns: vec!["notes".into(), "done".into()],
        },
        &mut Inputs::default(),
    )
    .await
    .unwrap();
    let text = rendered(&response, false);
    for part in [
        "Selected columns: notes, done",
        "Row L01/R01/V01",
        "Rows shown: 1",
        "More results available.",
        "Progress (whole ledger)",
    ] {
        assert!(text.contains(part), "{text}");
    }
    assert!(!text.contains("count: -4"), "{text}");
    let CommandResult::BatchApplied { guard, .. } = applied else {
        panic!("batch")
    };
    let purged = app
        .command_ledger(&workspace, Command::Purge(PurgeLedger::new(guard, target)))
        .await
        .unwrap();
    let text = rendered(&Response::LedgerMutation(purged), false);
    assert!(text.contains("Purged L01/R01"), "{text}");
    assert!(text.contains("Guard: 4"), "{text}");
}
