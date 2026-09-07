//! Isolated native smoke data survives reopening without a service.
mod support;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn smoke_seed_survives_reopening_and_reads_do_not_change_workspace_epoch() {
    tokio::time::timeout(std::time::Duration::from_secs(45), async {
        let directory = tempfile::tempdir().unwrap();
        let registry = directory.path().join("registry.db");
        let fixture = support::Fixture::start(&registry).await;
        let seed = fixture.seed().await;
        let before = fixture.status(&seed.project).await;
        assert_eq!(before.epoch(), seed.epoch);
        drop(fixture);
        let reopened = support::Fixture::start(&registry).await;
        assert_eq!(reopened.status(&seed.project).await, before);
        let reader = reopened
            .application
            .read_workspace(seed.project.workspace())
            .await
            .unwrap();
        let pisct_ledger::NavigationResult::Status(status) = reader
            .navigate_ledger(pisct_ledger::NavigationQuery::Status(
                seed.ledger.path().clone(),
            ))
            .unwrap()
        else {
            panic!("ledger status");
        };
        assert_eq!(status.rows(), 388);
        assert_eq!(status.guard(), &seed.ledger_guard);
        reader.shutdown().await.unwrap();
        assert_eq!(reopened.status(&seed.project).await, before);
    })
    .await
    .expect("fixture and readers close before deadline");
}
