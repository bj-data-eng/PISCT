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

pub(crate) const EXPECTED_TOOLS: [ExpectedTool; 26] = [
    expected_tool(
        "admin_correct",
        false,
        true,
        false,
        false,
        0x6a1c_bd3d_4e34_fa3a,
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
        "coordinator_issue",
        false,
        false,
        true,
        false,
        0x421e_070d_04a7_a8d2,
        0x691b_2c97_62b0_daab,
    ),
    expected_tool(
        "coordinator_edit",
        false,
        false,
        false,
        false,
        0xe696_a1a0_1539_90d5,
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
        0xba2b_19d7_2963_f07d,
        0xfd28_c153_eade_7cd6,
    ),
    expected_tool(
        "coordinator_prompt",
        true,
        false,
        true,
        false,
        0xe8ba_f8ff_c697_ef3e,
        0xa9f0_0369_2d39_07a6,
    ),
    expected_tool(
        "coordinator_publish",
        false,
        true,
        false,
        true,
        0x3986_150c_dcff_5739,
        0xa798_98a5_fe04_da4f,
    ),
    expected_tool(
        "coordinator_reopen",
        false,
        false,
        true,
        false,
        0x034b_d0de_56ac_7808,
        0x822c_8ade_95a9_30d2,
    ),
    expected_tool(
        "coordinator_start",
        false,
        false,
        true,
        false,
        0xf99e_f9d5_c9e3_e459,
        0x482a_f8c6_fd94_62ce,
    ),
    expected_tool(
        "coordinator_status",
        true,
        false,
        true,
        false,
        0xe7e7_33d3_321c_8c61,
        0x75e8_aef9_1091_dda3,
    ),
    expected_tool(
        "coordinator_submit",
        false,
        false,
        false,
        false,
        0xb0b3_c4e4_eeb1_6fae,
        0xc5b8_ac64_5fac_f459,
    ),
    expected_tool(
        "coordinator_verify",
        false,
        false,
        true,
        false,
        0xd651_1565_c9e9_9acf,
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
        0xd76e_82f7_c7ac_8a62,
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
        "issue_read",
        true,
        false,
        true,
        false,
        0xe238_d434_9301_af66,
        0x06e0_9239_5c46_66fe,
    ),
    expected_tool(
        "reviewer_prompt",
        true,
        false,
        true,
        false,
        0x9da7_631f_0988_ad5f,
        0x8cc0_e69b_1167_d3ea,
    ),
    expected_tool(
        "reviewer_verify",
        true,
        false,
        true,
        false,
        0xd191_c386_d35f_656c,
        0xe024_4715_4fc1_f1be,
    ),
    expected_tool(
        "tool_help",
        true,
        false,
        true,
        false,
        0xbf70_55cd_ce21_db81,
        0x58b8_9872_1e20_401c,
    ),
    expected_tool(
        "worker_prompt",
        true,
        false,
        true,
        false,
        0x8f9a_e654_5074_b721,
        0xc1e8_643d_d7e5_f5ad,
    ),
    expected_tool(
        "worker_verify",
        true,
        false,
        true,
        false,
        0x3062_55fc_b911_b178,
        0xccdb_05e7_9c67_4786,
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

pub(crate) fn validate_issue_shapes(tools_result: &Value) -> Result<(), String> {
    let tools = tools_result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| "tools/list omitted its tools array".to_owned())?;
    let mutation = named_tool(tools, "coordinator_issue")?;
    let read = named_tool(tools, "issue_read")?;

    let mutation_input = mutation
        .get("inputSchema")
        .ok_or_else(|| "coordinator_issue omitted inputSchema".to_owned())?;
    require_property_names(mutation_input, &["command"], "coordinator_issue input")?;
    require_required_names(mutation_input, &["command"], "coordinator_issue input")?;
    let command = mutation_input
        .pointer("/properties/command")
        .ok_or_else(|| "coordinator_issue omitted command schema".to_owned())?;
    require_discriminator_values(
        command,
        "operation",
        &["comment", "create", "edit", "transition"],
        "coordinator_issue command",
    )?;
    let create = object_schema_with_property(command, "title")?;
    if create
        .pointer("/properties/title/maxLength")
        .and_then(Value::as_u64)
        != Some(512)
        || create
            .pointer("/properties/detail/maxLength")
            .and_then(Value::as_u64)
            != Some(16_384)
    {
        return Err("coordinator_issue content bounds drift".to_owned());
    }
    let mutation_output = mutation
        .get("outputSchema")
        .ok_or_else(|| "coordinator_issue omitted outputSchema".to_owned())?;
    require_property_names(
        mutation_output,
        &[
            "issue_cursor",
            "issue_id",
            "operation",
            "path",
            "priority",
            "revision",
            "state",
        ],
        "coordinator_issue output",
    )?;

    let read_input = read
        .get("inputSchema")
        .ok_or_else(|| "issue_read omitted inputSchema".to_owned())?;
    require_property_names(read_input, &["format", "path", "query"], "issue_read input")?;
    require_required_names(read_input, &["path", "query"], "issue_read input")?;
    let query = read_input
        .pointer("/properties/query")
        .ok_or_else(|| "issue_read omitted query schema".to_owned())?;
    require_discriminator_values(query, "kind", &["detail", "list"], "issue_read query")?;
    for property in ["include_descendants", "history_after_revision"] {
        let branch = object_schema_with_property(query, property)?;
        if branch
            .pointer("/properties/limit/minimum")
            .and_then(Value::as_u64)
            != Some(1)
            || branch
                .pointer("/properties/limit/maximum")
                .and_then(Value::as_u64)
                != Some(128)
        {
            return Err(format!("issue_read {property} limit bounds drift"));
        }
    }
    let read_output = read
        .get("outputSchema")
        .ok_or_else(|| "issue_read omitted outputSchema".to_owned())?;
    require_property_names(
        read_output,
        &["issue_cursor", "path", "result"],
        "issue_read output",
    )?;
    require_discriminator_values(
        read_output
            .pointer("/properties/result")
            .ok_or_else(|| "issue_read output omitted result schema".to_owned())?,
        "kind",
        &["detail", "list"],
        "issue_read result",
    )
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

fn require_discriminator_values(
    schema: &Value,
    property: &str,
    expected: &[&str],
    label: &str,
) -> Result<(), String> {
    fn collect<'a>(value: &'a Value, property: &str, values: &mut BTreeSet<&'a str>) {
        match value {
            Value::Object(object) => {
                if let Some(value) = object
                    .get("properties")
                    .and_then(|properties| properties.get(property))
                    .and_then(|property| property.get("const"))
                    .and_then(Value::as_str)
                {
                    values.insert(value);
                }
                for nested in object.values() {
                    collect(nested, property, values);
                }
            }
            Value::Array(array) => {
                for nested in array {
                    collect(nested, property, values);
                }
            }
            _ => {}
        }
    }

    let mut observed = BTreeSet::new();
    collect(schema, property, &mut observed);
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if observed != expected {
        return Err(format!(
            "{label} discriminator drift: expected {expected:?}, observed {observed:?}"
        ));
    }
    Ok(())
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
