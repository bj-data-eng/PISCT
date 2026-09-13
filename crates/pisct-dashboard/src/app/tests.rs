use super::*;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

fn fixture_dashboard() -> Dashboard {
    use crate::model::{Link, ProgressGroup, Row, Table};
    let (interests, _) = tokio::sync::watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: true,
    });
    let (_, events) = tokio::sync::mpsc::channel(4);
    let mut dashboard = Dashboard::new(Backend {
        interests,
        events,
        shutdown: tokio_util::sync::CancellationToken::new(),
    });
    let titles = [
        "Retain nested rules and declarations",
        "Audit the generator surface",
        "Cascading Style Sheets Level 2",
        "CSS Syntax Module Level 3",
        "CSS Style Attributes",
        "Media Queries Level 3",
        "CSS Conditional Rules Module",
        "Selectors Level 3",
        "CSS Namespaces Module",
        "CSS Cascading and Inheritance",
        "CSS Values and Units",
        "CSS Custom Properties",
        "CSS Box Model",
        "CSS Color",
    ];
    let requirements = [
        "css.syntax.authored-nesting",
        "css.tooling.public-api",
        "module.css2",
        "module.css-syntax-3",
        "module.css-style-attr",
        "module.mediaqueries-3",
        "module.css-conditional-3",
        "module.selectors-3",
        "module.css-namespaces-3",
        "module.css-cascade-4",
        "module.css-values-3",
        "module.css-variables-1",
        "module.css-box-3",
        "module.css-color-4",
    ];
    let table = Table {
        title: "CSS conformance".into(), address: "surgeist/L02/V01".into(),
        columns: ["Requirement", "Title", "State", "Source", "Owner / phase", "Details"].map(str::to_owned).to_vec(),
        choice_columns: vec![false, false, true, false, false, false], total_rows: 102,
        progress: vec![ProgressGroup { column: pisct_ledger::ColumnKey::new("state").unwrap(), values:
            [("downstream",2), ("in-progress",10), ("open",76), ("verified",14)].into_iter()
                .map(|(value, count)| (pisct_ledger::ProgressValue::Choice(pisct_ledger::ChoiceValue::new(value).unwrap()), count)).collect() }],
        rows: titles.iter().enumerate().map(|(index,title)| {
            let address = format!("surgeist/L02/D{:02}/V{:02}", index + 1, if index == 0 {7} else {1});
            Row { read: Link { label: address.clone(), location: assembly::address(&address, "").unwrap() }, address,
                cells: vec![requirements[index].into(), (*title).into(), match index {0=>"in-progress",1=>"verified",_=>"open"}.into(),
                "CSS Syntax Module Level 3".into(), "surgeist-css / authored syntax".into(),
                "Preserve nested rule structure and declaration order.\nVerify parsing against the authored syntax cases.".into()] }
        }).collect(), next: None,
        first_page: Some(assembly::address("surgeist/L02", "").unwrap()),
        ..Table::default()
    };
    fn workspace(name: &str, ledgers: &[(&str, &str)]) -> NavigationNode {
        NavigationNode {
            _source_lease: None,
            children_loaded: true,
            id: name.into(),
            title: name.into(),
            location: Some(Location::Workspace(name.into())),
            children: ledgers
                .iter()
                .map(|(code, title)| NavigationNode {
                    _source_lease: None,
                    children_loaded: true,
                    id: format!("{name}/{code}"),
                    title: format!("{code} · {title}"),
                    location: Some(assembly::address(&format!("{name}/{code}"), "").unwrap()),
                    children: vec![],
                })
                .collect(),
        }
    }
    dashboard.navigation = vec![
        workspace("pisct", &[("L01", "PISCT defects")]),
        workspace(
            "surgeist",
            &[("L01", "Integration findings"), ("L02", "CSS conformance")],
        ),
    ];
    dashboard.location = assembly::address("surgeist/L02", "").unwrap();
    dashboard.view.current = Some(Snapshot {
        title: table.title.clone(),
        table: Some(table),
        ..Snapshot::default()
    });
    dashboard.notice = "Current snapshot · read-only".into();
    dashboard.view.stale = false;
    dashboard
}

