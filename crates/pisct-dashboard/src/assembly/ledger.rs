//! Owner-guarded table pages; historical rows never adopt a current schema.
use super::*;
use crate::model::{Link, Row, Table};
use pisct_host::inspection::{NavigationEntry, Read, ReadResult, StatusResult};
use pisct_ledger as ledger;

pub(super) async fn status(
    session: &mut Session<'_>,
    workspace: &str,
    value: inspection::LedgerStatus,
) -> Result<(), DashboardError> {
    let query = ledger::LedgerTableQuery::new(
        value.ledger().path().clone(),
        None,
        ledger::NavigationPageSize::default(),
    )
    .map_err(input_error)?;
    let ReadResult::LedgerRows(page) = session
        .ask_read(&Request::read(Read::LedgerRows(query)), workspace)
        .await?
    else {
        return Err(protocol("ledger selector returned another result"));
    };
    if page.guard() != value.guard() || page.ledger() != value.ledger() {
        return Err(stale());
    }
    table(session, workspace, *page).await
}

pub(super) async fn table(
    session: &mut Session<'_>,
    workspace: &str,
    page: inspection::LedgerTable,
) -> Result<(), DashboardError> {
    if page.ledger().path().workspace().as_str() != workspace
        || page.guard().workspace().as_str() != workspace
    {
        return Err(protocol("ledger table belongs to another workspace"));
    }
    let definition = match page.definition() {
        NavigationEntry::Item(value) => value.clone(),
        NavigationEntry::Deferred { deferred } => {
            let ReadResult::LedgerDefinition(value) =
                session.ask_read(&deferred.request(), workspace).await?
            else {
                return Err(protocol("deferred definition returned another result"));
            };
            if value.revision() != page.ledger() {
                return Err(stale());
            }
            value.definition().clone()
        }
    };
    let progress = match page.progress() {
        NavigationEntry::Item(value) => value.clone(),
        NavigationEntry::Deferred { deferred } => {
            let ReadResult::LedgerProgress(value) =
                session.ask_read(&deferred.request(), workspace).await?
            else {
                return Err(protocol("deferred progress returned another result"));
            };
            if value.guard() != page.guard() || value.ledger() != page.ledger() {
                return Err(stale());
            }
            value.progress().to_vec()
        }
    };
    let mut rows = Vec::new();
    let mut last_code = None;
    for entry in page.rows() {
        let value = match entry {
            NavigationEntry::Item(value) => value.clone(),
            NavigationEntry::Deferred { deferred } => {
                let ReadResult::Defect(value) =
                    session.ask_read(&deferred.request(), workspace).await?
                else {
                    return Err(protocol("deferred row returned another result"));
                };
                value
            }
        };
        if value.revision().path().ledger() != page.ledger().path()
            || last_code.is_some_and(|last| last >= value.revision().path().code())
        {
            return Err(protocol("ledger rows are foreign, duplicate, or unordered"));
        }
        last_code = Some(value.revision().path().code());
        let address = format!("{workspace}/{}", value.revision());
        let cells = row_cells(value.row(), definition.schema())?;
        let request = Request::read(Read::Defect(ledger::DefectQuery::new(
            value.revision().path().clone(),
            Some(value.revision().revision()),
        )));
        let read = Link {
            label: address.clone(),
            location: address::read_location(workspace, &value.revision().to_string(), request),
        };
        rows.push(Row {
            address,
            cells,
            read,
        });
    }
    let next = page.next().map(|link| Link {
        label: "Next rows (same ledger snapshot)".into(),
        location: address::read_location(
            workspace,
            &format!("{} next page", page.ledger()),
            link.request(),
        ),
    });
    let table = Table {
        title: definition.title().to_string(),
        address: format!("{workspace}/{}", page.ledger()),
        columns: definition
            .schema()
            .columns()
            .iter()
            .map(|column| column.label().to_string())
            .collect(),
        rows,
        progress: progress_text(&progress),
        next,
    };
    session.text(table_bytes(&table))?;
    session.snapshot.title.clone_from(&table.title);
    session.snapshot.subtitle.clone_from(&table.address);
    session.text(table.title.len() + table.address.len())?;
    let StatusResult::Ledger(current) = status_result(
        session
            .ask(&Request::ledger(page.ledger().path().clone()))
            .await?,
    )?
    else {
        return Err(protocol("ledger guard check returned another result"));
    };
    if current.guard() != page.guard() || current.ledger() != page.ledger() {
        return Err(stale());
    }
    session.snapshot.table = Some(table);
    session.link(Link {
        label: format!("Exact table schema {}", page.ledger()),
        location: address::read_location(
            workspace,
            &page.ledger().to_string(),
            Request::read(Read::LedgerDefinition(ledger::LedgerQuery::new(
                page.ledger().path().clone(),
                Some(page.ledger().revision()),
            ))),
        ),
    })?;
    Ok(())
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
            Request::ledger(value.revision().path().clone()),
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
    for cell in value.row().cells() {
        session.activity(cell.key().to_string(), cell_text(cell.value()))?;
    }
    Ok(())
}
pub(super) fn progress_text(values: &[ledger::ProgressCount]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|value| {
            (
                format!(
                    "{} = {}",
                    value.column(),
                    match value.value() {
                        ledger::ProgressValue::Boolean(value) => value.to_string(),
                        ledger::ProgressValue::Choice(value) => value.to_string(),
                        ledger::ProgressValue::Unset => "unset".into(),
                    }
                ),
                value.count().to_string(),
            )
        })
        .collect()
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
        .map_err(|error| DashboardError::with_source(ErrorKind::Protocol, error))?;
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
fn table_bytes(value: &Table) -> usize {
    value.title.len()
        + value.address.len()
        + value.columns.iter().map(String::len).sum::<usize>()
        + value
            .rows
            .iter()
            .map(|row| {
                row.address.len()
                    + row.cells.iter().map(String::len).sum::<usize>()
                    + row.read.label.len()
                    + row.read.location.key().len()
            })
            .sum::<usize>()
        + value
            .progress
            .iter()
            .map(|(a, b)| a.len() + b.len())
            .sum::<usize>()
        + value
            .next
            .as_ref()
            .map(|link| link.label.len() + link.location.key().len())
            .unwrap_or_default()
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
        assert_eq!(error.kind(), ErrorKind::Protocol);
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
    fn received_control_character_text_fails_before_rendering() {
        let mut value = valid_row();
        value[2]["value"]["value"] = json!("line one\nline two");
        assert_protocol_rejection(value);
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
