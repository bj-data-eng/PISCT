use crate::ledger_cli::ledger::selection::SelectionResponse;
use pisct_ledger::*;
use std::io::{Result, Write};

pub(super) fn navigation(out: &mut impl Write, value: &NavigationResult) -> Result<()> {
    match value {
        NavigationResult::Workspaces(page) => {
            writeln!(out, "Workspaces ({} shown)", page.workspaces().len())?;
            for name in page.workspaces() {
                writeln!(out, "  {name}")?;
            }
            if page.workspaces().is_empty() {
                writeln!(out, "No workspaces.")?;
            }
            continuation(out, page.next().is_some())
        }
        NavigationResult::Directory(page) => {
            guard(out, page.guard())?;
            for ledger in page.ledgers() {
                writeln!(
                    out,
                    "{}  {}  ({} rows)",
                    ledger.ledger(),
                    ledger.title(),
                    ledger.rows()
                )?;
            }
            if page.ledgers().is_empty() {
                writeln!(out, "No ledgers.")?;
            }
            continuation(out, page.next().is_some())
        }
        NavigationResult::Status(status) => {
            writeln!(out, "Ledger {}", status.ledger())?;
            guard(out, status.guard())?;
            writeln!(out, "Rows: {}", status.rows())?;
            progress(out, status.progress())
        }
        NavigationResult::Definition(view) => {
            writeln!(
                out,
                "Ledger {}  {}",
                view.revision(),
                view.definition().title()
            )?;
            writeln!(out, "Workspace: {}", view.revision().path().workspace())?;
            columns(out, view.definition().schema().columns())
        }
        NavigationResult::Defect(view) => {
            writeln!(
                out,
                "Workspace: {}",
                view.revision().path().ledger().workspace()
            )?;
            row(out, view.revision(), view.row().cells(), &[], false)
        }
        NavigationResult::Table(page) => {
            writeln!(
                out,
                "Ledger {}  {}",
                page.ledger(),
                page.definition().title()
            )?;
            guard(out, page.guard())?;
            writeln!(out, "Rows shown: {}", page.rows().len())?;
            for view in page.rows() {
                row(
                    out,
                    view.revision(),
                    view.row().cells(),
                    page.definition().schema().columns(),
                    true,
                )?;
            }
            if page.rows().is_empty() {
                writeln!(out, "No rows.")?;
            }
            preview_hint(out)?;
            progress(out, page.progress())?;
            continuation(out, page.next().is_some())
        }
    }
}

