use super::*;
use egui_kittest::{Harness, kittest::Queryable};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken as Shutdown;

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
        .try_send(Event::Failed {
            id: crate::refresh::LoadId {
                navigation: harness.state().view.navigation,
                connection: harness.state().view.connection,
            },
            message: "Workspace unavailable".into(),
        })
        .unwrap();
    harness.run();
    assert!(harness.state().view.stale);
    assert!(harness.state().notice.contains("Workspace unavailable"));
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

#[test]
fn explicit_navigation_releases_the_previous_document_selection() {
    let (mut app, _, _) = fixture();
    app.view.current = Some(Snapshot {
        documents: vec![std::sync::Arc::new(crate::model::Document {
            address: "alpha/P01/V01".into(),
            title: "Reading".into(),
            sections: vec![crate::model::Section {
                clause: "1".into(),
                heading: "Purpose".into(),
                body: "Select these words before following a different address.".into(),
                depth: 1,
            }],
            links: vec![],
            notes: vec![],
            source_lease: None,
        })],
        ..Snapshot::default()
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 820.0))
        .build_ui_state(|ui, app| app.show(ui), app);
    let rect = harness
        .get_by_label("Select these words before following a different address.")
        .rect();
    let start = egui::pos2(rect.left() + 2.0, rect.center().y);
    let end = egui::pos2(rect.right() - 2.0, rect.center().y);
    harness.hover_at(start);
    harness.drag_at(start);
    harness.step();
    harness.hover_at(end);
    harness.step();
    harness.drop_at(end);
    harness.run_steps(2);
    assert!(
        harness
            .ctx
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection()
    );
    harness.get_by_label("Workspaces").click();
    harness.run_steps(2);
    assert!(
        !harness
            .ctx
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection(),
        "explicit navigation must not wait for selection in the old view"
    );
}

#[test]
fn pointer_selection_detail_navigation_displays_reply_without_another_click() {
    let (mut app, events, mut updates) = fixture();
    app.view.connection = 1;
    let ledger = crate::assembly::address("alpha/L01", "").unwrap();
    let target = crate::assembly::address("alpha/L01/D01/V01", "").unwrap();
    app.location = ledger.clone();
    app.displayed_location = ledger;
    app.view.current = Some(Snapshot {
        title: "Parity inventory".into(),
        table: Some(crate::model::Table {
            title: "Rows".into(),
            address: "alpha/L01/V01".into(),
            columns: vec!["State".into()],
            rows: vec![crate::model::Row {
                address: "alpha/L01/D01/V01".into(),
                cells: vec!["Open".into()],
                read: crate::model::Link {
                    label: "Detail".into(),
                    location: target.clone(),
                },
            }],
            ..crate::model::Table::default()
        }),
        ..Snapshot::default()
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 820.0))
        .build_ui_state(|ui, app| app.show(ui), app);
    harness.run_steps(2);
    let point = harness
        .query_all_by_label("Detail")
        .map(|node| node.rect().center())
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("row Detail is below its column heading");
    // Press and release occur on different frames, as with a native pointer.
    // Kittest's convenience click batches both events into the same frame.
    harness.hover_at(point);
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    assert_eq!(updates.borrow_and_update().location.key(), target.key());
    let navigation = harness.state().view.navigation;
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Exact defect D01".into(),
                activity: vec![("State".into(), "Open · immutable revision V01".into())],
                ..Snapshot::default()
            }),
        })
        .unwrap();
    // Only render the delivered reply: do not click, move, or clear selection.
    harness.run_steps(3);
    assert_eq!(
        harness.state().view.current.as_ref().unwrap().title,
        "Exact defect D01",
        "explicit Detail reply must not wait behind selection created by its own pointer click; notice={}",
        harness.state().notice
    );
    assert!(harness.state().view.pending.is_none());
    assert!(
        harness
            .query_by_label("Open · immutable revision V01")
            .is_some()
    );
}

