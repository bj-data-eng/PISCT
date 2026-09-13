//! Owner-guarded table pages; historical rows never adopt a current schema.
use super::*;
use crate::model::{ExactField, ExactValue, Link, ProgressGroup, Row, Table};
use pisct_ledger as ledger;

pub(super) async fn status(
    session: &mut Session<'_>,
    workspace: &str,
    value: ledger::LedgerStatus,
) -> Result<(), DashboardError> {
    let query = ledger::LedgerTableQuery::new(
        value.ledger().path().clone(),
        None,
        ledger::NavigationPageSize::default(),
    )
    .map_err(input_error)?;
    let ledger::NavigationResult::Table(page) =
        session.ask(&ledger::NavigationQuery::Table(query)).await?
    else {
        return Err(protocol("ledger query returned another result"));
    };
    if page.guard() != value.guard() || page.ledger() != value.ledger() {
        return Err(stale());
    }
    table(session, workspace, page).await
}
pub(super) async fn table(
    session: &mut Session<'_>,
    workspace: &str,
    page: ledger::LedgerTable,
) -> Result<(), DashboardError> {
    if page.ledger().path().workspace().as_str() != workspace
        || page.guard().workspace().as_str() != workspace
    {
        return Err(protocol("ledger table belongs to another workspace"));
    }
    let ledger::NavigationResult::Status(status) = session
        .ask(&ledger::NavigationQuery::Status(
            page.ledger().path().clone(),
        ))
        .await?
    else {
        return Err(protocol("ledger status returned another result"));
    };
    if status.guard() != page.guard() || status.ledger() != page.ledger() {
        return Err(stale());
    }
    let definition = page.definition().clone();
    let revision = page.ledger().clone();
    let progress = progress_text(page.progress());
    filtering::normalize(&mut session.filters, definition.schema());
    let (rows, continuation) = collect_rows(session, workspace, page).await?;
    let next = continuation
        .as_ref()
        .map(|cursor| -> Result<Link, DashboardError> {
            let query = ledger::LedgerTableQuery::new(
                revision.path().clone(),
                Some(cursor.clone()),
                ledger::NavigationPageSize::default(),
            )
            .map_err(input_error)?;
            let mut location = address::read_location(
                workspace,
                &format!("{revision} next page"),
                ledger::NavigationQuery::Table(query),
            );
            if let Location::Ledger { filters, .. } = &mut location {
                filters.clone_from(&session.filters);
            }
            Ok(Link {
                label: "Next rows (same ledger snapshot)".into(),
                location,
            })
        })
        .transpose()?;
    let mut first_page = address::read_location(
        workspace,
        &revision.path().to_string(),
        ledger::NavigationQuery::Table(
            ledger::LedgerTableQuery::new(
                revision.path().clone(),
                None,
                ledger::NavigationPageSize::default(),
            )
            .map_err(input_error)?,
        ),
    );
    if let Location::Ledger { filters, .. } = &mut first_page {
        filters.clone_from(&session.filters);
    }
    let table = Table {
        title: definition.title().to_string(),
        address: format!("{workspace}/{revision}"),
        columns: definition
            .schema()
            .columns()
            .iter()
            .map(|column| column.label().to_string())
            .collect(),
        rows,
        choice_columns: definition
            .schema()
            .columns()
            .iter()
            .map(|column| {
                matches!(
                    column.column_type(),
                    ledger::ColumnType::Boolean | ledger::ColumnType::Choice(_)
                )
            })
            .collect(),
        total_rows: status.rows(),
        progress,
        next,
        filters: session.filters.clone(),
        first_page: Some(first_page),
    };
    session.text(table_metadata_bytes(&table))?;
    session.snapshot.title.clone_from(&table.title);
    session.snapshot.subtitle.clone_from(&table.address);
    session.text(table.title.len() + table.address.len())?;
    session.snapshot.table = Some(table);
    Ok(())
}

