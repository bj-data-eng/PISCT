use std::{collections::BTreeSet, fmt, str::FromStr};

use rmcp::{model::Tool, schemars::JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::role::ReadFormat;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ToolName {
    CoordinatorStart,
    CoordinatorNext,
    CoordinatorPrompt,
    CoordinatorEdit,
    CoordinatorPublish,
    CoordinatorVerify,
    CoordinatorSubmit,
    CoordinatorStatus,
    CoordinatorGenerate,
    WorkerPrompt,
    WorkerVerify,
    ReviewerPrompt,
    ReviewerVerify,
    DocumentRead,
    DocumentSearch,
    GitEvidence,
    CommitValidate,
    DashboardOpen,
    ToolHelp,
    AdminCorrect,
    AdminImport,
    AdminPurge,
}

impl ToolName {
    pub const ALL: [Self; 22] = [
        Self::CoordinatorStart,
        Self::CoordinatorNext,
        Self::CoordinatorPrompt,
        Self::CoordinatorEdit,
        Self::CoordinatorPublish,
        Self::CoordinatorVerify,
        Self::CoordinatorSubmit,
        Self::CoordinatorStatus,
        Self::CoordinatorGenerate,
        Self::WorkerPrompt,
        Self::WorkerVerify,
        Self::ReviewerPrompt,
        Self::ReviewerVerify,
        Self::DocumentRead,
        Self::DocumentSearch,
        Self::GitEvidence,
        Self::CommitValidate,
        Self::DashboardOpen,
        Self::ToolHelp,
        Self::AdminCorrect,
        Self::AdminImport,
        Self::AdminPurge,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CoordinatorStart => "coordinator_start",
            Self::CoordinatorNext => "coordinator_next",
            Self::CoordinatorPrompt => "coordinator_prompt",
            Self::CoordinatorEdit => "coordinator_edit",
            Self::CoordinatorPublish => "coordinator_publish",
            Self::CoordinatorVerify => "coordinator_verify",
            Self::CoordinatorSubmit => "coordinator_submit",
            Self::CoordinatorStatus => "coordinator_status",
            Self::CoordinatorGenerate => "coordinator_generate",
            Self::WorkerPrompt => "worker_prompt",
            Self::WorkerVerify => "worker_verify",
            Self::ReviewerPrompt => "reviewer_prompt",
            Self::ReviewerVerify => "reviewer_verify",
            Self::DocumentRead => "document_read",
            Self::DocumentSearch => "document_search",
            Self::GitEvidence => "git_evidence",
            Self::CommitValidate => "commit_validate",
            Self::DashboardOpen => "dashboard_open",
            Self::ToolHelp => "tool_help",
            Self::AdminCorrect => "admin_correct",
            Self::AdminImport => "admin_import",
            Self::AdminPurge => "admin_purge",
        }
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolNameParseError(String);

impl fmt::Display for ToolNameParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "unknown MCP operation '{}'", self.0)
    }
}

impl std::error::Error for ToolNameParseError {}

