use super::dependency_topology_runner::{
    TopologyExpectationMutation, execute_reviewed_topology,
    execute_topology_with_actual_mutation_for_test,
};

fn assert_actual_mutation_rejected(mutation: TopologyExpectationMutation) {
    let error = execute_topology_with_actual_mutation_for_test(mutation)
        .expect_err("mutated real stdio evidence must fail before receipt commit");
    assert!(format!("{error:?}").contains("Receipt"), "{error:?}");
}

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
    assert_actual_mutation_rejected(TopologyExpectationMutation::Stage);
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_review_state() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::Review);
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_assignment_state() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::Assignment);
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_planning_and_git_state() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::PlanningGit);
}

#[test]
fn p04_c05_t03_prepared_expectation_rejects_stable_wrong_result_envelope() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::Result);
}

#[test]
fn p04_c05_t03_actual_result_class_mutation_fails_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::ResultClass);
}

#[test]
fn p04_c05_t03_actual_result_operation_and_target_mutations_fail_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::ResultOperation);
    assert_actual_mutation_rejected(TopologyExpectationMutation::ResultTarget);
}

#[test]
fn p04_c05_t03_actual_generation_cursor_owner_and_revision_mutations_fail_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::Generation);
    assert_actual_mutation_rejected(TopologyExpectationMutation::Cursor);
    assert_actual_mutation_rejected(TopologyExpectationMutation::ReadbackOwner);
    assert_actual_mutation_rejected(TopologyExpectationMutation::LifecycleRevision);
}

#[test]
fn p04_c05_t03_actual_assignment_context_gate_git_and_cleanup_mutations_fail_before_receipt_commit()
{
    assert_actual_mutation_rejected(TopologyExpectationMutation::AssignmentContext);
    assert_actual_mutation_rejected(TopologyExpectationMutation::AssignmentGate);
    assert_actual_mutation_rejected(TopologyExpectationMutation::GitEvidence);
    assert_actual_mutation_rejected(TopologyExpectationMutation::Cleanup);
}
