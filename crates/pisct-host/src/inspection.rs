//! Typed, read-only access to the host's existing `inspect` tool.
//!
//! The server operation declaration owns requests and response shapes. Domain
//! owners supply separate received phases of their output-only views; receiving
//! JSON never constructs an authority-produced snapshot. Returned links preserve
//! their exact guards and become requests without JSON reconstruction.
//!
//! This client cannot call a mutation tool. It neither discovers a runtime nor
//! opens a database: its caller supplies the established MCP connection.

pub use crate::generation::GenerationPreparation;
pub use crate::tools::action::PromptView;
pub use crate::tools::budget::{Budget, NavigationEntry, NavigationRequest};
pub use crate::tools::error::{FailureDomain, FailureKind, ToolFailure as Failure};
pub use crate::tools::inspect::ledger_pages::{
    Directory as LedgerDirectory, LedgerRow, LedgerStatus, ProgressRead, Table as LedgerTable,
};
pub use crate::tools::inspect::planning::{
    Action, Answers, AttestationCall, CheckoutCall, Child, LifecyclePreparation, Next, Owner,
    ProjectPage, ProjectRow, ReviewSummary, Selectors, Snapshot, StatusEntryQuery,
};
pub use crate::tools::inspect::purge_page::{Impact as PurgeImpact, Page as PurgePage};
pub use crate::tools::inspect::{
    Input as Request, Preview, PreviewLink, Read, ReadLink, Status, StatusLink, Workspace,
};
pub use crate::tools::recovery::{InspectRequest as RecoveryRequest, Recovery};
pub use crate::tools::workspaces::{
    Entry as WorkspaceEntry, Page as WorkspacePage, Request as Workspaces,
};

/// Received response; the default server-produced phase is not deserializable.
pub type Response = crate::tools::inspect::Output<true>;
pub type StatusResult = crate::tools::inspect::StatusResult<true>;
pub type ReadResult = crate::tools::inspect::ReadResult<true>;
pub type RoleInspection = crate::tools::inspect::roles::RoleInspection<true>;
pub type ExecutionInspectionView = crate::tools::inspect::roles::ExecutionInspectionView<true>;
pub type PreviewResult = crate::tools::inspect::PreviewResult<true>;
pub type Entries = crate::tools::inspect::planning::Entries<true>;
pub type PlanningStatus = crate::tools::inspect::planning::PlanningStatus<Entries>;
/// Structured host failures are distinct from transport/protocol failures.
pub type Outcome = pisct_mcp::ClientResult<Response, Failure>;

/// A consumed protocol connection exposing only read-only inspection.
pub struct Client {
    protocol: pisct_mcp::Client,
}

impl Client {
    #[must_use]
    pub const fn new(protocol: pisct_mcp::Client) -> Self {
        Self { protocol }
    }

    pub async fn inspect(
        &self,
        request: &Request,
        cancellation: &pisct_mcp::Shutdown,
    ) -> Result<Outcome, pisct_mcp::ClientError> {
        self.protocol
            .call_typed("inspect", request, cancellation)
            .await
    }

    /// Close request admission and await the connection's owned cleanup.
    pub async fn shutdown(&self) -> Result<pisct_mcp::ServeExit, pisct_mcp::ClientError> {
        self.protocol.shutdown().await
    }
}

impl Request {
    #[must_use]
    pub fn status(selector: Status) -> Self {
        Self::Status(NavigationRequest::new(selector))
    }
    #[must_use]
    pub fn read(selector: Read) -> Self {
        Self::Read(NavigationRequest::new(selector))
    }
    #[must_use]
    pub fn preview(selector: Preview) -> Self {
        Self::Preview(NavigationRequest::new(selector))
    }
    #[must_use]
    pub fn workspaces() -> Self {
        Self::status(Status::Workspaces(Workspaces::default()))
    }
    #[must_use]
    pub fn projects(workspace: pisct_core::WorkspaceName) -> Self {
        Self::status(Status::Workspace(Workspace::for_projects(workspace)))
    }
    #[must_use]
    pub fn ledgers(workspace: pisct_core::WorkspaceName) -> Self {
        Self::status(Status::Workspace(Workspace::for_ledgers(workspace)))
    }
    #[must_use]
    pub fn planning(query: pisct_core::StatusQuery) -> Self {
        Self::status(Status::Planning(query))
    }
    #[must_use]
    pub fn document(query: pisct_core::DocumentReadQuery) -> Self {
        Self::read(Read::Document(query))
    }
    #[must_use]
    pub fn candidate(query: pisct_core::CandidatePackageQuery) -> Self {
        Self::read(Read::Candidate(query))
    }
    #[must_use]
    pub fn role(query: pisct_core::RoleContextQuery) -> Self {
        Self::read(Read::Role(query))
    }
    #[must_use]
    pub fn role_evidence(query: pisct_core::RoleContextQuery) -> Self {
        Self::read(Read::RoleEvidence(query))
    }
    #[must_use]
    pub fn repository(query: pisct_core::RepositoryQuery) -> Self {
        Self::read(Read::Repository(query))
    }
    #[must_use]
    pub fn ledger(ledger: pisct_ledger::LedgerPath) -> Self {
        Self::status(Status::Ledger(ledger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schemars::JsonSchema;

    #[test]
    fn received_phase_preserves_the_complete_served_response_schema() {
        let produced = schemars::schema_for!(crate::tools::inspect::Output);
        let received = schemars::schema_for!(Response);
        assert_eq!(produced, received);
        assert_eq!(<pisct_core::DocumentView>::schema_name(), "DocumentView");
        assert_eq!(
            <pisct_core::RoleContextView>::schema_name(),
            "RoleContextView"
        );
        assert_eq!(
            <pisct_core::PlanningReviewPackageView>::schema_name(),
            "PlanningReviewPackageView"
        );
        assert_eq!(<pisct_ledger::LedgerStatus>::schema_name(), "LedgerStatus");
    }

    #[test]
    fn recovery_wrapper_uses_the_operation_declarations_unchanged_wire_shape() {
        let request = Request::workspaces();
        let expected = serde_json::to_value(&request).unwrap();
        let recovery = RecoveryRequest::from(request);
        assert_eq!(serde_json::to_value(&recovery).unwrap(), expected);
        assert_eq!(
            serde_json::to_value(recovery.into_request()).unwrap(),
            expected
        );
    }
}
