use super::dependency_topology_runner::{
    TopologyExpectationMutation, execute_reviewed_invalid_topology, execute_reviewed_replanning,
    execute_reviewed_resumption, execute_reviewed_topology,
    execute_topology_after_consuming_observation_for_test,
    execute_topology_with_actual_mutation_for_test,
    execute_topology_with_unbound_relation_for_test, execute_topology_without_observation_for_test,
};

#[test]
fn p04_c05_t06_res03_requires_private_precommit_receipt_closure() {
    let receipt = execute_reviewed_resumption()
        .expect("RES-03 requires one observed private interruption receipt");

    assert_eq!(receipt.case_id(), "RES-03");
    assert_eq!(receipt.operation(), "coordinator_publish");
    assert_eq!(receipt.result_class(), "retryable backend failure");
    assert_eq!(
        receipt.interruption_classification(),
        "lifecycle.planning_snapshot_proposed"
    );
    assert_eq!(receipt.interruption_point(), "before_commit");
    assert!(receipt.public_readback_unchanged());
    assert!(receipt.durable_state_unchanged());
    assert!(receipt.clean_retry_committed_once());
    assert_eq!(receipt.authoritative_receipt_count(), 1);
    assert_eq!(receipt.cleanup().spawned_processes, 1);
    assert_eq!(receipt.cleanup().live_processes, 0);
    assert!(!receipt.cleanup().pending_reaper);
    assert!(!receipt.cleanup().retained_fixture);
}

#[test]
fn p04_c05_t05_deferred_planning_review_return_accept_paths_are_absent() {
    let lifecycle = include_str!("../../src/coordination/lifecycle.rs");
    let mcp = include_str!("../../src/coordination/mcp.rs");

    for deferred_marker in [
        "transition_assignment_with_planning_review_decision",
        "return_planning_review_assignment_for_retry",
        "administrative planning-review return",
    ] {
        assert!(
            !lifecycle.contains(deferred_marker),
            "C05 retained deferred lifecycle behavior marked by {deferred_marker:?}"
        );
    }
    assert!(
        !mcp.contains("p04_c05_t05_admin_planning_review_return_is_atomic"),
        "C05 retained its administrative planning-review return test path"
    );
    assert!(
        lifecycle.contains("transition_planning_snapshot_review"),
        "pre-T05 planning-review transition behavior must remain available"
    );
}

#[test]
fn p04_c05_t05_replanning_rows_produce_one_real_authoritative_receipt_each() {
    let receipts = execute_reviewed_replanning()
        .expect("RPL-01 through RPL-03 require real stdio execution evidence");

    assert_eq!(receipts.len(), 3);
    assert_eq!(
        receipts
            .iter()
            .map(|receipt| receipt.case_id())
            .collect::<Vec<_>>(),
        ["RPL-01", "RPL-02", "RPL-03"]
    );
}

#[test]
fn p04_c05_t04_invalid_topology_rows_produce_one_real_authoritative_receipt_each() {
    let receipts = execute_reviewed_invalid_topology()
        .expect("NEG-01 through NEG-14 require real stdio execution evidence");

    assert_eq!(receipts.len(), 14);
    assert_eq!(
        receipts
            .iter()
            .map(|receipt| receipt.case_id())
            .collect::<Vec<_>>(),
        [
            "NEG-01", "NEG-02", "NEG-03", "NEG-04", "NEG-05", "NEG-06", "NEG-07", "NEG-08",
            "NEG-09", "NEG-10", "NEG-11", "NEG-12", "NEG-13", "NEG-14",
        ]
    );
}

