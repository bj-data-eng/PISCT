use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

pub(crate) const EXPECTED_RESOURCE_URI: &str = "ui://surgeist/dashboard-launcher.html";
pub(crate) const EXPECTED_PROTOCOL_VERSION: &str = "2026-07-28";
const EXPECTED_RESOURCE_TEXT_FINGERPRINT: u64 = 0x91bf_a1bd_e833_985d;

const EXPECTED_ANNOTATION_FIELDS: [&str; 4] = [
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
    "readOnlyHint",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExpectedTool {
    pub(crate) name: &'static str,
    pub(crate) read_only: bool,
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

pub(crate) const EXPECTED_TOOLS: [ExpectedTool; 28] = [
    expected_tool(
        "admin_correct",
        false,
        true,
        false,
        false,
        0x6a1c_bd3d_4e34_fa3a,
        0x8e32_bbd8_f86f_933b,
    ),
    expected_tool(
        "admin_import",
        false,
        false,
        true,
        false,
        0xe142_37e3_240b_0dfc,
        0x27cb_cfd4_e319_9d76,
    ),
    expected_tool(
        "admin_purge",
        false,
        true,
        false,
        false,
        0x5ccc_1539_7bbe_d7ad,
        0xe3c1_48b8_8179_3122,
    ),
    expected_tool(
        "commit_validate",
        true,
        false,
        true,
        false,
        0x7e51_0f46_66b8_7e11,
        0x86ee_d321_c5bc_8555,
    ),
    expected_tool(
        "coordinator_create",
        false,
        false,
        true,
        false,
        0x3cab_87e8_ef1c_50cf,
        0x083e_501b_8b25_d451,
    ),
    expected_tool(
        "coordinator_edit",
        false,
        false,
        false,
        false,
        0x7df5_88c6_11d6_6a63,
        0x3398_e981_46e7_d93a,
    ),
    expected_tool(
        "coordinator_generate",
        false,
        true,
        false,
        false,
        0x3192_0610_d14e_0344,
        0x50ea_4b74_8f26_bd60,
    ),
    expected_tool(
        "coordinator_next",
        false,
        false,
        true,
        false,
        0x145f_5730_4638_59b5,
        0xab73_673d_ac51_6ed9,
    ),
    expected_tool(
        "coordinator_prompt",
        true,
        false,
        true,
        false,
        0x377f_cb81_945b_0dc5,
        0xea82_08b2_1564_1635,
    ),
    expected_tool(
        "coordinator_publish",
        false,
        true,
        false,
        true,
        0x3986_150c_dcff_5739,
        0x8020_c7bf_1184_ca1d,
    ),
    expected_tool(
        "coordinator_reopen",
        false,
        false,
        true,
        false,
        0x034b_d0de_56ac_7808,
        0x9550_bfad_0bb3_8c62,
    ),
    expected_tool(
        "coordinator_start",
        false,
        false,
        true,
        false,
        0xf99e_f9d5_c9e3_e459,
        0xc767_ca29_d593_a8a1,
    ),
    expected_tool(
        "coordinator_status",
        true,
        false,
        true,
        false,
        0x9711_095d_bd7d_7393,
        0x883c_d373_d44f_debb,
    ),
    expected_tool(
        "coordinator_submit",
        false,
        false,
        false,
        false,
        0xb0b3_c4e4_eeb1_6fae,
        0x711c_e910_63de_efce,
    ),
    expected_tool(
        "coordinator_verify",
        false,
        false,
        true,
        false,
        0xd651_1565_c9e9_9acf,
        0x8a99_ac48_220f_1b59,
    ),
    expected_tool(
        "dashboard_open",
        true,
        false,
        true,
        false,
        0x0b78_1ca3_9f7d_f077,
        0xd3c2_4c7c_2ae5_880d,
    ),
    expected_tool(
        "document_read",
        true,
        false,
        true,
        false,
        0x784f_6258_df87_488c,
        0x00b7_7fec_e491_6c4b,
    ),
    expected_tool(
        "document_search",
        true,
        false,
        true,
        false,
        0x27f1_70e7_5f25_b259,
        0x05dc_7fe9_8a81_72cb,
    ),
    expected_tool(
        "git_evidence",
        true,
        false,
        true,
        false,
        0x808e_2efd_65be_c10a,
        0x2965_d89f_9395_6f25,
    ),
    expected_tool(
        "issue_create",
        false,
        false,
        true,
        false,
        0x86d0_8160_b813_32a0,
        0x7589_1293_90af_28c4,
    ),
    expected_tool(
        "issue_read",
        true,
        false,
        true,
        false,
        0x76f5_08ab_87ea_a42d,
        0x8d82_9f8a_3bef_7cff,
    ),
    expected_tool(
        "issue_search",
        true,
        false,
        true,
        false,
        0x7868_96bf_14b1_7d33,
        0x2e6e_ddcb_4483_8d02,
    ),
    expected_tool(
        "issue_update",
        false,
        false,
        true,
        false,
        0xa508_7771_6be0_6131,
        0xe25c_ad82_f714_4b39,
    ),
    expected_tool(
        "reviewer_prompt",
        true,
        false,
        true,
        false,
        0x7825_79c7_b05b_9b42,
        0x981f_4405_aa92_3971,
    ),
    expected_tool(
        "reviewer_verify",
        true,
        false,
        true,
        false,
        0xd191_c386_d35f_656c,
        0x9382_d64d_2758_3f2a,
    ),
    expected_tool(
        "tool_help",
        true,
        false,
        true,
        false,
        0x9f5f_8ba4_7f16_dd87,
        0x1991_856f_9fb3_5fa8,
    ),
    expected_tool(
        "worker_prompt",
        true,
        false,
        true,
        false,
        0x4991_1774_b47e_64c8,
        0x247c_815a_846b_7f4a,
    ),
    expected_tool(
        "worker_verify",
        true,
        false,
        true,
        false,
        0x3062_55fc_b911_b178,
        0x97d0_1e4e_4260_a2c0,
    ),
];

pub(crate) fn validate_server_discovery(result: &Value) -> Result<(), String> {
    let expected = json!({
        "resultType": "complete",
        "supportedVersions": [EXPECTED_PROTOCOL_VERSION],
        "capabilities": {
            "tools": {"listChanged": false},
            "resources": {"subscribe": false, "listChanged": false},
            "extensions": {
                "io.modelcontextprotocol/ui": {
                    "mimeTypes": ["text/html;profile=mcp-app"]
                }
            }
        },
        "_meta": {
            "io.modelcontextprotocol/serverInfo": {
                "name": "surgeist-agent-coordination",
                "version": "0.8.0",
                "title": "Surgeist Coordination Plane",
                "description": "Local path-driven role coordination and verification"
            }
        },
        "instructions": "Use tools/list for operation schemas. Stateful coordination requires one trusted Codex workspace; carry returned guards across calls.",
        "ttlMs": 0,
        "cacheScope": "private"
    });
    if result != &expected {
        return Err(format!(
            "server discovery contract drift: expected {expected}, observed {result}"
        ));
    }
    Ok(())
}

pub(crate) fn validate_complete_result(result: &Value, label: &str) -> Result<(), String> {
    if result.get("resultType").and_then(Value::as_str) != Some("complete") {
        return Err(format!("{label} omitted resultType=complete: {result}"));
    }
    Ok(())
}

fn validate_private_zero_ttl_result(result: &Value, label: &str) -> Result<(), String> {
    validate_complete_result(result, label)?;
    if result.get("ttlMs").and_then(Value::as_u64) != Some(0)
        || result.get("cacheScope").and_then(Value::as_str) != Some("private")
    {
        return Err(format!(
            "{label} omitted private zero-TTL cache hints: {result}"
        ));
    }
    Ok(())
}

pub(crate) fn validate_discovery(
    tools_result: &Value,
    resources_result: &Value,
) -> Result<(), String> {
    validate_private_zero_ttl_result(tools_result, "tools/list")?;
    validate_private_zero_ttl_result(resources_result, "resources/list")?;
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
        validate_inlined_closed_schema(input, name, "inputSchema")?;
        match tool.get("outputSchema") {
            Some(output) => {
                let output = output
                    .as_object()
                    .ok_or_else(|| format!("{name} has malformed outputSchema"))?;
                validate_inlined_closed_schema(output, name, "outputSchema")?;
            }
            None if matches!(
                name,
                "commit_validate"
                    | "document_read"
                    | "document_search"
                    | "git_evidence"
                    | "issue_search"
                    | "tool_help"
            ) => {}
            None => return Err(format!("{name} omitted outputSchema")),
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

pub(crate) fn validate_resource_read(result: &Value) -> Result<(), String> {
    validate_private_zero_ttl_result(result, "resources/read")?;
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

pub(crate) fn validate_structured_review_shapes(tools_result: &Value) -> Result<(), String> {
    let tools = tools_result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| "tools/list omitted its tools array".to_owned())?;
    let submit = named_tool(tools, "coordinator_submit")?;
    let status = named_tool(tools, "coordinator_status")?;

    let submit_input = submit
        .get("inputSchema")
        .ok_or_else(|| "coordinator_submit omitted inputSchema".to_owned())?;
    require_property_names(
        submit_input,
        &[
            "context_digest",
            "generation",
            "outcome",
            "path",
            "review_report",
            "summary",
        ],
        "coordinator_submit input",
    )?;
    let report = object_schema_with_property(
        submit_input
            .get("properties")
            .and_then(|properties| properties.get("review_report"))
            .ok_or_else(|| "coordinator_submit input omitted review_report".to_owned())?,
        "findings",
    )?;
    require_property_names(
        report,
        &["disposition", "findings"],
        "coordinator_submit review_report",
    )?;
    require_required_names(
        report,
        &["disposition", "findings"],
        "coordinator_submit review_report",
    )?;
    let finding = object_schema_with_property(
        report
            .pointer("/properties/findings/items")
            .ok_or_else(|| "coordinator_submit report omitted finding items".to_owned())?,
        "revision_path",
    )?;
    require_property_names(
        finding,
        &[
            "detail",
            "revision_path",
            "section_id",
            "severity",
            "summary",
        ],
        "coordinator_submit finding",
    )?;
    require_required_names(
        finding,
        &[
            "detail",
            "revision_path",
            "section_id",
            "severity",
            "summary",
        ],
        "coordinator_submit finding",
    )?;

    let submit_output = submit
        .get("outputSchema")
        .ok_or_else(|| "coordinator_submit omitted outputSchema".to_owned())?;
    let receipt = object_schema_with_property(
        submit_output
            .get("properties")
            .and_then(|properties| properties.get("review_report"))
            .ok_or_else(|| "coordinator_submit output omitted review_report".to_owned())?,
        "evidence_id",
    )?;
    require_property_names(
        receipt,
        &["disposition", "evidence_id", "finding_ids", "snapshot_id"],
        "coordinator_submit review receipt",
    )?;
    require_required_names(
        receipt,
        &["disposition", "evidence_id", "finding_ids", "snapshot_id"],
        "coordinator_submit review receipt",
    )?;

    let status_input = status
        .get("inputSchema")
        .ok_or_else(|| "coordinator_status omitted inputSchema".to_owned())?;
    require_property_names(
        status_input,
        &["format", "path", "review_page"],
        "coordinator_status input",
    )?;
    let review_page = object_schema_with_property(
        status_input
            .get("properties")
            .and_then(|properties| properties.get("review_page"))
            .ok_or_else(|| "coordinator_status input omitted review_page".to_owned())?,
        "finding_after",
    )?;
    require_property_names(
        review_page,
        &["evidence_after", "finding_after", "limit", "review_cursor"],
        "coordinator_status review_page",
    )?;
    require_required_names(
        review_page,
        &["evidence_after", "finding_after", "limit", "review_cursor"],
        "coordinator_status review_page",
    )?;

    let status_output = status
        .get("outputSchema")
        .ok_or_else(|| "coordinator_status omitted outputSchema".to_owned())?;
    let scope = object_schema_with_property(
        status_output
            .get("properties")
            .and_then(|properties| properties.get("scope"))
            .ok_or_else(|| "coordinator_status output omitted scope".to_owned())?,
        "review_records",
    )?;
    for property in [
        "finding_count",
        "findings_truncated",
        "current_clean_evidence_count",
        "current_changes_requested_evidence_count",
        "reopen",
    ] {
        if !scope
            .get("properties")
            .and_then(Value::as_object)
            .is_some_and(|properties| properties.contains_key(property))
        {
            return Err(format!("coordinator_status scope omitted {property}"));
        }
    }
    let records = object_schema_with_property(
        scope
            .get("properties")
            .and_then(|properties| properties.get("review_records"))
            .ok_or_else(|| "coordinator_status scope omitted review_records".to_owned())?,
        "review_cursor",
    )?;
    require_property_names(
        records,
        &["evidence", "findings", "review_cursor"],
        "coordinator_status review_records",
    )?;
    require_required_names(
        records,
        &["evidence", "findings", "review_cursor"],
        "coordinator_status review_records",
    )?;
    for page in ["findings", "evidence"] {
        let page_schema = object_schema_with_property(
            records
                .get("properties")
                .and_then(|properties| properties.get(page))
                .ok_or_else(|| format!("review_records omitted {page}"))?,
            "items",
        )?;
        require_property_names(
            page_schema,
            &["items", "next_after", "total"],
            &format!("coordinator_status {page} page"),
        )?;
        require_required_names(
            page_schema,
            &["items", "next_after", "total"],
            &format!("coordinator_status {page} page"),
        )?;
    }
    let finding_item = object_schema_with_property(
        records
            .pointer("/properties/findings/properties/items/items")
            .ok_or_else(|| "review_records findings omitted item schema".to_owned())?,
        "finding_id",
    )?;
    require_required_names(
        finding_item,
        &[
            "assignment_id",
            "detail",
            "disposition",
            "evidence_id",
            "finding_id",
            "invalidated_sequence",
            "kind",
            "path",
            "recorded_sequence",
            "revision_path",
            "section_id",
            "severity",
            "snapshot_id",
            "state",
            "summary",
        ],
        "coordinator_status finding item",
    )?;
    let evidence_item = object_schema_with_property(
        records
            .pointer("/properties/evidence/properties/items/items")
            .ok_or_else(|| "review_records evidence omitted item schema".to_owned())?,
        "evidence_id",
    )?;
    require_required_names(
        evidence_item,
        &[
            "disposition",
            "evidence_id",
            "invalidated_sequence",
            "matching_finding_ids",
            "recorded_sequence",
            "snapshot_id",
            "state",
        ],
        "coordinator_status evidence item",
    )
}

pub(crate) fn validate_sequence_shapes(tools_result: &Value) -> Result<(), String> {
    let tools = tools_result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| "tools/list omitted its tools array".to_owned())?;
    let edit = named_tool(tools, "coordinator_edit")?;
    let input = edit
        .get("inputSchema")
        .ok_or_else(|| "coordinator_edit omitted inputSchema".to_owned())?;
    require_property_names(
        input,
        &[
            "dependency_operations",
            "document_operations",
            "expected_generation",
            "expected_workspace_cursor",
            "path",
            "sequence_operations",
        ],
        "coordinator_edit input",
    )?;
    require_required_names(
        input,
        &["expected_generation", "path"],
        "coordinator_edit input",
    )?;
    require_array_bounds(
        input,
        "sequence_operations",
        1,
        128,
        "coordinator_edit sequence_operations",
    )?;
    let cursor_description = input
        .pointer("/properties/expected_workspace_cursor/description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !cursor_description.contains("Required when the sequence batch declares")
        || !cursor_description.contains("otherwise omitted")
    {
        return Err(format!(
            "coordinator_edit cursor rule is absent from compiled schema: {cursor_description:?}"
        ));
    }
    let dependency_description = input
        .pointer("/properties/dependency_operations/description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !dependency_description.contains("inapplicable to sequence authoring")
        || !dependency_description.contains("no writes")
    {
        return Err(format!(
            "coordinator_edit dependency rule is absent from compiled schema: {dependency_description:?}"
        ));
    }
    let operation_values = string_values_for_key(
        input
            .pointer("/properties/sequence_operations/items")
            .ok_or_else(|| "coordinator_edit omitted sequence operation items".to_owned())?,
        "operation",
    );
    let expected_operations = BTreeSet::from([
        "add_predecessor",
        "declare_cycle",
        "remove_cycle",
        "remove_predecessor",
        "revise_cycle",
    ]);
    if operation_values != expected_operations {
        return Err(format!(
            "coordinator_edit sequence operation union drift: {operation_values:?}"
        ));
    }

    let output = edit
        .get("outputSchema")
        .ok_or_else(|| "coordinator_edit omitted outputSchema".to_owned())?;
    let sequence_receipt = object_schema_with_property(output, "sequence_digest")?;
    require_property_names(
        sequence_receipt,
        &[
            "allocated_paths",
            "generation",
            "operation",
            "path",
            "sequence_digest",
            "workspace_cursor",
        ],
        "coordinator_edit sequence receipt",
    )?;
    require_required_names(
        sequence_receipt,
        &[
            "allocated_paths",
            "generation",
            "operation",
            "path",
            "sequence_digest",
            "workspace_cursor",
        ],
        "coordinator_edit sequence receipt",
    )?;
    let document_receipt = object_schema_with_property(output, "context_digest")?;
    require_property_names(
        document_receipt,
        &[
            "context_digest",
            "detail",
            "operation",
            "path",
            "publication_preparation",
            "review_report",
            "workspace_cursor",
        ],
        "coordinator_edit document receipt",
    )?;
    if sequence_receipt == document_receipt {
        return Err(
            "coordinator_edit receipt alternatives collapsed into one optional shape".into(),
        );
    }
    Ok(())
}

fn string_values_for_key<'a>(value: &'a Value, key: &str) -> BTreeSet<&'a str> {
    let mut values = BTreeSet::new();
    match value {
        Value::Object(object) => {
            if let Some(property) = object
                .get("properties")
                .and_then(Value::as_object)
                .and_then(|properties| properties.get(key))
            {
                if let Some(value) = property.get("const").and_then(Value::as_str) {
                    values.insert(value);
                }
                if let Some(variants) = property.get("enum").and_then(Value::as_array) {
                    values.extend(variants.iter().filter_map(Value::as_str));
                }
            }
            for nested in object.values() {
                values.extend(string_values_for_key(nested, key));
            }
        }
        Value::Array(array) => {
            for nested in array {
                values.extend(string_values_for_key(nested, key));
            }
        }
        _ => {}
    }
    values
}

pub(crate) fn validate_issue_shapes(tools_result: &Value) -> Result<(), String> {
    let tools = tools_result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| "tools/list omitted its tools array".to_owned())?;
    let create = named_tool(tools, "issue_create")?;
    let search = named_tool(tools, "issue_search")?;
    let read = named_tool(tools, "issue_read")?;
    let update = named_tool(tools, "issue_update")?;

    let create_input = create
        .get("inputSchema")
        .ok_or_else(|| "issue_create omitted inputSchema".to_owned())?;
    require_property_names(
        create_input,
        &["expected_issue_cursor", "rows"],
        "issue_create input",
    )?;
    require_required_names(
        create_input,
        &["expected_issue_cursor", "rows"],
        "issue_create input",
    )?;
    require_array_bounds(create_input, "rows", 1, 512, "issue_create rows")?;
    let create_row = create_input
        .pointer("/properties/rows/items")
        .ok_or_else(|| "issue_create omitted row schema".to_owned())?;
    require_property_names(
        create_row,
        &[
            "attributes",
            "body",
            "labels",
            "path",
            "priority",
            "references",
            "title",
        ],
        "issue_create row",
    )?;
    require_required_names(
        create_row,
        &[
            "attributes",
            "body",
            "labels",
            "path",
            "priority",
            "references",
            "title",
        ],
        "issue_create row",
    )?;
    require_string_bounds(create_row, "title", 1, 512, "issue_create title")?;
    require_string_bounds(create_row, "body", 1, 16_384, "issue_create body")?;
    let create_output = create
        .get("outputSchema")
        .ok_or_else(|| "issue_create omitted outputSchema".to_owned())?;
    require_property_names(
        create_output,
        &["issue_cursor", "items", "operation"],
        "issue_create output",
    )?;
    require_required_names(
        create_output,
        &["issue_cursor", "items", "operation"],
        "issue_create output",
    )?;

    let search_input = search
        .get("inputSchema")
        .ok_or_else(|| "issue_search omitted inputSchema".to_owned())?;
    require_property_names(
        search_input,
        &[
            "after",
            "attributes",
            "include_descendants",
            "issue_cursor",
            "labels_all",
            "labels_any",
            "limit",
            "priorities",
            "query",
            "scope",
            "sort",
            "states",
        ],
        "issue_search input",
    )?;
    require_required_names(
        search_input,
        &["include_descendants", "limit", "scope", "sort"],
        "issue_search input",
    )?;
    require_numeric_bounds(search_input, "limit", 1, 128, "issue_search limit")?;
    if search.get("outputSchema").is_some() {
        return Err("issue_search must expose exactly one concise text representation".to_owned());
    }

    let read_input = read
        .get("inputSchema")
        .ok_or_else(|| "issue_read omitted inputSchema".to_owned())?;
    require_property_names(
        read_input,
        &["activity_after", "issue_cursor", "issue_id", "limit"],
        "issue_read input",
    )?;
    require_required_names(read_input, &["issue_id", "limit"], "issue_read input")?;
    require_numeric_bounds(read_input, "limit", 1, 128, "issue_read limit")?;
    let read_output = read
        .get("outputSchema")
        .ok_or_else(|| "issue_read omitted outputSchema".to_owned())?;
    require_property_names(
        read_output,
        &["activity", "issue", "mutation_guard", "next"],
        "issue_read output",
    )?;
    require_required_names(
        read_output,
        &["activity", "issue", "mutation_guard"],
        "issue_read output",
    )?;

    let update_input = update
        .get("inputSchema")
        .ok_or_else(|| "issue_update omitted inputSchema".to_owned())?;
    require_property_names(
        update_input,
        &["expected_issue_cursor", "rows"],
        "issue_update input",
    )?;
    require_required_names(
        update_input,
        &["expected_issue_cursor", "rows"],
        "issue_update input",
    )?;
    require_array_bounds(update_input, "rows", 1, 128, "issue_update rows")?;
    let update_row = update_input
        .pointer("/properties/rows/items")
        .ok_or_else(|| "issue_update omitted row schema".to_owned())?;
    require_property_names(
        update_row,
        &["actions", "expected_revision", "issue_id"],
        "issue_update row",
    )?;
    require_required_names(
        update_row,
        &["actions", "expected_revision", "issue_id"],
        "issue_update row",
    )?;
    require_array_bounds(update_row, "actions", 1, 16, "issue_update actions")?;
    let update_output = update
        .get("outputSchema")
        .ok_or_else(|| "issue_update omitted outputSchema".to_owned())?;
    require_property_names(
        update_output,
        &["issue_cursor", "items", "operation"],
        "issue_update output",
    )?;
    require_required_names(
        update_output,
        &["issue_cursor", "items", "operation"],
        "issue_update output",
    )
}

fn require_array_bounds(
    schema: &Value,
    property: &str,
    minimum: u64,
    maximum: u64,
    label: &str,
) -> Result<(), String> {
    let value = schema
        .pointer(&format!("/properties/{property}"))
        .ok_or_else(|| format!("{label} omitted schema"))?;
    if value.get("minItems").and_then(Value::as_u64) != Some(minimum)
        || value.get("maxItems").and_then(Value::as_u64) != Some(maximum)
    {
        return Err(format!("{label} bounds drift: {value}"));
    }
    Ok(())
}

fn require_string_bounds(
    schema: &Value,
    property: &str,
    minimum: u64,
    maximum: u64,
    label: &str,
) -> Result<(), String> {
    let value = schema
        .pointer(&format!("/properties/{property}"))
        .ok_or_else(|| format!("{label} omitted schema"))?;
    if value.get("minLength").and_then(Value::as_u64) != Some(minimum)
        || value.get("maxLength").and_then(Value::as_u64) != Some(maximum)
    {
        return Err(format!("{label} bounds drift: {value}"));
    }
    Ok(())
}

fn require_numeric_bounds(
    schema: &Value,
    property: &str,
    minimum: u64,
    maximum: u64,
    label: &str,
) -> Result<(), String> {
    let value = schema
        .pointer(&format!("/properties/{property}"))
        .ok_or_else(|| format!("{label} omitted schema"))?;
    if value.get("minimum").and_then(Value::as_u64) != Some(minimum)
        || value.get("maximum").and_then(Value::as_u64) != Some(maximum)
    {
        return Err(format!("{label} bounds drift: {value}"));
    }
    Ok(())
}

fn named_tool<'a>(tools: &'a [Value], name: &str) -> Result<&'a Value, String> {
    tools
        .iter()
        .find(|tool| tool.get("name").and_then(Value::as_str) == Some(name))
        .ok_or_else(|| format!("tools/list omitted {name}"))
}

