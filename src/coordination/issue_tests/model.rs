use std::collections::BTreeSet;

use serde_json::json;

use crate::coordination::{
    issues::{
        IssueCurrent, IssueModelError, IssueState, NormalizedFinalIssueRead, NormalizedIssueCreate,
        NormalizedIssueSearch, NormalizedIssueUpdate,
    },
    role::{
        IssueStateInput,
        issue_contract::{
            IssueCreateRequest, IssueReadRequest, IssueSearchRequest, IssueUpdateRequest,
        },
    },
};

#[test]
fn issue_values_normalize_exact_bounds_and_closed_unions() {
    let request = serde_json::from_value::<IssueCreateRequest>(json!({
        "expected_issue_cursor": 0,
        "rows": [{
            "path": "P09/I01",
            "title": "  Contract gap  ",
            "body": "line one\r\nline two",
            "priority": "high",
            "labels": ["Schema", "api", "schema"],
            "attributes": {"z": [true, 7], "a": {"nested": null}},
            "references": [
                {"kind": "hierarchy", "path": "P09/I01"},
                {"kind": "file", "path": "src/lib.rs", "line_start": 3, "line_end": 8},
                {"kind": "url", "value": "https://example.invalid/evidence"}
            ]
        }]
    }))
    .expect("closed authored issue create");
    let normalized = NormalizedIssueCreate::try_from(request).expect("normalized create");
    let row = &normalized.rows()[0];
    assert_eq!(row.content().title().as_str(), "Contract gap");
    assert_eq!(row.content().body().as_str(), "line one\nline two");
    assert_eq!(row.content().labels().as_strings(), ["api", "schema"]);
    assert_eq!(
        row.content().attributes().canonical_json(),
        r#"{"a":{"nested":null},"z":[true,7]}"#
    );
    assert_eq!(row.content().references().len(), 3);

    let boundary = "é".repeat(256);
    let exact = serde_json::from_value::<IssueCreateRequest>(json!({
        "expected_issue_cursor": i64::MAX,
        "rows": [{
            "path": "P09/I01/S01/C01/T01",
            "title": boundary,
            "body": "body",
            "priority": "critical",
            "labels": ["a".repeat(64)],
            "attributes": {"nodes": vec![0; 254]},
            "references": [
                {"kind": "commit", "object_id": "a".repeat(40)},
                {"kind": "issue", "issue_id": "018f0f5e-89ab-7def-8123-456789abcdef"}
            ]
        }]
    }))
    .expect("wire boundary shape");
    NormalizedIssueCreate::try_from(exact).expect("exact UTF-8, node, and numeric maxima");

    let oversized_title = serde_json::from_value::<IssueCreateRequest>(json!({
        "expected_issue_cursor": 0,
        "rows": [{
            "path": "P09", "title": "é".repeat(257), "body": "body",
            "priority": "normal", "labels": [], "attributes": {}, "references": []
        }]
    }))
    .expect("wire shape");
    assert!(matches!(
        NormalizedIssueCreate::try_from(oversized_title),
        Err(IssueModelError::ContentTooLong {
            field: "issue title",
            maximum: 512,
            ..
        })
    ));

    let too_many_labels = serde_json::from_value::<IssueCreateRequest>(json!({
        "expected_issue_cursor": 0,
        "rows": [{
            "path": "P09",
            "title": "bounded",
            "body": "bounded",
            "priority": "normal",
            "labels": (0..17).map(|index| format!("l{index}" )).collect::<Vec<_>>(),
            "attributes": {},
            "references": []
        }]
    }))
    .expect("wire shape");
    assert!(matches!(
        NormalizedIssueCreate::try_from(too_many_labels),
        Err(IssueModelError::CollectionTooLarge {
            field: "issue labels",
            maximum: 16,
            ..
        })
    ));

    let too_many_nodes = serde_json::from_value::<IssueCreateRequest>(json!({
        "expected_issue_cursor": 0,
        "rows": [{
            "path": "P09", "title": "nodes", "body": "body", "priority": "normal",
            "labels": [], "attributes": {"nodes": vec![0; 255]}, "references": []
        }]
    }))
    .expect("wire shape");
    assert!(matches!(
        NormalizedIssueCreate::try_from(too_many_nodes),
        Err(IssueModelError::InvalidAttribute {
            reason: "node count exceeds 256"
        })
    ));

    for invalid_reference in [
        json!({"kind": "file", "path": "../escape", "line_start": 1}),
        json!({"kind": "file", "path": "src/lib.rs", "line_start": 9, "line_end": 3}),
        json!({"kind": "commit", "object_id": "A".repeat(40)}),
        json!({"kind": "issue", "issue_id": "018f0f5e-89ab-6def-8123-456789abcdef"}),
        json!({"kind": "hierarchy", "path": "P9"}),
        json!({"kind": "url", "value": "HTTPs://example.invalid"}),
    ] {
        let request = serde_json::from_value::<IssueCreateRequest>(json!({
            "expected_issue_cursor": 0,
            "rows": [{
                "path": "P09", "title": "reference", "body": "body", "priority": "normal",
                "labels": [], "attributes": {}, "references": [invalid_reference]
            }]
        }));
        if let Ok(request) = request {
            assert!(NormalizedIssueCreate::try_from(request).is_err());
        }
    }

    let bounded_reference_error = NormalizedIssueCreate::try_from(
        serde_json::from_value::<IssueCreateRequest>(json!({
            "expected_issue_cursor": 0,
            "rows": [{
                "path": "P09",
                "title": "bounded reference error",
                "body": "body",
                "priority": "normal",
                "labels": [],
                "attributes": {},
                "references": [{"kind": "file", "path": "\u{0}".repeat(2_048)}]
            }]
        }))
        .expect("bounded reference error wire"),
    )
    .expect_err("control-heavy reference must fail");
    let bounded_reference_error = bounded_reference_error.to_string();
    assert!(bounded_reference_error.len() < 320);
    assert!(bounded_reference_error.contains("file"));
    assert!(bounded_reference_error.contains("truncated sha256:"));

    assert!(
        serde_json::from_value::<IssueCreateRequest>(json!({
            "expected_issue_cursor": 0, "rows": [], "format": "json"
        }))
        .is_err()
    );

    let search = serde_json::from_value::<IssueSearchRequest>(json!({
        "scope": "P09", "include_descendants": true, "query": "literal %_",
        "states": ["open", "blocked"], "priorities": ["high"],
        "labels_all": ["API"], "labels_any": ["schema"],
        "attributes": [{"operator": "equals", "key": "owner", "value": "agent"}],
        "sort": "relevance", "limit": 128
    }))
    .expect("closed search wire");
    NormalizedIssueSearch::try_from(search).expect("normalized first search page");
    let read = serde_json::from_value::<IssueReadRequest>(json!({
        "issue_id": "018f0f5e-89ab-7def-8123-456789abcdef", "limit": 128
    }))
    .expect("closed read wire");
    NormalizedFinalIssueRead::try_from(read).expect("normalized first activity page");
}

