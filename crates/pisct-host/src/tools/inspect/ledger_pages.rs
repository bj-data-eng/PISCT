//! Ledger page presentation without copying omitted row bodies or schemas.

use super::*;
use crate::tools::budget::{Budget, NavigationEntry, ResponseBudget, fit_entries};

type Entry<T> = NavigationEntry<T, ReadLink>;

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgressRead {
    ledger: ledger::LedgerPath,
    guard: ledger::WorkspaceGuard,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProgressReadWire {
    ledger: ledger::LedgerPath,
    guard: ledger::WorkspaceGuard,
}

impl ProgressRead {
    pub fn new(
        ledger: ledger::LedgerPath,
        guard: ledger::WorkspaceGuard,
    ) -> Result<Self, ToolFailure> {
        if ledger.workspace() != guard.workspace() {
            return Err(ToolFailure::invalid(
                "ledger progress guard belongs to another workspace",
            ));
        }
        Ok(Self { ledger, guard })
    }
    pub fn ledger(&self) -> &ledger::LedgerPath {
        &self.ledger
    }
    pub fn guard(&self) -> &ledger::WorkspaceGuard {
        &self.guard
    }
}

impl<'de> Deserialize<'de> for ProgressRead {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = ProgressReadWire::deserialize(deserializer)?;
        Self::new(wire.ledger, wire.guard).map_err(|_| {
            serde::de::Error::custom("ledger progress guard belongs to another workspace")
        })
    }
}

fn definition_read(revision: &ledger::LedgerRevisionPath) -> ReadLink {
    ReadLink::new(Read::LedgerDefinition(ledger::LedgerQuery::new(
        revision.path().clone(),
        Some(revision.revision()),
    )))
}

