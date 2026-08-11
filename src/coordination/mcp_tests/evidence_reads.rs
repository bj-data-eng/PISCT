use super::support::*;

#[tokio::test]
async fn git_evidence_schema_requires_one_selected_aggregation_and_closed_page() {
    verify_git_evidence_schema_requires_one_selected_aggregation_and_closed_page().await;
}

pub(crate) async fn verify_git_evidence_schema_requires_one_selected_aggregation_and_closed_page() {
    let service = provenance_bound_test_service().await;
    let route = service
        .tool_router
        .map
        .get("git_evidence")
        .expect("registered Git evidence route");
    let schema = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
    assert_eq!(
        schema["required"],
        serde_json::json!(["path", "aggregation"])
    );
    assert_eq!(
        schema["properties"]["aggregation"]["enum"],
        serde_json::json!(["direct", "recursive"])
    );
    assert_eq!(schema["properties"]["limit"]["minimum"], 1);
    assert_eq!(schema["properties"]["limit"]["maximum"], 128);
    assert_eq!(schema["additionalProperties"], false);
    let continuation = &schema["properties"]["continuation"]["anyOf"][0];
    assert_eq!(continuation["additionalProperties"], false);
    assert_eq!(
        continuation["properties"]["next_commit_index"]["maximum"],
        512
    );
}
