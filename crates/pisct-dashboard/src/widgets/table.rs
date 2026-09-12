use std::collections::BTreeSet;

use egui::containers::menu::{MenuButton, MenuConfig};
use egui_extras::{Column, TableBuilder};

use super::WidgetAction;
use crate::model::{ChoiceFilters, Location, Row, Table};

#[derive(Default)]
pub(super) struct TableState {
    selected: Option<(String, String)>,
    schema: Option<(String, Vec<String>)>,
    hidden: BTreeSet<usize>,
    filters: ChoiceFilters,
}

impl TableState {
    pub(super) fn accept(&mut self, table: Option<&Table>) {
        self.filters = table.map(|table| table.filters.clone()).unwrap_or_default();
    }

    pub(super) fn begin_frame(&mut self, table: Option<&Table>) {
        if self.selected.as_ref().is_some_and(|(ledger, address)| {
            !table.is_some_and(|table| {
                &table.address == ledger && table.rows.iter().any(|row| &row.address == address)
            })
        }) {
            self.selected = None;
        }
        let schema = table.map(|table| (table.address.clone(), table.columns.clone()));
        if self.schema != schema {
            self.hidden.clear();
            self.schema = schema;
            self.accept(table);
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        table: &Table,
        search: &mut String,
        can_go_back: bool,
    ) -> Vec<WidgetAction> {
        let mut actions = Vec::new();
        ui.push_id((&table.address, "ledger"), |ui| {
            if let Some((_, address)) = &self.selected
                && let Some(row) = table.rows.iter().find(|row| &row.address == address)
            {
                if ui.available_width() < 850.0 {
                    let close = egui::Frame::new()
                        .inner_margin(16)
                        .show(ui, |ui| {
                            ui.heading(egui::RichText::new(&table.title).strong());
                            ui.add_space(12.0);
                            details(ui, table, row, &mut actions)
                        })
                        .inner;
                    if close {
                        self.selected = None;
                    }
                    return;
                }
                let mut close = false;
                egui::Panel::right("row-details")
                    .default_size(340.0)
                    .size_range(240.0..=520.0)
                    .resizable(true)
                    .frame(egui::Frame::new().inner_margin(20))
                    .show(ui, |ui| {
                        close = details(ui, table, row, &mut actions);
                    });
                if close {
                    self.selected = None;
                }
            }
            egui::Frame::new().inner_margin(16).show(ui, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                if let Some(location) = self.header(ui, table, search) {
                    self.selected = None;
                    actions.push(WidgetAction::Navigate(location));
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
                egui::Panel::bottom("table-pagination")
                    .show_separator_line(false)
                    .frame(egui::Frame::new().inner_margin(egui::Margin {
                        top: 12,
                        ..egui::Margin::ZERO
                    }))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.weak(format!(
                                "{} shown · {} total rows",
                                rows.len(),
                                table.total_rows
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            table.next.is_some(),
                                            egui::Button::new("Next  ›"),
                                        )
                                        .clicked()
                                        && let Some(next) = &table.next
                                    {
                                        actions.push(WidgetAction::Navigate(next.location.clone()));
                                    }
                                    if ui
                                        .add_enabled(can_go_back, egui::Button::new("‹  Previous"))
                                        .clicked()
                                    {
                                        actions.push(WidgetAction::Back);
                                    }
                                },
                            );
                        });
                    });
                self.rows(ui, table, &rows);
            });
        });
        actions
    }

    fn header(
        &mut self,
        ui: &mut egui::Ui,
        table: &Table,
        search: &mut String,
    ) -> Option<Location> {
        let mut changed = false;
        let (ledger, revision) = table
            .address
            .rsplit_once('/')
            .unwrap_or((&table.address, ""));
        ui.label(egui::RichText::new(ledger).monospace().weak());
        ui.horizontal(|ui| {
            ui.heading(egui::RichText::new(&table.title).size(26.0).strong());
            if ui
                .small_button("Copy")
                .on_hover_text("Copy table address")
                .clicked()
            {
                ui.ctx().copy_text(table.address.clone());
            }
        });
        ui.weak(format!("{} rows · Schema {}", table.total_rows, revision));
        ui.add_space(10.0);
        let mut progress = table.progress.clone();
        for (column, values) in &self.filters {
            if !progress.iter().any(|group| &group.column == column) {
                progress.push(crate::model::ProgressGroup {
                    column: column.clone(),
                    values: values.iter().map(|value| (value.clone(), 0)).collect(),
                });
            }
        }
        for group in &progress {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 28.0;
                ui.horizontal_wrapped(|ui| {
                    ui.label(group.column.to_string());
                    let mut values = group.values.clone();
                    if let Some(selected) = self.filters.get(&group.column) {
                        for value in selected {
                            if !values.iter().any(|(option, _)| option == value) {
                                values.push((value.clone(), 0));
                            }
                        }
                    }
                    for (value, count) in &values {
                        let selected = self
                            .filters
                            .get(&group.column)
                            .is_some_and(|values| values.contains(value));
                        let label = choice_label(value);
                        let response = ui
                            .push_id(
                                (group.column.as_str(), std::mem::discriminant(value), &label),
                                |ui| {
                                    let response =
                                        styled_badge(ui, &label, Some(*count), Some(selected));
                                    response.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::Checkbox,
                                            ui.is_enabled(),
                                            selected,
                                            format!("Filter {}: {label}", group.column),
                                        )
                                    });
                                    response
                                },
                            )
                            .inner;
                        if response.clicked() {
                            let values = self.filters.entry(group.column.clone()).or_default();
                            if !values.insert(value.clone()) {
                                values.remove(value);
                            }
                            if values.is_empty() {
                                self.filters.remove(&group.column);
                            }
                            changed = true;
                        }
                    }
                });
            });
        }
        if !self.filters.is_empty() && ui.small_button("Clear filters").clicked() {
            self.filters.clear();
            changed = true;
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 110.0).max(60.0);
            ui.add_sized(
                [width, 32.0],
                egui::TextEdit::singleline(search)
                    .hint_text("Search rows…")
                    .vertical_align(egui::Align::Center),
            );
            MenuButton::new("Columns")
                .config(
                    MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| {
                    for (index, label) in table.columns.iter().enumerate() {
                        let mut visible = !self.hidden.contains(&index);
                        if ui
                            .checkbox(&mut visible, label)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .changed()
                        {
                            if visible {
                                self.hidden.remove(&index);
                            } else {
                                self.hidden.insert(index);
                            }
                        }
                    }
                });
        });
        ui.add_space(14.0);
        if changed {
            let mut location = table.first_page.clone()?;
            if let Location::Ledger { filters, .. } = &mut location {
                filters.clone_from(&self.filters);
            }
            Some(location)
        } else {
            None
        }
    }

    fn rows(&mut self, ui: &mut egui::Ui, table: &Table, rows: &[&Row]) {
        let visible = (0..table.columns.len())
            .filter(|index| !self.hidden.contains(index))
            .collect::<Vec<_>>();
        egui::Frame::new()
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(6)
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(("ledger-columns", &table.address))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let mut builder = TableBuilder::new(ui)
                            .id_salt((&table.address, &table.columns, &visible))
                            .striped(false)
                            .resizable(true)
                            .sense(egui::Sense::click())
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .min_scrolled_height(0.0)
                            .column(Column::initial(210.0).range(100.0..=640.0).clip(true));
                        for index in &visible {
                            let width =
                                if table.choice_columns.get(*index).copied().unwrap_or(false) {
                                    130.0
                                } else {
                                    220.0
                                };
                            builder = builder
                                .column(Column::initial(width).range(72.0..=640.0).clip(true));
                        }
                        builder
                            .header(38.0, |mut header| {
                                header.col(|ui| {
                                    ui.add_space(8.0);
                                    ui.strong("Address");
                                });
                                for index in &visible {
                                    header.col(|ui| {
                                        ui.add_space(8.0);
                                        ui.strong(&table.columns[*index]);
                                    });
                                }
                            })
                            .body(|mut body| {
                                if rows.is_empty() {
                                    body.row(40.0, |mut row| {
                                        row.col(|ui| {
                                            ui.add_space(8.0);
                                            ui.weak("No rows in this view.");
                                        });
                                    });
                                    return;
                                }
                                body.rows(40.0, rows.len(), |mut rendered| {
                                    let row = rows[rendered.index()];
                                    rendered.set_overline(true);
                                    rendered.set_selected(
                                        self.selected
                                            .as_ref()
                                            .is_some_and(|(_, address)| address == &row.address),
                                    );
                                    rendered.col(|ui| {
                                        ui.add_space(8.0);
                                        cell(ui, &row.address, true);
                                    });
                                    for index in &visible {
                                        let value = row
                                            .cells
                                            .get(*index)
                                            .map(String::as_str)
                                            .unwrap_or("—");
                                        rendered.col(|ui| {
                                            ui.add_space(8.0);
                                            if table
                                                .choice_columns
                                                .get(*index)
                                                .copied()
                                                .unwrap_or(false)
                                            {
                                                badge(ui, value, None);
                                            } else {
                                                cell(ui, value, false);
                                            }
                                        });
                                    }
                                    if rendered
                                        .response()
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.selected =
                                            Some((table.address.clone(), row.address.clone()));
                                    }
                                });
                            });
                    });
            });
    }
}

