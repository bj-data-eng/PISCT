#![expect(
    dead_code,
    reason = "focused conformance tiers share reusable transport and fixture helpers"
)]

mod client;
mod contract;
mod coverage;
mod coverage_registry;
mod deadline_transport;
mod direct_reopen_transport;
mod error;
mod fixture;
mod fixture_authority;
mod generated_lifecycle_runner;
mod lifecycle;
mod metrics;
mod process;
mod protocol;
mod reviewed_sequence_transport;
mod scenario_assertion;
mod scenario_capture;
mod scenario_loader;
mod scenario_model;
mod scenario_normalization;
mod scenario_report;
mod scenario_runner;
mod scenario_tiers;
mod scenarios;
mod selectable_multilevel_review_transport;
mod structured_planning_review_transport;

pub(crate) use contract::{EXPECTED_RESOURCE_URI, EXPECTED_TOOLS, validate_discovery};
pub(crate) use deadline_transport::run_deadline;
pub(crate) use error::FailureClass;
pub(crate) use fixture::ScenarioFixture;
pub(crate) use lifecycle::{Action, LifecycleScenario, revision_paths};
pub(crate) use process::McpProcess;
pub(crate) use protocol::parse_protocol_line;
pub(crate) use scenarios::{run_comprehensive, run_fast, run_stress};
