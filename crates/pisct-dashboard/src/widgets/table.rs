use std::collections::BTreeMap;

use egui_extras::{Column, TableBuilder};

use super::WidgetAction;
use crate::model::Table;

#[derive(Default)]
pub(super) struct TableState {
    widths: BTreeMap<String, Vec<f32>>,
}

impl TableState {
    pub(super) fn begin_frame(&mut self, table: Option<&Table>) {
        self.widths
            .retain(|address, _| table.is_some_and(|table| &table.address == address));
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        table: &Table,
        search: &str,
    ) -> Vec<WidgetAction> {
        let mut actions = Vec::new();
        ui.push_id((&table.address, "ledger"), |ui| {
            ui.heading(&table.title);
            ui.horizontal(|ui| {
                ui.monospace(&table.address);
                if ui.small_button("Copy table address").clicked() {
                    ui.ctx().copy_text(table.address.clone());
                }
            });
            if !table.progress.is_empty() {
                ui.strong("Owner progress");
                for (owner, progress) in &table.progress {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(owner);
                        ui.label(progress);
                    });
                }
            }
            let query = search.to_lowercase();
            let rows = table
                .rows
                .iter()
                .filter(|row| {
                    query.is_empty()
                        || row.address.to_lowercase().contains(&query)
                        || row
                            .cells
                            .iter()
                            .any(|cell| cell.to_lowercase().contains(&query))
                })
                .collect::<Vec<_>>();
            let widths = self.widths.entry(table.address.clone()).or_default();
            egui::ScrollArea::horizontal()
                .id_salt(("ledger-columns", &table.address))
                .show(ui, |ui| {
                    let mut builder = TableBuilder::new(ui)
                        .id_salt((&table.address, &table.columns))
                        .striped(true)
                        .resizable(true)
                        .max_scroll_height(420.0);
                    for index in 0..table.columns.len() + 2 {
                        let width = widths.get(index).copied().unwrap_or(if index == 0 {
                            210.0
                        } else {
                            160.0
                        });
                        builder =
                            builder.column(Column::initial(width).range(72.0..=640.0).clip(true));
                    }
                    builder
                        .header(28.0, |mut header| {
                            header.col(|ui| {
                                ui.strong("Address");
                            });
                            for column in &table.columns {
                                header.col(|ui| {
                                    ui.strong(column);
                                });
                            }
                            header.col(|ui| {
                                ui.strong("Detail");
                            });
                        })
                        .body(|body| {
                            *widths = body.widths().to_vec();
                            body.rows(26.0, rows.len(), |mut rendered| {
                                let row = rows[rendered.index()];
                                rendered.col(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&row.address).monospace(),
                                        )
                                        .selectable(true)
                                        .show_tooltip_when_elided(false)
                                        .truncate(),
                                    )
                                    .on_hover_text(&row.address);
                                });
                                for index in 0..table.columns.len() {
                                    let cell =
                                        row.cells.get(index).map(String::as_str).unwrap_or("—");
                                    rendered.col(|ui| {
                                        ui.add(
                                            egui::Label::new(cell)
                                                .selectable(true)
                                                .show_tooltip_when_elided(false)
                                                .truncate(),
                                        )
                                        .on_hover_text(cell);
                                    });
                                }
                                rendered.col(|ui| {
                                    if ui.link(&row.read.label).clicked() {
                                        actions.push(WidgetAction::Navigate(
                                            row.read.location.clone(),
                                        ));
                                    }
                                });
                            });
                        });
                });
            if rows.is_empty() {
                ui.weak("No rows in this view.");
            }
            if let Some(next) = &table.next
                && ui.link(&next.label).clicked()
            {
                actions.push(WidgetAction::Navigate(next.location.clone()));
            }
        });
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Link, Location, Row};
    use egui_kittest::{Harness, kittest::Queryable};

    fn detail_fixture() -> Table {
        Table {
            title: "CSS conformance".into(),
            address: "surgeist/L02/V01".into(),
            columns: vec!["Title".into(), "Details".into()],
            rows: vec![Row {
                address: "surgeist/L02/D01/V07".into(),
                cells: vec!["Nested rules".into(), "First line\nSecond line".into()],
                read: Link {
                    label: "Read exact row".into(),
                    location: Location::Workspace("exact-row".into()),
                },
            }],
            ..Table::default()
        }
    }

    #[test]
    fn selecting_a_row_opens_details_without_navigation_and_close_restores_table() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table, Vec<WidgetAction>)| {
                state.0.begin_frame(Some(&state.1));
                state.2.extend(state.0.show(ui, &state.1, ""));
            },
            (TableState::default(), detail_fixture(), Vec::new()),
        );
        harness.get_by_label("Nested rules").click();
        harness.run();
        assert!(
            harness.state().2.is_empty(),
            "row selection must stay in the table"
        );
        assert!(harness.query_by_label("Close details").is_some());
        assert!(harness.query_by_label("Open exact revision").is_some());
        assert!(harness.query_by_label("CSS conformance").is_some());
        harness.get_by_label("Close details").click();
        harness.run();
        assert!(harness.query_by_label("Open exact revision").is_none());
        assert!(harness.query_by_label("Nested rules").is_some());
    }

    #[test]
    fn selected_details_survive_refresh_but_clear_when_the_page_changes() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table)| {
                state.0.begin_frame(Some(&state.1));
                state.0.show(ui, &state.1, "");
            },
            (TableState::default(), detail_fixture()),
        );
        harness.get_by_label("Nested rules").click();
        harness.run();
        assert!(harness.query_by_label("Close details").is_some());
        harness.state_mut().1 = detail_fixture();
        harness.run();
        assert!(harness.query_by_label("Close details").is_some());
        harness.state_mut().1.rows[0].address = "surgeist/L02/D02/V01".into();
        harness.run();
        assert!(harness.query_by_label("Close details").is_none());
    }

    #[test]
    fn hovering_truncated_ledger_text_shows_one_full_text_tooltip() {
        const DETAILS: &str =
            "Details that exceed the column width must appear in exactly one hover popup.";
        const ADDRESS: &str =
            "workspace/issues/a-long-row-address-that-exceeds-the-address-column-width";

        fn matching_text_shapes(shape: &egui::Shape, text: &str, elided: bool) -> usize {
            match shape {
                egui::Shape::Text(shape) => {
                    usize::from(shape.galley.text() == text && shape.galley.elided == elided)
                }
                egui::Shape::Vec(shapes) => shapes
                    .iter()
                    .map(|shape| matching_text_shapes(shape, text, elided))
                    .sum(),
                _ => 0,
            }
        }

        for text in [DETAILS, ADDRESS] {
            let table = Table {
                title: "Issues".into(),
                address: "workspace/issues".into(),
                columns: vec!["Details".into()],
                rows: vec![Row {
                    address: ADDRESS.into(),
                    cells: vec![DETAILS.into()],
                    read: Link {
                        label: "Read issue".into(),
                        location: Location::Workspace("issue".into()),
                    },
                }],
                progress: Vec::new(),
                next: None,
            };
            let mut harness = Harness::new_ui_state(
                |ui, state: &mut (TableState, Table)| {
                    ui.style_mut().interaction.tooltip_delay = 0.0;
                    state.0.show(ui, &state.1, "");
                },
                (TableState::default(), table),
            );
            harness.run();
            assert_eq!(
                harness
                    .output()
                    .shapes
                    .iter()
                    .map(|shape| matching_text_shapes(&shape.shape, text, true))
                    .sum::<usize>(),
                1,
                "the hovered table text must actually be truncated: {text}"
            );

            harness.get_by_label(text).hover();
            harness.run();
            assert_eq!(
                harness
                    .output()
                    .shapes
                    .iter()
                    .map(|shape| matching_text_shapes(&shape.shape, text, false))
                    .sum::<usize>(),
                1,
                "hovering truncated table text must paint its full text only once: {text}"
            );
        }
    }

    #[test]
    fn ledger_renders_visible_rows_and_dispatches_the_exact_row_link() {
        let table = Table {
            title: "Issues".into(),
            address: "workspace/issues".into(),
            columns: vec!["Status".into()],
            rows: (0..1_000)
                .map(|index| Row {
                    address: format!("issues/{index:04}"),
                    cells: vec!["Open".into()],
                    read: Link {
                        label: format!("Read row{index:04}"),
                        location: Location::Workspace(format!("exact-row-{index}")),
                    },
                })
                .collect(),
            progress: vec![("P01/I01".into(), "3 of 8 complete".into())],
            next: None,
        };
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table, Vec<WidgetAction>)| {
                state.2.extend(state.0.show(ui, &state.1, ""));
            },
            (TableState::default(), table, Vec::new()),
        );
        assert!(
            harness.query_by_label("Read row0999").is_none(),
            "offscreen rows must not be rendered"
        );
        harness.get_by_label("Read row0000").click();
        harness.run();
        assert!(
            matches!(harness.state().2.last(), Some(WidgetAction::Navigate(Location::Workspace(target))) if target == "exact-row-0")
        );
    }
}
