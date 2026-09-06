use super::*;

struct ControlledRead {
    location: String,
    cancellation: Shutdown,
    complete: tokio::sync::oneshot::Sender<Snapshot>,
}

async fn expect_read(reads: &mut mpsc::Receiver<ControlledRead>) -> ControlledRead {
    tokio::time::timeout(Duration::from_secs(2), reads.recv())
        .await
        .expect("explicit navigation starts even while unfocused")
        .expect("inspection read owner remains live")
}

async fn expect_loaded(events: &mut mpsc::Receiver<Event>) -> LoadId {
    let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
        .await
        .expect("in-progress read completes despite focus loss")
        .expect("inspection event owner remains live");
    match event {
        Event::Loaded { id, .. } => id,
        other => panic!("expected completed read, observed {other:?}"),
    }
}

#[tokio::test]
async fn focus_policy_explicit_navigation_loads_while_unfocused() {
    let (interests, mut watched) = watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: false,
    });
    let (events, mut received) = mpsc::channel(4);
    let (reads, mut started) = mpsc::channel(4);
    let shutdown = Shutdown::new();
    let context = egui::Context::default();
    let session = inspect_session_with(
        &mut watched,
        &events,
        &context,
        &shutdown,
        7,
        async |location, cancel| {
            let (complete, done) = tokio::sync::oneshot::channel();
            reads
                .send(ControlledRead {
                    location: location.key(),
                    cancellation: cancel.clone(),
                    complete,
                })
                .await
                .unwrap();
            Ok(done.await.expect("read was not cancelled"))
        },
    );
    let driver = async {
        let first = expect_read(&mut started).await;
        assert_eq!(first.location, "workspaces");
        first.complete.send(Snapshot::default()).unwrap();
        assert_eq!(expect_loaded(&mut received).await.navigation, 1);
        interests.send_replace(Interest {
            navigation: 2,
            location: Location::Workspace("alpha".into()),
            focused: false,
        });
        let next = expect_read(&mut started).await;
        assert_eq!(next.location, "alpha/");
        next.complete.send(Snapshot::default()).unwrap();
        assert_eq!(expect_loaded(&mut received).await.navigation, 2);
        shutdown.cancel();
    };
    let (result, ()) = tokio::join!(session, driver);
    result.unwrap();
}

#[tokio::test]
async fn focus_policy_focus_loss_does_not_cancel_an_in_progress_read() {
    let (interests, mut watched) = watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: true,
    });
    let (events, mut received) = mpsc::channel(4);
    let (reads, mut started) = mpsc::channel(4);
    let shutdown = Shutdown::new();
    let context = egui::Context::default();
    let session = inspect_session_with(
        &mut watched,
        &events,
        &context,
        &shutdown,
        7,
        async |location, cancel| {
            let (complete, done) = tokio::sync::oneshot::channel();
            reads
                .send(ControlledRead {
                    location: location.key(),
                    cancellation: cancel.clone(),
                    complete,
                })
                .await
                .unwrap();
            Ok(done.await.expect("read was not cancelled"))
        },
    );
    let driver = async {
        let active = expect_read(&mut started).await;
        interests.send_modify(|interest| interest.focused = false);
        active.complete.send(Snapshot::default()).unwrap();
        assert_eq!(expect_loaded(&mut received).await.navigation, 1);
        assert!(
            !active.cancellation.is_cancelled(),
            "focus is not a cancellation request"
        );
        // Periodic refresh is a two-second policy: spanning one full interval
        // while unfocused must not start another read. This wait tests timing,
        // not completion of an unobserved asynchronous operation.
        assert!(
            tokio::time::timeout(Duration::from_millis(2100), started.recv())
                .await
                .is_err()
        );
        interests.send_modify(|interest| interest.focused = true);
        let refreshed = expect_read(&mut started).await;
        refreshed.complete.send(Snapshot::default()).unwrap();
        assert_eq!(expect_loaded(&mut received).await.navigation, 1);
        shutdown.cancel();
    };
    let (result, ()) = tokio::join!(session, driver);
    result.unwrap();
}

#[tokio::test]
async fn focus_policy_new_navigation_still_cancels_superseded_read() {
    let (interests, mut watched) = watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: true,
    });
    let (events, mut received) = mpsc::channel(4);
    let (reads, mut started) = mpsc::channel(4);
    let shutdown = Shutdown::new();
    let context = egui::Context::default();
    let session = inspect_session_with(
        &mut watched,
        &events,
        &context,
        &shutdown,
        7,
        async |location, cancel| {
            let (complete, done) = tokio::sync::oneshot::channel();
            reads
                .send(ControlledRead {
                    location: location.key(),
                    cancellation: cancel.clone(),
                    complete,
                })
                .await
                .unwrap();
            Ok(done.await.expect("read was not cancelled"))
        },
    );
    let driver = async {
        let old = expect_read(&mut started).await;
        interests.send_replace(Interest {
            navigation: 2,
            location: Location::Workspace("alpha".into()),
            focused: true,
        });
        let current = expect_read(&mut started).await;
        assert!(old.cancellation.is_cancelled());
        assert!(old.complete.send(Snapshot::default()).is_err());
        current.complete.send(Snapshot::default()).unwrap();
        assert_eq!(expect_loaded(&mut received).await.navigation, 2);
        shutdown.cancel();
    };
    let (result, ()) = tokio::join!(session, driver);
    result.unwrap();
}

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
async fn missing_default_directory_waits_without_creating_it() {
    let directory = tempfile::tempdir().unwrap();
    let state = directory.path().join("missing/pisct/state.db");
    let (owner, mut backend) = BackendOwner::start(
        DashboardConfig::new(&state).unwrap(),
        egui::Context::default(),
    )
    .unwrap();
    let event = tokio::time::timeout(Duration::from_secs(3), backend.events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(event, Event::Waiting(message) if message == "Waiting for PISCT host"));
    owner.finish().unwrap();
    assert!(!directory.path().join("missing").exists());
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