#[test]
fn pointer_selection_periodic_reply_remains_deferred_during_genuine_text_selection() {
    let (mut app, events, _) = fixture();
    app.view.connection = 1;
    app.view.current = Some(Snapshot {
        title: "Reading original".into(),
        documents: vec![std::sync::Arc::new(crate::model::Document {
            address: "alpha/P01/V01".into(),
            title: "Original document".into(),
            sections: vec![crate::model::Section {
                clause: "1".into(),
                heading: "Purpose".into(),
                body: "Keep these selected words stable during a periodic refresh.".into(),
                depth: 1,
            }],
            links: vec![],
            notes: vec![],
            source_lease: None,
        })],
        ..Snapshot::default()
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 820.0))
        .build_ui_state(|ui, app| app.show(ui), app);
    let rect = harness
        .get_by_label("Keep these selected words stable during a periodic refresh.")
        .rect();
    let start = egui::pos2(rect.left() + 2.0, rect.center().y);
    let end = egui::pos2(rect.right() - 2.0, rect.center().y);
    harness.hover_at(start);
    harness.drag_at(start);
    harness.step();
    harness.hover_at(end);
    harness.step();
    harness.drop_at(end);
    harness.run_steps(2);
    assert!(
        harness
            .ctx
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection()
    );
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: harness.state().view.navigation,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Periodic replacement".into(),
                ..Snapshot::default()
            }),
        })
        .unwrap();
    harness.run_steps(3);
    assert_eq!(
        harness.state().view.current.as_ref().unwrap().title,
        "Reading original"
    );
    assert_eq!(
        harness.state().view.pending.as_ref().unwrap().title,
        "Periodic replacement"
    );
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert_eq!(
        harness.state().view.current.as_ref().unwrap().title,
        "Periodic replacement"
    );
    assert!(harness.state().view.pending.is_none());
}

#[test]
fn unchanged_periodic_document_refresh_preserves_visible_text_inside_long_clause() {
    periodic_refresh_inside_long_clause(Source::Accepted, "alpha/P01/I03/V01", false);
}

#[test]
fn unchanged_periodic_draft_refresh_preserves_visible_text_inside_long_clause() {
    periodic_refresh_inside_long_clause(Source::Draft, "alpha/P01/I03", false);
}

#[test]
fn revised_periodic_draft_refresh_retains_visible_clause_context() {
    periodic_refresh_inside_long_clause(Source::Draft, "alpha/P01/I03", true);
}

fn periodic_refresh_inside_long_clause(source: Source, address: &str, revised: bool) {
    let (mut app, events, _) = fixture();
    app.view.connection = 1;
    let location = Location::Planning {
        workspace: "alpha".into(),
        path: "P01/I03".into(),
        source,
    };
    app.location = location.clone();
    app.displayed_location = location;
    let viewport_anchor =
        "Long-clause observation 40: this exact paragraph remains in the viewport.";
    let body = (1..=48)
        .map(|index| {
            if index == 40 {
                viewport_anchor.into()
            } else {
                format!(
                    "Long-clause observation {index:02}: preserve the reader's exact position during periodic refresh."
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let document = std::sync::Arc::new(crate::model::Document {
        address: address.into(),
        title: "Long document".into(),
        sections: vec![crate::model::Section {
            clause: "3".into(),
            heading: "Formatting examples".into(),
            body,
            depth: 1,
        }],
        links: vec![],
        notes: vec![],
        source_lease: None,
    });
    app.view.current = Some(Snapshot {
        title: "Accepted initiative".into(),
        documents: vec![std::sync::Arc::clone(&document)],
        ..Snapshot::default()
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 640.0))
        .build_ui_state(|ui, app| app.show(ui), app);
    harness.run_steps(3);
    harness.get_by_label(viewport_anchor).scroll_to_me();
    harness.run_steps(3);
    assert!(
        fully_painted_text(harness.output(), viewport_anchor),
        "the scroll stimulus must place the deep paragraph inside the actual clipped viewport"
    );
    assert!(
        !fully_painted_text(harness.output(), "3 Formatting examples"),
        "the clause header must be outside the viewport before refresh"
    );

    let mut replacement = (*document).clone();
    if revised {
        replacement.notes.push((
            "Revision".into(),
            "A newly available aggregate note changes the visible presentation.".into(),
        ));
    }
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: harness.state().view.navigation,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Accepted initiative".into(),
                documents: vec![std::sync::Arc::new(replacement)],
                ..Snapshot::default()
            }),
        })
        .unwrap();
    harness.run_steps(3);

    if revised {
        assert!(
            fully_painted_text(harness.output(), "3 Formatting examples"),
            "a genuinely revised same-address draft retains its visible clause context"
        );
        assert!(
            !fully_painted_text(harness.output(), viewport_anchor),
            "the existing changed-content behavior aligns the visible clause, not its old offset"
        );
    } else {
        assert!(
            fully_painted_text(harness.output(), viewport_anchor),
            "an unchanged periodic refresh must retain the user's visible paragraph"
        );
        assert!(
            !fully_painted_text(harness.output(), "3 Formatting examples"),
            "an unchanged periodic refresh must not jump back to the clause header"
        );
    }
}

