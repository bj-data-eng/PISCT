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

use pisct_host::inspection::{self, Outcome, Request, Response};

use crate::{
    DashboardError, ErrorKind,
    model::{Document, Location, Snapshot},
};

pub(crate) use address::address;
pub(crate) use address::fresh_location;
pub(crate) use budget::SourceLease;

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

    /// A replacement server may reuse purged addresses; no cache crosses it.
    pub(crate) fn begin_connection(&mut self) {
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
    client: &'a inspection::Client,
    cancellation: &'a pisct_mcp::Shutdown,
    cache: &'a mut Cache,
    fresh: usize,
    snapshot: Snapshot,
}

impl Session<'_> {
    async fn ask_read(
        &mut self,
        request: &Request,
        workspace: &str,
    ) -> Result<inspection::ReadResult, DashboardError> {
        nested_read_result(request, self.ask(request).await?, workspace)
    }
    async fn ask(&mut self, request: &Request) -> Result<Response, DashboardError> {
        // Nonzero envelope accounting bounds even empty-page responses.
        self.fresh(64)?;
        match self
            .client
            .inspect(request, self.cancellation)
            .await
            .map_err(|error| DashboardError::with_source(ErrorKind::Protocol, error))?
        {
            Outcome::Success(response) => Ok(response),
            Outcome::Failure(failure) => Err(DashboardError::message(
                ErrorKind::Inspection,
                format!("{:?}: {}", failure.kind(), failure.message()),
            )),
        }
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
    client: &inspection::Client,
    location: &Location,
    cancellation: &pisct_mcp::Shutdown,
    cache: &mut Cache,
) -> Result<Snapshot, DashboardError> {
    let mut session = Session {
        client,
        cancellation,
        cache,
        fresh: 0,
        snapshot: Snapshot::default(),
    };
    match location {
        Location::Workspaces => navigation::workspaces(&mut session).await?,
        Location::Workspace(workspace) => navigation::workspace(&mut session, workspace).await?,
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
            let request = Request::repository(pisct_core::RepositoryQuery::new(key));
            reads::load(&mut session, workspace, &request).await?;
        }
    }
    session.snapshot.source_bytes = session.fresh;
    Ok(session.snapshot)
}

fn protocol(message: impl Into<String>) -> DashboardError {
    DashboardError::message(ErrorKind::Protocol, message)
}
fn read_result(response: Response) -> Result<inspection::ReadResult, DashboardError> {
    match response {
        Response::Read(result) => Ok(*result),
        _ => Err(protocol("read selector returned a non-read result")),
    }
}
fn nested_read_result(
    request: &Request,
    response: Response,
    workspace: &str,
) -> Result<inspection::ReadResult, DashboardError> {
    let response = read_result(response)?;
    reads::validate_response(request, &response, workspace)?;
    Ok(response)
}
fn status_result(response: Response) -> Result<inspection::StatusResult, DashboardError> {
    match response {
        Response::Status(result) => Ok(*result),
        _ => Err(protocol("status selector returned a non-status result")),
    }
}
fn input_error(error: impl std::error::Error + Send + Sync + 'static) -> DashboardError {
    DashboardError::with_source(ErrorKind::Inspection, error)
}

#[cfg(test)]
mod nested_read_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn boundary_exact_read_rejects_a_typed_wrong_row_revision() {
        let Location::Read { request, .. } = address("alpha/L01/D01/V01", "").unwrap() else {
            panic!("exact typed row selector");
        };
        let response:Response=serde_json::from_value(json!({"op":"read","value":{"kind":"defect","value":{
            "revision":{"path":{"ledger":{"workspace":"alpha","path":"L01"},"path":"D01"},"revision":2},"row":[]
        }}})).unwrap();
        assert!(nested_read_result(&request, response, "alpha").is_err());
    }
    #[test]
    fn boundary_exact_read_accepts_only_the_requested_row_revision() {
        let Location::Read { request, .. } = address("alpha/L01/D01/V01", "").unwrap() else {
            panic!("exact typed row selector");
        };
        let response:Response=serde_json::from_value(json!({"op":"read","value":{"kind":"defect","value":{
            "revision":{"path":{"ledger":{"workspace":"alpha","path":"L01"},"path":"D01"},"revision":1},"row":[]
        }}})).unwrap();
        assert!(nested_read_result(&request, response, "alpha").is_ok());
    }
}
