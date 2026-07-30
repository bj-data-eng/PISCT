use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

pub(crate) const EXPECTED_RESOURCE_URI: &str = "ui://surgeist/dashboard-launcher.html";
pub(crate) const EXPECTED_PROTOCOL_VERSION: &str = "2025-06-18";
const EXPECTED_RESOURCE_TEXT_FINGERPRINT: u64 = 0x91bf_a1bd_e833_985d;

const EXPECTED_ANNOTATION_FIELDS: [&str; 4] = [
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
    "readOnlyHint",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NormalCutoverCase {
    AuthorizedCrossWorkspaceActorTarget,
    CandidatePlanningGate,
    CompactJsonCursorProvenanceParity,
    Contract23ToolsOneResource,
    CoordinatorCreateServerOwnedContiguousHierarchy,
    CreateRejectionsAreAtomic,
    DashboardFullProvenanceProjectSelection,
    FullProvenanceSamePathWorkspaceIsolation,
    ImmediateCompletedTaskReviewGate,
    NonAllocationPublicCursorStability,
    NormalCallerWorkspaceRejectionsAreAtomic,
    NormalImportRejectionsAreAtomic,
    PathAuthoringTargetResolution,
    StrictImportAndExplicitPathExclusivity,
    V5FirstResponseAllocatesP01ThenP02,
    WorkspaceScopedRevisionIsolation,
}

const REQUIRED_NORMAL_CUTOVER_CASES: [NormalCutoverCase; 16] = [
    NormalCutoverCase::AuthorizedCrossWorkspaceActorTarget,
    NormalCutoverCase::CandidatePlanningGate,
    NormalCutoverCase::CompactJsonCursorProvenanceParity,
    NormalCutoverCase::Contract23ToolsOneResource,
    NormalCutoverCase::CoordinatorCreateServerOwnedContiguousHierarchy,
    NormalCutoverCase::CreateRejectionsAreAtomic,
    NormalCutoverCase::DashboardFullProvenanceProjectSelection,
    NormalCutoverCase::FullProvenanceSamePathWorkspaceIsolation,
    NormalCutoverCase::ImmediateCompletedTaskReviewGate,
    NormalCutoverCase::NonAllocationPublicCursorStability,
    NormalCutoverCase::NormalCallerWorkspaceRejectionsAreAtomic,
    NormalCutoverCase::NormalImportRejectionsAreAtomic,
    NormalCutoverCase::PathAuthoringTargetResolution,
    NormalCutoverCase::StrictImportAndExplicitPathExclusivity,
    NormalCutoverCase::V5FirstResponseAllocatesP01ThenP02,
    NormalCutoverCase::WorkspaceScopedRevisionIsolation,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NormalCutoverOutcome(NormalCutoverCase);

impl NormalCutoverCase {
    pub(crate) fn execute_assertions<T>(
        self,
        assertions: impl FnOnce() -> T,
    ) -> (NormalCutoverOutcome, T) {
        let result = assertions();
        (NormalCutoverOutcome(self), result)
    }

    const fn label(self) -> &'static str {
        match self {
            Self::AuthorizedCrossWorkspaceActorTarget => "authorized_cross_workspace_actor_target",
            Self::CandidatePlanningGate => "candidate_planning_gate",
            Self::CompactJsonCursorProvenanceParity => "compact_json_cursor_provenance_parity",
            Self::Contract23ToolsOneResource => "contract_23_tools_one_resource",
            Self::CoordinatorCreateServerOwnedContiguousHierarchy => {
                "coordinator_create_server_owned_contiguous_hierarchy"
            }
            Self::CreateRejectionsAreAtomic => "create_rejections_are_atomic",
            Self::DashboardFullProvenanceProjectSelection => {
                "dashboard_full_provenance_project_selection"
            }
            Self::FullProvenanceSamePathWorkspaceIsolation => {
                "full_provenance_same_path_workspace_isolation"
            }
            Self::ImmediateCompletedTaskReviewGate => "immediate_completed_task_review_gate",
            Self::NonAllocationPublicCursorStability => "non_allocation_public_cursor_stability",
            Self::NormalCallerWorkspaceRejectionsAreAtomic => {
                "normal_caller_workspace_rejections_are_atomic"
            }
            Self::NormalImportRejectionsAreAtomic => "normal_import_rejections_are_atomic",
            Self::PathAuthoringTargetResolution => "path_authoring_target_resolution",
            Self::StrictImportAndExplicitPathExclusivity => {
                "strict_import_and_explicit_path_exclusivity"
            }
            Self::V5FirstResponseAllocatesP01ThenP02 => "v5_first_response_allocates_p01_then_p02",
            Self::WorkspaceScopedRevisionIsolation => "workspace_scoped_revision_isolation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExpectedTool {
    pub(crate) name: &'static str,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
    descriptor_fingerprint: u64,
    compact_help_fingerprint: u64,
}

const fn expected_tool(
    name: &'static str,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
    descriptor_fingerprint: u64,
    compact_help_fingerprint: u64,
) -> ExpectedTool {
    ExpectedTool {
        name,
        read_only,
        destructive,
        idempotent,
        open_world,
        descriptor_fingerprint,
        compact_help_fingerprint,
    }
}

pub(crate) const EXPECTED_TOOLS: [ExpectedTool; 23] = [
    expected_tool(
        "admin_correct",
        false,
        true,
        false,
        false,
        0xaada_f2ef_07b4_83cb,
        0x95d0_2eba_972c_5d32,
    ),
    expected_tool(
        "admin_import",
        false,
        false,
        true,
        false,
        0xe142_37e3_240b_0dfc,
        0x523e_e2ca_a90e_c257,
    ),
    expected_tool(
        "admin_purge",
        false,
        true,
        false,
        false,
        0x5ccc_1539_7bbe_d7ad,
        0xbf89_fc56_03b2_6f77,
    ),
    expected_tool(
        "commit_validate",
        true,
        false,
        true,
        false,
        0xb353_da5f_0dc3_fbe1,
        0x0bb5_b7c8_7e54_aa18,
    ),
    expected_tool(
        "coordinator_create",
        false,
        false,
        true,
        false,
        0x3cab_87e8_ef1c_50cf,
        0x2a03_2b01_51b9_2d27,
    ),
    expected_tool(
        "coordinator_edit",
        false,
        false,
        false,
        false,
        0x3fdb_bf48_3b7a_2b28,
        0x54f7_c666_644d_6cea,
    ),
    expected_tool(
        "coordinator_generate",
        false,
        true,
        false,
        false,
        0x4b33_2b5e_1610_5ffc,
        0xcddb_bde0_5286_a1d2,
    ),
    expected_tool(
        "coordinator_next",
        false,
        false,
        true,
        false,
        0xa8e2_a9fb_720d_60d3,
        0xfd28_c153_eade_7cd6,
    ),
    expected_tool(
        "coordinator_prompt",
        true,
        false,
        true,
        false,
        0x1e79_5055_3f4d_8f7c,
        0xa9f0_0369_2d39_07a6,
    ),
    expected_tool(
        "coordinator_publish",
        false,
        true,
        false,
        true,
        0x12b8_4f1b_805a_4cdc,
        0xa798_98a5_fe04_da4f,
    ),
    expected_tool(
        "coordinator_start",
        false,
        false,
        true,
        false,
        0xb185_4aec_66c6_d4fc,
        0x482a_f8c6_fd94_62ce,
    ),
    expected_tool(
        "coordinator_status",
        true,
        false,
        true,
        false,
        0x62f7_aa51_a136_f72f,
        0x7ffd_116e_be17_2449,
    ),
    expected_tool(
        "coordinator_submit",
        false,
        false,
        false,
        false,
        0x5e03_2b48_5b1b_d4c2,
        0x5b8b_2f73_0a2e_d269,
    ),
    expected_tool(
        "coordinator_verify",
        false,
        false,
        true,
        false,
        0xd3c8_b7e6_72f8_2b8e,
        0xa44d_1cb9_0d4e_2143,
    ),
    expected_tool(
        "dashboard_open",
        true,
        false,
        true,
        false,
        0x0b78_1ca3_9f7d_f077,
        0xc767_767f_ad4a_07b2,
    ),
    expected_tool(
        "document_read",
        true,
        false,
        true,
        false,
        0x5404_6357_a9db_1f3c,
        0xcf62_152c_e934_6788,
    ),
    expected_tool(
        "document_search",
        true,
        false,
        true,
        false,
        0x93f6_f9dc_a61c_4d0f,
        0x7831_f5b0_b102_2e29,
    ),
    expected_tool(
        "git_evidence",
        true,
        false,
        true,
        false,
        0xc957_a795_a918_85fd,
        0x585b_714a_4bf1_cc0b,
    ),
    expected_tool(
        "reviewer_prompt",
        true,
        false,
        true,
        false,
        0x4ad3_2b69_6fa2_8a58,
        0x9f30_5306_ac08_cea3,
    ),
    expected_tool(
        "reviewer_verify",
        true,
        false,
        true,
        false,
        0x022b_5362_402f_cf98,
        0xc736_78d1_c4dc_8771,
    ),
    expected_tool(
        "tool_help",
        true,
        false,
        true,
        false,
        0x1133_a19b_c28e_a3a5,
        0xeb33_d537_31b6_e5fe,
    ),
    expected_tool(
        "worker_prompt",
        true,
        false,
        true,
        false,
        0x2bac_71ca_3e8f_be9f,
        0xcf49_26d4_91ab_8bcf,
    ),
    expected_tool(
        "worker_verify",
        true,
        false,
        true,
        false,
        0x5455_48d6_60a7_bd9a,
        0x056f_ac88_465d_c53d,
    ),
];

impl ExpectedTool {
    pub(crate) const fn is_read_only(self) -> bool {
        self.read_only
    }
}

pub(crate) fn validate_initialization(result: &Value) -> Result<(), String> {
    let expected = json!({
        "protocolVersion": EXPECTED_PROTOCOL_VERSION,
        "capabilities": {
            "extensions": {
                "io.modelcontextprotocol/ui": {
                    "mimeTypes": ["text/html;profile=mcp-app"]
                }
            },
            "resources": {},
            "tools": {}
        },
        "serverInfo": {
            "name": "surgeist-agent-coordination",
            "title": "Surgeist Coordination Plane",
            "version": "0.8.0",
            "description": "Local path-driven role coordination and verification"
        },
        "instructions": "This is a local path-driven coordination plane. Use canonical PISCT paths \
    only. The coordinator is the sole state writer; worker and reviewer tools only compile frozen \
    prompts or return verification evidence. Prompts and submissions must retain the exact generation \
    and context digest. Checks come from the accepted Git tree, never the mutable worktree. No tool \
    accepts shell commands."
    });
    if result != &expected {
        return Err(format!(
            "initialization contract drift: expected {expected}, observed {result}"
        ));
    }
    Ok(())
}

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
        let input = require_object(tool, "inputSchema", name)?;
        let output = require_object(tool, "outputSchema", name)?;
        validate_inlined_closed_schema(input, name, "inputSchema")?;
        validate_inlined_closed_schema(output, name, "outputSchema")?;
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
        let annotation_fields = annotations
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        let expected_annotation_fields = EXPECTED_ANNOTATION_FIELDS
            .into_iter()
            .collect::<BTreeSet<_>>();
        if annotation_fields != expected_annotation_fields {
            return Err(format!(
                "{name} annotation fields drift: expected {expected_annotation_fields:?}, \
                 observed {annotation_fields:?}"
            ));
        }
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
    let expected_resource = expected_resource_descriptor();
    if resources.first() != Some(&expected_resource) {
        return Err(format!(
            "resource descriptor drift: expected {expected_resource}, observed {}",
            resources.first().unwrap_or(&Value::Null)
        ));
    }
    let descriptor_drift = tools
        .iter()
        .filter_map(|tool| {
            let name = tool.get("name").and_then(Value::as_str)?;
            let expected = EXPECTED_TOOLS
                .iter()
                .find(|expected| expected.name == name)?;
            let observed = contract_fingerprint(tool);
            (observed != expected.descriptor_fingerprint).then(|| {
                let input = tool.get("inputSchema").map_or(0, contract_fingerprint);
                let output = tool.get("outputSchema").map_or(0, contract_fingerprint);
                format!(
                    "{name}: descriptor=0x{observed:016x}, input=0x{input:016x}, \
                     output=0x{output:016x}"
                )
            })
        })
        .collect::<Vec<_>>();
    if !descriptor_drift.is_empty() {
        return Err(format!(
            "tool descriptor fingerprint drift:\n{}",
            descriptor_drift.join("\n")
        ));
    }
    Ok(())
}

pub(crate) fn validate_resource_templates(result: &Value) -> Result<(), String> {
    let expected = json!({"resourceTemplates": []});
    if result != &expected {
        return Err(format!(
            "resource template contract drift: expected {expected}, observed {result}"
        ));
    }
    Ok(())
}

pub(crate) fn validate_resource_read(result: &Value) -> Result<(), String> {
    let contents = result
        .get("contents")
        .and_then(Value::as_array)
        .ok_or_else(|| "resources/read omitted contents".to_owned())?;
    if contents.len() != 1 {
        return Err(format!(
            "resources/read expected one content item, observed {}",
            contents.len()
        ));
    }
    let content = contents.first().expect("one resource content");
    let fields = content
        .as_object()
        .ok_or_else(|| "resource content is not an object".to_owned())?
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if fields != BTreeSet::from(["_meta", "mimeType", "text", "uri"]) {
        return Err(format!("resource content fields drift: {fields:?}"));
    }
    if content.get("uri").and_then(Value::as_str) != Some(EXPECTED_RESOURCE_URI)
        || content.get("mimeType").and_then(Value::as_str) != Some("text/html;profile=mcp-app")
    {
        return Err(format!("resource content identity drift: {content}"));
    }
    if content.get("_meta") != Some(&expected_resource_meta()) {
        return Err(format!("resource content metadata drift: {content}"));
    }
    let text = content
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| "resource content omitted text".to_owned())?;
    let observed = text_fingerprint(text);
    if observed != EXPECTED_RESOURCE_TEXT_FINGERPRINT {
        return Err(format!(
            "resource text fingerprint drift: observed=0x{observed:016x}"
        ));
    }
    Ok(())
}

pub(crate) fn validate_help_descriptor(
    descriptor: &Value,
    structured_help: &Value,
) -> Result<(), String> {
    if descriptor != structured_help {
        return Err(format!(
            "JSON help/descriptor mismatch: descriptor={descriptor}, help={structured_help}"
        ));
    }
    Ok(())
}

pub(crate) fn validate_compact_help(name: &str, text: &str) -> Result<(), String> {
    let expected = EXPECTED_TOOLS
        .iter()
        .find(|expected| expected.name == name)
        .ok_or_else(|| format!("compact help named undeclared tool {name}"))?;
    if text.is_empty() {
        return Err(format!("{name} compact help is empty"));
    }
    let observed = text_fingerprint(text);
    if observed != expected.compact_help_fingerprint {
        return Err(format!(
            "{name}: compact_help=0x{observed:016x}, bytes={}",
            text.len()
        ));
    }
    Ok(())
}

pub(crate) fn validate_normal_cutover_coverage(
    outcomes: impl IntoIterator<Item = NormalCutoverOutcome>,
) -> Result<(), String> {
    let required = REQUIRED_NORMAL_CUTOVER_CASES
        .into_iter()
        .collect::<BTreeSet<_>>();
    let represented = outcomes
        .into_iter()
        .map(|outcome| outcome.0)
        .collect::<BTreeSet<_>>();
    if represented != required {
        let missing = required
            .difference(&represented)
            .map(|case| case.label())
            .collect::<Vec<_>>();
        let unexpected = represented
            .difference(&required)
            .map(|case| case.label())
            .collect::<Vec<_>>();
        return Err(format!(
            "P04 C01 T08 normal-cutover coverage drift: missing={missing:?} \
             unexpected={unexpected:?}"
        ));
    }
    Ok(())
}

fn expected_resource_descriptor() -> Value {
    json!({
        "uri": EXPECTED_RESOURCE_URI,
        "name": "surgeist-coordination-dashboard-launcher",
        "title": "Surgeist coordination dashboard",
        "description": "Launches the local coordination coordination dashboard",
        "mimeType": "text/html;profile=mcp-app",
        "size": 8535,
        "_meta": expected_resource_meta()
    })
}

fn expected_resource_meta() -> Value {
    json!({
            "openai/widgetCSP": {
                "connect_domains": [],
                "resource_domains": []
            },
            "openai/widgetDescription": "Opens the local Surgeist coordination dashboard.",
            "openai/widgetPrefersBorder": true,
            "ui": {
                "csp": {
                    "connectDomains": [],
                    "resourceDomains": []
                },
                "prefersBorder": true
            }
        }
    )
}

fn require_object<'a>(
    tool: &'a Value,
    field: &str,
    name: &str,
) -> Result<&'a Map<String, Value>, String> {
    tool.get(field)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{name} has malformed {field}"))
}

