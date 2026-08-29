use super::support::*;
use super::*;

#[test]
fn materialization_size_failures_use_closed_nonretryable_codes() {
    for (error, expected) in [
        (
            LifecycleError::MaterializationRequestTooLarge {
                maximum: MAX_PUBLIC_PAYLOAD_BYTES,
                observed: MAX_PUBLIC_PAYLOAD_BYTES + 1,
            },
            "request_too_large",
        ),
        (
            LifecycleError::MaterializationResponseTooLarge {
                maximum: MAX_PUBLIC_PAYLOAD_BYTES,
                observed: MAX_PUBLIC_PAYLOAD_BYTES + 1,
            },
            "response_too_large",
        ),
    ] {
        let ToolError::Authority(failure) = create_lifecycle_error(error, None, None, None) else {
            panic!("materialization size failure used the wrong envelope");
        };
        assert_eq!(failure.failure.code, expected);
        assert!(!failure.failure.retryable);
    }
}

#[test]
fn materialization_authority_failure_remains_nonretryable() {
    let cycle = HierarchyPath::parse("P02/I01/S01/C02").expect("cycle");
    let sequence = HierarchyPath::parse("P02/I01/S01").expect("sequence");
    let failure = tool_failure_json(materialize_cycle_error(
        LifecycleError::AuthorizationDenied("review authority does not match".into()),
        &cycle,
        &sequence,
        None,
        None,
    ));

    assert_eq!(failure["code"], "authorization_denied");
    assert_eq!(failure["retryable"], false);
    assert!(failure.get("requested_cursor").is_none());
    assert!(failure.get("current_cursor").is_none());
    assert!(failure.get("recovery").is_none());
}

#[test]
fn invalid_dashboard_binding_preserves_parse_source_and_readable_display() {
    let error = validate_dashboard_info(&DashboardInfo {
        dashboard_url: "http://not-an-address/dashboard".into(),
        binding: "not-an-address".into(),
        local_only: true,
    })
    .expect_err("invalid dashboard binding");

    assert_eq!(error.to_string(), "dashboard binding is invalid");
    let source = error.source().expect("dashboard address parse source");
    assert!(source.downcast_ref::<std::net::AddrParseError>().is_some());
    assert_eq!(source.to_string(), "invalid socket address syntax");
}

pub(crate) fn verify_compiled_source_contains_no_presentation_selector_authority() {
    for (path, source) in [
        ("role.rs", include_str!("../role.rs")),
        ("read_output.rs", include_str!("../read_output.rs")),
        ("mcp.rs", include_str!("../mcp.rs")),
        (
            "command_boundary.rs",
            include_str!("../command_boundary.rs"),
        ),
        ("dashboard.rs", include_str!("../dashboard.rs")),
    ] {
        for forbidden in [
            "ReadFormat",
            "format: Option<",
            "request.format",
            "read_response(",
            "_removed_presentation_selector",
            "impl CompactRead for DashboardOpenResult",
        ] {
            assert!(
                !source.contains(forbidden),
                "{path} retained presentation-selector authority {forbidden:?}"
            );
        }
    }
}

fn object_property_names(value: &serde_json::Value) -> BTreeSet<&str> {
    value
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .expect("object schema properties")
        .keys()
        .map(String::as_str)
        .collect()
}

fn required_property_names(value: &serde_json::Value) -> BTreeSet<&str> {
    value
        .get("required")
        .and_then(serde_json::Value::as_array)
        .expect("object schema required fields")
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect()
}

fn contains_schema_key(value: &serde_json::Value, expected: &str) -> bool {
    match value {
        serde_json::Value::Object(object) => {
            object.contains_key(expected)
                || object
                    .values()
                    .any(|nested| contains_schema_key(nested, expected))
        }
        serde_json::Value::Array(array) => array
            .iter()
            .any(|nested| contains_schema_key(nested, expected)),
        _ => false,
    }
}

fn schema_evaluates(instance: &serde_json::Value, schema: &serde_json::Value) -> bool {
    let Some(schema) = schema.as_object() else {
        return schema.as_bool().unwrap_or(false);
    };
    if let Some(kind) = schema.get("type").and_then(serde_json::Value::as_str) {
        let matches = match kind {
            "array" => instance.is_array(),
            "boolean" => instance.is_boolean(),
            "integer" => instance.as_i64().is_some() || instance.as_u64().is_some(),
            "null" => instance.is_null(),
            "number" => instance.is_number(),
            "object" => instance.is_object(),
            "string" => instance.is_string(),
            _ => false,
        };
        if !matches {
            return false;
        }
    }
    if schema.get("const").is_some_and(|value| value != instance)
        || schema
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|values| !values.contains(instance))
    {
        return false;
    }
    for keyword in ["allOf"] {
        if schema
            .get(keyword)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|branches| {
                !branches
                    .iter()
                    .all(|branch| schema_evaluates(instance, branch))
            })
        {
            return false;
        }
    }
    if schema
        .get("anyOf")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|branches| {
            !branches
                .iter()
                .any(|branch| schema_evaluates(instance, branch))
        })
    {
        return false;
    }
    if schema
        .get("oneOf")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|branches| {
            branches
                .iter()
                .filter(|branch| schema_evaluates(instance, branch))
                .count()
                != 1
        })
    {
        return false;
    }
    if let Some(instance) = instance.as_object() {
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object);
        if schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|required| {
                required.iter().any(|name| {
                    name.as_str()
                        .is_none_or(|name| !instance.contains_key(name))
                })
            })
        {
            return false;
        }
        for (name, value) in instance {
            if let Some(property) = properties.and_then(|properties| properties.get(name)) {
                if !schema_evaluates(value, property) {
                    return false;
                }
            } else if schema.get("additionalProperties") == Some(&serde_json::Value::Bool(false)) {
                return false;
            }
        }
    }
    if let Some(instance) = instance.as_array() {
        if schema
            .get("minItems")
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|minimum| instance.len() < minimum as usize)
            || schema
                .get("maxItems")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|maximum| instance.len() > maximum as usize)
        {
            return false;
        }
        if let Some(items) = schema.get("items")
            && !instance.iter().all(|value| schema_evaluates(value, items))
        {
            return false;
        }
    }
    if let Some(instance) = instance.as_str()
        && (schema
            .get("minLength")
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|minimum| instance.chars().count() < minimum as usize)
            || schema
                .get("maxLength")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|maximum| instance.chars().count() > maximum as usize))
    {
        return false;
    }
    if let Some(instance) = instance.as_u64()
        && (schema
            .get("minimum")
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|minimum| instance < minimum)
            || schema
                .get("maximum")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|maximum| instance > maximum))
    {
        return false;
    }
    true
}

fn assert_closed_schema(value: &serde_json::Value, tool: &str) {
    match value {
        serde_json::Value::Object(object) => {
            assert!(
                !object.contains_key("$ref"),
                "{tool} contains a schema reference"
            );
            if object.get("type").and_then(serde_json::Value::as_str) == Some("array") {
                assert!(
                    object.contains_key("items") || object.contains_key("prefixItems"),
                    "{tool} contains an unconstrained array"
                );
            }
            for nested in object.values() {
                assert_closed_schema(nested, tool);
            }
        }
        serde_json::Value::Array(values) => {
            for nested in values {
                assert_closed_schema(nested, tool);
            }
        }
        _ => {}
    }
}

#[test]
fn sequence_operation_schema_is_closed_bounded_and_exact() {
    verify_sequence_operation_schema_is_closed_bounded_and_exact();
}

#[test]
fn direct_reopen_schema_is_closed_bounded_and_exact() {
    verify_direct_reopen_schema_is_closed_bounded_and_exact();
}

