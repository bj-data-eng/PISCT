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
    scenario_model::{Coverage, Platform, Tier, TransitionEdge, ValidatedScenario},
    scenario_runner::run_checked_in_scenario_by_id,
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
    success_scenarios: Vec<String>,
    rejection_scenarios: Vec<String>,
    help_scenarios: Vec<String>,
    input_schema_scenarios: Vec<String>,
    output_schema_scenarios: Vec<String>,
    annotation_scenarios: Vec<String>,
    compact_scenarios: Vec<String>,
    json_scenarios: Vec<String>,
    platform: Platform,
    highest_tier: Tier,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
struct Discriminator {
    path: String,
    value: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceRow {
    id: String,
    uri: String,
    discovery_scenarios: Vec<String>,
    read_scenarios: Vec<String>,
    rejection_scenarios: Vec<String>,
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
        for (kind, ids) in [
            ("success", &row.success_scenarios),
            ("rejection", &row.rejection_scenarios),
            ("help", &row.help_scenarios),
            ("input schema", &row.input_schema_scenarios),
            ("output schema", &row.output_schema_scenarios),
            ("annotation", &row.annotation_scenarios),
            ("compact", &row.compact_scenarios),
            ("JSON", &row.json_scenarios),
        ] {
            if ids.is_empty() {
                failures.insert(format!("{} lacks {kind} evidence", row.id));
            }
            for id in ids {
                linked.insert(id.clone());
                let Some(scenario) = scenarios.0.get(id) else {
                    failures.insert(format!("{} has dangling {kind} scenario {id:?}", row.id));
                    continue;
                };
                validate_membership(&row.id, scenario, row.platform, row.highest_tier, failures);
                let keys = scenario_keys(scenario);
                if !keys.contains(&tool_key) {
                    failures.insert(format!(
                        "{} {kind} scenario {id:?} omits {}",
                        row.id,
                        tool_key.canonical()
                    ));
                }
                if !keys.contains(&variant_key) {
                    failures.insert(format!(
                        "{} {kind} scenario {id:?} omits {}",
                        row.id,
                        variant_key.canonical()
                    ));
                }
            }
        }
    }
    for row in &catalog.resources {
        for (kind, ids) in [
            ("discovery", &row.discovery_scenarios),
            ("read", &row.read_scenarios),
            ("rejection", &row.rejection_scenarios),
        ] {
            if ids.is_empty() {
                failures.insert(format!("{} lacks resource {kind} evidence", row.id));
            }
            for id in ids {
                linked.insert(id.clone());
                let Some(scenario) = scenarios.0.get(id) else {
                    failures.insert(format!("{} has dangling {kind} scenario {id:?}", row.id));
                    continue;
                };
                validate_membership(&row.id, scenario, row.platform, row.highest_tier, failures);
                if !scenario_keys(scenario)
                    .iter()
                    .any(|key| matches!(key, CoverageKey::Resource(uri) if uri.as_str() == row.uri))
                {
                    failures.insert(format!(
                        "{} {kind} scenario {id:?} omits resource:{}",
                        row.id, row.uri
                    ));
                }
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
    run_checked_in_scenario_by_id("public-operation-contract")
        .unwrap_or_else(|error| panic!("{error}"));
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
            "operations=41 tools=23 resources=1 scenarios=4"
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
        dangling.operations[0].success_scenarios = vec!["missing-scenario".to_owned()];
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
