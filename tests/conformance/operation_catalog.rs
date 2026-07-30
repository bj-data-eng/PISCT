use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    McpProcess, ScenarioFixture,
    client::McpClient,
    contract::{validate_compact_help, validate_help_descriptor},
    coverage_registry::{
        CRITICAL_EDGES, CRITICAL_INVARIANTS, CoverageKey, STABLE_ERROR_CODES, Token, ToolId,
        registry,
    },
    scenario_loader::{discover_scenario_files, load_scenario_file},
    scenario_model::{
        Assertion, Coverage, ExpectedResult, Platform, StateEffect, Step, Tier, TransitionEdge,
        ValidatedScenario,
    },
};

const CATALOG_JSON: &str = include_str!("catalog/public-operations.json");

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u64,
    operations: Vec<OperationRow>,
    resources: Vec<ResourceRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct OperationRow {
    id: String,
    tool: String,
    #[serde(default)]
    discriminators: Vec<Discriminator>,
    #[serde(default = "default_true")]
    success_applicable: bool,
    #[serde(default)]
    success_inapplicable_reason: Option<String>,
    success_scenarios: Vec<EvidenceReference>,
    rejection_scenarios: Vec<EvidenceReference>,
    help_scenarios: Vec<EvidenceReference>,
    input_schema_scenarios: Vec<EvidenceReference>,
    output_schema_scenarios: Vec<EvidenceReference>,
    annotation_scenarios: Vec<EvidenceReference>,
    compact_scenarios: Vec<EvidenceReference>,
    json_scenarios: Vec<EvidenceReference>,
    platform: Platform,
    highest_tier: Tier,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
struct Discriminator {
    path: String,
    value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EvidenceCategory {
    Success,
    Rejection,
    Help,
    InputSchema,
    OutputSchema,
    Annotation,
    Compact,
    Json,
    ResourceDiscovery,
    ResourceRead,
    ResourceRejection,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceReference {
    scenario_id: String,
    step_id: String,
    category: EvidenceCategory,
    #[serde(default)]
    discriminators: Vec<Discriminator>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceRow {
    id: String,
    uri: String,
    discovery_scenarios: Vec<EvidenceReference>,
    read_scenarios: Vec<EvidenceReference>,
    rejection_scenarios: Vec<EvidenceReference>,
    platform: Platform,
    highest_tier: Tier,
}

struct Scenarios(BTreeMap<String, ValidatedScenario>);

impl Scenarios {
    fn checked_in() -> Result<Self, String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/conformance/scenario_cases/schema-v1");
        let mut scenarios = BTreeMap::new();
        for path in discover_scenario_files(&root).map_err(|error| error.to_string())? {
            let scenario = load_scenario_file(&path).map_err(|error| error.to_string())?;
            let id = scenario.document().id().to_owned();
            if scenarios.insert(id.clone(), scenario).is_some() {
                return Err(format!("duplicate checked-in scenario ID {id:?}"));
            }
        }
        Ok(Self(scenarios))
    }
}

fn load_catalog() -> Result<Catalog, String> {
    let catalog: Catalog = serde_json::from_str(CATALOG_JSON)
        .map_err(|error| format!("public operation catalog JSON is invalid: {error}"))?;
    if catalog.schema != 1 {
        return Err(format!(
            "public operation catalog schema must equal 1, observed {}",
            catalog.schema
        ));
    }
    Ok(catalog)
}

fn validate_catalog(
    catalog: &Catalog,
    scenarios: &Scenarios,
    tools: &Value,
    resources: &Value,
    resource_read: &Value,
    resource_rejected: bool,
) -> Result<String, String> {
    let mut failures = BTreeSet::new();
    validate_order(catalog, &mut failures);
    validate_inventory(catalog, tools, resources, &mut failures);
    validate_discriminators(catalog, tools, &mut failures);
    validate_links(catalog, scenarios, &mut failures);
    validate_required_keys(scenarios, &mut failures);
    validate_resource_result(catalog, resource_read, resource_rejected, &mut failures);
    if failures.is_empty() {
        Ok(report(catalog, scenarios))
    } else {
        Err(format!(
            "public operation coverage drift:\n{}",
            failures.into_iter().collect::<Vec<_>>().join("\n")
        ))
    }
}

fn validate_order(catalog: &Catalog, failures: &mut BTreeSet<String>) {
    let ids = catalog
        .operations
        .iter()
        .map(|row| row.id.as_str())
        .collect::<Vec<_>>();
    if !ids.windows(2).all(|pair| pair[0] < pair[1]) {
        failures.insert("catalog operation rows are not strictly sorted by ID".into());
    }
    if ids.iter().copied().collect::<BTreeSet<_>>().len() != ids.len() {
        failures.insert("catalog operation IDs are not unique".into());
    }
    let resource_ids = catalog
        .resources
        .iter()
        .map(|row| row.id.as_str())
        .collect::<Vec<_>>();
    if !resource_ids.windows(2).all(|pair| pair[0] < pair[1]) {
        failures.insert("catalog resource rows are not strictly sorted by ID".into());
    }
}

fn validate_inventory(
    catalog: &Catalog,
    tools: &Value,
    resources: &Value,
    failures: &mut BTreeSet<String>,
) {
    let expected_tools = catalog
        .operations
        .iter()
        .map(|row| row.tool.as_str())
        .collect::<BTreeSet<_>>();
    let discovered_tools = tools
        .get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    if expected_tools != discovered_tools {
        failures.insert(format!(
            "tool inventory asymmetry: expected={expected_tools:?} discovered={discovered_tools:?}"
        ));
    }
    if expected_tools.len() != ToolId::ALL.len() {
        failures.insert(format!(
            "catalog must name exactly 23 tools, observed {}",
            expected_tools.len()
        ));
    }
    for tool in &expected_tools {
        if ToolId::parse(tool).is_err() {
            failures.insert(format!("catalog names unknown tool {tool:?}"));
        }
    }
    let expected_resources = catalog
        .resources
        .iter()
        .map(|row| row.uri.as_str())
        .collect::<BTreeSet<_>>();
    let discovered_resources = resources
        .get("resources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|resource| resource.get("uri").and_then(Value::as_str))
        .collect::<BTreeSet<_>>();
    if expected_resources != discovered_resources {
        failures.insert(format!("resource inventory asymmetry: expected={expected_resources:?} discovered={discovered_resources:?}"));
    }
    if expected_resources.len() != 1 {
        failures.insert(format!(
            "catalog must name exactly one resource, observed {}",
            expected_resources.len()
        ));
    }
}

fn validate_discriminators(catalog: &Catalog, tools: &Value, failures: &mut BTreeSet<String>) {
    let expected = catalog
        .operations
        .iter()
        .flat_map(|row| {
            row.discriminators
                .iter()
                .map(move |value| (row.tool.clone(), value.path.clone(), value.value.clone()))
        })
        .collect::<BTreeSet<_>>();
    let mut discovered = BTreeSet::new();
    for descriptor in tools
        .get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(tool) = descriptor.get("name").and_then(Value::as_str) else {
            continue;
        };
        if let Some(schema) = descriptor.get("inputSchema") {
            collect_discriminators(tool, schema, "$", &mut discovered);
        }
    }
    if expected != discovered {
        failures.insert(format!(
            "schema discriminator drift: unknown={:?} stale={:?}",
            discovered.difference(&expected).collect::<Vec<_>>(),
            expected.difference(&discovered).collect::<Vec<_>>()
        ));
    }
}

fn collect_discriminators(
    tool: &str,
    value: &Value,
    path: &str,
    discovered: &mut BTreeSet<(String, String, String)>,
) {
    match value {
        Value::Object(object) => {
            if let Some(properties) = object.get("properties").and_then(Value::as_object) {
                for (property, schema) in properties {
                    let child = format!("{path}.{property}");
                    if matches!(
                        property.as_str(),
                        "operation" | "target" | "mode" | "outcome"
                    ) {
                        if let Some(values) = schema.get("enum").and_then(Value::as_array) {
                            for variant in values.iter().filter_map(Value::as_str) {
                                discovered.insert((tool.into(), child.clone(), variant.into()));
                            }
                        }
                        if let Some(variant) = schema.get("const").and_then(Value::as_str) {
                            discovered.insert((tool.into(), child.clone(), variant.into()));
                        }
                    }
                    collect_discriminators(tool, schema, &child, discovered);
                }
            }
            for key in ["oneOf", "anyOf", "allOf"] {
                for branch in object
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    collect_discriminators(tool, branch, path, discovered);
                }
            }
            if let Some(items) = object.get("items") {
                collect_discriminators(tool, items, path, discovered);
            }
        }
        Value::Array(values) => {
            for nested in values {
                collect_discriminators(tool, nested, path, discovered);
            }
        }
        _ => {}
    }
}

fn validate_links(catalog: &Catalog, scenarios: &Scenarios, failures: &mut BTreeSet<String>) {
    let mut linked = BTreeSet::new();
    for row in &catalog.operations {
        let Ok(tool) = ToolId::parse(&row.tool) else {
            continue;
        };
        let tool_key = CoverageKey::Tool(tool);
        let variant_key = CoverageKey::RequestVariant {
            tool,
            variant: match Token::parse("request variant", &row.id) {
                Ok(value) => value,
                Err(error) => {
                    failures.insert(format!("{}: {error}", row.id));
                    continue;
                }
            },
        };
        for (kind, category, references) in [
            ("success", EvidenceCategory::Success, &row.success_scenarios),
            (
                "rejection",
                EvidenceCategory::Rejection,
                &row.rejection_scenarios,
            ),
            ("help", EvidenceCategory::Help, &row.help_scenarios),
            (
                "input schema",
                EvidenceCategory::InputSchema,
                &row.input_schema_scenarios,
            ),
            (
                "output schema",
                EvidenceCategory::OutputSchema,
                &row.output_schema_scenarios,
            ),
            (
                "annotation",
                EvidenceCategory::Annotation,
                &row.annotation_scenarios,
            ),
            ("compact", EvidenceCategory::Compact, &row.compact_scenarios),
            ("JSON", EvidenceCategory::Json, &row.json_scenarios),
        ] {
            let required = category != EvidenceCategory::Success || row.success_applicable;
            if required && references.is_empty() {
                failures.insert(format!("{} lacks {kind} evidence", row.id));
            }
            if !required {
                if !references.is_empty() {
                    failures.insert(format!(
                        "{} declares success evidence although success is inapplicable",
                        row.id
                    ));
                }
                if row
                    .success_inapplicable_reason
                    .as_deref()
                    .is_none_or(str::is_empty)
                {
                    failures.insert(format!(
                        "{} omits applicable success without a bounded reason",
                        row.id
                    ));
                }
            } else if category == EvidenceCategory::Success
                && row.success_inapplicable_reason.is_some()
            {
                failures.insert(format!(
                    "{} supplies an inapplicability reason for required success",
                    row.id
                ));
            }
            for reference in references {
                linked.insert(reference.scenario_id.clone());
                let Some(scenario) = scenarios.0.get(&reference.scenario_id) else {
                    failures.insert(format!(
                        "{} has dangling {kind} scenario {:?}",
                        row.id, reference.scenario_id
                    ));
                    continue;
                };
                validate_membership(&row.id, scenario, row.platform, row.highest_tier, failures);
                let keys = scenario_keys(scenario);
                if !keys.contains(&tool_key) {
                    failures.insert(format!(
                        "{} {kind} scenario {id:?} omits {}",
                        row.id,
                        tool_key.canonical(),
                        id = reference.scenario_id
                    ));
                }
                if !keys.contains(&variant_key) {
                    failures.insert(format!(
                        "{} {kind} scenario {id:?} omits {}",
                        row.id,
                        variant_key.canonical(),
                        id = reference.scenario_id
                    ));
                }
                validate_operation_evidence(row, kind, category, reference, scenario, failures);
            }
        }
    }
    for row in &catalog.resources {
        for (kind, category, references) in [
            (
                "discovery",
                EvidenceCategory::ResourceDiscovery,
                &row.discovery_scenarios,
            ),
            ("read", EvidenceCategory::ResourceRead, &row.read_scenarios),
            (
                "rejection",
                EvidenceCategory::ResourceRejection,
                &row.rejection_scenarios,
            ),
        ] {
            if references.is_empty() {
                failures.insert(format!("{} lacks resource {kind} evidence", row.id));
            }
            for reference in references {
                linked.insert(reference.scenario_id.clone());
                let Some(scenario) = scenarios.0.get(&reference.scenario_id) else {
                    failures.insert(format!(
                        "{} has dangling {kind} scenario {:?}",
                        row.id, reference.scenario_id
                    ));
                    continue;
                };
                validate_membership(&row.id, scenario, row.platform, row.highest_tier, failures);
                if !scenario_keys(scenario)
                    .iter()
                    .any(|key| matches!(key, CoverageKey::Resource(uri) if uri.as_str() == row.uri))
                {
                    failures.insert(format!(
                        "{} {kind} scenario {id:?} omits resource:{}",
                        row.id,
                        row.uri,
                        id = reference.scenario_id
                    ));
                }
                validate_resource_evidence(row, kind, category, reference, scenario, failures);
            }
        }
    }
    for id in scenarios.0.keys() {
        if !linked.contains(id) {
            failures.insert(format!(
                "checked-in scenario {id:?} is not linked by the catalog"
            ));
        }
    }
}

struct CallEvidence<'a> {
    tool: &'a str,
    arguments: &'a serde_json::Map<String, Value>,
    expected: ExpectedResult,
    assertions: &'a [Assertion],
    state_effect: &'a StateEffect,
}

fn find_call_step<'a>(scenario: &'a ValidatedScenario, step_id: &str) -> Option<CallEvidence<'a>> {
    for step in scenario.document().steps() {
        match step {
            Step::McpCall {
                id,
                tool,
                arguments,
                expected,
                assertions,
                state_effect,
                ..
            }
            | Step::Readback {
                id,
                tool,
                arguments,
                expected,
                assertions,
                state_effect,
                ..
            } if id == step_id => {
                return Some(CallEvidence {
                    tool,
                    arguments,
                    expected: *expected,
                    assertions,
                    state_effect,
                });
            }
            Step::Parallel { calls, .. } => {
                if let Some(call) = calls.iter().find(|call| call.id() == step_id) {
                    return Some(CallEvidence {
                        tool: call.tool(),
                        arguments: call.arguments(),
                        expected: call.expected(),
                        assertions: call.assertions(),
                        state_effect: call.state_effect(),
                    });
                }
            }
            _ => {}
        }
    }
    None
}