#[test]
fn changing_summary_filters_starts_a_new_table_history() {
    use pisct_ledger::{
        ColumnKey, DefectCode, LedgerTableCursor, LedgerTableQuery, NavigationPageSize,
        NavigationQuery, ProgressValue, WorkspaceGuard, WorkspaceRevision,
    };
    let initial = assembly::address("surgeist/L02", "").unwrap();
    let Location::Ledger { request, .. } = &initial else {
        unreachable!()
    };
    let NavigationQuery::Status(path) = request.as_ref() else {
        unreachable!()
    };
    let cursor = LedgerTableCursor::new(
        WorkspaceGuard::new(path.workspace().clone(), WorkspaceRevision::new(1)),
        pisct_ledger::LedgerRevisionPath::new(
            path.clone(),
            pisct_ledger::LogicalRevision::new(1).unwrap(),
        ),
        DefectCode::new(32).unwrap(),
    )
    .unwrap();
    let mut next = initial.clone();
    let Location::Ledger { request, .. } = &mut next else {
        unreachable!()
    };
    *request = std::sync::Arc::new(NavigationQuery::Table(
        LedgerTableQuery::new(path.clone(), Some(cursor), NavigationPageSize::default()).unwrap(),
    ));
    assert!(is_next_page(&initial, &next));
    let mut changed = next.clone();
    let Location::Ledger { filters, .. } = &mut changed else {
        unreachable!()
    };
    filters.insert(
        ColumnKey::new("active").unwrap(),
        [ProgressValue::Boolean(false)].into(),
    );
    assert!(
        !is_next_page(&initial, &changed),
        "different filters must not share pagination history"
    );
    let mut first = initial.clone();
    let Location::Ledger { request, .. } = &mut first else {
        unreachable!()
    };
    *request = std::sync::Arc::new(NavigationQuery::Table(
        LedgerTableQuery::new(path.clone(), None, NavigationPageSize::default()).unwrap(),
    ));
    assert!(
        !is_next_page(&next, &first),
        "the first filtered page must reset history"
    );

    let mut dashboard = fixture_dashboard();
    dashboard.location = changed;
    let normalized = dashboard.view.current.as_ref().unwrap().clone();
    let (events, received) = tokio::sync::mpsc::channel(4);
    dashboard.backend.events = received;
    events
        .try_send(Event::Loaded {
            id: crate::refresh::LoadId {
                navigation: dashboard.view.navigation,
                connection: dashboard.view.connection,
            },
            snapshot: Box::new(normalized),
        })
        .unwrap();
    dashboard.receive();
    assert!(
        is_next_page(&dashboard.location, &next),
        "accepted normalized filters must preserve the next-page history"
    );
}

#[test]
fn accepted_snapshot_replaces_superseded_pending_pill_filters() {
    let mut dashboard = fixture_dashboard();
    let snapshot = dashboard.view.current.as_ref().unwrap().clone();
    let (events, received) = tokio::sync::mpsc::channel(4);
    dashboard.backend.events = received;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            dashboard,
        );
    harness.run();
    harness.get_by_label("Filter state: open").click();
    harness.run();
    assert!(
        !harness
            .get_by_label("Clear filters")
            .accesskit_node()
            .is_disabled()
    );
    harness
        .state_mut()
        .navigate(assembly::address("surgeist/L02", "").unwrap());
    let id = crate::refresh::LoadId {
        navigation: harness.state().view.navigation,
        connection: harness.state().view.connection,
    };
    events
        .try_send(Event::Loaded {
            id,
            snapshot: Box::new(snapshot),
        })
        .unwrap();
    harness.run();
    assert!(
        harness
            .get_by_label("Clear filters")
            .accesskit_node()
            .is_disabled(),
        "the accepted unfiltered table must clear a superseded pending selection"
    );
}

