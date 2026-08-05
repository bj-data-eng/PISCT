#![forbid(unsafe_code)]

mod conformance;

#[test]
fn fast() {
    conformance::run_fast();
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
