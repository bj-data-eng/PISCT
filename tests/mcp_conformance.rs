#![forbid(unsafe_code)]

mod conformance;

#[test]
fn fast() {
    conformance::run_fast();
}

#[test]
fn p04_c01_t08_normal_cutover_coverage_is_complete() {
    conformance::assert_p04_c01_t08_normal_cutover_coverage();
}

#[test]
fn p04_c01_t08_normal_production_boundary() {
    conformance::run_p04_c01_t08_normal_production_boundary();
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