fn assert_actual_mutation_rejected(mutation: TopologyExpectationMutation) {
    let error = match execute_topology_with_actual_mutation_for_test(mutation) {
        Err(error) => error,
        Ok(()) => panic!("{mutation:?} real stdio mutation did not fail before receipt commit"),
    };
    let rendered = format!("{error:?}");
    assert!(
        rendered.contains("Receipt") || rendered.contains("PublicReadback"),
        "{error:?}"
    );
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

#[test]
fn p04_c05_t03_first_transport_requires_installed_pending_observation_closure() {
    let evidence = execute_topology_without_observation_for_test()
        .expect("the real runner must reject fixture establishment without an observation closure");

    assert_eq!(
        evidence.phase,
        super::dependency_replanning_observation::ObservationClosurePhase::Vacant
    );
    assert!(evidence.committed_receipt.is_none());
    assert_eq!(evidence.tool_call_count, 0);
    assert!(evidence.adapter_sequence.is_empty());
    assert!(evidence.wire_sequence.is_empty());
    assert_eq!(evidence.spawned_processes, 0);
    assert_eq!(evidence.database_residue, 0);
}

#[test]
fn p04_c05_t03_consumed_observation_rejects_next_transport_before_client_send() {
    let evidence = execute_topology_after_consuming_observation_for_test()
        .expect("real runner must expose the closure-gated transport rejection");

    assert_eq!(
        evidence.phase,
        super::dependency_replanning_observation::ObservationClosurePhase::Consumed
    );
    assert!(evidence.committed_receipt.is_none());
    assert_eq!(evidence.tool_call_count, 0);
    assert!(evidence.adapter_sequence.is_empty());
    assert!(evidence.wire_sequence.is_empty());
    assert_eq!(evidence.spawned_processes, 0);
    assert_eq!(evidence.database_residue, 0);
}

#[test]
fn p04_c05_t03_baseline_git_binding_requires_later_assignment_basis_verification() {
    let error = execute_topology_with_actual_mutation_for_test(
        TopologyExpectationMutation::BaselineGitBasis,
    )
    .expect_err("mutated later assignment basis must not verify the baseline Git relation");

    assert!(format!("{error:?}").contains("relation GitHead expected"));
}

#[test]
fn p04_c05_t03_initial_git_source_cannot_fall_back_when_declared_member_is_missing() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::MissingInitialGitSource);
}

#[test]
fn p04_c05_t03_changed_initial_git_source_cannot_fall_back_to_valid_author_assignment() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::ChangedInitialGitSource);
}

#[test]
fn p04_c05_t03_intermediate_multi_edit_status_mutation_fails_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::IntermediateEditStatus);
}

#[test]
fn p04_c05_t03_wire_method_target_and_error_identity_mutations_fail_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::WireMethod);
    assert_actual_mutation_rejected(TopologyExpectationMutation::WireTarget);
    assert_actual_mutation_rejected(TopologyExpectationMutation::WireErrorIdentity);
}

#[test]
fn p04_c05_t03_snapshot_identity_mutations_fail_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::AcceptedSnapshotId);
    assert_actual_mutation_rejected(TopologyExpectationMutation::CandidateSnapshotId);
}

#[test]
fn p04_c05_t03_reservation_and_complete_gate_mutations_fail_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::ReservationStructure);
    assert_actual_mutation_rejected(TopologyExpectationMutation::PersistedGateStructure);
}

#[test]
fn p04_c05_t03_direct_and_recursive_git_mutations_fail_before_receipt_commit() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::DirectGitEvidence);
    assert_actual_mutation_rejected(TopologyExpectationMutation::RecursiveGitEvidence);
}

#[test]
fn p04_c05_t03_recursive_git_head_must_be_produced_by_its_selected_span() {
    assert_actual_mutation_rejected(TopologyExpectationMutation::RecursiveGitHeadNotProduced);
}

#[test]
fn p04_c05_t03_raw_status_requires_every_nullable_member() {
    for mutation in [
        TopologyExpectationMutation::OmittedScope,
        TopologyExpectationMutation::OmittedCursor,
        TopologyExpectationMutation::OmittedPlanningAccepted,
        TopologyExpectationMutation::OmittedPlanningCandidate,
        TopologyExpectationMutation::OmittedInterruptedStage,
        TopologyExpectationMutation::OmittedSelectedSnapshot,
        TopologyExpectationMutation::OmittedAssignment,
        TopologyExpectationMutation::OmittedReservation,
        TopologyExpectationMutation::OmittedPersistedGate,
        TopologyExpectationMutation::OmittedGeneratedOperation,
        TopologyExpectationMutation::OmittedPublication,
        TopologyExpectationMutation::OmittedOperationResultingCommit,
        TopologyExpectationMutation::OmittedOperationTarget,
        TopologyExpectationMutation::OmittedOperationFailure,
        TopologyExpectationMutation::OmittedOperationAttestationState,
    ] {
        assert_actual_mutation_rejected(mutation);
    }
}

#[test]
fn p04_c05_t03_raw_status_rejects_malformed_nullable_families() {
    for mutation in [
        TopologyExpectationMutation::MalformedPlanningBasis,
        TopologyExpectationMutation::MalformedAssignment,
        TopologyExpectationMutation::MalformedReservation,
        TopologyExpectationMutation::MalformedPersistedGate,
        TopologyExpectationMutation::MalformedGeneratedOperation,
        TopologyExpectationMutation::MalformedPublication,
    ] {
        assert_actual_mutation_rejected(mutation);
    }
}

#[test]
fn p04_c05_t03_unbound_relation_leaves_observation_receipt_uncommitted() {
    assert_eq!(
        execute_topology_with_unbound_relation_for_test()
            .expect("real runner must expose observation receipt state"),
        None
    );
}
