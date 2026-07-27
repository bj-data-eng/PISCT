mod bootstrap;
mod check_policy;
mod command_boundary;
mod dashboard;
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
pub mod mcp;
mod path;
mod planning_store;
mod prompt;
mod read_output;
mod renderer;
pub mod role;
mod runtime;
mod schema;
mod search;
mod store;
mod verification;

pub use runtime::{
    DEFAULT_P02_DASHBOARD_ADDRESS, P02Runtime, P02RuntimeConfig, P02RuntimeOpenError,
    default_p02_database_path,
};

#[cfg(test)]
mod bootstrap_tests;
#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod git_tests;
#[cfg(test)]
mod renderer_tests;
#[cfg(test)]
mod role_tests;
#[cfg(test)]
mod tests;