pub(crate) fn verify_direct_reopen_schema_is_closed_bounded_and_exact() {
    use crate::coordination::role::direct_reopen_contract::{
        CoordinatorReopenRequest, CoordinatorReopenResult,
    };

    fn assert_every_object_is_closed(schema: &serde_json::Value, name: &str) {
        match schema {
            serde_json::Value::Object(object) => {
                if object.contains_key("properties") {
                    assert_eq!(
                        object.get("additionalProperties"),
                        Some(&serde_json::Value::Bool(false)),
                        "{name} contains an open object: {schema}"
                    );
                }
                for nested in object.values() {
                    assert_every_object_is_closed(nested, name);
                }
            }
            serde_json::Value::Array(values) => {
                for nested in values {
                    assert_every_object_is_closed(nested, name);
                }
            }
            _ => {}
        }
    }

    let input = serde_json::Value::Object(
        rmcp::handler::server::tool::schema_for_input::<CoordinatorReopenRequest>()
            .expect("direct reopen input schema")
            .as_ref()
            .clone(),
    );
    let output = serde_json::Value::Object(
        rmcp::handler::server::tool::schema_for_output::<CoordinatorReopenResult>()
            .as_ref()
            .clone(),
    );
    assert_eq!(
        object_property_names(&input),
        BTreeSet::from(["expected_generation", "path", "reason"])
    );
    assert_eq!(
        required_property_names(&input),
        object_property_names(&input)
    );
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(input["properties"]["expected_generation"]["minimum"], 1);
    assert_eq!(
        input["properties"]["expected_generation"]["maximum"],
        i64::MAX
    );
    assert_eq!(input["properties"]["reason"]["minLength"], 1);
    assert_eq!(input["properties"]["reason"]["maxLength"], 2_048);

    assert_eq!(
        object_property_names(&output),
        BTreeSet::from([
            "from_generation",
            "invalidated_reviews",
            "kind",
            "opened_reconciliation",
            "operation",
            "path",
            "project_path",
            "reseeded_actions",
            "retained_sibling_receipt_count",
            "to_generation",
            "workspace_cursor",
        ])
    );
    assert_eq!(
        required_property_names(&output),
        object_property_names(&output)
    );
    assert_eq!(output["additionalProperties"], false);
    for collection in [
        "opened_reconciliation",
        "invalidated_reviews",
        "reseeded_actions",
    ] {
        assert_eq!(output["properties"][collection]["maxItems"], 4_096);
    }
    assert_eq!(output["properties"]["from_generation"]["minimum"], 1);
    assert_eq!(output["properties"]["to_generation"]["minimum"], 1);
    assert!(contains_string_enum(
        &output,
        &BTreeSet::from(["project", "initiative", "sequence", "cycle", "task"])
    ));
    assert!(contains_string_enum(&output, &BTreeSet::from(["reopened"])));
    assert_closed_schema(&input, "direct reopen input");
    assert_every_object_is_closed(&input, "direct reopen input");
    assert_every_object_is_closed(&output, "direct reopen output");
}

pub(crate) fn verify_sequence_operation_schema_is_closed_bounded_and_exact() {
    use crate::coordination::role::SequenceEditInput;

    #[derive(rmcp::schemars::JsonSchema)]
    #[schemars(deny_unknown_fields)]
    struct SequenceOperationsSchema {
        #[schemars(length(min = 1, max = 128))]
        sequence_operations: Vec<SequenceEditInput>,
    }

    let schema = serde_json::Value::Object(
        rmcp::handler::server::tool::schema_for_input::<SequenceOperationsSchema>()
            .expect("sequence edit input schema")
            .as_ref()
            .clone(),
    );
    let schema_fixture = SequenceOperationsSchema {
        sequence_operations: Vec::new(),
    };
    let _ = schema_fixture.sequence_operations;
    assert_eq!(
        schema.get("additionalProperties"),
        Some(&serde_json::json!(false))
    );
    assert_eq!(
        discriminator_values(&schema, "operation"),
        BTreeSet::from([
            "add_predecessor",
            "declare_cycle",
            "remove_cycle",
            "remove_predecessor",
            "revise_cycle",
        ])
    );
    assert!(contains_schema_key(&schema, "maxItems"));
    assert!(contains_schema_key(&schema, "maxLength"));
    let encoded = schema.to_string();
    assert!(!encoded.contains("additionalProperties\":true"));
    assert_eq!(encoded.matches("additionalProperties\":false").count(), 7);
    let declaration = object_schema_with_property(&schema, "specification_sections")
        .expect("declare_cycle schema");
    assert_eq!(
        declaration.pointer("/properties/specification_sections/items/$ref"),
        Some(&serde_json::json!("#/$defs/SpecificationSectionInput"))
    );
    let target = schema
        .pointer("/$defs/SpecificationSectionInput")
        .expect("typed specification target schema");
    assert_eq!(
        object_property_names(target),
        BTreeSet::from(["path", "section_id"])
    );
    assert_eq!(target["additionalProperties"], false);
    assert_eq!(
        required_property_names(target),
        BTreeSet::from(["path", "section_id"])
    );
    assert!(!encoded.contains("P09-S09.2"));
}

#[test]
fn issue_protocol_shapes_are_closed_tagged_and_bounded() {
    use crate::coordination::role::issue_contract::{
        IssueCreateRequest, IssueCreateResult, IssueReadRequest, IssueReadResult,
        IssueSearchRequest, IssueUpdateRequest, IssueUpdateResult,
    };

    fn input_schema<T: schemars::JsonSchema + 'static>() -> serde_json::Value {
        serde_json::Value::Object(
            rmcp::handler::server::tool::schema_for_input::<T>()
                .expect("issue input schema")
                .as_ref()
                .clone(),
        )
    }

    fn output_schema<T: schemars::JsonSchema + 'static>() -> serde_json::Value {
        serde_json::Value::Object(
            rmcp::handler::server::tool::schema_for_output::<T>()
                .as_ref()
                .clone(),
        )
    }

    let schemas = [
        input_schema::<IssueCreateRequest>(),
        input_schema::<IssueSearchRequest>(),
        input_schema::<IssueReadRequest>(),
        input_schema::<IssueUpdateRequest>(),
        output_schema::<IssueCreateResult>(),
        output_schema::<IssueReadResult>(),
        output_schema::<IssueUpdateResult>(),
    ];
    for schema in &schemas {
        assert_eq!(
            schema.get("additionalProperties"),
            Some(&serde_json::json!(false))
        );
    }
    assert_eq!(schemas[0]["properties"]["rows"]["maxItems"], 512);
    assert_eq!(schemas[3]["properties"]["rows"]["maxItems"], 128);
    assert_eq!(schemas[2]["properties"]["limit"]["maximum"], 128);
}

fn object_schema_with_property<'a>(
    value: &'a serde_json::Value,
    property: &str,
) -> Option<&'a serde_json::Value> {
    if value.get("type").and_then(serde_json::Value::as_str) == Some("object")
        && value
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .is_some_and(|properties| properties.contains_key(property))
    {
        return Some(value);
    }
    match value {
        serde_json::Value::Object(object) => object
            .values()
            .find_map(|nested| object_schema_with_property(nested, property)),
        serde_json::Value::Array(values) => values
            .iter()
            .find_map(|nested| object_schema_with_property(nested, property)),
        _ => None,
    }
}

fn object_schemas_with_property<'a>(
    value: &'a serde_json::Value,
    property: &str,
    matches: &mut Vec<&'a serde_json::Value>,
) {
    if value.get("type").and_then(serde_json::Value::as_str) == Some("object")
        && value
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .is_some_and(|properties| properties.contains_key(property))
    {
        matches.push(value);
    }
    match value {
        serde_json::Value::Object(object) => {
            for nested in object.values() {
                object_schemas_with_property(nested, property, matches);
            }
        }
        serde_json::Value::Array(values) => {
            for nested in values {
                object_schemas_with_property(nested, property, matches);
            }
        }
        _ => {}
    }
}

fn contains_string_enum(value: &serde_json::Value, expected: &BTreeSet<&str>) -> bool {
    match value {
        serde_json::Value::Object(object) => {
            let matches_here = object
                .get("enum")
                .and_then(serde_json::Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .collect()
                })
                .is_some_and(|values: BTreeSet<_>| &values == expected);
            matches_here
                || object
                    .values()
                    .any(|nested| contains_string_enum(nested, expected))
        }
        serde_json::Value::Array(values) => values
            .iter()
            .any(|nested| contains_string_enum(nested, expected)),
        _ => false,
    }
}

