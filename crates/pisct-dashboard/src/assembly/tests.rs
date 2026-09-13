use super::*;
use crate::test_support::Fixture;

fn choice(value: &str) -> ledger::ProgressValue {
    ledger::ProgressValue::Choice(ledger::ChoiceValue::new(value).unwrap())
}

#[tokio::test]
async fn exact_revision_displays_markdown_heading_and_source_controls() {
    use egui_kittest::{Harness, kittest::Queryable};
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let row = serde_json::from_value(serde_json::json!([
        {"key":"detail","value":{"kind":"text","value":"# Readable plan\n\nA **clear** outcome.\n"}},
        {"key":"state","value":{"kind":"choice","value":"open"}},
        {"key":"summary","value":{"kind":"text","value":"Markdown example"}}
    ])).unwrap();
    let batch = ledger::ApplyLedgerBatch::new(
        seed.guard,
        seed.ledger,
        None,
        vec![ledger::DefectMutation::Create { row }],
    )
    .unwrap();
    fixture
        .application
        .command_ledger(&fixture.workspace, ledger::Command::ApplyLedgerBatch(batch))
        .await
        .unwrap();
    let location = address("dashboard-ledger/L01/R41/V01", "").unwrap();
    let snapshot = load(
        &fixture.application,
        &location,
        &CancellationToken::new(),
        &mut Cache::new(64 * 1024 * 1024),
    )
    .await
    .unwrap();
    let mut widgets = crate::widgets::WidgetState::default();
    widgets.accept(&snapshot);
    let mut search = String::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui(|ui| {
            widgets.show(ui, &snapshot, &mut search, false);
        });
    harness.run();
    assert!(
        harness.query_by_label("Readable plan").is_some(),
        "exact text values should render Markdown headings"
    );
    assert!(
        harness.query_all_by_label("Source").next().is_some(),
        "original Markdown must remain inspectable"
    );
}

#[tokio::test]
async fn ledger_table_preserves_exact_rows_lf_text_and_current_schema() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let cancellation = CancellationToken::new();
    let mut cache = Cache::new(64 * 1024 * 1024);

    let workspace = load(
        &fixture.application,
        &Location::Workspace(fixture.workspace.to_string()),
        &cancellation,
        &mut cache,
    )
    .await
    .unwrap();
    assert_eq!(workspace.navigation.len(), 1);

    let table_location =
        address(&format!("{}/{}", fixture.workspace, seed.ledger.path()), "").unwrap();
    let table = load(
        &fixture.application,
        &table_location,
        &cancellation,
        &mut cache,
    )
    .await
    .unwrap()
    .table
    .unwrap();
    assert_eq!(table.columns, ["Summary", "Detail", "State"]);
    assert_eq!(table.choice_columns, [false, false, true]);
    assert_eq!(table.total_rows, 40);
    assert_eq!(table.progress.len(), 1);
    assert_eq!(table.progress[0].column.as_str(), "state");
    assert_eq!(
        table.progress[0].values,
        [(choice("closed"), 20), (choice("open"), 20)]
    );
    assert_eq!(table.rows[0].cells[1], "first line 1\nsecond line 1");
    let exact = table.rows[0].read.location.clone();
    let row = load(&fixture.application, &exact, &cancellation, &mut cache)
        .await
        .unwrap();
    assert!(
        row.exact_fields.as_ref().unwrap()
            .iter()
            .any(|field| { field.key == "detail" && matches!(&field.value, crate::model::ExactValue::Text(value) if value == "first line 1\nsecond line 1") })
    );
}

#[tokio::test]
async fn stale_table_continuation_rejects_a_later_workspace_revision() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let cancellation = CancellationToken::new();
    let mut cache = Cache::new(64 * 1024 * 1024);
    let location = address(&format!("{}/{}", fixture.workspace, seed.ledger.path()), "").unwrap();
    let page = load(&fixture.application, &location, &cancellation, &mut cache)
        .await
        .unwrap()
        .table
        .unwrap();
    let continuation = page.next.expect("fixture spans two table pages").location;
    fixture.append_row(seed, 41).await;

    let error = load(
        &fixture.application,
        &continuation,
        &cancellation,
        &mut cache,
    )
    .await
    .expect_err("continuation guard cannot cross a later workspace revision");
    assert_eq!(error.kind(), ErrorKind::Inspection);
}

#[tokio::test]
async fn refreshing_ledger_views_discovers_new_empty_ledgers() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let cancellation = CancellationToken::new();
    let mut cache = Cache::new(64 * 1024 * 1024);
    let location = address(&format!("{}/{}", fixture.workspace, seed.ledger.path()), "").unwrap();
    let before = load(&fixture.application, &location, &cancellation, &mut cache)
        .await
        .unwrap();
    let exact_row = before.table.as_ref().unwrap().rows[0].read.location.clone();
    let definition = serde_json::from_value(serde_json::json!({
        "title": "New empty ledger",
        "schema": [{"key":"title","label":"Title","column_type":{"kind":"text"},"required":true}]
    }))
    .unwrap();
    fixture
        .application
        .command_ledger(
            &fixture.workspace,
            ledger::Command::CreateLedger(ledger::CreateLedger::new(seed.guard, definition)),
        )
        .await
        .unwrap();

    for selected in [
        fresh_location(&location),
        exact_row,
        address(&format!("{}/L01/V01", fixture.workspace), "").unwrap(),
    ] {
        let refreshed = load(&fixture.application, &selected, &cancellation, &mut cache)
            .await
            .unwrap();
        assert_eq!(
            refreshed.navigation_parent.as_deref(),
            Some("dashboard-ledger")
        );
        assert_eq!(
            refreshed
                .navigation
                .iter()
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>(),
            ["dashboard-ledger/L01", "dashboard-ledger/L02"]
        );
        assert_eq!(refreshed.navigation[1].title, "L02 · New empty ledger");
        assert!(refreshed.navigation.iter().all(|node| node.children_loaded));
        if let Some(table) = refreshed.table {
            assert_eq!(table.rows[0].cells[1], "first line 1\nsecond line 1");
            assert_eq!(table.rows.len(), before.table.as_ref().unwrap().rows.len());
        } else if let Some(fields) = refreshed.exact_fields {
            assert!(fields.iter().any(|field| {
                matches!(&field.value, crate::model::ExactValue::Text(value) if value == "first line 1\nsecond line 1")
            }));
        } else {
            assert!(!refreshed.activity.is_empty());
        }
    }
}
