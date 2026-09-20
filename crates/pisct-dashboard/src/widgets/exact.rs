//! Immutable Markdown presentation. Renderer state belongs only to the current revision.
use std::collections::BTreeMap;

use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use crate::model::{ExactField, ExactValue, Snapshot};

#[derive(Default)]
pub(super) struct ExactState {
    revision: Option<String>,
    fields: BTreeMap<String, FieldState>,
}

#[derive(Default)]
struct FieldState {
    source: bool,
    cache: CommonMarkCache,
    table_columns: Option<usize>,
}

impl ExactState {
    pub(super) fn accept(&mut self, snapshot: &Snapshot) {
        let revision = snapshot
            .exact_fields
            .as_ref()
            .map(|_| snapshot.title.clone());
        if self.revision != revision {
            self.fields.clear();
            self.revision = revision;
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, revision: &str, fields: &[ExactField]) {
        for field in fields {
            ui.push_id((revision, &field.key), |ui| {
                ui.add_space(12.0);
                let width = ui.available_width();
                let border = ui.visuals().window_stroke;
                let header_fill = ui.visuals().faint_bg_color;
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .stroke(border)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_width((width - 2.0 * border.width).max(0.0));
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let header = egui::Frame::new()
                            .fill(header_fill)
                            .corner_radius(egui::CornerRadius {
                                nw: 8,
                                ne: 8,
                                sw: 0,
                                se: 0,
                            })
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().interact_size.y = 26.0;
                                    ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(super::field_title(&field.key))
                                                .strong(),
                                        )
                                        .truncate(),
                                    );
                                    if let ExactValue::Text(value) = &field.value {
                                        let state =
                                            self.fields.entry(field.key.clone()).or_default();
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.style_mut().interaction.selectable_labels =
                                                    false;
                                                if ui
                                                    .button("Copy source")
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    ui.ctx().copy_text(value.clone());
                                                }
                                                egui::Frame::new()
                                                    .stroke(ui.visuals().widgets.inactive.bg_stroke)
                                                    .corner_radius(5)
                                                    .show(ui, |ui| {
                                                        ui.spacing_mut().item_spacing.x = 0.0;
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.selectable_value(
                                                                    &mut state.source,
                                                                    true,
                                                                    "Source",
                                                                )
                                                                .on_hover_cursor(
                                                                    egui::CursorIcon::PointingHand,
                                                                );
                                                                ui.selectable_value(
                                                                    &mut state.source,
                                                                    false,
                                                                    "Rendered",
                                                                )
                                                                .on_hover_cursor(
                                                                    egui::CursorIcon::PointingHand,
                                                                );
                                                            },
                                                        );
                                                    });
                                            },
                                        );
                                    }
                                });
                            })
                            .response
                            .rect;
                        ui.painter()
                            .line_segment([header.left_bottom(), header.right_bottom()], border);
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 8.0;
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                match &field.value {
                                    ExactValue::Scalar(value) => {
                                        ui.add(egui::Label::new(value).wrap());
                                    }
                                    ExactValue::Text(value) => {
                                        let state =
                                            self.fields.entry(field.key.clone()).or_default();
                                        if state.source {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(value).monospace(),
                                                )
                                                .wrap(),
                                            );
                                        } else {
                                            let previous =
                                                ui.ctx().output(|output| output.commands.len());
                                            let columns =
                                                *state.table_columns.get_or_insert_with(|| {
                                                    pulldown_cmark::Parser::new_ext(
                                                        value,
                                                        pulldown_cmark::Options::ENABLE_TABLES,
                                                    )
                                                    .filter_map(|event| match event {
                                                        pulldown_cmark::Event::Start(
                                                            pulldown_cmark::Tag::Table(columns),
                                                        ) => Some(columns.len()),
                                                        _ => None,
                                                    })
                                                    .max()
                                                    .unwrap_or(0)
                                                });
                                            let width = ui.available_width();
                                            // Discard remembered grid widths when the viewport changes.
                                            ui.push_id(width.to_bits(), |ui| {
                                                if columns > 0 {
                                                    // The renderer's Grid takes its column width from
                                                    // interact_size; reserve its group frame. The renderer
                                                    // sets horizontal item spacing to zero.
                                                    let margin = egui::Frame::group(ui.style())
                                                        .total_margin()
                                                        .sum()
                                                        .x;
                                                    ui.spacing_mut().interact_size.x =
                                                        ((width - margin) / columns as f32)
                                                            .max(1.0);
                                                }
                                                CommonMarkViewer::new()
                                                    .explicit_image_uri_scheme(true)
                                                    .show(ui, &mut state.cache, value);
                                            });
                                            // eframe consumes commands only after the frame. Limit filtering to
                                            // this renderer's output, preserving unrelated clipboard/navigation.
                                            ui.ctx().output_mut(|output| {
                                                let mut index = 0;
                                                output.commands.retain(|command| {
                                                    let keep = index < previous
                                                        || match command {
                                                            egui::OutputCommand::OpenUrl(url) => {
                                                                browser_link(&url.url)
                                                            }
                                                            _ => true,
                                                        };
                                                    index += 1;
                                                    keep
                                                });
                                            });
                                        }
                                    }
                                }
                            });
                    });
            });
        }
    }
}

fn browser_link(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

#[cfg(test)]
mod tests;
