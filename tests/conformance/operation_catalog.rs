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
    scenario_loader::{discover_scenario_files, load_scenario_file, parse_scenario_bytes},
    scenario_model::{
        Assertion, Capture, Coverage, ExpectedResult, Platform, StateEffect, Step, Tier,
        TransitionEdge, ValidatedScenario,
    },
    scenario_normalization::normalize_public_value,
    scenario_runner::{
        run_checked_in_scenario_by_id, run_checked_in_scenario_reversing_parallel_for_test,
        run_failing_validated_scenario_for_test,
    },
    scenario_tiers::validate_mandatory_tier,
    scenarios::ValidatedDispatch,
};

const CATALOG_JSON: &str = include_str!("catalog/public-operations.json");
const FOCUSED_EVIDENCE_JSON: &str = include_str!("catalog/focused-test-evidence.json");
const STATEFUL_DECISIONS_JSON: &str = include_str!("catalog/stateful-decisions.json");
const EXHAUSTION_TEST_ID: &str =
    "coordination::mcp::tests::p04_c01_t06_rollback_code_and_cursor_exhaustion_have_no_effect";
const EXHAUSTION_TEST_COMMAND: &str = "cargo test --offline --locked --all-targets \
coordination::mcp::tests::p04_c01_t06_rollback_code_and_cursor_exhaustion_have_no_effect -- \
--exact --nocapture";
const CORRUPT_LEDGER_TEST_ID: &str = "coordination::database_family::tests::\
p04_c01_t02_malformed_event_payload_is_corrupt_before_open_without_artifacts";
const CORRUPT_LEDGER_TEST_COMMAND: &str = "cargo test --offline --locked --all-targets \
coordination::database_family::tests::\
p04_c01_t02_malformed_event_payload_is_corrupt_before_open_without_artifacts -- --exact --nocapture";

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
    CoordinatorAssignmentReserved,
    CoordinatorAssignmentVerified,
    DocumentDraft,
    GenerationAuthorized,
    HierarchyAuthored,
    InitialWorkspace,
    PlanningReviewAssignmentReserved,
    PlanningReviewAssignmentVerified,
    PlanningAccepted,
    PlanningPublished,
    ProjectAuthored,
    ProjectStarted,
    PublicationAccepted,
    PublicationAuthorized,
    PublicationPrepared,
    PurgePreviewed,
    Stateless,
    TaskReviewAssignmentReserved,
    WorkerAssignmentReserved,
}