fn stage_enum_occurrences(value: &serde_json::Value, expected: &[serde_json::Value]) -> usize {
    match value {
        serde_json::Value::Object(object) => {
            usize::from(
                object
                    .get("enum")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|values| values == expected),
            ) + object
                .values()
                .map(|nested| stage_enum_occurrences(nested, expected))
                .sum::<usize>()
        }
        serde_json::Value::Array(values) => values
            .iter()
            .map(|nested| stage_enum_occurrences(nested, expected))
            .sum(),
        _ => 0,
    }
}

#[tokio::test]
async fn production_mcp_stage_schema_matches_workflow() {
    let workflow = crate::coordination::workflow::active_workflow().expect("production workflow");
    let workflow_schema = serde_json::to_value(
        crate::coordination::workflow::workflow_lifecycle_stage_schema(workflow),
    )
    .expect("workflow stage schema");
    let expected = workflow_schema["enum"]
        .as_array()
        .expect("workflow stage enumeration");
    assert_eq!(expected.len(), 15);

    let service = provenance_bound_test_service().await;
    assert_eq!(service.routed_tool_names().len(), 28);
    let connection = service
        .store_for_test()
        .database
        .connect()
        .expect("metadata connection");
    let mut metadata = connection
        .sql_query(
            "SELECT value FROM coordination_schema_metadata
             WHERE key = 'workflow_contract_digest'",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("workflow metadata query");
    let stored_workflow_digest = metadata
        .next()
        .await
        .expect("workflow metadata row")
        .map(|row| row.get::<String>(0).expect("workflow metadata value"));
    let workflow_digest = workflow.contract_digest().expect("workflow digest");
    assert_eq!(
        stored_workflow_digest.as_deref(),
        Some(workflow_digest.as_str())
    );

    let occurrences = service
        .tool_router
        .map
        .values()
        .map(|route| {
            let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
            let output = route
                .attr
                .output_schema
                .as_ref()
                .map(|schema| serde_json::Value::Object(schema.as_ref().clone()));
            stage_enum_occurrences(&input, expected)
                + output
                    .as_ref()
                    .map_or(0, |schema| stage_enum_occurrences(schema, expected))
        })
        .sum::<usize>();
    assert!(
        occurrences > 0,
        "tools/list omitted workflow-owned stage schemas"
    );
}

#[tokio::test]
async fn compiled_registry_exposes_twenty_eight_tools() {
    use crate::coordination::role::{
        ActionStatusView, AssignmentView, PlanningStatusView, PromptEnvelope, ScopedStatusView,
        VerificationBundle,
    };

    fn output_schema<T: schemars::JsonSchema + 'static>() -> serde_json::Value {
        serde_json::Value::Object(
            rmcp::handler::server::tool::schema_for_output::<T>()
                .as_ref()
                .clone(),
        )
    }

    let lifecycle_stages = BTreeSet::from([
        "directive",
        "planning_draft",
        "planning_review",
        "implementation",
        "task_review",
        "holistic_cycle_review",
        "cycle_publication",
        "cycle_cleanup",
        "initiative_review",
        "sprawl_review",
        "project_finalization",
        "project_review",
        "generated_planning_snapshot",
        "authorized_publication",
        "complete",
    ]);
    for (name, schema) in [
        ("AssignmentView", output_schema::<AssignmentView>()),
        ("PromptEnvelope", output_schema::<PromptEnvelope>()),
        ("VerificationBundle", output_schema::<VerificationBundle>()),
        ("PlanningStatusView", output_schema::<PlanningStatusView>()),
        ("ActionStatusView", output_schema::<ActionStatusView>()),
        ("ScopedStatusView", output_schema::<ScopedStatusView>()),
    ] {
        assert!(
            contains_string_enum(&schema, &lifecycle_stages),
            "{name} must expose the complete lifecycle-stage enum"
        );
    }

    let scoped = output_schema::<ScopedStatusView>();
    assert_eq!(
        object_property_names(&scoped),
        BTreeSet::from([
            "actions",
            "closure",
            "current_changes_requested_evidence_count",
            "current_clean_evidence_count",
            "finding_count",
            "findings",
            "findings_truncated",
            "generated_operation",
            "git_evidence",
            "lifecycle_stage",
            "planning",
            "publication",
            "reconciliation",
            "review_records",
            "scope",
        ])
    );
    assert_eq!(ToolName::ALL.len(), 28);
    assert_eq!(
        "coordinator_reopen".parse::<ToolName>(),
        Ok(ToolName::CoordinatorReopen)
    );
    let service = provenance_bound_test_service().await;
    assert_eq!(service.routed_tool_names().len(), 28);
    assert!(
        service
            .routed_tool_names()
            .iter()
            .any(|name| name == "coordinator_reopen")
    );

    let reopen =
        CoordinationService::describe_tool(ToolName::CoordinatorReopen).expect("reopen descriptor");
    let input = serde_json::Value::Object(reopen.tool().input_schema.as_ref().clone());
    let output = serde_json::Value::Object(
        reopen
            .tool()
            .output_schema
            .as_ref()
            .expect("reopen output schema")
            .as_ref()
            .clone(),
    );
    assert_eq!(
        object_property_names(&input),
        BTreeSet::from(["expected_generation", "path", "reason"])
    );
    assert_eq!(
        required_property_names(&input),
        object_property_names(&input)
    );
    assert_eq!(
        object_property_names(&output),
        BTreeSet::from([
            "from_generation",
            "invalidated_reviews",
            "kind",
            "opened_reconciliation",
            "operation",
            "path",
            "project_path",
            "reseeded_actions",
            "retained_sibling_receipt_count",
            "to_generation",
            "workspace_cursor",
        ])
    );
    assert_eq!(
        required_property_names(&output),
        object_property_names(&output)
    );
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(output["additionalProperties"], false);
    assert_eq!(
        input["properties"]["expected_generation"]["maximum"],
        i64::MAX
    );
    assert_eq!(input["properties"]["expected_generation"]["minimum"], 1);
    assert_eq!(input["properties"]["reason"]["maxLength"], 2_048);
    assert!(contains_string_enum(&output, &BTreeSet::from(["reopened"])));
    let annotations = reopen.tool().annotations.as_ref().expect("annotations");
    assert_eq!(annotations.read_only_hint, Some(false));
    assert_eq!(annotations.destructive_hint, Some(false));
    assert_eq!(annotations.idempotent_hint, Some(true));
    assert_eq!(annotations.open_world_hint, Some(false));
    let help = reopen.compact();
    assert!(help.contains("project, initiative, sequence, cycle, or task"));
    assert!(help.contains("byte-equivalent receipt"));
}

#[tokio::test]
async fn router_schema_exposes_exact_unified_closure_contract_without_live_author_values() {
    let service = provenance_bound_test_service().await;
    assert_eq!(service.routed_tool_names().len(), 28);

    let mut live_contract = String::new();
    for (name, route) in &service.tool_router.map {
        live_contract.push_str(name.as_ref());
        live_contract.push_str(
            &serde_json::to_string(route.attr.input_schema.as_ref()).expect("input schema JSON"),
        );
        if let Some(output) = &route.attr.output_schema {
            live_contract
                .push_str(&serde_json::to_string(output.as_ref()).expect("output schema JSON"));
        }
        let tool = name
            .as_ref()
            .parse::<ToolName>()
            .expect("registered tool name");
        live_contract.push_str(
            &CoordinationService::describe_tool(tool)
                .expect("registered tool descriptor")
                .compact(),
        );
    }
    assert!(!live_contract.contains("\"author\""));
    assert!(!live_contract.contains("authored_planning"));

    let status =
        serde_json::Value::Object(
            rmcp::handler::server::tool::schema_for_output::<
                crate::coordination::role::ScopedStatusView,
            >()
            .as_ref()
            .clone(),
        );
    assert!(status["properties"].get("closure").is_some());
    let closure = serde_json::Value::Object(
        rmcp::handler::server::tool::schema_for_output::<
            crate::coordination::role::ClosureStatusView,
        >()
        .as_ref()
        .clone(),
    );
    for field in ["sprawl", "resolutions", "cleanup", "finalization"] {
        assert!(
            contains_schema_key(&closure, field),
            "closure status omitted {field}"
        );
    }
    assert!(contains_string_enum(
        &closure,
        &BTreeSet::from(["blocked", "clean", "report", "report_with_escalations",])
    ));
    assert!(contains_string_enum(
        &closure,
        &BTreeSet::from(["open", "resolved"])
    ));
    assert!(contains_string_enum(
        &closure,
        &BTreeSet::from(["accepted", "blocked", "invalidated"])
    ));
}

