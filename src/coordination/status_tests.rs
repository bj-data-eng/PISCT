use rmcp::handler::server::tool::schema_for_input;
use serde_json::json;

use super::role::StatusRequest;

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
