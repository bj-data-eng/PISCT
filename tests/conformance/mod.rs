mod client;
mod contract;
mod error;
mod fixture;
mod lifecycle;
mod process;
mod protocol;

pub(crate) use contract::{EXPECTED_RESOURCE_URI, validate_discovery};
pub(crate) use error::FailureClass;
pub(crate) use fixture::ScenarioFixture;
pub(crate) use lifecycle::{Action, LifecycleScenario, revision_paths};
pub(crate) use process::McpProcess;
pub(crate) use protocol::parse_protocol_line;