fn discriminator_values<'a>(
    value: &'a serde_json::Value,
    discriminator: &str,
) -> BTreeSet<&'a str> {
    let mut values = BTreeSet::new();
    collect_discriminator_values(value, discriminator, &mut values);
    values
}

fn collect_discriminator_values<'a>(
    value: &'a serde_json::Value,
    discriminator: &str,
    values: &mut BTreeSet<&'a str>,
) {
    match value {
        serde_json::Value::Object(object) => {
            if let Some(value) = object
                .get("properties")
                .and_then(|properties| properties.get(discriminator))
                .and_then(|property| property.get("const"))
                .and_then(serde_json::Value::as_str)
            {
                values.insert(value);
            }
            for nested in object.values() {
                collect_discriminator_values(nested, discriminator, values);
            }
        }
        serde_json::Value::Array(nested) => {
            for value in nested {
                collect_discriminator_values(value, discriminator, values);
            }
        }
        _ => {}
    }
}

#[test]
fn local_dashboard_validation_error_has_no_source_and_readable_display() {
    let error = validate_dashboard_info(&DashboardInfo {
        dashboard_url: "http://127.0.0.1:1/dashboard".into(),
        binding: "127.0.0.1:1".into(),
        local_only: false,
    })
    .expect_err("non-local dashboard metadata");

    assert_eq!(
        error.to_string(),
        "dashboard information must be a canonical loopback binding"
    );
    assert!(error.source().is_none());
}

#[test]
fn role_path_rejects_document_revision_with_actionable_guidance() {
    let error = parse_path("P02/I02/S01/C01/V01").expect_err("revision is not an action path");

    assert_eq!(
        error.into_failure().message,
        "assignment and lifecycle paths omit document revisions: use \
         'P02/I02/S01/C01' with role tools; use 'P02/I02/S01/C01/V01' only with \
         document_read"
    );
}

#[tokio::test]
async fn router_inventory_exposes_the_exact_canonical_issue_tools_without_aliases() {
    let service = provenance_bound_test_service().await;
    let expected = BTreeSet::from([
        "admin_correct",
        "admin_import",
        "admin_purge",
        "commit_validate",
        "coordinator_create",
        "coordinator_reopen",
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
        "issue_create",
        "issue_read",
        "issue_search",
        "issue_update",
        "reviewer_prompt",
        "reviewer_verify",
        "tool_help",
        "worker_prompt",
        "worker_verify",
    ]);

    assert_eq!(
        service
            .routed_tool_names()
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        expected
    );
    assert_eq!(
        CoordinationService::declared_tool_names()
            .into_iter()
            .collect::<BTreeSet<_>>(),
        expected
    );
}

#[tokio::test]
async fn verification_schema_exposes_closed_cleanup_and_omitted_evidence() {
    let service = provenance_bound_test_service().await;
    let route = service
        .tool_router
        .map
        .get("coordinator_verify")
        .expect("coordinator_verify route");
    let output = serde_json::Value::Object(
        route
            .attr
            .output_schema
            .as_ref()
            .expect("verification output schema")
            .as_ref()
            .clone(),
    );
    assert_closed_schema(&output, "coordinator_verify output");
    assert_eq!(
        output["properties"]["state"]["enum"],
        serde_json::json!([
            "passed",
            "failed",
            "not_applicable",
            "incomplete",
            "unsafe_cleanup"
        ])
    );
    let evidence = object_schema_with_property(&output["properties"]["evidence"], "omitted_checks")
        .expect("verification evidence schema");
    assert!(required_property_names(evidence).contains("omitted_checks"));
    let omitted = &evidence["properties"]["omitted_checks"]["items"];
    assert_eq!(
        object_property_names(omitted),
        BTreeSet::from(["disposition", "id"])
    );
    let result = object_schema_with_property(&evidence["properties"]["results"], "cleanup")
        .expect("check result schema");
    assert!(
        !required_property_names(result).contains("cleanup"),
        "legacy-default cleanup must remain optional"
    );
    assert_eq!(
        result["properties"]["cleanup"]["enum"],
        serde_json::json!(["not_applicable", "complete", "incomplete"])
    );
}

