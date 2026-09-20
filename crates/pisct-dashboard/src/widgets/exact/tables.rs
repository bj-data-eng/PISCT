//! Bounded table layout for mixed Markdown spans. Keep the upstream renderer for
//! surrounding blocks, substituting table callbacks at their original positions.
use std::sync::Arc;

use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};

pub(super) struct Document {
    markdown: String,
    tables: Arc<[Table]>,
    marker: String,
}

struct Table {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Vec<Event<'static>>>>,
}

impl Document {
    pub(super) fn new(source: &str) -> Self {
        // The marker cannot occur in user content (including literal HTML).
        let mut marker = "pisct-rendered-table".to_owned();
        while source.contains(&marker) {
            marker.push('-');
        }
        let mut markdown = String::new();
        let mut tables = Vec::new();
        let mut copied = 0;
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_DEFINITION_LIST;
        let mut events = Parser::new_ext(source, options).into_offset_iter();
        while let Some((event, range)) = events.next() {
            let Event::Start(Tag::Table(alignments)) = event else {
                continue;
            };
            let start = range.start;
            let mut table = Table {
                alignments,
                rows: Vec::new(),
            };
            let mut end = range.end;
            for (event, range) in events.by_ref() {
                match event {
                    Event::Start(Tag::TableHead | Tag::TableRow) => table.rows.push(Vec::new()),
                    Event::Start(Tag::TableCell) => table.rows.last_mut().unwrap().push(Vec::new()),
                    Event::End(TagEnd::Table) => {
                        end = range.end;
                        break;
                    }
                    Event::End(TagEnd::TableHead | TagEnd::TableRow | TagEnd::TableCell) => {}
                    event => table
                        .rows
                        .last_mut()
                        .unwrap()
                        .last_mut()
                        .unwrap()
                        .push(event.into_static()),
                }
            }
            markdown.push_str(&source[copied..start]);
            markdown.push_str(&format!("<!--{marker}:{}-->\n", tables.len()));
            // Keep enclosing list/quote containers alive across the replacement.
            // Their prefix before the first table cell is outside its source range.
            let line_start = source[..start].rfind('\n').map_or(0, |pos| pos + 1);
            let prefix: String = source[line_start..start]
                .chars()
                .map(|c| {
                    if c == '>' || c.is_whitespace() {
                        c
                    } else {
                        ' '
                    }
                })
                .collect();
            markdown.push_str(&prefix);
            markdown.push('\n');
            copied = end;
            tables.push(table);
        }
        markdown.push_str(&source[copied..]);
        Self {
            markdown,
            tables: tables.into(),
            marker,
        }
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, cache: &mut CommonMarkCache) {
        let tables = self.tables.clone();
        let marker = self.marker.clone();
        let render = move |ui: &mut egui::Ui, html: &str| {
            let index = html
                .trim()
                .strip_prefix("<!--")
                .and_then(|text| text.strip_prefix(&marker))
                .and_then(|text| text.strip_prefix(':'))
                .and_then(|text| text.strip_suffix("-->"))
                .and_then(|text| text.parse::<usize>().ok());
            if let Some(table) = index.and_then(|index| tables.get(index)) {
                table.show(ui);
            } else {
                // Raw HTML remains literal, with no image or other resource loading.
                ui.add(egui::Label::new(html).wrap());
            }
        };
        CommonMarkViewer::new()
            .explicit_image_uri_scheme(true)
            .render_html_fn(Some(&render))
            .show(ui, cache, &self.markdown);
    }
}