#[test]
fn dashboard_click_targets_use_hand_cursor() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    let mut targets = [
        "Refresh",
        "Open address",
        "Theme",
        "WORKSPACES",
        "pisct",
        "PISCT defects",
        "L02",
        "surgeist/L02/D01/V07",
        "css.syntax.authored-nesting",
        "Columns",
        "Copy",
    ]
    .map(|label| (label, harness.get_by_label(label).rect().center()))
    .to_vec();
    let workspace = harness.get_by_label("pisct").rect();
    targets.push((
        "workspace disclosure",
        egui::pos2(workspace.left() - 12.0, workspace.center().y),
    ));
    let ledger = harness.get_by_label("L02").rect();
    targets.push((
        "ledger padding",
        egui::pos2(ledger.left() - 8.0, ledger.center().y),
    ));
    let address = harness.get_by_label("surgeist/L02/D01/V07").rect();
    targets.push((
        "row padding",
        egui::pos2(address.right() + 12.0, address.center().y),
    ));
    let mut observed = Vec::new();
    for (label, position) in targets {
        harness.hover_at(position);
        harness.run();
        observed.push((label, harness.output().platform_output.cursor_icon));
    }
    harness.get_by_label("Columns").click();
    harness.run();
    harness
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Requirement")
        .hover();
    harness.run();
    observed.push((
        "column checkbox",
        harness.output().platform_output.cursor_icon,
    ));
    harness.get_by_label("PISCT").click();
    harness.run();
    harness.get_by_label("surgeist/L02/D01/V07").click();
    harness.run();
    for label in ["Close details", "Open exact revision"] {
        harness.get_by_label(label).hover();
        harness.run();
        observed.push((label, harness.output().platform_output.cursor_icon));
    }
    assert!(
        observed
            .iter()
            .all(|(_, cursor)| *cursor == egui::CursorIcon::PointingHand),
        "click targets: {observed:?}"
    );
}

#[test]
fn dashboard_cursor_preserves_text_entry_and_noninteractive_surfaces() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    let input = harness.get_by_role(egui::accesskit::Role::TextInput).rect();
    harness.hover_at(input.center());
    harness.run();
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::Text
    );
    for label in ["Next  ›", "‹  Previous"] {
        harness.get_by_label(label).hover();
        harness.run();
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::Default,
            "noninteractive {label}"
        );
    }
    harness.hover_at(egui::pos2(100.0, 700.0));
    harness.run();
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::Default,
        "empty navigation rail"
    );
}

#[test]
fn filter_count_keeps_hand_cursor_while_pressed_and_toggles_on_release() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    let position = harness.get_by_label("76").rect().center();
    harness.hover_at(position);
    harness.run();
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "count pressed={pressed}"
        );
    }
    let Location::Ledger { filters, .. } = &harness.state().location else {
        unreachable!()
    };
    assert_eq!(
        filters,
        &[(
            pisct_ledger::ColumnKey::new("state").unwrap(),
            [pisct_ledger::ProgressValue::Choice(
                pisct_ledger::ChoiceValue::new("open").unwrap()
            )]
            .into()
        )]
        .into()
    );
}

#[test]
fn navigation_ledger_titles_and_identifiers_select_their_ledger() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    for (label, expected) in [
        ("PISCT defects", "pisct/L01"),
        ("L02", "surgeist/L02"),
        ("pisct", "pisct/"),
    ] {
        harness.get_by_label(label).click();
        harness.run();
        assert_eq!(
            harness.state().location.key(),
            expected,
            "clicking the text {label:?} must select its navigation entry"
        );
    }
}

#[test]
fn navigation_selection_has_one_stable_background_when_row_details_open() {
    fn backgrounds_at(
        shape: &egui::Shape,
        position: egui::Pos2,
        backgrounds: &mut Vec<(egui::Rect, egui::Color32)>,
    ) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    backgrounds_at(shape, position, backgrounds);
                }
            }
            egui::Shape::Rect(shape)
                if shape.rect.contains(position)
                    && shape.corner_radius != egui::CornerRadius::ZERO
                    && shape.fill != egui::Color32::TRANSPARENT =>
            {
                backgrounds.push((shape.rect, shape.fill));
            }
            _ => {}
        }
    }

    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    let ledger = harness.get_by_label("L02").rect();
    let gap = egui::pos2(ledger.left() - 8.0, ledger.center().y);
    harness.hover_at(gap);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: gap,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
    assert!(
        harness
            .ctx
            .memory(|memory| memory.has_focus(egui::Id::new("workspace-tree")))
    );
    let visuals = harness.ctx.style_of(harness.ctx.theme()).visuals.clone();
    let mut initial = None;
    for action in [None, Some("surgeist/L02/D01/V07"), Some("Close details")] {
        if let Some(action) = action {
            harness.get_by_label(action).click();
            harness.run();
        }
        let position = harness.get_by_label("L02").rect().center();
        let mut backgrounds = Vec::new();
        for shape in &harness.output().shapes {
            backgrounds_at(&shape.shape, position, &mut backgrounds);
        }
        assert_eq!(
            backgrounds.len(),
            1,
            "selected ledger must have one background after {action:?}: {backgrounds:?}"
        );
        let (current, fill) = backgrounds[0];
        let background = visuals.window_fill;
        let painted = background.blend(fill);
        assert!(
            painted.to_array()[..3]
                .iter()
                .zip(&background.to_array()[..3])
                .any(|(painted, background)| painted.abs_diff(*background) >= 4),
            "selected ledger must remain visible after {action:?}: painted={painted:?}, background={background:?}"
        );
        let before = initial.get_or_insert(current);
        assert_eq!(
            current, *before,
            "opening and closing details must not resize the selected ledger background"
        );
    }
}