#[tokio::test]
async fn create_schema_result_annotations_and_help_are_exact() {
    let service = provenance_bound_test_service().await;
    let route = service
        .tool_router
        .map
        .get("coordinator_create")
        .expect("canonical coordinator_create route");
    let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
    let output = serde_json::Value::Object(
        route
            .attr
            .output_schema
            .as_ref()
            .expect("create output schema")
            .as_ref()
            .clone(),
    );

    assert!(!contains_schema_key(&input, "$ref"));
    assert!(!contains_schema_key(&input, "$defs"));
    assert!(!contains_schema_key(&output, "$ref"));
    assert!(!contains_schema_key(&output, "$defs"));
    assert!(input.get("additionalProperties").is_none());
    let branches = input
        .get("oneOf")
        .or_else(|| input.get("anyOf"))
        .and_then(serde_json::Value::as_array)
        .expect("create request union branches");
    assert_eq!(branches.len(), 2);
    assert!(branches.iter().all(|branch| {
        branch.get("type") == Some(&serde_json::json!("object"))
            && branch.get("additionalProperties") == Some(&serde_json::json!(false))
    }));
    let allocate = serde_json::json!({
        "operation": "allocate",
        "parent": null,
        "title": "Project",
        "expected_workspace_cursor": 0,
        "authorization": null
    });
    let materialize = serde_json::json!({
        "operation": "materialize_cycle",
        "path": "P09/I01/S01/C01",
        "expected_workspace_cursor": 4,
        "authorization": {
            "session_id": "01900000-0000-7000-8000-000000000001",
            "project_path": "P09",
            "generation": 2,
            "context_digest": format!("sha256:{}", "1".repeat(64))
        },
        "sequence_path": "P09/I01/S01",
        "sequence_generation": 2,
        "sequence_digest": format!("sha256:{}", "1".repeat(64)),
        "predecessor_publications": [],
        "availability_digest": format!("sha256:{}", "2".repeat(64))
    });
    assert!(schema_evaluates(&allocate, &input));
    assert!(schema_evaluates(&materialize, &input));
    for invalid in [
        serde_json::json!(null),
        serde_json::json!({"operation": "allocate"}),
        serde_json::json!({
            "operation": "allocate",
            "parent": null,
            "title": "Project",
            "expected_workspace_cursor": 0,
            "authorization": null,
            "unknown": true
        }),
        serde_json::json!({
            "operation": "allocate",
            "parent": null,
            "title": "Project",
            "expected_workspace_cursor": 0,
            "authorization": null,
            "availability_digest": format!("sha256:{}", "2".repeat(64))
        }),
    ] {
        assert!(
            !schema_evaluates(&invalid, &input),
            "schema accepted {invalid}"
        );
    }
    let input_json = input.to_string();
    assert!(input_json.contains("materialize_cycle"));
    assert!(input_json.contains("availability_digest"));
    assert!(input_json.contains("predecessor_publications"));
    assert!(input_json.contains("expected_workspace_cursor"));
    let output_json = output.to_string();
    assert!(output_json.contains("cycle_materialized"));
    assert!(output_json.contains("sequence_generation"));
    assert!(output_json.contains("workspace_cursor"));

    let annotations = route.attr.annotations.as_ref().expect("create annotations");
    assert_eq!(annotations.read_only_hint, Some(false));
    assert_eq!(annotations.destructive_hint, Some(false));
    assert_eq!(annotations.idempotent_hint, Some(true));
    assert_eq!(annotations.open_world_hint, Some(false));

    let create_tool = "coordinator_create"
        .parse::<ToolName>()
        .expect("canonical create tool name");
    let compact = ToolHelpView::new(create_tool, route.attr.clone()).compact();
    assert!(compact.starts_with("coordinator_create\n\nPurpose\n"));
    assert!(!compact.contains("CoordinatorCreateRequest"));
    assert!(!compact.contains("CoordinatorCreateResult"));
    assert!(compact.contains("reviewed cycle declaration"));
    assert!(compact.contains(r#"{"operation":"allocate","parent":null,"title":"Project","expected_workspace_cursor":0,"authorization":null}"#));
    let complete = serde_json::to_value(ToolHelpView::new(create_tool, route.attr.clone()))
        .expect("JSON create help");
    assert_eq!(complete["name"], "coordinator_create");
    assert_eq!(complete["inputSchema"], input);
    assert_eq!(complete["outputSchema"], output);
}

#[tokio::test]
async fn submit_schema_and_help_expose_closed_review_report_and_receipt() {
    let service = provenance_bound_test_service().await;
    let route = service
        .tool_router
        .map
        .get("coordinator_submit")
        .expect("coordinator_submit route");
    let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
    let output = serde_json::Value::Object(
        route
            .attr
            .output_schema
            .as_ref()
            .expect("submit output schema")
            .as_ref()
            .clone(),
    );

    assert_closed_schema(&input, "coordinator_submit input");
    assert_closed_schema(&output, "coordinator_submit output");
    assert_eq!(input["additionalProperties"], false);
    assert!(output.get("additionalProperties").is_none());
    assert_eq!(
        object_property_names(&input),
        BTreeSet::from([
            "context_digest",
            "generation",
            "outcome",
            "path",
            "session_id"
        ])
    );
    assert_eq!(
        required_property_names(&input),
        BTreeSet::from(["context_digest", "generation", "outcome", "path"])
    );
    let report = object_schema_with_property(&input["properties"]["outcome"], "findings")
        .expect("closed review report input");
    assert_eq!(
        object_property_names(report),
        BTreeSet::from(["disposition", "findings", "kind"])
    );
    assert_eq!(
        required_property_names(report),
        BTreeSet::from(["disposition", "findings", "kind"])
    );
    assert_eq!(report["additionalProperties"], false);
    assert_eq!(report["properties"]["findings"]["maxItems"], 64);
    let finding = object_schema_with_property(&report["properties"]["findings"], "revision_path")
        .expect("closed review finding input");
    assert_eq!(
        object_property_names(finding),
        BTreeSet::from([
            "detail",
            "revision_path",
            "section_id",
            "severity",
            "summary",
        ])
    );
    assert_eq!(
        required_property_names(finding),
        object_property_names(finding)
    );
    assert_eq!(finding["additionalProperties"], false);
    assert_eq!(
        report["properties"]["disposition"]["enum"],
        serde_json::json!(["changes_requested"])
    );
    assert_eq!(
        finding["properties"]["severity"]["enum"],
        serde_json::json!(["low", "medium", "high", "critical"])
    );
    let sprawl = object_schema_with_property(&input["properties"]["outcome"], "normalized_result")
        .expect("closed sprawl submission input");
    assert_eq!(
        object_property_names(sprawl),
        BTreeSet::from(["disposition", "normalized_result", "verdict"])
    );
    assert_eq!(
        required_property_names(sprawl),
        object_property_names(sprawl)
    );
    assert_eq!(sprawl["additionalProperties"], false);
    assert_eq!(
        sprawl["properties"]["normalized_result"]["maxLength"],
        65_536
    );
    assert_eq!(
        sprawl["properties"]["verdict"]["enum"],
        serde_json::json!(["clean", "report", "report_with_escalations", "blocked"])
    );

    let assignment_output = object_schema_with_property(&output, "assignment_id")
        .expect("closed assignment submit result");
    let planning_output = object_schema_with_property(&output, "session_id")
        .expect("closed planning-session submit result");
    assert_eq!(planning_output["additionalProperties"], false);
    assert_eq!(
        object_property_names(assignment_output),
        BTreeSet::from([
            "after",
            "assignment_id",
            "before",
            "cycle_cleanup",
            "generation",
            "invalidated",
            "operation",
            "outcome",
            "path",
            "prompt_request",
            "reseeded",
            "review_receipt",
            "workspace_cursor",
        ])
    );
    assert!(required_property_names(assignment_output).contains("review_receipt"));
    let receipt = object_schema_with_property(
        &assignment_output["properties"]["review_receipt"],
        "evidence_id",
    )
    .expect("closed review receipt output");
    assert_eq!(
        object_property_names(receipt),
        BTreeSet::from([
            "disposition",
            "evidence_id",
            "finding_ids",
            "finding_targets",
            "frozen_basis_digest",
            "invalidated",
            "kind",
            "reseeded",
        ])
    );
    assert_eq!(
        required_property_names(receipt),
        object_property_names(receipt)
    );
    assert_eq!(receipt["additionalProperties"], false);
    assert_eq!(
        receipt["properties"]["disposition"]["enum"],
        serde_json::json!(["clean", "changes_requested"])
    );

    let help = ToolHelpView::new(ToolName::CoordinatorSubmit, route.attr.clone());
    assert!(
        help.compact()
            .contains("Records one closed assignment outcome")
    );
    assert!(help.compact().contains("planning session"));
    let complete = serde_json::to_value(help).expect("JSON submit help");
    assert!(complete.to_string().contains("changes_requested"));
    assert_eq!(complete["inputSchema"], input);
    assert_eq!(complete["outputSchema"], output);
}

#[tokio::test]
async fn start_schema_exposes_optional_execution_workspace() {
    let service = provenance_bound_test_service().await;
    let start = service
        .tool_router
        .map
        .get("coordinator_start")
        .expect("start route");
    let start = serde_json::Value::Object(start.attr.input_schema.as_ref().clone());
    assert_eq!(
        object_property_names(&start),
        BTreeSet::from(["execution_workspace", "path"])
    );
    assert_eq!(required_property_names(&start), BTreeSet::from(["path"]));
    assert!(
        serde_json::from_value::<CoordinatorStartRequest>(serde_json::json!({
            "path": "P01",
            "execution_workspace": "not-canonical-yet"
        }))
        .is_ok(),
        "a string must reach domain validation instead of becoming a protocol error"
    );
    assert!(
        serde_json::from_value::<CoordinatorStartRequest>(serde_json::json!({
            "path": "P01",
            "execution_workspace": 7
        }))
        .is_err(),
        "a non-string execution workspace must remain a protocol error"
    );
}

#[tokio::test]
async fn edit_schema_removes_the_create_entity_alias() {
    let service = provenance_bound_test_service().await;
    let edit = service
        .tool_router
        .map
        .get("coordinator_edit")
        .expect("edit route");
    let edit = serde_json::Value::Object(edit.attr.input_schema.as_ref().clone());
    assert_eq!(
        object_property_names(&edit),
        BTreeSet::from([
            "dependency_operations",
            "document_operations",
            "expected_generation",
            "expected_workspace_cursor",
            "path",
            "planning_session",
            "sequence_operations",
        ])
    );
    assert!(edit.pointer("/properties/create").is_none());
    let removed_type = ["Create", "Entity", "Input"].concat();
    assert!(!format!("{edit:?}").contains(&removed_type));
}

#[test]
fn coordinator_edit_help_separates_sequence_authoring_from_legacy_dependencies() {
    let help = CoordinationService::describe_tool(ToolName::CoordinatorEdit)
        .expect("coordinator edit descriptor");
    let description = help
        .tool()
        .description
        .as_deref()
        .expect("coordinator edit description");
    assert!(description.contains("document and sequence operations"));
    assert!(description.contains("dependency operations remain task-only"));
    assert!(description.contains("inapplicable with sequence operations"));

    let compact = help.compact();
    assert!(compact.contains("document and sequence authoring"));
    assert!(compact.contains("legacy task dependency edits"));
    assert!(compact.contains("cannot be combined with sequence operations"));
}

#[tokio::test]
async fn public_admin_import_contract_is_exact_closed_and_inlined() {
    let service = provenance_bound_test_service().await;
    let request = serde_json::from_value::<AdminImportRequest>(serde_json::json!({
        "project_folder": "plans/P01-strict-import",
        "expected_workspace_cursor": 0
    }));
    assert!(
        request.is_ok(),
        "the final request must require the bounded expected cursor: {request:?}"
    );
    assert!(
        serde_json::from_value::<AdminImportRequest>(serde_json::json!({
            "project_folder": "plans/P01-strict-import",
            "expected_workspace_cursor": 0,
            "legacy": true
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<AdminImportRequest>(serde_json::json!({
            "project_folder": "plans/P01-strict-import"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<AdminImportRequest>(serde_json::json!({
            "project_folder": "plans/P01-strict-import",
            "expected_workspace_cursor": 9_223_372_036_854_775_808_u64
        }))
        .is_err()
    );

    let route = service
        .tool_router
        .map
        .get("admin_import")
        .expect("admin_import route");
    let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
    let output = serde_json::Value::Object(
        route
            .attr
            .output_schema
            .as_ref()
            .expect("admin_import output schema")
            .as_ref()
            .clone(),
    );
    assert_closed_schema(&input, "admin_import input");
    assert_closed_schema(&output, "admin_import output");
    assert_eq!(
        input["required"],
        serde_json::json!(["project_folder", "expected_workspace_cursor"])
    );
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(
        input["properties"]["expected_workspace_cursor"]["minimum"],
        0
    );
    assert_eq!(
        input["properties"]["expected_workspace_cursor"]["maximum"],
        9_223_372_036_854_775_807_u64
    );
    assert_eq!(
        output["required"],
        serde_json::json!([
            "workspace",
            "project_path",
            "packet_digest",
            "workspace_cursor",
            "document_count",
            "retired_allocation_count"
        ])
    );
    assert_eq!(output["additionalProperties"], false);
    assert_eq!(
        output["properties"]
            .as_object()
            .expect("output properties")
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "document_count".to_owned(),
            "packet_digest".to_owned(),
            "project_path".to_owned(),
            "retired_allocation_count".to_owned(),
            "workspace".to_owned(),
            "workspace_cursor".to_owned(),
        ])
    );
    let annotations = route.attr.annotations.as_ref().expect("annotations");
    assert_eq!(annotations.read_only_hint, Some(false));
    assert_eq!(annotations.destructive_hint, Some(false));
    assert_eq!(annotations.idempotent_hint, Some(true));
    assert_eq!(annotations.open_world_hint, Some(false));

    let compact = ToolHelpView::new(ToolName::AdminImport, route.attr.clone()).compact();
    assert!(compact.contains("expected_workspace_cursor"));
    assert!(compact.contains("retired"));
    assert!(compact.contains("one atomic"));
    assert!(compact.contains("Exact retries are idempotent"));
    let provenance = WorkspaceProvenanceKey::for_repository(
        &CanonicalRepositoryRoot::normalize("/tmp/public-import-contract")
            .expect("canonical repository"),
    );
    assert!(
        serde_json::from_value::<ImportResult>(serde_json::json!({
            "workspace": provenance,
            "project_path": "P01",
            "packet_digest": format!("sha256:{}", "0".repeat(64)),
            "workspace_cursor": 1,
            "document_count": 1,
            "retired_allocation_count": 0,
            "legacy": true
        }))
        .is_err()
    );
}

#[test]
fn missing_workspace_import_error_omits_unpaired_generation_fields() {
    let repository =
        CanonicalRepositoryRoot::normalize("/tmp/import-error-contract").expect("repository");
    let provenance = WorkspaceProvenanceKey::for_repository(&repository);
    let missing = tool_failure_json(import_store_error(
        CoordinationStoreError::ImportWorkspaceMissing {
            provenance_key: provenance.clone(),
            expected: WorkspaceAllocationCursor::new(1).expect("cursor one"),
        },
    ));

    assert_eq!(
        missing,
        json!({
            "code": "stale_workspace",
            "message": format!(
                "workspace '{provenance}' is missing at expected allocation cursor 1"
            ),
            "retryable": true
        })
    );
}

#[test]
fn public_import_error_classes_are_exact_and_closed() {
    let repository =
        CanonicalRepositoryRoot::normalize("/tmp/import-error-contract").expect("repository");
    let provenance = WorkspaceProvenanceKey::for_repository(&repository);
    let zero = WorkspaceAllocationCursor::ZERO;
    let one = WorkspaceAllocationCursor::new(1).expect("cursor one");

    let invalid = import_store_error(CoordinationStoreError::Bootstrap(
        BootstrapError::AllocationContinuity("gap".into()),
    ))
    .into_failure();
    assert_eq!((invalid.code, invalid.retryable), ("invalid_input", false));

    let collision = import_store_error(CoordinationStoreError::DuplicateEntityPath(
        HierarchyPath::parse("P01").expect("path"),
    ))
    .into_failure();
    assert_eq!(
        (collision.code, collision.retryable),
        ("coordination_rejected", false)
    );

    let missing = import_store_error(CoordinationStoreError::ImportWorkspaceMissing {
        provenance_key: provenance.clone(),
        expected: one,
    })
    .into_failure();
    assert_eq!((missing.code, missing.retryable), ("stale_workspace", true));
    assert_eq!(
        (missing.expected_generation, missing.observed_generation),
        (None, None)
    );

    let stale = import_store_error(CoordinationStoreError::ImportCursorMismatch {
        provenance_key: provenance,
        expected: zero,
        actual: one,
    })
    .into_failure();
    assert_eq!((stale.code, stale.retryable), ("stale_generation", true));
    assert_eq!(stale.expected_generation, Some(0));
    assert_eq!(stale.observed_generation, Some(1));

    let exhausted = import_store_error(CoordinationStoreError::Model(
        ModelError::WorkspaceCursorExhausted,
    ))
    .into_failure();
    assert_eq!(
        (exhausted.code, exhausted.retryable),
        ("cursor_exhausted", false)
    );
    assert_eq!(
        (exhausted.expected_generation, exhausted.observed_generation),
        (
            Some(WorkspaceAllocationCursor::MAX),
            Some(WorkspaceAllocationCursor::MAX)
        )
    );

    let backend = import_io_error(std::io::Error::other("precommit unavailable")).into_failure();
    assert_eq!((backend.code, backend.retryable), ("backend_error", true));
    assert!(!backend.message.contains("precommit unavailable"));
    for failure in [invalid, collision, missing, stale, exhausted, backend] {
        assert!(failure.path.is_none());
    }
}

#[test]
fn import_io_classifier_is_closed_and_sanitizes_public_failures() {
    use std::io::ErrorKind;

    for (kind, code, retryable) in [
        (ErrorKind::NotFound, "missing_input", false),
        (ErrorKind::PermissionDenied, "unreadable_input", false),
        (ErrorKind::IsADirectory, "wrong_input_kind", false),
        (ErrorKind::NotADirectory, "wrong_input_kind", false),
        (ErrorKind::InvalidData, "malformed_input", false),
        (ErrorKind::InvalidInput, "malformed_input", false),
        (ErrorKind::Interrupted, "backend_error", true),
        (ErrorKind::WouldBlock, "backend_error", true),
        (ErrorKind::TimedOut, "backend_error", true),
        (ErrorKind::Other, "backend_error", true),
    ] {
        let secret = format!("host diagnostic for {kind:?}");
        let failure = import_io_error(std::io::Error::new(kind, secret.clone())).into_failure();
        assert_eq!((failure.code, failure.retryable), (code, retryable));
        assert!(!failure.message.contains(&secret));
        assert!(!failure.message.contains('/'));
    }
}

#[test]
fn bootstrap_read_failures_expose_only_bounded_caller_relative_labels() {
    let root = PathBuf::from("/private/host/repositories/secret/plans/P01-import");
    let source_path = root.join("initiatives/I01.md");
    let classified = classify_bootstrap_error(
        BootstrapError::Read {
            path: source_path,
            source: std::io::Error::other("raw operating system diagnostic"),
        },
        &root,
        "plans/P01-import",
    );
    let failure = import_source_error(classified).into_failure();

    assert_eq!((failure.code, failure.retryable), ("backend_error", true));
    assert!(failure.message.contains("initiatives/I01.md"));
    assert!(!failure.message.contains("/private/host"));
    assert!(!failure.message.contains("raw operating system diagnostic"));

    let oversized = "x".repeat(8_192);
    let bounded = bounded_import_text(&oversized);
    assert!(bounded.len() <= 4_099);
}

#[test]
fn help_and_inline_closed_schemas_are_final() {
    fn assert_every_object_is_closed(schema: &serde_json::Value) {
        match schema {
            serde_json::Value::Object(object) => {
                if object.get("type").and_then(serde_json::Value::as_str) == Some("object")
                    && object.contains_key("properties")
                {
                    assert_eq!(
                        object.get("additionalProperties"),
                        Some(&serde_json::Value::Bool(false)),
                        "open object schema: {schema}"
                    );
                }
                for value in object.values() {
                    assert_every_object_is_closed(value);
                }
            }
            serde_json::Value::Array(values) => {
                for value in values {
                    assert_every_object_is_closed(value);
                }
            }
            _ => {}
        }
    }

    let provenance = WorkspaceProvenanceKey::parse(format!("repo-sha256:{}", "a".repeat(64)))
        .expect("provenance parser");
    assert_eq!(provenance.as_str().len(), 76);
    assert!(WorkspaceProvenanceKey::parse("example-123456789abc").is_err());

    let prompt_help = CoordinationService::describe_tool(ToolName::CoordinatorPrompt)
        .expect("coordinator prompt descriptor");
    let prompt_tool = prompt_help.tool();
    assert!(prompt_help.compact().contains("byte-stable"));
    assert!(prompt_help.compact().contains("live creation authority"));
    assert!(
        prompt_help
            .compact()
            .contains("initial, active replacement, or direct-reopen")
    );
    assert!(
        prompt_tool
            .description
            .as_deref()
            .is_some_and(|description| {
                description.contains("planning mode")
                    && description.contains("assignment mode")
                    && description.contains("direct-reopen")
            })
    );

    let input = serde_json::Value::Object(prompt_tool.input_schema.as_ref().clone());
    assert_closed_schema(&input, "coordinator_prompt input");
    assert!(input.get("additionalProperties").is_none());
    let branches = input
        .get("oneOf")
        .or_else(|| input.get("anyOf"))
        .and_then(serde_json::Value::as_array)
        .expect("closed prompt mode branches");
    assert_eq!(branches.len(), 2);
    assert!(
        branches.iter().all(|branch| {
            branch["type"] == "object" && branch["additionalProperties"] == false
        })
    );
    assert_eq!(
        discriminator_values(&input, "mode"),
        BTreeSet::from(["assignment", "planning"])
    );
    assert!(schema_evaluates(
        &serde_json::json!({"mode":"planning", "path":"P01"}),
        &input
    ));
    assert!(schema_evaluates(
        &serde_json::json!({
            "mode":"assignment",
            "path":"P01",
            "generation":1,
            "context_digest":format!("sha256:{}", "0".repeat(64))
        }),
        &input
    ));

    assert!(prompt_tool.output_schema.is_none());

    let status_help = CoordinationService::describe_tool(ToolName::CoordinatorStatus)
        .expect("coordinator status descriptor");
    let status_input = serde_json::Value::Object(status_help.tool().input_schema.as_ref().clone());
    assert_every_object_is_closed(&status_input);
    let encoded = serde_json::to_string(&status_input).expect("status schema JSON");
    for concern in ["workspace", "scope", "review_records", "recovery"] {
        assert!(
            encoded.contains(concern),
            "missing status concern {concern}"
        );
    }
    assert!(!encoded.contains("review_page"));
    assert!(status_help.tool().output_schema.is_none());
}

#[tokio::test]
async fn router_schemas_are_inlined_closed_and_truthfully_annotated() {
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service");
    assert_eq!(service.routed_tool_names(), {
        let mut names = ToolName::ALL
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        names.sort();
        names
    });
    for (name, route) in &service.tool_router.map {
        let name_text: &str = name.as_ref();
        assert_closed_schema(
            &serde_json::Value::Object(route.attr.input_schema.as_ref().clone()),
            name_text,
        );
        if let Some(output) = &route.attr.output_schema {
            assert_closed_schema(
                &serde_json::Value::Object(output.as_ref().clone()),
                name_text,
            );
        }
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        let role_read = matches!(
            name_text,
            "coordinator_prompt"
                | "coordinator_status"
                | "issue_read"
                | "issue_search"
                | "worker_prompt"
                | "worker_verify"
                | "reviewer_prompt"
                | "reviewer_verify"
                | "document_read"
                | "document_search"
                | "git_evidence"
                | "commit_validate"
                | "dashboard_open"
                | "tool_help"
        );
        assert_eq!(annotations.read_only_hint, Some(role_read), "{name_text}");
        assert_eq!(
            annotations.open_world_hint,
            Some(name_text == "coordinator_publish")
        );
        assert_eq!(
            annotations.destructive_hint,
            Some(matches!(
                name_text,
                "coordinator_publish" | "coordinator_generate" | "admin_correct" | "admin_purge"
            )),
            "{name_text}"
        );
    }

    let route = service
        .tool_router
        .map
        .get("coordinator_edit")
        .expect("coordinator_edit route");
    let schema = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
    assert!(schema.pointer("/properties/create").is_none());
    assert_eq!(
        object_property_names(&schema),
        BTreeSet::from([
            "dependency_operations",
            "document_operations",
            "expected_generation",
            "expected_workspace_cursor",
            "path",
            "planning_session",
            "sequence_operations",
        ])
    );

    let publish = service
        .tool_router
        .map
        .get("coordinator_publish")
        .expect("coordinator_publish route");
    let publish_schema = serde_json::Value::Object(publish.attr.input_schema.as_ref().clone());
    assert_eq!(
        discriminator_values(&publish_schema, "operation"),
        BTreeSet::from([
            "document_revision",
            "planning_resolution",
            "planning_snapshot",
            "publication_attestation",
            "publication_prepare",
        ])
    );
    let resolution = object_schema_with_property(&publish_schema, "source_evidence_id")
        .expect("closed planning resolution publication input");
    assert_eq!(
        object_property_names(resolution),
        BTreeSet::from([
            "link_id",
            "operation",
            "path",
            "planning",
            "source_evidence_digest",
            "source_evidence_id",
            "targets",
        ])
    );
    assert_eq!(
        required_property_names(resolution),
        object_property_names(resolution)
    );
    assert_eq!(resolution["additionalProperties"], false);
    assert_eq!(resolution["properties"]["targets"]["minItems"], 1);
    assert_eq!(resolution["properties"]["targets"]["maxItems"], 64);
    let planning =
        object_schema_with_property(&resolution["properties"]["planning"], "snapshot_id")
            .expect("exact accepted planning reference input");
    assert_eq!(
        object_property_names(planning),
        BTreeSet::from([
            "project_generation",
            "project_path",
            "review_receipt_digest",
            "review_receipt_id",
            "snapshot_digest",
            "snapshot_id",
        ])
    );
    assert_eq!(
        required_property_names(planning),
        object_property_names(planning)
    );
    assert_eq!(planning["additionalProperties"], false);

    let snapshot = object_schema_with_property(&publish_schema, "repository_basis_digest")
        .expect("planning snapshot publication input");
    assert_eq!(snapshot["properties"]["revisions"]["type"], "array");
    assert_eq!(
        snapshot["properties"]["revisions"]["items"]["type"],
        "string"
    );

    let publish_output = serde_json::Value::Object(
        publish
            .attr
            .output_schema
            .as_ref()
            .expect("coordinator_publish output schema")
            .as_ref()
            .clone(),
    );
    let revision_receipt = object_schema_with_property(&publish_output, "revision_path")
        .expect("document revision publication receipt");
    assert_eq!(
        object_property_names(revision_receipt),
        BTreeSet::from([
            "context_digest",
            "detail",
            "operation",
            "path",
            "publication_preparation",
            "review_report",
            "revision_path",
            "workspace_cursor",
        ])
    );
    assert_eq!(revision_receipt["additionalProperties"], false);
    assert_eq!(
        required_property_names(revision_receipt),
        BTreeSet::from([
            "detail",
            "operation",
            "path",
            "revision_path",
            "workspace_cursor",
        ])
    );
    let mut operation_receipts = Vec::new();
    object_schemas_with_property(&publish_output, "workspace_cursor", &mut operation_receipts);
    assert_eq!(operation_receipts.len(), 2);
    assert_eq!(
        operation_receipts
            .iter()
            .filter(|schema| schema["properties"].get("revision_path").is_some())
            .count(),
        1
    );
}

#[tokio::test]
async fn document_schemas_and_help_expose_one_section_id_selector() {
    fn object_schema_with_const_property<'a>(
        value: &'a serde_json::Value,
        property: &str,
        expected: &str,
    ) -> Option<&'a serde_json::Value> {
        if value
            .pointer(&format!("/properties/{property}/const"))
            .and_then(serde_json::Value::as_str)
            == Some(expected)
        {
            return Some(value);
        }
        match value {
            serde_json::Value::Object(object) => object
                .values()
                .find_map(|nested| object_schema_with_const_property(nested, property, expected)),
            serde_json::Value::Array(values) => values
                .iter()
                .find_map(|nested| object_schema_with_const_property(nested, property, expected)),
            _ => None,
        }
    }

    let service = provenance_bound_test_service().await;
    for name in ["document_read", "document_search"] {
        let route = service
            .tool_router
            .map
            .get(name)
            .unwrap_or_else(|| panic!("{name} route"));
        let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
        let encoded = serde_json::to_string(&input).expect("document schema JSON");
        assert!(encoded.contains("section_id"), "{name} section_id schema");
        assert!(!encoded.contains("locator"), "{name} locator alias");
        let help = ToolHelpView::new(
            name.parse().expect("document tool name"),
            route.attr.clone(),
        )
        .compact();
        assert!(help.contains("section_id"), "{name} section_id help");
        assert!(!help.contains("locator"), "{name} locator help alias");
    }

    let read = service
        .tool_router
        .map
        .get("document_read")
        .expect("document_read route");
    let read = serde_json::Value::Object(read.attr.input_schema.as_ref().clone());
    assert!(read["properties"].get("archived").is_some());

    let edit = service
        .tool_router
        .map
        .get("coordinator_edit")
        .expect("coordinator_edit route");
    let input = serde_json::Value::Object(edit.attr.input_schema.as_ref().clone());
    let insert = object_schema_with_const_property(&input, "operation", "insert")
        .expect("closed insert operation schema");
    assert_eq!(
        object_property_names(insert),
        BTreeSet::from([
            "body",
            "heading",
            "operation",
            "ordinal",
            "parent_section_id",
            "section_kind",
        ]),
        "clients cannot choose an inserted section UUID"
    );
    let output = serde_json::Value::Object(
        edit.attr
            .output_schema
            .as_ref()
            .expect("coordinator_edit output schema")
            .as_ref()
            .clone(),
    );
    assert_closed_schema(&output, "coordinator_edit");
    let document_receipt = object_schema_with_property(&output, "section_receipts")
        .expect("binding-ready document receipt schema");
    assert_eq!(document_receipt["additionalProperties"], false);
    assert!(required_property_names(document_receipt).contains("section_receipts"));
    assert_eq!(
        document_receipt["properties"]["section_receipts"]["maxItems"],
        128
    );
    let section_receipt = object_schema_with_property(document_receipt, "section_id")
        .expect("closed section receipt schema");
    assert_eq!(
        object_property_names(section_receipt),
        BTreeSet::from(["generation", "path", "section_id"])
    );
    assert_eq!(
        required_property_names(section_receipt),
        object_property_names(section_receipt)
    );
    assert_eq!(section_receipt["additionalProperties"], false);
}

#[tokio::test]
async fn issue_tools_have_closed_inline_schemas_annotations_and_help() {
    let service = provenance_bound_test_service().await;
    for (name, read_only, structured) in [
        ("issue_create", false, true),
        ("issue_search", true, false),
        ("issue_read", true, true),
        ("issue_update", false, true),
    ] {
        let route = service.tool_router.map.get(name).expect("issue route");
        let input = serde_json::Value::Object(route.attr.input_schema.as_ref().clone());
        assert_closed_schema(&input, name);
        assert_eq!(input["additionalProperties"], false);
        assert_eq!(route.attr.output_schema.is_some(), structured);
        if let Some(output) = route.attr.output_schema.as_ref() {
            let output = serde_json::Value::Object(output.as_ref().clone());
            assert_closed_schema(&output, name);
            assert_eq!(output["additionalProperties"], false);
        }
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(read_only));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(false));
    }

    for (tool, required_help) in [
        (ToolName::IssueCreate, "complete next mutation guards"),
        (ToolName::IssueSearch, "copyable continuation"),
        (ToolName::IssueRead, "mutation_guard"),
        (
            ToolName::IssueUpdate,
            "first current complete mutation guard",
        ),
    ] {
        let help = service
            .tool_help(Parameters(ToolHelpRequest { tool }))
            .await
            .expect("issue tool help");
        let text = help.content[0].as_text().expect("compact help");
        assert!(text.text.contains(required_help), "{}", tool.as_str());
    }
}

#[tokio::test]
async fn tool_help_is_one_descriptive_text_result_without_presentation_selector() {
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service");
    let help_route = service
        .tool_router
        .map
        .get(ToolName::ToolHelp.as_str())
        .expect("registered help route");
    let input = serde_json::Value::Object(help_route.attr.input_schema.as_ref().clone());
    assert_eq!(input["additionalProperties"], false);
    assert_eq!(object_property_names(&input), BTreeSet::from(["tool"]));
    assert!(
        serde_json::from_value::<ToolHelpRequest>(serde_json::json!({
            "tool": "tool_help",
            "format": "json"
        }))
        .is_err()
    );

    let compact = service
        .tool_help(Parameters(ToolHelpRequest {
            tool: ToolName::ToolHelp,
        }))
        .await
        .expect("descriptive help");
    assert!(compact.structured_content.is_none());
    assert_eq!(compact.content.len(), 1);
    let compact = compact
        .content
        .first()
        .and_then(|content| content.as_text())
        .expect("sole help text");
    assert!(compact.text.contains("tool_help"));
    for heading in [
        "\nPurpose\n",
        "\nExample\n",
        "\nPrecondition\n",
        "\nEffect\n",
        "\nRecovery\n",
        "\nRelated tools\n",
    ] {
        assert!(compact.text.contains(heading));
    }
    let lowercase_help = compact.text.to_ascii_lowercase();
    for rejected in [
        "parameters",
        "next action",
        "inputschema",
        "outputschema",
        "format=json",
        "format json",
        r#"\"format\""#,
    ] {
        assert!(
            !lowercase_help.contains(rejected),
            "help retained presentation alternative {rejected:?}: {}",
            compact.text
        );
    }
}
