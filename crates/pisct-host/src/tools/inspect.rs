//! Read-only selectors. Domain owners establish context; this adapter only presents it.

use pisct_core as core;
use pisct_ledger as ledger;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{ToolFailure, ToolHost, action::PromptView, registry::operation_tool};

operation_tool! {
    Inspect, Input, Output,
    "inspect", "Start with status. Read an exact document, assignment, or ledger page using read; preview never confirms a mutation. Accepted planning is the default, drafts are explicit.", pisct_mcp::ToolPolicy::READ_ONLY;
    Status => "status" (Status) -> StatusResult = status,
    Read => "read" (Read) -> ReadResult = read,
    Preview => "preview" (Preview) -> PreviewResult = preview,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Status {
    Workspaces(super::workspaces::Request),
    Workspace(Workspace),
    Planning(core::StatusQuery),
    Ledger(ledger::LedgerPath),
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Workspace {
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

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub(super) enum StatusResult {
    Workspaces(super::workspaces::Page),
    Projects(Box<core::WorkspaceDirectoryPage>),
    Ledgers(ledger::LedgerDirectory),
    Planning(PlanningStatus),
    Ledger(ledger::LedgerStatus),
}

#[derive(Debug, Serialize, JsonSchema)]
pub(super) struct PlanningStatus {
    snapshot: core::ProjectSnapshot,
    scope: core::PlanningPath,
    title: Option<core::Heading>,
    source: core::ResolvedPlanningSource,
    entries: PlanningEntries,
    next: Option<core::NavigationCursor>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "entries", rename_all = "snake_case")]
enum PlanningEntries {
    Actions(Vec<Action>),
    Children(Vec<core::PlanningChild>),
    LiveOwners(Vec<core::LivePlanningOwner>),
    Relationships(Vec<core::PlanningRelationship>),
}

#[derive(Debug, Serialize, JsonSchema)]
struct Action {
    action: core::ActionKind,
    target: core::ActionTarget,
    blockers: Vec<core::LifecycleBlocker>,
    capability: Option<core::HostCapabilityId>,
    next: Option<Next>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request", rename_all = "snake_case")]
enum Next {
    CheckoutRole(core::CheckoutRole),
    AnswerAttestation {
        project: core::ProjectKey,
        epoch: core::ProjectEpoch,
        prompt: PromptView,
    },
}

impl TryFrom<core::StatusView> for PlanningStatus {
    type Error = ToolFailure;
    fn try_from(value: core::StatusView) -> Result<Self, ToolFailure> {
        let entries = match value.entries() {
            core::StatusEntries::Actions(values) => PlanningEntries::Actions(
                values
                    .iter()
                    .map(|offer| {
                        Ok(Action {
                            action: offer.action(),
                            target: offer.target(),
                            blockers: offer.blockers().to_vec(),
                            capability: offer.capability(),
                            next: offer
                                .next()
                                .map(|next| {
                                    Ok(match next {
                                        core::ReadyAction::Checkout(request) => {
                                            Next::CheckoutRole(request.clone())
                                        }
                                        core::ReadyAction::Attestation(offer) => {
                                            Next::AnswerAttestation {
                                                project: offer.project().clone(),
                                                epoch: offer.epoch(),
                                                prompt: PromptView::new(offer.prompt().clone())?,
                                            }
                                        }
                                    })
                                })
                                .transpose()?,
                        })
                    })
                    .collect::<Result<Vec<_>, ToolFailure>>()?,
            ),
            core::StatusEntries::Children(values) => PlanningEntries::Children(values.to_vec()),
            core::StatusEntries::LiveOwners(values) => PlanningEntries::LiveOwners(values.to_vec()),
            core::StatusEntries::Relationships(values) => {
                PlanningEntries::Relationships(values.to_vec())
            }
        };
        Ok(Self {
            snapshot: value.snapshot().clone(),
            scope: value.scope(),
            title: value.title().cloned(),
            source: value.source(),
            entries,
            next: value.next().cloned(),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Read {
    Document(core::DocumentReadQuery),
    Candidate(core::CandidatePackageQuery),
    Role(core::RoleContextQuery),
    Execution(core::ExecutionContextQuery),
    LedgerDefinition(ledger::LedgerQuery),
    LedgerRows(ledger::LedgerTableQuery),
    Defect(ledger::DefectQuery),
    Repository(core::RepositoryQuery),
    FileReference(core::RepositoryFileReferenceQuery),
    Blob(core::RepositoryBlobQuery),
}

/// Copy this selector to the read-only inspect tool.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "op", content = "request")]
pub(super) enum ReadLink {
    #[serde(rename = "read")]
    Read(Read),
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub(super) enum ReadResult {
    Document(Box<core::DocumentView>),
    Candidate(Box<core::CandidatePackageView>),
    Role(Box<core::RoleContextView>),
    Execution(Box<core::ExecutionContextView>),
    LedgerDefinition(ledger::LedgerView),
    LedgerRows(ledger::LedgerTable),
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
pub(super) enum Preview {
    Confirmation(core::ConfirmationContextQuery),
    Repository(core::RepositoryPreviewQuery),
    PlanningPurge(core::PlanningPurgeContextQuery),
    LedgerPurge(ledger::PurgeTarget),
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub(super) enum PreviewResult {
    Confirmation(Box<core::ConfirmationContextView>),
    Repository(core::RepositoryChangePreview),
    PlanningPurge(Box<core::PlanningPurgeContextView>),
    LedgerPurge {
        impact: ledger::PurgePreview,
        owners: core::WorkspaceQuiescence,
    },
}

async fn status(host: &ToolHost, request: Status) -> Result<StatusResult, ToolFailure> {
    match request {
        Status::Workspaces(query) => super::workspaces::read(host, query)
            .await
            .map(StatusResult::Workspaces),
        Status::Workspace(request) => workspace(host, request).await,
        Status::Planning(query) => {
            let core::NavigationResult::Status(value) = host
                .core
                .navigate(core::NavigationQuery::Status(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect planning status result"));
            };
            Ok(StatusResult::Planning((*value).try_into()?))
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
            Ok(StatusResult::Ledger(value))
        }
    }
}

async fn workspace(host: &ToolHost, request: Workspace) -> Result<StatusResult, ToolFailure> {
    match request.collection {
        WorkspaceCollection::Projects => {
            let mut query =
                core::WorkspaceDirectoryQuery::new(request.workspace).with_limit(request.limit);
            if let Some(after) = request.after {
                let WorkspaceCursor::Projects(after) = after else {
                    return Err(ToolFailure::invalid(
                        "workspace cursor belongs to a different collection",
                    ));
                };
                query = query.continuing(after).map_err(ToolFailure::core)?;
            }
            let core::NavigationResult::Directory(value) = host
                .core
                .navigate(core::NavigationQuery::Directory(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect project directory result"));
            };
            Ok(StatusResult::Projects(value))
        }
        WorkspaceCollection::Ledgers => {
            let after = request
                .after
                .map(|after| match after {
                    WorkspaceCursor::Ledgers(after) => Ok(after),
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
            Ok(StatusResult::Ledgers(value))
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

async fn read(host: &ToolHost, request: Read) -> Result<ReadResult, ToolFailure> {
    match request {
        Read::Document(query) => navigation!(host, core, core, Document, query, Document),
        Read::Candidate(query) => navigation!(host, core, core, Candidate, query, Candidate),
        Read::Role(query) => navigation!(host, core, core, Role, query, Role),
        Read::Execution(query) => navigation!(host, core, core, Execution, query, Execution),
        Read::LedgerDefinition(query) => {
            navigation!(host, ledger, ledger, Definition, query, LedgerDefinition)
        }
        Read::LedgerRows(query) => navigation!(host, ledger, ledger, Table, query, LedgerRows),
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

async fn preview(host: &ToolHost, request: Preview) -> Result<PreviewResult, ToolFailure> {
    match request {
        Preview::Confirmation(query) => {
            let core::NavigationResult::Confirmation(value) = host
                .core
                .navigate(core::NavigationQuery::Confirmation(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect confirmation preview"));
            };
            Ok(PreviewResult::Confirmation(value))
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
            Ok(PreviewResult::Repository(value))
        }
        Preview::PlanningPurge(query) => {
            let core::NavigationResult::PlanningPurge(value) = host
                .core
                .navigate(core::NavigationQuery::PlanningPurge(query))
                .await
                .map_err(ToolFailure::core)?
            else {
                return Err(ToolFailure::internal("incorrect planning purge preview"));
            };
            Ok(PreviewResult::PlanningPurge(value))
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
            // These are independently observed owners; confirmation rechecks inside the mutation gate.
            Ok(PreviewResult::LedgerPurge { impact, owners })
        }
    }
}
