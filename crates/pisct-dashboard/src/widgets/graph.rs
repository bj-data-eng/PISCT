use std::collections::{BTreeMap, BTreeSet};

use egui_graphs::{
    Graph, GraphChange, GraphView, Layout, LayoutStateRandom, SettingsInteraction,
    SettingsNavigation, SettingsStyle,
};

use super::WidgetAction;
use crate::{layout::ranks, model::Diagram};

#[derive(Default)]
pub(super) struct GraphState {
    graphs: BTreeMap<String, CachedGraph>,
}

struct CachedGraph {
    source: Diagram,
    graph: Result<Graph<String, ()>, &'static str>,
    fit: bool,
}

fn key(diagram: &Diagram, workspace: &str, location_key: &str) -> String {
    format!(
        "dashboard-graph:{workspace}:{location_key}:{}",
        diagram.sequence
    )
}

fn build(diagram: &Diagram) -> Result<Graph<String, ()>, &'static str> {
    let nodes = diagram
        .nodes
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    let positions = ranks(&nodes, &diagram.edges)?;
    let mut graph = Graph::<String, ()>::default();
    let mut indices = BTreeMap::new();
    for (path, (depth, row)) in positions {
        let label = path.rsplit('/').next().unwrap_or(&path).to_owned();
        let index = graph.add_node_with_label_and_location(
            path.clone(),
            label,
            egui::pos2(depth as f32 * 220.0, row as f32 * 120.0),
        );
        graph
            .node_mut(index)
            .expect("inserted graph node")
            .display_mut()
            .radius = 18.0;
        indices.insert(path, index);
    }
    for (from, to) in diagram.edges.iter().collect::<BTreeSet<_>>() {
        graph.add_edge_with_label(indices[from], indices[to], (), String::new());
    }
    Ok(graph)
}

/// The dependency owner already supplied deterministic coordinates. The view's
/// required layout adapter must never replace them with Random or DFS layout.
#[derive(Default)]
struct FixedLayout(LayoutStateRandom);

impl Layout<LayoutStateRandom> for FixedLayout {
    fn from_state(state: LayoutStateRandom) -> impl Layout<LayoutStateRandom> {
        Self(state)
    }

    fn state(&self) -> LayoutStateRandom {
        self.0.clone()
    }

    fn next<N, E, Ty, Ix, Dn, De>(&mut self, _: &mut Graph<N, E, Ty, Ix, Dn, De>, _: &egui::Ui)
    where
        N: Clone,
        E: Clone,
        Ty: petgraph::EdgeType,
        Ix: petgraph::stable_graph::IndexType,
        Dn: egui_graphs::DisplayNode<N, E, Ty, Ix>,
        De: egui_graphs::DisplayEdge<N, E, Ty, Ix, Dn>,
    {
    }
}

