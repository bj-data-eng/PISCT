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
            tokio::select! {
                () = cancel.cancelled() => Err(DashboardError::message(ErrorKind::Inspection, "cancelled")),
                value = done => Ok(value.expect("controlled read completes")),
            }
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
            tokio::select! {
                () = cancel.cancelled() => Err(DashboardError::message(ErrorKind::Inspection, "cancelled")),
                value = done => Ok(value.expect("controlled read completes")),
            }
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
            tokio::select! {
                () = cancel.cancelled() => Err(DashboardError::message(ErrorKind::Inspection, "cancelled")),
                value = done => Ok(value.expect("controlled read completes")),
            }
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

async fn loaded(backend: &mut Backend) -> Snapshot {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match backend.events.recv().await.expect("reader stays live") {
                Event::Loaded { snapshot, .. } => return *snapshot,
                Event::Failed { message, .. } => panic!("snapshot failed: {message}"),
                Event::Ready(_) => {}
            }
        }
    })
    .await
    .expect("snapshot arrives before deadline")
}

#[tokio::test]
async fn shutdown_awaits_the_active_read_and_propagates_cleanup_failure() {
    let (_interests, mut watched) = watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: true,
    });
    let (events, _received) = mpsc::channel(4);
    let shutdown = Shutdown::new();
    let context = egui::Context::default();
    let (started, mut running) = mpsc::channel(1);
    let session = inspect_session_with(
        &mut watched,
        &events,
        &context,
        &shutdown,
        1,
        async |_, cancel| {
            started.send(()).await.unwrap();
            cancel.cancelled().await;
            Err(DashboardError::message(
                ErrorKind::Shutdown,
                "owned snapshot cleanup failed",
            ))
        },
    );
    let driver = async {
        running.recv().await.unwrap();
        shutdown.cancel();
    };
    let (result, ()) = tokio::join!(session, driver);
    assert_eq!(result.unwrap_err().kind(), ErrorKind::Shutdown);
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn absent_registry_is_an_empty_directory_without_creating_state() {
    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("missing/registry.db");
    let (owner, mut backend) = BackendOwner::start(
        DashboardConfig::new(&registry).unwrap(),
        egui::Context::default(),
    )
    .unwrap();
    let snapshot = loaded(&mut backend).await;
    assert_eq!(snapshot.title, "Workspaces");
    assert!(snapshot.navigation.is_empty());
    owner.finish().unwrap();
    assert!(!directory.path().join("missing").exists());
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unavailable_workspace_does_not_block_registry_or_another_workspace() {
    use crate::test_support::{Fixture, OTHER_WORKSPACE, WORKSPACE};
    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("registry.db");
    let fixture = Fixture::start(&registry).await;
    let name = pisct_core::WorkspaceName::new(WORKSPACE).unwrap();
    let location = fixture
        .application
        .registered_workspace(&name)
        .await
        .unwrap();
    std::fs::rename(location.database(), directory.path().join("unavailable.db")).unwrap();
    let (owner, mut backend) = BackendOwner::start(
        DashboardConfig::new(&registry).unwrap(),
        egui::Context::default(),
    )
    .unwrap();
    let snapshot = loaded(&mut backend).await;
    assert_eq!(snapshot.navigation.len(), 2);
    backend.interests.send_replace(Interest {
        navigation: 2,
        location: Location::Workspace(WORKSPACE.into()),
        focused: false,
    });
    let failure = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Event::Failed { id, message } = backend.events.recv().await.unwrap()
                && id.navigation == 2
            {
                break message;
            }
        }
    })
    .await
    .unwrap();
    assert!(!failure.is_empty());
    backend.interests.send_replace(Interest {
        navigation: 3,
        location: Location::Workspace(OTHER_WORKSPACE.into()),
        focused: false,
    });
    assert_eq!(loaded(&mut backend).await.title, OTHER_WORKSPACE);
    owner.finish().unwrap();
    assert_eq!(
        fixture
            .application
            .list_workspaces()
            .await
            .unwrap()
            .workspaces()
            .len(),
        2
    );
}
