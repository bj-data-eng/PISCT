use super::dependency_topology_runner::{
    TopologyExpectationMutation, execute_reviewed_topology,
    prove_prepared_topology_expectation_rejects_for_test,
};

#[test]
fn p04_c05_t03_topology_rows_produce_one_real_authoritative_receipt_each() {
    let receipts = execute_reviewed_topology()
        .expect("TOP-01 through TOP-10 require real stdio execution evidence");

    assert_eq!(receipts.len(), 10);
    assert_eq!(
        receipts
            .iter()
            .map(|receipt| receipt.case_id())
            .collect::<Vec<_>>(),
        [
            "TOP-01", "TOP-02", "TOP-03", "TOP-04", "TOP-05", "TOP-06", "TOP-07", "TOP-08",
            "TOP-09", "TOP-10",
        ]
    );
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_lifecycle_stage() {
    prove_prepared_topology_expectation_rejects_for_test(TopologyExpectationMutation::Stage)
        .expect("a lifecycle stage copied after transport must not receive receipt credit");
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_review_state() {
    prove_prepared_topology_expectation_rejects_for_test(TopologyExpectationMutation::Review)
        .expect("a review state copied after transport must not receive receipt credit");
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_assignment_state() {
    prove_prepared_topology_expectation_rejects_for_test(TopologyExpectationMutation::Assignment)
        .expect("an assignment state copied after transport must not receive receipt credit");
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_planning_and_git_state() {
    prove_prepared_topology_expectation_rejects_for_test(TopologyExpectationMutation::PlanningGit)
        .expect("planning/Git fields copied after transport must not receive receipt credit");
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_result_envelope() {
    prove_prepared_topology_expectation_rejects_for_test(TopologyExpectationMutation::Result)
        .expect("a result envelope synthesized after transport must not receive receipt credit");
}

#[test]
fn p04_c05_t03_receipt_expectation_is_installed_before_topology_execution() {
    let source = include_str!("dependency_topology_runner.rs");
    let start = source.find("fn start(").expect("topology start phase");
    let prepare = source[start..]
        .find(".prepare_exact(")
        .map(|offset| start + offset)
        .expect("pre-transport receipt preparation");
    let execute = source
        .find("fn execute(mut self)")
        .expect("transport phase");
    let execute_body = &source[execute..source.find("fn oracle_edit(").expect("execute end")];

    assert!(
        prepare < execute,
        "receipt preparation moved after transport"
    );
    assert!(
        !execute_body.contains("program.result_operations()"),
        "observed result must come from public transport, not the authored expectation"
    );
}
