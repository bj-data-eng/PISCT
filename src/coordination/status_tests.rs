use rmcp::handler::server::tool::schema_for_input;
use serde_json::json;

use super::role::StatusRequest;

#[tokio::test]
async fn status_dashboard_show_bounded_current_reconciliation() {
    use super::{
        dashboard_projection::snapshot,
        direct_reopen_tests::{completed_fixture, document_generations},
        role::direct_reopen_contract::CoordinatorReopenRequest,
        status::read_recovery_status,
    };

    let (store, workspace, project, _repository, actor) = completed_fixture(2).await;
    let selected = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[selected];
    let receipt = store
        .direct_reopen(
            &actor,
            &workspace,
            CoordinatorReopenRequest {
                path: selected.to_owned(),
                expected_generation: generation,
                reason: "inspect current reconciliation".to_owned(),
            },
        )
        .await
        .expect("direct reopen fixture");

    let status = store
        .lifecycle_status(&workspace, &project)
        .await
        .expect("scoped reconciliation status");
    let reconciliation = status
        .scope
        .expect("scoped status")
        .reconciliation
        .expect("current reconciliation");
    assert_eq!(reconciliation.selected_path, selected);
    assert_eq!(reconciliation.selected_generation, generation + 1);
    assert_eq!(
        reconciliation.opened_reconciliation,
        receipt.opened_reconciliation
    );
    assert_eq!(
        reconciliation.affected_pending_actions,
        receipt.reseeded_actions
    );
    assert_eq!(
        reconciliation.retained_sibling_receipt_count,
        receipt.retained_sibling_receipt_count
    );
    assert!(reconciliation.opened_reconciliation.len() <= 4_096);
    assert!(reconciliation.affected_pending_actions.len() <= 4_096);

    let recovery = read_recovery_status(&store.database, &workspace, &project, Default::default())
        .await
        .expect("reconciliation recovery status");
    let recovery_json = serde_json::to_value(recovery).expect("recovery JSON");
    assert_eq!(recovery_json["items"][0]["operation"], "reconciliation");
    assert_eq!(recovery_json["items"][0]["selected_path"], selected);
    assert_eq!(
        recovery_json["items"][0]["selected_generation"],
        generation + 1
    );

    let dashboard = serde_json::to_value(snapshot(&store).await.expect("dashboard snapshot"))
        .expect("dashboard JSON");
    let projected = dashboard["workspaces"]
        .as_array()
        .expect("dashboard workspaces")
        .iter()
        .flat_map(|workspace| {
            workspace["projects"]
                .as_array()
                .expect("dashboard projects")
        })
        .find(|project| project["path"] == "P02")
        .expect("reconciliation project")
        .get("reconciliation")
        .expect("dashboard reconciliation");
    assert_eq!(projected["selected_path"], selected);
    assert_eq!(
        projected["selected_generation"],
        (generation + 1).to_string()
    );
    assert_eq!(
        projected["retained_sibling_receipt_count"],
        receipt.retained_sibling_receipt_count.to_string()
    );
}

#[test]
fn status_concerns_are_closed_complete_and_bounded() {
    let schema = serde_json::Value::Object(
        (*schema_for_input::<StatusRequest>().expect("status input schema")).clone(),
    );
    let encoded = serde_json::to_string(&schema).expect("status schema JSON");
    assert!(encoded.contains("workspace"));
    assert!(encoded.contains("scope"));
    assert!(encoded.contains("review_records"));
    assert!(encoded.contains("recovery"));
    fn rejects_obsolete_property(value: &serde_json::Value) {
        if let Some(properties) = value
            .get("properties")
            .and_then(serde_json::Value::as_object)
        {
            assert!(!properties.contains_key("format"));
            assert!(!properties.contains_key("review_page"));
        }
        match value {
            serde_json::Value::Array(values) => values.iter().for_each(rejects_obsolete_property),
            serde_json::Value::Object(values) => {
                values.values().for_each(rejects_obsolete_property)
            }
            _ => {}
        }
    }
    rejects_obsolete_property(&schema);
    assert!(
        serde_json::from_value::<StatusRequest>(json!({
            "concern": "workspace"
        }))
        .is_ok()
    );
    assert!(
        serde_json::from_value::<StatusRequest>(json!({
            "concern": "scope",
            "path": "P01",
            "extra": false
        }))
        .is_err()
    );
}

#[test]
fn review_and_recovery_concerns_have_independent_cursor_shapes() {
    let review = serde_json::from_value::<StatusRequest>(json!({
        "concern": "review_records",
        "path": "P01",
        "page": {
            "review_cursor": 7,
            "finding_after": null,
            "evidence_after": null,
            "limit": 1
        }
    }));
    let recovery = serde_json::from_value::<StatusRequest>(json!({
        "concern": "recovery",
        "path": "P01",
        "page": {
            "recovery_cursor": 9,
            "after": null,
            "limit": 1
        }
    }));
    assert!(review.is_ok(), "review concern must carry its own cursor");
    assert!(
        recovery.is_ok(),
        "recovery concern must carry its own cursor"
    );
}

#[test]
fn recovery_cursor_schema_caps_both_cursor_fields_at_the_public_integer_bound() {
    let schema = serde_json::Value::Object(
        (*schema_for_input::<StatusRequest>().expect("status input schema")).clone(),
    );
    let encoded = serde_json::to_string(&schema).expect("status schema JSON");
    let public_maximum = format!(r#""maximum":{}"#, i64::MAX);
    assert_eq!(
        encoded.matches(&public_maximum).count(),
        3,
        "review_cursor, recovery_cursor, and after must share the public integer bound"
    );
}

#[test]
fn status_concise_concerns_share_one_closed_request_representation() {
    for value in [
        json!({"concern": "workspace"}),
        json!({"concern": "scope", "path": "P01"}),
        json!({"concern": "review_records", "path": "P01"}),
    ] {
        assert!(
            serde_json::from_value::<StatusRequest>(value).is_ok(),
            "every concise concern must have one closed request representation"
        );
    }
}
