#![forbid(unsafe_code)]

mod conformance;

#[test]
fn fast() {
    conformance::run_fast();
}

#[test]
fn p04_c02_t02_checked_in_scenarios_are_strict_and_sorted() {
    conformance::test_checked_in_scenarios();
}

#[test]
fn p04_c02_t05_every_stateful_decision_is_cataloged() {
    conformance::validate_t05_stateful_decision_catalog();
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
