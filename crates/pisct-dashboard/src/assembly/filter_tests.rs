use super::*;
use crate::test_support::{Fixture, LedgerSeed};
use serde_json::json;

fn choice(value: &str) -> ledger::ProgressValue {
    ledger::ProgressValue::Choice(ledger::ChoiceValue::new(value).unwrap())
}

fn filters(values: &[(&str, Vec<ledger::ProgressValue>)]) -> ChoiceFilters {
    values
        .iter()
        .map(|(column, values)| {
            (
                ledger::ColumnKey::new(*column).unwrap(),
                values.iter().cloned().collect(),
            )
        })
        .collect()
}

fn definition() -> ledger::LedgerDefinition {
    serde_json::from_value(json!({"title":"Filter fixture", "schema":[
        {"key":"enabled","label":"Enabled?","column_type":{"kind":"boolean"},"required":false},
        {"key":"phase","label":"Disposition","column_type":{"kind":"choice","options":["open","done","unset"]},"required":false},
        {"key":"title","label":"Summary","column_type":{"kind":"text"},"required":true}
    ]})).unwrap()
}

fn row(index: usize, padding: usize) -> ledger::DefectRow {
    let mut cells = Vec::new();
    if !index.is_multiple_of(4) {
        cells.push(json!({"key":"enabled","value":{"kind":"boolean","value":index % 4 == 2}}));
    }
    if !index.is_multiple_of(3) {
        cells.push(json!({"key":"phase","value":{"kind":"choice","value":if index % 3 == 1 {"unset"} else {"open"}}}));
    }
    cells.push(json!({"key":"title","value":{"kind":"text","value":format!("Row {index:02} {}", "x".repeat(padding))}}));
    serde_json::from_value(json!(cells)).unwrap()
}

async fn seed(fixture: &Fixture, padding: usize) -> LedgerSeed {
    let reader = fixture
        .application
        .read_workspace(&fixture.workspace)
        .await
        .unwrap();
    let ledger::NavigationResult::Directory(directory) = reader
        .navigate_ledger(ledger::NavigationQuery::Directory(
            ledger::LedgerDirectoryQuery::new(
                fixture.workspace.clone(),
                None,
                ledger::NavigationPageSize::default(),
            )
            .unwrap(),
        ))
        .unwrap()
    else {
        panic!("directory");
    };
    reader.shutdown().await.unwrap();
    let ledger::CommandResult::LedgerCreated { ledger, guard } = fixture
        .application
        .command_ledger(
            &fixture.workspace,
            ledger::Command::CreateLedger(ledger::CreateLedger::new(
                directory.guard().clone(),
                definition(),
            )),
        )
        .await
        .unwrap()
    else {
        panic!("created ledger");
    };
    let rows = (1..=96)
        .map(|index| ledger::DefectMutation::Create {
            row: row(index, padding),
        })
        .collect();
    let ledger::CommandResult::BatchApplied { ledger, guard, .. } = fixture
        .application
        .command_ledger(
            &fixture.workspace,
            ledger::Command::ApplyLedgerBatch(
                ledger::ApplyLedgerBatch::new(guard, ledger, None, rows).unwrap(),
            ),
        )
        .await
        .unwrap()
    else {
        panic!("created rows");
    };
    LedgerSeed { ledger, guard }
}

fn filtered_location(fixture: &Fixture, seed: &LedgerSeed, selected: ChoiceFilters) -> Location {
    let mut location =
        address(&format!("{}/{}", fixture.workspace, seed.ledger.path()), "").unwrap();
    let Location::Ledger { filters, .. } = &mut location else {
        panic!("ledger location");
    };
    *filters = selected;
    location
}

fn codes(table: &crate::model::Table) -> Vec<u16> {
    table
        .rows
        .iter()
        .map(|row| {
            let Location::Ledger { request, .. } = &row.read.location else {
                panic!("row location");
            };
            let ledger::NavigationQuery::Defect(query) = request.as_ref() else {
                panic!("row query");
            };
            query.path().code().get()
        })
        .collect()
}

