//! The native smoke authority is test-owned and usable without a window server.
mod support;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_smoke_seed_survives_restart_and_leaves_no_authority_owner() {
    tokio::time::timeout(std::time::Duration::from_secs(45), async {
        let directory = tempfile::tempdir().unwrap();
        let state = directory.path().canonicalize().unwrap().join("state.db");
        let host = support::Fixture::start(&state).await;
        let seed = host.seed().await;
        let before = host.status(&seed.project).await;
        assert_eq!(before["snapshot"]["epoch"], seed.epoch);
        let reader = host.inspection().await;
        let response = reader
            .inspect(
                &pisct_host::inspection::Request::workspaces(),
                &pisct_mcp::Shutdown::new(),
            )
            .await
            .unwrap();
        assert!(matches!(
            response,
            pisct_host::inspection::Outcome::Success(_)
        ));
        reader.shutdown().await.unwrap();
        host.shutdown().await;

        let replacement = support::Fixture::start(&state).await;
        let after = replacement.status(&seed.project).await;
        assert_eq!(before, after);
        let ledger = replacement
            .read("status", "ledger", seed.ledger["path"].clone())
            .await;
        assert_eq!(ledger["rows"], 388);
        assert_eq!(ledger["guard"], seed.ledger_guard);
        replacement.shutdown().await;
        assert!(
            !std::path::Path::new(&format!("{}.runtime.json", state.display())).exists(),
            "joined host cleanup removes its exact discovery record"
        );
    })
    .await
    .expect("seed, restart, and owned cleanup finish within the test deadline");
}