fn validate_operation_evidence(
    row: &OperationRow,
    kind: &str,
    category: EvidenceCategory,
    reference: &EvidenceReference,
    scenario: &ValidatedScenario,
    failures: &mut BTreeSet<String>,
) {
    let identity = format!(
        "{} {kind} evidence {:?}/{}",
        row.id, reference.scenario_id, reference.step_id
    );
    if reference.category != category {
        failures.insert(format!(
            "{identity} declares category {:?}, expected {category:?}",
            reference.category
        ));
        return;
    }
    let Some(step) = find_call_step(scenario, &reference.step_id) else {
        failures.insert(format!(
            "{identity} lacks a matching executed asserted step"
        ));
        return;
    };
    if step.assertions.is_empty() {
        failures.insert(format!(
            "{identity} lacks a matching executed asserted step: assertions are empty"
        ));
    }
    match category {
        EvidenceCategory::Success => {
            validate_direct_operation(row, reference, &step, &identity, failures);
            if step.expected != ExpectedResult::Success {
                failures.insert(format!("{identity} does not expect direct success"));
            }
            if ToolId::parse(&row.tool).is_ok_and(|tool| !tool.is_read_only())
                && matches!(
                    step.state_effect,
                    StateEffect::None | StateEffect::Unchanged
                )
            {
                failures.insert(format!(
                    "{identity} lacks an asserted mutating state effect"
                ));
            }
        }
        EvidenceCategory::Rejection => {
            validate_direct_operation(row, reference, &step, &identity, failures);
            let semantic_false = row.tool == "commit_validate"
                && step.expected == ExpectedResult::Success
                && step.assertions.iter().any(|assertion| {
                    matches!(
                        assertion,
                        Assertion::PointerEquals {
                            pointer,
                            value: Some(Value::Bool(false)),
                            ..
                        } if pointer == "/structuredContent/valid"
                    )
                });
            let stable_error = matches!(
                step.expected,
                ExpectedResult::ToolError | ExpectedResult::ProtocolError
            ) && step.assertions.iter().any(|assertion| {
                matches!(
                    assertion,
                    Assertion::ToolError { .. }
                        | Assertion::Exact { .. }
                        | Assertion::PointerEquals { .. }
                )
            });
            if !semantic_false && !stable_error {
                failures.insert(format!(
                    "{identity} lacks an asserted stable rejection result"
                ));
            }
            if !ToolId::parse(&row.tool).is_ok_and(ToolId::is_read_only)
                && !matches!(step.state_effect, StateEffect::Unchanged)
            {
                failures.insert(format!(
                    "{identity} rejection lacks an unchanged state effect"
                ));
            }
        }
        EvidenceCategory::Help
        | EvidenceCategory::InputSchema
        | EvidenceCategory::OutputSchema
        | EvidenceCategory::Annotation
        | EvidenceCategory::Compact
        | EvidenceCategory::Json => {
            validate_descriptor_observation(row, category, &step, &identity, failures);
        }
        EvidenceCategory::ResourceDiscovery
        | EvidenceCategory::ResourceRead
        | EvidenceCategory::ResourceRejection => {
            failures.insert(format!(
                "{identity} uses a resource-only evidence category for an operation"
            ));
        }
    }
}

