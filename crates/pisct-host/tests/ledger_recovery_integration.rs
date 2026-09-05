mod support;

use pisct_ledger::{
    ApplyLedgerBatch, Cell, CellValue, Column, ColumnKey, ColumnLabel, ColumnType, Command,
    CreateLedger, DefectMutation, DefectRow, LedgerDefinition, LedgerSchema, LedgerTitle,
    PurgeLedger, PurgePreview, PurgeTarget, Query, WorkspaceGuard, WorkspaceName,
    WorkspaceRevision,
};
use serde_json::json;

use support::{
    HostProcess, inspect_value, ledger_applied, ledger_created, ledger_input, structured_error,
};

fn definition() -> LedgerDefinition {
    LedgerDefinition::new(
        LedgerTitle::new("Parity inventory").expect("title"),
        LedgerSchema::new(vec![Column::new(
            ColumnKey::new("detail").expect("column key"),
            ColumnLabel::new("Detail").expect("column label"),
            ColumnType::Text,
            true,
        )])
        .expect("schema"),
    )
}

fn call_ledger(host: &mut HostProcess, op: &str, command: &Command) -> serde_json::Value {
    host.call(
        "ledger",
        json!({"op": op, "request": ledger_input(command)}),
    )
}

fn inspect_purge(host: &mut HostProcess, query: &Query) -> PurgePreview {
    let response = host.call(
        "inspect",
        json!({"op": "preview", "request": {"selector":{"kind": "ledger_purge", "target": ledger_input(query)}}}),
    );
    serde_json::from_value(inspect_value(&response, "ledger_purge")["impact"].clone())
        .expect("ledger purge preview")
}

fn call_purge(host: &mut HostProcess, command: &Command) -> serde_json::Value {
    host.call(
        "purge",
        json!({"op": "confirm", "request": {"kind": "ledger", "target": ledger_input(command)}}),
    )
}

#[test]
fn large_batch_purge_recovers_after_restart_then_reuses_l01_v01() {
    let directory = tempfile::tempdir().expect("private temporary directory");
    let state = directory.path().join("host.db");
    let workspace = WorkspaceName::new("ledger-host").expect("workspace");
    let mut host = HostProcess::spawn(&state);

    let create = Command::CreateLedger(CreateLedger::new(
        WorkspaceGuard::new(workspace.clone(), WorkspaceRevision::ABSENT),
        definition(),
    ));
    let (ledger, guard) = ledger_created(&call_ledger(&mut host, "create", &create));
    assert_eq!(ledger.address(), "L01/V01");

    let key = ColumnKey::new("detail").expect("column key");
    let mutations = (0..388)
        .map(|index| {
            let value = format!("row-{index:03}-{}", "x".repeat(8 * 1024));
            DefectMutation::Create {
                row: DefectRow::new(vec![Cell::new(key.clone(), CellValue::Text(value))])
                    .expect("row"),
            }
        })
        .collect();
    let batch = Command::ApplyLedgerBatch(
        ApplyLedgerBatch::new(guard, ledger.clone(), None, mutations).expect("large batch"),
    );
    let (current, defects, _) = ledger_applied(&call_ledger(&mut host, "apply_batch", &batch));
    assert_eq!(defects.len(), 388);
    assert_eq!(defects.first().expect("first row").address(), "L01/D01/V01");
    assert_eq!(defects.last().expect("last row").address(), "L01/D388/V01");

    let target = PurgeTarget::Ledger(current.path().clone());
    let preview = inspect_purge(&mut host, &Query::PurgePreview(target.clone()));
    assert_eq!(preview.defects(), 388);
    let purge = Command::Purge(PurgeLedger::new(preview.guard().clone(), target));
    let first_response = call_purge(&mut host, &purge);
    let first = inspect_value(&first_response, "ledger");
    let purged_guard: WorkspaceGuard =
        serde_json::from_value(first["guard"].clone()).expect("purge guard");
    host.close_input_and_wait();

    let mut restarted = HostProcess::spawn(&state);
    let retry = inspect_value(&call_purge(&mut restarted, &purge), "ledger");
    assert_eq!(retry, first);

    let recreated = Command::CreateLedger(CreateLedger::new(purged_guard.clone(), definition()));
    let (reused, _) = ledger_created(&call_ledger(&mut restarted, "create", &recreated));
    assert_eq!(reused.address(), "L01/V01");

    let stale = call_purge(&mut restarted, &purge);
    assert_eq!(structured_error(&stale)["domain"], "ledger");
    assert_eq!(structured_error(&stale)["kind"], "stale");
    restarted.close_input_and_wait();
}
