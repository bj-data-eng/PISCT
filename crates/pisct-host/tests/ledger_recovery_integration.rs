mod support;

use pisct_ledger::{
    ApplyLedgerBatch, Cell, CellValue, Column, ColumnKey, ColumnLabel, ColumnType, Command,
    CommandResult, CreateLedger, DefectMutation, DefectRow, LedgerDefinition, LedgerSchema,
    LedgerTitle, PurgeLedger, PurgeTarget, Query, QueryResult, WorkspaceGuard, WorkspaceName,
    WorkspaceRevision,
};
use serde_json::json;

use support::{HostProcess, domain_value, ledger_input, structured_error};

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

fn call_ledger(host: &mut HostProcess, action: &str, command: &Command) -> CommandResult {
    let response = host.call(
        "ledger",
        json!({"action": action, "request": ledger_input(command)}),
    );
    serde_json::from_value(domain_value(&response)).expect("ledger command result")
}

fn inspect_ledger(host: &mut HostProcess, action: &str, query: &Query) -> QueryResult {
    let response = host.call(
        "inspect",
        json!({"action": action, "request": ledger_input(query)}),
    );
    serde_json::from_value(domain_value(&response)).expect("ledger query result")
}

fn call_purge(host: &mut HostProcess, command: &Command) -> serde_json::Value {
    host.call(
        "purge",
        json!({"action": "ledger", "request": ledger_input(command)}),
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
    let CommandResult::LedgerCreated { ledger, guard } = call_ledger(&mut host, "create", &create)
    else {
        panic!("unexpected create result");
    };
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
    let CommandResult::BatchApplied {
        ledger: current,
        defects,
        guard: _,
    } = call_ledger(&mut host, "apply_batch", &batch)
    else {
        panic!("unexpected batch result");
    };
    assert_eq!(defects.len(), 388);
    assert_eq!(defects.first().expect("first row").address(), "L01/D01/V01");
    assert_eq!(defects.last().expect("last row").address(), "L01/D388/V01");

    let target = PurgeTarget::Ledger(current.path().clone());
    let QueryResult::PurgePreview(preview) = inspect_ledger(
        &mut host,
        "ledger_purge_preview",
        &Query::PurgePreview(target.clone()),
    ) else {
        panic!("unexpected purge preview");
    };
    assert_eq!(preview.defects(), 388);
    let purge = Command::Purge(PurgeLedger::new(preview.guard().clone(), target));
    let first_response = call_purge(&mut host, &purge);
    let first: CommandResult =
        serde_json::from_value(domain_value(&first_response)).expect("purge result");
    let CommandResult::Purged {
        target: _,
        guard: purged_guard,
    } = &first
    else {
        panic!("unexpected purge result");
    };
    host.close_input_and_wait();

    let mut restarted = HostProcess::spawn(&state);
    let retry: CommandResult =
        serde_json::from_value(domain_value(&call_purge(&mut restarted, &purge)))
            .expect("recovered purge result");
    assert_eq!(retry, first);

    let recreated = Command::CreateLedger(CreateLedger::new(purged_guard.clone(), definition()));
    let CommandResult::LedgerCreated {
        ledger: reused,
        guard: _,
    } = call_ledger(&mut restarted, "create", &recreated)
    else {
        panic!("unexpected recreate result");
    };
    assert_eq!(reused.address(), "L01/V01");

    let stale = call_purge(&mut restarted, &purge);
    assert_eq!(structured_error(&stale)["domain"], "ledger");
    assert_eq!(structured_error(&stale)["kind"], "stale");
    restarted.close_input_and_wait();
}