fn validate_direct_operation(
    row: &OperationRow,
    reference: &EvidenceReference,
    step: &CallEvidence<'_>,
    identity: &str,
    failures: &mut BTreeSet<String>,
) {
    if step.tool != row.tool {
        failures.insert(format!(
            "{identity} executes {:?}, expected direct operation {:?}",
            step.tool, row.tool
        ));
    }
    let mut expected = row.discriminators.clone();
    let mut observed = reference.discriminators.clone();
    expected.sort();
    observed.sort();
    if observed != expected {
        failures.insert(format!(
            "{identity} discriminator declaration mismatch: expected={expected:?} observed={observed:?}"
        ));
    }
    for discriminator in &expected {
        let pointer = format!(
            "/{}",
            discriminator
                .path
                .strip_prefix("$.")
                .unwrap_or(&discriminator.path)
                .replace('.', "/")
        );
        if !value_path_contains(
            &Value::Object(step.arguments.clone()),
            pointer.trim_start_matches('/').split('/'),
            &discriminator.value,
        ) {
            failures.insert(format!(
                "{identity} does not invoke discriminator {}={:?}",
                discriminator.path, discriminator.value
            ));
        }
    }
}

fn value_path_contains<'a>(
    value: &Value,
    mut segments: impl Iterator<Item = &'a str> + Clone,
    expected: &str,
) -> bool {
    match value {
        Value::Array(values) => values
            .iter()
            .any(|value| value_path_contains(value, segments.clone(), expected)),
        _ => match segments.next() {
            Some(segment) => value
                .get(segment)
                .is_some_and(|value| value_path_contains(value, segments, expected)),
            None => value.as_str() == Some(expected),
        },
    }
}

