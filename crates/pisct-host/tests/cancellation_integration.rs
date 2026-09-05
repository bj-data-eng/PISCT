mod support;

use std::{thread, time::Duration};

use pisct_ledger::{
    ApplyLedgerBatch, Cell, CellValue, Column, ColumnKey, ColumnLabel, ColumnType, Command,
    CreateLedger, DefectMutation, DefectRow, LedgerDefinition, LedgerSchema, LedgerTitle,
    WorkspaceGuard, WorkspaceName, WorkspaceRevision,
};
use serde_json::json;

use support::{HostProcess, inspect_value, ledger_created, ledger_input};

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
        json!({"op": "create", "request": ledger_input(&create)}),
    );
    let (ledger, guard) = ledger_created(&created);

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
        json!({"op": "apply_batch", "request": ledger_input(&batch)}),
    );
    thread::sleep(Duration::from_millis(10));
    host.cancel(request_id);
    host.expect_no_response(Duration::from_millis(300));

    // The host mutation mailbox owns admitted work independently of the MCP
    // waiter. Its following ledger query is ordered after that mutation.
    let workspace_view = host.call(
        "inspect",
        json!({
            "op": "status",
            "request": {"selector":{"kind": "workspace", "target": {"collection": "ledgers", "workspace": workspace.as_str()}}}
        }),
    );
    let view = inspect_value(&workspace_view, "ledgers");
    let guard: WorkspaceGuard =
        serde_json::from_value(view["guard"].clone()).expect("directory guard");
    assert_eq!(guard.revision(), WorkspaceRevision::new(2));
    host.close_input_and_wait();
}