impl GraphState {
    pub(super) fn begin_frame(
        &mut self,
        diagrams: &[Diagram],
        workspace: &str,
        location_key: &str,
    ) {
        self.graphs.retain(|existing, _| {
            diagrams
                .iter()
                .any(|diagram| &key(diagram, workspace, location_key) == existing)
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        diagram: &Diagram,
        workspace: &str,
        location_key: &str,
    ) -> Vec<WidgetAction> {
        let key = key(diagram, workspace, location_key);
        if !self.graphs.get(&key).is_some_and(|cached| {
            cached.source.nodes == diagram.nodes && cached.source.edges == diagram.edges
        }) {
            let previous = self.graphs.get(&key);
            let fit = previous.is_none_or(|cached| cached.fit);
            let selected = previous
                .and_then(|cached| cached.graph.as_ref().ok())
                .map(|graph| {
                    graph
                        .nodes_iter()
                        .filter(|(_, node)| node.selected())
                        .map(|(_, node)| node.payload().clone())
                        .collect::<BTreeSet<_>>()
                })
                .unwrap_or_default();
            let mut graph = build(diagram);
            if let Ok(graph) = &mut graph {
                let indices = graph
                    .nodes_iter()
                    .filter(|(_, node)| selected.contains(node.payload()))
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                for index in &indices {
                    graph
                        .node_mut(*index)
                        .expect("surviving selected node")
                        .set_selected(true);
                }
                graph.set_selected_nodes(indices);
            }
            self.graphs.insert(
                key.clone(),
                CachedGraph {
                    source: diagram.clone(),
                    graph,
                    fit,
                },
            );
        }
        let cached = self.graphs.get_mut(&key).expect("inserted graph cache");
        let mut actions = Vec::new();
        ui.push_id(&key, |ui| {
            ui.heading(format!("Dependencies · {}", diagram.sequence));
            ui.weak("Click to select a cycle; double-click to open. Drag empty space to pan; Ctrl/Cmd + scroll to zoom.");
            match &mut cached.graph {
                Ok(graph) if graph.node_count() > 0 => {
                    ui.horizontal(|ui| {
                        if ui.button("Fit graph").clicked() { cached.fit = true; }
                        for (label, factor) in [("Zoom in", 1.2), ("Zoom out", 1.0 / 1.2)] {
                            if ui.button(label).clicked() {
                                let mut viewport = egui_graphs::MetadataFrame::new(Some(key.clone())).load(ui);
                                viewport.zoom = (viewport.zoom * factor).clamp(0.05, 8.0);
                                viewport.save(ui);
                                cached.fit = false;
                            }
                        }
                    });
                    let result = ui.allocate_ui(egui::vec2(ui.available_width(), 320.0), |ui| {
                        GraphView::<LayoutStateRandom, FixedLayout>::new()
                            .with_id(Some(key.clone()))
                            .with_interactions(&SettingsInteraction::default().with_dragging_enabled(false).with_node_clicking_enabled(true).with_node_selection_enabled(true))
                            // Default bounds include circles but not their labels.
                            // Leave room above the top row, including singletons.
                            .with_navigations(&SettingsNavigation::default().with_fit_to_screen_enabled(cached.fit).with_fit_to_screen_padding(1.0).with_zoom_and_pan_enabled(true))
                            .with_styles(&SettingsStyle::default().with_labels_always(true))
                            .show(ui, graph)
                    }).inner;
                    cached.fit = false;
                    for change in result.changes {
                        if let GraphChange::NodeDoubleClicked { node } = change
                            && let Some(node) = graph.node(node)
                        {
                            actions.push(WidgetAction::InternalLink(node.payload().clone()));
                        }
                    }
                    if let Some(node) = graph.selected_nodes().first().and_then(|index| graph.node(*index)) {
                        let path = node.payload();
                        let title = diagram.nodes.iter().find(|(candidate, _)| candidate == path).map(|(_, title)| title.as_str()).unwrap_or(path);
                        ui.label(format!("Selected: {path} — {title}"));
                        if ui.link("Open selected cycle").clicked() { actions.push(WidgetAction::InternalLink(path.clone())); }
                    }
                }
                Ok(_) => { ui.weak("No cycles in this sequence."); }
                Err(error) => { ui.colored_label(ui.visuals().error_fg_color, format!("Graph unavailable: {error}")); }
            }
            // The canvas is supplemental: keyboard and accessibility users get
            // the same exact cycle addresses through ordinary focusable links.
            ui.strong("Cycles");
            for (path, title) in &diagram.nodes {
                if ui.link(format!("{path} — {title}")).clicked() {
                    actions.push(WidgetAction::InternalLink(path.clone()));
                }
            }
        });
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn diagram() -> Diagram {
        Diagram {
            sequence: "P01/I01/S01".into(),
            nodes: ["C01", "C02", "C03", "C04"]
                .into_iter()
                .map(|path| (path.into(), format!("Cycle {path}")))
                .collect(),
            edges: [
                ("C01", "C04"),
                ("C01", "C02"),
                ("C02", "C03"),
                ("C03", "C04"),
            ]
            .into_iter()
            .map(|(from, to)| (from.into(), to.into()))
            .collect(),
        }
    }

    fn positions(graph: &egui_graphs::Graph<String, ()>) -> BTreeMap<String, egui::Pos2> {
        graph
            .nodes_iter()
            .map(|(_, node)| (node.payload().clone(), node.location()))
            .collect()
    }

    #[test]
    fn displayed_graph_uses_deterministic_dependency_ranks() {
        let diagram = diagram();
        let graph = build(&diagram).expect("display graph");
        let positions = positions(&graph);
        assert_eq!(graph.node_count(), 4);
        assert_eq!(graph.g().edge_count(), 4);
        assert!(positions["C01"].x < positions["C02"].x);
        assert!(positions["C02"].x < positions["C03"].x);
        assert!(positions["C03"].x < positions["C04"].x);
        let mut shuffled = diagram.clone();
        shuffled.nodes.reverse();
        shuffled.edges.reverse();
        assert_eq!(
            positions,
            self::positions(&build(&shuffled).expect("shuffled display graph"))
        );
    }

    #[test]
    fn invalid_diagram_returns_a_visible_layout_error() {
        let mut diagram = diagram();
        diagram.edges.push(("C04".into(), "C01".into()));
        assert!(build(&diagram).is_err());
        diagram.edges = vec![("C01".into(), "missing".into())];
        assert!(build(&diagram).is_err());
    }

    #[test]
    fn dependency_edges_never_display_renderer_private_indices() {
        let graph = build(&diagram()).expect("display graph");
        assert!(graph.edges_iter().all(|(_, edge)| edge.label().is_empty()));
    }

    #[test]
    fn fitted_cycle_labels_stay_inside_the_graph_canvas() {
        use egui_kittest::Harness;
        let mut diagram = diagram();
        diagram.edges = [
            ("C01", "C02"),
            ("C01", "C03"),
            ("C02", "C04"),
            ("C03", "C04"),
        ]
        .into_iter()
        .map(|(from, to)| (from.into(), to.into()))
        .collect();
        let mut state = GraphState::default();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui(|ui| {
                state.show(ui, &diagram, "sample", "sequence");
            });
        harness.run_steps(4);
        let mut labels = 0;
        for clipped in &harness.output().shapes {
            if let egui::epaint::Shape::Text(text) = &clipped.shape
                && diagram
                    .nodes
                    .iter()
                    .any(|(path, _)| text.galley.text() == path)
            {
                labels += 1;
                assert!(
                    clipped
                        .clip_rect
                        .contains_rect(clipped.shape.visual_bounding_rect()),
                    "cycle label {} is clipped by the graph canvas",
                    text.galley.text()
                );
            }
        }
        assert_eq!(
            labels,
            diagram.nodes.len(),
            "all cycle labels were actually painted"
        );
    }

    #[test]
    fn refreshed_graph_preserves_viewport_and_surviving_selection() {
        use egui_kittest::{Harness, kittest::Queryable};
        struct State {
            widget: GraphState,
            diagram: Diagram,
            set_view: bool,
            view: (f32, egui::Vec2),
        }
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut State| {
                let graph_key = key(&state.diagram, "workspace", "sequence");
                if state.set_view {
                    let mut viewport =
                        egui_graphs::MetadataFrame::new(Some(graph_key.clone())).load(ui);
                    viewport.zoom = 0.75;
                    viewport.pan = egui::vec2(73.0, 41.0);
                    viewport.save(ui);
                    state.set_view = false;
                }
                state
                    .widget
                    .show(ui, &state.diagram, "workspace", "sequence");
                let viewport = egui_graphs::MetadataFrame::new(Some(graph_key)).load(ui);
                state.view = (viewport.zoom, viewport.pan);
            },
            State {
                widget: GraphState::default(),
                diagram: diagram(),
                set_view: false,
                view: (0.0, egui::Vec2::ZERO),
            },
        );
        let graph_key = key(&harness.state().diagram, "workspace", "sequence");
        let graph = harness
            .state_mut()
            .widget
            .graphs
            .get_mut(&graph_key)
            .expect("rendered cache")
            .graph
            .as_mut()
            .expect("valid graph");
        let selected = graph
            .nodes_iter()
            .find(|(_, node)| node.payload() == "C02")
            .map(|(index, _)| index)
            .expect("cycle");
        graph.node_mut(selected).expect("cycle").set_selected(true);
        graph.set_selected_nodes(vec![selected]);
        harness.state_mut().set_view = true;
        harness.step();
        let before = harness.state().view;
        harness.state_mut().diagram.nodes[0].1 = "Updated cycle title".into();
        harness.step();
        assert_eq!(harness.state().view, before);
        harness.get_by_label("Selected: C02 — Cycle C02");
    }
}