fn validate_descriptor_observation(
    row: &OperationRow,
    category: EvidenceCategory,
    step: &CallEvidence<'_>,
    identity: &str,
    failures: &mut BTreeSet<String>,
) {
    if step.tool != "tool_help"
        || step.arguments.get("tool").and_then(Value::as_str) != Some(row.tool.as_str())
        || step.expected != ExpectedResult::Success
    {
        failures.insert(format!(
            "{identity} is not an exact tool_help observation for {:?}",
            row.tool
        ));
        return;
    }
    let expected_format = if category == EvidenceCategory::Compact {
        "summary"
    } else {
        "json"
    };
    if step.arguments.get("format").and_then(Value::as_str) != Some(expected_format) {
        failures.insert(format!(
            "{identity} uses the wrong help format for {category:?}"
        ));
    }
    let required_pointer = match category {
        EvidenceCategory::InputSchema => Some("/structuredContent/inputSchema"),
        EvidenceCategory::OutputSchema => Some("/structuredContent/outputSchema"),
        EvidenceCategory::Annotation => Some("/structuredContent/annotations"),
        EvidenceCategory::Help | EvidenceCategory::Json => Some("/structuredContent/name"),
        EvidenceCategory::Compact => Some("/content/0/text"),
        _ => None,
    };
    if let Some(required_pointer) = required_pointer
        && !step.assertions.iter().any(|assertion| {
            matches!(
                assertion,
                Assertion::PointerPresent { pointer } if pointer == required_pointer
            )
        })
    {
        failures.insert(format!(
            "{identity} does not assert required observation {required_pointer:?}"
        ));
    }
}