#[test]
fn table_controls_stay_in_the_search_toolbar_and_counts_live_in_the_subtitle() {
    for size in [
        (1568.0, 900.0),
        (1568.0, 600.0),
        (900.0, 760.0),
        (760.0, 520.0),
    ] {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(size.0, size.1))
            .build_ui_state(
                |ui, dashboard: &mut Dashboard| dashboard.show(ui),
                fixture_dashboard(),
            );
        harness.run();
        for action in [None, Some("surgeist/L02/D01/V07"), Some("Close details")] {
            if let Some(action) = action {
                harness.get_by_label(action).click();
                harness.run();
            }
            if size.0 <= 900.0 && action == Some("surgeist/L02/D01/V07") {
                assert!(harness.query_by_label("Next  ›").is_none());
                continue;
            }
            let search = harness.get_by_role(egui::accesskit::Role::TextInput).rect();
            assert!(
                harness.query_by_label("Clear filters").is_some(),
                "the toolbar must always include Clear filters"
            );
            let mut preceding = search;
            for label in ["Columns", "Clear filters", "‹  Previous", "Next  ›"] {
                let button = harness.get_by_label(label).rect();
                assert!(
                    button.left() > preceding.right(),
                    "toolbar order at {size:?} after {action:?}: {label}"
                );
                assert!(
                    (button.center().y - search.center().y).abs() <= 1.0,
                    "toolbar alignment: {label}"
                );
                preceding = button;
            }
            let right_boundary = harness
                .query_by_label("Row details")
                .map_or(size.0, |node| node.rect().left());
            assert!(
                preceding.right() < right_boundary,
                "controls fit at {size:?} after {action:?}: next={preceding:?}, right={right_boundary}, search={search:?}"
            );
            let subtitle = harness.get_by_label("14 of 102 rows").rect();
            let breadcrumb = harness.get_by_label("surgeist/L02").rect();
            assert!(subtitle.top() > breadcrumb.bottom() && subtitle.bottom() < search.top());
            assert!(
                harness
                    .query_by_label("14 shown · 102 total rows")
                    .is_none()
            );
            assert!(
                harness
                    .query_by_label("Exact table schema L02/V01")
                    .is_none()
            );
        }
        harness.state_mut().search = "no matching fixture row".into();
        harness.run();
        assert!(harness.query_by_label("0 of 102 rows").is_some());
        assert!(harness.query_by_label("0 shown · 102 total rows").is_none());
        assert!(harness.query_by_label("No rows in this view.").is_some());
    }
}

#[test]
fn clear_filters_stays_in_place_when_enabled_and_disabled() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1568.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    let labels = ["Columns", "Clear filters", "‹  Previous", "Next  ›"];
    assert!(
        harness.query_by_label("Clear filters").is_some(),
        "Clear filters must stay visible without an active selection"
    );
    let initial = labels.map(|label| harness.get_by_label(label).rect());
    assert!(
        harness
            .get_by_label("Clear filters")
            .accesskit_node()
            .is_disabled()
    );
    for (action, disabled) in [("Filter state: open", false), ("Clear filters", true)] {
        harness.get_by_label(action).click();
        harness.run();
        assert_eq!(
            harness
                .get_by_label("Clear filters")
                .accesskit_node()
                .is_disabled(),
            disabled
        );
        assert_eq!(
            labels.map(|label| harness.get_by_label(label).rect()),
            initial
        );
    }
}

