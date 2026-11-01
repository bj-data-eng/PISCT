//! Isolated native smoke data uses only registry and ledger operations.
#[path = "support/mutations.rs"]
mod mutations;
mod support;
use support as test_support;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn smoke_seed_reopens_as_a_query_only_ledger_workspace() {
    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("registry.db");
    let fixture = support::Fixture::start(&registry).await;
    let seed = fixture.seed_ledger().await;
    let reader = fixture
        .application
        .read_workspace(&fixture.workspace)
        .await
        .unwrap();
    let ledger = reader
        .navigate_ledger(pisct_ledger::NavigationQuery::Status(
            seed.ledger.path().clone(),
        ))
        .unwrap();
    let pisct_ledger::NavigationResult::Status(ledger) = ledger else {
        panic!("ledger status")
    };
    assert_eq!(ledger.rows(), 40);
    assert_eq!(ledger.guard(), &seed.guard);
    reader.shutdown().await.unwrap();
    let updated = fixture.append_row(seed, 41).await;
    assert!(updated.guard.revision().get() > 0);
}
