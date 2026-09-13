//! Typed, bounded ledger read assembly. This module cannot access mutation clients.

mod address;
mod budget;
#[cfg(test)]
mod filter_tests;
mod filtering;
#[path = "assembly/ledger.rs"]
mod ledger_view;
#[cfg(test)]
mod markdown_tests;
mod navigation;
#[cfg(test)]
mod tests;

use pisct_host::{Application, WorkspaceRead};
use pisct_ledger as ledger;
use tokio_util::sync::CancellationToken;

use crate::{
    DashboardError, ErrorKind,
    model::{ChoiceFilters, Link, Location, Snapshot},
};

pub(crate) use address::{address, fresh_location};
pub(crate) use budget::SourceLease;

pub(crate) struct Cache {
    pool: budget::Pool,
}

impl Cache {
    pub(crate) fn new(content_bytes: usize) -> Self {
        Self {
            pool: budget::Pool::new(content_bytes),
        }
    }

    /// A refresh gets a new bounded source lease and never reuses domain content.
    pub(crate) fn begin_snapshot(&mut self) {}

    fn reserve(&mut self, bytes: usize) -> Result<SourceLease, DashboardError> {
        self.pool.reserve(bytes)
    }
}

struct Session<'a> {
    reader: Option<WorkspaceRead>,
    cancellation: &'a CancellationToken,
    cache: &'a mut Cache,
    fresh: usize,
    snapshot: Snapshot,
    filters: ChoiceFilters,
}

impl Session<'_> {
    async fn ask(
        &mut self,
        request: &ledger::NavigationQuery,
    ) -> Result<ledger::NavigationResult, DashboardError> {
        if self.cancellation.is_cancelled() {
            return Err(DashboardError::message(
                ErrorKind::Inspection,
                "Read cancelled",
            ));
        }
        self.fresh(64)?;
        self.reader
            .as_mut()
            .ok_or_else(|| protocol("workspace read is absent"))?
            .navigate_ledger(request.clone())
            .map_err(|error| DashboardError::with_source(ErrorKind::Inspection, error))
    }

    fn fresh(&mut self, bytes: usize) -> Result<(), DashboardError> {
        self.fresh = self
            .fresh
            .checked_add(bytes)
            .filter(|total| *total <= self.cache.pool.limit())
            .ok_or_else(budget::exhausted)?;
        Ok(())
    }

    fn text(&mut self, bytes: usize) -> Result<(), DashboardError> {
        self.fresh(bytes)?;
        let lease = self.cache.reserve(bytes)?;
        self.snapshot
            .source_lease
            .get_or_insert_with(SourceLease::empty)
            .extend(lease);
        Ok(())
    }

    fn activity(
        &mut self,
        label: impl Into<String>,
        detail: impl Into<String>,
    ) -> Result<(), DashboardError> {
        let (label, detail) = (label.into(), detail.into());
        self.text(label.len() + detail.len())?;
        self.snapshot.activity.push((label, detail));
        Ok(())
    }

    fn link(&mut self, link: Link) -> Result<(), DashboardError> {
        self.text(link.label.len() + link.location.key().len())?;
        self.snapshot.links.push(link);
        Ok(())
    }
}

pub(crate) async fn load(
    application: &Application,
    location: &Location,
    cancellation: &CancellationToken,
    cache: &mut Cache,
) -> Result<Snapshot, DashboardError> {
    cache.begin_snapshot();
    let reader = match location {
        Location::Workspaces => None,
        Location::Workspace(workspace) | Location::Ledger { workspace, .. } => {
            let workspace = ledger::WorkspaceName::new(workspace).map_err(input_error)?;
            Some(
                application
                    .read_workspace(&workspace)
                    .await
                    .map_err(input_error)?,
            )
        }
    };
    let mut session = Session {
        reader,
        cancellation,
        cache,
        fresh: 0,
        snapshot: Snapshot::default(),
        filters: match location {
            Location::Ledger { filters, .. } => filters.clone(),
            _ => ChoiceFilters::default(),
        },
    };
    let result = async {
        navigation::registry(&mut session, application).await?;
        match location {
            Location::Workspaces => navigation::workspaces(&mut session),
            Location::Workspace(workspace) => navigation::workspace(&mut session, workspace).await,
            Location::Ledger {
                workspace, request, ..
            } => {
                navigation::ledger_directory(&mut session, workspace).await?;
                match session.ask(request).await? {
                    ledger::NavigationResult::Status(value) => {
                        ledger_view::status(&mut session, workspace, value).await
                    }
                    ledger::NavigationResult::Table(value) => {
                        ledger_view::table(&mut session, workspace, value).await
                    }
                    ledger::NavigationResult::Definition(value) => {
                        ledger_view::definition(&mut session, workspace, &value)
                    }
                    ledger::NavigationResult::Defect(value) => {
                        ledger_view::defect(&mut session, workspace, &value)
                    }
                    ledger::NavigationResult::Directory(_) => Err(protocol(
                        "ledger directory is only valid for workspace navigation",
                    )),
                    ledger::NavigationResult::Workspaces(_) => Err(protocol(
                        "workspace names are only valid for registry navigation",
                    )),
                }
            }
        }
    }
    .await;
    if let Some(reader) = session.reader.take() {
        reader
            .shutdown()
            .await
            .map_err(|error| DashboardError::with_source(ErrorKind::Shutdown, error))?;
    }
    result?;
    session.snapshot.source_bytes = session.fresh;
    Ok(session.snapshot)
}

fn protocol(message: impl Into<String>) -> DashboardError {
    DashboardError::message(ErrorKind::Inspection, message)
}

fn input_error(error: impl std::error::Error + Send + Sync + 'static) -> DashboardError {
    DashboardError::with_source(ErrorKind::Inspection, error)
}
