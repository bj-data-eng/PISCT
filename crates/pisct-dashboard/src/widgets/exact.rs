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
                ui.add_space(16.0);
                match &field.value {
                    ExactValue::Scalar(value) => {
                        ui.strong(&field.key);
                        ui.label(value);
                    }
                    ExactValue::Text(value) => {
                        let state = self.fields.entry(field.key.clone()).or_default();
                        ui.horizontal(|ui| {
                            ui.strong(&field.key);
                            ui.selectable_value(&mut state.source, false, "Rendered")
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.selectable_value(&mut state.source, true, "Source")
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if ui
                                .button("Copy source")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                ui.ctx().copy_text(value.clone());
                            }
                        });
                        if state.source {
                            ui.add(egui::Label::new(egui::RichText::new(value).monospace()).wrap());
                        } else {
                            let previous = ui.ctx().output(|output| output.commands.len());
                            CommonMarkViewer::new()
                                .explicit_image_uri_scheme(true)
                                .show(ui, &mut state.cache, value);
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
