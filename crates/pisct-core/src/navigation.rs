//! Output-only, snapshot-consistent navigation over the existing core owner.

use serde::{Deserialize, Serialize};

use crate::*;

mod directory;
mod evidence;
mod input;
mod preparation;
mod purge;
mod view;
mod workspaces;

pub use directory::*;
pub use evidence::*;
pub use input::*;
pub use preparation::*;
pub use purge::*;
pub use view::*;
pub use workspaces::*;

/// Ordered read operation serviced by the existing core mailbox.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum NavigationQuery {
    Workspaces(WorkspaceNamesNavigationQuery),
    Directory(WorkspaceDirectoryQuery),
    Status(StatusQuery),
    Document(DocumentReadQuery),
    Candidate(CandidatePackageQuery),
    Role(RoleContextQuery),
    RoleEvidence(RoleContextQuery),
    Execution(ExecutionContextQuery),
    Confirmation(ConfirmationContextQuery),
    PlanningPurge(PlanningPurgeContextQuery),
}

/// Readable projections. These are deliberately not persistence inputs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum NavigationResult {
    Workspaces(Box<WorkspaceNamesNavigationPage>),
    Directory(Box<WorkspaceDirectoryPage>),
    Status(Box<StatusView>),
    Document(Box<DocumentView>),
    Candidate(Box<CandidatePackageView>),
    Role(Box<RoleContextView>),
    RoleEvidence(Box<RoleEvidenceView>),
    Execution(Box<ExecutionContextView>),
    Confirmation(Box<ConfirmationContextView>),
    PlanningPurge(Box<PlanningPurgeContextView>),
}

fn invalid_navigation(message: &'static str) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Normalize, message)
}

fn validate_project_path(project: &ProjectKey, path: PlanningPath) -> Result<()> {
    if project.project() != path.project() {
        return Err(invalid_navigation(
            "navigation target crosses project boundaries",
        ));
    }
    Ok(())
}
