use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::WidgetAction;
use crate::model::Document;

#[derive(Debug, PartialEq, Eq)]
enum Target {
    External,
    Internal,
    Blocked,
}

struct PreparedMarkdown {
    text: String,
    links: Vec<String>,
}

fn prepare_markdown(source: &str) -> PreparedMarkdown {
    let mut replacements = Vec::new();
    let mut image_start = 0;
    let mut image_depth = 0;
    let mut alt = String::new();
    for (event, span) in Parser::new_ext(source, parser_options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Image { .. }) => {
                if image_depth == 0 {
                    image_start = span.start;
                    alt.clear();
                }
                image_depth += 1;
            }
            Event::End(TagEnd::Image) => {
                image_depth -= 1;
                if image_depth == 0 {
                    let escaped = alt.chars().fold(String::new(), |mut text, character| {
                        if character.is_ascii_punctuation() {
                            text.push('\\');
                        }
                        text.push(character);
                        text
                    });
                    replacements.push((
                        image_start..span.end,
                        format!("\\[Image omitted: {escaped}\\]"),
                    ));
                }
            }
            Event::Text(text) | Event::Code(text) if image_depth > 0 => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak if image_depth > 0 => alt.push(' '),
            _ => {}
        }
    }
    let mut text = String::with_capacity(source.len());
    let mut consumed = 0;
    for (range, replacement) in replacements {
        text.push_str(&source[consumed..range.start]);
        text.push_str(&replacement);
        consumed = range.end;
    }
    text.push_str(&source[consumed..]);
    let links = Parser::new_ext(&text, parser_options())
        .filter_map(|event| {
            if let Event::Start(Tag::Link { dest_url, .. }) = event {
                Some(dest_url.into_string())
            } else {
                None
            }
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    PreparedMarkdown { text, links }
}

// Keep parsing aligned with CommonMarkViewer, including its enabled heading IDs.
fn parser_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_HEADING_ATTRIBUTES
}

fn classify_target(target: &str) -> Target {
    if target.is_empty()
        || target.chars().any(|character| {
            character.is_whitespace() || character.is_control() || character == '\\'
        })
    {
        return Target::Blocked;
    }
    if let Some((scheme, rest)) = target.split_once("://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return if (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !host.is_empty()
        {
            Target::External
        } else {
            Target::Blocked
        };
    }
    if target.contains(':') || target.starts_with('/') {
        Target::Blocked
    } else {
        Target::Internal
    }
}

fn published_address(address: &str) -> bool {
    address.parse::<pisct_core::RevisionPath>().is_ok()
        || address
            .split_once('/')
            .is_some_and(|(_, path)| path.parse::<pisct_core::RevisionPath>().is_ok())
}

struct Measurement {
    width: f32,
    line_height: f32,
    height: f32,
}

struct CachedSection {
    markdown: PreparedMarkdown,
    measurement: Option<Measurement>,
}

struct CachedDocument {
    source: Arc<Document>,
    sections: Vec<CachedSection>,
    search: String,
    matches: Vec<bool>,
}

impl CachedDocument {
    fn new(source: &Arc<Document>) -> Self {
        Self {
            source: Arc::clone(source),
            sections: source
                .sections
                .iter()
                .map(|section| CachedSection {
                    markdown: prepare_markdown(&section.body),
                    measurement: None,
                })
                .collect(),
            search: String::new(),
            matches: vec![false; source.sections.len()],
        }
    }

    fn search(&mut self, search: &str) {
        if search == self.search {
            return;
        }
        self.search = search.to_owned();
        let query = search.to_lowercase();
        self.matches = self
            .source
            .sections
            .iter()
            .map(|section| {
                !query.is_empty()
                    && (section.heading.to_lowercase().contains(&query)
                        || section.body.to_lowercase().contains(&query))
            })
            .collect();
    }
}

