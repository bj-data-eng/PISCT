#[tokio::test]
async fn role_tools_require_one_current_workspace() {
    crate::coordination::mcp::tests::workspace_admission::verify_role_tools_require_one_current_workspace().await;
}