fn validate_resource_evidence(
    row: &ResourceRow,
    kind: &str,
    category: EvidenceCategory,
    reference: &EvidenceReference,
    scenario: &ValidatedScenario,
    failures: &mut BTreeSet<String>,
) {
    let identity = format!(
        "{} resource {kind} evidence {:?}/{}",
        row.id, reference.scenario_id, reference.step_id
    );
    if reference.category != category {
        failures.insert(format!(
            "{identity} declares category {:?}, expected {category:?}",
            reference.category
        ));
        return;
    }
    let Some(step) = find_call_step(scenario, &reference.step_id) else {
        failures.insert(format!(
            "{identity} lacks a matching executed asserted step"
        ));
        return;
    };
    if step.assertions.is_empty() {
        failures.insert(format!("{identity} has no result assertion"));
    }
    match category {
        EvidenceCategory::ResourceDiscovery => {
            if step.tool != "resources/list" || step.expected != ExpectedResult::Success {
                failures.insert(format!(
                    "{identity} does not execute successful resources/list"
                ));
            }
        }
        EvidenceCategory::ResourceRead => {
            if step.tool != "resources/read"
                || step.arguments.get("uri").and_then(Value::as_str) != Some(row.uri.as_str())
                || step.expected != ExpectedResult::Success
            {
                failures.insert(format!(
                    "{identity} does not execute successful resources/read for {:?}",
                    row.uri
                ));
            }
        }
        EvidenceCategory::ResourceRejection => {
            if step.tool != "resources/read"
                || step.arguments.get("uri").and_then(Value::as_str) == Some(row.uri.as_str())
                || step.expected != ExpectedResult::ProtocolError
            {
                failures.insert(format!(
                    "{identity} does not assert unknown-resource rejection"
                ));
            }
        }
        _ => {
            failures.insert(format!(
                "{identity} uses an operation-only evidence category for a resource"
            ));
        }
    }
}

