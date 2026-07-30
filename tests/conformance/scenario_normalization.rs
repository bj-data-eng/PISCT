use serde_json::{Map, Value};

pub(crate) struct NormalizedMarkers {
    pub(crate) uuid: &'static str,
    pub(crate) loopback_port: &'static str,
    pub(crate) process_id: &'static str,
    pub(crate) measured_timestamp: &'static str,
}

pub(crate) const NORMALIZED: NormalizedMarkers = NormalizedMarkers {
    uuid: "<generated-uuid>",
    loopback_port: "<loopback-port>",
    process_id: "<process-id>",
    measured_timestamp: "<measured-timestamp>",
};

const UUID_FIELDS: &[&str] = &[
    "action_id",
    "assignment_id",
    "entity_id",
    "event_id",
    "finding_id",
    "generation_id",
    "incarnation_id",
    "operation_id",
    "receipt_id",
    "runtime_id",
    "workspace_id",
];
const LOOPBACK_BINDING_FIELDS: &[&str] = &["address", "binding", "listen_address"];
const LOOPBACK_URL_FIELDS: &[&str] = &["dashboard_url", "url"];
const PROCESS_ID_FIELDS: &[&str] = &["pid", "process_id"];
const MEASURED_TIMESTAMP_FIELDS: &[&str] = &[
    "completed_at",
    "finished_at",
    "measured_at",
    "observed_at",
    "started_at",
];

pub(crate) fn normalize_public_value(value: &Value) -> Value {
    match value {
        Value::Object(object) => Value::Object(normalize_object(object)),
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(normalize_public_value)
                .collect::<Vec<_>>(),
        ),
        _ => value.clone(),
    }
}

fn normalize_object(object: &Map<String, Value>) -> Map<String, Value> {
    object
        .iter()
        .map(|(key, value)| {
            let normalized =
                if UUID_FIELDS.contains(&key.as_str()) && value.as_str().is_some_and(is_uuid) {
                    Value::String(NORMALIZED.uuid.to_owned())
                } else if LOOPBACK_BINDING_FIELDS.contains(&key.as_str())
                    && value.as_str().is_some_and(is_loopback_binding)
                {
                    Value::String(NORMALIZED.loopback_port.to_owned())
                } else if LOOPBACK_URL_FIELDS.contains(&key.as_str()) {
                    value
                        .as_str()
                        .map(normalize_loopback_url)
                        .map(Value::String)
                        .unwrap_or_else(|| normalize_public_value(value))
                } else if PROCESS_ID_FIELDS.contains(&key.as_str())
                    && (value.is_u64() || value.is_i64())
                {
                    Value::String(NORMALIZED.process_id.to_owned())
                } else if MEASURED_TIMESTAMP_FIELDS.contains(&key.as_str())
                    && (value.is_string() || value.is_u64() || value.is_i64())
                {
                    Value::String(NORMALIZED.measured_timestamp.to_owned())
                } else {
                    normalize_public_value(value)
                };
            (key.clone(), normalized)
        })
        .collect()
}

fn is_uuid(value: &str) -> bool {
    if value == NORMALIZED.uuid || value.len() != 36 {
        return value == NORMALIZED.uuid;
    }
    value.bytes().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

fn is_loopback_binding(value: &str) -> bool {
    value == NORMALIZED.loopback_port
        || split_loopback_port(value, "127.0.0.1:").is_some()
        || split_loopback_port(value, "[::1]:").is_some()
}

fn normalize_loopback_url(value: &str) -> String {
    if value.contains("127.0.0.1:<port>") || value.contains("[::1]:<port>") {
        return value.to_owned();
    }
    replace_loopback_port(value, "127.0.0.1:")
        .or_else(|| replace_loopback_port(value, "[::1]:"))
        .unwrap_or_else(|| value.to_owned())
}

fn replace_loopback_port(value: &str, prefix: &str) -> Option<String> {
    let start = value.find(prefix)? + prefix.len();
    let tail = value.get(start..)?;
    let digit_count = tail.bytes().take_while(u8::is_ascii_digit).count();
    if digit_count == 0 {
        return None;
    }
    let port = tail.get(..digit_count)?.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    let mut output = String::with_capacity(value.len());
    output.push_str(value.get(..start)?);
    output.push_str("<port>");
    output.push_str(value.get(start + digit_count..)?);
    Some(output)
}

fn split_loopback_port<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let port = value.strip_prefix(prefix)?;
    let parsed = port.parse::<u16>().ok()?;
    (parsed != 0).then_some(port)
}
