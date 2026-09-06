//! Stale navigation restarts its exact scope without replaying an obsolete cursor.

use super::*;
use crate::tools::recovery::{InspectRequest, RecoveryContext, RecoveryInput};

fn status_fresh(value: &Status) -> Option<Status> {
    Some(match value {
        Status::Workspaces(query) => Status::Workspaces(query.fresh()),
        Status::Workspace(query) => Status::Workspace(Workspace {
            workspace: query.workspace.clone(),
            collection: query.collection,
            limit: query.limit,
            after: None,
        }),
        Status::Planning(query) => Status::Planning(planning_fresh(query)?),
        Status::Ledger(path) => Status::Ledger(path.clone()),
    })
}

fn planning_fresh(query: &core::StatusQuery) -> Option<core::StatusQuery> {
    core::StatusQuery::new(query.project().clone(), Some(query.scope()))
        .ok()?
        .with_source(query.source())
        .ok()?
        .with_collection(query.collection())
        .ok()
        .map(|fresh| fresh.with_limit(query.limit()))
}

impl RecoveryInput for NavigationRequest<Status> {
    fn recovery_context(&self) -> RecoveryContext {
        status_fresh(self.selector())
            .map(|selector| {
                RecoveryContext::inspect(InspectRequest::from(super::Input::Status(
                    NavigationRequest::new(selector).with_budget(self.budget_bytes()),
                )))
            })
            .unwrap_or_else(RecoveryContext::none)
    }
}

impl RecoveryInput for NavigationRequest<Read> {
    fn recovery_context(&self) -> RecoveryContext {
        let refresh = || -> Option<InspectRequest> {
            let selector = match self.selector() {
                Read::Document(query) => Read::Document(
                    core::DocumentReadQuery::new(
                        query.project().clone(),
                        query.selection(),
                        query.clause().cloned(),
                    )
                    .ok()?,
                ),
                Read::Candidate(query) => {
                    let mut fresh = core::CandidatePackageQuery::new(query.project().clone());
                    if let Some(candidate) = query.candidate() {
                        fresh = fresh.with_candidate(candidate).ok()?;
                    }
                    Read::Candidate(fresh)
                }
                Read::Role(query) => Read::Role(core::RoleContextQuery::new(
                    query.workspace().clone(),
                    query.attempt(),
                )),
                Read::RoleEvidence(query) => Read::RoleEvidence(core::RoleContextQuery::new(
                    query.workspace().clone(),
                    query.attempt(),
                )),
                Read::Execution(query) => {
                    Read::Execution(core::ExecutionContextQuery::new(query.reference().clone()))
                }
                Read::StatusEntry(query) => {
                    return Some(InspectRequest::from(super::Input::Status(
                        NavigationRequest::new(Status::Planning(planning_fresh(query.query())?))
                            .with_budget(self.budget_bytes()),
                    )));
                }
                Read::LedgerProgress(query) => {
                    return Some(InspectRequest::from(super::Input::Status(
                        NavigationRequest::new(Status::Ledger(query.ledger().clone()))
                            .with_budget(self.budget_bytes()),
                    )));
                }
                Read::LedgerDefinition(query) => Read::LedgerDefinition(query.clone()),
                Read::LedgerRows(query) => Read::LedgerRows(
                    ledger::LedgerTableQuery::new(query.ledger().clone(), None, query.limit())
                        .ok()?,
                ),
                Read::Defect(query) => Read::Defect(query.clone()),
                Read::Repository(query) => Read::Repository(query.clone()),
                Read::FileReference(query) => {
                    Read::Repository(core::RepositoryQuery::new(query.repository().clone()))
                }
                Read::Blob(query) => {
                    Read::Repository(core::RepositoryQuery::new(query.repository().clone()))
                }
            };
            Some(InspectRequest::from(super::Input::Read(
                NavigationRequest::new(selector).with_budget(self.budget_bytes()),
            )))
        };
        refresh()
            .map(RecoveryContext::inspect)
            .unwrap_or_else(RecoveryContext::none)
    }
}

impl RecoveryInput for NavigationRequest<Preview> {
    fn recovery_context(&self) -> RecoveryContext {
        let refresh = || -> Option<Preview> {
            Some(match self.selector() {
                Preview::Confirmation(query) => Preview::Confirmation(
                    core::ConfirmationContextQuery::new(query.project().clone(), query.candidate())
                        .ok()?,
                ),
                Preview::Repository(query) => Preview::Repository(query.clone()),
                Preview::PlanningPurge(query) => Preview::PlanningPurge(Box::new(
                    core::PlanningPurgeContextQuery::new(query.project().clone(), query.target())
                        .ok()?
                        .with_limit(query.limit()),
                )),
                Preview::LedgerPurge(target) => Preview::LedgerPurge(target.clone()),
            })
        };
        refresh()
            .map(|selector| {
                RecoveryContext::inspect(InspectRequest::from(super::Input::Preview(
                    NavigationRequest::new(selector).with_budget(self.budget_bytes()),
                )))
            })
            .unwrap_or_else(RecoveryContext::none)
    }
}
