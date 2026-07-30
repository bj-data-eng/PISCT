use std::collections::BTreeSet;

use serde_json::Value;

pub(crate) const EXPECTED_RESOURCE_URI: &str = "ui://surgeist/dashboard-launcher.html";

pub(crate) const REQUIRED_NORMAL_CUTOVER_CASES: [&str; 15] = [
    "bounded_process_diagnostics_cleanup",
    "candidate_planning_gate",
    "compact_json_cursor_provenance_parity",
    "contract_23_tools_one_resource",
    "coordinator_create_server_owned_contiguous_hierarchy",
    "create_rejections_are_atomic",
    "dashboard_full_provenance_project_selection",
    "full_provenance_same_path_workspace_isolation",
    "immediate_completed_task_review_gate",
    "normal_caller_workspace_rejections_are_atomic",
    "normal_import_rejections_are_atomic",
    "strict_import_and_explicit_path_exclusivity",
    "v5_first_response_allocates_p01_then_p02",
    "workspace_scoped_revision_isolation",
    "authorized_cross_workspace_actor_target",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExpectedTool {
    pub(crate) name: &'static str,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
}

const fn expected_tool(
    name: &'static str,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
) -> ExpectedTool {
    ExpectedTool {
        name,
        read_only,
        destructive,
        idempotent,
        open_world,
    }
}

pub(crate) const EXPECTED_TOOLS: [ExpectedTool; 23] = [
    expected_tool("admin_correct", false, true, false, false),
    expected_tool("admin_import", false, false, true, false),
    expected_tool("admin_purge", false, true, false, false),
    expected_tool("commit_validate", true, false, true, false),
    expected_tool("coordinator_create", false, false, true, false),
    expected_tool("coordinator_edit", false, false, false, false),
    expected_tool("coordinator_generate", false, true, false, false),
    expected_tool("coordinator_next", false, false, true, false),
    expected_tool("coordinator_prompt", true, false, true, false),
    expected_tool("coordinator_publish", false, true, false, true),
    expected_tool("coordinator_start", false, false, true, false),
    expected_tool("coordinator_status", true, false, true, false),
    expected_tool("coordinator_submit", false, false, false, false),
    expected_tool("coordinator_verify", false, false, true, false),
    expected_tool("dashboard_open", true, false, true, false),
    expected_tool("document_read", true, false, true, false),
    expected_tool("document_search", true, false, true, false),
    expected_tool("git_evidence", true, false, true, false),
    expected_tool("reviewer_prompt", true, false, true, false),
    expected_tool("reviewer_verify", true, false, true, false),
    expected_tool("tool_help", true, false, true, false),
    expected_tool("worker_prompt", true, false, true, false),
    expected_tool("worker_verify", true, false, true, false),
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
    let expected = EXPECTED_TOOLS
        .iter()
        .map(|tool| tool.name)
        .collect::<BTreeSet<_>>();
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
        let expected_tool = EXPECTED_TOOLS
            .iter()
            .find(|expected| expected.name == name)
            .ok_or_else(|| format!("unexpected tool {name} escaped inventory validation"))?;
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
        let annotations = tool
            .get("annotations")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("{name} omitted its annotations"))?;
        for (field, expected) in [
            ("readOnlyHint", expected_tool.read_only),
            ("destructiveHint", expected_tool.destructive),
            ("idempotentHint", expected_tool.idempotent),
            ("openWorldHint", expected_tool.open_world),
        ] {
            let observed = annotations.get(field).and_then(Value::as_bool);
            if observed != Some(expected) {
                return Err(format!(
                    "{name} annotation {field} drift: expected {expected}, observed {observed:?}"
                ));
            }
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

pub(crate) fn validate_normal_cutover_coverage(
    represented: impl IntoIterator<Item = &'static str>,
) -> Result<(), String> {
    let required = REQUIRED_NORMAL_CUTOVER_CASES
        .into_iter()
        .collect::<BTreeSet<_>>();
    let represented = represented.into_iter().collect::<BTreeSet<_>>();
    if represented != required {
        let missing = required
            .difference(&represented)
            .copied()
            .collect::<Vec<_>>();
        let unexpected = represented
            .difference(&required)
            .copied()
            .collect::<Vec<_>>();
        return Err(format!(
            "P04 C01 T08 normal-cutover coverage drift: missing={missing:?} \
             unexpected={unexpected:?}"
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