fn cell(ui: &mut egui::Ui, text: &str, monospace: bool) -> egui::Response {
    let text_style = if monospace {
        egui::RichText::new(text).monospace()
    } else {
        egui::RichText::new(text)
    };
    ui.add(
        egui::Label::new(text_style)
            .selectable(false)
            .show_tooltip_when_elided(false)
            .truncate(),
    )
    .on_hover_text(text)
}

fn choice_label(value: &pisct_ledger::ProgressValue) -> String {
    match value {
        pisct_ledger::ProgressValue::Boolean(value) => value.to_string(),
        pisct_ledger::ProgressValue::Choice(value) => value.to_string(),
        pisct_ledger::ProgressValue::Unset => "Not set".into(),
    }
}

fn badge(ui: &mut egui::Ui, value: &str, count: Option<usize>) -> egui::Response {
    styled_badge(ui, value, count, None)
}

fn styled_badge(
    ui: &mut egui::Ui,
    value: &str,
    count: Option<usize>,
    selected: Option<bool>,
) -> egui::Response {
    let (fill, border, count_fill) = crate::theme::badge_colors(ui.visuals(), count.is_some());
    let mut frame = egui::Frame::new()
        .fill(if selected == Some(true) {
            ui.visuals().selection.bg_fill
        } else {
            fill
        })
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(100)
        .inner_margin(egui::Margin::symmetric(10, 3))
        .begin(ui);
    let text_response = {
        let ui = &mut frame.content_ui;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.horizontal(|ui| {
            let response = ui
                .add(
                    egui::Label::new(value)
                        .selectable(false)
                        .show_tooltip_when_elided(false)
                        .truncate(),
                )
                .on_hover_text(value);
            if let Some(count) = count {
                egui::Frame::new()
                    .fill(count_fill)
                    .corner_radius(100)
                    .inner_margin(egui::Margin::symmetric(10, 2))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(count.to_string()).size(12.0))
                                .selectable(false),
                        );
                    });
            }
            response
        })
        .inner
    };
    let outer = frame.allocate_space(ui);
    let response = if let Some(selected) = selected {
        let response = outer.interact(egui::Sense::click());
        if selected || response.hovered() || response.has_focus() {
            frame.frame.stroke.color = ui.visuals().widgets.noninteractive.fg_stroke.color;
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        text_response
    };
    frame.paint(ui);
    response
}

