use super::{complete, fields, navigate, path};
use crate::ledger_cli::{
    input::Inputs,
    output::{Failure, Response, Result},
    pagination::After,
};
use pisct_host::{Application, WorkspaceRead};
use pisct_ledger::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

pub(super) struct PageRequest<'a> {
    pub(super) limit: u16,
    pub(super) continuation: Option<&'a Path>,
    pub(super) after: Option<After>,
}

pub(super) struct Criteria<'a> {
    pub(super) filters: &'a [String],
    pub(super) columns: &'a [String],
}

impl Criteria<'_> {
    fn is_empty(&self) -> bool {
        self.filters.is_empty() && self.columns.is_empty()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Continuation {
    Selection(SelectionCursor),
    Plain(LedgerTableCursor),
}

// Decoded criteria are resolved against the cursor's exact schema before use.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SelectionCursor {
    table: LedgerTableCursor,
    filters: Vec<Cell>,
    columns: Vec<ColumnKey>,
}

#[derive(Serialize)]
#[serde(tag = "result", content = "value", rename_all = "snake_case")]
pub(in crate::ledger_cli) enum SelectionResponse {
    TableSelection(Selection),
}

#[derive(Serialize)]
pub(in crate::ledger_cli) struct Selection {
    guard: WorkspaceGuard,
    ledger: LedgerRevisionPath,
    title: LedgerTitle,
    columns: Vec<Column>,
    filters: Vec<Cell>,
    rows: Vec<SelectedRow>,
    next: Option<SelectionCursor>,
    progress: Vec<ProgressCount>,
}

#[derive(Serialize)]
struct SelectedRow {
    revision: DefectRevisionPath,
    row: Vec<Cell>,
}

impl Selection {
    pub(in crate::ledger_cli) fn guard(&self) -> &WorkspaceGuard {
        &self.guard
    }
    pub(in crate::ledger_cli) fn ledger(&self) -> &LedgerRevisionPath {
        &self.ledger
    }
    pub(in crate::ledger_cli) fn title(&self) -> &LedgerTitle {
        &self.title
    }
    pub(in crate::ledger_cli) fn columns(&self) -> &[Column] {
        &self.columns
    }
    pub(in crate::ledger_cli) fn filters(&self) -> &[Cell] {
        &self.filters
    }
    pub(in crate::ledger_cli) fn rows(
        &self,
    ) -> impl Iterator<Item = (&DefectRevisionPath, &[Cell])> {
        self.rows
            .iter()
            .map(|row| (&row.revision, row.row.as_slice()))
    }
    pub(in crate::ledger_cli) fn next_table(&self) -> Option<&LedgerTableCursor> {
        self.next.as_ref().map(|cursor| &cursor.table)
    }
    pub(in crate::ledger_cli) fn has_next(&self) -> bool {
        self.next.is_some()
    }
    pub(in crate::ledger_cli) fn progress(&self) -> &[ProgressCount] {
        &self.progress
    }
}

pub(super) async fn table(
    application: &Application,
    workspace: &WorkspaceName,
    address: &str,
    request: PageRequest<'_>,
    criteria: Criteria<'_>,
    input: &mut Inputs,
) -> Result<Response> {
    let continuation = request
        .continuation
        .map(|path| input.json::<Continuation>(path))
        .transpose()?;
    let limit = NavigationPageSize::new(request.limit)
        .ok_or_else(|| Failure::input("page size must be 1..=128"))?;
    let ledger = path(workspace, address)?;
    let cursor = match continuation {
        Some(Continuation::Selection(cursor)) => Some(cursor),
        Some(Continuation::Plain(cursor)) if criteria.is_empty() => {
            return navigate(
                application,
                workspace,
                NavigationQuery::Table(LedgerTableQuery::new(ledger, Some(cursor), limit)?),
            )
            .await;
        }
        Some(Continuation::Plain(_)) => {
            return Err(Failure::input(
                "selection flags require a fresh table read or a selection continuation",
            ));
        }
        None if criteria.is_empty() && request.after.is_none() => {
            return navigate(
                application,
                workspace,
                NavigationQuery::Table(LedgerTableQuery::new(ledger, None, limit)?),
            )
            .await;
        }
        None => None,
    };
    let read = application.read_workspace(workspace).await?;
    let result = (|| {
        let start = request
            .after
            .map(|after| {
                let NavigationResult::Status(status) =
                    read.navigate_ledger(NavigationQuery::Status(ledger.clone()))?
                else {
                    unreachable!("owner returns requested status")
                };
                after.table(status.ledger()).map_err(Failure::from)
            })
            .transpose()?;
        if criteria.is_empty() && cursor.is_none() {
            return read
                .navigate_ledger(NavigationQuery::Table(LedgerTableQuery::new(
                    ledger, start, limit,
                )?))
                .map(Response::LedgerNavigation)
                .map_err(Failure::from);
        }
        select(&read, &ledger, limit, cursor, start, criteria)
            .map(SelectionResponse::TableSelection)
            .map(Response::LedgerSelection)
    })();
    let cleanup = read.shutdown().await.map_err(Failure::from);
    complete(result, cleanup)
}