impl PreState {
    const ALL: [Self; 20] = [
        Self::Any,
        Self::CoordinatorAssignmentReserved,
        Self::CoordinatorAssignmentVerified,
        Self::DocumentDraft,
        Self::GenerationAuthorized,
        Self::HierarchyAuthored,
        Self::InitialWorkspace,
        Self::PlanningReviewAssignmentReserved,
        Self::PlanningReviewAssignmentVerified,
        Self::PlanningAccepted,
        Self::PlanningPublished,
        Self::ProjectAuthored,
        Self::ProjectStarted,
        Self::PublicationAccepted,
        Self::PublicationAuthorized,
        Self::PublicationPrepared,
        Self::PurgePreviewed,
        Self::Stateless,
        Self::TaskReviewAssignmentReserved,
        Self::WorkerAssignmentReserved,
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
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct CoverageEvidenceReference {
    key: String,
    #[serde(default)]
    scenario_id: Option<String>,
    #[serde(default)]
    step_id: Option<String>,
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
        predicate: InvariantPredicate,
    },
    FocusedTestEvidence {
        evidence_id: String,
    },
    Transition {
        source_step_id: String,
        operation_step_id: String,
        destination_step_id: String,
        edge: TransitionEdge,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum InvariantPredicate {
    BidirectionalCatalogLinkage,
    ClosedInlinedSchemas,
    ClosedLanguage,
    DeterministicCoverageReports,
    DeterministicRuntimeDiagnostics,
    ExactPublicInventory,
    FixtureConfinement,
    HelpDescriptorParity,
    PreflightBeforeProcess,
    PublicAnnotationContract,
    PublicFormatParity,
    RejectWrongSchema,
    ResourceDiscoveryReadRejection,
    RetainedControlResults,
    StableCatalogOrder,
    StatusIsPublic,
    TypedRunnerControls,
}

impl InvariantPredicate {
    const ALL: [Self; 17] = [
        Self::BidirectionalCatalogLinkage,
        Self::ClosedInlinedSchemas,
        Self::ClosedLanguage,
        Self::DeterministicCoverageReports,
        Self::DeterministicRuntimeDiagnostics,
        Self::ExactPublicInventory,
        Self::FixtureConfinement,
        Self::HelpDescriptorParity,
        Self::PreflightBeforeProcess,
        Self::PublicAnnotationContract,
        Self::PublicFormatParity,
        Self::RejectWrongSchema,
        Self::ResourceDiscoveryReadRejection,
        Self::RetainedControlResults,
        Self::StableCatalogOrder,
        Self::StatusIsPublic,
        Self::TypedRunnerControls,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::BidirectionalCatalogLinkage => "bidirectional-catalog-linkage",
            Self::ClosedInlinedSchemas => "closed-inlined-schemas",
            Self::ClosedLanguage => "closed-language",
            Self::DeterministicCoverageReports => "deterministic-coverage-reports",
            Self::DeterministicRuntimeDiagnostics => "deterministic-runtime-diagnostics",
            Self::ExactPublicInventory => "exact-public-inventory",
            Self::FixtureConfinement => "fixture-confinement",
            Self::HelpDescriptorParity => "help-descriptor-parity",
            Self::PreflightBeforeProcess => "preflight-before-process",
            Self::PublicAnnotationContract => "public-annotation-contract",
            Self::PublicFormatParity => "public-format-parity",
            Self::RejectWrongSchema => "reject-wrong-schema",
            Self::ResourceDiscoveryReadRejection => "resource-discovery-read-rejection",
            Self::RetainedControlResults => "retained-control-results",
            Self::StableCatalogOrder => "stable-catalog-order",
            Self::StatusIsPublic => "status-is-public",
            Self::TypedRunnerControls => "typed-runner-controls",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ExecutedInvariantEvidence {
    proven: BTreeSet<InvariantPredicate>,
}

impl ExecutedInvariantEvidence {
    #[cfg(test)]
    fn complete_for_meta_test() -> Self {
        Self {
            proven: InvariantPredicate::ALL.into_iter().collect(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusedEvidenceDocument {
    schema: u64,
    evidence: Vec<FocusedTestEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusedTestEvidence {
    id: String,
    coverage_key: String,
    test_id: String,
    command: String,
    asserted_predicate: String,
    classification: FocusedEvidenceClassification,
    classification_reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FocusedEvidenceClassification {
    BoundedUnconstructible,
    RealStartupReplay,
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

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatefulDecisionCatalog {
    schema: u64,
    decisions: Vec<StatefulDecisionRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatefulDecisionRow {
    boundary: String,
    decision: String,
    operation_id: String,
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

pub(crate) fn catalog_scenario_ids() -> Result<BTreeSet<String>, String> {
    let catalog = load_catalog()?;
    let operation_ids = catalog.operations.iter().flat_map(|row| {
        row.success_scenarios
            .iter()
            .chain(&row.rejection_scenarios)
            .chain(&row.help_scenarios)
            .chain(&row.input_schema_scenarios)
            .chain(&row.output_schema_scenarios)
            .chain(&row.annotation_scenarios)
            .chain(&row.compact_scenarios)
            .chain(&row.json_scenarios)
            .map(|reference| reference.scenario_id.clone())
    });
    let resource_ids = catalog.resources.iter().flat_map(|row| {
        row.discovery_scenarios
            .iter()
            .chain(&row.read_scenarios)
            .chain(&row.rejection_scenarios)
            .map(|reference| reference.scenario_id.clone())
    });
    Ok(operation_ids.chain(resource_ids).collect())
}

fn load_stateful_decisions() -> Result<StatefulDecisionCatalog, String> {
    let catalog: StatefulDecisionCatalog = serde_json::from_str(STATEFUL_DECISIONS_JSON)
        .map_err(|error| format!("stateful decision catalog JSON is invalid: {error}"))?;
    if catalog.schema != 1 {
        return Err(format!(
            "stateful decision catalog schema must equal 1, observed {}",
            catalog.schema
        ));
    }
    Ok(catalog)
}

fn validate_stateful_decisions(
    decisions: &StatefulDecisionCatalog,
    operations: &Catalog,
) -> Result<String, String> {
    let mut failures = BTreeSet::new();
    if decisions.decisions.is_empty() {
        failures.insert("stateful decision catalog contains no classified boundaries".to_owned());
    }
    if !decisions.decisions.windows(2).all(|pair| pair[0] < pair[1]) {
        failures.insert(
            "stateful decision rows are not strictly sorted by boundary, decision, and operation ID"
                .to_owned(),
        );
    }
    let mut identities = BTreeSet::new();
    for decision in &decisions.decisions {
        if decision.boundary.is_empty() || decision.decision.is_empty() {
            failures.insert("stateful decision identity is empty".to_owned());
        }
        if !identities.insert((decision.boundary.as_str(), decision.decision.as_str())) {
            failures.insert(format!(
                "duplicate stateful decision {}.{}",
                decision.boundary, decision.decision
            ));
        }
        let Some(operation) = operations
            .operations
            .iter()
            .find(|operation| operation.id == decision.operation_id)
        else {
            failures.insert(format!(
                "{}.{} has no operation-catalog classification {:?}",
                decision.boundary, decision.decision, decision.operation_id
            ));
            continue;
        };
        if operation.rejection_scenarios.is_empty() {
            failures.insert(format!(
                "{}.{} maps to {} without rejection evidence",
                decision.boundary, decision.decision, decision.operation_id
            ));
        }
        if operation.success_scenarios.is_empty()
            && (operation.success_applicable
                || operation
                    .success_inapplicable_reason
                    .as_deref()
                    .is_none_or(str::is_empty))
        {
            failures.insert(format!(
                "{}.{} maps to {} without success evidence or its frozen inapplicability",
                decision.boundary, decision.decision, decision.operation_id
            ));
        }
    }
    if failures.is_empty() {
        Ok(format!(
            "T05_STATEFUL_DECISIONS_VALIDATED decisions={} operation_rows={}",
            decisions.decisions.len(),
            operations.operations.len()
        ))
    } else {
        Err(format!(
            "stateful decision catalog drift:\n{}",
            failures.into_iter().collect::<Vec<_>>().join("\n")
        ))
    }
}

fn load_focused_evidence() -> Result<BTreeMap<String, FocusedTestEvidence>, String> {
    let document: FocusedEvidenceDocument = serde_json::from_str(FOCUSED_EVIDENCE_JSON)
        .map_err(|error| format!("focused-test evidence JSON is invalid: {error}"))?;
    validate_focused_evidence_document(document)
}

fn validate_focused_evidence_document(
    document: FocusedEvidenceDocument,
) -> Result<BTreeMap<String, FocusedTestEvidence>, String> {
    if document.schema != 1 {
        return Err(format!(
            "focused-test evidence schema must equal 1, observed {}",
            document.schema
        ));
    }
    let mut evidence = BTreeMap::new();
    let mut previous = None;
    for receipt in document.evidence {
        if previous
            .as_deref()
            .is_some_and(|value: &str| value >= receipt.id.as_str())
        {
            return Err(format!(
                "focused-test evidence is not strictly sorted: previous={previous:?} current={:?}",
                receipt.id
            ));
        }
        if ![EXHAUSTION_TEST_ID, CORRUPT_LEDGER_TEST_ID].contains(&receipt.test_id.as_str()) {
            return Err(format!(
                "{} names unexpected focused test {:?}",
                receipt.id, receipt.test_id
            ));
        }
        if ![EXHAUSTION_TEST_COMMAND, CORRUPT_LEDGER_TEST_COMMAND]
            .contains(&receipt.command.as_str())
        {
            return Err(format!(
                "{} names unexpected focused command {:?}",
                receipt.id, receipt.command
            ));
        }
        if receipt.asserted_predicate.is_empty() {
            return Err(format!(
                "{} omits its asserted predicate identity",
                receipt.id
            ));
        }
        if receipt.classification_reason.is_empty() {
            return Err(format!(
                "{} omits its focused-evidence classification reason",
                receipt.id
            ));
        }
        previous = Some(receipt.id.clone());
        if evidence.insert(receipt.id.clone(), receipt).is_some() {
            return Err("focused-test evidence IDs are not unique".to_owned());
        }
    }
    let expected = BTreeMap::from([
        (
            "code-exhaustion-exact-no-effect",
            (
                "error:code_exhausted",
                "code-exhausted-code-retryability-fields-projection-events-cursor-unchanged",
                EXHAUSTION_TEST_ID,
                EXHAUSTION_TEST_COMMAND,
                FocusedEvidenceClassification::BoundedUnconstructible,
            ),
        ),
        (
            "corrupt-ledger-startup-replay-no-effect",
            (
                "error:corrupt_ledger",
                "corrupt-ledger-structured-nonretryable-startup-replay-rejection-no-serving-or-mutation",
                CORRUPT_LEDGER_TEST_ID,
                CORRUPT_LEDGER_TEST_COMMAND,
                FocusedEvidenceClassification::RealStartupReplay,
            ),
        ),
        (
            "cursor-exhaustion-exact-no-effect",
            (
                "error:cursor_exhausted",
                "cursor-exhausted-code-retryability-fields-projection-events-cursor-unchanged",
                EXHAUSTION_TEST_ID,
                EXHAUSTION_TEST_COMMAND,
                FocusedEvidenceClassification::BoundedUnconstructible,
            ),
        ),
    ]);
    for (id, (coverage_key, predicate, test_id, command, classification)) in expected {
        let receipt = evidence
            .get(id)
            .ok_or_else(|| format!("focused-test evidence omits {id:?}"))?;
        if receipt.coverage_key != coverage_key
            || receipt.asserted_predicate != predicate
            || receipt.test_id != test_id
            || receipt.command != command
            || receipt.classification != classification
        {
            return Err(format!(
                "{id} focused-test evidence mapping mismatch: key={:?} predicate={:?} test={:?} command={:?} classification={:?}",
                receipt.coverage_key,
                receipt.asserted_predicate,
                receipt.test_id,
                receipt.command,
                receipt.classification,
            ));
        }
    }
    if evidence.len() != 3 {
        return Err(format!(
            "focused-test evidence must contain exactly three receipts, observed {}",
            evidence.len()
        ));
    }
    Ok(evidence)
}

fn validate_catalog(
    catalog: &Catalog,
    scenarios: &Scenarios,
    invariant_evidence: &ExecutedInvariantEvidence,
    tools: &Value,
    resources: &Value,
    resource_read: &Value,
    resource_rejected: bool,
) -> Result<String, String> {
    let mut failures = BTreeSet::new();
    let focused_evidence = match load_focused_evidence() {
        Ok(evidence) => evidence,
        Err(error) => {
            failures.insert(error);
            BTreeMap::new()
        }
    };
    validate_order(catalog, &mut failures);
    validate_pre_states(catalog, scenarios, &mut failures);
    validate_inventory(catalog, tools, resources, &mut failures);
    validate_discriminators(catalog, tools, &mut failures);
    validate_links(catalog, scenarios, &mut failures);
    validate_required_keys(
        catalog,
        scenarios,
        &focused_evidence,
        invariant_evidence,
        &mut failures,
    );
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
        if checkpoint.expected != ExpectedResult::Success {
            failures.insert(format!(
                "{} pre-state {:?} checkpoint {:?} is not a successful public checkpoint",
                row.id, row.pre_state, reference.step_id
            ));
        }
        if !establishes_public_pre_state(row.pre_state, &checkpoint) {
            failures.insert(format!(
                "{} pre-state {:?} checkpoint {:?} lacks its exact public checkpoint fields",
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

fn establishes_public_pre_state(pre_state: PreState, checkpoint: &CallEvidence<'_>) -> bool {
    let equals = |pointer: &str, expected: &str| {
        checkpoint.assertions.iter().any(|assertion| {
            matches!(
                assertion,
                Assertion::PointerEquals {
                    pointer: observed,
                    value: Some(Value::String(value)),
                    capture: None,
                } if observed == pointer && value == expected
            )
        })
    };
    let equals_bool = |pointer: &str, expected: bool| {
        checkpoint.assertions.iter().any(|assertion| {
            matches!(
                assertion,
                Assertion::PointerEquals {
                    pointer: observed,
                    value: Some(Value::Bool(value)),
                    capture: None,
                } if observed == pointer && *value == expected
            )
        })
    };
    match pre_state {
        PreState::Any | PreState::Stateless => true,
        PreState::InitialWorkspace => equals_bool("/structuredContent/workspace/registered", false),
        PreState::ProjectAuthored => {
            checkpoint.tool == "coordinator_create"
                && equals("/structuredContent/kind", "project")
                && equals("/structuredContent/path", "P01")
        }
        PreState::ProjectStarted => {
            checkpoint.tool == "coordinator_start"
                && equals("/structuredContent/path", "P01")
                && equals("/structuredContent/operation", "coordinator_start")
        }
        PreState::HierarchyAuthored => {
            checkpoint.tool == "coordinator_create"
                && equals("/structuredContent/kind", "task")
                && equals("/structuredContent/path", "P01/I01/S01/C01/T02")
        }
        PreState::CoordinatorAssignmentReserved => {
            checkpoint.tool == "coordinator_next"
                && equals("/structuredContent/state", "checked_out")
                && equals("/structuredContent/role", "coordinator")
                && equals("/structuredContent/stage", "authored_planning")
        }
        PreState::CoordinatorAssignmentVerified => {
            checkpoint.tool == "coordinator_verify"
                && equals("/structuredContent/required_gate", "not_applicable")
                && equals("/structuredContent/role", "coordinator")
                && equals("/structuredContent/stage", "authored_planning")
        }
        PreState::PlanningReviewAssignmentReserved => {
            checkpoint.tool == "coordinator_next"
                && equals("/structuredContent/state", "checked_out")
                && equals("/structuredContent/role", "reviewer")
                && equals("/structuredContent/stage", "planning_review")
        }
        PreState::PlanningReviewAssignmentVerified => {
            checkpoint.tool == "coordinator_verify"
                && equals("/structuredContent/required_gate", "not_applicable")
                && equals("/structuredContent/role", "reviewer")
                && equals("/structuredContent/stage", "planning_review")
        }
        PreState::TaskReviewAssignmentReserved => {
            checkpoint.tool == "coordinator_next"
                && equals("/structuredContent/state", "checked_out")
                && equals("/structuredContent/role", "reviewer")
                && equals("/structuredContent/stage", "task_review")
        }
        PreState::WorkerAssignmentReserved => {
            checkpoint.tool == "coordinator_next"
                && equals("/structuredContent/state", "checked_out")
                && equals("/structuredContent/role", "worker")
                && equals("/structuredContent/stage", "implementation")
        }
        PreState::DocumentDraft => {
            equals("/structuredContent/path", "P01")
                && (checkpoint.tool == "document_read"
                    || checkpoint.tool == "coordinator_edit"
                        && equals("/structuredContent/operation", "coordinator_edit"))
        }
        PreState::GenerationAuthorized => {
            checkpoint.tool == "coordinator_prompt"
                && equals("/structuredContent/prompt/role", "coordinator")
                && equals("/structuredContent/prompt/action", "generate")
                && equals(
                    "/structuredContent/prompt/stage",
                    "generated_planning_snapshot",
                )
        }
        PreState::PlanningAccepted => {
            checkpoint.tool == "coordinator_submit"
                && checkpoint.arguments.get("outcome").and_then(Value::as_str) == Some("accepted")
                && equals("/structuredContent/operation", "coordinator_submit")
        }
        PreState::PlanningPublished => {
            checkpoint.tool == "coordinator_publish"
                && equals("/structuredContent/operation", "document_revision")
                && equals("/structuredContent/path", "P01/I01/S01/C01/T02")
        }
        PreState::PublicationAuthorized => {
            checkpoint.tool == "coordinator_prompt"
                && equals("/structuredContent/prompt/role", "coordinator")
                && equals("/structuredContent/prompt/action", "publish")
                && equals("/structuredContent/prompt/stage", "authorized_publication")
        }
        PreState::PublicationPrepared => {
            checkpoint.tool == "coordinator_publish"
                && equals("/structuredContent/path", "P01")
                && equals("/structuredContent/operation", "publication_prepare")
        }
        PreState::PublicationAccepted => {
            checkpoint.tool == "coordinator_submit"
                && checkpoint.arguments.get("outcome").and_then(Value::as_str) == Some("accepted")
                && equals("/structuredContent/operation", "coordinator_submit")
        }
        PreState::PurgePreviewed => {
            checkpoint.tool == "admin_purge"
                && equals_bool("/structuredContent/purged", false)
                && checkpoint.assertions.iter().any(|assertion| {
                    matches!(
                        assertion,
                        Assertion::PointerPresent { pointer }
                            if pointer == "/structuredContent/confirmation"
                    )
                })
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
            if required {
                let evidence_tiers = references
                    .iter()
                    .filter_map(|reference| scenarios.0.get(&reference.scenario_id))
                    .map(|scenario| scenario.document().tier())
                    .collect::<Vec<_>>();
                if let Err(error) = validate_mandatory_tier(
                    &format!("{}.{}", row.id, kind.replace(' ', "_")),
                    row.highest_tier,
                    &evidence_tiers,
                ) {
                    failures.insert(error);
                }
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
            let evidence_tiers = references
                .iter()
                .filter_map(|reference| scenarios.0.get(&reference.scenario_id))
                .map(|scenario| scenario.document().tier())
                .collect::<Vec<_>>();
            if let Err(error) = validate_mandatory_tier(
                &format!("{}.resource_{kind}", row.id),
                row.highest_tier,
                &evidence_tiers,
            ) {
                failures.insert(error);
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
    captures: &'a [Capture],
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
                captures,
                state_effect,
                ..
            }
            | Step::Readback {
                id,
                tool,
                arguments,
                expected,
                assertions,
                captures,
                state_effect,
                ..
            } if id == step_id => {
                return Some(CallEvidence {
                    tool,
                    arguments,
                    expected: *expected,
                    assertions,
                    captures,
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
                        captures: call.captures(),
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
    focused_evidence: &BTreeMap<String, FocusedTestEvidence>,
    invariant_evidence: &ExecutedInvariantEvidence,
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
        if let CoveragePredicate::FocusedTestEvidence { evidence_id } = &reference.predicate {
            let Some(receipt) = focused_evidence.get(evidence_id) else {
                failures.insert(format!(
                    "{} names missing focused-test evidence {:?}",
                    reference.key, evidence_id
                ));
                continue;
            };
            if reference.scenario_id.is_some() || reference.step_id.is_some() {
                failures.insert(format!(
                    "{} focused-test evidence must not claim scenario execution",
                    reference.key
                ));
                continue;
            }
            if receipt.coverage_key != reference.key {
                failures.insert(format!(
                    "{} focused-test evidence {:?} is mapped to {:?}",
                    reference.key, evidence_id, receipt.coverage_key
                ));
                continue;
            }
            validated.insert(key);
            continue;
        }
        let Some(scenario_id) = reference.scenario_id.as_deref() else {
            failures.insert(format!("{} omits evidence scenario", reference.key));
            continue;
        };
        let Some(step_id) = reference.step_id.as_deref() else {
            failures.insert(format!("{} omits evidence step", reference.key));
            continue;
        };
        let Some(scenario) = scenarios.0.get(scenario_id) else {
            failures.insert(format!(
                "{} has dangling evidence scenario {:?}",
                reference.key, scenario_id
            ));
            continue;
        };
        if !scenario_keys(scenario).contains(&key) {
            failures.insert(format!(
                "{} evidence scenario {:?} omits matching root discovery metadata",
                reference.key, scenario_id
            ));
            continue;
        }
        if validate_coverage_evidence(
            reference,
            step_id,
            &key,
            scenario,
            invariant_evidence,
            failures,
        ) {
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
    step_id: &str,
    key: &CoverageKey,
    scenario: &ValidatedScenario,
    invariant_evidence: &ExecutedInvariantEvidence,
    failures: &mut BTreeSet<String>,
) -> bool {
    let identity = format!(
        "{} evidence {:?}/{}",
        reference.key,
        reference.scenario_id.as_deref().unwrap_or("<focused-test>"),
        step_id
    );
    match &reference.predicate {
        CoveragePredicate::Call {
            expected,
            assertion,
        } => {
            let Some(step) = find_call_step(scenario, step_id) else {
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
        CoveragePredicate::Invariant { predicate } => {
            let Some(CoverageKey::Invariant(expected)) =
                (matches!(key, CoverageKey::Invariant(_))).then_some(key)
            else {
                failures.insert(format!(
                    "{identity} uses invariant evidence for a non-invariant"
                ));
                return false;
            };
            if predicate.as_str() != expected.as_str()
                || !invariant_evidence.proven.contains(predicate)
            {
                failures.insert(format!(
                    "{identity} invariant identity or independent executed semantic receipt mismatch"
                ));
                return false;
            }
            true
        }
        CoveragePredicate::FocusedTestEvidence { .. } => {
            failures.insert(format!(
                "{identity} focused-test evidence entered scenario validation"
            ));
            false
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
                || step_id != operation_step_id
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

fn execute_invariant_evidence(
    authority: &ValidatedDispatch,
    catalog: &Catalog,
    scenarios: &Scenarios,
    client: &McpClient,
    tools: &Value,
    resources: &Value,
    resource_result: (&Value, bool),
) -> Result<ExecutedInvariantEvidence, String> {
    let (resource_read, resource_rejected) = resource_result;
    let mut evidence = ExecutedInvariantEvidence::default();
    for predicate in InvariantPredicate::ALL {
        match predicate {
            InvariantPredicate::BidirectionalCatalogLinkage => {
                prove_catalog_to_executed_links(catalog, scenarios)?;
                prove_executed_to_catalog_links(catalog, scenarios)?;
            }
            InvariantPredicate::ClosedInlinedSchemas => {
                super::validate_discovery(tools, resources)
                    .map_err(|error| format!("closed inlined schemas: {error}"))?;
            }
            InvariantPredicate::ClosedLanguage | InvariantPredicate::RejectWrongSchema => {
                prove_static_rejection("rejections/wrong-schema.json")?;
            }
            InvariantPredicate::DeterministicCoverageReports => {
                let mut reordered = catalog.clone();
                reordered.operations.reverse();
                prove_deterministic_report(catalog, &reordered, scenarios)?;
                prove_order_independent_normalized_control_results(authority)?;
            }
            InvariantPredicate::DeterministicRuntimeDiagnostics => {
                let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
                    "tests/conformance/scenario_cases/runtime-failures/\
deterministic-diagnostics.json",
                );
                let scenario = load_scenario_file(&path).map_err(|error| error.to_string())?;
                let (first, first_root) =
                    run_failing_validated_scenario_for_test(authority, &scenario)?;
                let (second, second_root) =
                    run_failing_validated_scenario_for_test(authority, &scenario)?;
                if first_root == second_root || first != second {
                    return Err(
                        "runtime diagnostics differ across independent fixture executions"
                            .to_owned(),
                    );
                }
            }
            InvariantPredicate::ExactPublicInventory => {
                let mut failures = BTreeSet::new();
                validate_inventory(catalog, tools, resources, &mut failures);
                require_no_failures("exact public inventory", failures)?;
            }
            InvariantPredicate::FixtureConfinement => {
                prove_static_rejection("rejections/invalid-fixture-path.json")?;
            }
            InvariantPredicate::HelpDescriptorParity => {
                validate_live_help(catalog, client, tools)?;
            }
            InvariantPredicate::PreflightBeforeProcess => {
                prove_preflight_before_process("rejections/unknown-field.json")?;
            }
            InvariantPredicate::PublicAnnotationContract => {
                super::validate_discovery(tools, resources)
                    .map_err(|error| format!("exact public annotations: {error}"))?;
            }
            InvariantPredicate::PublicFormatParity => {
                validate_live_help(catalog, client, tools)?;
            }
            InvariantPredicate::ResourceDiscoveryReadRejection => {
                let mut failures = BTreeSet::new();
                validate_resource_result(catalog, resource_read, resource_rejected, &mut failures);
                require_no_failures("resource discovery/read/rejection", failures)?;
            }
            InvariantPredicate::RetainedControlResults => {
                prove_order_independent_normalized_control_results(authority)?;
            }
            InvariantPredicate::StableCatalogOrder => {
                let mut failures = BTreeSet::new();
                validate_order(catalog, &mut failures);
                require_no_failures("stable catalog order", failures)?;
            }
            InvariantPredicate::StatusIsPublic => {
                run_checked_in_scenario_by_id(authority, "minimal-status")?;
                let status = scenarios
                    .0
                    .get("minimal-status")
                    .and_then(|scenario| find_call_step(scenario, "read-status"))
                    .ok_or_else(|| "minimal-status omitted public status call".to_owned())?;
                if status.tool != "coordinator_status"
                    || !status.assertions.iter().any(|assertion| {
                        matches!(
                            assertion,
                            Assertion::PointerEquals {
                                pointer,
                                value: Some(Value::Bool(false)),
                                capture: None,
                            } if pointer == "/structuredContent/workspace/registered"
                        )
                    })
                {
                    return Err("public status omitted workspace registration state".to_owned());
                }
            }
            InvariantPredicate::TypedRunnerControls => {
                let report = run_checked_in_scenario_by_id(authority, "runner-controls")?;
                if report.executed_controls()
                    != [
                        "barrier",
                        "git_clean",
                        "git_commit",
                        "git_dirty",
                        "leader_kill",
                        "mcp_call",
                        "parallel",
                        "readback",
                        "server_restart",
                    ]
                {
                    return Err("typed runner controls did not all execute".to_owned());
                }
            }
        }
        evidence.proven.insert(predicate);
    }
    Ok(evidence)
}

fn require_no_failures(label: &str, failures: BTreeSet<String>) -> Result<(), String> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{label}: {}",
            failures.into_iter().collect::<Vec<_>>().join("; ")
        ))
    }
}

fn prove_deterministic_report(
    first: &Catalog,
    reordered: &Catalog,
    scenarios: &Scenarios,
) -> Result<(), String> {
    if reordered.operations.first().map(|row| row.id.as_str())
        == first.operations.first().map(|row| row.id.as_str())
    {
        return Err("deterministic report proof compared the same input ordering".to_owned());
    }
    if report(first, scenarios) != report(reordered, scenarios) {
        return Err(
            "deterministic coverage report did not survive reordered equivalent input".to_owned(),
        );
    }
    Ok(())
}

fn prove_order_independent_normalized_control_results(
    authority: &ValidatedDispatch,
) -> Result<(), String> {
    let declared = run_checked_in_scenario_by_id(authority, "control-results")?;
    let reversed =
        run_checked_in_scenario_reversing_parallel_for_test(authority, "control-results")?;
    if declared.fixture_root() == reversed.fixture_root() {
        return Err("equivalent-order proof reused one fixture execution".to_owned());
    }

    let validate_semantic_output =
        |label: &str, report: &super::scenario_runner::ScenarioRunReport| {
            let json = report
                .retained_readback("json-readback")
                .ok_or_else(|| "control-results omitted normalized JSON readback".to_owned())?;
            let compact = report
                .retained_readback("compact-readback")
                .ok_or_else(|| "control-results omitted normalized compact readback".to_owned())?;
            let ordered = report
                .ordered_barrier_result("status-reads")
                .ok_or_else(|| "control-results omitted ordered status barrier".to_owned())?;
            let empty = report
                .ordered_barrier_result("empty-sync")
                .ok_or_else(|| "control-results omitted typed empty barrier".to_owned())?;
            let expected_order = [json.value().clone(), compact.value().clone()];
            if ordered.values() != expected_order || !empty.values().is_empty() {
                return Err(format!(
                    "{label} completion did not retain declared normalized result ordering"
                ));
            }
            let normalized_order = ordered
                .values()
                .iter()
                .map(normalize_public_value)
                .collect::<Vec<_>>();
            if ordered.values() != normalized_order {
                return Err(format!(
                    "{label} completion retained non-normalized barrier values"
                ));
            }
            Ok(())
        };

    validate_semantic_output("declared", &declared)?;
    validate_semantic_output("reversed", &reversed)?;
    Ok(())
}

fn prove_static_rejection(relative: &str) -> Result<(), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/conformance/scenario_cases")
        .join(relative);
    match load_scenario_file(&path) {
        Ok(_) => Err(format!(
            "invalid scenario {:?} passed static preflight",
            path.display()
        )),
        Err(_) => Ok(()),
    }
}

fn prove_preflight_before_process(relative: &str) -> Result<(), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/conformance/scenario_cases")
        .join(relative);
    let metrics = super::metrics::ScenarioMetrics::new();
    let attempt = (|| -> Result<(), String> {
        let _validated = load_scenario_file(&path).map_err(|error| error.to_string())?;
        let fixture = ScenarioFixture::new("invalid-preflight-evidence", metrics.clone())?;
        let process = McpProcess::spawn(&fixture).map_err(|error| error.to_string())?;
        process.close().map_err(|error| error.to_string())?;
        let root = fixture.cleanup()?;
        if root.exists() {
            return Err("accepted preflight fixture was not cleaned".to_owned());
        }
        Ok(())
    })();
    if attempt.is_ok() {
        return Err(format!(
            "invalid scenario {:?} reached process startup",
            path.display()
        ));
    }
    let observed = metrics.snapshot();
    if observed.process_total != 0 || observed.process_live != 0 || observed.process_peak != 0 {
        return Err(format!(
            "preflight rejection started a process: total={} live={} peak={}",
            observed.process_total, observed.process_live, observed.process_peak
        ));
    }
    Ok(())
}

fn prove_catalog_to_executed_links(catalog: &Catalog, scenarios: &Scenarios) -> Result<(), String> {
    let mut failures = BTreeSet::new();
    for row in &catalog.operations {
        for reference in row
            .success_scenarios
            .iter()
            .chain(&row.rejection_scenarios)
            .chain(&row.help_scenarios)
            .chain(&row.input_schema_scenarios)
            .chain(&row.output_schema_scenarios)
            .chain(&row.annotation_scenarios)
            .chain(&row.compact_scenarios)
            .chain(&row.json_scenarios)
        {
            if scenarios
                .0
                .get(&reference.scenario_id)
                .and_then(|scenario| find_call_step(scenario, &reference.step_id))
                .is_none()
            {
                failures.insert(format!(
                    "{} points to missing executed reference {}/{}",
                    row.id, reference.scenario_id, reference.step_id
                ));
            }
        }
    }
    for row in &catalog.resources {
        for reference in row
            .discovery_scenarios
            .iter()
            .chain(&row.read_scenarios)
            .chain(&row.rejection_scenarios)
        {
            if scenarios
                .0
                .get(&reference.scenario_id)
                .and_then(|scenario| find_call_step(scenario, &reference.step_id))
                .is_none()
            {
                failures.insert(format!(
                    "{} points to missing executed reference {}/{}",
                    row.id, reference.scenario_id, reference.step_id
                ));
            }
        }
    }
    require_no_failures("catalog-to-executed linkage", failures)
}

fn prove_executed_to_catalog_links(catalog: &Catalog, scenarios: &Scenarios) -> Result<(), String> {
    let linked = catalog
        .operations
        .iter()
        .flat_map(|row| {
            row.success_scenarios
                .iter()
                .chain(&row.rejection_scenarios)
                .chain(&row.help_scenarios)
                .chain(&row.input_schema_scenarios)
                .chain(&row.output_schema_scenarios)
                .chain(&row.annotation_scenarios)
                .chain(&row.compact_scenarios)
                .chain(&row.json_scenarios)
        })
        .map(|reference| reference.scenario_id.as_str())
        .chain(
            catalog
                .resources
                .iter()
                .flat_map(|row| {
                    row.discovery_scenarios
                        .iter()
                        .chain(&row.read_scenarios)
                        .chain(&row.rejection_scenarios)
                })
                .map(|reference| reference.scenario_id.as_str()),
        )
        .collect::<BTreeSet<_>>();
    let mut failures = BTreeSet::new();
    for scenario_id in scenarios.0.keys() {
        if !linked.contains(scenario_id.as_str()) {
            failures.insert(format!(
                "executed scenario {scenario_id:?} has no catalog reference"
            ));
        }
    }
    for scenario_id in linked {
        if !scenarios.0.contains_key(scenario_id) {
            failures.insert(format!(
                "catalog-linked scenario {scenario_id:?} was not executed"
            ));
        }
    }
    require_no_failures("executed-to-catalog linkage", failures)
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

pub(super) fn run_t04_catalog_coverage(authority: &ValidatedDispatch) {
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
    let invariant_evidence = execute_invariant_evidence(
        authority,
        &catalog,
        &scenarios,
        &client,
        &tools,
        &resources,
        (&read, rejected),
    )
    .unwrap_or_else(|error| panic!("independent invariant evidence failed: {error}"));
    let observed = validate_catalog(
        &catalog,
        &scenarios,
        &invariant_evidence,
        &tools,
        &resources,
        &read,
        rejected,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(observed, report(&catalog, &scenarios));
    eprintln!("T04_CATALOG_VALIDATED {observed}");
    process.close().expect("catalog process exits");
}

pub(super) fn validate_t05_stateful_decision_catalog_impl() {
    let operations = load_catalog().expect("load public operation catalog");
    let decisions = load_stateful_decisions().expect("load stateful decision catalog");
    let report = validate_stateful_decisions(&decisions, &operations)
        .expect("every stateful decision has one linked operation-catalog row");
    eprintln!("{report}");

    let mut unclassified = decisions.clone();
    unclassified.decisions.push(StatefulDecisionRow {
        boundary: "test_only".to_owned(),
        decision: "unclassified_variant".to_owned(),
        operation_id: "unclassified".to_owned(),
    });
    let failure = validate_stateful_decisions(&unclassified, &operations)
        .expect_err("a test-only unclassified decision must fail closed");
    assert!(
        failure.contains(
            "test_only.unclassified_variant has no operation-catalog classification \"unclassified\""
        ),
        "unexpected unclassified-decision diagnostic: {failure}"
    );
}

pub(super) fn run_t05_mutation_boundary_characterization(authority: &ValidatedDispatch) {
    let catalog = load_catalog().expect("load public operation catalog");
    let decisions = load_stateful_decisions().expect("load stateful decision catalog");
    let scenarios = Scenarios::checked_in().expect("load strict scenarios");
    let scenario = scenarios
        .0
        .get("public-operation-contract")
        .expect("mutation characterization scenario");
    let characterized = validate_t05_mutation_characterization(&decisions, &catalog, scenario)
        .unwrap_or_else(|error| {
            panic!("stateful mutation characterization is incomplete:\n{error}")
        });
    let report = run_checked_in_scenario_by_id(authority, scenario.document().id())
        .expect("execute exact mutation characterization through production stdio");
    assert_eq!(report.process_live_after_cleanup(), 0);
    assert!(
        !report.fixture_root().exists(),
        "mutation characterization fixture leaked"
    );
    assert!(
        report.observed_state_effects().contains(&"unchanged"),
        "rejection state effects were not observed"
    );
    eprintln!(
        "T05_MUTATION_BOUNDARIES_CHARACTERIZED operations={} steps={}",
        characterized.operation_ids.len(),
        characterized.step_ids.len()
    );
}

#[derive(Debug)]
struct T05Characterization {
    operation_ids: BTreeSet<String>,
    step_ids: BTreeSet<String>,
}

fn validate_t05_mutation_characterization(
    decisions: &StatefulDecisionCatalog,
    catalog: &Catalog,
    scenario: &ValidatedScenario,
) -> Result<T05Characterization, String> {
    let operation_ids = decisions
        .decisions
        .iter()
        .map(|decision| decision.operation_id.clone())
        .collect::<BTreeSet<_>>();
    let mut characterized_steps = BTreeSet::new();
    let mut failures = BTreeSet::new();
    if operation_ids.is_empty() {
        failures.insert("stateful decision catalog names no public operations".to_owned());
    }
    for operation_id in &operation_ids {
        let matching_rows = catalog
            .operations
            .iter()
            .filter(|row| row.id == *operation_id)
            .collect::<Vec<_>>();
        let [row] = matching_rows.as_slice() else {
            failures.insert(format!(
                "{operation_id} must have exactly one public operation row, observed {}",
                matching_rows.len()
            ));
            continue;
        };
        let success_references = row
            .success_scenarios
            .iter()
            .filter(|reference| reference.scenario_id == scenario.document().id())
            .collect::<Vec<_>>();
        let rejection_references = row
            .rejection_scenarios
            .iter()
            .filter(|reference| reference.scenario_id == scenario.document().id())
            .collect::<Vec<_>>();
        if row.success_applicable {
            if success_references.is_empty() {
                failures.insert(format!(
                    "{operation_id} has no executed strict-scenario success characterization"
                ));
            }
        } else if !row
            .success_inapplicable_reason
            .as_deref()
            .is_some_and(|reason| !reason.is_empty())
        {
            failures.insert(format!(
                "{operation_id} has no frozen success-inapplicability reason"
            ));
        }
        if rejection_references.is_empty() {
            failures.insert(format!(
                "{operation_id} has no executed strict-scenario rejection characterization"
            ));
        }
        for (references, expected) in [
            (success_references, ExpectedResult::Success),
            (rejection_references, ExpectedResult::ToolError),
        ] {
            for reference in references {
                let step = find_call_step(scenario, &reference.step_id).ok_or_else(|| {
                    format!(
                        "{operation_id} is linked to missing characterized step {}",
                        reference.step_id
                    )
                })?;
                if step.tool != row.tool {
                    failures.insert(format!(
                        "{operation_id} tool drift at {}",
                        reference.step_id
                    ));
                }
                if step.expected != expected {
                    failures.insert(format!(
                        "{operation_id} result-class drift at {}",
                        reference.step_id
                    ));
                }
                match expected {
                    ExpectedResult::Success => validate_t05_success_step(
                        operation_id,
                        &reference.step_id,
                        &step,
                        scenario,
                        &mut failures,
                    ),
                    ExpectedResult::ToolError => {
                        validate_t05_rejection_step(
                            operation_id,
                            &reference.step_id,
                            &step,
                            &mut failures,
                        );
                    }
                    ExpectedResult::ProtocolError
                    | ExpectedResult::ProcessExit
                    | ExpectedResult::Timeout => {}
                }
                characterized_steps.insert(reference.step_id.clone());
            }
        }
    }
    for step_id in [
        "setup-return-worker",
        "setup-worker-two-complete",
        "setup-generation-complete",
        "setup-publication-complete",
    ] {
        let step = find_call_step(scenario, step_id)
            .ok_or_else(|| format!("missing submission-effect characterization {step_id}"))?;
        validate_t05_operation_result(step_id, &step, scenario, &mut failures);
    }
    if failures.is_empty() {
        Ok(T05Characterization {
            operation_ids,
            step_ids: characterized_steps,
        })
    } else {
        Err(failures.into_iter().collect::<Vec<_>>().join("\n"))
    }
}

#[derive(Debug, Clone, Copy)]
enum ExactEvidence<'a> {
    Value(&'a str),
    Bool(bool),
    Number(u64),
    Capture(&'a str),
    Null,
}

fn validate_t05_success_step(
    operation_id: &str,
    step_id: &str,
    step: &CallEvidence<'_>,
    scenario: &ValidatedScenario,
    failures: &mut BTreeSet<String>,
) {
    match operation_id {
        "admin_purge" => validate_t05_purge_result(step_id, step, failures),
        "coordinator_create" => validate_t05_create_result(step_id, step, scenario, failures),
        "coordinator_generate.apply" | "coordinator_generate.preview" => {
            validate_t05_generation_result(operation_id, step_id, step, failures);
        }
        "coordinator_next" => validate_t05_assignment_result(step_id, step, failures),
        "coordinator_verify" | "reviewer_verify" | "worker_verify" => {
            validate_t05_verification_result(operation_id, step_id, step, failures);
        }
        _ => validate_t05_operation_result(step_id, step, scenario, failures),
    }
}

fn validate_t05_rejection_step(
    operation_id: &str,
    step_id: &str,
    step: &CallEvidence<'_>,
    failures: &mut BTreeSet<String>,
) {
    let expected_code = if step_id == "authorization-denied" {
        "authorization_denied"
    } else {
        "invalid_input"
    };
    if !step.assertions.iter().any(|assertion| {
        matches!(
            assertion,
            Assertion::ToolError {
                code,
                retryable: false,
                ..
            } if code == expected_code
        )
    }) {
        failures.insert(format!(
            "{operation_id} rejection {step_id} lacks exact {expected_code}/false error proof"
        ));
    }
    let state_effect_is_exact = if matches!(operation_id, "reviewer_verify" | "worker_verify") {
        matches!(step.state_effect, StateEffect::None)
    } else {
        matches!(step.state_effect, StateEffect::Unchanged)
    };
    if !state_effect_is_exact {
        failures.insert(format!(
            "{operation_id} rejection {step_id} lacks its exact unchanged/no-effect proof"
        ));
    }
}

fn validate_t05_operation_result(
    step_id: &str,
    step: &CallEvidence<'_>,
    scenario: &ValidatedScenario,
    failures: &mut BTreeSet<String>,
) {
    let Some((path, operation, detail, context, cursor)) = t05_result_contract(step_id) else {
        failures.insert(format!("{step_id} has no semantic T05 result contract"));
        return;
    };
    let assertions = step.assertions;
    require_object_keys(
        step_id,
        assertions,
        "",
        &["content", "isError", "structuredContent"],
        failures,
    );
    require_pointer(
        step_id,
        assertions,
        "/isError",
        ExactEvidence::Bool(false),
        failures,
    );
    require_object_keys(
        step_id,
        assertions,
        "/structuredContent",
        if step_id == "success-coordinator-publish-publication-prepare-fsck" {
            &[
                "context_digest",
                "detail",
                "operation",
                "path",
                "publication_preparation",
                "workspace_cursor",
            ]
        } else {
            &[
                "context_digest",
                "detail",
                "operation",
                "path",
                "workspace_cursor",
            ]
        },
        failures,
    );
    for (pointer, expected) in [
        ("/structuredContent/path", path),
        (
            "/structuredContent/operation",
            ExactEvidence::Value(operation),
        ),
        (
            "/structuredContent/workspace_cursor",
            ExactEvidence::Number(cursor),
        ),
        ("/structuredContent/context_digest", context),
        ("/structuredContent/detail", ExactEvidence::Value(detail)),
    ] {
        require_pointer(step_id, assertions, pointer, expected, failures);
    }
    if assertions
        .iter()
        .any(|assertion| matches!(assertion, Assertion::PointerPresent { .. }))
    {
        failures.insert(format!(
            "{step_id} uses pointer presence instead of exact result evidence"
        ));
    }
    if step_id == "success-coordinator-publish-publication-prepare-fsck" {
        require_object_keys(
            step_id,
            assertions,
            "/structuredContent/publication_preparation",
            &["expected_head", "prepared_operation_digest"],
            failures,
        );
        require_pointer(
            step_id,
            assertions,
            "/structuredContent/publication_preparation/expected_head",
            ExactEvidence::Capture("generation-resulting-commit"),
            failures,
        );
        if !step.captures.iter().any(|capture| {
            capture.id() == "publication-prepared-digest"
                && capture.pointer()
                    == "/structuredContent/publication_preparation/prepared_operation_digest"
        }) {
            failures.insert(format!(
                "{step_id} does not capture its dynamic prepared-operation digest"
            ));
        }
        let attestation = find_call_step(
            scenario,
            "success-coordinator-publish-publication-attestation-fsck",
        );
        if !attestation.is_some_and(|call| {
            Value::Object(call.arguments.clone())
                .pointer("/command/prepared_operation_digest/$ref")
                .and_then(Value::as_str)
                == Some("publication-prepared-digest")
        }) {
            failures.insert(format!(
                "{step_id} dynamic prepared digest is not compared through a whole-value reference"
            ));
        }
    } else if !assertions.iter().any(|assertion| {
        matches!(
            assertion,
            Assertion::PointerAbsent { pointer }
                if pointer == "/structuredContent/publication_preparation"
        )
    }) {
        failures.insert(format!(
            "{step_id} does not prove publication_preparation is absent"
        ));
    }

    let StateEffect::Readback {
        tool,
        arguments,
        assertions: state_assertions,
    } = step.state_effect
    else {
        failures.insert(format!("{step_id} lacks an asserted public readback"));
        return;
    };
    let expected_tool = if step_id.starts_with("success-coordinator-edit-document-")
        || step_id == "success-coordinator-publish-document-revision"
    {
        "document_read"
    } else {
        "coordinator_status"
    };
    if tool != expected_tool
        || arguments.get("path").and_then(Value::as_str) != Some("P01")
        || arguments.get("format").and_then(Value::as_str) != Some("json")
        || arguments.len() != 2
    {
        failures.insert(format!(
            "{step_id} readback scope is not exact {expected_tool}(P01,json)"
        ));
    }
    if !state_assertions
        .iter()
        .any(|assertion| matches!(assertion, Assertion::CursorDelta { delta: 0 }))
    {
        failures.insert(format!(
            "{step_id} readback lacks exact unchanged allocation-cursor proof"
        ));
    }
    validate_t05_state_predicates(step_id, state_assertions, failures);
}

fn validate_t05_create_result(
    step_id: &str,
    step: &CallEvidence<'_>,
    scenario: &ValidatedScenario,
    failures: &mut BTreeSet<String>,
) {
    require_t05_success_envelope(
        step_id,
        step,
        &[
            "actor_workspace",
            "kind",
            "path",
            "target_workspace",
            "workspace_cursor",
        ],
        failures,
    );
    for (pointer, expected) in [
        ("/structuredContent/kind", ExactEvidence::Value("project")),
        ("/structuredContent/path", ExactEvidence::Value("P01")),
        (
            "/structuredContent/workspace_cursor",
            ExactEvidence::Number(1),
        ),
    ] {
        require_pointer(step_id, step.assertions, pointer, expected, failures);
    }
    if !step
        .assertions
        .iter()
        .any(|assertion| matches!(assertion, Assertion::CursorDelta { delta: 1 }))
        || !matches!(step.state_effect, StateEffect::CursorDelta { delta: 1 })
    {
        failures.insert(format!(
            "{step_id} lacks exact result and independently read public cursor delta 1"
        ));
    }
    for (capture_id, pointer) in [
        (
            "create-actor-workspace",
            "/structuredContent/actor_workspace",
        ),
        (
            "create-target-workspace",
            "/structuredContent/target_workspace",
        ),
    ] {
        if !step
            .captures
            .iter()
            .any(|capture| capture.id() == capture_id && capture.pointer() == pointer)
        {
            failures.insert(format!(
                "{step_id} does not retain exact workspace provenance {capture_id}"
            ));
        }
    }
    let Some(readback) = find_call_step(scenario, "success-coordinator-create-readback") else {
        failures.insert(format!(
            "{step_id} lacks independent public creation-state readback"
        ));
        return;
    };
    if readback.tool != "coordinator_status"
        || readback.expected != ExpectedResult::Success
        || readback.arguments.get("format").and_then(Value::as_str) != Some("json")
        || readback.arguments.len() != 1
        || !matches!(readback.state_effect, StateEffect::None)
    {
        failures.insert(format!(
            "{step_id} creation-state readback does not use exact unscoped public status"
        ));
    }
    for (pointer, expected) in [
        (
            "/structuredContent/workspace/registered",
            ExactEvidence::Bool(true),
        ),
        (
            "/structuredContent/workspace/cursor",
            ExactEvidence::Number(1),
        ),
        (
            "/structuredContent/workspace/workspace_key",
            ExactEvidence::Capture("create-actor-workspace"),
        ),
    ] {
        require_pointer(
            "success-coordinator-create-readback",
            readback.assertions,
            pointer,
            expected,
            failures,
        );
    }
    if !has_array_members(
        readback.assertions,
        "/structuredContent/workspace/project_paths",
        &[Value::String("P01".to_owned())],
    ) {
        failures.insert(format!(
            "{step_id} creation-state readback lacks exact project set"
        ));
    }
    if !readback.assertions.iter().any(|assertion| {
        matches!(
            assertion,
            Assertion::CapturedEqual { left, right }
                if left == "create-actor-workspace" && right == "create-target-workspace"
        )
    }) {
        failures.insert(format!(
            "{step_id} lacks exact same-workspace actor/target proof"
        ));
    }
}

fn validate_t05_assignment_result(
    step_id: &str,
    step: &CallEvidence<'_>,
    failures: &mut BTreeSet<String>,
) {
    require_t05_success_envelope(
        step_id,
        step,
        &[
            "action",
            "check_policy_blob",
            "check_policy_digest",
            "context_digest",
            "generation",
            "path",
            "planning_snapshot_digest",
            "repository",
            "role",
            "stage",
            "state",
        ],
        failures,
    );
    require_object_keys(
        step_id,
        step.assertions,
        "/structuredContent/repository",
        &[
            "authorized_write_paths",
            "base_commit",
            "base_tree",
            "branch",
            "repository_root",
            "status_digest",
            "worktree_root",
        ],
        failures,
    );
    for (pointer, expected) in [
        ("/structuredContent/path", ExactEvidence::Value("P01")),
        ("/structuredContent/generation", ExactEvidence::Number(1)),
        (
            "/structuredContent/role",
            ExactEvidence::Value("coordinator"),
        ),
        ("/structuredContent/action", ExactEvidence::Value("author")),
        (
            "/structuredContent/stage",
            ExactEvidence::Value("authored_planning"),
        ),
        (
            "/structuredContent/state",
            ExactEvidence::Value("checked_out"),
        ),
    ] {
        require_pointer(step_id, step.assertions, pointer, expected, failures);
    }
    require_t05_status_readback(
        step_id,
        step,
        Some("P01"),
        &[
            (
                "/structuredContent/scope/actions/0/path",
                ExactEvidence::Value("P01"),
            ),
            (
                "/structuredContent/scope/actions/0/generation",
                ExactEvidence::Number(1),
            ),
            (
                "/structuredContent/scope/actions/0/role",
                ExactEvidence::Value("coordinator"),
            ),
            (
                "/structuredContent/scope/actions/0/action",
                ExactEvidence::Value("author"),
            ),
            (
                "/structuredContent/scope/actions/0/stage",
                ExactEvidence::Value("authored_planning"),
            ),
            (
                "/structuredContent/scope/actions/0/state",
                ExactEvidence::Value("checked_out"),
            ),
        ],
        true,
        failures,
    );
}

fn validate_t05_verification_result(
    operation_id: &str,
    step_id: &str,
    step: &CallEvidence<'_>,
    failures: &mut BTreeSet<String>,
) {
    require_t05_success_envelope(
        step_id,
        step,
        &[
            "bundle_digest",
            "context_digest",
            "generation",
            "path",
            "policy_blob",
            "policy_digest",
            "repository_basis",
            "required_check_count",
            "required_gate",
            "results",
            "role",
            "selected_passed",
            "stage",
            "workspace_id",
        ],
        failures,
    );
    require_object_keys(
        step_id,
        step.assertions,
        "/structuredContent/repository_basis",
        &[
            "authorized_write_paths",
            "base_commit",
            "base_tree",
            "branch",
            "repository_root",
            "status_digest",
            "worktree_root",
        ],
        failures,
    );
    let (path, generation, context, role, stage) = match operation_id {
        "coordinator_verify" => (
            "author-path",
            "author-generation",
            "author-context",
            "coordinator",
            "authored_planning",
        ),
        "reviewer_verify" => (
            "planning-review-path",
            "planning-review-generation",
            "planning-review-context",
            "reviewer",
            "planning_review",
        ),
        "worker_verify" => (
            "worker-path",
            "worker-generation",
            "worker-context",
            "worker",
            "implementation",
        ),
        _ => unreachable!("closed verification operation set"),
    };
    let (selected_passed, required_check_count, required_gate) = if operation_id == "worker_verify"
    {
        (true, 1, "passed")
    } else {
        (false, 0, "not_applicable")
    };
    for (pointer, expected) in [
        ("/structuredContent/path", ExactEvidence::Capture(path)),
        (
            "/structuredContent/generation",
            ExactEvidence::Capture(generation),
        ),
        (
            "/structuredContent/context_digest",
            ExactEvidence::Capture(context),
        ),
        ("/structuredContent/role", ExactEvidence::Value(role)),
        ("/structuredContent/stage", ExactEvidence::Value(stage)),
        (
            "/structuredContent/selected_passed",
            ExactEvidence::Bool(selected_passed),
        ),
        (
            "/structuredContent/required_check_count",
            ExactEvidence::Number(required_check_count),
        ),
        (
            "/structuredContent/required_gate",
            ExactEvidence::Value(required_gate),
        ),
    ] {
        require_pointer(step_id, step.assertions, pointer, expected, failures);
    }
    if operation_id == "worker_verify" {
        validate_t05_worker_check_result(step_id, step.assertions, failures);
    } else if !has_array_members(step.assertions, "/structuredContent/results", &[]) {
        failures.insert(format!("{step_id} lacks exact empty check-result set"));
    }
    if operation_id == "coordinator_verify" {
        require_t05_status_readback(
            step_id,
            step,
            Some("P01"),
            &[(
                "/structuredContent/scope/actions/0/persisted_gate",
                ExactEvidence::Null,
            )],
            true,
            failures,
        );
    } else if !matches!(step.state_effect, StateEffect::None) {
        failures.insert(format!(
            "{step_id} observational verification must declare exact no-state/no-cursor effect"
        ));
    }
}

fn validate_t05_worker_check_result(
    step_id: &str,
    assertions: &[Assertion],
    failures: &mut BTreeSet<String>,
) {
    if !assertions.iter().any(|assertion| {
        matches!(
            assertion,
            Assertion::ArrayLength { pointer, length: 1 }
                if pointer == "/structuredContent/results"
        )
    }) {
        failures.insert(format!("{step_id} lacks exact one-result check set"));
    }
    require_object_keys(
        step_id,
        assertions,
        "/structuredContent/results/0",
        &[
            "class",
            "command",
            "disposition",
            "exit_code",
            "id",
            "output_truncated",
            "stderr",
            "stderr_digest",
            "stdout",
            "stdout_digest",
            "timed_out",
        ],
        failures,
    );
    require_object_keys(
        step_id,
        assertions,
        "/structuredContent/results/0/command",
        &[
            "accepted_blob_id",
            "arguments",
            "executable",
            "provider",
            "working_directory",
        ],
        failures,
    );
    for (pointer, expected) in [
        (
            "/structuredContent/results/0/id",
            ExactEvidence::Value("git-connectivity"),
        ),
        (
            "/structuredContent/results/0/disposition",
            ExactEvidence::Value("required"),
        ),
        (
            "/structuredContent/results/0/class",
            ExactEvidence::Value("passed"),
        ),
        (
            "/structuredContent/results/0/exit_code",
            ExactEvidence::Number(0),
        ),
        (
            "/structuredContent/results/0/timed_out",
            ExactEvidence::Bool(false),
        ),
        (
            "/structuredContent/results/0/output_truncated",
            ExactEvidence::Bool(false),
        ),
        (
            "/structuredContent/results/0/stdout",
            ExactEvidence::Value(""),
        ),
        (
            "/structuredContent/results/0/stderr",
            ExactEvidence::Value(""),
        ),
        (
            "/structuredContent/results/0/stdout_digest",
            ExactEvidence::Value(
                "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
        ),
        (
            "/structuredContent/results/0/stderr_digest",
            ExactEvidence::Value(
                "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
        ),
        (
            "/structuredContent/results/0/command/provider",
            ExactEvidence::Value("git_integrity"),
        ),
        (
            "/structuredContent/results/0/command/executable",
            ExactEvidence::Value("git"),
        ),
        (
            "/structuredContent/results/0/command/accepted_blob_id",
            ExactEvidence::Null,
        ),
    ] {
        require_pointer(step_id, assertions, pointer, expected, failures);
    }
    if !has_array_members(
        assertions,
        "/structuredContent/results/0/command/arguments",
        &[
            Value::String("fsck".to_owned()),
            Value::String("--no-dangling".to_owned()),
        ],
    ) {
        failures.insert(format!("{step_id} lacks exact Git check arguments"));
    }
}

fn validate_t05_generation_result(
    operation_id: &str,
    step_id: &str,
    step: &CallEvidence<'_>,
    failures: &mut BTreeSet<String>,
) {
    require_t05_success_envelope(
        step_id,
        step,
        &[
            "candidate_digest",
            "changed_paths",
            "clean",
            "mode",
            "path",
            "resulting_commit",
            "snapshot_digest",
        ],
        failures,
    );
    let changed_paths = [
        "plans/P01-catalog-evidence-project/P01-catalog-evidence-project-directive.md",
        "plans/P01-catalog-evidence-project/cycles/P01-I01-S01-C01-catalog-cycle.md",
        "plans/P01-catalog-evidence-project/initiatives/P01-I01-catalog-initiative.md",
        "plans/P01-catalog-evidence-project/manifest.json",
        "plans/P01-catalog-evidence-project/sequences/P01-I01-S01-catalog-sequence.md",
        "plans/P01-catalog-evidence-project/tasks/P01-I01-S01-C01-T01-catalog-task-one.md",
        "plans/P01-catalog-evidence-project/tasks/P01-I01-S01-C01-T02-catalog-task-two.md",
    ]
    .map(Value::from);
    let mode = if operation_id == "coordinator_generate.preview" {
        "preview"
    } else {
        "apply"
    };
    for (pointer, expected) in [
        ("/structuredContent/path", ExactEvidence::Value("P01")),
        ("/structuredContent/mode", ExactEvidence::Value(mode)),
        ("/structuredContent/clean", ExactEvidence::Bool(false)),
    ] {
        require_pointer(step_id, step.assertions, pointer, expected, failures);
    }
    if !has_array_members(
        step.assertions,
        "/structuredContent/changed_paths",
        &changed_paths,
    ) {
        failures.insert(format!("{step_id} lacks exact generated changed-path set"));
    }
    if operation_id == "coordinator_generate.preview" {
        require_pointer(
            step_id,
            step.assertions,
            "/structuredContent/resulting_commit",
            ExactEvidence::Null,
            failures,
        );
        require_t05_status_readback(
            step_id,
            step,
            Some("P01"),
            &[(
                "/structuredContent/scope/generated_operation",
                ExactEvidence::Null,
            )],
            true,
            failures,
        );
    } else {
        require_pointer(
            step_id,
            step.assertions,
            "/structuredContent/snapshot_digest",
            ExactEvidence::Capture("generation-snapshot-digest"),
            failures,
        );
        require_pointer(
            step_id,
            step.assertions,
            "/structuredContent/candidate_digest",
            ExactEvidence::Capture("generation-candidate-digest"),
            failures,
        );
        if !step.captures.iter().any(|capture| {
            capture.id() == "generation-resulting-commit"
                && capture.pointer() == "/structuredContent/resulting_commit"
        }) {
            failures.insert(format!(
                "{step_id} does not retain the exact resulting commit for public readback"
            ));
        }
        require_t05_status_readback(
            step_id,
            step,
            Some("P01"),
            &[
                (
                    "/structuredContent/scope/generated_operation/kind",
                    ExactEvidence::Value("generated_plans"),
                ),
                (
                    "/structuredContent/scope/generated_operation/state",
                    ExactEvidence::Value("recorded"),
                ),
                (
                    "/structuredContent/scope/generated_operation/recovery",
                    ExactEvidence::Value("complete"),
                ),
            ],
            true,
            failures,
        );
    }
}

fn validate_t05_purge_result(
    step_id: &str,
    step: &CallEvidence<'_>,
    failures: &mut BTreeSet<String>,
) {
    require_t05_success_envelope(
        step_id,
        step,
        &[
            "confirmation",
            "cursor",
            "incarnation",
            "project_paths",
            "purged",
            "workspace",
        ],
        failures,
    );
    for (pointer, expected) in [
        (
            "/structuredContent/workspace",
            ExactEvidence::Capture("purge-workspace"),
        ),
        (
            "/structuredContent/incarnation",
            ExactEvidence::Capture("purge-incarnation"),
        ),
        ("/structuredContent/cursor", ExactEvidence::Number(6)),
        (
            "/structuredContent/confirmation",
            ExactEvidence::Capture("purge-confirmation"),
        ),
        ("/structuredContent/purged", ExactEvidence::Bool(true)),
    ] {
        require_pointer(step_id, step.assertions, pointer, expected, failures);
    }
    if !has_array_members(
        step.assertions,
        "/structuredContent/project_paths",
        &[Value::String("P01".to_owned())],
    ) {
        failures.insert(format!("{step_id} lacks exact purged project-path set"));
    }
    require_t05_status_readback(
        step_id,
        step,
        None,
        &[
            (
                "/structuredContent/workspace/registered",
                ExactEvidence::Bool(false),
            ),
            ("/structuredContent/workspace/cursor", ExactEvidence::Null),
            ("/structuredContent/scope", ExactEvidence::Null),
        ],
        false,
        failures,
    );
    let StateEffect::Readback {
        assertions: state_assertions,
        ..
    } = step.state_effect
    else {
        return;
    };
    if !has_array_members(
        state_assertions,
        "/structuredContent/workspace/project_paths",
        &[],
    ) {
        failures.insert(format!(
            "{step_id} lacks exact empty post-purge project-path readback"
        ));
    }
}

fn require_t05_success_envelope(
    step_id: &str,
    step: &CallEvidence<'_>,
    structured_keys: &[&str],
    failures: &mut BTreeSet<String>,
) {
    require_object_keys(
        step_id,
        step.assertions,
        "",
        &["content", "isError", "structuredContent"],
        failures,
    );
    require_pointer(
        step_id,
        step.assertions,
        "/isError",
        ExactEvidence::Bool(false),
        failures,
    );
    require_object_keys(
        step_id,
        step.assertions,
        "/structuredContent",
        structured_keys,
        failures,
    );
    if step
        .assertions
        .iter()
        .any(|assertion| matches!(assertion, Assertion::PointerPresent { .. }))
    {
        failures.insert(format!(
            "{step_id} uses pointer presence instead of exact result evidence"
        ));
    }
}

fn require_t05_status_readback(
    step_id: &str,
    step: &CallEvidence<'_>,
    path: Option<&str>,
    predicates: &[(&str, ExactEvidence<'_>)],
    cursor_unchanged: bool,
    failures: &mut BTreeSet<String>,
) {
    let StateEffect::Readback {
        tool,
        arguments,
        assertions,
    } = step.state_effect
    else {
        failures.insert(format!(
            "{step_id} lacks an independently executed public status readback"
        ));
        return;
    };
    let exact_arguments = tool == "coordinator_status"
        && arguments.get("format").and_then(Value::as_str) == Some("json")
        && match path {
            Some(path) => {
                arguments.get("path").and_then(Value::as_str) == Some(path) && arguments.len() == 2
            }
            None => !arguments.contains_key("path") && arguments.len() == 1,
        };
    if !exact_arguments {
        failures.insert(format!(
            "{step_id} public status readback scope is not exact"
        ));
    }
    if cursor_unchanged
        && !assertions
            .iter()
            .any(|assertion| matches!(assertion, Assertion::CursorDelta { delta: 0 }))
    {
        failures.insert(format!(
            "{step_id} readback lacks exact unchanged allocation-cursor proof"
        ));
    }
    for (pointer, expected) in predicates {
        require_pointer(step_id, assertions, pointer, *expected, failures);
    }
}

fn t05_result_contract(
    step_id: &str,
) -> Option<(
    ExactEvidence<'static>,
    &'static str,
    &'static str,
    ExactEvidence<'static>,
    u64,
)> {
    let contract = match step_id {
        "success-coordinator-start" => (
            ExactEvidence::Value("P01"),
            "coordinator_start",
            "accepted",
            ExactEvidence::Null,
            1,
        ),
        "success-coordinator-edit-document-insert"
        | "success-coordinator-edit-document-replace"
        | "success-coordinator-edit-document-move"
        | "success-coordinator-edit-document-archive"
        | "success-coordinator-edit-document-restore" => (
            ExactEvidence::Value("P01"),
            "coordinator_edit",
            "typed edit applied",
            ExactEvidence::Null,
            6,
        ),
        "success-coordinator-edit-dependency-add"
        | "success-coordinator-edit-dependency-remove" => (
            ExactEvidence::Value("P01/I01/S01/C01/T02"),
            "coordinator_edit",
            "typed edit applied",
            ExactEvidence::Null,
            6,
        ),
        "success-coordinator-publish-document-revision" => (
            ExactEvidence::Value("P01"),
            "document_revision",
            "accepted",
            ExactEvidence::Null,
            6,
        ),
        "success-coordinator-publish-planning-snapshot" => (
            ExactEvidence::Value("P01"),
            "planning_snapshot",
            "accepted",
            ExactEvidence::Null,
            6,
        ),
        "success-coordinator-submit-completed" => (
            ExactEvidence::Capture("author-path"),
            "coordinator_submit",
            "Completed",
            ExactEvidence::Capture("author-context"),
            6,
        ),
        "success-coordinator-submit-accepted" => (
            ExactEvidence::Capture("author-path"),
            "coordinator_submit",
            "Accepted",
            ExactEvidence::Capture("author-context"),
            6,
        ),
        "success-coordinator-submit-blocked" => (
            ExactEvidence::Capture("planning-review-path"),
            "coordinator_submit",
            "Blocked",
            ExactEvidence::Capture("planning-review-context"),
            6,
        ),
        "success-admin-correct-return-assignment" => (
            ExactEvidence::Capture("planning-review-path"),
            "coordinator_submit",
            "return blocked review",
            ExactEvidence::Capture("planning-review-context"),
            6,
        ),
        "success-admin-correct-release-reservation" => (
            ExactEvidence::Capture("planning-review-two-path"),
            "coordinator_submit",
            "release review reservation",
            ExactEvidence::Capture("planning-review-two-context"),
            6,
        ),
        "success-coordinator-submit-returned" => (
            ExactEvidence::Capture("task-review-one-path"),
            "coordinator_submit",
            "Returned",
            ExactEvidence::Capture("task-review-one-context"),
            6,
        ),
        "success-coordinator-publish-publication-prepare-fsck" => (
            ExactEvidence::Value("P01"),
            "publication_prepare",
            "publication operation prepared",
            ExactEvidence::Capture("publication-context"),
            6,
        ),
        "success-coordinator-publish-publication-attestation-fsck" => (
            ExactEvidence::Value("P01"),
            "authorized_publication",
            "publication recorded",
            ExactEvidence::Capture("publication-context"),
            6,
        ),
        "success-admin-correct-reopen-accepted" => (
            ExactEvidence::Capture("task-review-two-path"),
            "accepted_work_reopened",
            "accepted",
            ExactEvidence::Null,
            6,
        ),
        "setup-return-worker" => (
            ExactEvidence::Capture("worker-path"),
            "coordinator_submit",
            "Returned",
            ExactEvidence::Capture("worker-context"),
            6,
        ),
        "setup-worker-two-complete" => (
            ExactEvidence::Capture("worker-two-path"),
            "coordinator_submit",
            "Completed",
            ExactEvidence::Capture("worker-two-context"),
            6,
        ),
        "setup-generation-complete" => (
            ExactEvidence::Capture("generation-path"),
            "coordinator_submit",
            "Completed",
            ExactEvidence::Capture("generation-context"),
            6,
        ),
        "setup-publication-complete" => (
            ExactEvidence::Capture("publication-path"),
            "coordinator_submit",
            "Completed",
            ExactEvidence::Capture("publication-context"),
            6,
        ),
        _ => return None,
    };
    Some(contract)
}

fn validate_t05_state_predicates(
    step_id: &str,
    assertions: &[Assertion],
    failures: &mut BTreeSet<String>,
) {
    let (pointer, expected) = match step_id {
        "success-coordinator-start" => (
            "/structuredContent/scope/actions/0/state",
            ExactEvidence::Value("pending"),
        ),
        "success-coordinator-edit-document-insert" => {
            ("/structuredContent/generation", ExactEvidence::Number(1))
        }
        "success-coordinator-edit-document-replace" => {
            ("/structuredContent/generation", ExactEvidence::Number(2))
        }
        "success-coordinator-edit-document-move" => {
            ("/structuredContent/generation", ExactEvidence::Number(3))
        }
        "success-coordinator-edit-document-archive" => (
            "/structuredContent/sections/0/archived",
            ExactEvidence::Bool(true),
        ),
        "success-coordinator-edit-document-restore"
        | "success-coordinator-publish-document-revision" => {
            ("/structuredContent/generation", ExactEvidence::Number(5))
        }
        "success-coordinator-publish-planning-snapshot" => (
            "/structuredContent/scope/planning/interrupted_stage",
            ExactEvidence::Value("authored_planning"),
        ),
        "success-coordinator-submit-completed" => (
            "/structuredContent/scope/actions/0/state",
            ExactEvidence::Value("completed"),
        ),
        "success-coordinator-submit-accepted" => (
            "/structuredContent/scope/actions/1/stage",
            ExactEvidence::Value("planning_review"),
        ),
        "success-coordinator-submit-blocked" => (
            "/structuredContent/scope/actions/1/state",
            ExactEvidence::Value("blocked"),
        ),
        "success-admin-correct-return-assignment" => (
            "/structuredContent/scope/actions/1/state",
            ExactEvidence::Value("pending"),
        ),
        "success-admin-correct-release-reservation" => (
            "/structuredContent/scope/actions/1/state",
            ExactEvidence::Value("returned"),
        ),
        "success-coordinator-edit-dependency-add" => {
            if !has_array_members(
                assertions,
                "/structuredContent/scope/actions/4/dependencies",
                &[Value::String("P01/I01/S01/C01/T01".to_owned())],
            ) {
                failures.insert(format!("{step_id} lacks exact added-dependency state"));
            }
            return;
        }
        "success-coordinator-edit-dependency-remove" => {
            if !has_array_members(
                assertions,
                "/structuredContent/scope/actions/4/dependencies",
                &[],
            ) {
                failures.insert(format!("{step_id} lacks exact removed-dependency state"));
            }
            return;
        }
        "success-coordinator-submit-returned" => (
            "/structuredContent/scope/actions/3/state",
            ExactEvidence::Value("returned"),
        ),
        "success-coordinator-publish-publication-prepare-fsck" => (
            "/structuredContent/scope/publication/state",
            ExactEvidence::Value("prepared"),
        ),
        "success-coordinator-publish-publication-attestation-fsck"
        | "setup-publication-complete" => (
            "/structuredContent/scope/publication/attestation_state",
            ExactEvidence::Value("consumed"),
        ),
        "success-admin-correct-reopen-accepted" => (
            "/structuredContent/scope/actions/4/state",
            ExactEvidence::Value("pending"),
        ),
        "setup-return-worker" => (
            "/structuredContent/scope/actions/3/state",
            ExactEvidence::Value("returned"),
        ),
        "setup-worker-two-complete" => {
            if !assertions.iter().any(|assertion| {
                matches!(
                    assertion,
                    Assertion::GitSpan { commits }
                        if commits == &["worker-two-commit".to_owned()]
                )
            }) {
                failures.insert(format!("{step_id} lacks exact worker Git completion state"));
            }
            return;
        }
        "setup-generation-complete" => (
            "/structuredContent/scope/generated_operation/resulting_commit",
            ExactEvidence::Capture("generation-resulting-commit"),
        ),
        _ => {
            failures.insert(format!("{step_id} has no semantic T05 state contract"));
            return;
        }
    };
    require_pointer(step_id, assertions, pointer, expected, failures);
}

fn require_pointer(
    step_id: &str,
    assertions: &[Assertion],
    pointer: &str,
    expected: ExactEvidence<'_>,
    failures: &mut BTreeSet<String>,
) {
    if !has_pointer(assertions, pointer, expected) {
        failures.insert(format!(
            "{step_id} lacks exact predicate {pointer}={expected:?}"
        ));
    }
}

fn has_pointer(assertions: &[Assertion], pointer: &str, expected: ExactEvidence<'_>) -> bool {
    assertions
        .iter()
        .any(|assertion| match (assertion, expected) {
            (
                Assertion::PointerEquals {
                    pointer: observed,
                    value: Some(Value::String(value)),
                    capture: None,
                },
                ExactEvidence::Value(expected),
            ) => observed == pointer && value == expected,
            (
                Assertion::PointerEquals {
                    pointer: observed,
                    value: Some(Value::Bool(value)),
                    capture: None,
                },
                ExactEvidence::Bool(expected),
            ) => observed == pointer && *value == expected,
            (
                Assertion::PointerEquals {
                    pointer: observed,
                    value: Some(Value::Number(value)),
                    capture: None,
                },
                ExactEvidence::Number(expected),
            ) => observed == pointer && value.as_u64() == Some(expected),
            (
                Assertion::PointerEquals {
                    pointer: observed,
                    value: None,
                    capture: Some(capture),
                },
                ExactEvidence::Capture(expected),
            ) => observed == pointer && capture == expected,
            (Assertion::PointerNull { pointer: observed }, ExactEvidence::Null) => {
                observed == pointer
            }
            _ => false,
        })
}

fn require_object_keys(
    step_id: &str,
    assertions: &[Assertion],
    pointer: &str,
    expected: &[&str],
    failures: &mut BTreeSet<String>,
) {
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if !assertions.iter().any(|assertion| {
        matches!(
            assertion,
            Assertion::ObjectKeys {
                pointer: observed,
                keys,
            } if observed == pointer
                && keys.iter().map(String::as_str).collect::<BTreeSet<_>>() == expected
        )
    }) {
        failures.insert(format!(
            "{step_id} lacks exact object-key predicate at {pointer}"
        ));
    }
}

fn has_array_members(assertions: &[Assertion], pointer: &str, expected: &[Value]) -> bool {
    assertions.iter().any(|assertion| {
        matches!(
            assertion,
            Assertion::ArrayMembers {
                pointer: observed,
                members,
            } if observed == pointer && members == expected
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed_public_operation_scenario(document: &Value) -> ValidatedScenario {
        parse_scenario_bytes(
            Path::new("tests/conformance/scenario_cases/schema-v1/t05-corruption.json"),
            &serde_json::to_vec(document).expect("serialize corrupted scenario"),
        )
        .expect("corrupted scenario remains valid schema-v1 input")
    }

    fn public_operation_document() -> Value {
        serde_json::from_str(include_str!(
            "scenario_cases/schema-v1/public-operation-contract.json"
        ))
        .expect("public-operation-contract JSON")
    }

    fn step_mut<'a>(document: &'a mut Value, id: &str) -> &'a mut Value {
        document["steps"]
            .as_array_mut()
            .expect("scenario steps")
            .iter_mut()
            .find(|step| step["id"] == id)
            .unwrap_or_else(|| panic!("missing scenario step {id}"))
    }

    fn validate_characterization(
        catalog: &Catalog,
        scenario: &ValidatedScenario,
    ) -> Result<T05Characterization, String> {
        let decisions = load_stateful_decisions().expect("stateful decisions");
        validate_t05_mutation_characterization(&decisions, catalog, scenario)
    }

    #[test]
    fn p04_c02_t05_stateful_operation_removed_from_public_catalog_fails_characterization() {
        let decisions = load_stateful_decisions().expect("stateful decisions");
        assert!(
            decisions
                .decisions
                .iter()
                .any(|decision| decision.operation_id == "admin_purge"),
            "corruption probe must target an independently cataloged stateful operation"
        );
        let mut catalog = load_catalog().expect("catalog");
        catalog
            .operations
            .retain(|operation| operation.id != "admin_purge");
        let scenario = parsed_public_operation_scenario(&public_operation_document());
        let error = validate_t05_mutation_characterization(&decisions, &catalog, &scenario)
            .expect_err("omitting a decision-catalog operation row was admitted");
        assert!(error.contains("admin_purge"), "{error}");
    }

    #[test]
    fn p04_c02_t05_stateful_operation_removed_from_scenario_fails_characterization() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        document["steps"]
            .as_array_mut()
            .expect("scenario steps")
            .retain(|step| step["id"] != "success-admin-purge");
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("omitting a decision-catalog operation execution was admitted");
        assert!(error.contains("admin_purge"), "{error}");
    }

    #[test]
    fn p04_c02_t05_formerly_omitted_generate_result_weakening_fails_characterization() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        let assertion =
            step_mut(&mut document, "success-coordinator-generate-preview")["assertions"]
                .as_array_mut()
                .expect("generate-preview assertions")
                .iter_mut()
                .find(|assertion| assertion["pointer"] == "/structuredContent/mode")
                .expect("exact generation mode assertion");
        assertion["value"] = json!("apply");
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("weakened formerly omitted generation result was admitted");
        assert!(error.contains("/structuredContent/mode"), "{error}");
    }

    #[test]
    fn p04_c02_t05_formerly_omitted_purge_readback_corruption_fails_characterization() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        let assertion =
            step_mut(&mut document, "success-admin-purge")["state_effect"]["assertions"]
                .as_array_mut()
                .expect("purge state assertions")
                .iter_mut()
                .find(|assertion| assertion["pointer"] == "/structuredContent/workspace/registered")
                .expect("exact post-purge registration assertion");
        assertion["value"] = json!(true);
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("corrupt formerly omitted purge state readback was admitted");
        assert!(
            error.contains("/structuredContent/workspace/registered"),
            "{error}"
        );
    }

    #[test]
    fn p04_c02_t05_corrupt_success_detail_is_rejected_by_semantic_oracle() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        step_mut(&mut document, "success-coordinator-edit-document-insert")["assertions"] = json!([{
            "kind":"pointer_equals",
            "pointer":"/structuredContent/detail",
            "value":"wrong detail"
        }]);
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("corrupt exact result detail was admitted");
        assert!(error.contains("detail"), "{error}");
    }

    #[test]
    fn p04_c02_t05_corrupt_readback_scope_is_rejected_by_semantic_oracle() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        step_mut(&mut document, "success-coordinator-submit-blocked")["state_effect"]["arguments"]
            ["path"] = json!("P01/I01");
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("readback without exact expected lifecycle state was admitted");
        assert!(error.contains("readback"), "{error}");
    }

    #[test]
    fn p04_c02_t05_pointer_presence_cannot_substitute_for_exact_success_result() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        step_mut(&mut document, "success-coordinator-edit-document-insert")["assertions"] = json!([{
            "kind":"pointer_present",
            "pointer":"/structuredContent"
        }]);
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("pointer-presence proxy was admitted as exact result evidence");
        assert!(error.contains("pointer presence"), "{error}");
    }

    #[test]
    fn p04_c02_t05_corrupt_lifecycle_state_value_is_rejected_by_semantic_oracle() {
        let catalog = load_catalog().expect("catalog");
        let mut document = public_operation_document();
        let step = step_mut(&mut document, "success-coordinator-submit-blocked");
        let assertion = step["state_effect"]["assertions"]
            .as_array_mut()
            .expect("state readback assertions")
            .iter_mut()
            .find(|assertion| assertion["pointer"] == "/structuredContent/scope/actions/1/state")
            .expect("blocked-state predicate");
        assertion["value"] = json!("accepted");
        let scenario = parsed_public_operation_scenario(&document);
        let error = validate_characterization(&catalog, &scenario)
            .expect_err("corrupt lifecycle state predicate was admitted");
        assert!(
            error.contains("/structuredContent/scope/actions/1/state"),
            "{error}"
        );
    }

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
            "operations=41 tools=23 resources=1 scenarios=7"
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
    fn p04_c02_t04_deterministic_report_rejects_self_comparison() {
        let catalog = load_catalog().expect("catalog");
        let scenarios = Scenarios::checked_in().expect("scenarios");
        let error = prove_deterministic_report(&catalog, &catalog, &scenarios)
            .expect_err("self-comparison was accepted as deterministic evidence");
        assert!(error.contains("same input ordering"), "{error}");
    }

    #[test]
    fn p04_c02_t04_bidirectional_linkage_proves_each_direction_independently() {
        let scenarios = Scenarios::checked_in().expect("scenarios");
        let mut dangling = load_catalog().expect("catalog");
        dangling.operations[0].success_scenarios[0].step_id = "missing-step".to_owned();
        let catalog_to_executed = prove_catalog_to_executed_links(&dangling, &scenarios)
            .expect_err("dangling catalog pointer passed");
        assert!(
            catalog_to_executed.contains("catalog-to-executed"),
            "{catalog_to_executed}"
        );

        let mut unlinked = load_catalog().expect("catalog");
        for row in &mut unlinked.operations {
            for references in [
                &mut row.success_scenarios,
                &mut row.rejection_scenarios,
                &mut row.help_scenarios,
                &mut row.input_schema_scenarios,
                &mut row.output_schema_scenarios,
                &mut row.annotation_scenarios,
                &mut row.compact_scenarios,
                &mut row.json_scenarios,
            ] {
                references.retain(|reference| reference.scenario_id != "minimal-status");
            }
        }
        let executed_to_catalog = prove_executed_to_catalog_links(&unlinked, &scenarios)
            .expect_err("unlinked executed scenario passed");
        assert!(
            executed_to_catalog.contains("executed-to-catalog"),
            "{executed_to_catalog}"
        );
    }

    #[test]
    fn p04_c02_t04_focused_evidence_requires_exact_closed_receipts() {
        let original: Value =
            serde_json::from_str(FOCUSED_EVIDENCE_JSON).expect("focused evidence JSON");

        let mut missing_test = original.clone();
        missing_test["evidence"][0]
            .as_object_mut()
            .expect("evidence object")
            .remove("test_id");
        assert!(
            serde_json::from_value::<FocusedEvidenceDocument>(missing_test).is_err(),
            "missing focused test ID was accepted"
        );

        for (field, replacement, expected) in [
            ("test_id", json!("wrong::test"), "unexpected focused test"),
            (
                "command",
                json!("cargo test wrong"),
                "unexpected focused command",
            ),
            (
                "asserted_predicate",
                json!(""),
                "omits its asserted predicate",
            ),
            (
                "classification_reason",
                json!(""),
                "focused-evidence classification reason",
            ),
        ] {
            let mut changed = original.clone();
            changed["evidence"][0][field] = replacement;
            let document: FocusedEvidenceDocument =
                serde_json::from_value(changed).expect("typed changed evidence");
            let error = validate_focused_evidence_document(document)
                .expect_err("mismatched focused evidence passed");
            assert!(error.contains(expected), "{field}: {error}");
        }

        let mut wrong_classification = original;
        wrong_classification["evidence"][0]["classification"] = json!("scenario_constructible");
        assert!(
            serde_json::from_value::<FocusedEvidenceDocument>(wrong_classification).is_err(),
            "unknown focused evidence classification was accepted"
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
        validate_required_keys(
            &catalog,
            &scenarios,
            &load_focused_evidence().expect("focused evidence"),
            &ExecutedInvariantEvidence::complete_for_meta_test(),
            &mut failures,
        );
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
        validate_required_keys(
            &catalog,
            &scenarios,
            &load_focused_evidence().expect("focused evidence"),
            &ExecutedInvariantEvidence::complete_for_meta_test(),
            &mut failures,
        );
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
            "transition:positive:public_operation:success",
        ] {
            let mut catalog = load_catalog().expect("catalog");
            let evidence = catalog
                .coverage_evidence
                .iter_mut()
                .find(|evidence| evidence.key == required)
                .expect("mandatory evidence binding");
            evidence.step_id = Some("success-commit-validate".to_owned());
            let mut failures = BTreeSet::new();
            validate_required_keys(
                &catalog,
                &scenarios,
                &load_focused_evidence().expect("focused evidence"),
                &ExecutedInvariantEvidence::complete_for_meta_test(),
                &mut failures,
            );
            assert!(
                failures.iter().any(|failure| failure.contains(required)),
                "{required} mismatched binding passed while root coverage stayed unchanged: \
                 {failures:?}"
            );
        }
    }

    #[test]
    fn p04_c02_t04_critical_invariants_require_independent_semantic_receipts() {
        let catalog = load_catalog().expect("catalog");
        let scenarios = Scenarios::checked_in().expect("scenarios");
        for invariant in CRITICAL_INVARIANTS {
            let evidence = catalog
                .coverage_evidence
                .iter()
                .find(|evidence| evidence.key == format!("invariant:{invariant}"))
                .expect("critical invariant evidence");
            let CoveragePredicate::Invariant { predicate } = &evidence.predicate else {
                panic!("{invariant} is not bound to an invariant predicate");
            };
            let mut receipts = ExecutedInvariantEvidence::complete_for_meta_test();
            receipts.proven.remove(predicate);
            let mut failures = BTreeSet::new();
            validate_required_keys(
                &catalog,
                &scenarios,
                &load_focused_evidence().expect("focused evidence"),
                &receipts,
                &mut failures,
            );
            assert!(
                failures
                    .iter()
                    .any(|failure| failure.contains(&format!("invariant:{invariant}"))),
                "{invariant} passed after its independent semantic receipt was removed while \
                 scenario pointers and root coverage stayed intact: {failures:?}"
            );
        }
    }

    #[test]
    fn p04_c02_t04_exhaustion_uses_typed_focused_test_evidence() {
        let catalog = load_catalog().expect("catalog");
        for code in ["code_exhausted", "cursor_exhausted"] {
            let evidence = catalog
                .coverage_evidence
                .iter()
                .find(|evidence| evidence.key == format!("error:{code}"))
                .expect("exhaustion evidence");
            assert!(
                matches!(
                    evidence.predicate,
                    CoveragePredicate::FocusedTestEvidence { .. }
                ),
                "{code} is not credited by typed focused-test evidence"
            );
        }
    }

    #[test]
    fn p04_c02_t08_corrupt_ledger_uses_real_startup_replay_focused_evidence() {
        let catalog = load_catalog().expect("catalog");
        let reference = catalog
            .coverage_evidence
            .iter()
            .find(|evidence| evidence.key == "error:corrupt_ledger")
            .expect("corrupt-ledger evidence");
        assert!(reference.scenario_id.is_none());
        assert!(reference.step_id.is_none());
        let CoveragePredicate::FocusedTestEvidence { evidence_id } = &reference.predicate else {
            panic!("corrupt_ledger is not credited by typed focused-test evidence");
        };
        let receipts = load_focused_evidence().expect("focused evidence");
        let receipt = receipts
            .get(evidence_id)
            .expect("corrupt-ledger focused evidence receipt");
        assert_eq!(receipt.test_id, CORRUPT_LEDGER_TEST_ID);
        assert_eq!(receipt.command, CORRUPT_LEDGER_TEST_COMMAND);
        assert_eq!(
            receipt.classification,
            FocusedEvidenceClassification::RealStartupReplay
        );
    }

    #[test]
    fn p04_c02_t04_generic_pre_state_checkpoint_is_rejected() {
        let mut authored: Value = serde_json::from_str(include_str!(
            "scenario_cases/schema-v1/public-operation-contract.json"
        ))
        .expect("public operation scenario JSON");
        let checkpoint = authored["steps"]
            .as_array_mut()
            .expect("steps")
            .iter_mut()
            .find(|step| step["id"] == "success-coordinator-start")
            .expect("project-started checkpoint");
        checkpoint["assertions"] = json!([{
            "kind":"pointer_present",
            "pointer":"/structuredContent"
        }]);
        let bytes = serde_json::to_vec(&authored).expect("scenario JSON");
        let generic = super::super::scenario_loader::parse_scenario_bytes(
            Path::new("public-operation-contract.json"),
            &bytes,
        )
        .expect("generic checkpoint scenario is structurally valid");
        let mut scenarios = Scenarios::checked_in().expect("scenarios");
        scenarios
            .0
            .insert(generic.document().id().to_owned(), generic);
        let catalog = load_catalog().expect("catalog");
        let mut failures = BTreeSet::new();
        validate_pre_states(&catalog, &scenarios, &mut failures);
        assert!(
            failures.iter().any(|failure| {
                failure.contains("coordinator_next") && failure.contains("exact public checkpoint")
            }),
            "generic structuredContent checkpoint passed: {failures:?}"
        );
    }

    #[test]
    fn p04_c02_t04_pre_state_rejects_wrong_role_stage_pair() {
        let mut authored: Value = serde_json::from_str(include_str!(
            "scenario_cases/schema-v1/public-operation-contract.json"
        ))
        .expect("public operation scenario JSON");
        let checkpoint = authored["steps"]
            .as_array_mut()
            .expect("steps")
            .iter_mut()
            .find(|step| step["id"] == "success-coordinator-next")
            .expect("assignment checkpoint");
        let role = checkpoint["assertions"]
            .as_array_mut()
            .expect("assertions")
            .iter_mut()
            .find(|assertion| assertion["pointer"] == "/structuredContent/role")
            .expect("role assertion");
        role["value"] = json!("worker");
        let stage = checkpoint["assertions"]
            .as_array_mut()
            .expect("assertions")
            .iter_mut()
            .find(|assertion| assertion["pointer"] == "/structuredContent/stage")
            .expect("stage assertion");
        stage["value"] = json!("implementation");
        let bytes = serde_json::to_vec(&authored).expect("scenario JSON");
        let wrong = super::super::scenario_loader::parse_scenario_bytes(
            Path::new("public-operation-contract.json"),
            &bytes,
        )
        .expect("wrong semantic checkpoint remains structurally valid");
        let mut scenarios = Scenarios::checked_in().expect("scenarios");
        scenarios.0.insert(wrong.document().id().to_owned(), wrong);
        let catalog = load_catalog().expect("catalog");
        let mut failures = BTreeSet::new();
        validate_pre_states(&catalog, &scenarios, &mut failures);
        assert!(
            failures.iter().any(|failure| {
                failure.contains("coordinator_prompt")
                    && failure.contains("exact public checkpoint")
            }),
            "wrong assignment role/stage pair passed: {failures:?}"
        );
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
        let start_step = steps.remove(start);
        steps.insert(create, start_step);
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
