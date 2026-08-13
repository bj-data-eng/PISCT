use super::support::*;
use super::*;

#[test]
fn coordinator_status_schema_is_one_closed_concern_union() {
    verify_coordinator_status_schema_is_one_closed_concern_union();
}

pub(crate) fn verify_coordinator_status_schema_is_one_closed_concern_union() {
    let help = CoordinationService::describe_tool(ToolName::CoordinatorStatus)
        .expect("coordinator_status descriptor");
    let schema = serde_json::Value::Object(help.tool().input_schema.as_ref().clone());
    let encoded = serde_json::to_string(&schema).expect("status schema JSON");
    for concern in ["workspace", "scope", "review_records", "recovery"] {
        assert!(encoded.contains(concern), "missing concern {concern}");
    }
    assert!(!encoded.contains("review_page"));
    assert!(help.tool().output_schema.is_none());
}

#[test]
fn coordinator_status_rejects_obsolete_and_mixed_requests() {
    verify_coordinator_status_rejects_obsolete_and_mixed_requests();
}

pub(crate) fn verify_coordinator_status_rejects_obsolete_and_mixed_requests() {
    for invalid in [
        serde_json::json!({}),
        serde_json::json!({"path": "P01", "format": "json"}),
        serde_json::json!({"concern": "workspace", "path": "P01"}),
        serde_json::json!({"concern": "scope", "path": "P01", "page": null}),
        serde_json::json!({"concern": "review_records", "path": "P01", "page": null}),
        serde_json::json!({"concern": "recovery", "path": "P01", "page": null}),
    ] {
        assert!(serde_json::from_value::<StatusRequest>(invalid).is_err());
    }
    for duplicate in [
        r#"{"concern":"workspace","concern":"workspace"}"#,
        r#"{"concern":"review_records","path":"P01","page":{"review_cursor":null,"finding_after":null,"evidence_after":null,"limit":1,"limit":1}}"#,
    ] {
        assert!(serde_json::from_str::<StatusRequest>(duplicate).is_err());
    }
    for partial in [
        serde_json::json!({
            "concern": "review_records", "path": "P01",
            "page": {"review_cursor": null, "finding_after": null, "limit": 1}
        }),
        serde_json::json!({
            "concern": "recovery", "path": "P01",
            "page": {"recovery_cursor": null, "limit": 1}
        }),
    ] {
        assert!(serde_json::from_value::<StatusRequest>(partial).is_err());
    }
}

pub(crate) async fn verify_coordinator_status_rejects_oversized_request_before_authority() {
    let service = provenance_bound_test_service().await;
    let request = serde_json::from_value::<StatusRequest>(serde_json::json!({
        "concern": "scope",
        "path": "P".repeat(1_048_577)
    }))
    .expect("typed oversized status request");
    let failure = service
        .coordinator_status(
            Parameters(request),
            caller_metadata(std::path::Path::new(".")),
        )
        .await
        .expect_err("oversized request must fail before authority resolution");
    let failure = tool_failure_json(failure);
    assert_eq!(failure["code"], "request_too_large");
    assert_eq!(failure["retryable"], false);
    assert!(failure.get("recovery").is_none());
}
