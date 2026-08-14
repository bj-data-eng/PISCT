#![expect(
    dead_code,
    reason = "retained legacy conformance helpers remain available to comprehensive overlays"
)]

mod client;
mod contract;
mod dependency_replanning_observation;
mod dependency_replanning_program;
mod dependency_replanning_receipt;
mod dependency_topology_legacy_characterization;
mod dependency_topology_model;
mod dependency_topology_product_catalog;
mod dependency_topology_runner;
mod error;
mod fixture;
mod generated_lifecycle_compatibility;
mod generated_lifecycle_coverage;
mod generated_lifecycle_covering;
mod generated_lifecycle_model;
mod generated_lifecycle_observation;
mod generated_lifecycle_receipt;
mod generated_lifecycle_receipt_projection;
mod generated_lifecycle_runner;
mod generated_lifecycle_templates;
mod lifecycle;
mod lifecycle_oracle;
mod metrics;
mod process;
mod protocol;
mod reviewed_sequence_transport;
mod scenario_assertion;
mod scenario_capture;
mod scenario_loader;
mod scenario_model;
mod scenario_normalization;
mod scenario_observation;
mod scenario_report;
mod scenario_runner;
mod scenario_tiers;
mod scenarios;
mod selectable_multilevel_review_transport;
mod structured_planning_review_transport;
mod test_digest;

pub(crate) use contract::{EXPECTED_RESOURCE_URI, EXPECTED_TOOLS, validate_discovery};
pub(crate) use error::FailureClass;
pub(crate) use fixture::ScenarioFixture;
pub(crate) use lifecycle::{Action, LifecycleScenario, revision_paths};
pub(crate) use process::McpProcess;
pub(crate) use protocol::parse_protocol_line;
pub(crate) use scenarios::{run_comprehensive, run_fast, run_stress};
