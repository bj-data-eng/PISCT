//! Independent received JSON, not a serialization of the producer under test.
use pisct_host::inspection::{Failure, Request, Response, StatusResult};

#[test]
fn workspace_request_encodes_the_existing_inspect_envelope() {
    let encoded = serde_json::to_value(Request::workspaces()).unwrap();
    assert_eq!(encoded["op"], "status");
    assert_eq!(encoded["request"]["selector"]["kind"], "workspaces");
    assert_eq!(encoded["request"]["budget_bytes"], 65_536);
}

#[test]
fn received_workspace_page_exposes_typed_empty_navigation() {
    let response: Response = serde_json::from_str(
        r#"{"op":"status","value":{"kind":"workspaces","value":{"workspaces":[],"next":null}}}"#,
    )
    .unwrap();
    let Response::Status(value) = response else {
        panic!("status response")
    };
    let StatusResult::Workspaces(page) = *value else {
        panic!("workspace page")
    };
    assert!(page.workspaces().is_empty());
    assert!(page.next().is_none());
}

#[test]
fn received_failure_retains_exact_read_only_recovery() {
    let failure: Failure = serde_json::from_str(
        r#"{"domain":"core","kind":"stale","message":"project changed","retryable":false,"recovery":{"kind":"inspect","request":{"op":"status","request":{"selector":{"kind":"workspaces","target":{}},"budget_bytes":65536}}}}"#,
    )
    .unwrap();
    assert_eq!(failure.message(), "project changed");
    assert!(!failure.retryable());
    assert!(failure.recovery().is_some());
}

#[test]
fn inspection_requests_reject_mutations_and_unknown_envelopes() {
    for json in [
        r#"{"op":"create_project_draft","request":{}}"#,
        r#"{"op":"status","request":{"selector":{"kind":"workspaces","target":{}},"unexpected":true}}"#,
    ] {
        assert!(serde_json::from_str::<Request>(json).is_err());
    }
}
