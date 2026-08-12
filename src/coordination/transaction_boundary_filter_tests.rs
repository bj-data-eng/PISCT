#[tokio::test]
async fn sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation() {
    super::transaction_boundary::tests::verify_sequence_edit_interruption_rolls_back_event_allocation_cursor_and_generation().await;
}
