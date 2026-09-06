//! Read-only presentation widgets. Navigation is returned to the application.

mod document;
mod graph;
mod table;

#[cfg(test)]
mod visual_tests;

use crate::model::{Location, Snapshot};

#[derive(Clone, Debug)]
pub(crate) enum WidgetAction {
    Navigate(Location),
    InternalLink(String),
}

#[derive(Default)]
pub(crate) struct WidgetState {
    documents: document::DocumentState,
    graphs: graph::GraphState,
    tables: table::TableState,
}

impl WidgetState {
    pub(crate) fn visible_clause(&self) -> Option<&str> {
        self.documents.visible_clause()
    }

    pub(crate) fn focus_clause(&mut self, address: String) {
        self.documents.focus_clause(address);
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        workspace: &str,
        location_key: &str,
        search: &str,
    ) -> Vec<WidgetAction> {
        let mut actions = Vec::new();
        self.documents.begin_frame(&snapshot.documents);
        self.graphs
            .begin_frame(&snapshot.diagrams, workspace, location_key);
        self.tables.begin_frame(snapshot.table.as_ref());
        egui::ScrollArea::vertical()
            .id_salt(("dashboard-document", workspace, location_key))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                for (position, document) in snapshot.documents.iter().enumerate() {
                    actions.extend(self.documents.show(ui, position, document, search));
                    ui.add_space(16.0);
                }
                for diagram in &snapshot.diagrams {
                    actions.extend(self.graphs.show(ui, diagram, workspace, location_key));
                    ui.add_space(16.0);
                }
                if let Some(table) = &snapshot.table {
                    actions.extend(self.tables.show(ui, table, search));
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
