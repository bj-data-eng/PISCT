mod client;
mod contract;
mod coverage_registry;
mod error;
mod fixture;
mod lifecycle;
mod metrics;
mod operation_catalog;
mod process;
mod protocol;
mod scenario_assertion;
mod scenario_capture;
mod scenario_loader;
mod scenario_model;
mod scenario_normalization;
#[cfg(test)]
mod scenario_parser_tests;
mod scenario_report;
mod scenario_runner;
#[cfg(test)]
mod scenario_runner_tests;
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
pub(crate) use operation_catalog::{
    run_t04_catalog_coverage, run_t05_mutation_boundary_characterization,
    run_t05_stateful_decision_coverage,
};
pub(crate) use process::McpProcess;
pub(crate) use protocol::parse_protocol_line;
pub(crate) use scenario_runner::{
    run_t03_checked_in_scenarios, run_t03_fast_checked_in_scenarios, run_t03_selected_scenario,
};
pub(crate) use scenarios::{
    run_comprehensive, run_fast, run_p04_c01_t08_normal_production_boundary, run_stress,
};