fn validate_inlined_closed_schema(
    schema: &Map<String, Value>,
    name: &str,
    field: &str,
) -> Result<(), String> {
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Err(format!("{name} {field} root is not an object schema"));
    }
    if !schema.contains_key("properties") {
        return Err(format!("{name} {field} has an open schema shape at $"));
    }
    validate_schema_node(&Value::Object(schema.clone()), name, field, "$")
}

fn validate_schema_node(
    value: &Value,
    name: &str,
    field: &str,
    location: &str,
) -> Result<(), String> {
    match value {
        Value::Object(object) => {
            for unresolved in [
                "$defs",
                "$dynamicRef",
                "$recursiveRef",
                "$ref",
                "definitions",
            ] {
                if object.contains_key(unresolved) {
                    return Err(format!(
                        "{name} {field} contains unresolved {unresolved} at {location}"
                    ));
                }
            }
            for (key, nested) in object {
                validate_schema_node(nested, name, field, &format!("{location}/{key}"))?;
            }
        }
        Value::Array(array) => {
            for (index, nested) in array.iter().enumerate() {
                validate_schema_node(nested, name, field, &format!("{location}/{index}"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn contract_fingerprint(value: &Value) -> u64 {
    text_fingerprint(&value.to_string())
}

fn text_fingerprint(text: &str) -> u64 {
    // Stable FNV-1a over canonical serde_json text keeps the large raw schema
    // baseline test-owned without importing any production registry constant.
    text.as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |fingerprint, byte| {
            (fingerprint ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        EXPECTED_RESOURCE_URI, EXPECTED_TOOLS, NormalCutoverCase, validate_discovery,
        validate_help_descriptor, validate_normal_cutover_coverage,
    };

    fn closed_discovery() -> (Value, Value) {
        let tools = EXPECTED_TOOLS
            .iter()
            .map(|expected| {
                json!({
                    "name": expected.name,
                    "description": format!("{} contract", expected.name),
                    "inputSchema": {
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    },
                    "outputSchema": {
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    },
                    "annotations": {
                        "readOnlyHint": expected.read_only,
                        "destructiveHint": expected.destructive,
                        "idempotentHint": expected.idempotent,
                        "openWorldHint": expected.open_world
                    }
                })
            })
            .collect::<Vec<_>>();
        (
            json!({"tools": tools}),
            json!({"resources": [{"uri": EXPECTED_RESOURCE_URI}]}),
        )
    }

    #[test]
    fn p04_c02_t01_discovery_rejects_an_open_schema_shape() {
        let (mut tools, resources) = closed_discovery();
        tools
            .pointer_mut("/tools/0/inputSchema")
            .expect("first input schema")
            .clone_from(&json!({"type": "object"}));

        let error =
            validate_discovery(&tools, &resources).expect_err("open request schema must drift");
        assert!(error.contains("open schema"), "{error}");
    }

    #[test]
    fn p04_c02_t01_discovery_rejects_undeclared_annotation_fields() {
        let (mut tools, resources) = closed_discovery();
        tools
            .pointer_mut("/tools/0/annotations")
            .and_then(Value::as_object_mut)
            .expect("first annotations")
            .insert("futureHint".into(), Value::Bool(true));

        let error =
            validate_discovery(&tools, &resources).expect_err("unknown annotation must drift");
        assert!(error.contains("annotation fields drift"), "{error}");
    }

    #[test]
    fn p04_c02_t01_discovery_rejects_undeclared_tools_and_resources() {
        let (mut tools, mut resources) = closed_discovery();
        tools
            .get_mut("tools")
            .and_then(Value::as_array_mut)
            .expect("tools")
            .push(json!({
                "name": "future_tool",
                "description": "undeclared",
                "inputSchema": {"type": "object", "properties": {}},
                "outputSchema": {"type": "object", "properties": {}},
                "annotations": {}
            }));
        let tool_error =
            validate_discovery(&tools, &resources).expect_err("undeclared tool must drift");
        assert!(tool_error.contains("tool inventory drift"), "{tool_error}");

        let (tools, _) = closed_discovery();
        resources
            .get_mut("resources")
            .and_then(Value::as_array_mut)
            .expect("resources")
            .push(json!({"uri": "ui://surgeist/undeclared.html"}));
        let resource_error =
            validate_discovery(&tools, &resources).expect_err("undeclared resource must drift");
        assert!(
            resource_error.contains("resource inventory drift"),
            "{resource_error}"
        );
    }

    #[test]
    fn p04_c02_t01_discovery_rejects_unresolved_schema_references() {
        let (mut tools, resources) = closed_discovery();
        tools
            .pointer_mut("/tools/0/inputSchema/properties")
            .and_then(Value::as_object_mut)
            .expect("first input properties")
            .insert("unresolved".into(), json!({"$ref": "#/$defs/Missing"}));

        let error =
            validate_discovery(&tools, &resources).expect_err("unresolved schema must drift");
        assert!(error.contains("unresolved $ref"), "{error}");
    }

    #[test]
    fn p04_c02_t01_json_help_rejects_descriptor_mismatch() {
        let (tools, _) = closed_discovery();
        let descriptor = tools.pointer("/tools/0").expect("first descriptor").clone();
        let mut help = descriptor.clone();
        help.pointer_mut("/description")
            .expect("description")
            .clone_from(&Value::String("drifted help".into()));

        let error =
            validate_help_descriptor(&descriptor, &help).expect_err("help mismatch must drift");
        assert!(error.contains("help/descriptor mismatch"), "{error}");
    }

    #[test]
    fn p04_c01_t08_conformance_fixtures_cannot_mutate_turso_projections() {
        let fixture = include_str!("fixture.rs");
        let lifecycle = include_str!("lifecycle.rs");
        let scenarios = include_str!("scenarios.rs");
        for (name, source) in [
            ("fixture.rs", fixture),
            ("lifecycle.rs", lifecycle),
            ("scenarios.rs", scenarios),
        ] {
            for forbidden in [
                "Builder::new_local",
                "TransactionBehavior::Immediate",
                "coordination_project_repository_projection",
                "fixture/project-repository-binding",
                "bind_project_to_repository",
            ] {
                assert!(
                    !source.contains(forbidden),
                    "{name} bypasses public MCP with forbidden source {forbidden:?}"
                );
            }
        }
    }

    #[test]
    fn p04_c01_t08_normal_cutover_coverage_requires_successful_outcomes() {
        let (contract_outcome, ()) = NormalCutoverCase::Contract23ToolsOneResource
            .execute_assertions(|| {
                assert_eq!(EXPECTED_TOOLS.len(), 23);
            });
        let error = validate_normal_cutover_coverage([contract_outcome])
            .expect_err("one successful case cannot satisfy complete T08 coverage");
        assert!(error.contains("candidate_planning_gate"));
        assert!(!error.contains("contract_23_tools_one_resource"));
    }
}
