use super::*;
use egui_kittest::{Harness, kittest::Queryable};
use pisct_mcp::Shutdown;
use tokio::sync::{mpsc, watch};

fn fixture() -> (Dashboard, mpsc::Sender<Event>, watch::Receiver<Interest>) {
    let (events, receiver) = mpsc::channel(4);
    let (interests, updates) = watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: true,
    });
    (
        Dashboard::new(Backend {
            interests,
            events: receiver,
            shutdown: Shutdown::new(),
        }),
        events,
        updates,
    )
}

#[test]
fn waiting_window_exposes_refresh_without_starting_host() {
    let (app, events, mut updates) = fixture();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 760.0))
        .build_ui_state(|ui, app| app.show(ui), app);
    harness.run();
    harness.get_by_label("Refresh").click();
    harness.run();
    assert!(updates.has_changed().unwrap());
    assert!(matches!(
        updates.borrow_and_update().location,
        Location::Workspaces
    ));
    assert!(harness.query_by_label("Read-only dashboard").is_some());
    events
        .try_send(Event::Waiting("Authentication failed".into()))
        .unwrap();
    harness.run();
    assert!(harness.state().view.stale);
    assert_eq!(harness.state().notice, "Authentication failed");
}

#[test]
fn exact_read_keeps_sidebar_and_stale_replies_cannot_change_it() {
    let (mut app, events, _) = fixture();
    app.view.connection = 1;
    let node = NavigationNode {
        id: "alpha/".into(),
        title: "Alpha workspace".into(),
        location: Location::Workspace("alpha".into()),
        children: vec![],
        children_loaded: false,
        _source_lease: None,
    };
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: 1,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                navigation: vec![node],
                title: "Initial".into(),
                ..Snapshot::default()
            }),
        })
        .unwrap();
    app.receive(false);
    assert_eq!(app.navigation.len(), 1);
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: 1,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Exact document".into(),
                ..Snapshot::default()
            }),
        })
        .unwrap();
    app.receive(false);
    assert_eq!(app.navigation.len(), 1);
    app.navigate(Location::Workspace("alpha".into()));
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: 1,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Late response".into(),
                ..Snapshot::default()
            }),
        })
        .unwrap();
    app.receive(false);
    assert_eq!(app.view.current.unwrap().title, "Exact document");
}

#[test]
fn navigation_refresh_preserves_loaded_children_by_exact_identity() {
    let child = NavigationNode {
        id: "alpha/P03/Accepted".into(),
        title: "Three".into(),
        location: Location::Planning {
            workspace: "alpha".into(),
            path: "P03".into(),
            source: Source::Accepted,
        },
        children: vec![],
        children_loaded: true,
        _source_lease: None,
    };
    let mut nodes = vec![NavigationNode {
        id: "alpha/".into(),
        title: "Alpha".into(),
        location: Location::Workspace("alpha".into()),
        children: vec![child],
        children_loaded: true,
        _source_lease: None,
    }];
    let fresh = vec![NavigationNode {
        id: "alpha/".into(),
        title: "Updated Alpha".into(),
        location: Location::Workspace("alpha".into()),
        children: vec![],
        children_loaded: false,
        _source_lease: None,
    }];
    merge_navigation(&mut nodes, None, &fresh);
    assert_eq!(nodes[0].title, "Updated Alpha");
    assert_eq!(nodes[0].children[0].title, "Three");
    let mut removed = fresh;
    removed[0].children_loaded = true;
    merge_navigation(&mut nodes, None, &removed);
    assert!(
        nodes[0].children.is_empty(),
        "a complete empty owner read removes old children"
    );
}

#[test]
fn retained_view_keeps_its_workspace_until_replacement_can_be_displayed() {
    let (mut app, events, _) = fixture();
    app.view.connection = 1;
    app.navigate(Location::Workspace("alpha".into()));
    let reply = |navigation, title: &str| Event::Loaded {
        id: crate::refresh::LoadId {
            navigation,
            connection: 1,
        },
        snapshot: Box::new(Snapshot {
            title: title.into(),
            ..Snapshot::default()
        }),
    };
    events.try_send(reply(2, "Alpha")).unwrap();
    app.receive(false);
    assert_eq!(app.displayed_location.workspace(), "alpha");
    app.navigate(Location::Workspace("beta".into()));
    assert_eq!(app.displayed_location.workspace(), "alpha");
    events.try_send(reply(3, "Beta")).unwrap();
    app.receive(true);
    assert_eq!(app.view.current.as_ref().unwrap().title, "Alpha");
    assert_eq!(app.displayed_location.workspace(), "alpha");
    app.receive(false);
    assert_eq!(app.view.current.as_ref().unwrap().title, "Beta");
    assert_eq!(app.displayed_location.workspace(), "beta");
    assert!(app.pending_location.is_none());
}

#[test]
fn visible_clause_identity_covers_published_and_draft_content() {
    assert!(owns_clause("alpha/P01/V02", "alpha/P01/V02@1.2"));
    assert!(owns_clause("alpha/P01", "alpha/P01#1.2"));
    assert!(!owns_clause("alpha/P01", "alpha/P01/I01#1.2"));
    assert!(!owns_clause("alpha/P01", "beta/P01#1.2"));
}

#[test]
fn exact_inspection_details_are_visible_without_a_hidden_activity_toggle() {
    let (mut app, _, _) = fixture();
    app.view.current = Some(Snapshot {
        title: "Exact row".into(),
        activity: vec![("status".into(), "Open, preserved exact value".into())],
        ..Snapshot::default()
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 760.0))
        .build_ui_state(|ui, app| app.show(ui), app);
    harness.run();
    assert!(!harness.state().activity);
    assert!(
        harness
            .query_by_label("Open, preserved exact value")
            .is_some()
    );
}
