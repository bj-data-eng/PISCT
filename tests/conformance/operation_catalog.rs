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
        TransitionEdgeKey, registry,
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
    pre_states: Vec<PreState>,
    coverage_evidence: Vec<CoverageEvidenceReference>,
    operations: Vec<OperationRow>,
    resources: Vec<ResourceRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct OperationRow {
    id: String,
    tool: String,
    pre_state: PreState,
    #[serde(default)]
    pre_state_evidence: Option<PreStateEvidence>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PreState {
    Any,
    AssignmentReserved,
    AssignmentVerified,
    DocumentDraft,
    GenerationAuthorized,
    HierarchyAuthored,
    InitialWorkspace,
    PlanningAccepted,
    PlanningPublished,
    ProjectAuthored,
    ProjectStarted,
    PublicationAccepted,
    PublicationAuthorized,
    PublicationPrepared,
    PurgePreviewed,
    Stateless,
}

impl PreState {
    const ALL: [Self; 16] = [
        Self::Any,
        Self::AssignmentReserved,
        Self::AssignmentVerified,
        Self::DocumentDraft,
        Self::GenerationAuthorized,
        Self::HierarchyAuthored,
        Self::InitialWorkspace,
        Self::PlanningAccepted,
        Self::PlanningPublished,
        Self::ProjectAuthored,
        Self::ProjectStarted,
        Self::PublicationAccepted,
        Self::PublicationAuthorized,
        Self::PublicationPrepared,
        Self::PurgePreviewed,
        Self::Stateless,
    ];

    const fn requires_evidence(self) -> bool {
        !matches!(self, Self::Any | Self::Stateless)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct PreStateEvidence {
    scenario_id: String,
    step_id: String,
    predicate: AssertionPredicate,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct CoverageEvidenceReference {
    key: String,
    scenario_id: String,
    step_id: String,
    predicate: CoveragePredicate,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CoveragePredicate {
    Call {
        expected: ExpectedResult,
        assertion: AssertionPredicate,
    },
    Invariant {
        id: String,
        assertion: AssertionPredicate,
    },
    SourceToolError {
        test_id: String,
        code: String,
        retryable: bool,
        scenario_assertion: AssertionPredicate,
    },
    StartupFailure {
        code: String,
    },
    Transition {
        source_step_id: String,
        operation_step_id: String,
        destination_step_id: String,
        edge: TransitionEdge,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum AssertionPredicate {
    PointerEquals { pointer: String, value: Value },
    PointerPresent { pointer: String },
    StateUnchanged,
    CursorDelta { delta: u64 },
    ToolError { code: String, retryable: bool },
    CapturedEqual { left: String, right: String },
    RestartEqual { before: String, after: String },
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
    validate_pre_states(catalog, scenarios, &mut failures);
    validate_inventory(catalog, tools, resources, &mut failures);
    validate_discriminators(catalog, tools, &mut failures);
    validate_links(catalog, scenarios, &mut failures);
    validate_required_keys(catalog, scenarios, &mut failures);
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

fn validate_pre_states(catalog: &Catalog, scenarios: &Scenarios, failures: &mut BTreeSet<String>) {
    if catalog.pre_states != PreState::ALL {
        failures.insert(format!(
            "named pre-state catalog drift: expected={:?} observed={:?}",
            PreState::ALL,
            catalog.pre_states
        ));
    }
    for row in &catalog.operations {
        if !row.pre_state.requires_evidence() {
            if row.pre_state_evidence.is_some() {
                failures.insert(format!(
                    "{} supplies pre-state evidence for {:?}",
                    row.id, row.pre_state
                ));
            }
            continue;
        }
        let Some(reference) = &row.pre_state_evidence else {
            failures.insert(format!("{} lacks named pre-state evidence", row.id));
            continue;
        };
        let Some(scenario) = scenarios.0.get(&reference.scenario_id) else {
            failures.insert(format!(
                "{} has dangling pre-state scenario {:?}",
                row.id, reference.scenario_id
            ));
            continue;
        };
        let Some(checkpoint) = find_call_step(scenario, &reference.step_id) else {
            failures.insert(format!(
                "{} pre-state {:?} lacks checkpoint step {:?}",
                row.id, row.pre_state, reference.step_id
            ));
            continue;
        };
        if checkpoint.expected != ExpectedResult::Success
            || !checkpoint
                .assertions
                .iter()
                .any(|assertion| reference.predicate.matches(assertion))
        {
            failures.insert(format!(
                "{} pre-state {:?} checkpoint {:?} does not assert its exact predicate",
                row.id, row.pre_state, reference.step_id
            ));
        }
        let checkpoint_index = find_step_index(scenario, &reference.step_id)
            .expect("call evidence has one top-level or parallel parent index");
        let mut ordered_operation = false;
        for operation in row.success_scenarios.iter().chain(&row.rejection_scenarios) {
            if operation.scenario_id != reference.scenario_id {
                continue;
            }
            if let Some(operation_index) = find_step_index(scenario, &operation.step_id)
                && checkpoint_index < operation_index
            {
                ordered_operation = true;
            }
        }
        if !ordered_operation {
            failures.insert(format!(
                "{} pre-state {:?} checkpoint {:?} is not established before operation evidence",
                row.id, row.pre_state, reference.step_id
            ));
        }
    }
}

impl AssertionPredicate {
    fn matches(&self, assertion: &Assertion) -> bool {
        match (self, assertion) {
            (
                Self::PointerEquals { pointer, value },
                Assertion::PointerEquals {
                    pointer: observed,
                    value: Some(observed_value),
                    capture: None,
                },
            ) => pointer == observed && value == observed_value,
            (Self::PointerPresent { pointer }, Assertion::PointerPresent { pointer: observed }) => {
                pointer == observed
            }
            (Self::StateUnchanged, Assertion::StateUnchanged) => true,
            (Self::CursorDelta { delta }, Assertion::CursorDelta { delta: observed }) => {
                delta == observed
            }
            (
                Self::ToolError { code, retryable },
                Assertion::ToolError {
                    code: observed_code,
                    retryable: observed_retryable,
                    ..
                },
            ) => code == observed_code && retryable == observed_retryable,
            (
                Self::CapturedEqual { left, right },
                Assertion::CapturedEqual {
                    left: observed_left,
                    right: observed_right,
                },
            ) => left == observed_left && right == observed_right,
            (
                Self::RestartEqual { before, after },
                Assertion::RestartEqual {
                    before: observed_before,
                    after: observed_after,
                },
            ) => before == observed_before && after == observed_after,
            _ => false,
        }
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

fn find_step_index(scenario: &ValidatedScenario, step_id: &str) -> Option<usize> {
    scenario
        .document()
        .steps()
        .iter()
        .position(|step| match step {
            Step::McpCall { id, .. }
            | Step::GitCommit { id, .. }
            | Step::GitDirty { id, .. }
            | Step::GitClean { id, .. }
            | Step::ServerRestart { id }
            | Step::ServerRestartFailure { id, .. }
            | Step::LeaderKill { id }
            | Step::Barrier { id, .. }
            | Step::Readback { id, .. } => id == step_id,
            Step::Parallel { id, calls, .. } => {
                id == step_id || calls.iter().any(|call| call.id() == step_id)
            }
        })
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

fn validate_required_keys(
    catalog: &Catalog,
    scenarios: &Scenarios,
    failures: &mut BTreeSet<String>,
) {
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
    let mut validated = BTreeSet::new();
    for row in &catalog.operations {
        let Ok(tool) = ToolId::parse(&row.tool) else {
            continue;
        };
        let variant = match Token::parse("request variant", &row.id) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let has_valid_step = [
            (EvidenceCategory::Success, row.success_scenarios.as_slice()),
            (
                EvidenceCategory::Rejection,
                row.rejection_scenarios.as_slice(),
            ),
        ]
        .into_iter()
        .flat_map(|(category, references)| {
            references
                .iter()
                .map(move |reference| (category, reference))
        })
        .any(|(category, reference)| {
            let Some(scenario) = scenarios.0.get(&reference.scenario_id) else {
                return false;
            };
            let mut local = BTreeSet::new();
            validate_operation_evidence(row, "coverage", category, reference, scenario, &mut local);
            local.is_empty()
        });
        if has_valid_step {
            validated.insert(CoverageKey::Tool(tool));
            validated.insert(CoverageKey::RequestVariant { tool, variant });
        }
    }
    for row in &catalog.resources {
        let has_valid_step = [
            (
                EvidenceCategory::ResourceDiscovery,
                row.discovery_scenarios.as_slice(),
            ),
            (
                EvidenceCategory::ResourceRead,
                row.read_scenarios.as_slice(),
            ),
            (
                EvidenceCategory::ResourceRejection,
                row.rejection_scenarios.as_slice(),
            ),
        ]
        .into_iter()
        .flat_map(|(category, references)| {
            references
                .iter()
                .map(move |reference| (category, reference))
        })
        .any(|(category, reference)| {
            let Some(scenario) = scenarios.0.get(&reference.scenario_id) else {
                return false;
            };
            let mut local = BTreeSet::new();
            validate_resource_evidence(row, "coverage", category, reference, scenario, &mut local);
            local.is_empty()
        });
        if has_valid_step
            && let Some(key) = expected
                .iter()
                .find(|key| matches!(key, CoverageKey::Resource(uri) if uri.as_str() == row.uri))
        {
            validated.insert(key.clone());
        }
    }
    for reference in &catalog.coverage_evidence {
        let Some(key) = expected
            .iter()
            .find(|key| key.canonical() == reference.key)
            .cloned()
        else {
            failures.insert(format!(
                "coverage evidence names unknown key {:?}",
                reference.key
            ));
            continue;
        };
        let Some(scenario) = scenarios.0.get(&reference.scenario_id) else {
            failures.insert(format!(
                "{} has dangling evidence scenario {:?}",
                reference.key, reference.scenario_id
            ));
            continue;
        };
        if !scenario_keys(scenario).contains(&key) {
            failures.insert(format!(
                "{} evidence scenario {:?} omits matching root discovery metadata",
                reference.key, reference.scenario_id
            ));
            continue;
        }
        if validate_coverage_evidence(reference, &key, scenario, catalog, scenarios, failures) {
            validated.insert(key);
        }
    }
    for key in expected.difference(&validated) {
        failures.insert(format!(
            "registry key {} has no validated step evidence",
            key.canonical()
        ));
    }
    for code in STABLE_ERROR_CODES {
        if !validated
            .iter()
            .any(|key| matches!(key, CoverageKey::ErrorCode(value) if value.as_str() == code))
        {
            failures.insert(format!(
                "stable error {code:?} has no fast validated step evidence"
            ));
        }
    }
    for invariant in CRITICAL_INVARIANTS {
        if !validated
            .iter()
            .any(|key| matches!(key, CoverageKey::Invariant(value) if value.as_str() == invariant))
        {
            failures.insert(format!(
                "critical invariant {invariant:?} has no fast validated step evidence"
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
        if !validated.contains(&required) {
            failures.insert(format!(
                "critical edge {} has no fast validated step evidence",
                required.canonical()
            ));
        }
    }
}

fn validate_coverage_evidence(
    reference: &CoverageEvidenceReference,
    key: &CoverageKey,
    scenario: &ValidatedScenario,
    catalog: &Catalog,
    scenarios: &Scenarios,
    failures: &mut BTreeSet<String>,
) -> bool {
    let identity = format!(
        "{} evidence {:?}/{}",
        reference.key, reference.scenario_id, reference.step_id
    );
    match &reference.predicate {
        CoveragePredicate::Call {
            expected,
            assertion,
        } => {
            let Some(step) = find_call_step(scenario, &reference.step_id) else {
                failures.insert(format!("{identity} lacks a matching call step"));
                return false;
            };
            if step.expected != *expected
                || !step
                    .assertions
                    .iter()
                    .any(|observed| assertion.matches(observed))
            {
                failures.insert(format!(
                    "{identity} does not match its exact expected result/assertion predicate"
                ));
                return false;
            }
            if let CoverageKey::ErrorCode(code) = key {
                let exact_error = matches!(
                    assertion,
                    AssertionPredicate::ToolError {
                        code: observed,
                        ..
                    } if observed == code.as_str()
                ) || code.as_str() == "protocol_error"
                    && *expected == ExpectedResult::ProtocolError;
                if !exact_error {
                    failures.insert(format!(
                        "{identity} does not assert stable error {:?}",
                        code.as_str()
                    ));
                    return false;
                }
            }
            true
        }
        CoveragePredicate::Invariant { id, assertion } => {
            let Some(CoverageKey::Invariant(expected)) =
                (matches!(key, CoverageKey::Invariant(_))).then_some(key)
            else {
                failures.insert(format!(
                    "{identity} uses invariant evidence for a non-invariant"
                ));
                return false;
            };
            let matching_assertion =
                find_call_step(scenario, &reference.step_id).is_some_and(|call| {
                    call.assertions
                        .iter()
                        .any(|actual| assertion.matches(actual))
                });
            if id != expected.as_str() || !matching_assertion {
                failures.insert(format!(
                    "{identity} invariant identity or exact executed assertion mismatch"
                ));
                return false;
            }
            validate_invariant(
                id,
                &reference.scenario_id,
                &reference.step_id,
                catalog,
                scenarios,
                failures,
            )
        }
        CoveragePredicate::SourceToolError {
            test_id,
            code,
            retryable,
            scenario_assertion,
        } => {
            let CoverageKey::ErrorCode(expected) = key else {
                failures.insert(format!(
                    "{identity} uses source tool-error evidence for a non-error"
                ));
                return false;
            };
            let source = include_str!("../../src/coordination/mcp.rs");
            let source_test = source
                .split_once(test_id)
                .map(|(_, tail)| tail.split("#[tokio::test]").next().unwrap_or(tail));
            let code_assertion = format!("assert_eq!({code}[\"code\"], \"{code}\");");
            let retryable_assertion = format!("assert_eq!({code}[\"retryable\"], {retryable});");
            let matching_scenario_assertion = find_call_step(scenario, &reference.step_id)
                .is_some_and(|call| {
                    call.assertions
                        .iter()
                        .any(|actual| scenario_assertion.matches(actual))
                });
            if expected.as_str() != code
                || !matching_scenario_assertion
                || source_test.is_none_or(|test| {
                    !test.contains(&code_assertion) || !test.contains(&retryable_assertion)
                })
            {
                failures.insert(format!(
                    "{identity} does not resolve exact scenario and source tool-error assertions \
                     for {test_id:?}"
                ));
                return false;
            }
            true
        }
        CoveragePredicate::StartupFailure { code } => {
            let CoverageKey::ErrorCode(expected) = key else {
                failures.insert(format!(
                    "{identity} uses startup-failure evidence for a non-error"
                ));
                return false;
            };
            let matching = scenario.document().steps().iter().any(|step| {
                matches!(
                    step,
                    Step::ServerRestartFailure {
                        id,
                        code: observed
                    } if id == &reference.step_id && observed == code
                )
            });
            if expected.as_str() != code || !matching {
                failures.insert(format!(
                    "{identity} does not execute matching startup failure {code:?}"
                ));
                return false;
            }
            true
        }
        CoveragePredicate::Transition {
            source_step_id,
            operation_step_id,
            destination_step_id,
            edge,
        } => {
            let CoverageKey::Transition {
                edge: expected_edge,
                ..
            } = key
            else {
                failures.insert(format!(
                    "{identity} uses transition evidence for a non-transition"
                ));
                return false;
            };
            let Some(source) = find_step_index(scenario, source_step_id) else {
                failures.insert(format!(
                    "{identity} lacks source-state step {source_step_id:?}"
                ));
                return false;
            };
            let Some(operation) = find_step_index(scenario, operation_step_id) else {
                failures.insert(format!(
                    "{identity} lacks transition step {operation_step_id:?}"
                ));
                return false;
            };
            let Some(destination) = find_step_index(scenario, destination_step_id) else {
                failures.insert(format!(
                    "{identity} lacks destination-state step {destination_step_id:?}"
                ));
                return false;
            };
            let Some(call) = find_call_step(scenario, operation_step_id) else {
                failures.insert(format!(
                    "{identity} transition operation is not an executed call"
                ));
                return false;
            };
            let semantic_shape = match edge {
                TransitionEdge::Positive => {
                    call.expected == ExpectedResult::Success
                        && !matches!(
                            call.state_effect,
                            StateEffect::None | StateEffect::Unchanged
                        )
                }
                TransitionEdge::Negative => {
                    matches!(
                        call.expected,
                        ExpectedResult::ToolError | ExpectedResult::ProtocolError
                    ) && matches!(
                        call.state_effect,
                        StateEffect::Unchanged | StateEffect::None
                    )
                }
            };
            let matching_edge = matches!(
                (edge, expected_edge),
                (TransitionEdge::Positive, TransitionEdgeKey::Positive)
                    | (TransitionEdge::Negative, TransitionEdgeKey::Negative)
            );
            if !matching_edge
                || reference.step_id != *operation_step_id
                || source > operation
                || operation > destination
                || call.assertions.is_empty()
                || !semantic_shape
            {
                failures.insert(format!(
                    "{identity} does not establish source, transition, and asserted destination in order"
                ));
                return false;
            }
            true
        }
    }
}

fn validate_invariant(
    id: &str,
    scenario_id: &str,
    step_id: &str,
    catalog: &Catalog,
    scenarios: &Scenarios,
    failures: &mut BTreeSet<String>,
) -> bool {
    let mut local = BTreeSet::new();
    let expected_anchor = match id {
        "bidirectional-catalog-linkage"
        | "closed-inlined-schemas"
        | "help-descriptor-parity"
        | "public-annotation-contract" => ("public-operation-contract", "help-admin-correct-json"),
        "closed-language"
        | "deterministic-runtime-diagnostics"
        | "preflight-before-process"
        | "reject-wrong-schema" => ("public-operation-contract", "reject-coordinator-create"),
        "deterministic-coverage-reports" | "stable-catalog-order" => {
            ("public-operation-contract", "success-coordinator-status")
        }
        "exact-public-inventory" => ("public-operation-contract", "resource-discovery"),
        "fixture-confinement" => ("public-operation-contract", "resource-read"),
        "public-format-parity" => ("public-operation-contract", "help-admin-correct-compact"),
        "resource-discovery-read-rejection" => ("public-operation-contract", "resource-rejection"),
        "retained-control-results" => ("control-results", "assert-control-results"),
        "status-is-public" => ("minimal-status", "read-status"),
        "typed-runner-controls" => ("runner-controls", "final-readback"),
        other => {
            local.insert(format!("unknown invariant evidence predicate {other:?}"));
            ("", "")
        }
    };
    if (scenario_id, step_id) != expected_anchor {
        local.insert(format!(
            "invariant evidence anchor mismatch: expected={expected_anchor:?} \
             observed={:?}",
            (scenario_id, step_id)
        ));
    }
    match id {
        "bidirectional-catalog-linkage" => validate_links(catalog, scenarios, &mut local),
        "deterministic-coverage-reports" => {
            if report(catalog, scenarios) != report(catalog, scenarios) {
                local.insert("coverage report is nondeterministic".to_owned());
            }
        }
        "stable-catalog-order" => validate_order(catalog, &mut local),
        "exact-public-inventory"
        | "closed-inlined-schemas"
        | "help-descriptor-parity"
        | "public-annotation-contract"
        | "public-format-parity"
        | "resource-discovery-read-rejection"
        | "closed-language"
        | "deterministic-runtime-diagnostics"
        | "fixture-confinement"
        | "preflight-before-process"
        | "reject-wrong-schema"
        | "retained-control-results"
        | "status-is-public"
        | "typed-runner-controls" => {}
        _ => {}
    }
    if local.is_empty() {
        true
    } else {
        failures.extend(local.into_iter().map(|failure| format!("{id}: {failure}")));
        false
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
            "operations=41 tools=23 resources=1 scenarios=6"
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
        let catalog = load_catalog().expect("catalog");
        let scenarios = Scenarios(BTreeMap::new());
        let mut failures = BTreeSet::new();
        validate_required_keys(&catalog, &scenarios, &mut failures);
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
            pre_states: PreState::ALL.to_vec(),
            coverage_evidence: Vec::new(),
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
        let catalog = load_catalog().expect("catalog");
        let scenarios = Scenarios(BTreeMap::new());
        let mut failures = BTreeSet::new();
        validate_required_keys(&catalog, &scenarios, &mut failures);
        assert!(
            failures.iter().any(|failure| {
                failure == "registry key assignment:eligible has no validated step evidence"
            }),
            "registry-minus-scenario drift was accepted: {failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_registry_keys_require_matching_step_bound_evidence() {
        let scenarios = Scenarios::checked_in().expect("scenarios");
        for required in [
            "error:authorization_denied",
            "invariant:exact-public-inventory",
            "transition:positive:public_operation:success",
        ] {
            let mut catalog = load_catalog().expect("catalog");
            let evidence = catalog
                .coverage_evidence
                .iter_mut()
                .find(|evidence| evidence.key == required)
                .expect("mandatory evidence binding");
            evidence.step_id = "success-commit-validate".to_owned();
            let mut failures = BTreeSet::new();
            validate_required_keys(&catalog, &scenarios, &mut failures);
            assert!(
                failures.iter().any(|failure| failure.contains(required)),
                "{required} mismatched binding passed while root coverage stayed unchanged: \
                 {failures:?}"
            );
        }
    }

    #[test]
    fn p04_c02_t04_state_dependent_rows_require_named_pre_state() {
        let mut catalog = load_catalog().expect("catalog");
        catalog
            .operations
            .iter_mut()
            .find(|row| row.id == "coordinator_start")
            .expect("coordinator_start row")
            .pre_state_evidence = None;
        let scenarios = Scenarios::checked_in().expect("scenarios");
        let mut failures = BTreeSet::new();
        validate_pre_states(&catalog, &scenarios, &mut failures);
        assert!(
            failures
                .iter()
                .any(|failure| failure.contains("coordinator_start lacks named pre-state evidence")),
            "state-dependent catalog row passed without named pre-state: {failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_pre_state_must_be_established_before_operation_evidence() {
        let mut authored: Value = serde_json::from_str(include_str!(
            "scenario_cases/schema-v1/public-operation-contract.json"
        ))
        .expect("public operation scenario JSON");
        let steps = authored["steps"].as_array_mut().expect("steps");
        let create = steps
            .iter()
            .position(|step| step["id"] == "success-coordinator-create")
            .expect("create step");
        let start = steps
            .iter()
            .position(|step| step["id"] == "success-coordinator-start")
            .expect("start step");
        steps.swap(create, start);
        let bytes = serde_json::to_vec(&authored).expect("scenario JSON");
        let reordered = super::super::scenario_loader::parse_scenario_bytes(
            Path::new("public-operation-contract.json"),
            &bytes,
        )
        .expect("reordered scenario remains statically valid");
        let mut scenarios = Scenarios::checked_in().expect("scenarios");
        scenarios
            .0
            .insert(reordered.document().id().to_owned(), reordered);
        let catalog = load_catalog().expect("catalog");
        let mut failures = BTreeSet::new();
        validate_pre_states(&catalog, &scenarios, &mut failures);
        assert!(
            failures.iter().any(|failure| {
                failure.contains("coordinator_start")
                    && failure.contains("pre-state")
                    && failure.contains("before")
            }),
            "mismatched pre-state ordering passed catalog validation: {failures:?}"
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
