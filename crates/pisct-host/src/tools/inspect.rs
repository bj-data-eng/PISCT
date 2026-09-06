//! Read-only selectors. Domain owners establish context; this adapter only presents it.

use pisct_core as core;
use pisct_ledger as ledger;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::budget::{Budget, NavigationRequest, ResponseBudget};
use super::{ToolFailure, ToolHost, action::PromptView, registry::operation_tool};

pub(crate) mod ledger_pages;
pub(crate) mod planning;
pub(crate) mod purge_page;
mod recovery_input;
pub(crate) mod roles;
#[cfg(test)]
mod tests;

operation_tool! {
    Inspect, Input, Output<RECEIVED>("StatusResult<RECEIVED>: serde::Deserialize<'de>, ReadResult<RECEIVED>: serde::Deserialize<'de>, PreviewResult<RECEIVED>: serde::Deserialize<'de>"),
    "inspect", "Start with status. Read an exact document, assignment, or ledger page using read; preview never confirms a mutation. Accepted planning is the default, drafts are explicit. Start fresh status after replacing the server binary; navigation cursors are not cross-binary bookmarks.", pisct_mcp::ToolPolicy::READ_ONLY;
    Status => "status" (NavigationRequest<Status>) -> StatusResult<RECEIVED> = status [context],
    Read => "read" (NavigationRequest<Read>) -> ReadResult<RECEIVED> = read [context],
    Preview => "preview" (NavigationRequest<Preview>) -> PreviewResult<RECEIVED> = preview [context],
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Status {
    Workspaces(super::workspaces::Request),
    Workspace(Workspace),
    Planning(core::StatusQuery),
    Ledger(ledger::LedgerPath),
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    workspace: core::WorkspaceName,
    #[serde(default)]
    collection: WorkspaceCollection,
    #[serde(default)]
    limit: core::NavigationPageSize,
    #[serde(default)]
    after: Option<WorkspaceCursor>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum WorkspaceCollection {
    #[default]
    Projects,
    Ledgers,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "cursor",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum WorkspaceCursor {
    Projects(core::WorkspaceDirectoryCursor),
    Ledgers(ledger::LedgerDirectoryCursor),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[serde(bound(deserialize = "planning::Entries<RECEIVED>: Deserialize<'de>"))]
#[schemars(rename = "StatusResult")]
pub enum StatusResult<const RECEIVED: bool = false> {
    Workspaces(super::workspaces::Page),
    Projects(planning::ProjectPage),
    Ledgers(ledger_pages::Directory),
    Planning(Box<planning::PlanningStatus<planning::Entries<RECEIVED>>>),
    Ledger(ledger_pages::LedgerStatus),
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Read {
    Document(core::DocumentReadQuery),
    Candidate(core::CandidatePackageQuery),
    Role(core::RoleContextQuery),
    RoleEvidence(core::RoleContextQuery),
    Execution(core::ExecutionContextQuery),
    StatusEntry(planning::StatusEntryQuery),
    LedgerProgress(ledger_pages::ProgressRead),
    LedgerDefinition(ledger::LedgerQuery),
    LedgerRows(ledger::LedgerTableQuery),
    Defect(ledger::DefectQuery),
    Repository(core::RepositoryQuery),
    FileReference(core::RepositoryFileReferenceQuery),
    Blob(core::RepositoryBlobQuery),
}

/// Copy this selector to the read-only inspect tool.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request")]
pub enum ReadLink {
    #[serde(rename = "read")]
    Read(NavigationRequest<Read>),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[serde(bound(
    deserialize = "core::DocumentView<RECEIVED>: Deserialize<'de>, core::CandidatePackageView<RECEIVED>: Deserialize<'de>, roles::RoleInspection<RECEIVED>: Deserialize<'de>, roles::ExecutionInspectionView<RECEIVED>: Deserialize<'de>, core::RoleEvidenceView<RECEIVED>: Deserialize<'de>, planning::Entries<RECEIVED>: Deserialize<'de>, ledger::LedgerStatus<RECEIVED>: Deserialize<'de>"
))]
#[schemars(rename = "ReadResult")]
pub enum ReadResult<const RECEIVED: bool = false> {
    Document(Box<core::DocumentView<RECEIVED>>),
    Candidate(Box<core::CandidatePackageView<RECEIVED>>),
    Role(Box<roles::RoleInspection<RECEIVED>>),
    RoleEvidence(Box<core::RoleEvidenceView<RECEIVED>>),
    Execution(Box<roles::ExecutionInspectionView<RECEIVED>>),
    StatusEntry(Box<planning::PlanningStatus<planning::Entries<RECEIVED>>>),
    LedgerProgress(ledger::LedgerStatus<RECEIVED>),
    LedgerDefinition(ledger::LedgerView),
    LedgerRows(Box<ledger_pages::Table>),
    Defect(ledger::DefectView),
    Repository(core::RepositoryAttachment),
    FileReference(core::RepositoryFileReference),
    Blob(core::RepositoryBlobEvidence),
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Preview {
    Confirmation(core::ConfirmationContextQuery),
    Repository(core::RepositoryPreviewQuery),
    PlanningPurge(Box<core::PlanningPurgeContextQuery>),
    LedgerPurge(ledger::PurgeTarget),
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[serde(bound(deserialize = "core::ConfirmationContextView<RECEIVED>: Deserialize<'de>"))]
#[schemars(rename = "PreviewResult")]
pub enum PreviewResult<const RECEIVED: bool = false> {
    Confirmation(Box<core::ConfirmationContextView<RECEIVED>>),
    Repository(core::RepositoryChangePreview),
    PlanningPurge(Box<purge_page::Page>),
    LedgerPurge {
        impact: ledger::PurgePreview,
        owners: core::WorkspaceQuiescence,
    },
}

impl ReadLink {
    #[must_use]
    pub fn request(&self) -> Input {
        self.clone().into_request()
    }
    #[must_use]
    pub fn into_request(self) -> Input {
        let Self::Read(request) = self;
        Input::Read(request)
    }
    pub(super) fn new(selector: Read) -> Self {
        Self::Read(NavigationRequest::new(selector))
    }
    pub(super) fn with_budget(selector: Read, bytes: Budget) -> Self {
        Self::Read(NavigationRequest::new(selector).with_budget(bytes))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request")]
pub enum StatusLink {
    #[serde(rename = "status")]
    Status(NavigationRequest<Status>),
}
impl StatusLink {
    #[must_use]
    pub fn request(&self) -> Input {
        self.clone().into_request()
    }
    #[must_use]
    pub fn into_request(self) -> Input {
        let Self::Status(request) = self;
        Input::Status(request)
    }
    pub(super) fn new(selector: Status, bytes: Budget) -> Self {
        Self::Status(NavigationRequest::new(selector).with_budget(bytes))
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request")]
pub enum PreviewLink {
    #[serde(rename = "preview")]
    Preview(NavigationRequest<Preview>),
}
impl PreviewLink {
    #[must_use]
    pub fn request(&self) -> Input {
        self.clone().into_request()
    }
    #[must_use]
    pub fn into_request(self) -> Input {
        let Self::Preview(request) = self;
        Input::Preview(request)
    }
    fn new(selector: Preview, bytes: Budget) -> Self {
        Self::Preview(NavigationRequest::new(selector).with_budget(bytes))
    }
}
impl Workspace {
    #[must_use]
    pub fn for_projects(workspace: core::WorkspaceName) -> Self {
        Self {
            workspace,
            collection: WorkspaceCollection::Projects,
            limit: core::NavigationPageSize::default(),
            after: None,
        }
    }
    #[must_use]
    pub fn for_ledgers(workspace: core::WorkspaceName) -> Self {
        Self {
            workspace,
            collection: WorkspaceCollection::Ledgers,
            limit: core::NavigationPageSize::default(),
            after: None,
        }
    }
    #[must_use]
    pub fn with_limit(mut self, limit: core::NavigationPageSize) -> Self {
        self.limit = limit;
        self
    }
    #[must_use]
    pub fn workspace(&self) -> &core::WorkspaceName {
        &self.workspace
    }
    pub(super) fn projects(name: &str) -> Result<Self, ToolFailure> {
        Ok(Self {
            workspace: core::WorkspaceName::new(name).map_err(ToolFailure::core)?,
            collection: WorkspaceCollection::Projects,
            limit: core::NavigationPageSize::default(),
            after: None,
        })
    }
    pub(super) fn ledgers(name: &str) -> Result<Self, ToolFailure> {
        Ok(Self {
            workspace: core::WorkspaceName::new(name).map_err(ToolFailure::core)?,
            collection: WorkspaceCollection::Ledgers,
            limit: core::NavigationPageSize::default(),
            after: None,
        })
    }
}
pub(super) fn fits_tagged<T: Serialize>(
    budget: &ResponseBudget,
    op: &str,
    kind: &str,
    value: &T,
) -> Result<bool, ToolFailure> {
    #[derive(Serialize)]
    struct Tagged<'a, T> {
        kind: &'a str,
        value: &'a T,
    }
    budget.fits(op, &Tagged { kind, value })
}

async fn status(
    host: &ToolHost,
    request: NavigationRequest<Status>,
    context: &pisct_mcp::ToolContext,
) -> Result<StatusResult, ToolFailure> {
    let (request, bytes) = request.into_parts();
    let budget = ResponseBudget::new(bytes, context)?;
    match request {
        Status::Workspaces(query) => super::workspaces::read(host, query, bytes, &budget)
            .await
            .map(StatusResult::Workspaces),
        Status::Workspace(request) => workspace(host, request, bytes, &budget).await,
        Status::Planning(query) => {
            let core::NavigationResult::Status(value) = host
                .core
                .navigate(core::NavigationQuery::Status(query.clone()))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect planning status result"));
            };
            Ok(StatusResult::Planning(Box::new(planning::render(
                *value,
                &query,
                bytes,
                Some(&budget),
            )?)))
        }
        Status::Ledger(query) => {
            let ledger::NavigationResult::Status(value) = host
                .ledger
                .navigate(ledger::NavigationQuery::Status(query))
                .await
                .map_err(ToolFailure::ledger)?
            else {
                return Err(ToolFailure::internal("incorrect ledger status result"));
            };
            Ok(StatusResult::Ledger(ledger_pages::status(value, &budget)?))
        }
    }
}

async fn workspace(
    host: &ToolHost,
    request: Workspace,
    bytes: Budget,
    budget: &ResponseBudget,
) -> Result<StatusResult, ToolFailure> {
    match request.collection {
        WorkspaceCollection::Projects => {
            let mut query = core::WorkspaceDirectoryQuery::new(request.workspace.clone())
                .with_limit(request.limit);
            if let Some(after) = &request.after {
                let WorkspaceCursor::Projects(after) = after else {
                    return Err(ToolFailure::invalid(
                        "workspace cursor belongs to a different collection",
                    ));
                };
                query = query.continuing(after.clone()).map_err(ToolFailure::core)?;
            }
            let core::NavigationResult::Directory(value) = host
                .core
                .navigate(core::NavigationQuery::Directory(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect project directory result"));
            };
            Ok(StatusResult::Projects(planning::projects(
                *value, &request, bytes, budget,
            )?))
        }
        WorkspaceCollection::Ledgers => {
            let after = request
                .after
                .as_ref()
                .map(|after| match after {
                    WorkspaceCursor::Ledgers(after) => Ok(after.clone()),
                    _ => Err(ToolFailure::invalid(
                        "workspace cursor belongs to a different collection",
                    )),
                })
                .transpose()?;
            let query = ledger::LedgerDirectoryQuery::new(
                ledger::WorkspaceName::new(request.workspace.as_str())
                    .map_err(ToolFailure::ledger)?,
                after,
                ledger::NavigationPageSize::new(
                    u16::try_from(request.limit.get()).expect("bounded limit"),
                )
                .expect("shared navigation bounds"),
            )
            .map_err(ToolFailure::ledger)?;
            let ledger::NavigationResult::Directory(value) = host
                .ledger
                .navigate(ledger::NavigationQuery::Directory(query))
                .await
                .map_err(ToolFailure::ledger)?
            else {
                return Err(ToolFailure::internal("incorrect ledger directory result"));
            };
            Ok(StatusResult::Ledgers(ledger_pages::directory(
                value, &request, bytes, budget,
            )?))
        }
    }
}

macro_rules! navigation {
    ($host:expr, $owner:ident, $domain:ident, $variant:ident, $request:expr, $output:ident) => {{
        let $domain::NavigationResult::$variant(value) = $host
            .$owner
            .navigate($domain::NavigationQuery::$variant($request))
            .await
            .map_err(ToolFailure::$owner)?
        else {
            return Err(ToolFailure::internal("incorrect navigation result"));
        };
        Ok(ReadResult::$output(value))
    }};
}

async fn read(
    host: &ToolHost,
    request: NavigationRequest<Read>,
    context: &pisct_mcp::ToolContext,
) -> Result<ReadResult, ToolFailure> {
    let (request, bytes) = request.into_parts();
    match request {
        Read::Document(query) => navigation!(host, core, core, Document, query, Document),
        Read::Candidate(query) => {
            let project = query.project().clone();
            let core::NavigationResult::Candidate(value) = host
                .core
                .navigate(core::NavigationQuery::Candidate(query))
                .await
                .map_err(|error| ToolFailure::candidate_read(error, project))?
            else {
                return Err(ToolFailure::internal(
                    "incorrect candidate navigation result",
                ));
            };
            Ok(ReadResult::Candidate(value))
        }
        Read::Role(query) => {
            let core::NavigationResult::Role(value) = host
                .core
                .navigate(core::NavigationQuery::Role(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect role navigation result"));
            };
            Ok(ReadResult::Role(Box::new((*value).into())))
        }
        Read::RoleEvidence(query) => {
            navigation!(host, core, core, RoleEvidence, query, RoleEvidence)
        }
        Read::Execution(query) => {
            let core::NavigationResult::Execution(value) = host
                .core
                .navigate(core::NavigationQuery::Execution(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal(
                    "incorrect execution navigation result",
                ));
            };
            Ok(ReadResult::Execution(Box::new((*value).into())))
        }
        Read::LedgerDefinition(query) => {
            navigation!(host, ledger, ledger, Definition, query, LedgerDefinition)
        }
        Read::LedgerRows(query) => {
            let budget = ResponseBudget::new(bytes, context)?;
            let ledger::NavigationResult::Table(value) = host
                .ledger
                .navigate(ledger::NavigationQuery::Table(query.clone()))
                .await
                .map_err(ToolFailure::ledger)?
            else {
                return Err(ToolFailure::internal("incorrect ledger table read"));
            };
            Ok(ReadResult::LedgerRows(Box::new(ledger_pages::table(
                value, &query, bytes, &budget,
            )?)))
        }
        Read::LedgerProgress(query) => {
            let ledger::NavigationResult::Status(value) = host
                .ledger
                .navigate(ledger::NavigationQuery::Status(query.ledger().clone()))
                .await
                .map_err(ToolFailure::ledger)?
            else {
                return Err(ToolFailure::internal("incorrect ledger progress read"));
            };
            if value.guard() != query.guard() {
                return Err(ToolFailure::stale(
                    "ledger progress read uses a stale workspace guard",
                ));
            }
            Ok(ReadResult::LedgerProgress(value))
        }
        Read::StatusEntry(query) => {
            let query = query.into_query();
            let core::NavigationResult::Status(value) = host
                .core
                .navigate(core::NavigationQuery::Status(query.clone()))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect status entry read"));
            };
            Ok(ReadResult::StatusEntry(Box::new(planning::render(
                *value, &query, bytes, None,
            )?)))
        }
        Read::Defect(query) => navigation!(host, ledger, ledger, Defect, query, Defect),
        Read::Repository(query) => {
            let core::QueryResult::Repository(value) = host
                .core
                .query(core::Query::Repository(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect repository result"));
            };
            Ok(ReadResult::Repository(value))
        }
        Read::FileReference(query) => {
            let core::QueryResult::RepositoryFileReference(value) = host
                .core
                .query(core::Query::RepositoryFileReference(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect file reference result"));
            };
            Ok(ReadResult::FileReference(value))
        }
        Read::Blob(query) => {
            let core::QueryResult::RepositoryBlob(value) = host
                .core
                .query(core::Query::RepositoryBlob(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect blob result"));
            };
            Ok(ReadResult::Blob(value))
        }
    }
}

async fn preview(
    host: &ToolHost,
    request: NavigationRequest<Preview>,
    context: &pisct_mcp::ToolContext,
) -> Result<PreviewResult, ToolFailure> {
    let (request, bytes) = request.into_parts();
    let budget = ResponseBudget::new(bytes, context)?;
    let result = match request {
        Preview::Confirmation(query) => {
            let core::NavigationResult::Confirmation(value) = host
                .core
                .navigate(core::NavigationQuery::Confirmation(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect confirmation preview"));
            };
            PreviewResult::Confirmation(value)
        }
        Preview::Repository(query) => {
            let core::QueryResult::RepositoryPreview(value) = host
                .core
                .query(core::Query::RepositoryPreview(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect repository preview"));
            };
            PreviewResult::Repository(value)
        }
        Preview::PlanningPurge(query) => {
            let core::NavigationResult::PlanningPurge(value) = host
                .core
                .navigate(core::NavigationQuery::PlanningPurge((*query).clone()))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect planning purge context"));
            };
            PreviewResult::PlanningPurge(Box::new(purge_page::render(
                *value, &query, bytes, &budget,
            )?))
        }
        Preview::LedgerPurge(query) => {
            let workspace =
                core::WorkspaceName::new(query.workspace().as_str()).map_err(ToolFailure::core)?;
            let (impact, owners) = tokio::join!(
                host.ledger.query(ledger::Query::PurgePreview(query)),
                host.core.query(core::Query::WorkspaceQuiescence(
                    core::WorkspaceQuiescenceQuery::new(workspace)
                ))
            );
            let ledger::QueryResult::PurgePreview(impact) = impact.map_err(ToolFailure::ledger)?
            else {
                return Err(ToolFailure::internal("incorrect ledger purge preview"));
            };
            let core::QueryResult::WorkspaceQuiescence(owners) =
                owners.map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect quiescence preview"));
            };
            PreviewResult::LedgerPurge { impact, owners }
        }
    };
    if !budget.fits("preview", &result)? {
        return Err(super::budget::exhausted());
    }
    Ok(result)
}
