use super::*;
use pisct_ledger::*;

fn created() -> Response {
    let workspace = WorkspaceName::new("example").unwrap();
    Response::LedgerMutation(CommandResult::LedgerCreated {
        ledger: LedgerRevisionPath::new(
            LedgerPath::new(workspace.clone(), LedgerCode::INITIAL),
            LogicalRevision::INITIAL,
        ),
        guard: WorkspaceGuard::new(workspace, WorkspaceRevision::new(7)),
    })
}

fn rendered(response: &Response, json: bool) -> String {
    let mut bytes = Vec::new();
    write_to(response, json, &mut bytes).unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn ledger_creation_default_shows_address_and_reusable_guard() {
    let text = rendered(&created(), false);
    assert!(text.contains("Created ledger L01/V01"), "{text}");
    assert!(text.contains("Workspace: example"), "{text}");
    assert!(text.contains("Guard: 7"), "{text}");
    assert!(!text.contains("\"result\""), "{text}");
}

#[test]
fn json_creation_preserves_machine_response() {
    let text = rendered(&created(), true);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["result"], "ledger_created");
    assert_eq!(value["value"]["guard"]["revision"], 7);
    assert_eq!(text.lines().count(), 1);
}

#[test]
fn row_default_keeps_multiline_values_readable() {
    let row: DefectView = serde_json::from_value(serde_json::json!({
        "revision": {"path": {"ledger": {"workspace": "example", "path": "L01"}, "path": "D01"}, "revision": 1},
        "row": [{"key": "notes", "value": {"kind": "text", "value": "First line\nSecond line"}}]
    })).unwrap();
    let text = rendered(&Response::LedgerNavigation(NavigationResult::Defect(row)), false);
    assert!(text.contains("  notes:\n    First line\n    Second line\n"), "{text}");
    assert!(!text.contains("\\n"), "{text}");
}
