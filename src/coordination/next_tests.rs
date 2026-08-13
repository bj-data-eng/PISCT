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
