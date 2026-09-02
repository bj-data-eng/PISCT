mod support;

use std::{thread, time::Duration};

use pisct_ledger::{
    ApplyLedgerBatch, Cell, CellValue, Column, ColumnKey, ColumnLabel, ColumnType, Command,
    CommandResult, CreateLedger, DefectMutation, DefectRow, LedgerDefinition, LedgerSchema,
    LedgerTitle, QueryResult, WorkspaceGuard, WorkspaceName, WorkspaceRevision,
};
use serde_json::json;

use support::{HostProcess, domain_value, ledger_input};

fn definition() -> LedgerDefinition {
    LedgerDefinition::new(
        LedgerTitle::new("Cancellation inventory").expect("title"),
        LedgerSchema::new(vec![Column::new(
            ColumnKey::new("detail").expect("column key"),
            ColumnLabel::new("Detail").expect("column label"),
            ColumnType::Text,
            true,
        )])
        .expect("schema"),
    )
}

#[test]
fn cancelled_mcp_waiter_emits_no_response_but_admitted_batch_reconciles() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let workspace = WorkspaceName::new("cancel-host").expect("workspace");
    let mut host = HostProcess::spawn(&state);

    let create = Command::CreateLedger(CreateLedger::new(
        WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::ABSENT),
        definition(),
    ));
    let created = host.call(
        "ledger",
        json!({"action": "create", "request": ledger_input(&create)}),
    );
    let CommandResult::LedgerCreated { ledger, guard } =
        serde_json::from_value(domain_value(&created)).expect("create result")
    else {
        panic!("unexpected create result");
    };

    let key = ColumnKey::new("detail").expect("column key");
    let mutations = (0..388)
        .map(|index| DefectMutation::Create {
            row: DefectRow::new(vec![Cell::new(
                key.clone(),
                CellValue::Text(format!("row-{index:03}-{}", "x".repeat(30 * 1024))),
            )])
            .expect("row"),
        })
        .collect();
    let batch = Command::ApplyLedgerBatch(
        ApplyLedgerBatch::new(guard, ledger, None, mutations).expect("large batch"),
    );
    let request_id = host.begin_call(
        "ledger",
        json!({"action": "apply_batch", "request": ledger_input(&batch)}),
    );
    thread::sleep(Duration::from_millis(10));
    host.cancel(request_id);
    host.expect_no_response(Duration::from_millis(300));

    // The host mutation mailbox owns admitted work independently of the MCP
    // waiter. Its following ledger query is ordered after that mutation.
    let workspace_view = host.call(
        "inspect",
        json!({
            "action": "ledger_workspace",
            "request": {"workspace": workspace.as_str()}
        }),
    );
    let QueryResult::Workspace(view) =
        serde_json::from_value(domain_value(&workspace_view)).expect("workspace result")
    else {
        panic!("unexpected workspace result");
    };
    assert_eq!(view.guard().revision(), WorkspaceRevision::new(2));
    host.close_input_and_wait();
}
