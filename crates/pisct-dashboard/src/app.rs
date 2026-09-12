//! Main-thread ledger UI state. Background replies never directly mutate egui state.

use crate::{
    assembly,
    connection::{Backend, Event, Interest},
    model::{Location, NavigationNode, Snapshot},
    refresh::Refresh,
    widgets::{WidgetAction, WidgetState},
};

pub(crate) struct Dashboard {
    backend: Backend,
    view: Refresh<Snapshot>,
    location: Location,
    navigation: Vec<NavigationNode>,
    widgets: WidgetState,
    address: String,
    search: String,
    focused: bool,
    notice: String,
}

impl Dashboard {
    pub(crate) fn new(backend: Backend) -> Self {
        Self {
            backend,
            view: Refresh {
                navigation: 1,
                ..Refresh::default()
            },
            location: Location::Workspaces,
            navigation: Vec::new(),
            widgets: WidgetState::default(),
            address: String::new(),
            search: String::new(),
            focused: true,
            notice: "Reading workspace registry".into(),
        }
    }

    fn signal(&self) {
        self.backend.interests.send_replace(Interest {
            navigation: self.view.navigation,
            location: self.location.clone(),
            focused: self.focused,
        });
    }

    fn navigate(&mut self, location: Location) {
        let Some(next) = self.view.navigation.checked_add(1) else {
            self.notice = "Navigation counter exhausted; reopen dashboard".into();
            return;
        };
        self.view.navigation = next;
        self.view.pending = None;
        self.view.stale = true;
        self.location = location;
        self.address = match &self.location {
            Location::Ledger {
                workspace, address, ..
            } => format!("{workspace}/{address}"),
            _ => self.location.key(),
        };
        self.notice = "Loading selected ledger view…".into();
        self.signal();
    }

    fn receive(&mut self) {
        while let Ok(event) = self.backend.events.try_recv() {
            match event {
                Event::Ready(generation) => {
                    self.view.connection = generation;
                    self.view.pending = None;
                    self.view.stale = true;
                    self.notice = "Reading workspace snapshot…".into();
                    self.navigate(assembly::fresh_location(&self.location));
                }
                Event::Failed { id, message }
                    if id.navigation == self.view.navigation
                        && id.connection == self.view.connection =>
                {
                    self.notice = message;
                    self.view.pending = None;
                    self.view.stale = true;
                }
                Event::Failed { .. } => {}
                Event::Loaded { id, snapshot } => {
                    if self.view.accept(id, *snapshot, false) {
                        if let Some(snapshot) = &self.view.current
                            && (!snapshot.navigation.is_empty()
                                || snapshot.navigation_parent.is_some())
                        {
                            merge_navigation(
                                &mut self.navigation,
                                snapshot.navigation_parent.as_deref(),
                                &snapshot.navigation,
                            );
                        }
                        self.notice = "Current ledger snapshot · read-only".into();
                    }
                }
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let context = ui.ctx().clone();
        let focused = context.input(|input| input.focused);
        if self.focused != focused {
            self.focused = focused;
            self.signal();
        }
        self.receive();
        let mut next = None;
        egui::Panel::top("dashboard-toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("PISCT");
                ui.label("Read-only ledger dashboard");
                if ui.button("Workspaces").clicked() {
                    next = Some(Location::Workspaces);
                }
                if ui.button("Refresh").clicked() {
                    next = Some(assembly::fresh_location(&self.location));
                }
                ui.separator();
                egui::widgets::global_theme_preference_buttons(ui);
            });
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.address)
                        .hint_text("workspace/L01 or workspace/L01/D01/V01")
                        .desired_width(ui.available_width() - 60.0),
                );
                if ui.button("Open").clicked()
                    || edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
                {
                    match assembly::address(&self.address, self.location.workspace()) {
                        Ok(location) => next = Some(location),
                        Err(error) => self.notice = error.to_string(),
                    }
                }
            });
        });
        egui::Panel::bottom("dashboard-status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.view.stale {
                    ui.colored_label(egui::Color32::YELLOW, "STALE · last successful view");
                }
                ui.label(&self.notice);
                if !self.focused {
                    ui.label("Periodic refresh paused");
                }
                if let Some(snapshot) = &self.view.current {
                    ui.label(format!("{} source bytes", snapshot.source_bytes));
                }
            });
        });
        egui::Panel::left("dashboard-navigation")
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| {
                ui.heading("Ledger workspaces");
                let (_, actions) =
                    egui_ltreeview::TreeView::<String>::new(egui::Id::new("workspace-tree"))
                        .allow_drag_and_drop(false)
                        .allow_multi_selection(false)
                        .show(ui, |builder| build_tree(builder, &self.navigation));
                for action in actions {
                    if let egui_ltreeview::Action::SetSelected(ids) = action
                        && let Some(id) = ids.first()
                        && let Some(node) = find_node(&self.navigation, id)
                    {
                        next = Some(node.location.clone());
                    }
                }
            });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Search table");
                ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(240.0));
            });
            if let Some(snapshot) = &self.view.current {
                for action in self.widgets.show(ui, snapshot, &self.search) {
                    let WidgetAction::Navigate(location) = action;
                    next = Some(location);
                }
            } else {
                ui.spinner();
            }
        });
        if let Some(location) = next {
            self.navigate(location);
        }
    }
}

impl eframe::App for Dashboard {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self) {
        self.backend.shutdown.cancel();
    }
}

fn build_tree(builder: &mut egui_ltreeview::TreeViewBuilder<'_, String>, nodes: &[NavigationNode]) {
    for node in nodes {
        if matches!(node.location, Location::Workspace(_)) {
            builder.dir(node.id.clone(), &node.title);
            build_tree(builder, &node.children);
            builder.close_dir();
        } else {
            builder.leaf(node.id.clone(), &node.title);
        }
    }
}

fn find_node<'a>(nodes: &'a [NavigationNode], id: &str) -> Option<&'a NavigationNode> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find_node(&node.children, id) {
            return Some(found);
        }
    }
    None
}

fn merge_navigation(
    nodes: &mut Vec<NavigationNode>,
    parent: Option<&str>,
    fresh: &[NavigationNode],
) {
    if let Some(parent) = parent {
        for node in nodes {
            if node.id == parent {
                merge_navigation(&mut node.children, None, fresh);
                return;
            }
            merge_navigation(&mut node.children, Some(parent), fresh);
        }
        return;
    }
    let old = std::mem::take(nodes);
    *nodes = fresh
        .iter()
        .map(|node| {
            let mut node = node.clone();
            if let Some(previous) = old.iter().find(|old| old.id == node.id) {
                if node.children_loaded {
                    let mut children = previous.children.clone();
                    merge_navigation(&mut children, None, &node.children);
                    node.children = children;
                } else {
                    node.children = previous.children.clone();
                }
            }
            node
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn open_address_control_reveals_navigation_on_demand() {
        let (interests, _received) = tokio::sync::watch::channel(Interest {
            navigation: 1,
            location: Location::Workspaces,
            focused: true,
        });
        let (_events, received_events) = tokio::sync::mpsc::channel(4);
        let dashboard = Dashboard::new(Backend {
            interests,
            events: received_events,
            shutdown: tokio_util::sync::CancellationToken::new(),
        });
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
}