#[derive(Default)]
pub(super) struct DocumentState {
    markdown: CommonMarkCache,
    // Frozen before/current/expanded evidence may share one canonical revision.
    // Its stable position distinguishes presentation instances, not authority.
    documents: BTreeMap<(usize, String), CachedDocument>,
    visible_clause: Option<String>,
    focus: Option<String>,
    blocked_link: bool,
}

impl DocumentState {
    pub(super) fn visible_clause(&self) -> Option<&str> {
        self.visible_clause.as_deref()
    }

    pub(super) fn focus_clause(&mut self, address: String) {
        self.focus = Some(address);
    }

    pub(super) fn begin_frame(&mut self, documents: &[Arc<Document>]) {
        self.visible_clause = None;
        self.markdown.link_hooks_clear();
        self.documents.retain(|(position, address), _| {
            documents
                .get(*position)
                .is_some_and(|document| &document.address == address)
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        position: usize,
        document: &Arc<Document>,
        search: &str,
    ) -> Vec<WidgetAction> {
        let instance = (position, document.address.clone());
        if !self
            .documents
            .get(&instance)
            .is_some_and(|cached| Arc::ptr_eq(&cached.source, document))
        {
            self.documents
                .insert(instance.clone(), CachedDocument::new(document));
        }
        let cached = self
            .documents
            .get_mut(&instance)
            .expect("inserted document cache");
        cached.search(search);
        let mut actions = Vec::new();
        let published = published_address(&document.address);
        let selection = ui
            .ctx()
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection()
            || ui.input(|input| input.pointer.any_down());
        ui.push_id(&instance, |ui| {
            ui.style_mut().interaction.selectable_labels = true;
            ui.heading(&document.title);
            ui.horizontal(|ui| {
                ui.monospace(&document.address);
                let label = if published { "Copy document address" } else { "Copy path" };
                let copy = ui.small_button(label);
                let copy = if published { copy } else {
                    copy.on_hover_text("This is a planning path, not an immutable clause address. Opening it defaults to the accepted source.")
                };
                if copy.clicked() {
                    ui.ctx().copy_text(document.address.clone());
                }
            });
            for (index, section) in document.sections.iter().enumerate() {
                let address = format!("{}{}{}", document.address, if published { '@' } else { '#' }, section.clause);
                let focused = self
                    .focus
                    .as_deref()
                    .is_some_and(|target| target == address || target == section.clause);
                let width = ui.available_width();
                let line_height = ui.text_style_height(&egui::TextStyle::Body);
                let section_cache = &mut cached.sections[index];
                let skipped_height = section_cache
                    .measurement
                    .as_ref()
                    .filter(|measurement| {
                        !selection
                            && !focused
                            && (measurement.width - width).abs() < 0.5
                            && (measurement.line_height - line_height).abs() < 0.5
                            && !ui.is_rect_visible(egui::Rect::from_min_size(
                                ui.next_widget_position(),
                                egui::vec2(width, measurement.height),
                            ))
                    })
                    .map(|measurement| measurement.height);
                if let Some(height) = skipped_height {
                    ui.push_id(&section.clause, |ui| {
                        ui.allocate_space(egui::vec2(width, height));
                    });
                    ui.add_space(8.0);
                    continue;
                }
                let response = ui
                    .push_id(&section.clause, |ui| {
                        let fill = if cached.matches[index] {
                            ui.visuals().selection.bg_fill.gamma_multiply(0.3)
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        egui::Frame::new()
                            .fill(fill)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                let size = 22.0 - section.depth.min(3) as f32 * 2.0;
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("{} {}", section.clause, section.heading)).size(size).strong(),
                                    )
                                    .selectable(true),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(&address).small().weak());
                                    if published && ui.small_button("Copy clause address").clicked() {
                                        ui.ctx().copy_text(address.clone());
                                    }
                                });
                                self.markdown.link_hooks_clear();
                                for target in &section_cache.markdown.links {
                                    self.markdown.add_link_hook(target.clone());
                                }
                                CommonMarkViewer::new()
                                    .explicit_image_uri_scheme(true)
                                    .enable_scroll_to_heading(true)
                                    .show(ui, &mut self.markdown, &section_cache.markdown.text);
                                for target in &section_cache.markdown.links {
                                    if self.markdown.get_link_hook(target) != Some(true) {
                                        continue;
                                    }
                                    match classify_target(target) {
                                        Target::External => {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(target))
                                        }
                                        Target::Internal => {
                                            if !published && let Some(clause) = target.strip_prefix('#') {
                                                self.focus = Some(format!("{}#{clause}", document.address));
                                                ui.ctx().request_repaint();
                                                continue;
                                            }
                                            let target = target.strip_prefix('#').map_or_else(
                                                || target.clone(),
                                                |clause| format!("{}@{clause}", document.address),
                                            );
                                            actions.push(WidgetAction::InternalLink(target));
                                        }
                                        Target::Blocked => self.blocked_link = true,
                                    }
                                }
                            });
                    })
                    .response;
                section_cache.measurement = Some(Measurement {
                    width,
                    line_height,
                    height: response.rect.height(),
                });
                if response.rect.intersects(ui.clip_rect()) && self.visible_clause.is_none() {
                    self.visible_clause = Some(address);
                }
                if focused {
                    response.scroll_to_me(Some(egui::Align::TOP));
                    self.focus = None;
                }
                ui.add_space(8.0);
            }
            for (label, value) in &document.notes {
                ui.strong(label);
                ui.add(egui::Label::new(value).selectable(true).wrap());
            }
            for link in &document.links {
                if ui.link(&link.label).clicked() {
                    actions.push(WidgetAction::Navigate(link.location.clone()));
                }
            }
            if self.blocked_link {
                ui.weak("Link blocked: only HTTP(S) websites and PISCT addresses are allowed.");
            }
        });
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Section;
    use egui_kittest::{Harness, kittest::Queryable};
    use pulldown_cmark::{Event, Parser, Tag};

    #[test]
    fn image_assets_are_removed_while_authored_markdown_and_code_are_preserved() {
        let source = "# Heading\n\nKeep **strong** text.\n\n![remote](https://example.test/a.png)\n![local](file:///private/a.png)\n![relative](a.png)\n![inline](data:image/png;base64,AA==)\n\n`![code](file:///literal)`";
        let prepared = prepare_markdown(source);
        assert!(prepared.text.contains("# Heading"));
        assert!(prepared.text.contains("Keep **strong** text."));
        assert!(prepared.text.contains("`![code](file:///literal)`"));
        assert!(prepared.text.contains("remote"));
        assert!(
            !Parser::new(&prepared.text)
                .any(|event| matches!(event, Event::Start(Tag::Image { .. })))
        );
    }

    #[test]
    fn every_rendered_link_is_intercepted_including_references_and_encoded_schemes() {
        let prepared = prepare_markdown(
            "[reference][safe] [unsafe](javascript:alert) [encoded](javas&#99;ript:alert) <mailto:a@example.test> [clause](#purpose)\n\n[safe]: https://example.test/doc",
        );
        assert_eq!(
            prepared.links,
            vec![
                "#purpose",
                "https://example.test/doc",
                "javascript:alert",
                "mailto:a@example.test"
            ]
        );
    }

    #[test]
    fn only_explicit_http_urls_or_internal_addresses_are_dispatchable() {
        for target in [
            "https://example.test/a",
            "http://localhost/doc",
            "HTTPS://example.test",
        ] {
            assert_eq!(classify_target(target), Target::External, "{target}");
        }
        for target in ["#2", "P01/I01/S01/V01@1", "P01/I01/S01/C02"] {
            assert_eq!(classify_target(target), Target::Internal, "{target}");
        }
        for target in [
            "javascript:alert(1)",
            "data:text/html,a",
            "file:///private/a",
            "mailto:a@b",
            "//example.test",
            "https://",
            "https://#empty",
            "https://example.test\n/file",
            " https://example.test",
            "https:\\example.test",
        ] {
            assert_eq!(classify_target(target), Target::Blocked, "{target}");
        }
    }

    #[test]
    fn continuous_document_exposes_both_clauses_and_canonical_fragment_navigation() {
        let document = Arc::new(Document {
            source_lease: None,
            address: "P01/V01".into(),
            title: "Project vision".into(),
            sections: vec![
                Section {
                    clause: "1".into(),
                    heading: "Purpose".into(),
                    body: "First clause body. [Open scope](#2)".into(),
                    depth: 0,
                },
                Section {
                    clause: "2".into(),
                    heading: "Scope".into(),
                    body: "Second clause body.".into(),
                    depth: 0,
                },
            ],
            links: Vec::new(),
            notes: Vec::new(),
        });
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (DocumentState, Arc<Document>, Vec<WidgetAction>)| {
                state.2.extend(state.0.show(ui, 0, &state.1, ""));
            },
            (DocumentState::default(), document, Vec::new()),
        );
        harness.get_by_label("1 Purpose");
        harness.get_by_label("2 Scope");
        harness.get_by_label("Second clause body.");
        harness.get_by_label("Open scope").click();
        harness.run();
        assert!(
            matches!(harness.state().2.last(), Some(WidgetAction::InternalLink(address)) if address == "P01/V01@2")
        );
    }

    fn fixture(body: &str) -> Arc<Document> {
        Arc::new(Document {
            source_lease: None,
            address: "P01/V01".into(),
            title: "Vision".into(),
            sections: vec![Section {
                clause: "1".into(),
                heading: "Purpose".into(),
                body: body.into(),
                depth: 0,
            }],
            links: Vec::new(),
            notes: Vec::new(),
        })
    }

    #[test]
    fn headings_display_the_complete_authored_clause_number() {
        let mut document = (*fixture("First clause body.")).clone();
        document.sections.push(Section {
            clause: "1.2.3".into(),
            heading: "Evidence".into(),
            body: "Nested clause body.".into(),
            depth: 3,
        });
        let document = Arc::new(document);
        let mut state = DocumentState::default();
        let harness = Harness::new_ui(|ui| {
            state.show(ui, 0, &document, "");
        });
        harness.get_by_label("1 Purpose");
        harness.get_by_label("1.2.3 Evidence");
        assert!(harness.query_by_label("Purpose").is_none());
        assert!(harness.query_by_label("Evidence").is_none());
    }

    #[test]
    fn rendered_images_never_reach_an_asset_loader() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Probe(Arc<AtomicUsize>);
        impl egui::load::BytesLoader for Probe {
            fn id(&self) -> &str {
                "dashboard-asset-probe"
            }
            fn load(&self, _: &egui::Context, _: &str) -> egui::load::BytesLoadResult {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(egui::load::LoadError::Loading(
                    "asset access forbidden".into(),
                ))
            }
            fn forget(&self, _: &str) {}
            fn forget_all(&self) {}
            fn byte_size(&self) -> usize {
                0
            }
        }
        let document = fixture(
            "![remote](https://example.test/image.png)\n\n![file](file:///private/image.png)\n\n<img src=\"https://example.test/html.png\">",
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let probe = Arc::new(Probe(Arc::clone(&calls)));
        let mut state = DocumentState::default();
        let mut harness = Harness::new_ui(|ui| {
            ui.ctx().add_bytes_loader(probe.clone());
            state.show(ui, 0, &document, "");
        });
        harness.run_steps(2);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        harness.get_by_label("1 Purpose");
    }

    #[test]
    fn only_a_clicked_http_link_emits_an_external_open_command() {
        let document =
            fixture("[Website](https://example.test/docs) [Unsafe](file:///private/data)");
        let mut state = DocumentState::default();
        let mut harness = Harness::new_ui(|ui| {
            state.show(ui, 0, &document, "");
        });
        assert!(
            !harness
                .output()
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
        );
        harness.get_by_label("Unsafe").click();
        harness.step();
        assert!(
            !harness
                .output()
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
        );
        harness.get_by_label("Website").click();
        harness.step();
        assert!(harness.output().platform_output.commands.iter().any(|command| matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == "https://example.test/docs")));
    }

    #[test]
    fn draft_clauses_copy_only_the_base_path_and_fragment_links_stay_local() {
        let mut document = (*fixture("Draft body. [Local purpose](#1)")).clone();
        document.address = "workspace/P01".into();
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (DocumentState, Arc<Document>, Vec<WidgetAction>)| {
                state.2.extend(state.0.show(ui, 0, &state.1, ""));
            },
            (DocumentState::default(), Arc::new(document), Vec::new()),
        );
        assert!(harness.query_by_label("Copy clause address").is_none());
        harness.get_by_label("Copy path").click();
        harness.step();
        assert!(harness.output().platform_output.commands.iter().any(|command|
            matches!(command, egui::OutputCommand::CopyText(text) if text == "workspace/P01")));
        harness.get_by_label("Local purpose").click();
        harness.step();
        assert!(
            harness.state().2.is_empty(),
            "local draft links never dispatch immutable addresses"
        );
        assert_eq!(harness.state().0.focus.as_deref(), Some("workspace/P01#1"));
    }

    #[test]
    fn replacing_the_visible_snapshot_releases_obsolete_document_cache_owners() {
        let document = fixture("First source");
        let weak = Arc::downgrade(&document);
        let mut state = DocumentState::default();
        {
            let mut harness = Harness::new_ui(|ui| {
                state.show(ui, 0, &document, "");
            });
            harness.run_steps(2);
        }
        drop(document);
        assert!(
            weak.upgrade().is_some(),
            "the current cached body retains its source lease owner"
        );
        state.begin_frame(&[]);
        assert!(
            weak.upgrade().is_none(),
            "obsolete cached bodies must release their source owner"
        );
    }

    #[test]
    fn repeated_revision_evidence_retains_distinct_presentation_instances() {
        use crate::{model::Snapshot, widgets::WidgetState};
        let mut before = (*fixture("Frozen before evidence.")).clone();
        before.title = "Before revision".into();
        let mut current = (*fixture("Frozen current evidence.")).clone();
        current.title = "Current revision".into();
        let mut snapshot = Snapshot {
            documents: vec![Arc::new(before), Arc::new(current)],
            ..Default::default()
        };
        let mut widgets = WidgetState::default();
        {
            let mut harness = Harness::new_ui(|ui| {
                widgets.show(ui, &snapshot, "workspace", "frozen-role", "");
            });
            harness.run_steps(2);
            harness.get_by_label("Frozen before evidence.");
            harness.get_by_label("Frozen current evidence.");
        }
        assert_eq!(
            widgets.documents.documents.len(),
            2,
            "one cache owner per presentation instance"
        );
        snapshot.documents.truncate(1);
        widgets.documents.begin_frame(&snapshot.documents);
        assert_eq!(
            widgets.documents.documents.len(),
            1,
            "obsolete instances are evicted"
        );
    }

    #[test]
    fn long_document_focus_preserves_selection_across_stable_frames() {
        use crate::{model::Snapshot, widgets::WidgetState};
        let mut document = (*fixture("Unused")).clone();
        document.sections = (1..=50)
            .map(|index| Section {
                clause: index.to_string(),
                heading: format!("Heading {index}"),
                body: format!("Selectable clause body number {index}."),
                depth: 0,
            })
            .collect();
        let snapshot = Snapshot {
            documents: vec![Arc::new(document)],
            ..Default::default()
        };
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (WidgetState, Snapshot)| {
                state.0.show(ui, &state.1, "workspace", "P01/V01", "");
            },
            (WidgetState::default(), snapshot),
        );
        harness.run_steps(2);
        assert!(harness.query_by_label("25 Heading 25").is_none());
        harness.state_mut().0.focus_clause("P01/V01@25".into());
        harness.run();
        harness.get_by_label("25 Heading 25");
        let rect = harness
            .get_by_label("Selectable clause body number 25.")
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
        harness.run_steps(2);
        assert!(
            harness
                .ctx
                .plugin::<egui::text_selection::LabelSelectionState>()
                .lock()
                .has_selection()
        );
    }
}
