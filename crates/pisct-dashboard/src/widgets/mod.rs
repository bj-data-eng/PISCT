//! Read-only ledger presentation widgets. Navigation is returned to the application.

mod table;

use crate::model::{Location, Snapshot};

#[derive(Clone, Debug)]
pub(crate) enum WidgetAction {
    Navigate(Location),
}

#[derive(Default)]
pub(crate) struct WidgetState {
    tables: table::TableState,
}

impl WidgetState {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        search: &str,
    ) -> Vec<WidgetAction> {
        let mut actions = Vec::new();
        self.tables.begin_frame(snapshot.table.as_ref());
        egui::ScrollArea::vertical()
            .id_salt("dashboard-ledger")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                if let Some(table) = &snapshot.table {
                    actions.extend(self.tables.show(ui, table, search));
                }
                for (label, detail) in &snapshot.activity {
                    ui.strong(label);
                    ui.label(detail);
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
