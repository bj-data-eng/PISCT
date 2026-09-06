//! Main-thread UI state. Background replies never directly mutate egui state.

use crate::{
    connection::{Backend, Event, Interest},
    model::{Location, NavigationNode, Snapshot, Source},
    refresh::Refresh,
    widgets::{WidgetAction, WidgetState},
};

pub(crate) struct Dashboard {
    backend: Backend,
    view: Refresh<Snapshot>,
    location: Location,
    displayed_location: Location,
    pending_location: Option<Location>,
    navigation: Vec<NavigationNode>,
    widgets: WidgetState,
    address: String,
    repository: String,
    search: String,
    focused: bool,
    notice: String,
    activity: bool,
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
            displayed_location: Location::Workspaces,
            pending_location: None,
            navigation: Vec::new(),
            widgets: WidgetState::default(),
            address: String::new(),
            repository: String::new(),
            search: String::new(),
            focused: true,
            notice: "Waiting for PISCT host".into(),
            activity: false,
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
        self.pending_location = None;
        self.view.stale = true;
        self.location = location;
        self.address = match &self.location {
            Location::Planning {
                workspace, path, ..
            } => format!("{workspace}/{path}"),
            Location::Read {
                workspace, address, ..
            } => {
                if address.starts_with(&format!("{workspace}/")) {
                    address.clone()
                } else {
                    format!("{workspace}/{address}")
                }
            }
            _ => self.location.key(),
        };
        self.notice = "Loading selected view…".into();
        self.signal();
    }

    fn receive(&mut self, selection: bool) {
        let visible = self.widgets.visible_clause().map(str::to_owned);
        let previous = self
            .view
            .current
            .as_ref()
            .map(|snapshot| snapshot.documents.clone())
            .unwrap_or_default();
        while let Ok(event) = self.backend.events.try_recv() {
            match event {
                Event::Connected(generation) => {
                    self.view.connection = generation;
                    self.view.pending = None;
                    self.pending_location = None;
                    self.view.stale = true;
                    self.notice = "Connected; refreshing…".into();
                    self.navigate(crate::assembly::fresh_location(&self.location));
                }
                Event::Waiting(message) => {
                    self.notice = message;
                    self.view.pending = None;
                    self.pending_location = None;
                    self.view.stale = true;
                }
                Event::Failed { id, message }
                    if id.navigation == self.view.navigation
                        && id.connection == self.view.connection =>
                {
                    self.notice = message;
                    self.view.pending = None;
                    self.pending_location = None;
                    self.view.stale = true;
                }
                Event::Failed { .. } => {}
                Event::Loaded { id, snapshot } => {
                    if self.view.accept(id, *snapshot, selection) {
                        if selection {
                            self.pending_location = Some(self.location.clone());
                        } else {
                            self.displayed_location = self.location.clone();
                            self.pending_location = None;
                        }
                        self.notice = if selection {
                            "Update ready; retained while text is selected"
                        } else {
                            "Connected · read-only"
                        }
                        .into();
                    }
                }
            }
        }
        let was_pending = self.view.pending.is_some();
        self.view.settle(selection);
        if was_pending
            && self.view.pending.is_none()
            && let Some(location) = self.pending_location.take()
        {
            self.displayed_location = location;
        }
        if let Some(snapshot) = &self.view.current
            && let Some(visible) = visible
            && (snapshot.documents.len() != previous.len()
                || snapshot
                    .documents
                    .iter()
                    .zip(&previous)
                    .any(|(new, old)| !std::sync::Arc::ptr_eq(new, old)))
            && snapshot
                .documents
                .iter()
                .any(|document| owns_clause(&document.address, &visible))
        {
            self.widgets.focus_clause(visible);
        }
        if was_pending && self.view.pending.is_none() {
            self.notice = "Connected · read-only".into();
        }
        if let Some(snapshot) = &self.view.current
            && (!snapshot.navigation.is_empty() || snapshot.navigation_parent.is_some())
        {
            merge_navigation(
                &mut self.navigation,
                snapshot.navigation_parent.as_deref(),
                &snapshot.navigation,
            );
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let context = ui.ctx().clone();
        let focused = context.input(|input| input.focused);
        if self.focused != focused {
            self.focused = focused;
            self.signal();
        }
        let selection = context
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection();
        self.receive(selection);
        let mut next = None;
        egui::Panel::top("dashboard-toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("PISCT");
                ui.label("Read-only dashboard");
                if ui.button("Workspaces").clicked() {
                    next = Some(Location::Workspaces);
                }
                if ui.button("Refresh").clicked() {
                    next = Some(crate::assembly::fresh_location(&self.location));
                }
                ui.separator();
                egui::widgets::global_theme_preference_buttons(ui);
            });
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.address)
                        .hint_text("workspace/P01/I01 or workspace/…/V01@1.2 or …/W01")
                        .desired_width(ui.available_width() - 60.0),
                );
                if ui.button("Open").clicked()
                    || edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
                {
                    match crate::assembly::address(&self.address, self.location.workspace()) {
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
                ui.heading("Workspace navigation");
                let (_, actions) = egui_ltreeview::TreeView::new(egui::Id::new("workspace-tree"))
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
        egui::Panel::bottom("dashboard-repository").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Repository (logical name)");
                ui.add(egui::TextEdit::singleline(&mut self.repository).desired_width(200.0));
                if ui.button("Inspect repository").clicked() {
                    let workspace = if self.view.current.is_some() {
                        self.displayed_location.workspace()
                    } else {
                        self.location.workspace()
                    };
                    next = Some(Location::Repository {
                        workspace: workspace.into(),
                        name: self.repository.clone(),
                    });
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Location::Planning { workspace, path, source } = &self.location {
                    for (label, candidate) in [("Accepted", Source::Accepted), ("Draft", Source::Draft), ("Current candidate", Source::Candidate)] {
                        if ui.selectable_label(*source == candidate, label).clicked() { next = Some(Location::Planning { workspace: workspace.clone(), path: path.clone(), source: candidate }); }
                    }
                }
                ui.checkbox(&mut self.activity, "Activity / details");
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search this document").desired_width(220.0));
            });
            if let Some(snapshot) = &self.view.current {
                ui.heading(&snapshot.title);
                ui.weak(&snapshot.subtitle);
                if self.activity || snapshot.documents.is_empty() && snapshot.table.is_none() && !snapshot.activity.is_empty() {
                    egui::ScrollArea::vertical().id_salt(("activity", self.displayed_location.key())).show(ui, |ui| {
                        ui.heading("Inspection details");
                        ui.label("Lifecycle status is current authority, not hypothetical draft readiness. Frozen evidence retains its exact recorded identity. This dashboard performs no actions.");
                        for (label, detail) in &snapshot.activity { ui.strong(label); ui.label(detail); ui.separator(); }
                        for link in &snapshot.links { if ui.link(&link.label).clicked() { next = Some(link.location.clone()); } }
                    });
                } else {
                    for action in self.widgets.show(ui, snapshot, self.displayed_location.workspace(), &self.displayed_location.key(), &self.search) {
                        match action {
                            WidgetAction::Navigate(location) => next = Some(location),
                            WidgetAction::InternalLink(link) => {
                                if snapshot.documents.iter().any(|document| owns_clause(&document.address, &link)) {
                                    self.widgets.focus_clause(link);
                                } else {
                                    match crate::assembly::address(&link, self.displayed_location.workspace()) {
                                        Ok(location) => next = Some(location),
                                        Err(error) => self.notice = error.to_string(),
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                ui.heading("Connect to your planning");
                ui.label(&self.notice);
                ui.label("Start the standalone host separately using the same state path. This app will never start it for you.");
            }
        });
        if context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::R)) {
            next = Some(crate::assembly::fresh_location(&self.location));
        }
        if let Some(next) = next {
            // Links can select their own label on pointer release. A deliberate
            // navigation ends the old view's selection; only background refresh
            // may wait for the reader to finish selecting text.
            context
                .plugin::<egui::text_selection::LabelSelectionState>()
                .lock()
                .clear_selection();
            self.navigate(next);
        }
    }
}

fn owns_clause(document: &str, clause: &str) -> bool {
    clause
        .strip_prefix(document)
        .is_some_and(|suffix| suffix.starts_with('@') || suffix.starts_with('#'))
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
        if matches!(node.location, Location::Workspace(_))
            || matches!(&node.location, Location::Planning { path, .. } if !path.contains('/'))
        {
            builder.dir(node.id.clone(), &node.title);
            build_tree(builder, &node.children);
            builder.close_dir();
        } else {
            builder.leaf(node.id.clone(), &node.title);
        }
    }
}

fn find_node<'a>(nodes: &'a [NavigationNode], id: &str) -> Option<&'a NavigationNode> {
    nodes.iter().find_map(|node| {
        if node.id == id {
            Some(node)
        } else {
            find_node(&node.children, id)
        }
    })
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
    } else {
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
}

#[cfg(test)]
mod tests;