#[test]
fn exact_row_transition_keeps_workspace_roots_painted_inside_sidebar() {
    sidebar_transition();
}

#[test]
fn repository_footer_is_visible_and_usable_below_long_documents() {
    for size in [egui::vec2(1280.0, 820.0), egui::vec2(760.0, 520.0)] {
        repository_footer(
            Snapshot {
                title: "Long initiative".into(),
                documents: vec![std::sync::Arc::new(crate::model::Document {
                    address: "alpha/P01/I01/V01".into(),
                    title: "Initiative".into(),
                    sections: vec![crate::model::Section {
                        clause: "1".into(),
                        heading: "Full document".into(),
                        body: "A complete authored paragraph remains independently scrollable.\n\n"
                            .repeat(96),
                        depth: 1,
                    }],
                    links: vec![],
                    notes: vec![],
                    source_lease: None,
                })],
                ..Snapshot::default()
            },
            size,
        );
    }
}

#[test]
fn repository_footer_is_visible_and_usable_below_ledger_pages() {
    for size in [egui::vec2(1280.0, 820.0), egui::vec2(760.0, 520.0)] {
        repository_footer(
            Snapshot {
                title: "Ledger".into(),
                table: Some(crate::model::Table {
                    title: "Parity rows".into(),
                    address: "alpha/L01/V01".into(),
                    columns: vec!["Status".into()],
                    rows: (1..=32)
                        .map(|index| crate::model::Row {
                            address: format!("alpha/L01/D{index:02}/V01"),
                            cells: vec!["Open".into()],
                            read: crate::model::Link {
                                label: "Detail".into(),
                                location: Location::Workspace("alpha".into()),
                            },
                        })
                        .collect(),
                    ..crate::model::Table::default()
                }),
                ..Snapshot::default()
            },
            size,
        );
    }
}

#[test]
fn repository_footer_is_visible_and_usable_below_long_activity() {
    for size in [egui::vec2(1280.0, 820.0), egui::vec2(760.0, 520.0)] {
        repository_footer(
            Snapshot {
                title: "Inspection activity".into(),
                activity: (1..=96)
                    .map(|index| {
                        (
                            format!("Entry {index}"),
                            "Complete read-only inspection detail".into(),
                        )
                    })
                    .collect(),
                ..Snapshot::default()
            },
            size,
        );
    }
}