impl FromStr for ToolName {
    type Err = ToolNameParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|name| name.as_str() == value)
            .ok_or_else(|| ToolNameParseError(value.to_owned()))
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolHelpRequest {
    /// Exact MCP operation name.
    pub tool: ToolName,
    /// Omit for concise text. Use `json` for the exact finalized MCP tool descriptor.
    pub format: Option<ReadFormat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct ToolHelpView(Tool);

impl ToolHelpView {
    #[must_use]
    pub const fn new(tool: Tool) -> Self {
        Self(tool)
    }

    #[must_use]
    pub const fn tool(&self) -> &Tool {
        &self.0
    }

    #[must_use]
    pub fn compact(&self) -> String {
        let tool = self.tool();
        let mut output = format!("{}\n", tool.name);
        if let Some(description) = &tool.description {
            output.push_str(description);
            output.push('\n');
        }
        output.push_str("\nInput\n");
        render_object_fields(
            &JsonValue::Object(tool.input_schema.as_ref().clone()),
            0,
            &mut output,
        );
        output.push_str("\nBehavior hints\n");
        if let Some(annotations) = &tool.annotations {
            append_hint(&mut output, "read-only", annotations.read_only_hint);
            append_hint(&mut output, "destructive", annotations.destructive_hint);
            append_hint(&mut output, "idempotent", annotations.idempotent_hint);
            append_hint(&mut output, "open-world", annotations.open_world_hint);
        } else {
            output.push_str("- none registered\n");
        }
        output.push_str(
            "\nUse format=json to receive this operation's exact finalized MCP descriptor, \
             including complete input and output schemas.\n",
        );
        output
    }
}

fn append_hint(output: &mut String, name: &str, value: Option<bool>) {
    use std::fmt::Write as _;

    let value = value.map_or("unspecified", |value| if value { "yes" } else { "no" });
    let _ = writeln!(output, "- {name}: {value}");
}

fn render_object_fields(schema: &JsonValue, depth: usize, output: &mut String) {
    use std::fmt::Write as _;

    let Some(object) = schema.as_object() else {
        let _ = writeln!(output, "{}- {}", indentation(depth), schema_label(schema));
        return;
    };
    let required = object
        .get("required")
        .and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
        .filter_map(JsonValue::as_str)
        .collect::<BTreeSet<_>>();
    let Some(properties) = object.get("properties").and_then(JsonValue::as_object) else {
        let _ = writeln!(output, "{}- {}", indentation(depth), schema_label(schema));
        return;
    };
    if properties.is_empty() {
        let _ = writeln!(output, "{}- no parameters", indentation(depth));
        return;
    }
    for (name, property) in properties {
        let necessity = if required.contains(name.as_str()) {
            "required"
        } else {
            "optional"
        };
        let description = property
            .get("description")
            .and_then(JsonValue::as_str)
            .map_or(String::new(), |value| format!(" - {value}"));
        let _ = writeln!(
            output,
            "{}- {name}: {} ({necessity}){description}",
            indentation(depth),
            schema_label(property)
        );
        render_nested_schema(property, depth + 1, output);
    }
}

fn render_nested_schema(schema: &JsonValue, depth: usize, output: &mut String) {
    use std::fmt::Write as _;

    if let Some(variants) = schema.get("oneOf").and_then(JsonValue::as_array) {
        for variant in variants {
            let _ = writeln!(output, "{}- {}", indentation(depth), variant_label(variant));
            render_object_fields(variant, depth + 1, output);
        }
        return;
    }
    if schema.get("type").and_then(JsonValue::as_str) == Some("object") {
        render_object_fields(schema, depth, output);
        return;
    }
    if let Some(items) = schema.get("items")
        && (items.get("properties").is_some() || items.get("oneOf").is_some())
    {
        render_nested_schema(items, depth, output);
    }
}

fn variant_label(schema: &JsonValue) -> String {
    for discriminator in ["operation", "target"] {
        if let Some(value) = schema
            .get("properties")
            .and_then(|properties| properties.get(discriminator))
            .and_then(|property| property.get("const"))
        {
            return json_scalar(value);
        }
    }
    schema
        .get("title")
        .and_then(JsonValue::as_str)
        .unwrap_or("variant")
        .to_owned()
}

fn schema_label(schema: &JsonValue) -> String {
    if let Some(value) = schema.get("const") {
        return format!("={}", json_scalar(value));
    }
    if let Some(values) = schema.get("enum").and_then(JsonValue::as_array) {
        return values
            .iter()
            .map(json_scalar)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    if schema.get("oneOf").is_some() {
        return "one of".into();
    }
    if let Some(types) = schema.get("type").and_then(JsonValue::as_array) {
        return types
            .iter()
            .map(json_scalar)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    schema
        .get("type")
        .and_then(JsonValue::as_str)
        .unwrap_or("value")
        .to_owned()
}

fn json_scalar(value: &JsonValue) -> String {
    match value {
        JsonValue::String(value) => value.clone(),
        other => other.to_string(),
    }
}

fn indentation(depth: usize) -> String {
    "  ".repeat(depth)
}

#[cfg(test)]
mod tests {
    use super::{ToolName, ToolNameParseError};
    use std::str::FromStr as _;

    #[test]
    fn every_tool_name_round_trips() {
        for tool in ToolName::ALL {
            assert_eq!(ToolName::from_str(tool.as_str()), Ok(tool));
            assert_eq!(tool.to_string(), tool.as_str());
        }
    }

    #[test]
    fn unknown_tool_name_is_rejected() {
        assert_eq!(
            ToolName::from_str("missing"),
            Err(ToolNameParseError("missing".into()))
        );
    }
}
