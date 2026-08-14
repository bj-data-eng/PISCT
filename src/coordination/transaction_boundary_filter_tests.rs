#[tokio::test]
async fn sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation() {
    super::transaction_boundary::tests::verify_sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation().await;
}

#[test]
fn review_graph_mutations_use_their_dedicated_transaction_boundary() {
    assert_eq!(
        super::transaction_boundary::MutationClassification::LifecycleReviewGraphMutation
            .procedure(),
        super::transaction_boundary::MutationProcedure::PersistReviewGraph
    );
}

#[test]
fn cycle_materialization_uses_one_dedicated_immediate_transaction_boundary() {
    assert_eq!(
        super::transaction_boundary::MutationClassification::LifecycleCycleMaterialized.procedure(),
        super::transaction_boundary::MutationProcedure::MaterializeCycle
    );
}

#[test]
fn direct_reopen_uses_one_dedicated_immediate_transaction_boundary() {
    assert_eq!(
        super::transaction_boundary::MutationClassification::LifecycleDirectReopen.procedure(),
        super::transaction_boundary::MutationProcedure::PersistDirectReopen
    );
}