#[test]
fn enlarging_details_preserves_space_for_table_controls() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            fixture_dashboard(),
        );
    harness.run();
    harness.get_by_label("surgeist/L02/D01/V07").click();
    harness.run();
    let panel =
        egui::containers::panel::PanelState::load(&harness.ctx, egui::Id::new("row-details"))
            .unwrap()
            .outer_rect;
    let from = egui::pos2(panel.left(), panel.center().y);
    drag_handle(&mut harness, from, from - egui::vec2(250.0, 0.0));
    let panel =
        egui::containers::panel::PanelState::load(&harness.ctx, egui::Id::new("row-details"))
            .unwrap()
            .outer_rect;
    let search = harness.get_by_role(egui::accesskit::Role::TextInput).rect();
    let columns = harness.get_by_label("Columns").rect();
    let next = harness.get_by_label("Next  ›").rect();
    assert!(
        search.width() >= 40.0 && search.right() < columns.left() && next.right() < panel.left(),
        "search={search:?}, columns={columns:?}, next={next:?}, details={panel:?}"
    );
}

fn drag_handle(harness: &mut Harness<'_, Dashboard>, from: egui::Pos2, to: egui::Pos2) {
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.run();
    harness.hover_at(to);
    harness.run();
    harness.drop_at(to);
    harness.run();
}

#[test]
fn navigation_pane_can_contract_after_expanding_without_resetting_the_tree() {
    for long_title in [false, true] {
        let mut dashboard = fixture_dashboard();
        dashboard.tree.set_openness("pisct".into(), false);
        if long_title {
            dashboard.navigation[1].children[1].title =
                "L02 · A long ledger title that should never prevent the navigation pane from shrinking".into();
        }
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1568.0, 900.0))
            .build_ui_state(
                |ui, dashboard: &mut Dashboard| dashboard.show(ui),
                dashboard,
            );
        harness.run();
        let panel_rect = |harness: &Harness<'_, Dashboard>| {
            egui::containers::panel::PanelState::load(
                &harness.ctx,
                egui::Id::new("dashboard-navigation"),
            )
            .unwrap()
            .outer_rect
        };
        for width in [400.0, 180.0, 320.0, 200.0] {
            let before = panel_rect(&harness);
            let from = egui::pos2(before.right(), before.center().y);
            let to = egui::pos2(before.left() + width, before.center().y);
            drag_handle(&mut harness, from, to);
            let actual = panel_rect(&harness);
            assert!(
                (actual.width() - width).abs() <= 2.0,
                "long_title={long_title}, requested={width}, before={before:?}, actual={actual:?}"
            );
            assert_eq!(harness.state().tree.is_open(&"pisct".into()), Some(false));
            assert_eq!(
                harness.state().tree.selected(),
                &["surgeist/L02".to_owned()]
            );
            harness.run_steps(2);
            assert_eq!(
                panel_rect(&harness),
                actual,
                "width must remain stable after release"
            );
        }
    }
}

#[test]
#[ignore = "renders review artifacts to PISCT_DASHBOARD_RENDER_DIR"]
fn render_dashboard_design() {
    let directory = std::path::PathBuf::from(
        std::env::var_os("PISCT_DASHBOARD_RENDER_DIR").expect("output directory"),
    );
    std::fs::create_dir_all(&directory).unwrap();
    for (name, theme, width) in [
        ("dark", egui::Theme::Dark, 1568.0),
        ("light", egui::Theme::Light, 1568.0),
        ("narrow", egui::Theme::Dark, 900.0),
    ] {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(width, 1000.0))
            .build_ui_state(
                move |ui, dashboard: &mut Dashboard| {
                    ui.ctx().set_theme(theme);
                    dashboard.show(ui);
                },
                fixture_dashboard(),
            );
        harness.run();
        harness.get_by_label("surgeist/L02/D01/V07").click();
        harness.run();
        assert!(harness.query_by_label("Close details").is_some());
        harness
            .render()
            .unwrap()
            .save(directory.join(format!("pisct-dashboard-{name}.png")))
            .unwrap();
    }
}

