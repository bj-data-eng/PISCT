mod client;
mod contract;
mod coverage_registry;
mod error;
mod fixture;
mod generated_lifecycle_model;
#[cfg(test)]
mod generated_lifecycle_model_tests;
mod generated_lifecycle_templates;
#[cfg(test)]
mod generated_lifecycle_templates_tests;
mod lifecycle;
mod lifecycle_oracle;
#[cfg(test)]
mod lifecycle_oracle_tests;
mod metrics;
mod operation_catalog;
mod process;
mod protocol;
mod scenario_assertion;
mod scenario_capture;
mod scenario_loader;
mod scenario_model;
mod scenario_normalization;
mod scenario_observation;
#[cfg(test)]
mod scenario_parser_tests;
mod scenario_report;
mod scenario_runner;
mod scenario_tiers;
mod scenarios;
#[cfg(test)]
pub(crate) use scenario_loader::test_checked_in_scenarios;

pub(crate) use contract::{
    EXPECTED_RESOURCE_URI, EXPECTED_TOOLS, NormalCutoverCase, NormalCutoverOutcome,
    validate_discovery, validate_normal_cutover_coverage,
};
pub(crate) use error::FailureClass;
pub(crate) use fixture::ScenarioFixture;
pub(crate) use lifecycle::{Action, LifecycleScenario, revision_paths};
pub(crate) use process::McpProcess;
pub(crate) use protocol::parse_protocol_line;
pub(crate) use scenarios::{run_comprehensive, run_fast, run_stress};

pub(crate) fn validate_t05_stateful_decision_catalog() {
    operation_catalog::validate_t05_stateful_decision_catalog_impl();
}
