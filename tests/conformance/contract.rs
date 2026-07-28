use std::collections::BTreeSet;

use serde_json::Value;

pub(crate) const EXPECTED_RESOURCE_URI: &str = "ui://surgeist/dashboard-launcher.html";

const EXPECTED_TOOLS: [&str; 22] = [
    "admin_correct",
    "admin_import",
    "admin_purge",
    "commit_validate",
    "coordinator_edit",
    "coordinator_generate",
    "coordinator_next",
    "coordinator_prompt",
    "coordinator_publish",
    "coordinator_start",
    "coordinator_status",
    "coordinator_submit",
    "coordinator_verify",
    "dashboard_open",
    "document_read",
    "document_search",
    "git_evidence",
    "reviewer_prompt",
    "reviewer_verify",
    "tool_help",
    "worker_prompt",
    "worker_verify",
];

pub(crate) fn validate_discovery(
    tools_result: &Value,
    resources_result: &Value,
) -> Result<(), String> {
    let tools = tools_result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| "tools/list omitted its tools array".to_owned())?;
    let names = tools
        .iter()
        .map(|tool| {
            tool.get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "discovered tool omitted its string name".to_owned())
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let expected = EXPECTED_TOOLS.into_iter().collect::<BTreeSet<_>>();
    if tools.len() != EXPECTED_TOOLS.len() || names.len() != tools.len() || names != expected {
        return Err(format!(
            "tool inventory drift: expected {expected:?}, observed {names:?}"
        ));
    }
    for tool in tools {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("<unknown>");
        require_object(tool, "inputSchema", name)?;
        require_object(tool, "outputSchema", name)?;
        if contains_key(tool, "$ref") {
            return Err(format!("{name} schema contains a non-inlined $ref"));
        }
        if tool
            .get("description")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(format!("{name} omitted its description"));
        }
    }

    let resources = resources_result
        .get("resources")
        .and_then(Value::as_array)
        .ok_or_else(|| "resources/list omitted its resources array".to_owned())?;
    let resource_uris = resources
        .iter()
        .map(|resource| {
            resource
                .get("uri")
                .and_then(Value::as_str)
                .ok_or_else(|| "discovered resource omitted its string URI".to_owned())
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let expected_resources = BTreeSet::from([EXPECTED_RESOURCE_URI]);
    if resources.len() != expected_resources.len()
        || resource_uris.len() != resources.len()
        || resource_uris != expected_resources
    {
        return Err(format!(
            "resource inventory drift: expected {expected_resources:?}, \
             observed {resource_uris:?}"
        ));
    }
    Ok(())
}

fn require_object(tool: &Value, field: &str, name: &str) -> Result<(), String> {
    if tool.get(field).and_then(Value::as_object).is_none() {
        return Err(format!("{name} has malformed {field}"));
    }
    Ok(())
}

fn contains_key(value: &Value, expected: &str) -> bool {
    match value {
        Value::Object(object) => {
            object.contains_key(expected)
                || object.values().any(|nested| contains_key(nested, expected))
        }
        Value::Array(array) => array.iter().any(|nested| contains_key(nested, expected)),
        _ => false,
    }
}