fn validate_membership(
    row: &str,
    scenario: &ValidatedScenario,
    platform: Platform,
    highest_tier: Tier,
    failures: &mut BTreeSet<String>,
) {
    if platform != Platform::Any && scenario.document().platform() != platform {
        failures.insert(format!(
            "{row} links scenario {:?} with incompatible platform {:?}",
            scenario.document().id(),
            scenario.document().platform()
        ));
    }
    if scenario.document().tier() > highest_tier {
        failures.insert(format!(
            "{row} links scenario {:?} in tier {:?} above permitted {:?}",
            scenario.document().id(),
            scenario.document().tier(),
            highest_tier
        ));
    }
}

fn scenario_keys(scenario: &ValidatedScenario) -> BTreeSet<CoverageKey> {
    scenario
        .document()
        .coverage()
        .iter()
        .map(|coverage| {
            CoverageKey::from_scenario(coverage)
                .unwrap_or_else(|error| panic!("validated coverage failed: {error}"))
        })
        .collect()
}

fn validate_required_keys(scenarios: &Scenarios, failures: &mut BTreeSet<String>) {
    let declared = scenarios
        .0
        .values()
        .flat_map(scenario_keys)
        .collect::<BTreeSet<_>>();
    let expected = match registry() {
        Ok(value) => value,
        Err(error) => {
            failures.insert(error);
            return;
        }
    };
    for key in declared.difference(&expected) {
        failures.insert(format!("scenario declares unknown key {}", key.canonical()));
    }
    for key in expected.difference(&declared) {
        failures.insert(format!(
            "registry key {} has no mandatory scenario coverage",
            key.canonical()
        ));
    }
    for code in STABLE_ERROR_CODES {
        if !declared
            .iter()
            .any(|key| matches!(key, CoverageKey::ErrorCode(value) if value.as_str() == code))
        {
            failures.insert(format!("stable error {code:?} has no fast scenario"));
        }
    }
    for invariant in CRITICAL_INVARIANTS {
        if !declared
            .iter()
            .any(|key| matches!(key, CoverageKey::Invariant(value) if value.as_str() == invariant))
        {
            failures.insert(format!(
                "critical invariant {invariant:?} has no fast scenario"
            ));
        }
    }
    for (edge, from, to) in CRITICAL_EDGES {
        let edge = match edge {
            "positive" => TransitionEdge::Positive,
            "negative" => TransitionEdge::Negative,
            other => {
                failures.insert(format!("unknown required transition edge {other:?}"));
                continue;
            }
        };
        let authored = Coverage::Transition {
            edge,
            from: from.to_owned(),
            to: to.to_owned(),
        };
        let required = CoverageKey::from_scenario(&authored)
            .unwrap_or_else(|error| panic!("required transition is invalid: {error}"));
        if !declared.contains(&required) {
            failures.insert(format!(
                "critical edge {} has no fast scenario",
                required.canonical()
            ));
        }
    }
}

fn validate_resource_result(
    catalog: &Catalog,
    read: &Value,
    rejected: bool,
    failures: &mut BTreeSet<String>,
) {
    if let Some(resource) = catalog.resources.first()
        && read.pointer("/contents/0/uri").and_then(Value::as_str) != Some(resource.uri.as_str())
    {
        failures.insert(format!(
            "resource read did not return catalog URI {:?}",
            resource.uri
        ));
    }
    if !rejected {
        failures.insert("unknown resource URI was not rejected".into());
    }
}

fn report(catalog: &Catalog, scenarios: &Scenarios) -> String {
    format!(
        "operations={} tools={} resources={} scenarios={}",
        catalog.operations.len(),
        catalog
            .operations
            .iter()
            .map(|row| row.tool.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        catalog.resources.len(),
        scenarios.0.len()
    )
}

fn validate_live_help(catalog: &Catalog, client: &McpClient, tools: &Value) -> Result<(), String> {
    let descriptors = tools
        .get("tools")
        .and_then(Value::as_array)
        .ok_or_else(|| "tools/list omitted tools".to_owned())?;
    let names = catalog
        .operations
        .iter()
        .map(|row| row.tool.as_str())
        .collect::<BTreeSet<_>>();
    let mut failures = BTreeSet::new();
    for name in names {
        let descriptor = descriptors
            .iter()
            .find(|descriptor| descriptor.get("name").and_then(Value::as_str) == Some(name))
            .ok_or_else(|| format!("catalog tool {name:?} lacks a discovered descriptor"))?;
        let compact = client
            .call_tool(
                "tool_help",
                json!({"tool": name, "format": "summary"}),
                None,
            )
            .map_err(|error| error.to_string())?;
        let compact_text = compact
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{name} compact help omitted text"))?;
        if let Err(error) = validate_compact_help(name, compact_text) {
            failures.insert(error);
        }
        let structured = client
            .call_tool("tool_help", json!({"tool": name, "format": "json"}), None)
            .map_err(|error| error.to_string())?;
        if let Err(error) = validate_help_descriptor(
            descriptor,
            structured.get("structuredContent").unwrap_or(&Value::Null),
        ) {
            failures.insert(format!("{name}: {error}"));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "public help evidence drift:\n{}",
            failures.into_iter().collect::<Vec<_>>().join("\n")
        ))
    }
}

