mod client;
mod contract;
mod error;
mod fixture;
mod lifecycle;
mod metrics;
mod process;
mod protocol;
mod scenarios;

pub(crate) use contract::{EXPECTED_RESOURCE_URI, EXPECTED_TOOLS, validate_discovery};
pub(crate) use error::FailureClass;
pub(crate) use fixture::ScenarioFixture;
pub(crate) use lifecycle::{Action, LifecycleScenario, revision_paths};
pub(crate) use process::McpProcess;
pub(crate) use protocol::parse_protocol_line;
pub(crate) use scenarios::{run_comprehensive, run_fast, run_stress};