pub(super) fn selection(out: &mut impl Write, value: &SelectionResponse) -> Result<()> {
    let SelectionResponse::TableSelection(page) = value;
    writeln!(out, "Ledger {}  {}", page.ledger(), page.title())?;
    guard(out, page.guard())?;
    writeln!(
        out,
        "Selected columns: {}",
        page.columns()
            .iter()
            .map(|column| column.key().as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )?;
    if !page.filters().is_empty() {
        writeln!(
            out,
            "Filters (alternatives within a column; all columns must match):"
        )?;
        cells(out, page.filters(), true)?;
    }
    let mut count = 0;
    for (revision, values) in page.rows() {
        row(out, revision, values, page.columns(), true)?;
        count += 1;
    }
    writeln!(out, "Rows shown: {count}")?;
    preview_hint(out)?;
    progress(out, page.progress())?;
    continuation(out, page.has_next())
}

pub(super) fn mutation(out: &mut impl Write, value: &CommandResult) -> Result<()> {
    match value {
        CommandResult::LedgerCreated {
            ledger,
            guard: current,
        } => {
            writeln!(out, "Created ledger {ledger}")?;
            guard(out, current)
        }
        CommandResult::BatchApplied {
            ledger,
            defects,
            guard: current,
        } => {
            writeln!(out, "Applied batch to {ledger} ({} rows)", defects.len())?;
            guard(out, current)?;
            for revision in defects {
                writeln!(out, "  {revision}")?;
            }
            Ok(())
        }
        CommandResult::Purged {
            target,
            guard: current,
        } => {
            writeln!(out, "Purged {}", target_address(target))?;
            guard(out, current)
        }
    }
}

pub(super) fn purge_preview(out: &mut impl Write, value: &PurgePreview) -> Result<()> {
    writeln!(out, "Purge preview: {}", target_address(value.target()))?;
    guard(out, value.guard())?;
    writeln!(out, "Ledger revisions: {}", value.ledger_revisions())?;
    writeln!(out, "Rows: {}", value.defects())?;
    writeln!(out, "Row revisions: {}", value.defect_revisions())?;
    writeln!(out, "Orphaned documents: {}", value.orphaned_documents())
}

fn target_address(target: &PurgeTarget) -> String {
    match target {
        PurgeTarget::Ledger(path) => path.address(),
        PurgeTarget::Defect(path) => path.address(),
    }
}

fn guard(out: &mut impl Write, guard: &WorkspaceGuard) -> Result<()> {
    writeln!(out, "Workspace: {}", guard.workspace())?;
    writeln!(out, "Guard: {}", guard.revision().get())
}

fn continuation(out: &mut impl Write, has_next: bool) -> Result<()> {
    if has_next {
        writeln!(
            out,
            "More results available. Repeat this read with --json; save only value.next as JSON for --continuation FILE."
        )?;
    }
    Ok(())
}

fn columns(out: &mut impl Write, columns: &[Column]) -> Result<()> {
    writeln!(out, "Columns:")?;
    for column in columns {
        let kind = match column.column_type() {
            ColumnType::Text => "text".to_owned(),
            ColumnType::Integer => "integer".to_owned(),
            ColumnType::Boolean => "boolean".to_owned(),
            ColumnType::Reference => "reference".to_owned(),
            ColumnType::Choice(options) => format!(
                "choice: {}",
                options
                    .values()
                    .iter()
                    .map(ChoiceValue::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        writeln!(
            out,
            "  {} ({})  {}  {}",
            column.key(),
            column.label(),
            kind,
            if column.required() {
                "required"
            } else {
                "optional"
            }
        )?;
    }
    Ok(())
}

fn row(
    out: &mut impl Write,
    revision: &DefectRevisionPath,
    values: &[Cell],
    columns: &[Column],
    preview: bool,
) -> Result<()> {
    writeln!(out, "Row {revision}")?;
    if columns.is_empty() {
        cells(out, values, preview)?;
        if values.is_empty() {
            writeln!(out, "  No values.")?;
        }
    } else {
        for column in columns {
            if let Some(cell) = values.iter().find(|cell| cell.key() == column.key()) {
                cell_value(out, cell, preview)?;
            } else {
                writeln!(out, "  {}: (unset)", column.key())?;
            }
        }
    }
    Ok(())
}

fn cells(out: &mut impl Write, values: &[Cell], preview: bool) -> Result<()> {
    for value in values {
        cell_value(out, value, preview)?;
    }
    Ok(())
}

fn cell_value(out: &mut impl Write, cell: &Cell, preview: bool) -> Result<()> {
    if preview {
        let text = match cell.value() {
            CellValue::Text(value) if !value.is_empty() => Some(value.as_str()),
            CellValue::Reference(value) => Some(value.as_str()),
            CellValue::Choice(value) => Some(value.as_str()),
            _ => None,
        };
        if let Some(text) = text {
            return writeln!(out, "  {}: {}", cell.key(), cell_preview(text));
        }
    }
    match cell.value() {
        CellValue::Text(value) if value.contains('\n') => {
            writeln!(out, "  {}:", cell.key())?;
            for line in value.split('\n') {
                writeln!(out, "    {line}")?;
            }
            Ok(())
        }
        CellValue::Text(value) => writeln!(
            out,
            "  {}: {}",
            cell.key(),
            if value.is_empty() {
                "(empty text)"
            } else {
                value
            }
        ),
        CellValue::Integer(value) => writeln!(out, "  {}: {value}", cell.key()),
        CellValue::Boolean(value) => writeln!(out, "  {}: {value}", cell.key()),
        CellValue::Choice(value) => writeln!(out, "  {}: {value}", cell.key()),
        CellValue::Reference(value) => writeln!(out, "  {}: {value}", cell.key()),
    }
}

fn progress(out: &mut impl Write, counts: &[ProgressCount]) -> Result<()> {
    if !counts.is_empty() {
        writeln!(out, "Progress (whole ledger):")?;
    }
    for count in counts {
        let value = match count.value() {
            ProgressValue::Boolean(value) => value.to_string(),
            ProgressValue::Choice(value) => value.to_string(),
            ProgressValue::Unset => "(unset)".to_owned(),
        };
        writeln!(out, "  {}: {value} = {}", count.column(), count.count())?;
    }
    Ok(())
}

fn cell_preview(value: &str) -> String {
    let mut characters = value
        .chars()
        .map(|character| if character == '\n' { ' ' } else { character });
    let mut preview = characters.by_ref().take(120).collect::<String>();
    if characters.next().is_some() {
        preview.pop();
        preview.push('…');
    }
    preview
}

fn preview_hint(out: &mut impl Write) -> Result<()> {
    writeln!(
        out,
        "Cells are single-line previews (120 characters); use ledger row ADDRESS or --json for complete values."
    )
}
