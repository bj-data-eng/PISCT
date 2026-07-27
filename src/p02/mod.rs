mod bootstrap;
mod check_policy;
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
mod schema;
mod search;
mod store;
mod verification;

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
