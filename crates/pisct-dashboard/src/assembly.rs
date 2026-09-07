//! Typed, bounded read assembly. This module cannot access mutation clients.

mod address;
mod budget;
mod documents;
mod ledger;
mod navigation;
mod planning;
mod reads;
#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, sync::Arc};

use pisct_host::{Application, WorkspaceRead};
use tokio_util::sync::CancellationToken;

use crate::{
    DashboardError, ErrorKind,
    model::{Document, Location, Snapshot},
};

pub(crate) use address::address;
pub(crate) use address::fresh_location;
pub(crate) use budget::SourceLease;

/// Dashboard navigation carries the domain's own query, never a transport request.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "retained requests already live behind Arc<Request>; boxing core navigation would add a second allocation to every core read only to shrink short-lived stack values"
)]
pub(crate) enum Request {
    Core(pisct_core::NavigationQuery),
    Query(pisct_core::Query),
    Ledger(pisct_ledger::NavigationQuery),
}

enum Response {
    Core(pisct_core::NavigationResult),
    Query(pisct_core::QueryResult),
    Ledger(pisct_ledger::NavigationResult),
}

pub(crate) struct Cache {
    pool: budget::Pool,
    documents: BTreeMap<String, Arc<Document>>,
    epochs: BTreeMap<String, pisct_core::ProjectEpoch>,
}

impl Cache {
    pub(crate) fn new(content_bytes: usize) -> Self {
        Self {
            pool: budget::Pool::new(content_bytes),
            documents: BTreeMap::new(),
            epochs: BTreeMap::new(),
        }
    }

    /// Each refresh may observe a relocated or replaced database.
    pub(crate) fn begin_snapshot(&mut self) {
        self.documents.clear();
        self.epochs.clear();
    }

    fn epoch(&mut self, project: &pisct_core::ProjectKey, epoch: pisct_core::ProjectEpoch) {
        let key = format!("{}/{}", project.workspace(), project.project());
        if self
            .epochs
            .insert(key.clone(), epoch)
            .is_some_and(|old| old != epoch)
        {
            self.documents
                .retain(|address, _| !address.starts_with(&format!("{key}/")) && address != &key);
        }
    }

    fn reserve(&mut self, bytes: usize) -> Result<SourceLease, DashboardError> {
        loop {
            match self.pool.reserve(bytes) {
                Ok(lease) => return Ok(lease),
                Err(error) if self.documents.is_empty() => return Err(error),
                Err(_) => {
                    self.documents.pop_first();
                }
            }
        }
    }
}

struct Session<'a> {
    reader: Option<WorkspaceRead>,
    cancellation: &'a CancellationToken,
    cache: &'a mut Cache,
    fresh: usize,
    snapshot: Snapshot,
}

impl Session<'_> {
    async fn ask(&mut self, request: &Request) -> Result<Response, DashboardError> {
        if self.cancellation.is_cancelled() {
            return Err(DashboardError::message(
                ErrorKind::Inspection,
                "Read cancelled",
            ));
        }
        self.fresh(64)?;
        let reader = self
            .reader
            .as_mut()
            .ok_or_else(|| protocol("workspace read is absent"))?;
        match request {
            Request::Core(query) => reader.navigate_core(query.clone()).map(Response::Core),
            Request::Query(query) => reader.query_core(query.clone()).await.map(Response::Query),
            Request::Ledger(query) => reader.navigate_ledger(query.clone()).map(Response::Ledger),
        }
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

    fn link(&mut self, link: crate::model::Link) -> Result<(), DashboardError> {
        self.text(link.label.len() + link.location.key().len())?;
        self.snapshot.links.push(link);
        Ok(())
    }

    fn document(
        &mut self,
        key: Option<String>,
        mut document: Document,
    ) -> Result<Arc<Document>, DashboardError> {
        let bytes = documents::bytes(&document);
        self.fresh(bytes)?;
        if let Some(key) = &key
            && let Some(document) = self.cache.documents.get(key)
        {
            let document = Arc::clone(document);
            self.snapshot.documents.push(Arc::clone(&document));
            return Ok(document);
        }
        document.source_lease = Some(self.cache.reserve(bytes)?);
        let document = Arc::new(document);
        if let Some(key) = key {
            self.cache.documents.insert(key, Arc::clone(&document));
        }
        self.snapshot.documents.push(Arc::clone(&document));
        Ok(document)
    }
}

pub(crate) async fn load(
    application: &Application,
    location: &Location,
    cancellation: &CancellationToken,
    cache: &mut Cache,
) -> Result<Snapshot, DashboardError> {
    cache.begin_snapshot();
    let reader = if matches!(location, Location::Workspaces) {
        None
    } else {
        let workspace =
            pisct_core::WorkspaceName::new(location.workspace()).map_err(input_error)?;
        Some(
            application
                .read_workspace(&workspace)
                .await
                .map_err(input_error)?,
        )
    };
    let mut session = Session {
        reader,
        cancellation,
        cache,
        fresh: 0,
        snapshot: Snapshot::default(),
    };
    let result = async {
        match location {
            Location::Workspaces => navigation::workspaces(&mut session, application).await?,
            Location::Workspace(workspace) => {
                navigation::workspace(&mut session, workspace).await?
            }
            Location::Planning {
                workspace,
                path,
                source,
            } => planning::load(&mut session, workspace, path, *source).await?,
            Location::Read {
                workspace, request, ..
            } => reads::load(&mut session, workspace, request).await?,
            Location::Repository { workspace, name } => {
                let key = pisct_core::RepositoryKey::new(
                    pisct_core::WorkspaceName::new(workspace.as_str()).map_err(input_error)?,
                    pisct_core::RepositoryName::new(name.as_str()).map_err(input_error)?,
                );
                let request = Request::Query(pisct_core::Query::Repository(
                    pisct_core::RepositoryQuery::new(key),
                ));
                reads::load(&mut session, workspace, &request).await?;
            }
        }
        Ok::<(), DashboardError>(())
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