pub(crate) fn run_t04_catalog_coverage() {
    let catalog = load_catalog().expect("load public operation catalog");
    let scenarios = Scenarios::checked_in().expect("load strict scenarios");
    let fixture = ScenarioFixture::new(
        "p04-c02-t04-public-operation-catalog",
        super::metrics::ScenarioMetrics::new(),
    )
    .expect("catalog fixture");
    let process = McpProcess::spawn(&fixture).expect("production MCP process");
    let client = process.client();
    client.initialize().expect("initialize");
    let tools = client.request("tools/list", json!({})).expect("tools/list");
    let resources = client
        .request("resources/list", json!({}))
        .expect("resources/list");
    super::validate_discovery(&tools, &resources).expect("raw production descriptor contract");
    validate_live_help(&catalog, &client, &tools).expect("compact/JSON help evidence");
    let uri = catalog
        .resources
        .first()
        .map(|row| row.uri.as_str())
        .unwrap_or("ui://surgeist/missing-catalog-resource");
    let read = client
        .request("resources/read", json!({"uri": uri}))
        .unwrap_or(Value::Null);
    let rejected = client
        .request(
            "resources/read",
            json!({"uri": "ui://surgeist/unknown-resource.html"}),
        )
        .is_err();
    let observed = validate_catalog(&catalog, &scenarios, &tools, &resources, &read, rejected)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(observed, report(&catalog, &scenarios));
    eprintln!("T04_CATALOG_VALIDATED {observed}");
    process.close().expect("catalog process exits");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p04_c02_t04_unknown_schema_discriminator_is_discovered() {
        let catalog = load_catalog().expect("catalog");
        let tools = json!({"tools":[{
            "name":"coordinator_generate",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "mode":{"type":"string","enum":["preview","apply","unknown"]}
                }
            }
        }]});
        let mut failures = BTreeSet::new();
        validate_discriminators(&catalog, &tools, &mut failures);
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("\"unknown\"")),
            "{failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_reports_are_stable() {
        let catalog = load_catalog().expect("catalog");
        let scenarios = Scenarios::checked_in().expect("scenarios");
        assert_eq!(
            report(&catalog, &scenarios),
            "operations=41 tools=23 resources=1 scenarios=5"
        );
        let mut unsorted = catalog.clone();
        unsorted.operations.swap(0, 1);
        let mut failures = BTreeSet::new();
        validate_order(&unsorted, &mut failures);
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("not strictly sorted")),
            "{failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_tool_and_resource_asymmetry_is_actionable() {
        let catalog = load_catalog().expect("catalog");
        let mut failures = BTreeSet::new();
        validate_inventory(
            &catalog,
            &json!({"tools": []}),
            &json!({"resources": []}),
            &mut failures,
        );
        let report = failures.into_iter().collect::<Vec<_>>().join("\n");
        assert!(report.contains("tool inventory asymmetry"), "{report}");
        assert!(report.contains("resource inventory asymmetry"), "{report}");
    }

    #[test]
    fn p04_c02_t04_unknown_coverage_key_is_rejected() {
        let unknown = Coverage::Invariant {
            id: "not-registered".to_owned(),
        };
        let error = super::super::coverage_registry::validate_scenario_key(&unknown)
            .expect_err("unknown key admitted");
        assert!(error.contains("unknown coverage key"), "{error}");
    }

    #[test]
    fn p04_c02_t04_stable_errors_invariants_and_edges_require_scenarios() {
        let scenarios = Scenarios(BTreeMap::new());
        let mut failures = BTreeSet::new();
        validate_required_keys(&scenarios, &mut failures);
        let report = failures.into_iter().collect::<Vec<_>>().join("\n");
        assert!(report.contains("stable error"), "{report}");
        assert!(report.contains("critical invariant"), "{report}");
        assert!(report.contains("critical edge"), "{report}");
    }

    #[test]
    fn p04_c02_t04_unlinked_and_dangling_scenarios_are_rejected() {
        let scenarios = Scenarios::checked_in().expect("scenarios");
        let empty = Catalog {
            schema: 1,
            operations: Vec::new(),
            resources: Vec::new(),
        };
        let mut failures = BTreeSet::new();
        validate_links(&empty, &scenarios, &mut failures);
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("is not linked")),
            "{failures:?}"
        );

        let mut dangling = load_catalog().expect("catalog");
        dangling.operations[0].success_scenarios = vec![EvidenceReference {
            scenario_id: "missing-scenario".to_owned(),
            step_id: "missing-step".to_owned(),
            category: EvidenceCategory::Success,
            discriminators: dangling.operations[0].discriminators.clone(),
        }];
        let mut failures = BTreeSet::new();
        validate_links(&dangling, &scenarios, &mut failures);
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("dangling success scenario")),
            "{failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_each_evidence_class_is_mandatory() {
        let scenarios = Scenarios::checked_in().expect("scenarios");
        let clear = [
            "success",
            "rejection",
            "help",
            "input schema",
            "output schema",
            "annotation",
            "compact",
            "JSON",
        ];
        for (index, label) in clear.into_iter().enumerate() {
            let mut catalog = load_catalog().expect("catalog");
            let row = &mut catalog.operations[0];
            match index {
                0 => row.success_scenarios.clear(),
                1 => row.rejection_scenarios.clear(),
                2 => row.help_scenarios.clear(),
                3 => row.input_schema_scenarios.clear(),
                4 => row.output_schema_scenarios.clear(),
                5 => row.annotation_scenarios.clear(),
                6 => row.compact_scenarios.clear(),
                7 => row.json_scenarios.clear(),
                _ => unreachable!(),
            }
            let mut failures = BTreeSet::new();
            validate_links(&catalog, &scenarios, &mut failures);
            assert!(
                failures
                    .iter()
                    .any(|failure| failure.contains(&format!("lacks {label} evidence"))),
                "{label}: {failures:?}"
            );
        }
    }

    #[test]
    fn p04_c02_t04_evidence_requires_a_matching_executed_asserted_step() {
        let mut catalog = load_catalog().expect("catalog");
        let scenarios = Scenarios::checked_in().expect("scenarios");
        catalog.operations[0].success_scenarios[0].step_id = "help-admin-correct-json".to_owned();
        let mut failures = BTreeSet::new();
        validate_links(&catalog, &scenarios, &mut failures);
        assert!(
            failures.iter().any(|failure| {
                failure.contains("admin_correct.release_reservation")
                    && failure.contains("success")
                    && failure.contains("expected direct operation")
            }),
            "mismatched step evidence was accepted: {failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_registry_keys_without_scenario_coverage_are_rejected() {
        let scenarios = Scenarios(BTreeMap::new());
        let mut failures = BTreeSet::new();
        validate_required_keys(&scenarios, &mut failures);
        assert!(
            failures.iter().any(|failure| {
                failure == "registry key assignment:eligible has no mandatory scenario coverage"
            }),
            "registry-minus-scenario drift was accepted: {failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_platform_and_tier_membership_are_closed() {
        let scenarios = Scenarios::checked_in().expect("scenarios");
        let scenario = scenarios
            .0
            .get("public-operation-contract")
            .expect("public scenario");
        let incompatible = if cfg!(unix) {
            Platform::NonUnix
        } else {
            Platform::Unix
        };
        let mut failures = BTreeSet::new();
        validate_membership(
            "synthetic-row",
            scenario,
            incompatible,
            Tier::Fast,
            &mut failures,
        );
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("incompatible platform")),
            "{failures:?}"
        );

        let mut authored: Value =
            serde_json::from_str(include_str!("scenario_cases/schema-v1/valid-minimal.json"))
                .expect("minimal scenario JSON");
        authored["id"] = json!("comprehensive-membership");
        authored["tier"] = json!("comprehensive");
        let bytes = serde_json::to_vec(&authored).expect("scenario JSON");
        let comprehensive = super::super::scenario_loader::parse_scenario_bytes(
            Path::new("generated-comprehensive-membership.json"),
            &bytes,
        )
        .expect("comprehensive scenario");
        let mut failures = BTreeSet::new();
        validate_membership(
            "fast-only-row",
            &comprehensive,
            Platform::Any,
            Tier::Fast,
            &mut failures,
        );
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("above permitted Fast")),
            "{failures:?}"
        );
    }
}
