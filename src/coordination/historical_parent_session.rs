use serde_json::Value;

const OBSOLETE_KEYS: [&str; 3] = [
    "parent_reauthoring",
    "parent_reauthoring_review",
    "parent_reauthoring_return",
];

const OBSOLETE_VALUES: [&str; 3] = [
    "parent_reauthoring",
    "parent_reauthoring_opened",
    "parent_reauthoring_returned",
];

pub(super) fn is_obsolete_event(payload_json: &str) -> bool {
    serde_json::from_str(payload_json).is_ok_and(|value| contains_obsolete_fact(&value))
}

fn contains_obsolete_fact(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            OBSOLETE_KEYS.contains(&key.as_str()) || contains_obsolete_fact(value)
        }),
        Value::Array(values) => values.iter().any(contains_obsolete_fact),
        Value::String(value) => OBSOLETE_VALUES.contains(&value.as_str()),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_obsolete_event;

    #[test]
    fn historical_parent_session_wire_facts_are_detected_without_decoding_authority() {
        for payload in [
            r#"{"event":"parent_reauthoring_opened"}"#,
            r#"{"event":"parent_reauthoring_returned"}"#,
            r#"{"decision":{"parent_reauthoring":{}}}"#,
            r#"{"submission":{"parent_reauthoring_review":{}}}"#,
            r#"{"submission":{"parent_reauthoring_return":{}}}"#,
        ] {
            assert!(is_obsolete_event(payload), "undetected payload: {payload}");
        }
        assert!(!is_obsolete_event(
            r#"{"event":"direct_reopened","reason":"parent reauthoring is historical prose"}"#
        ));
    }
}
