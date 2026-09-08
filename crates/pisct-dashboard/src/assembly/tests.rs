use super::*;
use crate::test_support::Fixture;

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
    assert_eq!(table.rows[0].cells[1], "first line 1\nsecond line 1");
    let exact = table.rows[0].read.location.clone();
    let row = load(&fixture.application, &exact, &cancellation, &mut cache)
        .await
        .unwrap();
    assert!(
        row.activity
            .iter()
            .any(|(key, value)| { key == "detail" && value == "first line 1\nsecond line 1" })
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
