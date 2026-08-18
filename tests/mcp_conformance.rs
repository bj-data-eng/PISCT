#![forbid(unsafe_code)]

#[expect(
    dead_code,
    unused_imports,
    reason = "the conformance target embeds the private store only to rebuild its raw fixture projections"
)]
#[path = "../src/coordination/mod.rs"]
mod coordination;

pub use coordination::{CoordinationRuntime, CoordinationService, ToolName};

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