fn progress_read(
    revision: &ledger::LedgerRevisionPath,
    guard: &ledger::WorkspaceGuard,
) -> Result<ReadLink, ToolFailure> {
    Ok(ReadLink::new(Read::LedgerProgress(ProgressRead::new(
        revision.path().clone(),
        guard.clone(),
    )?)))
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct LedgerStatus<P = Entry<Vec<ledger::ProgressCount>>> {
    guard: ledger::WorkspaceGuard,
    ledger: ledger::LedgerRevisionPath,
    rows: usize,
    definition: ReadLink,
    progress: P,
}

impl<P> LedgerStatus<P> {
    fn view(value: &ledger::LedgerStatus, progress: P) -> Self {
        Self {
            guard: value.guard().clone(),
            ledger: value.ledger().clone(),
            rows: value.rows(),
            definition: definition_read(value.ledger()),
            progress,
        }
    }
}

pub(in crate::tools) fn status(
    value: ledger::LedgerStatus,
    budget: &ResponseBudget,
) -> Result<LedgerStatus, ToolFailure> {
    if super::fits_tagged(
        budget,
        "status",
        "ledger",
        &LedgerStatus::view(
            &value,
            NavigationEntry::<_, ReadLink>::Item(value.progress()),
        ),
    )? {
        return Ok(LedgerStatus::view(
            &value,
            NavigationEntry::Item(value.progress().to_vec()),
        ));
    }
    let result = LedgerStatus::view(
        &value,
        NavigationEntry::Deferred {
            deferred: progress_read(value.ledger(), value.guard())?,
        },
    );
    if !super::fits_tagged(budget, "status", "ledger", &result)? {
        return Err(crate::tools::budget::exhausted());
    }
    Ok(result)
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct LedgerRow {
    ledger: ledger::LedgerRevisionPath,
    title: ledger::LedgerTitle,
    rows: usize,
    definition: ReadLink,
    read: ReadLink,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Directory<E = Vec<Entry<LedgerRow>>> {
    guard: ledger::WorkspaceGuard,
    ledgers: E,
    next: Option<StatusLink>,
}

pub(in crate::tools) fn directory(
    value: ledger::LedgerDirectory,
    request: &Workspace,
    bytes: Budget,
    budget: &ResponseBudget,
) -> Result<Directory, ToolFailure> {
    let next = |delivered: usize| -> Result<Option<StatusLink>, ToolFailure> {
        if delivered == value.ledgers().len() && value.next().is_none() {
            return Ok(None);
        }
        let after = value
            .ledgers()
            .get(delivered - 1)
            .expect("positive delivered ledger page")
            .ledger()
            .path()
            .code();
        Ok(Some(StatusLink::new(
            Status::Workspace(Workspace {
                workspace: request.workspace.clone(),
                collection: WorkspaceCollection::Ledgers,
                limit: request.limit,
                after: Some(WorkspaceCursor::Ledgers(
                    ledger::LedgerDirectoryCursor::new(value.guard().clone(), after),
                )),
            }),
            bytes,
        )))
    };
    let rows = value
        .ledgers()
        .iter()
        .map(|row| {
            Ok(LedgerRow {
                ledger: row.ledger().clone(),
                title: row.title().clone(),
                rows: row.rows(),
                definition: definition_read(row.ledger()),
                read: ReadLink::new(Read::LedgerRows(
                    ledger::LedgerTableQuery::new(
                        row.ledger().path().clone(),
                        None,
                        ledger::NavigationPageSize::default(),
                    )
                    .map_err(ToolFailure::ledger)?,
                )),
            })
        })
        .collect::<Result<Vec<_>, ToolFailure>>()?;
    let rows = fit_entries(
        rows,
        |_, position| Ok(definition_read(value.ledgers()[position].ledger())),
        |rows| {
            super::fits_tagged(
                budget,
                "status",
                "ledgers",
                &Directory {
                    guard: value.guard().clone(),
                    ledgers: rows,
                    next: next(rows.len())?,
                },
            )
        },
    )?;
    Ok(Directory {
        guard: value.guard().clone(),
        next: next(rows.len())?,
        ledgers: rows,
    })
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Table<
    D = Entry<ledger::LedgerDefinition>,
    P = Entry<Vec<ledger::ProgressCount>>,
    R = Vec<Entry<ledger::DefectView>>,
> {
    guard: ledger::WorkspaceGuard,
    ledger: ledger::LedgerRevisionPath,
    definition: D,
    rows: R,
    progress: P,
    next: Option<ReadLink>,
}

struct TableContext<'a> {
    value: &'a ledger::LedgerTable,
    query: &'a ledger::LedgerTableQuery,
    bytes: Budget,
    budget: &'a ResponseBudget,
}

impl TableContext<'_> {
    fn next(&self, delivered: usize) -> Result<Option<ReadLink>, ToolFailure> {
        if delivered == self.value.rows().len() && self.value.next().is_none() {
            return Ok(None);
        }
        let after = self
            .value
            .rows()
            .get(delivered - 1)
            .expect("positive delivered row page")
            .revision()
            .path()
            .code();
        let query = ledger::LedgerTableQuery::new(
            self.value.ledger().path().clone(),
            Some(
                ledger::LedgerTableCursor::new(
                    self.value.guard().clone(),
                    self.value.ledger().clone(),
                    after,
                )
                .map_err(ToolFailure::ledger)?,
            ),
            self.query.limit(),
        )
        .map_err(ToolFailure::ledger)?;
        Ok(Some(ReadLink::with_budget(
            Read::LedgerRows(query),
            self.bytes,
        )))
    }
    fn view<D, P, R>(
        &self,
        definition: D,
        progress: P,
        rows: R,
        delivered: usize,
    ) -> Result<Table<D, P, R>, ToolFailure> {
        Ok(Table {
            guard: self.value.guard().clone(),
            ledger: self.value.ledger().clone(),
            definition,
            rows,
            progress,
            next: self.next(delivered)?,
        })
    }
    fn row_read(&self, position: usize) -> ReadLink {
        let revision = self.value.rows()[position].revision();
        ReadLink::new(Read::Defect(ledger::DefectQuery::new(
            revision.path().clone(),
            Some(revision.revision()),
        )))
    }
    fn fits(
        &self,
        definition_deferred: bool,
        progress_deferred: bool,
        rows: &[Entry<&ledger::DefectView>],
    ) -> Result<bool, ToolFailure> {
        let definition = if definition_deferred {
            NavigationEntry::Deferred {
                deferred: definition_read(self.value.ledger()),
            }
        } else {
            NavigationEntry::Item(self.value.definition())
        };
        let progress = if progress_deferred {
            NavigationEntry::Deferred {
                deferred: progress_read(self.value.ledger(), self.value.guard())?,
            }
        } else {
            NavigationEntry::Item(self.value.progress())
        };
        super::fits_tagged(
            self.budget,
            "read",
            "ledger_rows",
            &self.view(definition, progress, rows, rows.len())?,
        )
    }
}

pub(in crate::tools) fn table(
    value: ledger::LedgerTable,
    query: &ledger::LedgerTableQuery,
    bytes: Budget,
    budget: &ResponseBudget,
) -> Result<Table, ToolFailure> {
    let context = TableContext {
        value: &value,
        query,
        bytes,
        budget,
    };
    // Borrow while measuring alternatives; clone only delivered inline values.
    let all_rows = value
        .rows()
        .iter()
        .map(NavigationEntry::Item)
        .collect::<Vec<Entry<_>>>();
    let first_marker = (!value.rows().is_empty()).then(|| NavigationEntry::Deferred {
        deferred: context.row_read(0),
    });
    for (defer_definition, defer_progress) in
        [(false, false), (false, true), (true, false), (true, true)]
    {
        let viable = context.fits(defer_definition, defer_progress, &all_rows)?
            || first_marker.is_some()
                && context.fits(defer_definition, defer_progress, first_marker.as_slice())?;
        if !viable {
            continue;
        }
        let rows = fit_entries(
            value.rows().iter().collect(),
            |_, position| Ok(context.row_read(position)),
            |rows| context.fits(defer_definition, defer_progress, rows),
        )?;
        let delivered = rows.len();
        let rows = rows
            .into_iter()
            .map(|entry| match entry {
                NavigationEntry::Item(value) => NavigationEntry::Item(value.clone()),
                NavigationEntry::Deferred { deferred } => NavigationEntry::Deferred { deferred },
            })
            .collect::<Vec<_>>();
        let definition = if defer_definition {
            NavigationEntry::Deferred {
                deferred: definition_read(value.ledger()),
            }
        } else {
            NavigationEntry::Item(value.definition().clone())
        };
        let progress = if defer_progress {
            NavigationEntry::Deferred {
                deferred: progress_read(value.ledger(), value.guard())?,
            }
        } else {
            NavigationEntry::Item(value.progress().to_vec())
        };
        return context.view(definition, progress, rows, delivered);
    }
    Err(crate::tools::budget::exhausted())
}

impl<P> LedgerStatus<P> {
    #[must_use]
    pub fn guard(&self) -> &ledger::WorkspaceGuard {
        &self.guard
    }
    #[must_use]
    pub fn ledger(&self) -> &ledger::LedgerRevisionPath {
        &self.ledger
    }
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }
    #[must_use]
    pub fn definition(&self) -> &ReadLink {
        &self.definition
    }
    #[must_use]
    pub fn progress(&self) -> &P {
        &self.progress
    }
}

impl LedgerRow {
    #[must_use]
    pub fn ledger(&self) -> &ledger::LedgerRevisionPath {
        &self.ledger
    }
    #[must_use]
    pub fn title(&self) -> &ledger::LedgerTitle {
        &self.title
    }
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }
    #[must_use]
    pub fn definition(&self) -> &ReadLink {
        &self.definition
    }
    #[must_use]
    pub fn read(&self) -> &ReadLink {
        &self.read
    }
}

impl<E> Directory<E> {
    #[must_use]
    pub fn guard(&self) -> &ledger::WorkspaceGuard {
        &self.guard
    }
    #[must_use]
    pub fn ledgers(&self) -> &E {
        &self.ledgers
    }
    #[must_use]
    pub fn next(&self) -> Option<&StatusLink> {
        self.next.as_ref()
    }
}

impl<D, P, R> Table<D, P, R> {
    #[must_use]
    pub fn guard(&self) -> &ledger::WorkspaceGuard {
        &self.guard
    }
    #[must_use]
    pub fn ledger(&self) -> &ledger::LedgerRevisionPath {
        &self.ledger
    }
    #[must_use]
    pub fn definition(&self) -> &D {
        &self.definition
    }
    #[must_use]
    pub fn rows(&self) -> &R {
        &self.rows
    }
    #[must_use]
    pub fn progress(&self) -> &P {
        &self.progress
    }
    #[must_use]
    pub fn next(&self) -> Option<&ReadLink> {
        self.next.as_ref()
    }
}