#[test]
fn issue_reference_urls_require_entire_value_lowercase() {
    let normalize = |references| {
        let request = serde_json::from_value::<IssueCreateRequest>(json!({
            "expected_issue_cursor": 0,
            "rows": [{
                "path": "P09",
                "title": "URL evidence",
                "body": "body",
                "priority": "normal",
                "labels": [],
                "attributes": {},
                "references": references
            }]
        }))
        .expect("closed URL reference wire shape");
        NormalizedIssueCreate::try_from(request)
    };

    let canonical = normalize(vec![
        json!({"kind": "url", "value": "https://example.invalid/b"}),
        json!({"kind": "url", "value": "https://example.invalid/a"}),
        json!({"kind": "url", "value": "https://example.invalid/b"}),
    ])
    .expect("lowercase URL references");
    assert_eq!(canonical.rows()[0].content().references().len(), 2);
    let reordered = normalize(vec![
        json!({"kind": "url", "value": "https://example.invalid/a"}),
        json!({"kind": "url", "value": "https://example.invalid/b"}),
    ])
    .expect("reordered lowercase URL references");
    assert_eq!(canonical, reordered);

    let exact_maximum = format!("https://{}", "a".repeat(2_040));
    normalize(vec![json!({"kind": "url", "value": exact_maximum})])
        .expect("2,048-byte lowercase URL");

    for invalid in [
        "https://Example.invalid".to_owned(),
        "https://example.invalid/Path".to_owned(),
        "http://example.invalid".to_owned(),
        "https://example.invalid/has space".to_owned(),
        "https://example.invalid/control\u{7f}".to_owned(),
        format!("https://{}", "a".repeat(2_041)),
    ] {
        assert!(matches!(
            normalize(vec![json!({"kind": "url", "value": invalid})]),
            Err(IssueModelError::InvalidReference { .. })
        ));
    }
}