fn repository_footer(snapshot: Snapshot, size: egui::Vec2) {
    let (mut app, _, mut updates) = fixture();
    app.location = Location::Workspace("alpha".into());
    app.displayed_location = app.location.clone();
    app.repository = "known-repository".into();
    app.notice = "Footer status marker".into();
    app.view.stale = false;
    app.view.current = Some(snapshot);
    let mut harness = Harness::builder()
        .with_size(size)
        .build_ui_state(|ui, app| app.show(ui), app);
    harness.run_steps(3);
    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    let status = harness.get_by_label("Footer status marker").rect();
    let button = harness.get_by_label("Inspect repository").rect();
    let controls = [
        (
            "repository label",
            harness.get_by_label("Repository (logical name)").rect(),
        ),
        (
            "repository input",
            harness
                .get(
                    egui_kittest::kittest::By::new()
                        .role(egui::accesskit::Role::TextInput)
                        .value("known-repository"),
                )
                .rect(),
        ),
        ("repository button", button),
    ];
    for (label, bounds) in controls {
        assert!(
            viewport.contains_rect(bounds) && bounds.bottom() <= status.top(),
            "{label} must remain wholly inside {viewport:?} above status {status:?}, observed {bounds:?}"
        );
    }
    for text in [
        "Repository (logical name)",
        "known-repository",
        "Inspect repository",
    ] {
        let painted = painted_text(harness.output(), text);
        assert!(
            !painted.is_empty(),
            "footer text {text:?} must be painted, not only present in AX"
        );
        assert!(
            painted.iter().all(
                |(bounds, clip)| clip.contains_rect(*bounds) && viewport.contains_rect(*bounds)
            ),
            "footer text {text:?} must be unclipped: {painted:?}"
        );
    }
    let point = button.center();
    harness.hover_at(point);
    harness.event(egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: point,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    assert!(
        matches!(&updates.borrow_and_update().location, Location::Repository { workspace, name } if workspace == "alpha" && name == "known-repository")
    );
}

fn painted_text(output: &egui::FullOutput, label: &str) -> Vec<(egui::Rect, egui::Rect)> {
    fn visit(
        shape: &egui::epaint::Shape,
        clip: egui::Rect,
        label: &str,
        found: &mut Vec<(egui::Rect, egui::Rect)>,
    ) {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                found.push((shape.visual_bounding_rect(), clip))
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    visit(shape, clip, label, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for shape in &output.shapes {
        visit(&shape.shape, shape.clip_rect, label, &mut found);
    }
    found
}

fn fully_painted_text(output: &egui::FullOutput, label: &str) -> bool {
    painted_text(output, label)
        .iter()
        .any(|(bounds, clip)| clip.contains_rect(*bounds))
}

fn sidebar_transition() {
    let (mut app, events, _) = fixture();
    app.view.connection = 1;
    let names = ["sample-other", "sample-smoke"];
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: 1,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Workspaces".into(),
                navigation: names
                    .iter()
                    .map(|name| NavigationNode {
                        id: (*name).into(),
                        title: (*name).into(),
                        location: Location::Workspace((*name).into()),
                        children: vec![],
                        children_loaded: false,
                        _source_lease: None,
                    })
                    .collect(),
                ..Snapshot::default()
            }),
        })
        .unwrap();
    let builder = Harness::builder().with_size(egui::vec2(1280.0, 820.0));
    let mut harness = builder.build_ui_state(|ui, app| app.show(ui), app);
    for name in names {
        eprintln!(
            "initial {name}: AX {:?}, paint {:?}",
            harness.get_by_label(name).rect(),
            painted_text(harness.output(), name)
        );
    }
    harness.run_steps(3);
    for name in names {
        eprintln!(
            "warm {name}: AX {:?}, paint {:?}",
            harness.get_by_label(name).rect(),
            painted_text(harness.output(), name)
        );
    }
    harness
        .state_mut()
        .navigate(crate::assembly::address("sample-smoke/L01/D01/V01", "sample-smoke").unwrap());
    let navigation = harness.state().view.navigation;
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation,
                connection: 1,
            },
            snapshot: Box::new(Snapshot {
                title: "Exact row".into(),
                activity: vec![("State".into(), "Open, preserved exact value".into())],
                ..Snapshot::default()
            }),
        })
        .unwrap();
    harness.run_steps(3);
    harness.get_by_label("Open, preserved exact value");
    for name in names {
        let bounds = harness.get_by_label(name).rect();
        let painted = painted_text(harness.output(), name);
        assert!(
            !painted.is_empty(),
            "{name} is in AX at {bounds:?} but has no painted text"
        );
        assert!(
            painted.iter().all(|(text, clip)| clip.contains_rect(*text)),
            "{name} text/clip: {painted:?}"
        );
    }
}
