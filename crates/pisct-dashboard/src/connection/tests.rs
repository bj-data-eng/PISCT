use super::*;

#[tokio::test]
async fn explicit_shutdown_propagates_a_failed_owned_join() {
    let failed_join = tokio::spawn(async { panic!("controlled protocol owner failure") })
        .await
        .unwrap_err();
    let cleanup = Err(DashboardError::with_source(
        ErrorKind::Shutdown,
        failed_join,
    ));
    let error = finish_session(Ok(()), cleanup, true).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Shutdown);
    assert!(std::error::Error::source(&error).is_some());
    assert!(
        error
            .to_string()
            .contains("controlled protocol owner failure")
    );
}

#[test]
fn explicit_shutdown_succeeds_after_successful_owned_drain() {
    assert!(
        finish_session(Ok(()), Ok(pisct_mcp::ServeExit::ShutdownRequested), true)
            .unwrap()
            .is_none()
    );
}

use crate::test_support as support;

async fn loaded(backend: &mut Backend) -> (LoadId, Snapshot) {
    tokio::time::timeout(Duration::from_secs(25), async {
        loop {
            match backend
                .events
                .recv()
                .await
                .expect("read owner remains live")
            {
                Event::Loaded { id, snapshot } => return (id, *snapshot),
                Event::Failed { message, .. } => panic!("fixture inspection: {message}"),
                Event::Waiting(_) | Event::Connected(_) => {}
            }
        }
    })
    .await
    .expect("complete read arrives within fixture deadline")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn absent_host_never_allocates_authority_and_close_drains_waiter() {
    let directory = tempfile::tempdir().unwrap();
    let state = directory.path().canonicalize().unwrap().join("state.db");
    let (owner, mut backend) = BackendOwner::start(
        DashboardConfig::new(&state).unwrap(),
        egui::Context::default(),
    )
    .unwrap();
    let event = tokio::time::timeout(Duration::from_secs(15), backend.events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(event, Event::Waiting(message) if message == "Waiting for PISCT host"));
    owner.finish().unwrap();
    assert_eq!(
        std::fs::read_dir(directory.path()).unwrap().count(),
        0,
        "attach-only never creates sidecars or a database"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replacement_refreshes_discovery_and_dashboard_close_leaves_host_alive() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let directory = tempfile::tempdir().unwrap();
        let state = directory.path().canonicalize().unwrap().join("state.db");
        let fixture = support::Fixture::start(&state).await;
        fixture.seed().await;
        let (owner, mut backend) = BackendOwner::start(
            DashboardConfig::new(&state).unwrap(),
            egui::Context::default(),
        )
        .unwrap();
        let (first, snapshot) = loaded(&mut backend).await;
        assert!(!snapshot.navigation.is_empty());
        fixture.shutdown().await;
        let replacement = support::Fixture::start(&state).await;
        let next = loop {
            let (id, _) = loaded(&mut backend).await;
            if id.connection > first.connection {
                break id;
            }
        };
        assert_eq!(next.navigation, first.navigation);
        owner.finish().unwrap();
        let client = replacement.inspection().await;
        let result = client
            .inspect(&inspection::Request::workspaces(), &Shutdown::new())
            .await
            .unwrap();
        assert!(matches!(result, inspection::Outcome::Success(_)));
        client.shutdown().await.unwrap();
        replacement.shutdown().await;
    })
    .await
    .expect("replacement and all owned cleanup complete");
}
