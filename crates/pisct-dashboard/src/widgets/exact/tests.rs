use super::*;
use egui_kittest::{Harness, kittest::Queryable};

fn snapshot(body: &str) -> Snapshot {
    Snapshot {
        title: "sample/L01/R01/V01".into(),
        exact_fields: Some(vec![
            ExactField {
                key: "body".into(),
                value: ExactValue::Text(body.into()),
            },
            ExactField {
                key: "state".into(),
                value: ExactValue::Scalar("**open**".into()),
            },
        ]),
        ..Snapshot::default()
    }
}

#[test]
fn source_and_copy_preserve_literal_markdown_in_both_themes() {
    for dark in [true, false] {
        let source = "# Plan\n\n**Bold** and `code`.\n\n- [x] Done\n- [ ] Pending\n\n<div>literal HTML</div>\n";
        let snapshot = snapshot(source);
        let mut state = ExactState::default();
        state.accept(&snapshot);
        let mut harness = Harness::new_ui(|ui| {
            ui.ctx().set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap());
        });
        assert!(harness.query_by_label("Plan").is_some());
        assert!(harness.query_by_label("**open**").is_some());
        harness.get_by_label("Source").click();
        harness.run();
        assert!(harness.query_by_label(source).is_some());
        harness.get_by_label("Copy source").click();
        harness.step();
        assert!(
            harness
                .output()
                .platform_output
                .commands
                .iter()
                .any(|command| {
                    matches!(command, egui::OutputCommand::CopyText(text) if text == source)
                })
        );
    }
}

#[test]
fn state_is_released_when_document_changes_or_leaving_exact_views() {
    let mut state = ExactState::default();
    let mut first = snapshot("first");
    state.accept(&first);
    state.fields.insert(
        "body".into(),
        FieldState {
            source: true,
            ..FieldState::default()
        },
    );
    state.accept(&first);
    assert!(state.fields["body"].source);
    first.title = "sample/L01/R01/V02".into();
    state.accept(&first);
    assert!(state.fields.is_empty());
    state.fields.insert("body".into(), FieldState::default());
    state.accept(&Snapshot::default());
    assert!(state.fields.is_empty());
    assert!(state.revision.is_none());
}

#[test]
fn only_http_and_https_links_reach_browser_commands() {
    for (destination, allowed) in [
        ("https://example.org/", true),
        ("http://example.org/", true),
        ("HTTPS://example.org/", true),
        ("file:///tmp/secret", false),
        ("javascript:alert(1)", false),
        ("mailto:test@example.org", false),
        ("../relative", false),
        ("#heading", false),
    ] {
        let snapshot = snapshot(&format!("[Go]({destination})"));
        let mut state = ExactState::default();
        state.accept(&snapshot);
        let mut harness = Harness::new_ui(|ui| {
            state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap())
        });
        harness.get_by_label("Go").click();
        harness.step();
        let opened = harness
            .output()
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)));
        assert_eq!(opened, allowed, "{destination}");
    }
}

#[test]
fn long_document_scrolls_to_its_last_paragraph() {
    let source = (1..=80)
        .map(|index| format!("Paragraph {index:02}\n\n"))
        .collect::<String>();
    let snapshot = snapshot(&source);
    let mut widgets = crate::widgets::WidgetState::default();
    widgets.accept(&snapshot);
    let mut search = String::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 400.0))
        .with_max_steps(120)
        .build_ui(|ui| {
            widgets.show(ui, &snapshot, &mut search, false);
        });
    let first_top = harness.get_by_label("Paragraph 01").rect().top();
    harness.hover_at(egui::pos2(300.0, 250.0));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        phase: egui::TouchPhase::Move,
        delta: egui::vec2(0.0, -10000.0),
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let last = harness.get_by_label("Paragraph 80").rect();
    assert!(
        last.top() >= 0.0 && last.bottom() <= 400.0,
        "last paragraph must be reachable: {last:?}"
    );
    assert!(harness.get_by_label("Paragraph 01").rect().top() < first_top);
}

#[test]
fn clicking_task_marker_does_not_change_rendered_check_state_or_source() {
    let source = "- [ ] Pending\n- [x] Done\n";
    let snapshot = snapshot(source);
    let mut state = ExactState::default();
    state.accept(&snapshot);
    let mut harness = Harness::new_ui(|ui| {
        state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap())
    });
    harness.run();
    let before = harness.output().shapes.clone();
    let label = harness.get_by_label("Pending").rect();
    let marker = egui::pos2(label.left() - 12.0, label.center().y);
    harness.hover_at(marker);
    harness.drag_at(marker);
    harness.drop_at(marker);
    harness.run();
    assert_eq!(
        harness.output().shapes,
        before,
        "read-only task markers must retain their visual check state after clicking"
    );
    harness.get_by_label("Copy source").click();
    harness.step();
    assert!(
        harness.output().platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == source)
        )
    );
}