async fn collect_rows(
    session: &mut Session<'_>,
    workspace: &str,
    mut page: ledger::LedgerTable,
) -> Result<(Vec<Row>, Option<ledger::LedgerTableCursor>), DashboardError> {
    let revision = page.ledger().clone();
    let guard = page.guard().clone();
    let definition = page.definition().clone();
    let filtered = !session.filters.is_empty();
    let limit = usize::from(ledger::NavigationPageSize::default().get());
    let mut rows = Vec::new();
    let mut last_code = None;
    let mut last_returned = None;
    loop {
        if page.guard() != &guard || page.ledger() != &revision || page.definition() != &definition
        {
            return Err(stale());
        }
        for value in page.rows() {
            let code = value.revision().path().code();
            if value.revision().path().ledger() != revision.path()
                || last_code.is_some_and(|last| last >= code)
            {
                return Err(protocol("ledger rows are foreign, duplicate, or unordered"));
            }
            last_code = Some(code);
            if filtered {
                session.fresh(filtering::examined_bytes(value.row()))?;
                value
                    .row()
                    .validate_against(definition.schema())
                    .map_err(input_error)?;
                if !filtering::matches(value.row(), &session.filters) {
                    continue;
                }
                if rows.len() == limit {
                    let cursor = ledger::LedgerTableCursor::new(
                        guard,
                        revision,
                        last_returned.ok_or_else(|| protocol("filtered page has no last row"))?,
                    )
                    .map_err(input_error)?;
                    return Ok((rows, Some(cursor)));
                }
            }
            let address = format!("{workspace}/{}", value.revision());
            let cells = row_cells(value.row(), definition.schema())?;
            let request = ledger::NavigationQuery::Defect(ledger::DefectQuery::new(
                value.revision().path().clone(),
                Some(value.revision().revision()),
            ));
            let row = Row {
                address: address.clone(),
                cells,
                read: Link {
                    label: address,
                    location: address::read_location(
                        workspace,
                        &value.revision().to_string(),
                        request,
                    ),
                },
            };
            session.text(row_bytes(&row))?;
            rows.push(row);
            last_returned = Some(code);
        }
        let Some(cursor) = page.next().cloned() else {
            return Ok((rows, None));
        };
        if cursor.guard() != &guard
            || cursor.ledger() != &revision
            || Some(cursor.after()) != last_code
        {
            return Err(protocol("ledger continuation contradicts its page"));
        }
        if !filtered {
            return Ok((rows, Some(cursor)));
        }
        // Owner navigation is synchronous; yield so cancellation and navigation changes can be observed.
        tokio::task::yield_now().await;
        let query = ledger::LedgerTableQuery::new(
            revision.path().clone(),
            Some(cursor),
            ledger::NavigationPageSize::default(),
        )
        .map_err(input_error)?;
        let ledger::NavigationResult::Table(next) =
            session.ask(&ledger::NavigationQuery::Table(query)).await?
        else {
            return Err(protocol("ledger query returned another result"));
        };
        page = next;
    }
}

