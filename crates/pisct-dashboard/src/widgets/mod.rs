//! Read-only ledger presentation widgets. Navigation is returned to the application.

mod exact;
mod table;

use crate::model::{Location, Snapshot};

fn field_title(key: &str) -> String {
    key.split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            let mut title = characters
                .next()
                .unwrap()
                .to_uppercase()
                .collect::<String>();
            title.push_str(characters.as_str());
            title
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug)]
pub(crate) enum WidgetAction {
    Navigate(Location),
    Back,
}

#[derive(Default)]
pub(crate) struct WidgetState {
    tables: table::TableState,
    exact: exact::ExactState,
}

impl WidgetState {
    pub(crate) fn accept(&mut self, snapshot: &Snapshot) {
        self.tables.accept(snapshot.table.as_ref());
        self.exact.accept(snapshot);
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        search: &mut String,
        can_go_back: bool,
    ) -> Vec<WidgetAction> {
        let mut actions = Vec::new();
        self.tables.begin_frame(snapshot.table.as_ref());
        if let Some(table) = &snapshot.table {
            actions.extend(self.tables.show(ui, table, search, can_go_back));
            return actions;
        }
        egui::ScrollArea::vertical()
            .id_salt("dashboard-ledger")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.heading(&snapshot.title);
                if !snapshot.subtitle.is_empty() {
                    ui.label(egui::RichText::new(&snapshot.subtitle).monospace().weak());
                }
                ui.add_space(12.0);
                for (label, detail) in &snapshot.activity {
                    ui.strong(label);
                    ui.label(detail);
                }
                if let Some(fields) = &snapshot.exact_fields {
                    self.exact.show(ui, &snapshot.title, fields);
                }
                if !snapshot.links.is_empty() {
                    ui.separator();
                    for link in &snapshot.links {
                        if ui.link(&link.label).clicked() {
                            actions.push(WidgetAction::Navigate(link.location.clone()));
                        }
                    }
                }
            });
        actions
    }
}