fn page(
    read: &WorkspaceRead,
    ledger: &LedgerPath,
    continuation: Option<LedgerTableCursor>,
) -> Result<LedgerTable> {
    let query = LedgerTableQuery::new(
        ledger.clone(),
        continuation,
        NavigationPageSize::new(NavigationPageSize::MAX).expect("maximum page size is valid"),
    )?;
    let NavigationResult::Table(page) = read.navigate_ledger(NavigationQuery::Table(query))? else {
        unreachable!("owner returns the requested navigation variant")
    };
    Ok(page)
}

fn select(
    read: &WorkspaceRead,
    ledger: &LedgerPath,
    limit: NavigationPageSize,
    cursor: Option<SelectionCursor>,
    start: Option<LedgerTableCursor>,
    criteria: Criteria<'_>,
) -> Result<Selection> {
    let mut current = page(
        read,
        ledger,
        cursor.as_ref().map(|cursor| cursor.table.clone()).or(start),
    )?;
    let mut selection = Selection::new(&current, cursor.as_ref(), criteria)?;
    loop {
        for row in current.rows() {
            if !selection.matches(row.row()) {
                continue;
            }
            if selection.rows.len() == usize::from(limit.get()) {
                // Lookahead proves another match exists, but continuation stays
                // after the last delivered match, including across owner pages.
                selection.next = Some(selection.cursor()?);
                return Ok(selection);
            }
            selection.rows.push(SelectedRow {
                revision: row.revision().clone(),
                row: row
                    .row()
                    .cells()
                    .iter()
                    .filter(|cell| {
                        selection
                            .columns
                            .iter()
                            .any(|column| column.key() == cell.key())
                    })
                    .cloned()
                    .collect(),
            });
        }
        let Some(next) = current.next().cloned() else {
            return Ok(selection);
        };
        current = page(read, ledger, Some(next))?;
    }
}

impl Selection {
    fn new(
        page: &LedgerTable,
        cursor: Option<&SelectionCursor>,
        criteria: Criteria<'_>,
    ) -> Result<Self> {
        let schema = page.definition().schema();
        let requested_filters = criteria
            .filters
            .iter()
            .map(|assignment| fields::parse(schema, assignment))
            .collect::<Result<Vec<_>>>()?;
        let requested_filters = unique_filters(requested_filters);
        let requested_columns = if criteria.columns.is_empty() {
            schema.columns().to_vec()
        } else {
            columns(schema, criteria.columns.iter().map(String::as_str))?
        };
        let (filters, columns) = if let Some(cursor) = cursor {
            for filter in &cursor.filters {
                fields::validate(schema, filter)?;
            }
            let filters = unique_filters(cursor.filters.clone());
            let columns = columns(schema, cursor.columns.iter().map(ColumnKey::as_str))?;
            if !criteria.filters.is_empty()
                && (requested_filters.len() != filters.len()
                    || !requested_filters
                        .iter()
                        .all(|filter| filters.contains(filter)))
            {
                return Err(Failure::input(
                    "filters differ from the selection continuation",
                ));
            }
            if !criteria.columns.is_empty() && requested_columns != columns {
                return Err(Failure::input(
                    "columns differ from the selection continuation",
                ));
            }
            (filters, columns)
        } else {
            (requested_filters, requested_columns)
        };
        Ok(Self {
            guard: page.guard().clone(),
            ledger: page.ledger().clone(),
            title: page.definition().title().clone(),
            columns,
            filters,
            rows: Vec::new(),
            next: None,
            progress: page.progress().to_vec(),
        })
    }

    fn matches(&self, row: &DefectRow) -> bool {
        self.filters
            .chunk_by(|left, right| left.key() == right.key())
            .all(|alternatives| {
                row.cells()
                    .binary_search_by(|cell| cell.key().cmp(alternatives[0].key()))
                    .is_ok_and(|index| {
                        alternatives
                            .iter()
                            .any(|filter| filter.value() == row.cells()[index].value())
                    })
            })
    }

    fn cursor(&self) -> Result<SelectionCursor> {
        let last = self.rows.last().expect("positive complete selection page");
        Ok(SelectionCursor {
            table: LedgerTableCursor::new(
                self.guard.clone(),
                self.ledger.clone(),
                last.revision.path().code(),
            )?,
            filters: self.filters.clone(),
            columns: self
                .columns
                .iter()
                .map(|column| column.key().clone())
                .collect(),
        })
    }
}

fn unique_filters(filters: Vec<Cell>) -> Vec<Cell> {
    let mut unique = Vec::new();
    for filter in filters {
        if !unique.contains(&filter) {
            unique.push(filter);
        }
    }
    unique.sort_by(|left, right| left.key().cmp(right.key()));
    unique
}

fn columns<'a>(
    schema: &LedgerSchema,
    keys: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<Column>> {
    let mut seen = BTreeSet::new();
    let columns = keys
        .into_iter()
        .map(|key| {
            let column = fields::column(schema, key)?;
            if !seen.insert(column.key()) {
                return Err(Failure::input(format!("duplicate selected column `{key}`")));
            }
            Ok(column.clone())
        })
        .collect::<Result<Vec<_>>>()?;
    if columns.is_empty() {
        return Err(Failure::input("selection columns must not be empty"));
    }
    Ok(columns)
}