pub(super) fn definition(
    session: &mut Session<'_>,
    workspace: &str,
    value: &ledger::LedgerView,
) -> Result<(), DashboardError> {
    session.snapshot.title = value.definition().title().to_string();
    session.snapshot.subtitle = format!("{workspace}/{}", value.revision());
    session.text(session.snapshot.title.len() + session.snapshot.subtitle.len())?;
    for column in value.definition().schema().columns() {
        session.activity(
            column.label().to_string(),
            format!(
                "{} · {} · {}",
                column.key(),
                column_type(column.column_type()),
                if column.required() {
                    "required"
                } else {
                    "optional"
                }
            ),
        )?;
    }
    session.link(Link {
        label: "Current table (explicit latest read)".into(),
        location: address::read_location(
            workspace,
            &value.revision().path().to_string(),
            ledger::NavigationQuery::Status(value.revision().path().clone()),
        ),
    })
}
pub(super) fn defect(
    session: &mut Session<'_>,
    workspace: &str,
    value: &ledger::DefectView,
) -> Result<(), DashboardError> {
    session.snapshot.title = format!("{workspace}/{}", value.revision());
    session.text(session.snapshot.title.len())?;
    session.activity("Exact row", "Immutable cell keys and values. No current schema is substituted for this historical revision.")?;
    let mut fields = Vec::new();
    for cell in value.row().cells() {
        let key = cell.key().to_string();
        let text = cell_text(cell.value());
        session.text(key.len() + text.len())?;
        fields.push(ExactField {
            key,
            value: if matches!(cell.value(), ledger::CellValue::Text(_)) {
                ExactValue::Text(text)
            } else {
                ExactValue::Scalar(text)
            },
        });
    }
    session.snapshot.exact_fields = Some(fields);
    session.link(Link {
        label: "Current table".into(),
        location: address::read_location(
            workspace,
            &value.revision().path().ledger().to_string(),
            ledger::NavigationQuery::Status(value.revision().path().ledger().clone()),
        ),
    })
}
pub(super) fn progress_text(values: &[ledger::ProgressCount]) -> Vec<ProgressGroup> {
    let mut groups: Vec<ProgressGroup> = Vec::new();
    for value in values {
        let column = value.column().clone();
        let text = value.value().clone();
        if let Some(group) = groups.iter_mut().find(|group| group.column == column) {
            group.values.push((text, value.count()));
        } else {
            groups.push(ProgressGroup {
                column,
                values: vec![(text, value.count())],
            });
        }
    }
    groups
}
fn cell_text(value: &ledger::CellValue) -> String {
    match value {
        ledger::CellValue::Text(value) => value.clone(),
        ledger::CellValue::Integer(value) => value.to_string(),
        ledger::CellValue::Boolean(value) => value.to_string(),
        ledger::CellValue::Choice(value) => value.to_string(),
        ledger::CellValue::Reference(value) => value.to_string(),
    }
}
fn row_cells(
    row: &ledger::DefectRow,
    schema: &ledger::LedgerSchema,
) -> Result<Vec<String>, DashboardError> {
    row.validate_against(schema)
        .map_err(|error| DashboardError::with_source(ErrorKind::Inspection, error))?;
    Ok(schema
        .columns()
        .iter()
        .map(|column| {
            row.cells()
                .iter()
                .find(|cell| cell.key() == column.key())
                .map(|cell| cell_text(cell.value()))
                .unwrap_or_default()
        })
        .collect())
}