#[test]
fn long_field_text_wraps_within_the_revision_view() {
    let paragraph =
        "Readable text should wrap within the field instead of extending beyond the window. "
            .repeat(12)
            .trim()
            .to_owned();
    for source in [false, true] {
        let snapshot = snapshot(&paragraph);
        let mut widgets = crate::widgets::WidgetState::default();
        widgets.accept(&snapshot);
        let mut search = String::new();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 700.0))
            .build_ui(|ui| {
                widgets.show(ui, &snapshot, &mut search, false);
            });
        if source {
            harness.get_by_label("Source").click();
            harness.run();
        }
        harness.set_size(egui::vec2(600.0, 700.0));
        harness.run();
        let rect = harness.get_by_label(paragraph.as_str()).rect();
        assert!(rect.right() <= 600.0, "field must fit viewport: {rect:?}");
        assert!(
            rect.height() > 40.0,
            "long text must occupy multiple lines: {rect:?}"
        );
    }
}

#[test]
fn rendered_table_cells_wrap_within_the_revision_view() {
    let paragraph = "A long table value should remain readable inside the revision window. "
        .repeat(8)
        .trim()
        .to_owned();
    let snapshot = snapshot(&format!(
        "| Owner/path under `crates/example/` | Required change |\n| --- | --- |\n| New `src/implementation.rs` and related tests | {paragraph} |\n| More | Open |\n\nAfter the table, paragraphs must stay within the window as well."
    ));
    let mut widgets = crate::widgets::WidgetState::default();
    widgets.accept(&snapshot);
    let mut search = String::new();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_ui(|ui| {
            widgets.show(ui, &snapshot, &mut search, false);
        });
    harness.set_size(egui::vec2(700.0, 700.0));
    harness.run();
    assert!(harness.get_by_label("Open").rect().right() <= 700.0);
    assert!(
        harness
            .get_by_label("After the table, paragraphs must stay within the window as well.")
            .rect()
            .right()
            <= 700.0
    );
    let rect = harness.get_by_label(paragraph.as_str()).rect();
    assert!(
        rect.width() >= 200.0,
        "table must use available width: {rect:?}"
    );
    assert!(
        rect.right() <= 700.0,
        "table text must fit viewport: {rect:?}"
    );
    assert!(rect.height() > 40.0, "table text must wrap: {rect:?}");
}

#[test]
fn mixed_table_content_fits_columns_without_inflating_or_clipping_rows() {
    let source = "| Pairing | Proof obligation |\n| --- | --- |\n| Current mix | Require the same ratio: `candidate_ratio * 100 == current_coefficient` and preserve the original semantic identity. |\n| Next pairing | Prose followed by `a_very_long_function_name_with_arguments_and_more_arguments` and a final explanation. |\n| Last pairing | End of table |";
    let snapshot = snapshot(source);
    let mut state = ExactState::default();
    state.accept(&snapshot);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(700.0, 1000.0))
        .build_ui(|ui| state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap()));
    harness.run();
    for width in [700.0, 500.0, 1000.0] {
        harness.set_size(egui::vec2(width, 1000.0));
        harness.run();
        let first = harness.get_by_label("Current mix").rect();
        let next = harness.get_by_label("Next pairing").rect();
        assert!(
            next.top() - first.top() < 180.0,
            "short mixed cell must not inflate its row: {first:?}, {next:?}"
        );
        for shape in &harness.output().shapes {
            if let egui::epaint::Shape::Text(text) = &shape.shape {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                assert!(
                    rect.right() <= width,
                    "text must fit viewport: {} {rect:?}",
                    text.galley.job.text
                );
                assert!(
                    shape.clip_rect.contains_rect(rect),
                    "text must not be clipped: {} {rect:?}, {:?}",
                    text.galley.job.text,
                    shape.clip_rect
                );
            }
        }
    }
}