impl Table {
    fn show(&self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let columns = self.alignments.len().max(1);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::Frame::group(ui.style())
                .inner_margin(0)
                .show(ui, |ui| {
                    ui.set_width(
                        (width - 2.0 * ui.visuals().widgets.noninteractive.bg_stroke.width)
                            .max(1.0),
                    );
                    for (row_index, row) in self.rows.iter().enumerate() {
                        let fill = if row_index % 2 == 1 {
                            ui.visuals().faint_bg_color
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        egui::Frame::new()
                            .fill(fill)
                            .inner_margin(egui::Margin::symmetric(8, 8))
                            .show(ui, |ui| {
                                let cell_width = (ui.available_width() / columns as f32).max(1.0);
                                ui.horizontal_top(|ui| {
                                    for (column, cell) in row.iter().enumerate() {
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(cell_width, 0.0),
                                            egui::Layout::top_down(match self.alignments[column] {
                                                Alignment::Center => egui::Align::Center,
                                                Alignment::Right => egui::Align::Max,
                                                _ => egui::Align::Min,
                                            }),
                                            |ui| {
                                                ui.set_width(cell_width);
                                                show_cell(
                                                    ui,
                                                    cell,
                                                    (cell_width - 12.0).max(1.0),
                                                    self.alignments[column],
                                                    row_index == 0,
                                                );
                                            },
                                        );
                                    }
                                });
                            });
                    }
                });
            ui.add_space(8.0);
        });
    }
}

fn show_cell(
    ui: &mut egui::Ui,
    events: &[Event<'static>],
    width: f32,
    alignment: Alignment,
    header: bool,
) {
    let mut job = egui::text::LayoutJob::default();
    let (mut strong, mut emphasis, mut strike) = (0usize, 0usize, 0usize);
    let mut link = None;
    let mut links = Vec::new();
    let mut characters = 0;
    for event in events {
        let (text, code) = match event {
            Event::Start(Tag::Strong) => {
                strong += 1;
                continue;
            }
            Event::End(TagEnd::Strong) => {
                strong -= 1;
                continue;
            }
            Event::Start(Tag::Emphasis) => {
                emphasis += 1;
                continue;
            }
            Event::End(TagEnd::Emphasis) => {
                emphasis -= 1;
                continue;
            }
            Event::Start(Tag::Strikethrough) => {
                strike += 1;
                continue;
            }
            Event::End(TagEnd::Strikethrough) => {
                strike -= 1;
                continue;
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some((characters, dest_url.as_ref()));
                continue;
            }
            Event::End(TagEnd::Link) => {
                if let Some((start, url)) = link.take() {
                    links.push((start..characters, url));
                }
                continue;
            }
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                (text.as_ref(), false)
            }
            Event::Code(text) => (text.as_ref(), true),
            Event::FootnoteReference(text) => (text.as_ref(), false),
            Event::SoftBreak => (" ", false),
            Event::HardBreak => ("\n", false),
            _ => continue,
        };
        let mut rich = egui::RichText::new(text);
        if matches!(event, Event::FootnoteReference(_)) {
            rich = rich.raised().strong().small();
        }
        if header || strong > 0 {
            rich = rich.strong();
        }
        if emphasis > 0 {
            rich = rich.italics();
        }
        if strike > 0 {
            rich = rich.strikethrough();
        }
        if code {
            rich = rich.code();
        }
        if link.is_some() {
            rich = rich.color(ui.visuals().hyperlink_color).underline();
        }
        rich.append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            egui::Align::Center,
        );
        characters += text.chars().count();
    }
    job.wrap.max_width = width;
    job.halign = match alignment {
        Alignment::Center => egui::Align::Center,
        Alignment::Right => egui::Align::Max,
        _ => egui::Align::Min,
    };
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let response = ui.add(egui::Label::new(galley.clone()).sense(egui::Sense::click()));
    if let Some(pos) = response.hover_pos() {
        let origin = match galley.job.halign {
            egui::Align::Min => response.rect.left_top(),
            egui::Align::Center => response.rect.center_top(),
            egui::Align::Max => response.rect.right_top(),
        };
        let cursor = galley.cursor_from_pos(pos - origin);
        if let Some((_, url)) = links
            .iter()
            .find(|(range, _)| range.contains(&cursor.index.0))
        {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() && super::browser_link(url) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(*url));
            }
        }
    }
}