fn column_type(value: &ledger::ColumnType) -> String {
    match value {
        ledger::ColumnType::Text => "text".into(),
        ledger::ColumnType::Integer => "integer".into(),
        ledger::ColumnType::Boolean => "boolean".into(),
        ledger::ColumnType::Reference => "opaque reference".into(),
        ledger::ColumnType::Choice(options) => format!(
            "choice: {}",
            options
                .values()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}
fn row_bytes(row: &Row) -> usize {
    row.address.len()
        + row.cells.iter().map(String::len).sum::<usize>()
        + row.read.label.len()
        + location_bytes(&row.read.location)
}

fn table_metadata_bytes(value: &Table) -> usize {
    value.title.len()
        + value.address.len()
        + value.choice_columns.len()
        + std::mem::size_of::<usize>()
        + value.columns.iter().map(String::len).sum::<usize>()
        + value
            .progress
            .iter()
            .map(|group| {
                group.column.as_str().len()
                    + group
                        .values
                        .iter()
                        .map(|(value, _)| progress_bytes(value) + std::mem::size_of::<usize>())
                        .sum::<usize>()
            })
            .sum::<usize>()
        + value
            .next
            .as_ref()
            .map(|link| link.label.len() + location_bytes(&link.location))
            .unwrap_or_default()
        + filters_bytes(&value.filters)
        + value
            .first_page
            .as_ref()
            .map(location_bytes)
            .unwrap_or_default()
}
fn location_bytes(value: &Location) -> usize {
    value.key().len()
        + match value {
            Location::Ledger { filters, .. } => filters_bytes(filters),
            _ => 0,
        }
}
fn filters_bytes(value: &crate::model::ChoiceFilters) -> usize {
    value
        .iter()
        .map(|(key, values)| key.as_str().len() + values.iter().map(progress_bytes).sum::<usize>())
        .sum()
}
fn progress_bytes(value: &ledger::ProgressValue) -> usize {
    match value {
        ledger::ProgressValue::Boolean(_) | ledger::ProgressValue::Unset => 1,
        ledger::ProgressValue::Choice(value) => value.as_str().len(),
    }
}
fn stale() -> DashboardError {
    DashboardError::message(
        ErrorKind::Inspection,
        "ledger changed during assembly; refresh its current table",
    )
}

#[cfg(test)]
mod row_validation_tests {
    use super::*;
    use serde_json::{Value, json};

    fn schema() -> ledger::LedgerSchema {
        serde_json::from_value(json!([
            {"key":"active","label":"Active","column_type":{"kind":"boolean"},"required":true},
            {"key":"count","label":"Count","column_type":{"kind":"integer"},"required":true},
            {"key":"note","label":"Note","column_type":{"kind":"text"},"required":true},
            {"key":"optional","label":"Optional","column_type":{"kind":"text"},"required":false},
            {"key":"source","label":"Source","column_type":{"kind":"reference"},"required":true},
            {"key":"state","label":"State","column_type":{"kind":"choice","options":["open","closed"]},"required":true}
        ]))
        .expect("received schema")
    }

    fn valid_row() -> Value {
        json!([
            {"key":"active","value":{"kind":"boolean","value":true}},
            {"key":"count","value":{"kind":"integer","value":7}},
            {"key":"note","value":{"kind":"text","value":"clear"}},
            {"key":"optional","value":{"kind":"text","value":"present"}},
            {"key":"source","value":{"kind":"reference","value":"cases.rs#valid"}},
            {"key":"state","value":{"kind":"choice","value":"open"}}
        ])
    }

    fn received_row(value: Value) -> ledger::DefectRow {
        serde_json::from_value(value).expect("received row has canonical keys and values")
    }

    fn assert_protocol_rejection(value: Value) {
        let error = row_cells(&received_row(value), &schema()).expect_err("invalid received row");
        assert_eq!(error.kind(), ErrorKind::Inspection);
    }

    #[test]
    fn received_missing_required_or_unknown_cells_fail_before_rendering() {
        let mut missing = valid_row();
        missing.as_array_mut().unwrap().remove(0);
        assert_protocol_rejection(missing);

        let mut unknown = valid_row();
        unknown
            .as_array_mut()
            .unwrap()
            .push(json!({"key":"unknown","value":{"kind":"text","value":"outside schema"}}));
        assert_protocol_rejection(unknown);
    }

    #[test]
    fn received_wrong_value_type_fails_before_rendering() {
        let mut value = valid_row();
        value[0]["value"] = json!({"kind":"text","value":"true"});
        assert_protocol_rejection(value);
    }

    #[test]
    fn received_choice_outside_schema_domain_fails_before_rendering() {
        let mut value = valid_row();
        value[5]["value"]["value"] = json!("paused");
        assert_protocol_rejection(value);
    }

    #[test]
    fn received_lf_multiline_text_renders_unchanged() {
        let mut value = valid_row();
        value[2]["value"]["value"] = json!("line one\nline two");
        assert_eq!(
            row_cells(&received_row(value), &schema()).unwrap()[2],
            "line one\nline two"
        );
    }

    #[test]
    fn received_valid_optional_cells_and_all_value_kinds_render_unchanged() {
        assert_eq!(
            row_cells(&received_row(valid_row()), &schema()).unwrap(),
            ["true", "7", "clear", "present", "cases.rs#valid", "open"]
        );

        let mut without_optional = valid_row();
        without_optional.as_array_mut().unwrap().remove(3);
        assert_eq!(
            row_cells(&received_row(without_optional), &schema()).unwrap(),
            ["true", "7", "clear", "", "cases.rs#valid", "open"]
        );
    }
}