#[tokio::test]
async fn previous_page_returns_to_the_table_and_refresh_clears_page_history() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = crate::test_support::Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let location =
        assembly::address(&format!("{}/{}", fixture.workspace, seed.ledger.path()), "").unwrap();
    let cancellation = tokio_util::sync::CancellationToken::new();
    let mut cache = assembly::Cache::new(64 * 1024 * 1024);
    let first = assembly::load(&fixture.application, &location, &cancellation, &mut cache)
        .await
        .unwrap();
    let next = first
        .table
        .as_ref()
        .unwrap()
        .next
        .as_ref()
        .unwrap()
        .location
        .clone();
    let second = assembly::load(&fixture.application, &next, &cancellation, &mut cache)
        .await
        .unwrap();
    let mut dashboard = fixture_dashboard();
    dashboard.location = location.clone();
    dashboard.view.current = Some(first.clone());
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            dashboard,
        );
    harness.run();
    harness.get_by_label("Next  ›").click();
    harness.run();
    assert_eq!(harness.state().location.key(), next.key());
    assert_eq!(harness.state().history.len(), 1);
    harness.state_mut().view.current = Some(second);
    harness.run();
    harness.get_by_label("‹  Previous").click();
    harness.run();
    assert_eq!(harness.state().location.key(), location.key());
    assert!(harness.state().history.is_empty());
    harness.state_mut().view.current = Some(first);
    harness.run();
    harness.get_by_label("Next  ›").click();
    harness.run();
    harness.get_by_label("Refresh").click();
    harness.run();
    assert!(harness.state().history.is_empty());
    assert!(
        matches!(&harness.state().location, Location::Ledger {request, ..}
        if matches!(request.as_ref(), pisct_ledger::NavigationQuery::Status(_)))
    );
}

#[test]
fn open_address_control_reveals_navigation_on_demand() {
    let (interests, _received) = tokio::sync::watch::channel(Interest {
        navigation: 1,
        location: Location::Workspaces,
        focused: true,
    });
    let (_events, received_events) = tokio::sync::mpsc::channel(4);
    let mut dashboard = Dashboard::new(Backend {
        interests,
        events: received_events,
        shutdown: tokio_util::sync::CancellationToken::new(),
    });
    dashboard.view.current = Some(Snapshot::default());
    let mut harness = Harness::new_ui_state(
        |ui, dashboard: &mut Dashboard| dashboard.show(ui),
        dashboard,
    );
    assert!(
        harness.query_by_label("Open").is_none(),
        "address entry starts collapsed"
    );
    harness.get_by_label("Open address").click();
    harness.run();
    harness.state_mut().address = "sample/L01/D01/V01".into();
    harness.get_by_label("Open").click();
    harness.run();
    assert_eq!(harness.state().location.key(), "sample/L01/D01/V01");
    assert!(harness.query_by_label("Open").is_none());
}

fn project_node(name: &str, children: Vec<NavigationNode>) -> NavigationNode {
    NavigationNode {
        _source_lease: None,
        id: format!("project/{name}"),
        title: name.into(),
        location: None,
        children_loaded: true,
        children,
    }
}

#[test]
fn project_selection_toggles_children_without_changing_the_selected_table() {
    let mut dashboard = fixture_dashboard();
    let original = dashboard.location.key();
    dashboard.navigation = vec![project_node("engineering", dashboard.navigation)];
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui_state(
            |ui, dashboard: &mut Dashboard| dashboard.show(ui),
            dashboard,
        );
    harness.run();
    assert!(harness.query_by_label("PISCT defects").is_some());
    harness.get_by_label("engineering").click();
    harness.run();
    assert!(harness.query_by_label("PISCT defects").is_none());
    assert_eq!(harness.state().location.key(), original);
    harness.get_by_label("engineering").click();
    harness.run();
    assert!(harness.query_by_label("PISCT defects").is_some());
    assert_eq!(harness.state().location.key(), original);
}

#[test]
fn root_regrouping_keeps_loaded_ledgers_and_removes_empty_groups() {
    let dashboard = fixture_dashboard();
    let mut nodes = vec![project_node("old", dashboard.navigation.clone())];
    let mut moved = dashboard.navigation[1].clone();
    moved.children.clear();
    moved.children_loaded = false;
    let mut ungrouped = dashboard.navigation[0].clone();
    ungrouped.children.clear();
    ungrouped.children_loaded = false;
    reconcile_roots(&mut nodes, &[project_node("new", vec![moved]), ungrouped]);
    assert!(find_node(&nodes, "project/old").is_none());
    assert_eq!(nodes[0].id, "project/new");
    assert_eq!(nodes[1].id, "pisct");
    assert_eq!(find_node(&nodes, "surgeist").unwrap().children.len(), 2);
    assert_eq!(find_node(&nodes, "pisct").unwrap().children.len(), 1);
    assert!(find_node(&nodes, "surgeist").unwrap().children_loaded);
    let fresh_children = vec![dashboard.navigation[1].children[0].clone()];
    merge_navigation(&mut nodes, Some("surgeist"), &fresh_children);
    assert_eq!(find_node(&nodes, "surgeist").unwrap().children.len(), 1);
    reconcile_roots(&mut nodes, &[]);
    assert!(nodes.is_empty());
}

