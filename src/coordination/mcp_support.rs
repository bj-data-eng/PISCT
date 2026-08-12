use rmcp::{
    handler::server::router::tool::ToolRouter,
    model::{CallToolResult, JsonObject, MetaObject},
};
use serde::Serialize;
use serde_json::{Value as JsonValue, json};

pub(super) const WIDGET_URI: &str = "ui://surgeist/dashboard-launcher.html";
pub(super) const WIDGET_MIME_TYPE: &str = "text/html;profile=mcp-app";
pub(super) const WIDGET_HTML: &str = include_str!("../../assets/widget.html");

#[derive(Debug, Clone, PartialEq, Eq)]
enum ToolSchemaInvariantError {
    UnsupportedReference(String),
    MissingReference(String),
    CyclicReference(String),
    NonObjectRoot,
}

impl std::fmt::Display for ToolSchemaInvariantError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedReference(reference) => {
                write!(formatter, "unsupported schema reference '{reference}'")
            }
            Self::MissingReference(reference) => {
                write!(formatter, "missing schema reference '{reference}'")
            }
            Self::CyclicReference(reference) => {
                write!(formatter, "cyclic schema reference '{reference}'")
            }
            Self::NonObjectRoot => formatter.write_str("expanded schema root is not an object"),
        }
    }
}

pub(super) fn inline_tool_router_schemas<S>(tool_router: &mut ToolRouter<S>) {
    for route in tool_router.map.values_mut() {
        let name = route.attr.name.clone();
        route.attr.input_schema = inline_schema(route.attr.input_schema.as_ref())
            .unwrap_or_else(|error| panic!("tool '{name}' input schema invariant failed: {error}"))
            .into();
        if let Some(output_schema) = route.attr.output_schema.as_ref() {
            route.attr.output_schema = Some(
                inline_schema(output_schema.as_ref())
                    .unwrap_or_else(|error| {
                        panic!("tool '{name}' output schema invariant failed: {error}")
                    })
                    .into(),
            );
        }
    }
}

pub(super) fn read_output_schema<T: rmcp::schemars::JsonSchema + 'static>()
-> std::sync::Arc<JsonObject> {
    rmcp::handler::server::tool::schema_for_output::<T>()
}

pub(super) fn closed_structured_response<T: Serialize>(
    value: &T,
) -> Result<CallToolResult, rmcp::ErrorData> {
    let value = serde_json::to_value(value).map_err(|error| {
        rmcp::ErrorData::internal_error(
            format!("failed to serialize coordination structured output: {error}"),
            None,
        )
    })?;
    let mut response = CallToolResult::structured(value);
    response.content.clear();
    Ok(response)
}

pub(super) fn widget_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.0.insert(
        "ui".into(),
        json!({
            "prefersBorder": true,
            "csp": {
                "connectDomains": [],
                "resourceDomains": []
            }
        }),
    );
    meta.0.insert(
        "openai/widgetDescription".into(),
        json!("Opens the local Surgeist coordination dashboard."),
    );
    meta.0
        .insert("openai/widgetPrefersBorder".into(), json!(true));
    meta.0.insert(
        "openai/widgetCSP".into(),
        json!({
            "connect_domains": [],
            "resource_domains": []
        }),
    );
    meta
}

fn inline_schema(
    schema: &serde_json::Map<String, JsonValue>,
) -> Result<serde_json::Map<String, JsonValue>, ToolSchemaInvariantError> {
    let root = JsonValue::Object(schema.clone());
    let expanded = expand_schema_value(&root, &root, &mut Vec::new())?;
    expanded
        .as_object()
        .cloned()
        .ok_or(ToolSchemaInvariantError::NonObjectRoot)
}

fn expand_schema_value(
    value: &JsonValue,
    root: &JsonValue,
    active_references: &mut Vec<String>,
) -> Result<JsonValue, ToolSchemaInvariantError> {
    match value {
        JsonValue::Object(object) => {
            if let Some(reference) = object.get("$ref") {
                let reference = reference.as_str().ok_or_else(|| {
                    ToolSchemaInvariantError::UnsupportedReference(reference.to_string())
                })?;
                if !reference.starts_with("#/$defs/") {
                    return Err(ToolSchemaInvariantError::UnsupportedReference(
                        reference.into(),
                    ));
                }
                if active_references.iter().any(|active| active == reference) {
                    return Err(ToolSchemaInvariantError::CyclicReference(reference.into()));
                }
                let target = root
                    .pointer(reference.strip_prefix('#').expect("local reference"))
                    .ok_or_else(|| ToolSchemaInvariantError::MissingReference(reference.into()))?;
                active_references.push(reference.into());
                let mut expanded = expand_schema_value(target, root, active_references)?;
                active_references.pop();

                let siblings = expand_schema_object(object, root, active_references, true)?;
                if siblings.is_empty() {
                    return Ok(expanded);
                }
                if let Some(expanded_object) = expanded.as_object_mut() {
                    expanded_object.extend(siblings);
                    Ok(expanded)
                } else {
                    let mut combined = serde_json::Map::new();
                    combined.insert("allOf".into(), JsonValue::Array(vec![expanded]));
                    combined.extend(siblings);
                    Ok(JsonValue::Object(combined))
                }
            } else {
                expand_schema_object(object, root, active_references, false).map(JsonValue::Object)
            }
        }
        JsonValue::Array(values) => values
            .iter()
            .map(|value| expand_schema_value(value, root, active_references))
            .collect::<Result<Vec<_>, _>>()
            .map(JsonValue::Array),
        _ => Ok(value.clone()),
    }
}

fn expand_schema_object(
    object: &serde_json::Map<String, JsonValue>,
    root: &JsonValue,
    active_references: &mut Vec<String>,
    omit_reference: bool,
) -> Result<serde_json::Map<String, JsonValue>, ToolSchemaInvariantError> {
    object
        .iter()
        .filter(|(key, _)| key.as_str() != "$defs" && (!omit_reference || key.as_str() != "$ref"))
        .map(|(key, value)| {
            expand_schema_value(value, root, active_references)
                .map(|expanded| (key.clone(), expanded))
        })
        .collect()
}
