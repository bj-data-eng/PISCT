mod bootstrap;
mod check_policy;
mod command_boundary;
mod commit_message;
mod dashboard;
mod dashboard_projection;
mod dashboard_transport;
mod database_family;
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
mod lifecycle;
mod mcp;
mod mcp_support;
mod path;
#[expect(
    dead_code,
    reason = "the planning-review model is introduced before lifecycle callers migrate in the next task"
)]
mod planning_review;
mod planning_store;
#[expect(
    dead_code,
    reason = "the bounded executor is introduced before its callers migrate in later cycle tasks"
)]
mod process;
mod prompt;
mod read_output;
mod renderer;
mod request_workspace;
mod review_status;
mod role;
mod runtime;
mod schema;
mod schema_migration;
mod search;
mod sha256;
mod shared_runtime;
mod store;
mod tool_registry;
mod transaction_boundary;
mod verification;

pub use mcp::{CoordinationService, CoordinationServiceOpenError};
pub use runtime::{
    CoordinationRuntime, CoordinationRuntimeConfig, CoordinationRuntimeOpenError,
    DEFAULT_DASHBOARD_ADDRESS, default_database_path,
};
pub use tool_registry::{ToolHelpView, ToolName, ToolNameParseError};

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
mod renderer_tests;
#[cfg(test)]
mod role_tests;
#[cfg(test)]
mod tests;