#[tokio::test]
async fn choice_filter_scans_beyond_owner_pages_without_skipping_matches() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = seed(&fixture, 0).await;
    let selected = filters(&[("enabled", vec![ledger::ProgressValue::Boolean(false)])]);
    let location = filtered_location(&fixture, &seed, selected.clone());
    let cancel = CancellationToken::new();
    let mut cache = Cache::new(64 * 1024 * 1024);
    let first = load(&fixture.application, &location, &cancel, &mut cache)
        .await
        .unwrap()
        .table
        .unwrap();
    assert_eq!(codes(&first), (1..=63).step_by(2).collect::<Vec<_>>());
    assert_eq!(first.total_rows, 96);
    assert_eq!(first.filters, selected);
    let enabled = first
        .progress
        .iter()
        .find(|group| group.column.as_str() == "enabled")
        .unwrap();
    assert_eq!(
        enabled.values,
        [
            (ledger::ProgressValue::Boolean(false), 48),
            (ledger::ProgressValue::Boolean(true), 24),
            (ledger::ProgressValue::Unset, 24),
        ]
    );
    let first_page = first.first_page.clone().unwrap();
    let next = first.next.as_ref().unwrap().location.clone();
    let Location::Ledger {
        request, filters, ..
    } = &next
    else {
        panic!("table continuation");
    };
    assert_eq!(filters, &selected);
    let ledger::NavigationQuery::Table(query) = request.as_ref() else {
        panic!("table query");
    };
    let cursor = query.continuation().unwrap();
    assert_eq!(cursor.after().get(), 63);
    assert_eq!(cursor.guard(), &seed.guard);
    assert_eq!(cursor.ledger(), &seed.ledger);
    let second = load(&fixture.application, &next, &cancel, &mut cache)
        .await
        .unwrap()
        .table
        .unwrap();
    assert_eq!(codes(&second), (65..=95).step_by(2).collect::<Vec<_>>());
    assert!(second.next.is_none());
    assert_eq!(second.filters, selected);
    let back = load(&fixture.application, &first_page, &cancel, &mut cache)
        .await
        .unwrap()
        .table
        .unwrap();
    assert_eq!(codes(&back), codes(&first));
    assert_eq!(back.filters, selected);
    let refreshed = fresh_location(&next);
    let Location::Ledger {
        request, filters, ..
    } = &refreshed
    else {
        panic!("fresh table");
    };
    assert!(matches!(
        request.as_ref(),
        ledger::NavigationQuery::Status(_)
    ));
    assert_eq!(filters, &selected);

    fixture
        .application
        .command_ledger(
            &fixture.workspace,
            ledger::Command::CreateLedger(ledger::CreateLedger::new(seed.guard, definition())),
        )
        .await
        .unwrap();
    let error = load(&fixture.application, &next, &cancel, &mut cache)
        .await
        .expect_err("stale filtered continuation");
    assert_eq!(error.kind(), ErrorKind::Inspection);
}

#[tokio::test]
async fn choice_filter_distinguishes_unset_and_choice_values_and_combines_fields() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = seed(&fixture, 0).await;
    let cancel = CancellationToken::new();
    let mut cache = Cache::new(64 * 1024 * 1024);
    for (selected, expected) in [
        (
            filters(&[("phase", vec![ledger::ProgressValue::Unset])]),
            (3..=96).step_by(3).collect::<Vec<_>>(),
        ),
        (
            filters(&[("phase", vec![choice("unset")])]),
            (1..=94).step_by(3).collect(),
        ),
        (
            filters(&[
                ("phase", vec![ledger::ProgressValue::Unset, choice("unset")]),
                ("enabled", vec![ledger::ProgressValue::Boolean(false)]),
            ]),
            (1..=96)
                .filter(|index| index % 2 == 1 && index % 3 != 2)
                .collect(),
        ),
    ] {
        let location = filtered_location(&fixture, &seed, selected.clone());
        let table = load(&fixture.application, &location, &cancel, &mut cache)
            .await
            .unwrap()
            .table
            .unwrap();
        assert_eq!(codes(&table), expected);
        assert_eq!(table.filters, selected);
        assert!(table.next.is_none());
        assert_eq!(table.columns, ["Enabled?", "Disposition", "Summary"]);
        assert_eq!(table.total_rows, 96);
        let phase = table
            .progress
            .iter()
            .find(|group| group.column.as_str() == "phase")
            .unwrap();
        assert_eq!(
            phase.values,
            [
                (choice("open"), 32),
                (choice("unset"), 32),
                (ledger::ProgressValue::Unset, 32)
            ]
        );
    }
}

#[tokio::test]
async fn choice_filter_prunes_values_that_no_longer_belong_to_the_schema() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = seed(&fixture, 0).await;
    let selected = filters(&[
        (
            "phase",
            vec![
                choice("open"),
                choice("removed"),
                ledger::ProgressValue::Boolean(false),
            ],
        ),
        ("title", vec![choice("open")]),
        ("removed", vec![ledger::ProgressValue::Unset]),
    ]);
    let location = filtered_location(&fixture, &seed, selected);
    let table = load(
        &fixture.application,
        &location,
        &CancellationToken::new(),
        &mut Cache::new(64 * 1024 * 1024),
    )
    .await
    .unwrap()
    .table
    .unwrap();
    let expected = filters(&[("phase", vec![choice("open")])]);
    assert_eq!(table.filters, expected);
    assert_eq!(codes(&table), (2..=95).step_by(3).collect::<Vec<_>>());
    let Location::Ledger { filters, .. } = table.first_page.unwrap() else {
        panic!("first page");
    };
    assert_eq!(filters, expected);
}

#[tokio::test]
async fn choice_filter_charges_examined_rows_even_when_none_match() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = Fixture::start(&directory.path().join("registry.db")).await;
    let seed = seed(&fixture, 1024).await;
    let cancel = CancellationToken::new();
    let plain = filtered_location(&fixture, &seed, ChoiceFilters::default());
    let page = load(
        &fixture.application,
        &plain,
        &cancel,
        &mut Cache::new(64 * 1024),
    )
    .await
    .unwrap();
    assert_eq!(page.table.as_ref().unwrap().rows.len(), 32);
    drop(page);
    let filtered = filtered_location(&fixture, &seed, filters(&[("phase", vec![choice("done")])]));
    let error = load(
        &fixture.application,
        &filtered,
        &cancel,
        &mut Cache::new(64 * 1024),
    )
    .await
    .map(|_| ())
    .expect_err("a scan cannot bypass its source budget by discarding rows");
    assert_eq!(error.kind(), ErrorKind::ResourceLimit);
}