fn object_schema_with_property<'a>(schema: &'a Value, property: &str) -> Result<&'a Value, String> {
    if schema
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|properties| properties.contains_key(property))
    {
        return Ok(schema);
    }
    for branch in ["anyOf", "oneOf"] {
        if let Some(found) = schema
            .get(branch)
            .and_then(Value::as_array)
            .and_then(|options| {
                options
                    .iter()
                    .find_map(|option| object_schema_with_property(option, property).ok())
            })
        {
            return Ok(found);
        }
    }
    Err(format!(
        "schema omitted closed object property {property}: {schema}"
    ))
}

fn require_property_names(schema: &Value, expected: &[&str], label: &str) -> Result<(), String> {
    let observed = schema
        .get("properties")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{label} omitted properties"))?
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if observed != expected || schema.get("additionalProperties") != Some(&Value::Bool(false)) {
        return Err(format!(
            "{label} is not the expected closed shape: expected {expected:?}, observed {observed:?}"
        ));
    }
    Ok(())
}

fn require_required_names(schema: &Value, expected: &[&str], label: &str) -> Result<(), String> {
    let observed = schema
        .get("required")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{label} omitted required fields"))?
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if observed != expected {
        return Err(format!(
            "{label} required fields drift: expected {expected:?}, observed {observed:?}"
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
    if schema.get("type").and_then(Value::as_str) == Some("object") {
        if !schema.contains_key("properties")
            && !schema
                .get("oneOf")
                .or_else(|| schema.get("anyOf"))
                .and_then(Value::as_array)
                .is_some_and(|alternatives| {
                    !alternatives.is_empty()
                        && alternatives.iter().all(|alternative| {
                            alternative.get("type").and_then(Value::as_str) == Some("object")
                                && alternative.get("properties").is_some_and(Value::is_object)
                                && alternative.get("additionalProperties")
                                    == Some(&Value::Bool(false))
                        })
                })
        {
            return Err(format!("{name} {field} has an open schema shape at $"));
        }
    } else {
        let alternatives = schema
            .get("oneOf")
            .or_else(|| schema.get("anyOf"))
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{name} {field} root is not a closed object or object union"))?;
        if alternatives.is_empty()
            || alternatives.iter().any(|alternative| {
                alternative.get("type").and_then(Value::as_str) != Some("object")
                    || !alternative.get("properties").is_some_and(Value::is_object)
                    || alternative.get("additionalProperties") != Some(&Value::Bool(false))
            })
        {
            return Err(format!(
                "{name} {field} root object union contains an open alternative"
            ));
        }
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
