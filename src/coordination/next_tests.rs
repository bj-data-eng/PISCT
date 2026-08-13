#[tokio::test]
async fn inspect_returns_all_independent_tasks_and_ready_cycles() {
    crate::coordination::mcp::tests::coordinator_next::verify_inspect_returns_all_independent_tasks_and_ready_cycles().await;
}

#[tokio::test]
async fn inspect_is_no_write_and_never_silently_truncates() {
    crate::coordination::mcp::tests::coordinator_next::verify_inspect_is_no_write_and_never_silently_truncates().await;
}

#[tokio::test]
async fn checkout_revalidates_exact_affordance_before_reservation() {
    crate::coordination::mcp::tests::coordinator_next::verify_checkout_revalidates_exact_affordance_before_reservation().await;
}

#[tokio::test]
async fn checkout_exact_retry_returns_original_reserved_response_without_mutation() {
    crate::coordination::mcp::tests::coordinator_next::verify_checkout_exact_retry_returns_original_reserved_response_without_mutation().await;
}

#[tokio::test]
async fn checkout_exact_retries_preserve_resumed_and_returned_work_receipts() {
    crate::coordination::mcp::tests::coordinator_next::verify_checkout_exact_retries_preserve_resumed_and_returned_work_receipts().await;
}

#[tokio::test]
async fn checkout_receipt_survives_reopen_and_rejects_foreign_caller_collision() {
    crate::coordination::mcp::tests::coordinator_next::verify_checkout_receipt_survives_reopen_and_rejects_foreign_caller_collision().await;
}