fn details(ui: &mut egui::Ui, table: &Table, row: &Row, actions: &mut Vec<WidgetAction>) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.heading(egui::RichText::new("Row details").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = ui.button("Close details").clicked();
        });
    });
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.monospace(&row.address);
        if ui
            .small_button("Copy")
            .on_hover_text("Copy row address")
            .clicked()
        {
            ui.ctx().copy_text(row.address.clone());
        }
    });
    ui.add_space(20.0);
    egui::Panel::bottom("row-detail-footer")
        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 12)))
        .show(ui, |ui| {
            ui.weak(format!(
                "Revision {}",
                row.address.rsplit('/').next().unwrap_or("")
            ));
            if ui.button("Open exact revision").clicked() {
                actions.push(WidgetAction::Navigate(row.read.location.clone()));
            }
        });
    egui::ScrollArea::vertical()
        .id_salt("row-detail-fields")
        .show(ui, |ui| {
            for (index, column) in table.columns.iter().enumerate() {
                ui.label(egui::RichText::new(column.to_uppercase()).small().weak());
                let value = row.cells.get(index).map(String::as_str).unwrap_or("—");
                if table.choice_columns.get(index).copied().unwrap_or(false) {
                    badge(ui, value, None);
                } else {
                    ui.add(egui::Label::new(value).selectable(true).wrap());
                }
                ui.add_space(20.0);
            }
        });
    close
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Link, Location, Row};
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    fn choice(value: &str) -> pisct_ledger::ProgressValue {
        pisct_ledger::ProgressValue::Choice(pisct_ledger::ChoiceValue::new(value).unwrap())
    }

    fn detail_fixture() -> Table {
        Table {
            title: "CSS conformance".into(),
            address: "surgeist/L02/V01".into(),
            columns: vec!["Title".into(), "Details".into()],
            total_rows: 1,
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

    #[derive(Default)]
    struct PaintedGeometry {
        rects: Vec<egui::epaint::RectShape>,
        texts: Vec<(String, egui::Rect)>,
        horizontal_lines: Vec<[egui::Pos2; 2]>,
    }

    impl PaintedGeometry {
        fn from_output(output: &egui::FullOutput) -> Self {
            let mut geometry = Self::default();
            for shape in &output.shapes {
                geometry.collect(&shape.shape);
            }
            geometry
        }

        fn collect(&mut self, shape: &egui::Shape) {
            match shape {
                egui::Shape::Rect(rect) => self.rects.push(rect.clone()),
                egui::Shape::Text(text) => self.texts.push((
                    text.galley.text().into(),
                    text.galley.mesh_bounds.translate(text.pos.to_vec2()),
                )),
                egui::Shape::LineSegment { points, stroke }
                    if points[0].y == points[1].y && stroke.width > 0.0 =>
                {
                    self.horizontal_lines.push(*points);
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        self.collect(shape);
                    }
                }
                _ => {}
            }
        }

        fn text(&self, value: &str) -> egui::Rect {
            self.texts
                .iter()
                .find(|(text, _)| text == value)
                .unwrap_or_else(|| panic!("missing painted text: {value}"))
                .1
        }
    }

    #[test]
    fn ledger_geometry_centers_search_hint_and_entered_text() {
        for search in ["", "Centered search"] {
            let mut harness = Harness::builder()
                .with_size(egui::vec2(900.0, 600.0))
                .build_ui_state(
                    |ui, state: &mut (TableState, Table, String)| {
                        crate::theme::apply(ui.ctx());
                        state.0.header(ui, &state.1, &mut state.2);
                    },
                    (TableState::default(), detail_fixture(), search.into()),
                );
            harness.run();
            let geometry = PaintedGeometry::from_output(harness.output());
            let text = geometry.text(if search.is_empty() {
                "Search rows…"
            } else {
                search
            });
            let input = geometry
                .rects
                .iter()
                .filter(|rect| {
                    rect.corner_radius != egui::CornerRadius::ZERO
                        && rect.rect.contains(text.center())
                })
                .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
                .expect("painted search input");
            assert!(
                (text.center().y - input.rect.center().y).abs() <= 1.5,
                "search text must be vertically centered: text={text:?}, input={:?}",
                input.rect
            );
        }
    }

    #[test]
    fn ledger_geometry_centers_row_values_between_visible_dividers() {
        let mut table = detail_fixture();
        table.rows[0].cells = vec!["Centered title".into(), "Centered details".into()];
        let mut second = table.rows[0].clone();
        second.address = "surgeist/L02/D02/V01".into();
        second.cells = vec!["Next title".into(), "Next details".into()];
        table.rows.push(second);
        table.total_rows = 2;
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 600.0))
            .build_ui_state(
                |ui, state: &mut (TableState, Table)| {
                    crate::theme::apply(ui.ctx());
                    let rows = state.1.rows.iter().collect::<Vec<_>>();
                    state.0.rows(ui, &state.1, &rows);
                },
                (TableState::default(), table),
            );
        harness.run();
        let geometry = PaintedGeometry::from_output(harness.output());
        for value in ["surgeist/L02/D01/V07", "Centered title", "Centered details"] {
            let text = geometry.text(value);
            let mut dividers = geometry
                .horizontal_lines
                .iter()
                .filter(|points| points[0].x <= text.center().x && text.center().x <= points[1].x)
                .map(|points| points[0].y)
                .collect::<Vec<_>>();
            dividers.sort_by(f32::total_cmp);
            let top = dividers
                .iter()
                .rev()
                .copied()
                .find(|y| *y < text.center().y)
                .expect("row divider above the text");
            let bottom = dividers
                .iter()
                .copied()
                .find(|y| *y > text.center().y)
                .expect("next row divider below the text");
            assert!(
                (text.center().y - (top + bottom) / 2.0).abs() <= 1.5,
                "row text must center between dividers: value={value}, text={text:?}, top={top}, bottom={bottom}"
            );
        }
    }

    #[test]
    fn ledger_geometry_has_one_divider_above_the_detail_revision() {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(600.0, 600.0))
            .build_ui_state(
                |ui, table: &mut Table| {
                    crate::theme::apply(ui.ctx());
                    details(ui, table, &table.rows[0], &mut Vec::new());
                },
                detail_fixture(),
            );
        harness.run();
        let geometry = PaintedGeometry::from_output(harness.output());
        let revision = geometry.text("Revision V07");
        let dividers = geometry
            .horizontal_lines
            .iter()
            .filter(|points| {
                points[0].x <= revision.center().x
                    && revision.center().x <= points[1].x
                    && (revision.top() - 60.0..revision.top()).contains(&points[0].y)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            dividers.len(),
            1,
            "the revision footer needs one boundary: revision={revision:?}, dividers={dividers:?}"
        );
    }

    #[test]
    fn summary_badges_center_the_field_and_use_compact_horizontal_count_capsules() {
        let mut table = detail_fixture();
        table.progress = vec![crate::model::ProgressGroup {
            column: pisct_ledger::ColumnKey::new("status").unwrap(),
            values: vec![
                (choice("open"), 2),
                (choice("review"), 10),
                (choice("ready"), 1234),
            ],
        }];
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 600.0))
            .build_ui_state(
                |ui, state: &mut (TableState, Table)| {
                    crate::theme::apply(ui.ctx());
                    state.0.header(ui, &state.1, &mut String::new());
                },
                (TableState::default(), table),
            );
        harness.run();
        fn collect(
            shape: &egui::Shape,
            rects: &mut Vec<egui::epaint::RectShape>,
            texts: &mut Vec<(String, egui::Rect)>,
        ) {
            match shape {
                egui::Shape::Rect(rect) => rects.push(rect.clone()),
                egui::Shape::Text(text) => texts.push((
                    text.galley.text().into(),
                    text.galley.mesh_bounds.translate(text.pos.to_vec2()),
                )),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, rects, texts);
                    }
                }
                _ => {}
            }
        }
        let (mut rects, mut texts) = (Vec::new(), Vec::new());
        for shape in &harness.output().shapes {
            collect(&shape.shape, &mut rects, &mut texts);
        }
        let text_rect = |value: &str| texts.iter().find(|(text, _)| text == value).unwrap().1;
        let capsule = |value: &str| {
            rects
                .iter()
                .filter(|rect| {
                    rect.corner_radius != egui::CornerRadius::ZERO
                        && rect.rect.contains(text_rect(value).center())
                })
                .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
                .unwrap()
        };
        let field = text_rect("status");
        let mut widths = Vec::new();
        for (value, count) in [("open", "2"), ("review", "10"), ("ready", "1234")] {
            let outer = capsule(value);
            let inner = capsule(count);
            assert!(
                (field.center().y - outer.rect.center().y).abs() <= 1.0,
                "field and badge must share a vertical center: field={field:?}, badge={:?}",
                outer.rect
            );
            assert!(
                outer.rect.height() <= 28.5,
                "badge too tall: {:?}",
                outer.rect
            );
            assert!(
                inner.rect.height() <= 20.5,
                "count too tall: {:?}",
                inner.rect
            );
            assert!(
                inner.rect.width() >= inner.rect.height() + 4.0,
                "count needs a horizontal capsule: {:?}",
                inner.rect
            );
            assert!((inner.rect.center().y - outer.rect.center().y).abs() <= 1.0);
            widths.push(inner.rect.width());
        }
        assert!(
            widths[0] < widths[1] && widths[1] < widths[2],
            "count capsules grow with digits: {widths:?}"
        );
    }

    #[test]
    fn summary_pills_toggle_filters_and_clear_them_without_selecting_a_row() {
        use pisct_ledger::{ColumnKey, ProgressValue};
        let state_key = ColumnKey::new("state").unwrap();
        let active_key = ColumnKey::new("active").unwrap();
        let mut table = detail_fixture();
        table.first_page = Some(crate::assembly::address("surgeist/L02", "").unwrap());
        table.progress = vec![
            crate::model::ProgressGroup {
                column: state_key.clone(),
                values: vec![(choice("open"), 8), (choice("closed"), 12)],
            },
            crate::model::ProgressGroup {
                column: active_key.clone(),
                values: vec![
                    (ProgressValue::Boolean(false), 10),
                    (ProgressValue::Boolean(true), 10),
                ],
            },
        ];
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 800.0))
            .build_ui_state(
                |ui, state: &mut (TableState, Table, Vec<WidgetAction>)| {
                    crate::theme::apply(ui.ctx());
                    state.0.begin_frame(Some(&state.1));
                    state
                        .2
                        .extend(state.0.show(ui, &state.1, &mut String::new(), false));
                },
                (TableState::default(), table, Vec::new()),
            );
        harness.run();
        for (label, expected) in [
            (
                "open",
                [(state_key.clone(), [choice("open")].into())].into(),
            ),
            (
                "closed",
                [(state_key.clone(), [choice("open"), choice("closed")].into())].into(),
            ),
            (
                "false",
                [
                    (state_key.clone(), [choice("open"), choice("closed")].into()),
                    (active_key.clone(), [ProgressValue::Boolean(false)].into()),
                ]
                .into(),
            ),
            (
                "open",
                [
                    (state_key.clone(), [choice("closed")].into()),
                    (active_key.clone(), [ProgressValue::Boolean(false)].into()),
                ]
                .into(),
            ),
        ] {
            harness.get_by_label(label).click();
            harness.run();
            let Some(WidgetAction::Navigate(Location::Ledger { filters, .. })) =
                harness.state().2.last()
            else {
                panic!("clicking a summary pill must request a filtered table");
            };
            assert_eq!(filters, &expected);
            assert!(harness.query_by_label("Close details").is_none());
            assert!(
                harness.query_by_label("8").is_some(),
                "global counts stay visible"
            );
        }
        let requests = harness.state().2.len();
        harness.get_by_label("8").click();
        harness.run();
        assert_eq!(
            harness.state().2.len(),
            requests + 1,
            "the count capsule must toggle its whole pill"
        );
        harness.get_by_label("Clear filters").click();
        harness.run();
        let Some(WidgetAction::Navigate(Location::Ledger { filters, .. })) =
            harness.state().2.last()
        else {
            panic!("clearing filters must request the unfiltered table");
        };
        assert!(filters.is_empty());
        assert!(
            harness
                .get_by_label("Clear filters")
                .accesskit_node()
                .is_disabled()
        );
        harness.get_by_label("open").click();
        harness.run();
        harness.state_mut().1.address = "another/L01/V01".into();
        harness.run();
        assert!(
            harness
                .get_by_label("Clear filters")
                .accesskit_node()
                .is_disabled(),
            "filters must not leak to another ledger"
        );
    }

    #[test]
    fn row_hover_covers_text_badges_and_blank_space_without_selecting() {
        const DETAILS: &str = "Long details that extend beyond the visible column width";
        let mut table = detail_fixture();
        table.columns.push("Status".into());
        table.choice_columns = vec![false, false, true];
        table.rows[0].cells = vec!["Nested rules".into(), DETAILS.into(), "open".into()];
        let mut second = table.rows[0].clone();
        second.address = "surgeist/L02/D02/V01".into();
        second.cells = vec![
            "Other title".into(),
            "Other details".into(),
            "review".into(),
        ];
        table.rows.push(second);
        table.total_rows = 2;
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1400.0, 800.0))
            .build_ui_state(
                |ui, state: &mut (TableState, Table)| {
                    crate::theme::apply(ui.ctx());
                    state.0.show(ui, &state.1, &mut String::new(), false);
                },
                (TableState::default(), table),
            );
        harness.run();
        let address = harness.get_by_label("surgeist/L02/D01/V07").rect();
        let text_positions = [
            address.center(),
            harness.get_by_label("Nested rules").rect().center(),
            harness.get_by_label(DETAILS).rect().center(),
            harness.get_by_label("open").rect().center(),
        ];
        let blank = egui::pos2(address.right() + 12.0, address.center().y);
        let second_row = harness.get_by_label("Other title").rect().center();
        let highlights = |output: &egui::FullOutput| {
            PaintedGeometry::from_output(output)
                .rects
                .into_iter()
                .filter(|rect| {
                    rect.corner_radius == egui::CornerRadius::ZERO
                        && (39.0..=41.0).contains(&rect.rect.height())
                        && rect.fill.a() > 0
                })
                .collect::<Vec<_>>()
        };
        harness.hover_at(blank);
        // TableBuilder carries the hovered row into the next painted frame.
        harness.run_steps(2);
        harness.run();
        let baseline = highlights(harness.output());
        assert_eq!(baseline.len(), text_positions.len());
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        for point in text_positions {
            harness.hover_at(point);
            harness.run_steps(2);
            harness.run();
            let painted = highlights(harness.output());
            assert_eq!(
                painted, baseline,
                "hovering text or a badge at {point:?} must highlight the same whole row as blank space"
            );
            assert!(painted.iter().all(|rect| !rect.rect.contains(second_row)));
            assert_eq!(
                harness.output().platform_output.cursor_icon,
                egui::CursorIcon::PointingHand,
                "row target {point:?}"
            );
            assert!(harness.query_by_label("Close details").is_none());
        }
        harness.remove_cursor();
        harness.run_steps(2);
        harness.run();
        assert!(highlights(harness.output()).is_empty());
    }

    #[test]
    fn columns_menu_stays_open_for_multiple_changes_and_closes_on_outside_click() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table)| {
                state.0.begin_frame(Some(&state.1));
                state.0.show(ui, &state.1, &mut String::new(), false);
            },
            (TableState::default(), detail_fixture()),
        );
        harness.get_by_label("Columns").click();
        harness.run();
        for (column, content) in [
            ("Details", "First line\nSecond line"),
            ("Title", "Nested rules"),
        ] {
            harness
                .get_by_role_and_label(egui::accesskit::Role::CheckBox, column)
                .click();
            harness.run();
            assert!(harness.query_by_label(content).is_none());
            assert!(
                harness
                    .query_by_role_and_label(egui::accesskit::Role::CheckBox, column)
                    .is_some(),
                "the Columns menu must remain open after changing {column}"
            );
        }
        harness
            .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Details")
            .click();
        harness.run();
        assert!(harness.query_by_label("First line\nSecond line").is_some());
        harness.get_by_label("CSS conformance").click();
        harness.run();
        assert!(
            harness
                .query_by_role_and_label(egui::accesskit::Role::CheckBox, "Details")
                .is_none()
        );
        assert!(harness.query_by_label("First line\nSecond line").is_some());
        assert!(harness.query_by_label("Nested rules").is_none());
    }

    #[test]
    fn hiding_a_column_preserves_its_searchable_content_and_row_details() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table, String)| {
                state.0.begin_frame(Some(&state.1));
                state.0.show(ui, &state.1, &mut state.2, false);
            },
            (TableState::default(), detail_fixture(), String::new()),
        );
        harness.get_by_label("Columns").click();
        harness.run();
        harness
            .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Details")
            .click();
        harness.run();
        harness.key_press(egui::Key::Escape);
        harness.run();
        assert!(harness.query_by_label("First line\nSecond line").is_none());
        harness.state_mut().2 = "Second line".into();
        harness.run();
        assert!(harness.query_by_label("Nested rules").is_some());
        harness.get_by_label("Nested rules").click();
        harness.run();
        assert!(harness.query_by_label("First line\nSecond line").is_some());
    }

    #[test]
    fn arbitrary_choice_groups_keep_their_labels_counts_and_neutral_colors() {
        let mut table = detail_fixture();
        table.progress = vec![crate::model::ProgressGroup {
            column: pisct_ledger::ColumnKey::new("disposition").unwrap(),
            values: vec![(choice("kumquat"), 7), (choice("awaiting moonlight"), 2)],
        }];
        let harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table)| {
                state.0.show(ui, &state.1, &mut String::new(), false);
            },
            (TableState::default(), table),
        );
        for label in ["disposition", "kumquat", "7", "awaiting moonlight", "2"] {
            assert!(
                harness.query_by_label(label).is_some(),
                "missing summary {label}"
            );
        }
        let palette = |value: &str| {
            let harness = Harness::new_ui(|ui| {
                badge(ui, value, Some(7));
            });
            harness
                .output()
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Rect(rect) = &shape.shape {
                        Some((rect.fill, rect.stroke.color))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let neutral = palette("kumquat");
        assert!(!neutral.is_empty());
        assert_eq!(palette("critical"), neutral);
        assert_eq!(palette("resolved"), neutral);
    }

    #[test]
    fn selecting_a_row_opens_details_without_navigation_and_close_restores_table() {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 900.0))
            .build_ui_state(
                |ui, state: &mut (TableState, Table, Vec<WidgetAction>)| {
                    state.0.begin_frame(Some(&state.1));
                    state
                        .2
                        .extend(state.0.show(ui, &state.1, &mut String::new(), false));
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
        assert!(harness.query_by_label("Address").is_some());
        harness.get_by_label("Close details").click();
        harness.run();
        assert!(harness.query_by_label("Open exact revision").is_none());
        assert!(harness.query_by_label("Nested rules").is_some());
    }

    #[test]
    fn narrow_view_shows_readable_details_and_close_returns_to_the_table() {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(640.0, 760.0))
            .build_ui_state(
                |ui, state: &mut (TableState, Table)| {
                    state.0.begin_frame(Some(&state.1));
                    state.0.show(ui, &state.1, &mut String::new(), false);
                },
                (TableState::default(), detail_fixture()),
            );
        harness.get_by_label("Nested rules").click();
        harness.run();
        assert!(harness.query_by_label("Close details").is_some());
        assert!(harness.query_by_label("First line\nSecond line").is_some());
        assert!(harness.query_by_label("Address").is_none());
        harness.get_by_label("Close details").click();
        harness.run();
        assert!(harness.query_by_label("Address").is_some());
        assert!(harness.query_by_label("Close details").is_none());
    }

    #[test]
    fn selected_details_survive_refresh_but_clear_when_the_page_changes() {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table)| {
                state.0.begin_frame(Some(&state.1));
                state.0.show(ui, &state.1, &mut String::new(), false);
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
                ..Table::default()
            };
            let mut harness = Harness::new_ui_state(
                |ui, state: &mut (TableState, Table)| {
                    ui.style_mut().interaction.tooltip_delay = 0.0;
                    state.0.show(ui, &state.1, &mut String::new(), false);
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
            progress: Vec::new(),
            next: None,
            ..Table::default()
        };
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut (TableState, Table, Vec<WidgetAction>)| {
                state
                    .2
                    .extend(state.0.show(ui, &state.1, &mut String::new(), false));
            },
            (TableState::default(), table, Vec::new()),
        );
        assert!(
            harness.query_by_label("issues/0999").is_none(),
            "offscreen rows must not be rendered"
        );
        harness.get_by_label("issues/0000").click();
        harness.run();
        harness.get_by_label("Open exact revision").click();
        harness.run();
        assert!(
            matches!(harness.state().2.last(), Some(WidgetAction::Navigate(Location::Workspace(target))) if target == "exact-row-0")
        );
    }
}