#[test]
fn tables_preserve_containers_references_literal_html_and_source() {
    let source = "Before [outside][ref].\n\n> | Quoted | Value |\n> | --- | --- |\n> | **Bold** and *italic* | [inside][ref] |\n>\n> After quote table.\n\n- List item\n\n  | Nested | Value |\n  | --- | --- |\n  | `code` | nested cell |\n\n  After list table.\n\n| One | Two | Three |\n| --- | :---: | ---: |\n| ~~struck~~ | literal <span>html</span> | final cell |\n\n<!--pisct-rendered-table:0-->\n\n[ref]: https://example.org/\n\nAfter all tables.";
    for dark in [true, false] {
        let snapshot = snapshot(source);
        let mut state = ExactState::default();
        state.accept(&snapshot);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 1300.0))
            .build_ui(|ui| {
                ui.ctx().set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap());
            });
        harness.run();
        for text in [
            "Bold and italic",
            "inside",
            "nested cell",
            "After quote table.",
            "After list table.",
            "literal <span>html</span>",
            "<!--pisct-rendered-table:0-->\n",
            "After all tables.",
        ] {
            assert!(harness.query_by_label(text).is_some(), "missing {text:?}");
        }
        harness.get_by_label("inside").click();
        harness.step();
        assert!(harness.output().platform_output.commands.iter().any(|command| matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == "https://example.org/")));
        harness.get_by_label("Copy source").click();
        harness.step();
        assert!(harness.output().platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == source)
        ));
        harness.get_by_label("Source").click();
        harness.run();
        assert!(harness.query_by_label(source).is_some());
    }
}

#[test]
fn table_links_only_open_http_and_https() {
    for delimiter in ["---", ":---:", "---:"] {
        for (url, allowed) in [
            ("https://example.org", true),
            ("http://example.org", true),
            ("file:///tmp/test", false),
            ("javascript:alert(1)", false),
        ] {
            let snapshot = snapshot(&format!("| Link |\n| {delimiter} |\n| [Go]({url}) |"));
            let mut state = ExactState::default();
            state.accept(&snapshot);
            let mut harness = Harness::new_ui(|ui| {
                state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap())
            });
            harness.get_by_label("Go").click();
            harness.step();
            assert_eq!(
                harness
                    .output()
                    .platform_output
                    .commands
                    .iter()
                    .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_))),
                allowed,
                "{url}"
            );
        }
    }
}

#[test]
#[ignore = "renders Markdown table review artifacts to PISCT_DASHBOARD_RENDER_DIR"]
fn render_mixed_markdown_tables() {
    let directory = std::path::PathBuf::from(
        std::env::var_os("PISCT_DASHBOARD_RENDER_DIR").expect("output directory"),
    );
    std::fs::create_dir_all(&directory).unwrap();
    let source = "## Frozen/current pairing\n\n| Pairing | Proof obligation |\n| --- | --- |\n| Named/hex/transparent/currentColor/system | Existing defined identity mapping only; no new numeric conversion. Deprecated unsupported values remain `None`. |\n| HSL saturation/lightness and HWB whiteness/blackness | Frozen values are ratios, current percentages are coefficients. Prove `candidate_ratio * 100 == current_coefficient` using exact arithmetic; preserve the original semantic identity. |\n| Current mix | Require representable method/arity, recursively proved colors and exact comparison of every coefficient. |\n\n## Implementation boundaries\n\n| Owner | Required change |\n| --- | --- |\n| `parse_typed_relative_color_expression` Number/Percentage/Dimension (around `parse_relative_angle`, lines 1205–1214) | Shared literal admission, outer result-domain validation, same original environment; exact-angle path avoids cache. Existing predefined relative signatures are unchanged. |\n| `parse_color` early relative and mix returns | Route every current/candidate pairing through the single proof boundary below. Retain original semantics. |";
    for (name, dark, width) in [
        ("dark", true, 1000.0),
        ("light", false, 1000.0),
        ("narrow", true, 600.0),
    ] {
        let snapshot = snapshot(source);
        let mut state = ExactState::default();
        state.accept(&snapshot);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(width, 1200.0))
            .build_ui(|ui| {
                ui.ctx().set_theme(if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
                crate::theme::apply(ui.ctx());
                state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap());
            });
        harness.run();
        harness
            .render()
            .unwrap()
            .save(directory.join(format!("markdown-tables-{name}.png")))
            .unwrap();
    }
}

#[test]
fn table_footnotes_remain_visually_distinct_from_cell_values() {
    let snapshot = snapshot("| Value |\n| --- |\n| Result[^1] |\n\n[^1]: Supporting note\n");
    let mut state = ExactState::default();
    state.accept(&snapshot);
    let mut harness = Harness::new_ui(|ui| {
        state.show(ui, &snapshot.title, snapshot.exact_fields.as_ref().unwrap())
    });
    harness.run();
    let job = harness
        .output()
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == "Result1" => {
                Some(&text.galley.job)
            }
            _ => None,
        })
        .expect("rendered cell");
    let body = &job.sections[0].format;
    let reference = &job
        .sections
        .iter()
        .find(|section| section.byte_range.end.0 == job.text.len())
        .expect("footnote marker format")
        .format;
    assert!(
        reference.font_id.size < body.font_id.size,
        "footnote marker must be smaller than the value"
    );
    assert_eq!(
        reference.valign,
        egui::Align::TOP,
        "footnote marker must be raised"
    );
}
