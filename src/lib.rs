//! Local coordination runtime and compiled operation discovery for Surgeist agents.
//!
//! [`CoordinationRuntime`] owns the local MCP service and loopback dashboard used
//! by an installed agent process. [`CoordinationRuntimeConfig`] configures that
//! owner, while [`CoordinationService`] exposes read-only access to the service's
//! compiled operation registry. [`ToolName`] and [`ToolHelpView`] provide typed
//! discovery of the exact operations compiled into the service without opening
//! the database, binding the dashboard, or starting an MCP session.

#![forbid(unsafe_code)]

mod coordination;

pub use coordination::{
    CoordinationRuntime, CoordinationRuntimeConfig, CoordinationRuntimeOpenError,
    CoordinationService, CoordinationServiceOpenError, DEFAULT_DASHBOARD_ADDRESS,
    FinalIssueReadRequest as IssueReadRequest, FinalIssueReadResult as IssueReadResult,
    IssueActivityEventView, IssueActivityView, IssueAttributePredicateInput,
    IssueAttributeScalarInput, IssueCreateItemView, IssueCreateOperationInput, IssueCreateRequest,
    IssueCreateResult, IssueCreateRowInput, IssueLabelInput, IssueLabelView,
    IssueMutationGuardView, IssueMutationItemView, IssuePriorityInput, IssueReadNextView,
    IssueReferenceInput, IssueSearchRequest, IssueSearchSortInput, IssueStateInput,
    IssueUpdateActionInput, IssueUpdateOperationInput, IssueUpdateRequest, IssueUpdateResult,
    IssueUpdateRowInput, IssueView, ToolHelpView, ToolName, ToolNameParseError,
    default_database_path,
};
