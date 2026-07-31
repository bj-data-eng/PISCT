#![forbid(unsafe_code)]

mod conformance;

#[test]
fn fast() {
    conformance::run_fast();
}

#[test]
fn p04_c01_t08_normal_production_boundary() {
    conformance::run_p04_c01_t08_normal_production_boundary();
}

#[test]
fn p04_c02_t01_raw_production_contract() {
    conformance::run_p04_c01_t08_normal_production_boundary();
}

#[test]
fn p04_c02_t02_checked_in_scenarios_are_strict_and_sorted() {
    conformance::test_checked_in_scenarios();
}

#[test]
fn p04_c02_t03_checked_in_scenarios_execute() {
    conformance::run_t03_checked_in_scenarios();
}

#[test]
fn p04_c02_t03_run_one_scenario() {
    conformance::run_t03_selected_scenario();
}

#[test]
fn p04_c02_t04_public_operation_catalog_is_closed() {
    conformance::run_t04_catalog_coverage();
}

#[test]
fn p04_c02_t05_stateful_boundaries_retain_cataloged_results() {
    conformance::run_t05_mutation_boundary_characterization();
}

#[test]
fn p04_c02_t05_every_stateful_decision_is_cataloged() {
    conformance::run_t05_stateful_decision_coverage();
}

#[test]
#[ignore = "run the documented comprehensive conformance tier"]
fn comprehensive() {
    conformance::run_comprehensive();
}

#[test]
#[ignore = "run the documented stress conformance tier"]
fn stress() {
    conformance::run_stress();
}