#[test]
fn stale_group_reply_cannot_move_navigation_and_current_reply_preserves_page_history() {
    use crate::refresh::LoadId;
    let mut dashboard = fixture_dashboard();
    let (send, receive) = tokio::sync::mpsc::channel(4);
    dashboard.backend.events = receive;
    dashboard.history.push(dashboard.location.clone());
    let before = dashboard.location.key();
    let mut snapshot = dashboard.view.current.clone().unwrap();
    snapshot.root_navigation = Some(vec![project_node(
        "engineering",
        dashboard.navigation.clone(),
    )]);
    send.try_send(Event::Loaded {
        id: LoadId {
            navigation: 0,
            connection: 0,
        },
        snapshot: Box::new(snapshot.clone()),
    })
    .unwrap();
    dashboard.receive();
    assert!(find_node(&dashboard.navigation, "project/engineering").is_none());
    send.try_send(Event::Loaded {
        id: LoadId {
            navigation: 1,
            connection: 0,
        },
        snapshot: Box::new(snapshot),
    })
    .unwrap();
    dashboard.receive();
    assert!(find_node(&dashboard.navigation, "project/engineering").is_some());
    assert_eq!(dashboard.location.key(), before);
    assert_eq!(dashboard.history.len(), 1);
}

#[tokio::test]
async fn selected_ledger_reads_refresh_registry_groups_and_new_empty_ledgers_together() {
    let directory = tempfile::tempdir().unwrap();
    let fixture = crate::test_support::Fixture::start(&directory.path().join("registry.db")).await;
    let seed = fixture.seed_ledger().await;
    let location =
        assembly::address(&format!("{}/{}", fixture.workspace, seed.ledger.path()), "").unwrap();
    let cancellation = tokio_util::sync::CancellationToken::new();
    let mut cache = assembly::Cache::new(64 * 1024 * 1024);
    let before = assembly::load(&fixture.application, &location, &cancellation, &mut cache)
        .await
        .unwrap();
    assert!(
        before
            .root_navigation
            .as_ref()
            .unwrap()
            .iter()
            .all(|node| node.location.is_some())
    );
    let directory = fixture.application.list_workspaces().await.unwrap();
    fixture
        .application
        .set_workspace_project(
            &fixture.workspace,
            Some(pisct_host::ProjectName::new("engineering").unwrap()),
            directory.revision().unwrap(),
        )
        .await
        .unwrap();
    let schema = pisct_ledger::LedgerSchema::new(vec![pisct_ledger::Column::new(
        pisct_ledger::ColumnKey::new("title").unwrap(),
        pisct_ledger::ColumnLabel::new("Title").unwrap(),
        pisct_ledger::ColumnType::Text,
        true,
    )])
    .unwrap();
    fixture
        .application
        .command_ledger(
            &fixture.workspace,
            pisct_ledger::Command::CreateLedger(pisct_ledger::CreateLedger::new(
                seed.guard,
                pisct_ledger::LedgerDefinition::new(
                    pisct_ledger::LedgerTitle::new("Empty plans").unwrap(),
                    schema,
                ),
            )),
        )
        .await
        .unwrap();
    let after = assembly::load(&fixture.application, &location, &cancellation, &mut cache)
        .await
        .unwrap();
    let roots = after.root_navigation.as_ref().unwrap();
    assert_eq!(roots[0].id, "project/engineering");
    assert!(roots[0].location.is_none());
    assert_eq!(roots[0].children[0].id, fixture.workspace.as_str());
    assert_eq!(after.navigation.len(), before.navigation.len() + 1);
    assert_eq!(after.navigation.last().unwrap().title, "L02 · Empty plans");
    assert_eq!(
        after.table.as_ref().unwrap().address,
        before.table.as_ref().unwrap().address
    );
}
