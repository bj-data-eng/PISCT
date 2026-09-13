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
    tree: egui_ltreeview::TreeViewState<String>,
    widgets: WidgetState,
    address: String,
    search: String,
    focused: bool,
    notice: String,
    address_open: bool,
    history: Vec<Location>,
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
            tree: egui_ltreeview::TreeViewState::default(),
            widgets: WidgetState::default(),
            address: String::new(),
            search: String::new(),
            focused: true,
            notice: "Reading workspace registry".into(),
            address_open: false,
            history: Vec::new(),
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
                        if let Some(snapshot) = &self.view.current {
                            self.widgets.accept(snapshot);
                            if let Some(table) = &snapshot.table
                                && let Location::Ledger { filters, .. } = &mut self.location
                            {
                                filters.clone_from(&table.filters);
                            }
                        }
                        if let Some(snapshot) = &self.view.current {
                            if let Some(roots) = &snapshot.root_navigation {
                                reconcile_roots(&mut self.navigation, roots);
                            }
                            if !snapshot.navigation.is_empty()
                                || snapshot.navigation_parent.is_some()
                            {
                                merge_navigation(
                                    &mut self.navigation,
                                    snapshot.navigation_parent.as_deref(),
                                    &snapshot.navigation,
                                );
                            }
                        }
                        self.notice = "Current snapshot · read-only".into();
                    }
                }
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        crate::theme::apply(ui.ctx());
        let context = ui.ctx().clone();
        let focused = context.input(|input| input.focused);
        if self.focused != focused {
            self.focused = focused;
            self.signal();
        }
        self.receive();
        let mut next = None;
        let mut back = false;
        egui::Panel::top("dashboard-toolbar")
            .frame(
                egui::Frame::new()
                    .fill(if ui.visuals().dark_mode {
                        ui.visuals().panel_fill
                    } else {
                        ui.visuals().window_fill
                    })
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("PISCT").size(20.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button("Theme", |ui| {
                            egui::widgets::global_theme_preference_buttons(ui);
                        });
                        if ui.button("Refresh").clicked() {
                            next = Some(assembly::fresh_location(&self.location));
                            self.history.clear();
                        }
                        if ui.button("Open address").clicked() {
                            self.address_open = !self.address_open;
                        }
                    });
                });
                if self.address_open {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.address)
                                .hint_text("workspace/L01 or workspace/L01/R01/V01")
                                .desired_width((ui.available_width() - 80.0).max(100.0)),
                        );
                        if ui.button("Open").clicked()
                            || edit.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                        {
                            match assembly::address(&self.address, self.location.workspace()) {
                                Ok(location) => {
                                    next = Some(location);
                                    self.address_open = false;
                                }
                                Err(error) => self.notice = error.to_string(),
                            }
                        }
                    });
                }
            });
        egui::Panel::bottom("dashboard-status")
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().window_fill)
                    .inner_margin(egui::Margin::symmetric(20, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.view.stale {
                        ui.label("Stale snapshot");
                    }
                    ui.weak(&self.notice);
                    if !self.focused {
                        ui.weak("· Automatic refresh paused");
                    }
                });
            });
        egui::Panel::left("dashboard-navigation")
            .resizable(true)
            .default_size(240.0)
            .min_size(180.0)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().window_fill)
                    .inner_margin(16),
            )
            .show(ui, |ui| {
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("WORKSPACES").small().weak())
                            .frame(false),
                    )
                    .clicked()
                {
                    next = Some(Location::Workspaces);
                }
                ui.add_space(12.0);
                let selected = match &self.location {
                    Location::Workspaces => Vec::new(),
                    Location::Workspace(name) => vec![name.clone()],
                    Location::Ledger {
                        workspace, address, ..
                    } => vec![format!(
                        "{workspace}/{}",
                        address.split('/').next().unwrap_or(address)
                    )],
                };
                self.tree.set_selected(selected);
                let (selected, unfocused) = crate::theme::navigation_colors(ui.visuals());
                ui.visuals_mut().selection.bg_fill = selected;
                ui.visuals_mut().widgets.inactive.weak_bg_fill = unfocused;
                ui.spacing_mut().interact_size.y = 24.0;
                ui.spacing_mut().item_spacing.y = 4.0;
                let mut node_hovered = false;
                // Contain the tree's remembered content width so the pane can shrink.
                let (response, actions) = egui::ScrollArea::both()
                    .id_salt("workspace-tree-viewport")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.visuals_mut().widgets.noninteractive.bg_stroke.color =
                            ui.visuals().weak_text_color();
                        egui_ltreeview::TreeView::<String>::new(egui::Id::new("workspace-tree"))
                            .row_layout(egui_ltreeview::RowLayout::Compact)
                            .indent_hint_style(egui_ltreeview::IndentHintStyle::Hook)
                            .allow_drag_and_drop(false)
                            .allow_multi_selection(false)
                            .show_state(ui, &mut self.tree, |builder| {
                                build_tree(builder, &self.navigation, &mut node_hovered)
                            })
                    })
                    .inner;
                if node_hovered {
                    response.on_hover_and_drag_cursor(egui::CursorIcon::PointingHand);
                }
                for action in actions {
                    if let egui_ltreeview::Action::SetSelected(ids) = action
                        && let Some(id) = ids.first()
                        && let Some(node) = find_node(&self.navigation, id)
                    {
                        if let Some(location) = &node.location {
                            next = Some(location.clone());
                        } else {
                            let open = self.tree.is_open(id).unwrap_or(true);
                            self.tree.set_openness(id.clone(), !open);
                        }
                    }
                }
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(20),
            )
            .show(ui, |ui| {
                if let Some(snapshot) = &self.view.current {
                    for action in
                        self.widgets
                            .show(ui, snapshot, &mut self.search, !self.history.is_empty())
                    {
                        match action {
                            WidgetAction::Navigate(location) => next = Some(location),
                            WidgetAction::Back => back = true,
                        }
                    }
                } else {
                    ui.spinner();
                }
            });
        if back {
            if let Some(previous) = self.history.pop() {
                self.navigate(previous);
            }
            return;
        }
        if let Some(location) = next {
            if is_next_page(&self.location, &location) {
                self.history.push(self.location.clone());
                if self.history.len() > 64 {
                    self.history.remove(0);
                }
            } else {
                self.history.clear();
            }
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

fn is_next_page(current: &Location, next: &Location) -> bool {
    use pisct_ledger::NavigationQuery;
    let (
        Location::Ledger {
            workspace,
            request,
            filters,
            ..
        },
        Location::Ledger {
            workspace: next_workspace,
            request: next_request,
            filters: next_filters,
            ..
        },
    ) = (current, next)
    else {
        return false;
    };
    let NavigationQuery::Table(next_page) = next_request.as_ref() else {
        return false;
    };
    workspace == next_workspace
        && filters == next_filters
        && next_page.continuation().is_some()
        && match request.as_ref() {
            NavigationQuery::Status(path) => path == next_page.ledger(),
            NavigationQuery::Table(page) => page.ledger() == next_page.ledger(),
            _ => false,
        }
}

fn build_tree(
    builder: &mut egui_ltreeview::TreeViewBuilder<'_, String>,
    nodes: &[NavigationNode],
    hovered: &mut bool,
) {
    for node in nodes {
        if node.location.is_none() || matches!(node.location, Some(Location::Workspace(_))) {
            builder.node(
                egui_ltreeview::NodeBuilder::dir(node.id.clone())
                    .label_ui(|ui| {
                        *hovered |= navigation_row_hovered(ui);
                        ui.add(egui::Label::new(&node.title).selectable(false));
                    })
                    .default_open(true),
            );
            build_tree(builder, &node.children, hovered);
            builder.close_dir();
        } else {
            builder.node(
                egui_ltreeview::NodeBuilder::leaf(node.id.clone()).label_ui(|ui| {
                    *hovered |= navigation_row_hovered(ui);
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(4, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if let Some((code, title)) = node.title.split_once(" · ") {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(code).weak())
                                            .selectable(false),
                                    );
                                    ui.add(egui::Label::new(title).truncate().selectable(false));
                                } else {
                                    ui.add(
                                        egui::Label::new(&node.title).truncate().selectable(false),
                                    );
                                }
                            });
                        });
                }),
            );
        }
    }
}

fn navigation_row_hovered(ui: &egui::Ui) -> bool {
    // The tree scopes each label inside its full row UI, including the indent and padding.
    ui.stack()
        .parent
        .as_ref()
        .is_some_and(|row| ui.rect_contains_pointer(row.max_rect))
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

fn reconcile_roots(nodes: &mut Vec<NavigationNode>, fresh: &[NavigationNode]) {
    fn retain_loaded(node: &NavigationNode, previous: &[NavigationNode]) -> NavigationNode {
        let mut result = node.clone();
        if !node.children_loaded {
            if let Some(old) = find_node(previous, &node.id) {
                result.children.clone_from(&old.children);
                result.children_loaded = old.children_loaded;
            }
        } else {
            result.children = node
                .children
                .iter()
                .map(|child| retain_loaded(child, previous))
                .collect();
        }
        result
    }
    *nodes = fresh
        .iter()
        .map(|node| retain_loaded(node, nodes))
        .collect();
}

fn merge_navigation(
    nodes: &mut Vec<NavigationNode>,
    parent: Option<&str>,
    fresh: &[NavigationNode],
) {
    if let Some(parent) = parent {
        for node in nodes {
            if node.id == parent {
                node.children_loaded = true;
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
mod tests;