#[test]
fn issue_contains_any_enforces_exact_semantic_value_limit() {
    let normalize = |values: Vec<serde_json::Value>| {
        let request = serde_json::from_value::<IssueSearchRequest>(json!({
            "scope": "P09",
            "include_descendants": true,
            "attributes": [{
                "operator": "contains_any",
                "key": "ordinal",
                "values": values
            }],
            "sort": "updated_desc",
            "limit": 1
        }))
        .expect("closed contains_any wire shape");
        NormalizedIssueSearch::try_from(request)
    };

    normalize((0..128).map(serde_json::Value::from).collect()).expect("128 unique scalar values");
    assert!(matches!(
        normalize((0..129).map(serde_json::Value::from).collect()),
        Err(IssueModelError::CollectionTooLarge {
            field: "attribute contains_any values",
            maximum: 128,
            observed: 129,
        })
    ));
}

#[test]
fn issue_update_actions_enforce_transition_and_noop_rules() {
    let issue_id = "018f0f5e-89ab-7def-8123-456789abcdef";
    let request = serde_json::from_value::<IssueUpdateRequest>(json!({
        "expected_issue_cursor": 4,
        "rows": [{
            "issue_id": issue_id,
            "expected_revision": 2,
            "actions": [
                {"action": "edit", "labels": ["Blocked", "api"]},
                {"action": "transition", "state": "blocked", "reason": " Waiting on API "},
                {"action": "comment", "body": "evidence\r\nrecorded"}
            ]
        }]
    }))
    .expect("closed authored update");
    let normalized = NormalizedIssueUpdate::try_from(request).expect("normalized update");
    let current = IssueCurrent::for_test(
        issue_id,
        "P09/I01",
        "Contract gap",
        "line one\nline two",
        IssueStateInput::Open,
    )
    .expect("current issue");
    let provisional = normalized.rows()[0]
        .apply_to(current)
        .expect("legal ordered actions");
    assert_eq!(provisional.current().state().as_str(), "blocked");
    assert_eq!(provisional.current().revision().get(), 5);
    assert_eq!(provisional.current().comment_count().get(), 1);

    let noop = serde_json::from_value::<IssueUpdateRequest>(json!({
        "expected_issue_cursor": 4,
        "rows": [{
            "issue_id": issue_id,
            "expected_revision": 2,
            "actions": [{"action": "edit", "title": "Contract gap"}]
        }]
    }))
    .expect("closed authored update");
    let noop = NormalizedIssueUpdate::try_from(noop).expect("normalized no-op candidate");
    let current = IssueCurrent::for_test(
        issue_id,
        "P09/I01",
        "Contract gap",
        "line one\nline two",
        IssueStateInput::Open,
    )
    .expect("current issue");
    assert!(matches!(
        noop.rows()[0].apply_to(current),
        Err(IssueModelError::NoOpEdit)
    ));

    use IssueState::{Blocked, Closed, InProgress, Open, Resolved};
    let allowed = BTreeSet::from([
        (Open, InProgress),
        (Open, Blocked),
        (Open, Resolved),
        (Open, Closed),
        (InProgress, Open),
        (InProgress, Blocked),
        (InProgress, Resolved),
        (InProgress, Closed),
        (Blocked, Open),
        (Blocked, InProgress),
        (Blocked, Resolved),
        (Blocked, Closed),
        (Resolved, Open),
        (Resolved, Closed),
        (Closed, Open),
    ]);
    for from in IssueState::ALL {
        for to in IssueState::ALL {
            assert_eq!(
                from.ensure_transition(to).is_ok(),
                allowed.contains(&(from, to))
            );
        }
    }

    assert!(
        serde_json::from_value::<IssueUpdateRequest>(json!({
            "expected_issue_cursor": 4,
            "rows": [{
                "issue_id": issue_id, "expected_revision": 2,
                "actions": [{"action": "edit"}]
            }]
        }))
        .ok()
        .and_then(|request| NormalizedIssueUpdate::try_from(request).err())
        .is_some_and(|error| matches!(error, IssueModelError::EmptyEdit))
    );
}
