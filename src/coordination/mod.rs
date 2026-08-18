mod bootstrap;
mod check_policy;
mod command_boundary;
mod commit_message;
#[expect(
    dead_code,
    reason = "the concise grammar owner precedes its document and evidence consumers in later cycle tasks"
)]
mod concise_output;
#[expect(
    dead_code,
    reason = "the closed control models precede their route, lifecycle, and persistence consumers in later C05 tasks"
)]
mod control_contracts;
mod dashboard;
mod dashboard_projection;
mod dashboard_transport;
mod database_family;
mod direct_reopen_storage;
#[cfg(test)]
mod direct_reopen_tests;
mod document;
mod domain;
mod drift;
mod git_adapter;
mod git_journal;
mod git_operation;
mod git_publication;
mod git_span;
mod git_status;
mod git_store;
mod issue_mutation;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the concise issue search service precedes its public MCP route in the later issue routing task"
    )
)]
mod issue_status;
mod issue_storage;
#[expect(
    dead_code,
    reason = "issue read contracts are introduced before their reader and MCP routing in later cycle tasks"
)]
mod issues;
mod lifecycle;
mod mcp;
mod mcp_support;
#[cfg(test)]
mod next_tests;
#[expect(
    dead_code,
    reason = "parent reauthoring contracts precede their lifecycle and persistence consumers in later cycle tasks"
)]
mod parent_reauthoring;
#[expect(
    dead_code,
    reason = "the v8 parent-session catalog is removed before T03 replaces its remaining live-call compile coupling"
)]
mod parent_reauthoring_storage;
mod path;
mod planning_review;
mod planning_store;
#[expect(
    dead_code,
    reason = "the bounded executor is introduced before its callers migrate in later cycle tasks"
)]
mod process;
mod prompt;
#[cfg(test)]
mod prompt_tests;
mod protocol_transport;
mod read_output;
#[cfg(test)]
mod read_output_tests;
mod renderer;
#[expect(
    dead_code,
    reason = "direct reopen contracts precede their lifecycle, persistence, and route consumers in later C06 tasks"
)]
mod reopen_contracts;
mod request_workspace;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the persisted review graph precedes its lifecycle eligibility consumer in P09-C05-T03"
    )
)]
mod review_graph;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the private review graph store precedes its lifecycle mutation consumer in P09-C05-T03"
    )
)]
mod review_graph_storage;
mod review_status;
mod role;
mod runtime;
mod schema;
mod search;
#[expect(
    dead_code,
    reason = "sequence graph contracts precede persistence and routed mutation in later cycle tasks"
)]
mod sequence;
mod sequence_materialization;
#[cfg(test)]
mod sequence_replay;
mod sequence_storage;
mod sha256;
mod shared_runtime;
mod status;
#[cfg(test)]
mod status_tests;
mod store;
mod tool_registry;
mod transaction_boundary;
mod verification;
#[cfg(test)]
mod verification_tests;
#[cfg(test)]
mod workspace_admission;

pub use mcp::{CoordinationService, CoordinationServiceOpenError};
pub use role::issue_contract::{
    IssueActivityEventView, IssueActivityView, IssueAttributePredicateInput,
    IssueAttributeScalarInput, IssueCreateItemView, IssueCreateOperationInput, IssueCreateRequest,
    IssueCreateResult, IssueCreateRowInput, IssueLabelInput, IssueLabelView,
    IssueMutationGuardView, IssueMutationItemView, IssueReadNextView,
    IssueReadRequest as FinalIssueReadRequest, IssueReadResult as FinalIssueReadResult,
    IssueReferenceInput, IssueSearchRequest, IssueSearchSortInput, IssueUpdateActionInput,
    IssueUpdateOperationInput, IssueUpdateRequest, IssueUpdateResult, IssueUpdateRowInput,
    IssueView,
};
pub use role::{IssuePriorityInput, IssueStateInput};
pub use runtime::{
    CoordinationRuntime, CoordinationRuntimeConfig, CoordinationRuntimeOpenError,
    DEFAULT_DASHBOARD_ADDRESS, default_database_path,
};
pub use tool_registry::{ToolHelpView, ToolName, ToolNameParseError};

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn rebuild_conformance_projections(
    database_path: &std::path::Path,
) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("projection rebuild runtime failed: {error}"))?;
    runtime.block_on(async {
        let store = store::CoordinationStore::open_isolated(database_path)
            .await
            .map_err(|error| format!("projection rebuild open failed: {error}"))?;
        store
            .rebuild_projections()
            .await
            .map_err(|error| format!("projection rebuild failed: {error}"))
    })
}

#[cfg(test)]
mod bootstrap_tests;
#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod git_generated_operation_tests;
#[cfg(test)]
mod git_publication_tests;
#[cfg(test)]
mod git_tests;
#[cfg(test)]
mod issue_tests;
#[cfg(test)]
#[path = "mcp_filter_tests.rs"]
mod mcp_tests;
// P09-C06-T02 removes the P08 parent-session authority. Its superseded
// behavior tests remain as historical source until the direct transition
// lands in T03, but they are no longer part of the executable catalog suite.
#[cfg(test)]
mod planning_review_replay_tests;
#[cfg(test)]
mod renderer_tests;
#[cfg(test)]
mod reopen_replay;
#[cfg(test)]
mod review_graph_replay;
#[cfg(test)]
mod review_graph_tests;
#[cfg(test)]
mod role_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "transaction_boundary_filter_tests.rs"]
mod transaction_boundary_tests;
