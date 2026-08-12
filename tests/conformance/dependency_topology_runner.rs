use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use super::{
    client::{ToolCallOutcome, ToolCallWireRecord},
    dependency_replanning_observation::{
        LegacyCapturePhase, LegacyObservationCapture, ObservationError, ObservationRelation,
        PreparedObservationExpectation, RelationalObservationPreparation,
    },
    dependency_replanning_program::{
        CaptureSlot, CapturedBindings, CapturedValue, DependencyMutation, DependencyMutationKind,
        DependencyReplanningPrograms, DependencyRequestShape, DocumentMutation, ProgramToken,
        PublicOperation, PublicRequestShape, TaskReference, ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        CapturedAssignmentState, CapturedPlanningState, CapturedPublicReadback,
        CapturedPublicState, CapturedReconciliationState, CapturedTransportResult, CleanupReport,
        LegacyExecutionOutput, NormalizedGitEvidenceState, ObservationEvidence, PublicResultClass,
    },
    dependency_topology_model::{
        CaseFamily, CoordinationIdentity, CycleIdentity, DependencyEdge, DependencyEdit,
        OracleDependencyGraph, ProductExpectationDefinition, ProductProgramDefinition,
        ProjectIdentity, TaskIdentity, TaskReadiness,
    },
    dependency_topology_product_catalog::{
        LegacyCharacterizationCase, LegacyCharacterizationCatalog,
    },
    fixture::ScenarioFixture,
    lifecycle::{Action, LifecycleScenario, revision_paths},
    metrics::ScenarioMetrics,
    process::TrackedTestProcess,
};

const RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance fresh_checkout_ -- --nocapture";
const INVALID_RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance dependency_ -- --nocapture";
const REPLANNING_RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance replanning_ -- --nocapture";
const RES03_REQUEST_SCHEMA: &str = "surgeist-agent:test:res03-request:v1";
const RES03_PRE_SCHEMA: &str = "surgeist-agent:test:res03-pre:v1";
const RES03_OBSERVATION_SCHEMA: &str = "surgeist-agent:test:res03-observation:v1";
const RES03_COLD_READINESS_TIMEOUT: Duration = Duration::from_secs(300);
const RES03_EXECUTION_TIMEOUT: Duration = Duration::from_secs(10);
const RES03_PRIVATE_TEST: &str =
    "coordination::role_tests::res03_private_execution_emits_observation_artifact";
const CLIENT: &str = "stdio:primary";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplanningExecutionMode {
    PublishCandidate,
    RejectFrozenMutations,
    RejectNestedCandidate,
}

fn dependency_shape(program: &ValidatedPublicProgram) -> Option<DependencyRequestShape> {
    program.requests().find_map(|request| match request {
        PublicRequestShape::DependencyEdit(edit) => Some(edit.shape),
        _ => None,
    })
}

fn has_dependency_shape(program: &ValidatedPublicProgram, shape: DependencyRequestShape) -> bool {
    dependency_shape(program) == Some(shape)
}

fn topology_acceptance_count(
    program: &ValidatedPublicProgram,
) -> Result<usize, TopologyExecutionError> {
    let edit_count = program
        .requests()
        .filter(|request| matches!(request, PublicRequestShape::DependencyEdit(_)))
        .count();
    if edit_count > 1 {
        return Ok(0);
    }
    match dependency_shape(program) {
        None | Some(DependencyRequestShape::RemoveSingle) => Ok(0),
        Some(DependencyRequestShape::AddChain) | Some(DependencyRequestShape::AddFanInReverse) => {
            Ok(2)
        }
        Some(DependencyRequestShape::AddSingle)
        | Some(DependencyRequestShape::AddFanOut)
        | Some(DependencyRequestShape::AddIndependentBranches)
        | Some(DependencyRequestShape::AddThreeReverseOrder) => Ok(1),
        Some(other) => Err(TopologyExecutionError::Program(format!(
            "non-topology dependency shape {other:?} reached topology execution"
        ))),
    }
}

fn replanning_execution_mode(
    program: &ValidatedPublicProgram,
) -> Result<ReplanningExecutionMode, TopologyExecutionError> {
    use PublicOperation::{
        AdminCorrect, CoordinatorEdit, CoordinatorNext, CoordinatorPrompt,
        CoordinatorPublishPlanning, CoordinatorStatus, CoordinatorSubmit, CoordinatorVerify,
    };
    let operations = program.operations().collect::<Vec<_>>();
    match operations.as_slice() {
        [
            CoordinatorPublishPlanning,
            CoordinatorNext,
            CoordinatorStatus,
        ] => Ok(ReplanningExecutionMode::PublishCandidate),
        [
            CoordinatorNext,
            CoordinatorPrompt,
            CoordinatorVerify,
            CoordinatorSubmit,
            AdminCorrect,
            CoordinatorEdit,
            CoordinatorStatus,
        ] => Ok(ReplanningExecutionMode::RejectFrozenMutations),
        [
            CoordinatorPublishPlanning,
            CoordinatorPublishPlanning,
            CoordinatorStatus,
        ] => Ok(ReplanningExecutionMode::RejectNestedCandidate),
        _ => Err(TopologyExecutionError::Program(format!(
            "unsupported replanning operation sequence {operations:?}"
        ))),
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct RequiredNullable<T>(Option<T>);

impl<T> RequiredNullable<T> {
    const fn as_ref(&self) -> Option<&T> {
        self.0.as_ref()
    }

    const fn is_none(&self) -> bool {
        self.0.is_none()
    }
}

impl<'de, T> Deserialize<'de> for RequiredNullable<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Option::<T>::deserialize(deserializer).map(Self)
    }
}

fn deserialize_required_nullable<'de, D, T>(
    deserializer: D,
) -> Result<RequiredNullable<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(RequiredNullable)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictStatusContent {
    workspace: StrictWorkspaceStatus,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    scope: RequiredNullable<StrictScopedStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictWorkspaceStatus {
    registered: bool,
    workspace_key: String,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    cursor: RequiredNullable<u64>,
    project_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictScopedStatus {
    scope: String,
    lifecycle_stage: String,
    planning: StrictPlanningStatus,
    actions: Vec<StrictActionStatus>,
    #[serde(rename = "current_changes_requested_evidence_count")]
    _current_changes_requested_evidence_count: u64,
    #[serde(rename = "current_clean_evidence_count")]
    _current_clean_evidence_count: u64,
    #[serde(rename = "finding_count")]
    _finding_count: u64,
    findings: Vec<StrictFindingStatus>,
    #[serde(rename = "findings_truncated")]
    _findings_truncated: bool,
    git_evidence: StrictGitEvidence,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    generated_operation: RequiredNullable<StrictGitOperation>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    publication: RequiredNullable<StrictGitOperation>,
    #[serde(rename = "reopen")]
    _reopen: Value,
    #[serde(rename = "review_records")]
    _review_records: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictSnapshotBasis {
    snapshot_id: String,
    snapshot_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictPlanningStatus {
    #[serde(deserialize_with = "deserialize_required_nullable")]
    accepted: RequiredNullable<StrictSnapshotBasis>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    candidate: RequiredNullable<StrictSnapshotBasis>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    interrupted_stage: RequiredNullable<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictActionStatus {
    path: String,
    generation: u64,
    role: String,
    action: String,
    stage: String,
    state: String,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    selected_snapshot: RequiredNullable<StrictSnapshotBasis>,
    dependencies: Vec<String>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    assignment: RequiredNullable<StrictAssignment>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    reservation: RequiredNullable<StrictReservation>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    persisted_gate: RequiredNullable<StrictPersistedGate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictAssignment {
    path: String,
    generation: u64,
    role: String,
    action: String,
    stage: String,
    state: String,
    context_digest: String,
    planning_snapshot_digest: String,
    check_policy_blob: String,
    check_policy_digest: String,
    repository: StrictRepositoryBasis,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictRepositoryBasis {
    repository_root: String,
    worktree_root: String,
    branch: String,
    base_commit: String,
    base_tree: String,
    status_digest: String,
    authorized_write_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictReservation {
    active: bool,
    worktree_root: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictPersistedGate {
    bundle_digest: String,
    required_gate: String,
    git_observation_digest: String,
    recorded_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictFindingStatus {
    finding_id: String,
    path: String,
    kind: String,
    severity: String,
    summary: String,
    disposition: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictGitEvidence {
    path: String,
    direct: StrictGitEvidenceSet,
    recursive: StrictGitEvidenceSet,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictGitEvidenceSet {
    aggregation: String,
    spans: Vec<StrictGitSpan>,
    commits: Vec<StrictGitCommit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictGitSpan {
    path: String,
    repository_basis: StrictRepositoryBasis,
    head_commit: String,
    commit_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictGitCommit {
    commit_id: String,
    tree_id: String,
    parents: Vec<String>,
    subject: String,
    changes: Vec<StrictGitChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictGitChange {
    kind: String,
    path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictGitOperation {
    kind: String,
    state: String,
    recovery: String,
    prepared_digest: String,
    expected_head: String,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    resulting_commit: RequiredNullable<String>,
    snapshot_digest: String,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    target: RequiredNullable<Value>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    failure: RequiredNullable<String>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    attestation_state: RequiredNullable<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PublicRepositoryRelation<'a> {
    base_commit: &'a str,
    status_digest: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TopologyExecutionError {
    MissingExecutionEvidence,
    Matrix(String),
    Program(String),
    Fixture(String),
    PublicReadback(String),
    Oracle(String),
    Selection { expected: String, observed: String },
    Receipt(String),
    ObservationNotPendingBeforeTransport { phase: LegacyCapturePhase },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct InvalidDocumentKernelReadback {
    path: String,
    generation: u64,
    source: String,
    locator: String,
    body: String,
}

fn read_invalid_topology_document(
    scenario: &mut LifecycleScenario,
    path: &str,
) -> Result<InvalidDocumentKernelReadback, TopologyExecutionError> {
    let search = scenario
        .call(
            "document_search",
            json!({
                "basis": {"kind": "drafts", "scope": path},
                "scope": path,
                "query": {"kind": "literal", "value": format!("Complete {path}.")},
                "fields": ["body"],
                "section_kinds": ["objective"],
                "archived": "exclude",
                "limit": 1
            }),
        )
        .map_err(fixture)?;
    let search_text = single_concise_text(&search, "invalid-topology document search")?;
    let mut rows = search_text.lines();
    let row = rows.next().ok_or_else(|| {
        TopologyExecutionError::PublicReadback(
            "invalid-topology document search returned no objective".into(),
        )
    })?;
    if rows.next().is_some() {
        return Err(TopologyExecutionError::PublicReadback(
            "invalid-topology document search returned more than one objective".into(),
        ));
    }
    let mut columns = row.splitn(3, ' ');
    let source = columns
        .next()
        .ok_or_else(|| TopologyExecutionError::PublicReadback("search omitted source".into()))?;
    let locator = columns
        .next()
        .ok_or_else(|| TopologyExecutionError::PublicReadback("search omitted locator".into()))?;
    if columns.next().is_none() {
        return Err(TopologyExecutionError::PublicReadback(
            "search omitted objective excerpt".into(),
        ));
    }
    let draft = source.strip_prefix("draft:").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("search source was not a draft".into())
    })?;
    let (source_path, generation_and_basis) = draft.rsplit_once("/G").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("draft source omitted generation".into())
    })?;
    let (generation, basis_digest) = generation_and_basis.split_once('@').ok_or_else(|| {
        TopologyExecutionError::PublicReadback("draft source omitted basis digest".into())
    })?;
    let generation = generation.parse::<u64>().map_err(|error| {
        TopologyExecutionError::PublicReadback(format!("invalid draft generation: {error}"))
    })?;
    if source_path != path || !basis_digest.starts_with("sha256:") {
        return Err(TopologyExecutionError::PublicReadback(
            "draft source did not preserve the requested path and basis".into(),
        ));
    }
    let read = scenario
        .call(
            "document_read",
            json!({
                "selection": {
                    "kind": "sections",
                    "items": [{
                        "source": {
                            "kind": "draft",
                            "path": source_path,
                            "generation": generation,
                            "basis_digest": basis_digest
                        },
                        "locator": locator
                    }]
                },
                "limit": 1
            }),
        )
        .map_err(fixture)?;
    let read_text = single_concise_text(&read, "invalid-topology document read")?;
    let body = counted_document_body(read_text)?;
    Ok(InvalidDocumentKernelReadback {
        path: path.to_owned(),
        generation,
        source: source.to_owned(),
        locator: locator.to_owned(),
        body: body.to_owned(),
    })
}

fn single_concise_text<'a>(
    result: &'a Value,
    label: &str,
) -> Result<&'a str, TopologyExecutionError> {
    if result.get("structuredContent").is_some()
        || result.get("isError").and_then(Value::as_bool) != Some(false)
        || result
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::len)
            != Some(1)
        || result.pointer("/content/0/type").and_then(Value::as_str) != Some("text")
    {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "{label} was not one concise text result"
        )));
    }
    required_str(result, "/content/0/text")
}

fn counted_document_body(text: &str) -> Result<&str, TopologyExecutionError> {
    let header_end = text.find('\n').ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document body frame omitted its header LF".into())
    })?;
    let header = &text[..header_end];
    let range = header.split_whitespace().nth(3).ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document body frame omitted its range".into())
    })?;
    let (offsets, total) = range.split_once('/').ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document body frame range omitted total".into())
    })?;
    let (start, end) = offsets.split_once("..").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document body frame range omitted offsets".into())
    })?;
    let start = start.parse::<usize>().map_err(|error| {
        TopologyExecutionError::PublicReadback(format!("invalid body start: {error}"))
    })?;
    let end = end.parse::<usize>().map_err(|error| {
        TopologyExecutionError::PublicReadback(format!("invalid body end: {error}"))
    })?;
    let total = total.parse::<usize>().map_err(|error| {
        TopologyExecutionError::PublicReadback(format!("invalid body total: {error}"))
    })?;
    if start != 0 || end != total {
        return Err(TopologyExecutionError::PublicReadback(
            "invalid-topology read did not return one complete body".into(),
        ));
    }
    let body_start = header_end + 1;
    let body_end = body_start.checked_add(total).ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document body length overflowed".into())
    })?;
    if text.as_bytes().get(body_end) != Some(&b'\n') || body_end + 1 != text.len() {
        return Err(TopologyExecutionError::PublicReadback(
            "document body frame length did not locate its exact framing LF".into(),
        ));
    }
    text.get(body_start..body_end).ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document body frame split UTF-8".into())
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapturedPublicSuccess {
    result: CapturedTransportResult,
    path: String,
    generation: Option<u64>,
    context_digest: Option<String>,
    role: Option<String>,
    action: Option<String>,
    stage: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedTransportExpectation {
    operation: PublicOperation,
    target: String,
    path: Option<String>,
    generation: Option<u64>,
    context_digest: Option<String>,
    role: Option<String>,
    action: Option<String>,
    stage: Option<String>,
    class: PublicResultClass,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreparedFailureExpectation {
    operation: PublicOperation,
    target: String,
    class: PublicResultClass,
}

impl PreparedFailureExpectation {
    fn observe(
        &self,
        record: &ToolCallWireRecord,
    ) -> Result<CapturedTransportResult, TopologyExecutionError> {
        let actual = captured_failure_result(record)?;
        if actual.operation_names != [self.operation.tool()]
            || actual.target != self.target
            || actual.class != self.class
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "actual public failure did not match prepared expectation: expected={self:?} actual={actual:?}"
            )));
        }
        Ok(actual)
    }
}

impl PreparedTransportExpectation {
    fn success(operation: PublicOperation, target: &str) -> Self {
        Self {
            operation,
            target: target.into(),
            path: None,
            generation: None,
            context_digest: None,
            role: None,
            action: None,
            stage: None,
            class: PublicResultClass::Success,
        }
    }

    fn for_action(operation: PublicOperation, target: &str, action: &Action) -> Self {
        Self {
            path: Some(action.path.clone()),
            generation: Some(action.generation),
            context_digest: Some(action.context_digest.clone()),
            role: Some(action.role.clone()),
            action: Some(action.action.clone()),
            stage: Some(action.stage.clone()),
            ..Self::success(operation, target)
        }
    }

    fn for_verification(target: &str, action: &Action) -> Self {
        Self {
            action: None,
            ..Self::for_action(PublicOperation::CoordinatorVerify, target, action)
        }
    }

    fn for_submission(target: &str, action: &Action) -> Self {
        Self {
            path: Some(action.path.clone()),
            context_digest: Some(action.context_digest.clone()),
            ..Self::success(PublicOperation::CoordinatorSubmit, target)
        }
    }

    fn observe_success(
        &self,
        record: &ToolCallWireRecord,
    ) -> Result<CapturedTransportResult, TopologyExecutionError> {
        let expected_wire_tool = if self.operation == PublicOperation::CoordinatorPrompt {
            match self.role.as_deref() {
                Some("worker") => "worker_prompt",
                Some("reviewer") => "reviewer_prompt",
                _ => "coordinator_prompt",
            }
        } else {
            self.operation.tool()
        };
        if record.tool_name != expected_wire_tool {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "actual wire tool {:?} did not match prepared tool {expected_wire_tool:?}",
                record.tool_name
            )));
        }
        let actual = capture_public_success(record)?;
        if actual.result.class != self.class
            || actual.result.operation_names != [self.operation.tool()]
            || actual.result.target != self.target
            || self
                .path
                .as_ref()
                .is_some_and(|value| value != &actual.path)
            || self
                .generation
                .is_some_and(|value| Some(value) != actual.generation)
            || self
                .context_digest
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.context_digest.as_deref())
            || self
                .role
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.role.as_deref())
            || self
                .action
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.action.as_deref())
            || self
                .stage
                .as_ref()
                .is_some_and(|value| Some(value.as_str()) != actual.stage.as_deref())
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "actual public success did not match prepared expectation: expected={self:?} actual={actual:?}"
            )));
        }
        Ok(actual.result)
    }
}

#[derive(Debug, Clone)]
struct TopologyTasks {
    project: ProjectIdentity,
    identities: [TaskIdentity; 4],
    paths: [String; 4],
}

#[derive(Debug)]
struct LegacyTopologyObservationIntent {
    case_id: String,
    program_id: super::dependency_replanning_program::ProgramId,
    expected_final_edges: BTreeSet<DependencyEdge>,
    expected_final_eligible: Vec<TaskIdentity>,
    prepared: bool,
    observation: LegacyObservationCapture,
    capture_relations: BTreeMap<ObservationRelation, IntentCaptureRelation>,
}

#[derive(Debug, Default)]
struct ClosureGatedTopologyTransport {
    sequence: Vec<&'static str>,
}

impl ClosureGatedTopologyTransport {
    fn record<T>(
        &mut self,
        observation_intent: &LegacyTopologyObservationIntent,
        operation: PublicOperation,
        send: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, TopologyExecutionError> {
        observation_intent.require_transport_ready()?;
        let result = send().map_err(fixture)?;
        self.sequence.push(operation.tool());
        Ok(result)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntentCaptureSource {
    Public(PublicOperation),
    FixtureCommit,
}

#[derive(Debug, Clone)]
struct IntentCaptureRelation {
    source: IntentCaptureSource,
    status_field: &'static str,
    value: Option<String>,
    verified: bool,
    verification: IntentVerificationSurface,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntentVerificationSurface {
    RepeatedStatus,
    SelectedAssignmentRepositoryBasis(TaskIdentity),
}

impl LegacyTopologyObservationIntent {
    fn prepare(
        case: &ProductProgramDefinition,
        program: &ValidatedPublicProgram,
        final_oracle: &OracleDependencyGraph,
        selected_tasks: &[TaskIdentity],
        accepted_count: usize,
    ) -> Result<Self, TopologyExecutionError> {
        if case.id() != program.case_id() {
            return Err(TopologyExecutionError::Receipt(
                "topology observation intent case/program mismatch".into(),
            ));
        }
        let mut capture_relations = BTreeMap::new();
        let baseline_verification_task = selected_tasks.first().copied().ok_or_else(|| {
            TopologyExecutionError::Oracle(
                "topology intent has no selected assignment for Git basis verification".into(),
            )
        })?;
        for (slot, status_field) in [
            (ObservationRelation::Workspace, "workspace.workspace_key"),
            (
                ObservationRelation::AcceptedSnapshotId,
                "planning.accepted.snapshot_id",
            ),
            (
                ObservationRelation::AcceptedSnapshotDigest,
                "planning.accepted.snapshot_digest",
            ),
            (
                ObservationRelation::GitHead,
                "actions[path=P01,role=reviewer,action=review,stage=planning_review,state=accepted].assignment.repository.base_commit",
            ),
            (
                ObservationRelation::GitStatus,
                "actions[path=P01,role=reviewer,action=review,stage=planning_review,state=accepted].assignment.repository.status_digest",
            ),
        ] {
            capture_relations.insert(
                slot,
                IntentCaptureRelation {
                    source: IntentCaptureSource::Public(PublicOperation::CoordinatorStatus),
                    status_field,
                    value: None,
                    verified: false,
                    verification: if matches!(
                        slot,
                        ObservationRelation::GitHead | ObservationRelation::GitStatus
                    ) {
                        IntentVerificationSurface::SelectedAssignmentRepositoryBasis(
                            baseline_verification_task,
                        )
                    } else {
                        IntentVerificationSurface::RepeatedStatus
                    },
                },
            );
        }
        for (ordinal, task) in selected_tasks.iter().copied().enumerate() {
            for (slot, status_field) in [
                (
                    ObservationRelation::AssignmentPath(task),
                    "action.assignment.path",
                ),
                (
                    ObservationRelation::AssignmentContext(task),
                    "action.assignment.context_digest",
                ),
                (
                    ObservationRelation::ReservationRoot(task),
                    "action.reservation.worktree_root",
                ),
            ] {
                capture_relations.insert(
                    slot,
                    IntentCaptureRelation {
                        source: IntentCaptureSource::Public(PublicOperation::CoordinatorNext),
                        status_field,
                        value: None,
                        verified: false,
                        verification: IntentVerificationSurface::RepeatedStatus,
                    },
                );
            }
            if ordinal < accepted_count {
                capture_relations.insert(
                    ObservationRelation::GateBundle(task),
                    IntentCaptureRelation {
                        source: IntentCaptureSource::Public(PublicOperation::CoordinatorVerify),
                        status_field: "action.persisted_gate.bundle_digest",
                        value: None,
                        verified: false,
                        verification: IntentVerificationSurface::RepeatedStatus,
                    },
                );
                capture_relations.insert(
                    ObservationRelation::GitCommit(task),
                    IntentCaptureRelation {
                        source: IntentCaptureSource::FixtureCommit,
                        status_field: "git_evidence.recursive.commit/span/head",
                        value: None,
                        verified: false,
                        verification: IntentVerificationSurface::RepeatedStatus,
                    },
                );
            }
        }
        Ok(Self {
            case_id: case.id().as_str(),
            program_id: program.id().clone(),
            expected_final_edges: final_oracle.edges().clone(),
            expected_final_eligible: final_oracle.eligible_tasks(),
            prepared: true,
            observation: LegacyObservationCapture::new(),
            capture_relations,
        })
    }

    fn bind_capture(
        &mut self,
        slot: ObservationRelation,
        source: IntentCaptureSource,
        value: &str,
    ) -> Result<(), TopologyExecutionError> {
        self.require_pending()?;
        if value.is_empty() {
            return Err(TopologyExecutionError::Receipt(format!(
                "capture slot {slot:?} received an empty value"
            )));
        }
        let relation = self.capture_relations.get_mut(&slot).ok_or_else(|| {
            TopologyExecutionError::Receipt(format!("capture slot {slot:?} was not predeclared"))
        })?;
        if relation.source != source {
            return Err(TopologyExecutionError::Receipt(format!(
                "capture slot {slot:?} was bound by {source:?}, expected {:?}",
                relation.source
            )));
        }
        if relation.value.is_some() {
            return Err(TopologyExecutionError::Receipt(format!(
                "capture slot {slot:?} was rebound"
            )));
        }
        relation.value = Some(value.to_owned());
        Ok(())
    }

    fn require_bound_relations(&self) -> Result<(), TopologyExecutionError> {
        let unbound = self
            .capture_relations
            .iter()
            .filter(|(_, relation)| relation.value.is_none() || !relation.verified)
            .map(|(slot, relation)| format!("{slot:?} -> {}", relation.status_field))
            .collect::<Vec<_>>();
        if unbound.is_empty() {
            Ok(())
        } else {
            Err(TopologyExecutionError::Receipt(format!(
                "predeclared capture relations remained unbound: {}",
                unbound.join(", ")
            )))
        }
    }

    fn verify_readback_relations(
        &mut self,
        readback: &CapturedPublicReadback,
        status: &Value,
        tasks: &TopologyTasks,
    ) -> Result<(), TopologyExecutionError> {
        for (slot, relation) in &mut self.capture_relations {
            let Some(expected) = relation.value.as_deref() else {
                continue;
            };
            let task = match slot {
                ObservationRelation::Workspace
                | ObservationRelation::AcceptedSnapshotId
                | ObservationRelation::AcceptedSnapshotDigest
                | ObservationRelation::GitHead
                | ObservationRelation::GitStatus => {
                    let observed = match slot {
                        ObservationRelation::Workspace => Some(readback.state.workspace.as_str()),
                        ObservationRelation::AcceptedSnapshotId => {
                            readback.state.planning.accepted_snapshot_id.as_deref()
                        }
                        ObservationRelation::AcceptedSnapshotDigest => {
                            Some(readback.state.planning.accepted_snapshot.as_str())
                        }
                        ObservationRelation::GitHead | ObservationRelation::GitStatus => {
                            let IntentVerificationSurface::SelectedAssignmentRepositoryBasis(task) =
                                relation.verification
                            else {
                                return Err(TopologyExecutionError::Receipt(
                                    "baseline Git relation lacks an independent verification surface"
                                        .into(),
                                ));
                            };
                            let repository =
                                selected_assignment_repository_basis(status, tasks.path(task)?)?;
                            match slot {
                                ObservationRelation::GitHead => {
                                    repository.map(|basis| basis.base_commit)
                                }
                                ObservationRelation::GitStatus => {
                                    repository.map(|basis| basis.status_digest)
                                }
                                _ => unreachable!(),
                            }
                        }
                        _ => unreachable!(),
                    };
                    match observed {
                        Some(observed) if observed == expected => relation.verified = true,
                        Some(observed) => {
                            return Err(TopologyExecutionError::Receipt(format!(
                                "relation {slot:?} expected {expected:?} at {}, observed {observed:?}",
                                relation.status_field
                            )));
                        }
                        None => {}
                    }
                    continue;
                }
                ObservationRelation::AssignmentPath(task)
                | ObservationRelation::AssignmentContext(task)
                | ObservationRelation::ReservationRoot(task)
                | ObservationRelation::GateBundle(task)
                | ObservationRelation::GitCommit(task) => task,
            };
            let assignment = readback.state.assignments.get(task).ok_or_else(|| {
                TopologyExecutionError::Receipt(format!(
                    "relation {slot:?} lost its task in public status"
                ))
            })?;
            let observed = match slot {
                ObservationRelation::Workspace
                | ObservationRelation::AcceptedSnapshotId
                | ObservationRelation::AcceptedSnapshotDigest
                | ObservationRelation::GitHead
                | ObservationRelation::GitStatus => unreachable!("baseline relation handled above"),
                ObservationRelation::AssignmentPath(_) => assignment.assignment.as_deref(),
                ObservationRelation::AssignmentContext(_) => assignment.context_digest.as_deref(),
                ObservationRelation::ReservationRoot(_) => assignment.reservation_owner.as_deref(),
                ObservationRelation::GateBundle(_) => assignment.persisted_gate_digest.as_deref(),
                ObservationRelation::GitCommit(_) => {
                    let in_commits = readback
                        .state
                        .git_evidence
                        .commits
                        .iter()
                        .any(|commit| commit == expected);
                    let in_spans = readback
                        .state
                        .git_evidence
                        .spans
                        .iter()
                        .any(|commit| commit == expected);
                    (in_commits && in_spans).then_some(expected)
                }
            };
            match observed {
                Some(observed) if observed == expected => relation.verified = true,
                Some(observed) => {
                    return Err(TopologyExecutionError::Receipt(format!(
                        "relation {slot:?} expected {expected:?} at {}, observed {observed:?}",
                        relation.status_field
                    )));
                }
                None if relation.verified => {}
                None => {}
            }
        }
        Ok(())
    }

    fn bind_initial_status(
        &mut self,
        readback: &CapturedPublicReadback,
    ) -> Result<(), TopologyExecutionError> {
        let accepted_id = readback
            .state
            .planning
            .accepted_snapshot_id
            .as_deref()
            .ok_or_else(|| {
                TopologyExecutionError::PublicReadback(
                    "initial status omitted accepted snapshot identity".into(),
                )
            })?;
        for (slot, value) in [
            (
                ObservationRelation::Workspace,
                readback.state.workspace.as_str(),
            ),
            (ObservationRelation::AcceptedSnapshotId, accepted_id),
            (
                ObservationRelation::AcceptedSnapshotDigest,
                readback.state.planning.accepted_snapshot.as_str(),
            ),
            (
                ObservationRelation::GitHead,
                readback.state.git_evidence.repository_head.as_str(),
            ),
            (
                ObservationRelation::GitStatus,
                readback.state.git_evidence.status_digest.as_str(),
            ),
        ] {
            self.bind_capture(
                slot,
                IntentCaptureSource::Public(PublicOperation::CoordinatorStatus),
                value,
            )?;
        }
        Ok(())
    }

    fn install_schematic_observation(
        &mut self,
        program: &ValidatedPublicProgram,
        pre_oracle: &OracleDependencyGraph,
        oracle_expectation: PreparedObservationExpectation,
        schematic_bindings: &CapturedBindings,
        deterministic_pre_schema: CapturedPublicReadback,
        deterministic_post_schema: CapturedPublicReadback,
    ) -> Result<(), TopologyExecutionError> {
        self.require_pending()?;
        let preparation = RelationalObservationPreparation {
            deterministic_pre_schema,
            deterministic_post_schema,
            required_relations: self.relation_names(),
        };
        self.observation
            .prepare_relational_schematic(
                program,
                pre_oracle,
                oracle_expectation,
                schematic_bindings,
                preparation,
            )
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))
    }

    fn bind_observation_pre(
        &mut self,
        bindings: &CapturedBindings,
        expected_pre: CapturedPublicReadback,
    ) -> Result<(), TopologyExecutionError> {
        self.observation
            .bind_relational_pre(bindings, expected_pre)
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))
    }

    fn relation_names(&self) -> BTreeSet<ObservationRelation> {
        self.capture_relations.keys().copied().collect()
    }

    fn bound_relation_names(&self) -> BTreeSet<ObservationRelation> {
        self.capture_relations
            .iter()
            .filter(|(_, relation)| relation.value.is_some() && relation.verified)
            .map(|(slot, _)| *slot)
            .collect()
    }

    fn require_pending(&self) -> Result<(), TopologyExecutionError> {
        if !self.prepared {
            return Err(TopologyExecutionError::Receipt(
                "topology transport attempted without one pending pre-transport observation intent"
                    .into(),
            ));
        }
        Ok(())
    }

    fn require_transport_ready(&self) -> Result<(), TopologyExecutionError> {
        self.require_pending()?;
        let phase = self.observation.phase();
        if phase != LegacyCapturePhase::Pending {
            return Err(TopologyExecutionError::ObservationNotPendingBeforeTransport { phase });
        }
        Ok(())
    }

    fn confirm_observation(
        &mut self,
        observation: &LegacyExecutionOutput,
        oracle: &OracleDependencyGraph,
    ) -> Result<(), TopologyExecutionError> {
        self.require_pending()?;
        if observation.case_id() != self.case_id
            || observation.program_id() != &self.program_id
            || oracle.edges() != &self.expected_final_edges
            || oracle.eligible_tasks() != self.expected_final_eligible
        {
            return Err(TopologyExecutionError::Receipt(
                "observation did not satisfy the immutable pre-transport topology intent".into(),
            ));
        }
        Ok(())
    }
}

impl TopologyTasks {
    fn new() -> Self {
        Self::for_project(1)
    }

    fn for_project(project_number: u16) -> Self {
        let project = ProjectIdentity::new(project_number).expect("positive project identity");
        let identities = [1_u16, 2, 3, 4].map(|number| {
            TaskIdentity::new(project, 1, 2, 5, number).expect("positive task identity")
        });
        let paths =
            [1_u16, 2, 3, 4].map(|number| format!("P{project_number:02}/I01/S01/C01/T{number:02}"));
        Self {
            project,
            identities,
            paths,
        }
    }

    fn identity(&self, reference: TaskReference) -> Result<TaskIdentity, TopologyExecutionError> {
        let index = match reference {
            TaskReference::One => 0,
            TaskReference::Two => 1,
            TaskReference::Three => 2,
            TaskReference::Four => 3,
            TaskReference::Unknown | TaskReference::ForeignOne | TaskReference::Cycle => {
                return Err(TopologyExecutionError::Program(format!(
                    "non-task reference {reference:?} in valid topology program"
                )));
            }
        };
        Ok(self.identities[index])
    }

    fn path(&self, identity: TaskIdentity) -> Result<&str, TopologyExecutionError> {
        self.identities
            .iter()
            .position(|candidate| *candidate == identity)
            .map(|index| self.paths[index].as_str())
            .ok_or_else(|| TopologyExecutionError::Oracle(format!("unknown task {identity:?}")))
    }

    fn identity_for_path(&self, path: &str) -> Option<TaskIdentity> {
        self.paths
            .iter()
            .position(|candidate| candidate == path)
            .map(|index| self.identities[index])
    }

    fn reference_path(&self, reference: TaskReference) -> String {
        match reference {
            TaskReference::One => self.paths[0].clone(),
            TaskReference::Two => self.paths[1].clone(),
            TaskReference::Three => self.paths[2].clone(),
            TaskReference::Four => self.paths[3].clone(),
            TaskReference::Unknown => "P01/I01/S01/C01/T99".into(),
            TaskReference::ForeignOne => "P02/I01/S01/C01/T01".into(),
            TaskReference::Cycle => "P01/I01/S01/C01".into(),
        }
    }

    fn coordination_identity(
        &self,
        reference: TaskReference,
    ) -> Result<CoordinationIdentity, TopologyExecutionError> {
        Ok(match reference {
            TaskReference::One
            | TaskReference::Two
            | TaskReference::Three
            | TaskReference::Four => CoordinationIdentity::Task(self.identity(reference)?),
            TaskReference::Unknown => CoordinationIdentity::Task(
                TaskIdentity::new(self.project, 1, 2, 5, 99)
                    .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
            ),
            TaskReference::ForeignOne => CoordinationIdentity::Task(
                TaskIdentity::new(
                    ProjectIdentity::new(2)
                        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
                    1,
                    2,
                    5,
                    1,
                )
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
            ),
            TaskReference::Cycle => CoordinationIdentity::Cycle(
                CycleIdentity::new(self.project, 1, 2, 5)
                    .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
            ),
        })
    }
}

struct TopologyCaseExecution<'a> {
    case: &'a ProductProgramDefinition,
    program: &'a ValidatedPublicProgram,
    scenario: LifecycleScenario,
    tasks: TopologyTasks,
    pre_oracle: OracleDependencyGraph,
    oracle: OracleDependencyGraph,
    bindings: CapturedBindings,
    pre_readback: CapturedPublicReadback,
    expected_readback: CapturedPublicReadback,
    reserved: BTreeSet<TaskIdentity>,
    final_oracle: OracleDependencyGraph,
    last_transport_result: Option<CapturedTransportResult>,
    lifecycle_revision: u64,
    observation_intent: LegacyTopologyObservationIntent,
    transport: ClosureGatedTopologyTransport,
    edit_checkpoints: usize,
}

fn registered_program<'a>(
    programs: &'a DependencyReplanningPrograms,
    case: &LegacyCharacterizationCase,
) -> Result<&'a ValidatedPublicProgram, TopologyExecutionError> {
    let case_id = case.id().as_str();
    programs
        .program(&case_id)
        .ok_or_else(|| TopologyExecutionError::Program(format!("missing program for {case_id}")))
}

pub(super) struct RetainedLegacyC05Execution {
    pub(super) family: CaseFamily,
    pub(super) observation: LegacyExecutionOutput,
    pub(super) operation_trace: Vec<String>,
    pub(super) required_readback: String,
    pub(super) pre_document: Option<Value>,
    pub(super) post_document: Option<Value>,
    pub(super) document_unchanged: Option<bool>,
    pub(super) foreign_project_unchanged: Option<bool>,
    pub(super) interruption: Option<(String, String)>,
    pub(super) cleanup_closed: bool,
}

pub(super) fn execute_retained_legacy_c05_product_cases(
    catalog: LegacyCharacterizationCatalog<'_>,
) -> Result<Vec<RetainedLegacyC05Execution>, TopologyExecutionError> {
    let programs = DependencyReplanningPrograms::lower(
        catalog
            .cases()
            .iter()
            .map(LegacyCharacterizationCase::program),
    )
    .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let mut executions = Vec::with_capacity(28);

    for case in catalog
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Topology)
    {
        let program = registered_program(&programs, case)?;
        let (observation, operation_trace) = TopologyCaseExecution::start(case.program(), program)?
            .execute_with_transport_trace()?;
        let cleanup_closed = observation.cleanup().spawned_processes == 0
            && observation.cleanup().database_residue == 0;
        executions.push(RetainedLegacyC05Execution {
            family: CaseFamily::Topology,
            observation,
            operation_trace,
            required_readback: case.required_readback().to_owned(),
            pre_document: None,
            post_document: None,
            document_unchanged: None,
            foreign_project_unchanged: None,
            interruption: None,
            cleanup_closed,
        });
    }

    for case in catalog
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::InvalidTopology)
    {
        let program = registered_program(&programs, case)?;
        let execution = execute_invalid_topology_case_with_evidence(case, program)?;
        let observation = execution.observation.ok_or_else(|| {
            TopologyExecutionError::Receipt(format!(
                "retained legacy execution produced no observation for {}",
                case.id().as_str()
            ))
        })?;
        let cleanup_closed = observation.cleanup().spawned_processes == 0
            && observation.cleanup().database_residue == 0;
        executions.push(RetainedLegacyC05Execution {
            family: CaseFamily::InvalidTopology,
            observation,
            operation_trace: execution.operation_trace,
            required_readback: case.required_readback().to_owned(),
            pre_document: Some(
                serde_json::to_value(execution.pre_document)
                    .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?,
            ),
            post_document: Some(
                serde_json::to_value(execution.post_document)
                    .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?,
            ),
            document_unchanged: Some(execution.document_unchanged),
            foreign_project_unchanged: Some(execution.foreign_project_unchanged),
            interruption: None,
            cleanup_closed,
        });
    }

    for case in catalog
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Replanning)
    {
        let program = registered_program(&programs, case)?;
        let observation = execute_replanning_case(case, program)?;
        let operation_trace = observation.result().operation_names.clone();
        let cleanup_closed = observation.cleanup().spawned_processes == 0
            && observation.cleanup().database_residue == 0;
        executions.push(RetainedLegacyC05Execution {
            family: CaseFamily::Replanning,
            observation,
            operation_trace,
            required_readback: case.required_readback().to_owned(),
            pre_document: None,
            post_document: None,
            document_unchanged: None,
            foreign_project_unchanged: None,
            interruption: None,
            cleanup_closed,
        });
    }

    let resumption_case = catalog
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "RES-03")
        .ok_or_else(|| TopologyExecutionError::Program("missing RES-03 definition".into()))?;
    let resumption = execute_legacy_resumption_observation(catalog, &programs)?;
    let observation = resumption.characterization().clone();
    let operation_trace = observation.result().operation_names.clone();
    let cleanup = resumption.cleanup();
    let cleanup_closed =
        cleanup.live_processes == 0 && !cleanup.pending_reaper && !cleanup.retained_fixture;
    executions.push(RetainedLegacyC05Execution {
        family: CaseFamily::Resumption,
        observation,
        operation_trace,
        required_readback: resumption_case.required_readback().to_owned(),
        pre_document: None,
        post_document: None,
        document_unchanged: None,
        foreign_project_unchanged: None,
        interruption: Some((
            resumption.interruption_classification().to_owned(),
            resumption.interruption_point().to_owned(),
        )),
        cleanup_closed,
    });

    if executions.len() != 28 {
        return Err(TopologyExecutionError::MissingExecutionEvidence);
    }
    Ok(executions)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Res03DurableArtifact {
    public: Value,
    planning_projection: Vec<u8>,
    hierarchy_projection: Vec<u8>,
    role_projection: Vec<u8>,
    assignment_projection: Vec<u8>,
    planning_event_count: u64,
    role_event_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Res03FailureArtifact {
    operation: String,
    target: String,
    code: String,
    retryable: bool,
    path: Option<String>,
    expected_generation: Option<u64>,
    observed_generation: Option<u64>,
    interruption: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Res03PreparedArtifact {
    schema: String,
    nonce: String,
    case_id: String,
    program_token: String,
    pre_state: Res03DurableArtifact,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Res03ObservationArtifact {
    schema: String,
    nonce: String,
    case_id: String,
    program_token: String,
    operation: String,
    target: String,
    result_class: String,
    interruption_classification: String,
    interruption_point: String,
    failure: Res03FailureArtifact,
    pre_state: Res03DurableArtifact,
    post_state: Res03DurableArtifact,
    retry_state: Res03DurableArtifact,
    retry_planning_event_delta: u64,
    retry_role_event_delta: usize,
    internal_fixture_exists_after_drop: bool,
}

struct Res03PrivateExecution {
    prepared: Res03PreparedArtifact,
    artifact: Res03ObservationArtifact,
    nonce: String,
    program_token: String,
    evidence: ObservationEvidence,
    cleanup: Res03ObservedCleanup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Res03ObservedCleanup {
    pub(super) spawned_processes: usize,
    pub(super) live_processes: usize,
    pub(super) pending_reaper: bool,
    pub(super) retained_fixture: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LegacyResumptionExecution {
    observation: LegacyExecutionOutput,
    interruption_classification: String,
    interruption_point: String,
    cleanup: Res03ObservedCleanup,
}

impl LegacyResumptionExecution {
    pub(super) const fn characterization(&self) -> &LegacyExecutionOutput {
        &self.observation
    }

    pub(super) fn interruption_classification(&self) -> &str {
        &self.interruption_classification
    }

    pub(super) fn interruption_point(&self) -> &str {
        &self.interruption_point
    }

    pub(super) const fn cleanup(&self) -> &Res03ObservedCleanup {
        &self.cleanup
    }
}

fn execute_legacy_resumption_observation(
    catalog: LegacyCharacterizationCatalog<'_>,
    programs: &DependencyReplanningPrograms,
) -> Result<LegacyResumptionExecution, TopologyExecutionError> {
    let cases = catalog
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Resumption)
        .collect::<Vec<_>>();
    let [case] = cases.as_slice() else {
        return Err(TopologyExecutionError::Matrix(format!(
            "expected one resumption row, found {}",
            cases.len()
        )));
    };
    let program = registered_program(programs, case)?;
    if case.id().as_str() != "RES-03"
        || program.operations().collect::<Vec<_>>()
            != [
                PublicOperation::CoordinatorPublishPlanning,
                PublicOperation::CoordinatorStatus,
            ]
        || program.result_operations() != [PublicOperation::CoordinatorPublishPlanning]
    {
        return Err(TopologyExecutionError::Program(
            "RES-03 is not the reviewed proposal-plus-readback rollback descriptor".into(),
        ));
    }

    let mut tasks = TopologyTasks::new();
    tasks.paths = [1_u16, 2, 3, 4].map(|number| format!("P02/I01/S01/C01/T{number:02}"));
    let oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    let expectation = PreparedObservationExpectation::current(case.expectation(), &oracle);
    let bindings = schematic_bindings_for_target(program, &tasks, "p04-c05-t06-res03", "P02")?;
    let mut observation = LegacyObservationCapture::new();
    observation
        .prepare_deferred_exact(program, expectation, &bindings)
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!(
                "RES-03 prepared observation closure failed: {error:?}"
            ))
        })?;
    if observation.phase() != LegacyCapturePhase::Pending {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 received observation credit before private execution".into(),
        ));
    }
    let program_token = program.token();
    let execution = execute_res03_private_artifact(&program_token, &tasks)?;
    validate_res03_program_pre_state(program, &oracle, &tasks, &execution.evidence.pre_readback)?;
    validate_res03_artifact(
        &execution.prepared,
        &execution.artifact,
        &execution.nonce,
        &execution.program_token,
    )?;
    prove_res03_artifact_tampering_is_rejected(
        &execution.prepared,
        &execution.artifact,
        &execution.nonce,
        &execution.program_token,
    )?;
    let bindings = captured_bindings_for_target(
        program,
        &execution.evidence.pre_readback,
        &tasks,
        "p04-c05-t06-res03",
        "P02",
    )?;
    observation
        .bind_deferred_exact(
            &bindings,
            &oracle,
            execution.evidence.pre_readback.clone(),
            execution.evidence.pre_readback.clone(),
        )
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!(
                "RES-03 pre-execution observation binding failed: {error:?}"
            ))
        })?;
    let mut absent_preparation = LegacyObservationCapture::new();
    if absent_preparation.observe(execution.evidence.clone()) != Err(ObservationError::NotPrepared)
    {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 evidence received credit without preparation".into(),
        ));
    }
    let mut cleanup_tamper = execution.evidence.clone();
    cleanup_tamper.cleanup.spawned_processes = 1;
    if observation.observe(cleanup_tamper) != Err(ObservationError::CleanupMismatch) {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 cleanup tampering received observation credit".into(),
        ));
    }
    let output = observation.observe(execution.evidence).map_err(|error| {
        TopologyExecutionError::Receipt(format!("RES-03 observation: {error:?}"))
    })?;
    Ok(LegacyResumptionExecution {
        observation: output,
        interruption_classification: execution.artifact.interruption_classification.clone(),
        interruption_point: execution.artifact.interruption_point.clone(),
        cleanup: execution.cleanup,
    })
}

fn execute_res03_private_artifact(
    admitted_program_token: &ProgramToken,
    tasks: &TopologyTasks,
) -> Result<Res03PrivateExecution, TopologyExecutionError> {
    let test_executable = prepare_res03_private_test_executable()?;
    let metrics = ScenarioMetrics::new();
    let fixture =
        ScenarioFixture::new_with_retention("p04-c05-t06-res03-artifact", false, metrics.clone())
            .map_err(fixture)?;
    let fixture_root = fixture.root().to_path_buf();
    let request_path = fixture.root().join("res03-request.json");
    let pre_path = fixture.root().join("res03-pre.json");
    let release_path = fixture.root().join("res03-release");
    let observation_path = fixture.root().join("res03-observation.json");
    let nonce = uuid::Uuid::now_v7().to_string();
    let program_token = format!("{admitted_program_token:?}");
    let request = json!({
        "schema": RES03_REQUEST_SCHEMA,
        "nonce": nonce,
        "case_id": "RES-03",
        "program_token": program_token,
        "operation": "coordinator_publish",
        "target": "P02",
        "result_class": "retryable backend failure",
        "interruption_classification": "lifecycle.planning_snapshot_proposed",
        "interruption_point": "before_commit"
    });
    fs::write(
        &request_path,
        serde_json::to_vec(&request)
            .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?,
    )
    .map_err(|error| TopologyExecutionError::Fixture(error.to_string()))?;

    let environment = [
        ("SURGEIST_RES03_REQUEST", request_path.as_os_str()),
        ("SURGEIST_RES03_PRE_ARTIFACT", pre_path.as_os_str()),
        ("SURGEIST_RES03_RELEASE", release_path.as_os_str()),
        ("SURGEIST_RES03_OBSERVATION", observation_path.as_os_str()),
    ];
    let arguments = [
        RES03_PRIVATE_TEST,
        "--exact",
        "--nocapture",
        "--test-threads=1",
    ];
    let mut process = TrackedTestProcess::spawn_executable(
        &test_executable,
        Path::new(env!("CARGO_MANIFEST_DIR")),
        &arguments,
        &environment,
        metrics,
    )
    .map_err(TopologyExecutionError::Fixture)?;
    wait_for_res03_artifact(&pre_path, &mut process)?;
    let pre_bytes =
        fs::read(&pre_path).map_err(|error| TopologyExecutionError::Fixture(error.to_string()))?;
    let prepared: Res03PreparedArtifact = serde_json::from_slice(&pre_bytes).map_err(|error| {
        TopologyExecutionError::Receipt(format!("RES-03 pre artifact: {error}"))
    })?;
    if prepared.schema != RES03_PRE_SCHEMA
        || prepared.nonce != nonce
        || prepared.case_id != "RES-03"
        || prepared.program_token != program_token
    {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 prepared artifact identity did not match the pending program".into(),
        ));
    }
    let pre_readback = captured_res03_readback(&prepared.pre_state.public, tasks)?;
    fs::write(&release_path, nonce.as_bytes())
        .map_err(|error| TopologyExecutionError::Fixture(error.to_string()))?;

    let (output, process_cleanup) = process
        .finish_with_timeout(RES03_EXECUTION_TIMEOUT)
        .map_err(|error| TopologyExecutionError::Fixture(error.to_string()))?;
    if !output.status.success() {
        return Err(TopologyExecutionError::Fixture(format!(
            "RES-03 private execution failed as {}\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let observation_bytes = fs::read(&observation_path).map_err(|error| {
        TopologyExecutionError::Receipt(format!(
            "RES-03 observation artifact was absent after private execution: {error}"
        ))
    })?;
    let artifact: Res03ObservationArtifact =
        serde_json::from_slice(&observation_bytes).map_err(|error| {
            TopologyExecutionError::Receipt(format!("RES-03 observation artifact: {error}"))
        })?;
    validate_res03_artifact_identity(&prepared, &artifact, &nonce, &program_token)?;

    let post_readback = captured_res03_readback(&artifact.post_state.public, tasks)?;
    let workspace = pre_readback.workspace.clone();
    let root = fixture.cleanup().map_err(TopologyExecutionError::Fixture)?;
    let retained_fixture = root.exists();
    let cleanup = CleanupReport {
        owner: "p04-c05-t06-res03".into(),
        workspace: workspace.clone(),
        spawned_processes: process_cleanup.live_processes,
        database_residue: usize::from(retained_fixture),
    };
    let result_class = match artifact.result_class.as_str() {
        "retryable backend failure" => PublicResultClass::RetryableBackendFailure,
        other => {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "RES-03 actual result class {other:?} is outside the closed driver result domain"
            )));
        }
    };
    let evidence = ObservationEvidence {
        execution_id: nonce.clone(),
        case_id: "RES-03".into(),
        program_token: admitted_program_token.clone(),
        workspace,
        client: CLIENT.into(),
        target: "P02".into(),
        result: CapturedTransportResult {
            operation_names: vec![artifact.operation.clone()],
            target: artifact.target.clone(),
            class: result_class,
        },
        pre_readback,
        post_readback,
        cleanup,
    };
    let cleanup = Res03ObservedCleanup {
        spawned_processes: process_cleanup.spawned_processes,
        live_processes: process_cleanup.live_processes,
        pending_reaper: process_cleanup.pending_reaper,
        retained_fixture: retained_fixture || fixture_root.exists(),
    };
    Ok(Res03PrivateExecution {
        prepared,
        artifact,
        nonce,
        program_token,
        evidence,
        cleanup,
    })
}

fn prepare_res03_private_test_executable() -> Result<PathBuf, TopologyExecutionError> {
    let metrics = ScenarioMetrics::new();
    let arguments = [
        "test",
        "--offline",
        "--locked",
        "--lib",
        "--no-run",
        "--message-format=json-render-diagnostics",
    ];
    let process = TrackedTestProcess::spawn(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        &arguments,
        &[],
        metrics,
    )
    .map_err(TopologyExecutionError::Fixture)?;
    let (output, cleanup) = process
        .finish_with_timeout(RES03_COLD_READINESS_TIMEOUT)
        .map_err(|error| TopologyExecutionError::Fixture(error.to_string()))?;
    if !output.status.success() {
        return Err(TopologyExecutionError::Fixture(format!(
            "RES-03 cold/offline readiness build failed as {}\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    if cleanup.live_processes != 0 || cleanup.pending_reaper {
        return Err(TopologyExecutionError::Fixture(format!(
            "RES-03 readiness build did not reap cleanly: {cleanup:?}"
        )));
    }

    output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .rev()
        .find_map(|message| {
            let is_test = message.pointer("/profile/test")?.as_bool()?;
            let is_library = message
                .pointer("/target/kind")?
                .as_array()?
                .iter()
                .any(|kind| kind.as_str() == Some("lib"));
            if message.get("reason")?.as_str()? != "compiler-artifact" || !is_test || !is_library
            {
                return None;
            }
            message
                .get("executable")?
                .as_str()
                .map(PathBuf::from)
        })
        .ok_or_else(|| {
            TopologyExecutionError::Fixture(format!(
                "RES-03 readiness build did not identify the exact lib-test executable; bounded stdout:\n{}\nbounded stderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ))
        })
}

fn wait_for_res03_artifact(
    path: &Path,
    process: &mut TrackedTestProcess,
) -> Result<(), TopologyExecutionError> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if path.is_file() {
            return Ok(());
        }
        if !process
            .is_running()
            .map_err(TopologyExecutionError::Fixture)?
        {
            return Err(TopologyExecutionError::MissingExecutionEvidence);
        }
        if Instant::now() >= deadline {
            return Err(TopologyExecutionError::MissingExecutionEvidence);
        }
        std::thread::park_timeout(Duration::from_millis(5));
    }
}

fn captured_res03_readback(
    public: &Value,
    tasks: &TopologyTasks,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    captured_readback_for_target(&json!({"structuredContent": public}), tasks, 0, "P02").map_err(
        |error| {
            TopologyExecutionError::PublicReadback(format!(
                "RES-03 private public readback failed normalization: {error:?}; public={public}"
            ))
        },
    )
}

fn validate_res03_program_pre_state(
    program: &ValidatedPublicProgram,
    oracle: &OracleDependencyGraph,
    tasks: &TopologyTasks,
    pre: &CapturedPublicReadback,
) -> Result<(), TopologyExecutionError> {
    use super::dependency_replanning_program::{
        BasisState, DescriptorActionState, DescriptorStage, ReviewLifecycleState,
        TaskLifecycleState, TaskReference,
    };
    let lifecycle = program.precondition_lifecycle();
    let task = |reference| match reference {
        TaskReference::One => Some(tasks.identities[0]),
        TaskReference::Two => Some(tasks.identities[1]),
        TaskReference::Three => Some(tasks.identities[2]),
        TaskReference::Four => Some(tasks.identities[3]),
        TaskReference::Unknown | TaskReference::ForeignOne | TaskReference::Cycle => None,
    };
    let expected_task_states = lifecycle
        .task_states
        .iter()
        .filter_map(|(reference, state)| {
            let state = match state {
                TaskLifecycleState::Pending => "pending",
                TaskLifecycleState::CheckedOut => "checked_out",
                TaskLifecycleState::Completed => "completed",
                TaskLifecycleState::Accepted => "accepted",
                TaskLifecycleState::Returned => "returned",
                TaskLifecycleState::Invalidated => "invalidated",
            };
            task(*reference).map(|task| (task, state.to_owned()))
        })
        .collect::<BTreeMap<_, _>>();
    let expected_review_states = lifecycle
        .review_states
        .iter()
        .filter_map(|(reference, state)| {
            let state = match state {
                ReviewLifecycleState::NotStarted => "not_started",
                ReviewLifecycleState::Pending => "pending",
                ReviewLifecycleState::CheckedOut => "checked_out",
                ReviewLifecycleState::Completed => "completed",
                ReviewLifecycleState::Accepted => "accepted",
                ReviewLifecycleState::Invalidated => "invalidated",
            };
            task(*reference).map(|task| (task, state.to_owned()))
        })
        .collect::<BTreeMap<_, _>>();
    let expected_reservations = lifecycle
        .reservations
        .iter()
        .filter_map(|reference| task(*reference))
        .collect::<BTreeSet<_>>();
    let expected_evidence = lifecycle
        .evidence
        .iter()
        .filter_map(|reference| task(*reference))
        .collect::<BTreeSet<_>>();
    if lifecycle.stage != DescriptorStage::Implementation
        || lifecycle.basis != BasisState::AcceptedOnly
        || lifecycle.action != DescriptorActionState::Reserved
        || pre.state.stage != "implementation"
        || pre.state.planning.candidate_snapshot.is_some()
        || pre.state.planning.interrupted_stage.is_some()
        || pre.state.task_lifecycle != expected_task_states
        || pre.state.immediate_review_lifecycle != expected_review_states
        || pre.state.reservations != expected_reservations
        || pre
            .state
            .evidence_digests
            .keys()
            .copied()
            .collect::<BTreeSet<_>>()
            != expected_evidence
        || pre.state.dependencies != *oracle.edges()
        || pre.state.eligible != oracle.eligible_tasks()
        || pre
            .state
            .assignments
            .get(&tasks.identities[0])
            .is_none_or(|assignment| assignment.state != "checked_out")
        || expected_review_states
            .values()
            .any(|state| state != "not_started")
        || expected_task_states
            .get(&tasks.identities[0])
            .is_none_or(|state| state != "checked_out")
    {
        return Err(TopologyExecutionError::Oracle(format!(
            "RES-03 actual private pre-state did not match the reviewed program/oracle: \
stage={} tasks={:?}/{expected_task_states:?} reviews={:?}/{expected_review_states:?} \
reservations={:?}/{expected_reservations:?} dependencies={:?}/{:?} eligible={:?}/{:?}",
            pre.state.stage,
            pre.state.task_lifecycle,
            pre.state.immediate_review_lifecycle,
            pre.state.reservations,
            pre.state.dependencies,
            oracle.edges(),
            pre.state.eligible,
            oracle.eligible_tasks()
        )));
    }
    Ok(())
}

fn validate_res03_artifact(
    prepared: &Res03PreparedArtifact,
    artifact: &Res03ObservationArtifact,
    nonce: &str,
    program_token: &str,
) -> Result<(), TopologyExecutionError> {
    validate_res03_artifact_identity(prepared, artifact, nonce, program_token)?;
    let retry_scope = artifact.retry_state.public.get("scope");
    if artifact.operation != "coordinator_publish"
        || artifact.target != "P02"
        || artifact.result_class != "retryable backend failure"
        || artifact.interruption_classification != "lifecycle.planning_snapshot_proposed"
        || artifact.interruption_point != "before_commit"
        || artifact.failure.operation != "coordinator_publish"
        || artifact.failure.target != "P02"
        || artifact.failure.code != "backend_error"
        || !artifact.failure.retryable
        || artifact.failure.path.is_some()
        || artifact.failure.expected_generation.is_some()
        || artifact.failure.observed_generation.is_some()
        || artifact.failure.interruption != "before_commit"
        || artifact.pre_state != prepared.pre_state
        || artifact.post_state != prepared.pre_state
        || artifact.retry_planning_event_delta != 1
        || artifact.retry_role_event_delta != 1
        || artifact.internal_fixture_exists_after_drop
        || retry_scope.and_then(|scope| scope.get("lifecycle_stage"))
            != Some(&Value::String("planning_review".into()))
        || retry_scope
            .and_then(|scope| scope.pointer("/planning/candidate"))
            .is_none_or(Value::is_null)
    {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 private execution artifact violated its prepared result/readback/retry contract"
                .into(),
        ));
    }
    Ok(())
}

fn validate_res03_artifact_identity(
    prepared: &Res03PreparedArtifact,
    artifact: &Res03ObservationArtifact,
    nonce: &str,
    program_token: &str,
) -> Result<(), TopologyExecutionError> {
    if prepared.schema != RES03_PRE_SCHEMA
        || prepared.nonce != nonce
        || prepared.case_id != "RES-03"
        || prepared.program_token != program_token
        || artifact.schema != RES03_OBSERVATION_SCHEMA
        || artifact.nonce != nonce
        || artifact.case_id != "RES-03"
        || artifact.program_token != program_token
    {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 private artifacts did not preserve the admitted control identity".into(),
        ));
    }
    Ok(())
}

fn prove_res03_artifact_tampering_is_rejected(
    prepared: &Res03PreparedArtifact,
    artifact: &Res03ObservationArtifact,
    nonce: &str,
    program_token: &str,
) -> Result<(), TopologyExecutionError> {
    if serde_json::from_slice::<Res03ObservationArtifact>(&[]).is_ok() {
        return Err(TopologyExecutionError::Receipt(
            "missing RES-03 artifact unexpectedly parsed".into(),
        ));
    }
    let mut mutations = Vec::new();
    let mut stale = artifact.clone();
    stale.nonce.push_str("-stale");
    mutations.push(stale);
    let mut program = artifact.clone();
    program.program_token.push_str("-tampered");
    mutations.push(program);
    let mut result = artifact.clone();
    result.failure.retryable = false;
    mutations.push(result);
    let mut readback = artifact.clone();
    readback.post_state.public = Value::Null;
    mutations.push(readback);
    let mut digest = artifact.clone();
    if let Some(value) = digest
        .post_state
        .public
        .pointer_mut("/scope/planning/accepted/snapshot_digest")
    {
        *value = Value::String("sha256:tampered".into());
    } else {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 public digest tamper path was absent".into(),
        ));
    }
    mutations.push(digest);
    let mut projection = artifact.clone();
    projection.post_state.planning_projection.push(0);
    mutations.push(projection);
    let mut event = artifact.clone();
    event.post_state.role_event_count = event.post_state.role_event_count.saturating_add(1);
    mutations.push(event);
    let mut retry = artifact.clone();
    retry.retry_planning_event_delta = 2;
    mutations.push(retry);
    let mut fixture = artifact.clone();
    fixture.internal_fixture_exists_after_drop = true;
    mutations.push(fixture);
    if mutations
        .iter()
        .any(|mutation| validate_res03_artifact(prepared, mutation, nonce, program_token).is_ok())
    {
        return Err(TopologyExecutionError::Receipt(
            "tampered RES-03 execution artifact received validation credit".into(),
        ));
    }
    Ok(())
}

fn execute_replanning_case(
    case: &LegacyCharacterizationCase,
    program: &ValidatedPublicProgram,
) -> Result<LegacyExecutionOutput, TopologyExecutionError> {
    let tasks = TopologyTasks::new();
    let oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    let expectation = PreparedObservationExpectation::current(case.expectation(), &oracle);
    let label = format!("p04-c05-t05-{}", case.id().as_str().to_lowercase());
    let schematic_bindings = schematic_bindings(program, &tasks, &label)?;
    let mut observation = LegacyObservationCapture::new();
    observation
        .prepare_deferred_relational(program, expectation, &schematic_bindings)
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!("replanning bind failed: {error:?}"))
        })?;
    let mut scenario = LifecycleScenario::new(&label, REPLANNING_RERUN).map_err(fixture)?;
    scenario
        .install_observation_phase_gate(observation.phase_gate())
        .map_err(fixture)?;
    establish_four_task_project(&mut scenario, "P01")?;

    let mode = replanning_execution_mode(program)?;
    let active_worker = (mode == ReplanningExecutionMode::RejectFrozenMutations)
        .then(|| reserve_replanning_worker(&mut scenario))
        .transpose()?;
    let result =
        prepare_and_execute_replanning_row(&mut scenario, &tasks, mode, active_worker.as_ref())?;

    let pre_status = result.pre_status.clone();
    let pre_readback = captured_readback(&pre_status, &tasks, 0)?;
    let bindings = captured_bindings(program, &pre_readback, &tasks, &label)?;
    let expected_post = predicted_replanning_post(mode, &pre_readback)?;
    let relations = BTreeSet::from([
        ObservationRelation::Workspace,
        ObservationRelation::AcceptedSnapshotId,
        ObservationRelation::AcceptedSnapshotDigest,
    ]);
    observation
        .bind_deferred_relational(
            &bindings,
            &oracle,
            pre_readback.clone(),
            expected_post.clone(),
            relations.clone(),
        )
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!("replanning materialize failed: {error:?}"))
        })?;

    let (transport_result, post_status) = result.execute(&mut scenario, &tasks)?;
    let post_readback = captured_readback(
        &post_status,
        &tasks,
        u64::from(mode == ReplanningExecutionMode::PublishCandidate),
    )?;
    assert_replanning_relations(mode, &pre_readback, &post_readback)?;
    observation
        .materialize_relational_post(post_readback.clone(), relations)
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!(
                "{error:?}; mode={mode:?}; expected={expected_post:?}; actual={post_readback:?}"
            ))
        })?;

    let repeated = scenario.status("P01").map_err(fixture)?;
    if repeated != post_status {
        return Err(TopologyExecutionError::PublicReadback(
            "replanning final status was not byte-stable".into(),
        ));
    }
    let workspace = bindings.text(CaptureSlot::Workspace).to_owned();
    let cleanup = scenario.finish_with_cleanup_report().map_err(fixture)?;
    let evidence = ObservationEvidence {
        execution_id: format!("stdio:{}:{workspace}", case.id().as_str()),
        case_id: case.id().as_str(),
        program_token: program.token(),
        workspace: workspace.clone(),
        client: CLIENT.into(),
        target: "P01".into(),
        result: transport_result,
        pre_readback,
        post_readback,
        cleanup: CleanupReport {
            owner: bindings.text(CaptureSlot::CleanupOwner).to_owned(),
            workspace,
            spawned_processes: cleanup.spawned_processes,
            database_residue: cleanup.database_residue,
        },
    };
    let output = observation
        .observe(evidence)
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
    Ok(output)
}

struct PreparedReplanningRow {
    mode: ReplanningExecutionMode,
    pre_status: Value,
    active_worker: Option<Action>,
    revisions: Option<Vec<String>>,
}

fn reserve_replanning_worker(
    scenario: &mut LifecycleScenario,
) -> Result<Action, TopologyExecutionError> {
    let worker = scenario.next("P01").map_err(fixture)?;
    require_action(
        &worker,
        "P01/I01/S01/C01/T01",
        "worker",
        "implement",
        "implementation",
    )?;
    scenario.prompt(&worker).map_err(fixture)?;
    Ok(worker)
}

fn prepare_and_execute_replanning_row(
    scenario: &mut LifecycleScenario,
    tasks: &TopologyTasks,
    mode: ReplanningExecutionMode,
    active_worker: Option<&Action>,
) -> Result<PreparedReplanningRow, TopologyExecutionError> {
    let mut revisions = None;
    match mode {
        ReplanningExecutionMode::PublishCandidate => {
            revisions = Some(prepare_replanning_revisions(
                scenario,
                "Replacement candidate objective.",
            )?);
        }
        ReplanningExecutionMode::RejectFrozenMutations => {
            let candidate = prepare_replanning_revisions(scenario, "Frozen candidate objective.")?;
            publish_planning_snapshot(scenario, &candidate)?;
        }
        ReplanningExecutionMode::RejectNestedCandidate => {
            let candidate = prepare_replanning_revisions(scenario, "Nested-candidate objective.")?;
            publish_planning_snapshot(scenario, &candidate)?;
            revisions = Some(candidate);
        }
    }
    let pre_status = scenario.status("P01").map_err(fixture)?;
    let _ = captured_readback(&pre_status, tasks, 0)?;
    Ok(PreparedReplanningRow {
        mode,
        pre_status,
        active_worker: active_worker.cloned(),
        revisions,
    })
}

impl PreparedReplanningRow {
    fn execute(
        self,
        scenario: &mut LifecycleScenario,
        tasks: &TopologyTasks,
    ) -> Result<(CapturedTransportResult, Value), TopologyExecutionError> {
        match self.mode {
            ReplanningExecutionMode::PublishCandidate => self.execute_rpl01(scenario),
            ReplanningExecutionMode::RejectFrozenMutations => self.execute_rpl02(scenario, tasks),
            ReplanningExecutionMode::RejectNestedCandidate => self.execute_rpl03(scenario),
        }
    }

    fn execute_rpl01(
        self,
        scenario: &mut LifecycleScenario,
    ) -> Result<(CapturedTransportResult, Value), TopologyExecutionError> {
        let revisions = self.revisions.ok_or_else(|| {
            TopologyExecutionError::Program("RPL-01 candidate revisions are absent".into())
        })?;
        let publish = publish_planning_snapshot_recorded(scenario, &revisions)?;
        PreparedTransportExpectation::success(PublicOperation::CoordinatorPublishPlanning, "P01")
            .observe_success(&publish)?;
        let published = scenario.status("P01").map_err(fixture)?;
        require_one_candidate_review(&published, "pending")?;
        let (next, review) = scenario.next_recorded("P01").map_err(fixture)?;
        require_action(&review, "P01", "reviewer", "review", "planning_review")?;
        let result = PreparedTransportExpectation::for_action(
            PublicOperation::CoordinatorNext,
            "P01",
            &review,
        )
        .observe_success(&next)?;
        Ok((result, scenario.status("P01").map_err(fixture)?))
    }

    fn execute_rpl02(
        self,
        scenario: &mut LifecycleScenario,
        tasks: &TopologyTasks,
    ) -> Result<(CapturedTransportResult, Value), TopologyExecutionError> {
        let active_worker = self.active_worker.as_ref().ok_or_else(|| {
            TopologyExecutionError::Program("RPL-02 active worker is absent".into())
        })?;
        let mut operation_names = Vec::new();
        let next = scenario
            .call_recorded("coordinator_next", json!({"path": tasks.paths[1]}))
            .map_err(fixture)?;
        observe_rpl02_rejection(
            scenario,
            &self.pre_status,
            "coordinator_next",
            &next,
            &mut operation_names,
        )?;
        let prompt = scenario
            .call_recorded(
                "worker_prompt",
                json!({"path": active_worker.path, "format": "json"}),
            )
            .map_err(fixture)?;
        observe_rpl02_rejection(
            scenario,
            &self.pre_status,
            "worker_prompt",
            &prompt,
            &mut operation_names,
        )?;
        let verify = scenario.verify_recorded(active_worker).map_err(fixture)?;
        observe_rpl02_rejection(
            scenario,
            &self.pre_status,
            "worker_verify",
            &verify,
            &mut operation_names,
        )?;
        let submit = scenario
            .submit_recorded(active_worker, "completed")
            .map_err(fixture)?;
        observe_rpl02_rejection(
            scenario,
            &self.pre_status,
            "worker_submit",
            &submit,
            &mut operation_names,
        )?;
        let correction = return_assignment_recorded(
            scenario,
            active_worker,
            "candidate freeze must reject correction",
        )?;
        observe_rpl02_rejection(
            scenario,
            &self.pre_status,
            "admin_correct",
            &correction,
            &mut operation_names,
        )?;
        let dependency_edit = apply_dependency_edit_direct(
            scenario,
            tasks,
            &[DependencyMutation {
                kind: DependencyMutationKind::Add,
                target: TaskReference::Two,
                prerequisite: TaskReference::One,
            }],
            Some(1),
            None,
        )?;
        observe_rpl02_rejection(
            scenario,
            &self.pre_status,
            "coordinator_update_dependencies",
            &dependency_edit,
            &mut operation_names,
        )?;
        Ok((
            CapturedTransportResult {
                operation_names,
                target: "P01".into(),
                class: PublicResultClass::CoordinationRejected,
            },
            scenario.status("P01").map_err(fixture)?,
        ))
    }

    fn execute_rpl03(
        self,
        scenario: &mut LifecycleScenario,
    ) -> Result<(CapturedTransportResult, Value), TopologyExecutionError> {
        let revisions = self.revisions.ok_or_else(|| {
            TopologyExecutionError::Program("RPL-03 nested revisions are absent".into())
        })?;
        let record = publish_planning_snapshot_recorded(scenario, &revisions)?;
        let result = PreparedFailureExpectation {
            operation: PublicOperation::CoordinatorPublishPlanning,
            target: "P01".into(),
            class: PublicResultClass::CoordinationRejected,
        }
        .observe(&record)?;
        Ok((result, scenario.status("P01").map_err(fixture)?))
    }
}

fn prepare_replanning_revisions(
    scenario: &mut LifecycleScenario,
    objective: &str,
) -> Result<Vec<String>, TopologyExecutionError> {
    let path = "P01/I01/S01/C01/T04";
    append_candidate_change(scenario, path, objective)?;
    scenario.publish_revision(path, 2).map_err(fixture)?;
    Ok(revision_paths("P01", 4, 1)
        .into_iter()
        .map(|revision| {
            if revision.starts_with(&format!("{path}/V")) {
                format!("{path}/V02")
            } else {
                revision
            }
        })
        .collect())
}

fn publish_planning_snapshot(
    scenario: &mut LifecycleScenario,
    revisions: &[String],
) -> Result<(), TopologyExecutionError> {
    scenario.publish_snapshot("P01", revisions).map_err(fixture)
}

fn publish_planning_snapshot_recorded(
    scenario: &mut LifecycleScenario,
    revisions: &[String],
) -> Result<ToolCallWireRecord, TopologyExecutionError> {
    scenario
        .call_recorded(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "planning_snapshot",
                    "path": "P01",
                    "revisions": revisions,
                }
            }),
        )
        .map_err(fixture)
}

fn return_assignment_recorded(
    scenario: &mut LifecycleScenario,
    action: &Action,
    reason: &str,
) -> Result<ToolCallWireRecord, TopologyExecutionError> {
    scenario
        .call_recorded(
            "admin_correct",
            json!({
                "correction": {
                    "operation": "return_assignment",
                    "path": action.path,
                    "generation": action.generation,
                    "context_digest": action.context_digest,
                    "reason": reason,
                }
            }),
        )
        .map_err(fixture)
}

fn observe_rpl02_rejection(
    scenario: &mut LifecycleScenario,
    expected_status: &Value,
    operation: &str,
    record: &ToolCallWireRecord,
    operation_names: &mut Vec<String>,
) -> Result<(), TopologyExecutionError> {
    let observed = captured_failure_result(record).map_err(|error| {
        TopologyExecutionError::PublicReadback(format!(
            "RPL-02 {operation} did not reject: {error:?}"
        ))
    })?;
    if observed.class != PublicResultClass::CoordinationRejected || observed.target != "P01" {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "RPL-02 {operation} expected coordination_rejected, observed {observed:?}"
        )));
    }
    operation_names.extend(observed.operation_names);
    let checkpoint = scenario.status("P01").map_err(fixture)?;
    if checkpoint != *expected_status {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "RPL-02 rejected {operation} changed full public state"
        )));
    }
    Ok(())
}

fn require_one_candidate_review(
    status: &Value,
    expected_state: &str,
) -> Result<(), TopologyExecutionError> {
    let scope = status.pointer("/structuredContent/scope").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("replanning status omitted scope".into())
    })?;
    let candidate_id = required_str(scope, "/planning/candidate/snapshot_id")?;
    let matches = required_array(scope, "/actions")?
        .iter()
        .filter(|action| {
            action.get("path").and_then(Value::as_str) == Some("P01")
                && action.get("role").and_then(Value::as_str) == Some("reviewer")
                && action.get("action").and_then(Value::as_str) == Some("review")
                && action.get("stage").and_then(Value::as_str) == Some("planning_review")
                && action.get("state").and_then(Value::as_str) == Some(expected_state)
                && action
                    .pointer("/selected_snapshot/snapshot_id")
                    .and_then(Value::as_str)
                    == Some(candidate_id)
        })
        .count();
    if matches != 1 {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "candidate basis {candidate_id} has {matches} {expected_state} planning-review actions"
        )));
    }
    Ok(())
}

fn predicted_replanning_post(
    mode: ReplanningExecutionMode,
    pre: &CapturedPublicReadback,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    let mut post = pre.clone();
    post.state.lifecycle_revision = u64::from(mode == ReplanningExecutionMode::PublishCandidate);
    match mode {
        ReplanningExecutionMode::PublishCandidate => {
            let generation = post
                .state
                .planning
                .review_assignment
                .as_ref()
                .map_or(1, |review| review.generation + 1);
            post.state.stage = "replanning_review".into();
            post.state.planning.candidate_snapshot_id = Some("relation:candidate-id".into());
            post.state.planning.candidate_snapshot = Some("relation:candidate-digest".into());
            post.state.planning.interrupted_stage = Some("implementation".into());
            post.state.planning.review_assignment = Some(predicted_planning_assignment(
                "reviewer",
                "review",
                "replanning_review",
                "checked_out",
                generation,
                "relation:candidate-id",
            ));
        }
        ReplanningExecutionMode::RejectFrozenMutations
        | ReplanningExecutionMode::RejectNestedCandidate => {}
    }
    Ok(post)
}

fn predicted_planning_assignment(
    role: &str,
    action: &str,
    stage: &str,
    state: &str,
    generation: u64,
    context_key: &str,
) -> CapturedAssignmentState {
    let checked_out = state == "checked_out";
    CapturedAssignmentState {
        assignment: checked_out.then(|| "relation:assignment-path".into()),
        generation,
        context_key: context_key.into(),
        context_digest: checked_out.then(|| "relation:assignment-context".into()),
        role: role.into(),
        action: action.into(),
        stage: stage.into(),
        state: state.into(),
        dependencies: Vec::new(),
        reservation_owner: checked_out.then(|| "relation:reservation-owner".into()),
        persisted_gate_digest: None,
    }
}

fn assert_replanning_relations(
    mode: ReplanningExecutionMode,
    pre: &CapturedPublicReadback,
    post: &CapturedPublicReadback,
) -> Result<(), TopologyExecutionError> {
    if post.state.planning.accepted_snapshot_id != pre.state.planning.accepted_snapshot_id
        || post.state.planning.accepted_snapshot != pre.state.planning.accepted_snapshot
        || post.state.allocation_cursor != pre.state.allocation_cursor
        || post.state.assignments != pre.state.assignments
        || post.state.dependencies != pre.state.dependencies
    {
        return Err(TopologyExecutionError::Oracle(
            "replanning changed accepted basis, allocation cursor, task assignments, or graph"
                .into(),
        ));
    }
    match mode {
        ReplanningExecutionMode::PublishCandidate => {
            let candidate_id = post
                .state
                .planning
                .candidate_snapshot_id
                .as_ref()
                .ok_or_else(|| TopologyExecutionError::Oracle("candidate id is absent".into()))?;
            let review = post
                .state
                .planning
                .review_assignment
                .as_ref()
                .ok_or_else(|| {
                    TopologyExecutionError::Oracle("candidate review is absent".into())
                })?;
            if &review.context_key != candidate_id {
                return Err(TopologyExecutionError::Oracle(
                    "planning review context key does not equal candidate snapshot id".into(),
                ));
            }
        }
        ReplanningExecutionMode::RejectFrozenMutations
        | ReplanningExecutionMode::RejectNestedCandidate => {
            if post != pre {
                return Err(TopologyExecutionError::Oracle(
                    "rejected replanning operation changed normalized state".into(),
                ));
            }
        }
    }
    Ok(())
}

struct InvalidTopologyCaseExecution {
    observation: Option<LegacyExecutionOutput>,
    operation_trace: Vec<String>,
    pre_document: InvalidDocumentKernelReadback,
    post_document: InvalidDocumentKernelReadback,
    document_unchanged: bool,
    foreign_project_unchanged: bool,
}

fn execute_invalid_topology_case_with_evidence(
    case: &LegacyCharacterizationCase,
    program: &ValidatedPublicProgram,
) -> Result<InvalidTopologyCaseExecution, TopologyExecutionError> {
    let tasks = TopologyTasks::new();
    let (mut oracle, oracle_expectation) =
        invalid_oracle_expectation(case.expectation(), program, &tasks)?;
    let pre_oracle = oracle.clone();
    if matches!(
        dependency_shape(program),
        Some(
            DependencyRequestShape::DuplicateAdd
                | DependencyRequestShape::RepeatedAdd
                | DependencyRequestShape::AbsentRemove
        )
    ) {
        for request in program.requests() {
            if let PublicRequestShape::DependencyEdit(edit) = request {
                let edits = edit
                    .edits
                    .iter()
                    .map(|mutation| oracle_edit_for_any(&tasks, *mutation))
                    .collect::<Result<Vec<_>, _>>()?;
                oracle
                    .apply_proposed_batch(&edits)
                    .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
            }
        }
    }
    if oracle.edges() != oracle_expectation.expected_edges()
        || oracle.eligible_tasks() != oracle_expectation.expected_eligible()
    {
        return Err(TopologyExecutionError::Oracle(
            "invalid-topology oracle diverged before transport".into(),
        ));
    }

    let label = format!("p04-c05-t04-{}", case.id().as_str().to_lowercase());
    let schematic_bindings = schematic_bindings(program, &tasks, &label)?;
    let mut observation = LegacyObservationCapture::new();
    observation
        .prepare_deferred_exact(program, oracle_expectation, &schematic_bindings)
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
    let mut scenario = LifecycleScenario::new(&label, INVALID_RERUN).map_err(fixture)?;
    scenario
        .install_observation_phase_gate(observation.phase_gate())
        .map_err(fixture)?;
    establish_four_task_project(&mut scenario, "P01")?;
    if has_dependency_shape(program, DependencyRequestShape::CrossProject) {
        establish_four_task_project(&mut scenario, "P02")?;
    }
    for mutation in invalid_precondition_edits(program) {
        apply_dependency_edit_direct(&mut scenario, &tasks, &[mutation], None, None)?;
    }
    match dependency_shape(program) {
        Some(DependencyRequestShape::IneligibleTarget) => {
            let case_id = case.id().as_str();
            accept_public_task(&mut scenario, &case_id)?;
            accept_public_task(&mut scenario, &case_id)?;
        }
        Some(DependencyRequestShape::CandidateFrozen) => {
            let worker = scenario.next("P01").map_err(fixture)?;
            scenario.prompt(&worker).map_err(fixture)?;
            publish_replacement_candidate(&mut scenario)?;
        }
        _ => {}
    }

    let trace_start = scenario.tool_call_sequence().len();
    let pre_status = scenario.status("P01").map_err(fixture)?;
    let pre_readback = captured_readback(&pre_status, &tasks, 0)?;
    let bindings = captured_bindings(program, &pre_readback, &tasks, &label)?;
    let mut expected_post = pre_readback.clone();
    expected_post.state.dependencies = oracle.edges().clone();
    expected_post.state.eligible = oracle.eligible_tasks();
    for task in tasks.identities {
        let dependencies = oracle
            .dependencies(task)
            .ok_or_else(|| TopologyExecutionError::Oracle("expected task disappeared".into()))?
            .into_iter()
            .map(|dependency| tasks.path(dependency).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?;
        expected_post
            .state
            .assignments
            .get_mut(&task)
            .ok_or_else(|| {
                TopologyExecutionError::Oracle("expected assignment disappeared".into())
            })?
            .dependencies = dependencies;
    }
    if has_dependency_shape(program, DependencyRequestShape::DuplicateAdd) {
        expected_post.state.lifecycle_revision = 1;
    }
    observation
        .bind_deferred_exact(
            &bindings,
            &pre_oracle,
            pre_readback.clone(),
            expected_post.clone(),
        )
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;

    let target_path = invalid_target_path(program, &tasks)?;
    let pre_document = read_invalid_topology_document(&mut scenario, &target_path)?;
    let foreign_pre = if has_dependency_shape(program, DependencyRequestShape::CrossProject) {
        Some(scenario.status("P02").map_err(fixture)?)
    } else {
        None
    };
    let record = execute_invalid_edit(&mut scenario, program, &tasks, &pre_readback)?;
    let result = captured_actual_transport_result(&record)?;
    let post_status = scenario.status("P01").map_err(fixture)?;
    let post_readback =
        captured_readback(&post_status, &tasks, expected_post.state.lifecycle_revision)?;
    let repeated_status = scenario.status("P01").map_err(fixture)?;
    if repeated_status != post_status {
        return Err(TopologyExecutionError::PublicReadback(
            "repeated invalid-topology status was not byte-stable".into(),
        ));
    }
    let post_document = read_invalid_topology_document(&mut scenario, &target_path)?;
    let document_unchanged = post_document == pre_document;
    if !document_unchanged {
        return Err(TopologyExecutionError::PublicReadback(
            "invalid topology edit changed its document".into(),
        ));
    }
    let mut foreign_project_unchanged = true;
    if let Some(foreign_pre) = foreign_pre {
        let foreign_post = scenario.status("P02").map_err(fixture)?;
        foreign_project_unchanged = foreign_post == foreign_pre;
        if !foreign_project_unchanged {
            return Err(TopologyExecutionError::PublicReadback(
                "cross-project rejection changed the foreign project".into(),
            ));
        }
    }
    let operation_trace = scenario.tool_call_sequence()[trace_start..].to_vec();
    let workspace = bindings.text(CaptureSlot::Workspace).to_owned();
    let cleanup = scenario.finish_with_cleanup_report().map_err(fixture)?;
    let cleanup = CleanupReport {
        owner: bindings.text(CaptureSlot::CleanupOwner).to_owned(),
        workspace: workspace.clone(),
        spawned_processes: cleanup.spawned_processes,
        database_residue: cleanup.database_residue,
    };
    let evidence = ObservationEvidence {
        execution_id: format!("stdio:{}:{workspace}", case.id().as_str()),
        case_id: case.id().as_str(),
        program_token: program.token(),
        workspace: workspace.clone(),
        client: CLIENT.into(),
        target: "P01".into(),
        result: result.clone(),
        pre_readback: pre_readback.clone(),
        post_readback: post_readback.clone(),
        cleanup: cleanup.clone(),
    };
    let output = observation
        .observe(evidence)
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
    Ok(InvalidTopologyCaseExecution {
        observation: Some(output),
        operation_trace,
        pre_document,
        post_document,
        document_unchanged,
        foreign_project_unchanged,
    })
}

impl<'a> TopologyCaseExecution<'a> {
    fn start(
        case: &'a ProductProgramDefinition,
        program: &'a ValidatedPublicProgram,
    ) -> Result<Self, TopologyExecutionError> {
        let label = format!("p04-c05-t03-{}", case.id().as_str().to_lowercase());
        let tasks = TopologyTasks::new();
        let mut oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        let authored_oracle = oracle.clone();
        if has_dependency_shape(program, DependencyRequestShape::RemoveSingle) {
            let seed = DependencyEdit::add(
                CoordinationIdentity::Task(tasks.identities[1]),
                CoordinationIdentity::Task(tasks.identities[0]),
            );
            oracle
                .validate_proposed_batch(std::slice::from_ref(&seed))
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
            oracle
                .apply_proposed_batch(&[seed])
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        }
        let pre_oracle = oracle.clone();
        let final_oracle = predicted_final_oracle(program, &tasks, &pre_oracle)?;
        let (selected_tasks, accepted_count) =
            predicted_selected_tasks(program, &tasks, &pre_oracle)?;
        let mut observation_intent = LegacyTopologyObservationIntent::prepare(
            case,
            program,
            &final_oracle,
            &selected_tasks,
            accepted_count,
        )?;
        let schematic_bindings = schematic_bindings(program, &tasks, &label)?;
        let deterministic_pre_schema = independently_expected_pre_readback(
            &tasks,
            &pre_oracle,
            &schematic_bindings,
            "relation:git-head",
            "relation:git-status",
        );
        let deterministic_post_schema = independently_expected_post_schema(
            program,
            &tasks,
            &deterministic_pre_schema,
            &final_oracle,
            &selected_tasks,
            accepted_count,
        )?;
        let oracle_expectation =
            PreparedObservationExpectation::successful(case.id(), &final_oracle);
        observation_intent.install_schematic_observation(
            program,
            &pre_oracle,
            oracle_expectation,
            &schematic_bindings,
            deterministic_pre_schema,
            deterministic_post_schema,
        )?;
        let mut transport = ClosureGatedTopologyTransport::default();
        let mut scenario = LifecycleScenario::new(&label, RERUN).map_err(fixture)?;
        scenario
            .install_observation_phase_gate(observation_intent.observation.phase_gate())
            .map_err(fixture)?;
        let author = scenario
            .start("P01", &format!("{} topology fixture", case.id().as_str()))
            .map_err(fixture)?;
        author_four_task_project(&mut scenario).map_err(fixture)?;
        scenario.submit(&author, "completed").map_err(fixture)?;
        scenario.submit(&author, "accepted").map_err(fixture)?;
        let planning_review = scenario.next("P01").map_err(fixture)?;
        require_action(
            &planning_review,
            "P01",
            "reviewer",
            "review",
            "planning_review",
        )?;
        scenario.prompt(&planning_review).map_err(fixture)?;
        scenario
            .submit(&planning_review, "completed")
            .map_err(fixture)?;
        scenario
            .submit(&planning_review, "accepted")
            .map_err(fixture)?;

        let status_expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let initial_status_record = transport.record(
            &observation_intent,
            PublicOperation::CoordinatorStatus,
            || scenario.status_recorded("P01"),
        )?;
        status_expectation.observe_success(&initial_status_record)?;
        let initial_status = recorded_success_payload(&initial_status_record)?.clone();
        let initial_readback = captured_topology_readback(&initial_status, &tasks, 0)?;
        let bindings = captured_bindings(program, &initial_readback, &tasks, &label)?;
        observation_intent.bind_initial_status(&initial_readback)?;
        let authored_expected = independently_expected_pre_readback(
            &tasks,
            &authored_oracle,
            &bindings,
            &initial_readback.state.git_evidence.repository_head,
            &initial_readback.state.git_evidence.status_digest,
        );
        if initial_readback != authored_expected {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "initial public status did not match independently derived authored state: expected={authored_expected:?} observed={initial_readback:?}"
            )));
        }
        let expected_pre_readback = independently_expected_pre_readback(
            &tasks,
            &pre_oracle,
            &bindings,
            &initial_readback.state.git_evidence.repository_head,
            &initial_readback.state.git_evidence.status_digest,
        );
        observation_intent.bind_observation_pre(&bindings, expected_pre_readback.clone())?;
        let pre_readback = if has_dependency_shape(program, DependencyRequestShape::RemoveSingle) {
            apply_public_edits(
                &mut transport,
                &observation_intent,
                &mut scenario,
                &tasks,
                &[DependencyMutation {
                    kind: DependencyMutationKind::Add,
                    target: TaskReference::Two,
                    prerequisite: TaskReference::One,
                }],
            )?;
            let seeded_status_record = transport.record(
                &observation_intent,
                PublicOperation::CoordinatorStatus,
                || scenario.status_recorded("P01"),
            )?;
            status_expectation.observe_success(&seeded_status_record)?;
            let seeded_status = recorded_success_payload(&seeded_status_record)?;
            let seeded = captured_topology_readback(seeded_status, &tasks, 0)?;
            observation_intent.verify_readback_relations(&seeded, seeded_status, &tasks)?;
            if seeded != expected_pre_readback {
                return Err(TopologyExecutionError::PublicReadback(
                    "TOP-07 public seed did not produce its predeclared observation pre-state"
                        .into(),
                ));
            }
            seeded
        } else {
            initial_readback
        };
        Ok(Self {
            case,
            program,
            scenario,
            tasks,
            pre_oracle,
            oracle,
            bindings,
            expected_readback: expected_pre_readback,
            pre_readback,
            reserved: BTreeSet::new(),
            final_oracle,
            last_transport_result: None,
            lifecycle_revision: 0,
            observation_intent,
            transport,
            edit_checkpoints: 0,
        })
    }

    fn execute_with_transport_trace(
        mut self,
    ) -> Result<(LegacyExecutionOutput, Vec<String>), TopologyExecutionError> {
        let requests = self.program.requests().collect::<Vec<_>>();
        for request in requests {
            if let PublicRequestShape::DependencyEdit(edit) = request {
                for emitted in emitted_edit_calls(&edit.edits)? {
                    let oracle_edits = emitted
                        .iter()
                        .map(|mutation| self.oracle_edit(*mutation))
                        .collect::<Result<Vec<_>, _>>()?;
                    self.oracle
                        .apply_proposed_batch(&oracle_edits)
                        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
                    self.prepare_state_changing_checkpoint("implementation")?;
                    let target = emitted[0].target;
                    let target_identity = self.tasks.identity(target)?;
                    let generation = self
                        .expected_readback
                        .state
                        .assignments
                        .get(&target_identity)
                        .ok_or_else(|| {
                            TopologyExecutionError::Oracle(
                                "expected edit assignment disappeared".into(),
                            )
                        })?
                        .generation;
                    self.last_transport_result = Some(apply_public_edit_call(
                        &mut self.transport,
                        &self.observation_intent,
                        &mut self.scenario,
                        &self.tasks,
                        &emitted,
                        generation,
                    )?);
                    self.edit_checkpoints += 1;
                    self.checkpoint("dependency edit")?;
                }
            }
        }

        let accepted_count = topology_acceptance_count(self.program)?;
        if accepted_count == 0 {
            self.reserve_expected_implementation()?;
        } else {
            for _ in 0..accepted_count {
                self.accept_next_task()?;
            }
        }

        self.prepare_expected_checkpoint("implementation")?;
        if self.oracle != self.final_oracle {
            return Err(TopologyExecutionError::Oracle(
                "executed topology oracle diverged from its pre-transport final expectation".into(),
            ));
        }
        let final_expected = self.expected_readback.clone();
        let observed_post = self.checkpoint("final prepared topology")?;
        if self.pre_readback.state.dependencies != *self.pre_oracle.edges()
            || self.pre_readback.state.eligible != self.pre_oracle.eligible_tasks()
        {
            return Err(TopologyExecutionError::Oracle(format!(
                "observation pre-state edges={:?} eligible={:?} no longer match edges={:?} eligible={:?}",
                self.pre_readback.state.dependencies,
                self.pre_readback.state.eligible,
                self.pre_oracle.edges(),
                self.pre_oracle.eligible_tasks()
            )));
        }
        let status_expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let repeated_status_record = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorStatus,
            || self.scenario.status_recorded("P01"),
        )?;
        status_expectation.observe_success(&repeated_status_record)?;
        let repeated_status = recorded_success_payload(&repeated_status_record)?;
        let repeated_post =
            captured_topology_readback(repeated_status, &self.tasks, self.lifecycle_revision)?;
        if repeated_post != final_expected {
            return Err(TopologyExecutionError::PublicReadback(
                "repeated final normalized public status was not byte-stable".into(),
            ));
        }
        self.observation_intent.require_bound_relations()?;
        let bound_relations = self.observation_intent.bound_relation_names();
        self.observation_intent
            .observation
            .materialize_relational_post(final_expected.clone(), bound_relations)
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
        let workspace = self.bindings.text(CaptureSlot::Workspace).to_owned();
        let execution_id = format!("stdio:{}:{workspace}", self.case.id().as_str());
        let result = self
            .last_transport_result
            .clone()
            .ok_or(TopologyExecutionError::MissingExecutionEvidence)?;
        let cleanup = self
            .scenario
            .finish_with_cleanup_report()
            .map_err(fixture)?;
        let evidence = ObservationEvidence {
            execution_id,
            case_id: self.case.id().as_str(),
            program_token: self.program.token(),
            workspace: workspace.clone(),
            client: CLIENT.into(),
            target: "P01".into(),
            result,
            pre_readback: self.pre_readback.clone(),
            post_readback: observed_post.clone(),
            cleanup: CleanupReport {
                owner: self.bindings.text(CaptureSlot::CleanupOwner).to_owned(),
                workspace,
                spawned_processes: cleanup.spawned_processes,
                database_residue: cleanup.database_residue,
            },
        };
        let observation = self
            .observation_intent
            .observation
            .observe(evidence)
            .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
        self.observation_intent
            .confirm_observation(&observation, &self.oracle)?;
        let transport_trace = self
            .transport
            .sequence
            .iter()
            .map(|operation| (*operation).to_owned())
            .collect();
        Ok((observation, transport_trace))
    }

    fn oracle_edit(
        &self,
        mutation: DependencyMutation,
    ) -> Result<DependencyEdit, TopologyExecutionError> {
        let target = CoordinationIdentity::Task(self.tasks.identity(mutation.target)?);
        let prerequisite = CoordinationIdentity::Task(self.tasks.identity(mutation.prerequisite)?);
        Ok(match mutation.kind {
            DependencyMutationKind::Add => DependencyEdit::add(target, prerequisite),
            DependencyMutationKind::Remove => DependencyEdit::remove(target, prerequisite),
        })
    }

    fn checkpoint(
        &mut self,
        label: &str,
    ) -> Result<CapturedPublicReadback, TopologyExecutionError> {
        let expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let status_record = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorStatus,
            || self.scenario.status_recorded("P01"),
        )?;
        expectation.observe_success(&status_record)?;
        let status = recorded_success_payload(&status_record)?.clone();
        let readback = captured_topology_readback(&status, &self.tasks, self.lifecycle_revision)?;
        self.observation_intent
            .verify_readback_relations(&readback, &status, &self.tasks)?;
        if readback != self.expected_readback {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{label} did not match the full expectation prepared before transport: expected={:?} observed={readback:?}",
                self.expected_readback
            )));
        }
        Ok(readback)
    }

    fn prepare_expected_checkpoint(&mut self, stage: &str) -> Result<(), TopologyExecutionError> {
        synchronize_expected_readback(
            &mut self.expected_readback,
            &self.tasks,
            &self.oracle,
            &self.reserved,
            stage,
        )
    }

    fn prepare_state_changing_checkpoint(
        &mut self,
        stage: &str,
    ) -> Result<(), TopologyExecutionError> {
        self.lifecycle_revision = self
            .lifecycle_revision
            .checked_add(1)
            .ok_or_else(|| TopologyExecutionError::Oracle("lifecycle revision overflow".into()))?;
        self.prepare_expected_checkpoint(stage)?;
        self.expected_readback.state.lifecycle_revision = self.lifecycle_revision;
        Ok(())
    }

    fn reserve_expected_implementation(&mut self) -> Result<Action, TopologyExecutionError> {
        let expected = self
            .oracle
            .eligible_tasks()
            .into_iter()
            .next()
            .ok_or_else(|| TopologyExecutionError::Oracle("no eligible task".into()))?;
        let expected_path = self.tasks.path(expected)?.to_owned();
        self.reserved.insert(expected);
        self.prepare_state_changing_checkpoint("implementation")?;
        let expectation = PreparedTransportExpectation {
            path: Some(expected_path.clone()),
            generation: self
                .expected_readback
                .state
                .assignments
                .get(&expected)
                .map(|assignment| assignment.generation),
            role: Some("worker".into()),
            action: Some("implement".into()),
            stage: Some("implementation".into()),
            ..PreparedTransportExpectation::success(PublicOperation::CoordinatorNext, "P01")
        };
        let (response_record, action) = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorNext,
            || self.scenario.next_recorded("P01"),
        )?;
        let response = recorded_success_payload(&response_record)?;
        if action.path != expected_path {
            return Err(TopologyExecutionError::Selection {
                expected: expected_path,
                observed: action.path,
            });
        }
        require_action(
            &action,
            &action.path,
            "worker",
            "implement",
            "implementation",
        )?;
        self.last_transport_result = Some(captured_action_result(
            &expectation,
            &response_record,
            &action,
        )?);
        self.bind_assignment_evidence(expected, &action, response)?;
        self.checkpoint("numeric implementation selection")?;
        Ok(action)
    }

    fn accept_next_task(&mut self) -> Result<(), TopologyExecutionError> {
        let worker = self.reserve_expected_implementation()?;
        let task = self.tasks.identity_for_path(&worker.path).ok_or_else(|| {
            TopologyExecutionError::Selection {
                expected: "known numeric task".into(),
                observed: worker.path.clone(),
            }
        })?;
        let prompt_expectation = PreparedTransportExpectation::for_action(
            PublicOperation::CoordinatorPrompt,
            "P01",
            &worker,
        );
        let prompt = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorPrompt,
            || self.scenario.prompt_recorded(&worker),
        )?;
        captured_success_result(&prompt_expectation, &prompt)?;
        self.checkpoint("worker prompt leaves full status unchanged")?;
        let task_name = worker.path.rsplit('/').next().unwrap_or("task");
        let relative = Path::new("tests")
            .join("conformance-fixture")
            .join(format!("{}-{task_name}.txt", self.case.id().as_str()));
        let implementation_commit = self
            .scenario
            .commit_implementation(
                &relative,
                &format!("{} implementation\n", self.case.id().as_str()),
                &format!("implement {} {task_name}", self.case.id().as_str()),
            )
            .map_err(fixture)?;
        self.prepare_state_changing_checkpoint("implementation")?;
        let verify_expectation = PreparedTransportExpectation::for_verification("P01", &worker);
        let verification_record = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorVerify,
            || self.scenario.verify_recorded(&worker),
        )?;
        captured_success_result(&verify_expectation, &verification_record)?;
        let verification = recorded_success_payload(&verification_record)?;
        self.bind_verification_evidence(task, verification, &implementation_commit)?;
        self.checkpoint("worker verification persists exact public gate")?;
        self.bind_committed_git_evidence(task, &implementation_commit)?;
        self.oracle
            .accept_implementation(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.reserved.remove(&task);
        self.prepare_state_changing_checkpoint("implementation")?;
        let completion_expectation = PreparedTransportExpectation::for_submission("P01", &worker);
        let completion = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorSubmit,
            || self.scenario.submit_recorded(&worker, "completed"),
        )?;
        self.last_transport_result = Some(captured_success_result(
            &completion_expectation,
            &completion,
        )?);
        self.checkpoint("implementation completed before immediate review")?;

        self.prepare_expected_review_checkpoint(task, "checked_out", true)?;
        let review_expectation = PreparedTransportExpectation {
            path: Some(worker.path.clone()),
            generation: Some(worker.generation),
            role: Some("reviewer".into()),
            action: Some("review".into()),
            stage: Some("task_review".into()),
            ..PreparedTransportExpectation::success(PublicOperation::CoordinatorNext, "P01")
        };
        let (review_response, review) = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorNext,
            || self.scenario.next_recorded("P01"),
        )?;
        require_action(&review, &worker.path, "reviewer", "review", "task_review")?;
        self.last_transport_result = Some(captured_action_result(
            &review_expectation,
            &review_response,
            &review,
        )?);
        self.checkpoint("immediate review selection")?;
        let prompt_expectation = PreparedTransportExpectation::for_action(
            PublicOperation::CoordinatorPrompt,
            "P01",
            &review,
        );
        let prompt = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorPrompt,
            || self.scenario.prompt_recorded(&review),
        )?;
        captured_success_result(&prompt_expectation, &prompt)?;
        self.checkpoint("review prompt leaves full status unchanged")?;
        self.prepare_expected_review_checkpoint(task, "checked_out", true)?;
        let verify_expectation = PreparedTransportExpectation::for_verification("P01", &review);
        let verification = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorVerify,
            || self.scenario.verify_recorded(&review),
        )?;
        captured_success_result(&verify_expectation, &verification)?;
        self.checkpoint("review verification preserves full checked-out status")?;
        self.prepare_expected_review_checkpoint(task, "completed", true)?;
        let before_acceptance = self.oracle.eligible_tasks();
        let review_completion_expectation =
            PreparedTransportExpectation::for_submission("P01", &review);
        let review_completion = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorSubmit,
            || self.scenario.submit_recorded(&review, "completed"),
        )?;
        self.last_transport_result = Some(captured_success_result(
            &review_completion_expectation,
            &review_completion,
        )?);
        let completed_review = self.checkpoint("immediate review completed but not accepted")?;
        if completed_review
            .state
            .immediate_review_lifecycle
            .get(&task)
            .map(String::as_str)
            != Some("completed")
        {
            return Err(TopologyExecutionError::PublicReadback(
                "recorded successful completion did not leave the current review completed".into(),
            ));
        }
        if self.oracle.eligible_tasks() != before_acceptance {
            return Err(TopologyExecutionError::Oracle(
                "completed review changed dependency readiness before acceptance".into(),
            ));
        }
        self.oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.prepare_state_changing_checkpoint("implementation")?;
        let review_acceptance_expectation =
            PreparedTransportExpectation::for_submission("P01", &review);
        let review_acceptance = self.transport.record(
            &self.observation_intent,
            PublicOperation::CoordinatorSubmit,
            || self.scenario.submit_recorded(&review, "accepted"),
        )?;
        self.last_transport_result = Some(captured_success_result(
            &review_acceptance_expectation,
            &review_acceptance,
        )?);
        self.checkpoint("accepted immediate review releases dependents")?;
        Ok(())
    }

    fn bind_assignment_evidence(
        &mut self,
        task: TaskIdentity,
        action: &Action,
        response: &Value,
    ) -> Result<(), TopologyExecutionError> {
        let reservation_root =
            required_str(response, "/structuredContent/repository/worktree_root")?;
        self.observation_intent.bind_capture(
            ObservationRelation::AssignmentPath(task),
            IntentCaptureSource::Public(PublicOperation::CoordinatorNext),
            &action.path,
        )?;
        self.observation_intent.bind_capture(
            ObservationRelation::AssignmentContext(task),
            IntentCaptureSource::Public(PublicOperation::CoordinatorNext),
            &action.context_digest,
        )?;
        self.observation_intent.bind_capture(
            ObservationRelation::ReservationRoot(task),
            IntentCaptureSource::Public(PublicOperation::CoordinatorNext),
            reservation_root,
        )?;
        let assignment = self
            .expected_readback
            .state
            .assignments
            .get_mut(&task)
            .ok_or_else(|| {
                TopologyExecutionError::Oracle("expected assignment disappeared".into())
            })?;
        assignment.assignment = Some(self.tasks.path(task)?.to_owned());
        assignment.context_digest = Some(action.context_digest.clone());
        assignment.reservation_owner = Some(reservation_root.to_owned());
        Ok(())
    }

    fn bind_verification_evidence(
        &mut self,
        task: TaskIdentity,
        response: &Value,
        implementation_commit: &str,
    ) -> Result<(), TopologyExecutionError> {
        let bundle_digest = required_str(response, "/structuredContent/bundle_digest")?.to_owned();
        self.observation_intent.bind_capture(
            ObservationRelation::GateBundle(task),
            IntentCaptureSource::Public(PublicOperation::CoordinatorVerify),
            &bundle_digest,
        )?;
        let assignment = self
            .expected_readback
            .state
            .assignments
            .get_mut(&task)
            .ok_or_else(|| {
                TopologyExecutionError::Oracle("expected assignment disappeared".into())
            })?;
        assignment.persisted_gate_digest = Some(bundle_digest.clone());
        self.expected_readback
            .state
            .evidence_digests
            .insert(task, bundle_digest);
        if implementation_commit.is_empty() {
            return Err(TopologyExecutionError::PublicReadback(
                "verification followed an empty implementation commit".into(),
            ));
        }
        Ok(())
    }

    fn bind_committed_git_evidence(
        &mut self,
        task: TaskIdentity,
        implementation_commit: &str,
    ) -> Result<(), TopologyExecutionError> {
        self.observation_intent.bind_capture(
            ObservationRelation::GitCommit(task),
            IntentCaptureSource::FixtureCommit,
            implementation_commit,
        )?;
        self.expected_readback.state.git_evidence.repository_head = implementation_commit.into();
        self.expected_readback
            .state
            .git_evidence
            .commits
            .push(implementation_commit.into());
        self.expected_readback
            .state
            .git_evidence
            .spans
            .push(implementation_commit.into());
        Ok(())
    }

    fn prepare_expected_review_checkpoint(
        &mut self,
        task: TaskIdentity,
        state: &str,
        advances_revision: bool,
    ) -> Result<(), TopologyExecutionError> {
        if advances_revision {
            self.prepare_state_changing_checkpoint("implementation")?;
        } else {
            self.prepare_expected_checkpoint("implementation")?;
        }
        self.expected_readback
            .state
            .immediate_review_lifecycle
            .insert(task, state.to_owned());
        Ok(())
    }
}

fn predicted_final_oracle(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    pre_oracle: &OracleDependencyGraph,
) -> Result<OracleDependencyGraph, TopologyExecutionError> {
    let mut oracle = pre_oracle.clone();
    for request in program.requests() {
        if let PublicRequestShape::DependencyEdit(edit) = request {
            let edits = edit
                .edits
                .iter()
                .map(|mutation| oracle_edit_for(tasks, *mutation))
                .collect::<Result<Vec<_>, _>>()?;
            oracle
                .apply_proposed_batch(&edits)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        }
    }
    let accepted = topology_acceptance_count(program)?;
    for _ in 0..accepted {
        let task =
            oracle.eligible_tasks().into_iter().next().ok_or_else(|| {
                TopologyExecutionError::Oracle("no predicted eligible task".into())
            })?;
        oracle
            .accept_implementation(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    }
    Ok(oracle)
}

fn predicted_selected_tasks(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    pre_oracle: &OracleDependencyGraph,
) -> Result<(Vec<TaskIdentity>, usize), TopologyExecutionError> {
    let mut oracle = pre_oracle.clone();
    for request in program.requests() {
        if let PublicRequestShape::DependencyEdit(edit) = request {
            for emitted in emitted_edit_calls(&edit.edits)? {
                let edits = emitted
                    .into_iter()
                    .map(|mutation| oracle_edit_for(tasks, mutation))
                    .collect::<Result<Vec<_>, _>>()?;
                oracle
                    .apply_proposed_batch(&edits)
                    .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
            }
        }
    }
    let accepted_count = topology_acceptance_count(program)?;
    let selection_count = accepted_count.max(1);
    let mut selected = Vec::with_capacity(selection_count);
    for ordinal in 0..selection_count {
        let task =
            oracle.eligible_tasks().into_iter().next().ok_or_else(|| {
                TopologyExecutionError::Oracle("no predicted eligible task".into())
            })?;
        selected.push(task);
        if ordinal < accepted_count {
            oracle
                .accept_implementation(task)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
            oracle
                .accept_immediate_review(task)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        }
    }
    Ok((selected, accepted_count))
}

fn independently_expected_pre_readback(
    tasks: &TopologyTasks,
    oracle: &OracleDependencyGraph,
    bindings: &CapturedBindings,
    repository_head: &str,
    status_digest: &str,
) -> CapturedPublicReadback {
    let accepted_snapshot_id = bindings.text(CaptureSlot::ContextKey).to_owned();
    let accepted_snapshot = bindings.text(CaptureSlot::AcceptedSnapshot).to_owned();
    let task_paths = tasks
        .identities
        .into_iter()
        .zip(tasks.paths.iter().cloned())
        .collect::<BTreeMap<_, _>>();
    let task_lifecycle = tasks
        .identities
        .into_iter()
        .map(|task| (task, "pending".to_owned()))
        .collect();
    let immediate_review_lifecycle = tasks
        .identities
        .into_iter()
        .map(|task| (task, "not_started".to_owned()))
        .collect();
    let assignments = tasks
        .identities
        .into_iter()
        .map(|task| {
            let dependencies = oracle
                .dependencies(task)
                .expect("fixed topology member")
                .into_iter()
                .map(|dependency| {
                    tasks
                        .path(dependency)
                        .expect("fixed topology dependency")
                        .to_owned()
                })
                .collect();
            (
                task,
                CapturedAssignmentState {
                    assignment: None,
                    generation: 1,
                    context_key: accepted_snapshot_id.clone(),
                    context_digest: None,
                    role: "worker".into(),
                    action: "implement".into(),
                    stage: "implementation".into(),
                    state: "pending".into(),
                    dependencies,
                    reservation_owner: None,
                    persisted_gate_digest: None,
                },
            )
        })
        .collect();
    CapturedPublicReadback {
        client: CLIENT.into(),
        workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
        target: "P01".into(),
        state: CapturedPublicState {
            registered: true,
            workspace: bindings.text(CaptureSlot::Workspace).to_owned(),
            project_paths: vec!["P01".into()],
            target: "P01".into(),
            allocation_cursor: 8,
            lifecycle_revision: 0,
            stage: "implementation".into(),
            task_paths,
            task_lifecycle,
            immediate_review_lifecycle,
            dependencies: oracle.edges().clone(),
            eligible: oracle.eligible_tasks(),
            assignments,
            planning: CapturedPlanningState {
                accepted_snapshot_id: Some(accepted_snapshot_id),
                accepted_snapshot: accepted_snapshot.clone(),
                candidate_snapshot_id: None,
                candidate_snapshot: None,
                basis_digest: accepted_snapshot,
                interrupted_stage: None,
                author_assignment: None,
                review_assignment: None,
            },
            reservations: BTreeSet::new(),
            evidence_digests: BTreeMap::new(),
            reconciliation: CapturedReconciliationState {
                preserved: BTreeSet::new(),
                invalidated: BTreeSet::new(),
                released: BTreeSet::new(),
                evidence_invalidated: BTreeSet::new(),
                added: BTreeSet::new(),
                removed: BTreeSet::new(),
                reseeded: BTreeSet::new(),
            },
            findings: Vec::new(),
            git_evidence: NormalizedGitEvidenceState {
                repository_head: repository_head.to_owned(),
                status_digest: status_digest.to_owned(),
                commits: Vec::new(),
                spans: Vec::new(),
            },
            generated_operation: None,
            publication: None,
        },
    }
}

fn independently_expected_post_schema(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    pre: &CapturedPublicReadback,
    final_oracle: &OracleDependencyGraph,
    selected_tasks: &[TaskIdentity],
    accepted_count: usize,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    let mut expected = pre.clone();
    let edit_calls = program
        .requests()
        .filter_map(|request| match request {
            PublicRequestShape::DependencyEdit(edit) => Some(emitted_edit_calls(&edit.edits)),
            _ => None,
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|calls| calls.len())
        .sum::<usize>();
    expected.state.lifecycle_revision =
        u64::try_from(edit_calls + accepted_count * 7 + usize::from(accepted_count == 0))
            .map_err(|_| TopologyExecutionError::Oracle("predicted revision overflow".into()))?;
    expected.state.dependencies = final_oracle.edges().clone();
    expected.state.eligible = final_oracle.eligible_tasks();
    expected.state.reservations.clear();
    expected.state.evidence_digests.clear();
    expected.state.git_evidence.commits = vec![String::new(); accepted_count];
    expected.state.git_evidence.spans = vec![String::new(); accepted_count];
    expected.state.git_evidence.repository_head.clear();
    expected.state.git_evidence.status_digest.clear();
    for task in tasks.identities {
        let accepted = selected_tasks
            .iter()
            .take(accepted_count)
            .any(|selected| *selected == task);
        let reserved = accepted_count == 0 && selected_tasks.first() == Some(&task);
        let (task_state, review_state, action_state) = if accepted {
            ("accepted", "accepted", "accepted")
        } else if reserved {
            ("checked_out", "not_started", "checked_out")
        } else {
            ("pending", "not_started", "pending")
        };
        expected
            .state
            .task_lifecycle
            .insert(task, task_state.into());
        expected
            .state
            .immediate_review_lifecycle
            .insert(task, review_state.into());
        let assignment = expected.state.assignments.get_mut(&task).ok_or_else(|| {
            TopologyExecutionError::Oracle("predicted assignment disappeared".into())
        })?;
        assignment.state = action_state.into();
        assignment.dependencies = final_oracle
            .dependencies(task)
            .ok_or_else(|| TopologyExecutionError::Oracle("predicted task disappeared".into()))?
            .into_iter()
            .map(|dependency| tasks.path(dependency).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?;
        if accepted || reserved {
            assignment.assignment = Some(tasks.path(task)?.to_owned());
            assignment.context_digest = Some(String::new());
            assignment.reservation_owner = Some(String::new());
        }
        if accepted {
            assignment.persisted_gate_digest = Some(String::new());
            expected.state.evidence_digests.insert(task, String::new());
        }
        if reserved {
            expected.state.reservations.insert(task);
        }
    }
    Ok(expected)
}

fn oracle_edit_for(
    tasks: &TopologyTasks,
    mutation: DependencyMutation,
) -> Result<DependencyEdit, TopologyExecutionError> {
    let target = CoordinationIdentity::Task(tasks.identity(mutation.target)?);
    let prerequisite = CoordinationIdentity::Task(tasks.identity(mutation.prerequisite)?);
    Ok(match mutation.kind {
        DependencyMutationKind::Add => DependencyEdit::add(target, prerequisite),
        DependencyMutationKind::Remove => DependencyEdit::remove(target, prerequisite),
    })
}

fn synchronize_expected_readback(
    readback: &mut CapturedPublicReadback,
    tasks: &TopologyTasks,
    oracle: &OracleDependencyGraph,
    reserved: &BTreeSet<TaskIdentity>,
    stage: &str,
) -> Result<(), TopologyExecutionError> {
    readback.state.stage = stage.to_owned();
    readback.state.dependencies = oracle.edges().clone();
    readback.state.eligible = oracle.eligible_tasks();
    readback.state.reservations = reserved.clone();
    readback.state.evidence_digests.clear();
    for task in tasks.identities {
        let readiness = oracle
            .readiness(task)
            .ok_or_else(|| TopologyExecutionError::Oracle("expected task disappeared".into()))?;
        let is_reserved = reserved.contains(&task);
        let (task_state, review_state, action_state) = match readiness {
            TaskReadiness::Eligible | TaskReadiness::Blocked if is_reserved => {
                ("checked_out", "not_started", "checked_out")
            }
            TaskReadiness::Eligible | TaskReadiness::Blocked => {
                ("pending", "not_started", "pending")
            }
            TaskReadiness::AwaitingImmediateReview => ("completed", "pending", "completed"),
            TaskReadiness::Complete => ("accepted", "accepted", "accepted"),
        };
        readback
            .state
            .task_lifecycle
            .insert(task, task_state.to_owned());
        readback
            .state
            .immediate_review_lifecycle
            .insert(task, review_state.to_owned());
        let dependency_paths = oracle
            .dependencies(task)
            .ok_or_else(|| TopologyExecutionError::Oracle("expected task disappeared".into()))?
            .into_iter()
            .map(|dependency| tasks.path(dependency).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?;
        let assignment = readback.state.assignments.get_mut(&task).ok_or_else(|| {
            TopologyExecutionError::Oracle("expected assignment disappeared".into())
        })?;
        assignment.state = action_state.to_owned();
        assignment.dependencies = dependency_paths;
        if let Some(gate_digest) = &assignment.persisted_gate_digest {
            readback
                .state
                .evidence_digests
                .insert(task, gate_digest.clone());
        }
    }
    Ok(())
}

fn captured_success_result(
    expectation: &PreparedTransportExpectation,
    record: &ToolCallWireRecord,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    expectation.observe_success(record)
}

fn captured_action_result(
    expectation: &PreparedTransportExpectation,
    record: &ToolCallWireRecord,
    action: &Action,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    if action.path.is_empty()
        || action.role.is_empty()
        || action.action.is_empty()
        || action.stage.is_empty()
    {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "{} success omitted its assignment envelope",
            expectation.operation.tool()
        )));
    }
    expectation.observe_success(record)
}

fn capture_public_success(
    record: &ToolCallWireRecord,
) -> Result<CapturedPublicSuccess, TopologyExecutionError> {
    let operation = public_operation_from_record(record)?;
    let target = request_target(record)?;
    let response = recorded_success_payload(record)?;
    if record.raw_response.pointer("/result") != Some(response) {
        return Err(TopologyExecutionError::PublicReadback(
            "recorded success payload did not equal the actual JSON-RPC result".into(),
        ));
    }
    if response.get("isError").and_then(Value::as_bool) != Some(false) {
        return Err(TopologyExecutionError::PublicReadback(
            "public success did not carry isError=false".into(),
        ));
    }
    let structured = response.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("public success omitted structuredContent".into())
    })?;
    let envelope = structured.get("prompt").unwrap_or(structured);
    let path = if operation == PublicOperation::CoordinatorStatus {
        required_str(structured, "/scope/scope")?.to_owned()
    } else {
        required_str(envelope, "/path")?.to_owned()
    };
    if !path.starts_with(&target) {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "response path {path:?} did not match recorded request target {target:?}"
        )));
    }
    Ok(CapturedPublicSuccess {
        result: CapturedTransportResult {
            operation_names: vec![operation.tool().into()],
            target,
            class: PublicResultClass::Success,
        },
        path,
        generation: envelope
            .get("generation")
            .and_then(Value::as_u64)
            .or_else(|| {
                envelope
                    .pointer("/return_contract/exact_generation")
                    .and_then(Value::as_u64)
            }),
        context_digest: envelope
            .get("context_digest")
            .and_then(Value::as_str)
            .map(str::to_owned),
        role: envelope
            .get("role")
            .and_then(Value::as_str)
            .map(str::to_owned),
        action: envelope
            .get("action")
            .and_then(Value::as_str)
            .map(str::to_owned),
        stage: envelope
            .get("stage")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn captured_failure_result(
    record: &ToolCallWireRecord,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    let operation_name = public_operation_from_record(record)?;
    let target = request_target(record)?;
    let ToolCallOutcome::Failure(error) = &record.outcome else {
        return Err(TopologyExecutionError::PublicReadback(
            "prepared failure received a recorded success".into(),
        ));
    };
    let failure = error
        .structured_tool_failure()
        .map_err(TopologyExecutionError::PublicReadback)?;
    if record.raw_response.pointer("/result") != error.response.as_ref() {
        return Err(TopologyExecutionError::PublicReadback(
            "recorded failure payload did not equal the actual JSON-RPC result".into(),
        ));
    }
    let code = required_str(failure, "/code")?;
    let class = match code {
        "coordination_rejected" => PublicResultClass::CoordinationRejected,
        "stale_generation" => PublicResultClass::StaleGeneration {
            expected: required_u64(failure, "/expected_generation")?,
            observed: required_u64(failure, "/observed_generation")?,
        },
        "authorization_denied" => PublicResultClass::AuthorizationDenied,
        "backend_error" => PublicResultClass::RetryableBackendFailure,
        other => {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "unsupported public failure class {other:?}"
            )));
        }
    };
    Ok(CapturedTransportResult {
        operation_names: vec![operation_name.tool().into()],
        target,
        class,
    })
}

fn captured_actual_transport_result(
    record: &ToolCallWireRecord,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    match &record.outcome {
        ToolCallOutcome::Success(_) => capture_public_success(record).map(|success| success.result),
        ToolCallOutcome::Failure(_) => captured_failure_result(record),
    }
}

fn public_operation_from_record(
    record: &ToolCallWireRecord,
) -> Result<PublicOperation, TopologyExecutionError> {
    if record.request_method != "tools/call" {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "unexpected JSON-RPC request method {:?}",
            record.request_method
        )));
    }
    PublicOperation::from_tool(&record.tool_name)
        .or_else(|| {
            matches!(
                record.tool_name.as_str(),
                "worker_prompt" | "reviewer_prompt"
            )
            .then_some(PublicOperation::CoordinatorPrompt)
        })
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!(
                "unknown recorded public operation {:?}",
                record.tool_name
            ))
        })
}

fn request_target(record: &ToolCallWireRecord) -> Result<String, TopologyExecutionError> {
    let path = record
        .arguments
        .get("path")
        .and_then(Value::as_str)
        .or_else(|| {
            record
                .arguments
                .pointer("/command/path")
                .and_then(Value::as_str)
        })
        .or_else(|| {
            record
                .arguments
                .pointer("/correction/path")
                .and_then(Value::as_str)
        })
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!(
                "recorded request omitted its target path: {:?}",
                record.arguments
            ))
        })?;
    path.split('/')
        .next()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| TopologyExecutionError::PublicReadback("request target is empty".into()))
}

fn recorded_success_payload(record: &ToolCallWireRecord) -> Result<&Value, TopologyExecutionError> {
    match &record.outcome {
        ToolCallOutcome::Success(result) => Ok(result),
        ToolCallOutcome::Failure(error) => Err(TopologyExecutionError::PublicReadback(format!(
            "{} unexpectedly failed at the recorded wire boundary: {error}",
            record.tool_name
        ))),
    }
}

fn establish_four_task_project(
    scenario: &mut LifecycleScenario,
    project: &str,
) -> Result<(), TopologyExecutionError> {
    let author = scenario
        .start(project, &format!("{project} invalid topology fixture"))
        .map_err(fixture)?;
    author_four_task_project_for(scenario, project).map_err(fixture)?;
    scenario.submit(&author, "completed").map_err(fixture)?;
    scenario.submit(&author, "accepted").map_err(fixture)?;
    let review = scenario.next(project).map_err(fixture)?;
    scenario.prompt(&review).map_err(fixture)?;
    scenario.submit(&review, "completed").map_err(fixture)?;
    scenario.submit(&review, "accepted").map_err(fixture)?;
    Ok(())
}

fn author_four_task_project(scenario: &mut LifecycleScenario) -> Result<(), String> {
    author_four_task_project_for(scenario, "P01")
}

fn author_four_task_project_for(
    scenario: &mut LifecycleScenario,
    project: &str,
) -> Result<(), String> {
    scenario.insert_objective(project, "Prove dependency topology through public stdio.")?;
    for (path, title) in [
        (format!("{project}/I01"), "Topology Initiative"),
        (format!("{project}/I01/S01"), "Topology Sequence"),
        (format!("{project}/I01/S01/C01"), "Topology Cycle"),
    ] {
        scenario.create_document(&path, title)?;
        scenario.insert_objective(&path, &format!("Complete {path}."))?;
    }
    for task in 1..=4 {
        let path = format!("{project}/I01/S01/C01/T{task:02}");
        scenario.create_document(&path, &format!("Topology Task {task:02}"))?;
        scenario.insert_objective(&path, &format!("Complete {path}."))?;
    }
    let paths = [
        project.to_owned(),
        format!("{project}/I01"),
        format!("{project}/I01/S01"),
        format!("{project}/I01/S01/C01"),
        format!("{project}/I01/S01/C01/T01"),
        format!("{project}/I01/S01/C01/T02"),
        format!("{project}/I01/S01/C01/T03"),
        format!("{project}/I01/S01/C01/T04"),
    ];
    for path in paths {
        scenario.publish_revision(&path, 1)?;
    }
    scenario.publish_snapshot(project, &revision_paths(project, 4, 1))
}

fn invalid_oracle_expectation(
    case: &ProductExpectationDefinition,
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
) -> Result<(OracleDependencyGraph, PreparedObservationExpectation), TopologyExecutionError> {
    let mut oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    let seed_edits = invalid_precondition_edits(program)
        .into_iter()
        .map(|mutation| oracle_edit_for_any(tasks, mutation))
        .collect::<Result<Vec<_>, _>>()?;
    oracle
        .apply_proposed_batch(&seed_edits)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    if has_dependency_shape(program, DependencyRequestShape::IneligibleTarget) {
        for task in [tasks.identities[0], tasks.identities[1]] {
            oracle
                .accept_implementation(task)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
            oracle
                .accept_immediate_review(task)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        }
    }
    let request_edits = program
        .requests()
        .filter_map(|request| match request {
            PublicRequestShape::DependencyEdit(edit) => Some(edit.edits),
            _ => None,
        })
        .flatten()
        .map(|mutation| oracle_edit_for_any(tasks, mutation))
        .collect::<Result<Vec<_>, _>>()?;
    let expectation = match dependency_shape(program) {
        Some(
            DependencyRequestShape::StaleGeneration
            | DependencyRequestShape::IneligibleTarget
            | DependencyRequestShape::CandidateFrozen
            | DependencyRequestShape::InvalidDocumentWithValidDependency,
        ) => PreparedObservationExpectation::external_no_effect(case, &oracle)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
        _ => PreparedObservationExpectation::from_batch(
            oracle
                .prepare_batch_expectation(case, &request_edits)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
        ),
    };
    Ok((oracle, expectation))
}

fn invalid_precondition_edits(program: &ValidatedPublicProgram) -> Vec<DependencyMutation> {
    let add = |target, prerequisite| DependencyMutation {
        kind: DependencyMutationKind::Add,
        target,
        prerequisite,
    };
    match dependency_shape(program) {
        Some(DependencyRequestShape::RepeatedAdd) => {
            vec![add(TaskReference::Two, TaskReference::One)]
        }
        Some(DependencyRequestShape::TwoNodeCycle) => {
            vec![add(TaskReference::One, TaskReference::Two)]
        }
        Some(DependencyRequestShape::LongCycle) => vec![
            add(TaskReference::One, TaskReference::Two),
            add(TaskReference::Two, TaskReference::Three),
        ],
        _ => Vec::new(),
    }
}

fn oracle_edit_for_any(
    tasks: &TopologyTasks,
    mutation: DependencyMutation,
) -> Result<DependencyEdit, TopologyExecutionError> {
    let target = tasks.coordination_identity(mutation.target)?;
    let prerequisite = tasks.coordination_identity(mutation.prerequisite)?;
    Ok(match mutation.kind {
        DependencyMutationKind::Add => DependencyEdit::add(target, prerequisite),
        DependencyMutationKind::Remove => DependencyEdit::remove(target, prerequisite),
    })
}

fn apply_dependency_edit_direct(
    scenario: &mut LifecycleScenario,
    tasks: &TopologyTasks,
    edits: &[DependencyMutation],
    generation: Option<u64>,
    document: Option<DocumentMutation>,
) -> Result<ToolCallWireRecord, TopologyExecutionError> {
    let target = edits
        .first()
        .ok_or_else(|| TopologyExecutionError::Program("empty dependency edit".into()))?
        .target;
    let target_path = tasks.reference_path(target);
    let generation = match generation {
        Some(generation) => generation,
        None => {
            let status = scenario.status("P01").map_err(fixture)?;
            implementation_action(&status, &target_path)?
                .get("generation")
                .and_then(Value::as_u64)
                .ok_or_else(|| {
                    TopologyExecutionError::PublicReadback("action generation missing".into())
                })?
        }
    };
    let operations = edits
        .iter()
        .map(|edit| {
            json!({
                "operation": match edit.kind {
                    DependencyMutationKind::Add => "add",
                    DependencyMutationKind::Remove => "remove",
                },
                "depends_on": tasks.reference_path(edit.prerequisite),
            })
        })
        .collect::<Vec<_>>();
    let document_operations = match document {
        None => Vec::new(),
        Some(DocumentMutation::InsertValidSection) => vec![json!({
            "operation": "insert",
            "parent_section_id": null,
            "ordinal": 2,
            "heading": "Atomic section",
            "body": "This section must roll back with the dependency edit.",
            "section_kind": "narrative"
        })],
        Some(DocumentMutation::ReplaceUnknownSection) => vec![json!({
            "operation": "replace",
            "section_id": "01890f47-9abc-7def-8123-456789abcdef",
            "heading": "Unknown section",
            "body": "This replacement must fail before the dependency edit.",
            "section_kind": "narrative"
        })],
    };
    let arguments = json!({
        "path": target_path,
        "expected_generation": generation,
        "document_operations": document_operations,
        "dependency_operations": operations,
    });
    scenario
        .call_recorded("coordinator_edit", arguments)
        .map_err(fixture)
}

fn invalid_target_path(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
) -> Result<String, TopologyExecutionError> {
    program
        .requests()
        .find_map(|request| match request {
            PublicRequestShape::DependencyEdit(edit) => edit
                .edits
                .first()
                .map(|mutation| tasks.reference_path(mutation.target)),
            _ => None,
        })
        .ok_or_else(|| TopologyExecutionError::Program("invalid row has no edit target".into()))
}

fn execute_invalid_edit(
    scenario: &mut LifecycleScenario,
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    pre: &CapturedPublicReadback,
) -> Result<ToolCallWireRecord, TopologyExecutionError> {
    let edit = program
        .requests()
        .find_map(|request| match request {
            PublicRequestShape::DependencyEdit(edit) => Some(edit),
            _ => None,
        })
        .ok_or_else(|| TopologyExecutionError::Program("invalid row has no edit request".into()))?;
    let target = edit
        .edits
        .first()
        .ok_or_else(|| TopologyExecutionError::Program("invalid row has empty edit".into()))?
        .target;
    let generation = if edit.shape == DependencyRequestShape::StaleGeneration {
        0
    } else {
        let identity = tasks.identity(target)?;
        pre.state
            .assignments
            .get(&identity)
            .ok_or_else(|| TopologyExecutionError::Oracle("target assignment is absent".into()))?
            .generation
    };
    apply_dependency_edit_direct(
        scenario,
        tasks,
        &edit.edits,
        Some(generation),
        edit.document,
    )
}

fn accept_public_task(
    scenario: &mut LifecycleScenario,
    case_id: &str,
) -> Result<(), TopologyExecutionError> {
    let worker = scenario.next("P01").map_err(fixture)?;
    scenario.prompt(&worker).map_err(fixture)?;
    let task = worker.path.rsplit('/').next().unwrap_or("task");
    scenario
        .commit_implementation(
            &Path::new("tests")
                .join("conformance-fixture")
                .join(format!("{case_id}-{task}.txt")),
            &format!("{case_id} implementation\n"),
            &format!("implement {case_id} {task}"),
        )
        .map_err(fixture)?;
    scenario.verify(&worker).map_err(fixture)?;
    scenario.submit(&worker, "completed").map_err(fixture)?;
    let review = scenario.next("P01").map_err(fixture)?;
    scenario.prompt(&review).map_err(fixture)?;
    scenario.verify(&review).map_err(fixture)?;
    scenario.submit(&review, "completed").map_err(fixture)?;
    scenario.submit(&review, "accepted").map_err(fixture)?;
    Ok(())
}

fn publish_replacement_candidate(
    scenario: &mut LifecycleScenario,
) -> Result<(), TopologyExecutionError> {
    let path = "P01/I01/S01/C01/T04";
    append_candidate_change(scenario, path, "Replacement candidate objective.")?;
    scenario.publish_revision(path, 2).map_err(fixture)?;
    let revisions = revision_paths("P01", 4, 1)
        .into_iter()
        .map(|revision| {
            if revision.starts_with(&format!("{path}/V")) {
                format!("{path}/V02")
            } else {
                revision
            }
        })
        .collect::<Vec<_>>();
    scenario
        .publish_snapshot("P01", &revisions)
        .map_err(fixture)
}

fn append_candidate_change(
    scenario: &mut LifecycleScenario,
    path: &str,
    body: &str,
) -> Result<(), TopologyExecutionError> {
    scenario
        .call(
            "coordinator_edit",
            json!({
                "path": path,
                "expected_generation": 1,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 2,
                    "heading": "Candidate change V02",
                    "body": body,
                    "section_kind": "constraint"
                }],
                "dependency_operations": []
            }),
        )
        .map_err(fixture)?;
    Ok(())
}

fn apply_public_edits(
    transport: &mut ClosureGatedTopologyTransport,
    observation_intent: &LegacyTopologyObservationIntent,
    scenario: &mut LifecycleScenario,
    tasks: &TopologyTasks,
    edits: &[DependencyMutation],
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    let emitted = emitted_edit_calls(edits)?;
    if emitted.len() != 1 {
        return Err(TopologyExecutionError::Program(
            "fixture setup edit unexpectedly emitted more than one public call".into(),
        ));
    }
    let edits = &emitted[0];
    let target = edits[0].target;
    let target_identity = tasks.identity(target)?;
    let target_path = tasks.path(target_identity)?;
    let status_expectation =
        PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
    let status_record = transport.record(
        observation_intent,
        PublicOperation::CoordinatorStatus,
        || scenario.status_recorded("P01"),
    )?;
    status_expectation.observe_success(&status_record)?;
    let status = recorded_success_payload(&status_record)?;
    let generation = implementation_action(status, target_path)?
        .get("generation")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback("action generation missing".into())
        })?;
    apply_public_edit_call(
        transport,
        observation_intent,
        scenario,
        tasks,
        edits,
        generation,
    )
}

fn emitted_edit_calls(
    edits: &[DependencyMutation],
) -> Result<Vec<Vec<DependencyMutation>>, TopologyExecutionError> {
    if edits.is_empty() {
        return Err(TopologyExecutionError::Program(
            "empty dependency edit".into(),
        ));
    }
    let mut grouped = BTreeMap::<TaskReference, Vec<DependencyMutation>>::new();
    for edit in edits {
        grouped.entry(edit.target).or_default().push(*edit);
    }
    Ok(grouped.into_values().collect())
}

fn apply_public_edit_call(
    transport: &mut ClosureGatedTopologyTransport,
    observation_intent: &LegacyTopologyObservationIntent,
    scenario: &mut LifecycleScenario,
    tasks: &TopologyTasks,
    edits: &[DependencyMutation],
    generation: u64,
) -> Result<CapturedTransportResult, TopologyExecutionError> {
    let target = edits
        .first()
        .ok_or_else(|| TopologyExecutionError::Program("empty emitted dependency edit".into()))?
        .target;
    if edits.iter().any(|edit| edit.target != target) {
        return Err(TopologyExecutionError::Program(
            "one emitted coordinator_edit contains multiple targets".into(),
        ));
    }
    let target_identity = tasks.identity(target)?;
    let target_path = tasks.path(target_identity)?;
    let operations = edits
        .iter()
        .map(|edit| {
            let dependency = tasks.identity(edit.prerequisite)?;
            Ok(json!({
                "operation": match edit.kind {
                    DependencyMutationKind::Add => "add",
                    DependencyMutationKind::Remove => "remove",
                },
                "depends_on": tasks.path(dependency)?,
            }))
        })
        .collect::<Result<Vec<_>, TopologyExecutionError>>()?;
    let expectation = PreparedTransportExpectation {
        path: Some(target_path.to_owned()),
        ..PreparedTransportExpectation::success(PublicOperation::CoordinatorEdit, "P01")
    };
    let response =
        transport.record(observation_intent, PublicOperation::CoordinatorEdit, || {
            scenario.call_recorded(
                "coordinator_edit",
                json!({
                    "path": target_path,
                    "expected_generation": generation,
                    "document_operations": [],
                    "dependency_operations": operations,
                }),
            )
        })?;
    captured_success_result(&expectation, &response)
}

fn captured_bindings(
    program: &ValidatedPublicProgram,
    pre: &CapturedPublicReadback,
    tasks: &TopologyTasks,
    label: &str,
) -> Result<CapturedBindings, TopologyExecutionError> {
    captured_bindings_for_target(program, pre, tasks, label, "P01")
}

fn captured_bindings_for_target(
    program: &ValidatedPublicProgram,
    pre: &CapturedPublicReadback,
    tasks: &TopologyTasks,
    label: &str,
    target: &str,
) -> Result<CapturedBindings, TopologyExecutionError> {
    let (requested_generation, observed_generation) =
        if has_dependency_shape(program, DependencyRequestShape::StaleGeneration) {
            (0, 1)
        } else {
            (1, 1)
        };
    let accepted = pre.state.planning.accepted_snapshot.clone();
    let accepted_id = pre
        .state
        .planning
        .accepted_snapshot_id
        .clone()
        .ok_or_else(|| {
            TopologyExecutionError::Program("accepted snapshot identity is absent".into())
        })?;
    let assignment = pre
        .state
        .assignments
        .get(&tasks.identities[0])
        .ok_or_else(|| TopologyExecutionError::Program("primary assignment is absent".into()))?
        .assignment
        .clone()
        .unwrap_or_else(|| "absent-assignment".into());
    CapturedBindings::try_new(
        program,
        [
            (
                CaptureSlot::Workspace,
                CapturedValue::Text(pre.workspace.clone()),
            ),
            (
                CaptureSlot::PrimaryClient,
                CapturedValue::Text(CLIENT.into()),
            ),
            (
                CaptureSlot::PrimaryTarget,
                CapturedValue::Text(target.into()),
            ),
            (
                CaptureSlot::TaskOnePath,
                CapturedValue::Text(tasks.paths[0].clone()),
            ),
            (
                CaptureSlot::TaskTwoPath,
                CapturedValue::Text(tasks.paths[1].clone()),
            ),
            (
                CaptureSlot::TaskThreePath,
                CapturedValue::Text(tasks.paths[2].clone()),
            ),
            (
                CaptureSlot::TaskFourPath,
                CapturedValue::Text(tasks.paths[3].clone()),
            ),
            (
                CaptureSlot::RequestedGeneration,
                CapturedValue::Number(requested_generation),
            ),
            (
                CaptureSlot::ObservedGeneration,
                CapturedValue::Number(observed_generation),
            ),
            (CaptureSlot::ContextKey, CapturedValue::Text(accepted_id)),
            (
                CaptureSlot::ContextDigest,
                CapturedValue::Text(accepted.clone()),
            ),
            (CaptureSlot::AcceptedSnapshot, CapturedValue::Text(accepted)),
            (
                CaptureSlot::CandidateSnapshot,
                CapturedValue::Text("none".into()),
            ),
            (CaptureSlot::Assignment, CapturedValue::Text(assignment)),
            (
                CaptureSlot::AllocationCursor,
                CapturedValue::Number(pre.state.allocation_cursor),
            ),
            (CaptureSlot::LifecycleRevision, CapturedValue::Number(0)),
            (CaptureSlot::CleanupOwner, CapturedValue::Text(label.into())),
        ],
    )
    .map_err(|error| TopologyExecutionError::Program(format!("capture binding: {error:?}")))
}

fn schematic_bindings(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    label: &str,
) -> Result<CapturedBindings, TopologyExecutionError> {
    schematic_bindings_for_target(program, tasks, label, "P01")
}

fn schematic_bindings_for_target(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
    label: &str,
    target: &str,
) -> Result<CapturedBindings, TopologyExecutionError> {
    let (requested_generation, observed_generation) =
        if has_dependency_shape(program, DependencyRequestShape::StaleGeneration) {
            (0, 1)
        } else {
            (1, 1)
        };
    CapturedBindings::try_new(
        program,
        [
            (
                CaptureSlot::Workspace,
                CapturedValue::Text("relation:workspace".into()),
            ),
            (
                CaptureSlot::PrimaryClient,
                CapturedValue::Text(CLIENT.into()),
            ),
            (
                CaptureSlot::PrimaryTarget,
                CapturedValue::Text(target.into()),
            ),
            (
                CaptureSlot::TaskOnePath,
                CapturedValue::Text(tasks.paths[0].clone()),
            ),
            (
                CaptureSlot::TaskTwoPath,
                CapturedValue::Text(tasks.paths[1].clone()),
            ),
            (
                CaptureSlot::TaskThreePath,
                CapturedValue::Text(tasks.paths[2].clone()),
            ),
            (
                CaptureSlot::TaskFourPath,
                CapturedValue::Text(tasks.paths[3].clone()),
            ),
            (
                CaptureSlot::RequestedGeneration,
                CapturedValue::Number(requested_generation),
            ),
            (
                CaptureSlot::ObservedGeneration,
                CapturedValue::Number(observed_generation),
            ),
            (
                CaptureSlot::ContextKey,
                CapturedValue::Text("relation:accepted-snapshot-id".into()),
            ),
            (
                CaptureSlot::ContextDigest,
                CapturedValue::Text("relation:accepted-snapshot-digest".into()),
            ),
            (
                CaptureSlot::AcceptedSnapshot,
                CapturedValue::Text("relation:accepted-snapshot-digest".into()),
            ),
            (
                CaptureSlot::CandidateSnapshot,
                CapturedValue::Text("none".into()),
            ),
            (
                CaptureSlot::Assignment,
                CapturedValue::Text("absent-assignment".into()),
            ),
            (CaptureSlot::AllocationCursor, CapturedValue::Number(8)),
            (CaptureSlot::LifecycleRevision, CapturedValue::Number(0)),
            (CaptureSlot::CleanupOwner, CapturedValue::Text(label.into())),
        ],
    )
    .map_err(|error| TopologyExecutionError::Program(format!("schematic binding: {error:?}")))
}

fn captured_topology_readback(
    value: &Value,
    tasks: &TopologyTasks,
    lifecycle_revision: u64,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    let mut readback = captured_readback(value, tasks, lifecycle_revision)?;
    readback.state.planning.author_assignment = None;
    readback.state.planning.review_assignment = None;
    Ok(readback)
}

fn captured_readback(
    status: &Value,
    tasks: &TopologyTasks,
    lifecycle_revision: u64,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    captured_readback_for_target(status, tasks, lifecycle_revision, "P01")
}

fn captured_readback_for_target(
    status: &Value,
    tasks: &TopologyTasks,
    lifecycle_revision: u64,
    target: &str,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    let structured = status.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("status omitted structuredContent".into())
    })?;
    let strict = strict_status_content(structured)?;
    let workspace = required_str(structured, "/workspace/workspace_key")?.to_owned();
    let cursor = required_u64(structured, "/workspace/cursor")?;
    let project_paths = required_array(structured, "/workspace/project_paths")?
        .iter()
        .map(|value| {
            value.as_str().map(str::to_owned).ok_or_else(|| {
                TopologyExecutionError::PublicReadback("project path is not text".into())
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let scope = structured
        .get("scope")
        .ok_or_else(|| TopologyExecutionError::PublicReadback("status omitted scope".into()))?;
    let actions = required_array(scope, "/actions")?;
    let accepted_snapshot_id = strict
        .scope
        .as_ref()
        .and_then(|scope| scope.planning.accepted.as_ref())
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(
                "topology status omitted accepted planning basis".into(),
            )
        })?
        .snapshot_id
        .clone();
    let accepted_snapshot = required_str(scope, "/planning/accepted/snapshot_digest")?.to_owned();
    let candidate_snapshot = scope
        .pointer("/planning/candidate/snapshot_digest")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut task_lifecycle = BTreeMap::new();
    let mut review_lifecycle = BTreeMap::new();
    let mut dependencies = BTreeSet::new();
    let mut assignments = BTreeMap::new();
    let mut reservations = BTreeSet::new();
    let mut evidence_digests = BTreeMap::new();
    let mut public_states = BTreeMap::<TaskIdentity, String>::new();
    for (index, task) in tasks.identities.iter().copied().enumerate() {
        let path = &tasks.paths[index];
        let implement =
            unique_action_for_snapshot(actions, path, "implement", &accepted_snapshot_id)?;
        let implementation_state = required_field_str(implement, "state")?.to_owned();
        public_states.insert(task, implementation_state.clone());
        task_lifecycle.insert(task, implementation_state.clone());
        let review =
            optional_unique_action_for_snapshot(actions, path, "review", &accepted_snapshot_id)?;
        let review_state = review
            .map(|action| required_field_str(action, "state"))
            .transpose()?
            .unwrap_or("not_started")
            .to_owned();
        review_lifecycle.insert(task, review_state);
        let dependency_paths = required_field_array(implement, "dependencies")?
            .iter()
            .map(|value| {
                value.as_str().map(str::to_owned).ok_or_else(|| {
                    TopologyExecutionError::PublicReadback("dependency path is not text".into())
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut sorted_dependencies = dependency_paths.clone();
        sorted_dependencies.sort_by_key(|path| numeric_task(path).unwrap_or(u16::MAX));
        if dependency_paths != sorted_dependencies {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{path} dependencies are not in canonical numeric order"
            )));
        }
        for dependency_path in &dependency_paths {
            let prerequisite = tasks.identity_for_path(dependency_path).ok_or_else(|| {
                TopologyExecutionError::PublicReadback(format!(
                    "unknown dependency {dependency_path}"
                ))
            })?;
            dependencies.insert(DependencyEdge::new(task, prerequisite));
        }
        let generation = required_field_u64(implement, "generation")?;
        let assignment = implement.get("assignment").filter(|value| !value.is_null());
        let context_digest = assignment
            .map(|assignment| required_str(assignment, "/context_digest").map(str::to_owned))
            .transpose()?;
        if !matches!(
            implementation_state.as_str(),
            "pending" | "returned" | "checked_out" | "completed" | "accepted" | "invalidated"
        ) {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "unsupported implementation state {implementation_state}"
            )));
        }
        let reservation_active = implement
            .pointer("/reservation/active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let reservation_owner = implement
            .get("reservation")
            .filter(|value| !value.is_null())
            .map(|reservation| required_str(reservation, "/worktree_root").map(str::to_owned))
            .transpose()?;
        if reservation_active {
            reservations.insert(task);
        }
        let gate_digest = implement
            .pointer("/persisted_gate/bundle_digest")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(gate_digest) = &gate_digest {
            evidence_digests.insert(task, gate_digest.clone());
        }
        assignments.insert(
            task,
            CapturedAssignmentState {
                assignment: assignment
                    .map(|assignment| required_str(assignment, "/path").map(str::to_owned))
                    .transpose()?,
                generation,
                context_key: implement
                    .pointer("/selected_snapshot/snapshot_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        TopologyExecutionError::PublicReadback(format!(
                            "{path} omitted selected snapshot identity"
                        ))
                    })?
                    .to_owned(),
                context_digest,
                role: required_field_str(implement, "role")?.to_owned(),
                action: required_field_str(implement, "action")?.to_owned(),
                stage: required_field_str(implement, "stage")?.to_owned(),
                state: implementation_state,
                dependencies: dependency_paths,
                reservation_owner,
                persisted_gate_digest: gate_digest,
            },
        );
    }
    let eligible = tasks
        .identities
        .iter()
        .copied()
        .filter(|task| {
            public_states
                .get(task)
                .is_some_and(|state| matches!(state.as_str(), "pending" | "checked_out"))
        })
        .filter(|task| {
            dependencies
                .iter()
                .filter(|edge| edge.target() == *task)
                .all(|edge| {
                    public_states
                        .get(&edge.prerequisite())
                        .is_some_and(|state| state == "accepted")
                })
        })
        .collect::<Vec<_>>();
    let task_paths = tasks
        .identities
        .into_iter()
        .zip(tasks.paths.iter().cloned())
        .collect();
    let commits = required_array(scope, "/git_evidence/recursive/commits")?
        .iter()
        .map(|commit| required_field_str(commit, "commit_id").map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let spans = required_array(scope, "/git_evidence/recursive/spans")?
        .iter()
        .map(|span| required_field_str(span, "head_commit").map(str::to_owned))
        .collect::<Result<Vec<_>, _>>()?;
    let initial_git_source = initial_project_planning_review_repository(&strict, target)?;
    let repository_head = current_repository_head(
        &strict
            .scope
            .as_ref()
            .expect("strict scoped status was required above")
            .git_evidence
            .recursive,
        initial_git_source.base_commit,
    )?;
    let status_digest = initial_git_source.status_digest.to_owned();
    if !required_array(scope, "/findings")?.is_empty()
        || !strict
            .scope
            .as_ref()
            .is_some_and(|scope| scope.generated_operation.is_none())
        || !strict
            .scope
            .as_ref()
            .is_some_and(|scope| scope.publication.is_none())
    {
        return Err(TopologyExecutionError::PublicReadback(
            "topology status carried unmodeled findings, generation, or publication state".into(),
        ));
    }
    Ok(CapturedPublicReadback {
        client: CLIENT.into(),
        workspace: workspace.clone(),
        target: target.into(),
        state: CapturedPublicState {
            registered: structured
                .pointer("/workspace/registered")
                .and_then(Value::as_bool)
                == Some(true),
            workspace,
            project_paths,
            target: target.into(),
            allocation_cursor: cursor,
            // Public status has no server revision member. T03 therefore records the
            // exact ordinal of an observed, status-changing public transition. The
            // runner advances this independently before transport and never derives
            // it from the following status response.
            lifecycle_revision,
            stage: match (
                required_str(scope, "/lifecycle_stage")?,
                candidate_snapshot.is_some(),
            ) {
                ("planning_review", true) => "replanning_review".to_owned(),
                ("authored_planning", _) => "planning".to_owned(),
                (stage, _) => stage.to_owned(),
            },
            task_paths,
            task_lifecycle,
            immediate_review_lifecycle: review_lifecycle,
            dependencies,
            eligible,
            assignments,
            planning: CapturedPlanningState {
                accepted_snapshot_id: Some(accepted_snapshot_id),
                accepted_snapshot: accepted_snapshot.clone(),
                candidate_snapshot_id: scope
                    .pointer("/planning/candidate/snapshot_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                candidate_snapshot,
                basis_digest: accepted_snapshot,
                interrupted_stage: scope
                    .pointer("/planning/interrupted_stage")
                    .and_then(Value::as_str)
                    .map(|stage| match stage {
                        "authored_planning" => "planning".to_owned(),
                        other => other.to_owned(),
                    }),
                author_assignment: captured_planning_assignment(
                    actions,
                    target,
                    "coordinator",
                    "author",
                    "authored_planning",
                )?,
                review_assignment: captured_planning_assignment(
                    actions,
                    target,
                    "reviewer",
                    "review",
                    "planning_review",
                )?,
            },
            reservations,
            evidence_digests,
            reconciliation: CapturedReconciliationState {
                preserved: BTreeSet::new(),
                invalidated: BTreeSet::new(),
                released: BTreeSet::new(),
                evidence_invalidated: BTreeSet::new(),
                added: BTreeSet::new(),
                removed: BTreeSet::new(),
                reseeded: BTreeSet::new(),
            },
            findings: Vec::new(),
            git_evidence: NormalizedGitEvidenceState {
                repository_head,
                status_digest,
                commits,
                spans,
            },
            generated_operation: None,
            publication: None,
        },
    })
}

fn captured_planning_assignment(
    actions: &[Value],
    target: &str,
    role: &str,
    action_kind: &str,
    stage: &str,
) -> Result<Option<CapturedAssignmentState>, TopologyExecutionError> {
    let Some(action) = optional_unique_action_for_role(actions, target, role, action_kind, stage)?
    else {
        return Ok(None);
    };
    let assignment = action.get("assignment").filter(|value| !value.is_null());
    let reservation_owner = action
        .get("reservation")
        .filter(|value| !value.is_null())
        .filter(|reservation| reservation.get("active").and_then(Value::as_bool) == Some(true))
        .map(|reservation| required_str(reservation, "/worktree_root").map(str::to_owned))
        .transpose()?;
    Ok(Some(CapturedAssignmentState {
        assignment: assignment
            .map(|assignment| required_str(assignment, "/path").map(str::to_owned))
            .transpose()?,
        generation: required_field_u64(action, "generation")?,
        context_key: action
            .pointer("/selected_snapshot/snapshot_id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                TopologyExecutionError::PublicReadback(format!(
                    "{role} {action_kind} planning action omitted selected snapshot identity"
                ))
            })?
            .to_owned(),
        context_digest: assignment
            .map(|assignment| required_str(assignment, "/context_digest").map(str::to_owned))
            .transpose()?,
        role: role.to_owned(),
        action: action_kind.to_owned(),
        stage: match stage {
            "authored_planning" => "planning",
            "planning_review" => "replanning_review",
            other => other,
        }
        .to_owned(),
        state: required_field_str(action, "state")?.to_owned(),
        dependencies: required_field_array(action, "dependencies")?
            .iter()
            .map(|dependency| {
                dependency.as_str().map(str::to_owned).ok_or_else(|| {
                    TopologyExecutionError::PublicReadback(
                        "planning assignment dependency is not text".into(),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        reservation_owner,
        persisted_gate_digest: action
            .pointer("/persisted_gate/bundle_digest")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }))
}

fn optional_unique_action_for_role<'a>(
    actions: &'a [Value],
    path: &str,
    role: &str,
    action_kind: &str,
    stage: &str,
) -> Result<Option<&'a Value>, TopologyExecutionError> {
    let mut matches = actions
        .iter()
        .filter(|action| {
            action.get("path").and_then(Value::as_str) == Some(path)
                && action.get("role").and_then(Value::as_str) == Some(role)
                && action.get("action").and_then(Value::as_str) == Some(action_kind)
                && action.get("stage").and_then(Value::as_str) == Some(stage)
        })
        .collect::<Vec<_>>();
    matches.sort_by_key(|action| action.get("generation").and_then(Value::as_u64));
    let selected = matches.pop();
    if selected.is_some()
        && matches
            .last()
            .and_then(|action| action.get("generation").and_then(Value::as_u64))
            == selected.and_then(|action| action.get("generation").and_then(Value::as_u64))
    {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "duplicate latest {role} {action_kind} generation exists at {path}"
        )));
    }
    Ok(selected)
}

fn strict_status_content(value: &Value) -> Result<StrictStatusContent, TopologyExecutionError> {
    let status: StrictStatusContent = serde_json::from_value(value.clone()).map_err(|error| {
        TopologyExecutionError::PublicReadback(format!(
            "status failed complete test-owned wire normalization: {error}"
        ))
    })?;
    if status.workspace.registered
        && (status.workspace.workspace_key.is_empty()
            || status.workspace.cursor.is_none()
            || status.workspace.project_paths.is_empty())
    {
        return Err(TopologyExecutionError::PublicReadback(
            "registered workspace status omitted key, cursor, or project paths".into(),
        ));
    }
    let scope = status.scope.as_ref().ok_or_else(|| {
        TopologyExecutionError::PublicReadback("scoped status omitted scope".into())
    })?;
    if scope.scope.is_empty()
        || scope.lifecycle_stage.is_empty()
        || scope.git_evidence.path != scope.scope
        || scope.git_evidence.direct.aggregation != "direct"
        || scope.git_evidence.recursive.aggregation != "recursive"
    {
        return Err(TopologyExecutionError::PublicReadback(
            "status scope or Git aggregation identity is malformed".into(),
        ));
    }
    let has_candidate = !scope.planning.candidate.is_none();
    let has_interrupted_stage = !scope.planning.interrupted_stage.is_none();
    let candidate_state_is_coherent = if has_candidate {
        has_interrupted_stage
            && matches!(
                scope.lifecycle_stage.as_str(),
                "authored_planning" | "planning_review"
            )
            && matches!(
                scope
                    .planning
                    .interrupted_stage
                    .as_ref()
                    .map(String::as_str),
                Some("authored_planning" | "implementation")
            )
    } else {
        !has_interrupted_stage
    };
    if scope.planning.accepted.is_none()
        || !candidate_state_is_coherent
        || !scope.generated_operation.is_none()
        || !scope.publication.is_none()
    {
        return Err(TopologyExecutionError::PublicReadback(
            "topology status violated planning/operation nullability or candidate coherence".into(),
        ));
    }
    if scope
        .planning
        .accepted
        .as_ref()
        .is_some_and(|basis| basis.snapshot_id.is_empty() || basis.snapshot_digest.is_empty())
        || scope
            .planning
            .candidate
            .as_ref()
            .is_some_and(|basis| basis.snapshot_id.is_empty() || basis.snapshot_digest.is_empty())
    {
        return Err(TopologyExecutionError::PublicReadback(
            "planning snapshot identity/digest pair is malformed".into(),
        ));
    }
    for action in &scope.actions {
        if action.path.is_empty()
            || action.role.is_empty()
            || action.action.is_empty()
            || action.stage.is_empty()
            || action.state.is_empty()
            || action.selected_snapshot.as_ref().is_none_or(|basis| {
                basis.snapshot_id.is_empty() || basis.snapshot_digest.is_empty()
            })
        {
            return Err(TopologyExecutionError::PublicReadback(
                "action omitted path/generation/role/action/stage/state/snapshot".into(),
            ));
        }
        if let Some(assignment) = action.assignment.as_ref()
            && (assignment.path != action.path
                || assignment.generation != action.generation
                || assignment.role != action.role
                || assignment.action != action.action
                || assignment.stage != action.stage
                || assignment.state != action.state
                || assignment.context_digest.is_empty()
                || assignment.planning_snapshot_digest.is_empty()
                || assignment.check_policy_blob.is_empty()
                || assignment.check_policy_digest.is_empty()
                || assignment.repository.repository_root.is_empty()
                || assignment.repository.worktree_root.is_empty()
                || assignment.repository.branch.is_empty()
                || assignment.repository.base_commit.is_empty()
                || assignment.repository.base_tree.is_empty()
                || assignment.repository.status_digest.is_empty())
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{} assignment structure is incomplete or disagrees with its action",
                action.path
            )));
        }
        let assigned = action.assignment.as_ref().is_some();
        let reserved = action.reservation.as_ref();
        let accepted_released = action.state == "accepted" && assigned && reserved.is_none();
        if (action.state == "pending" && (assigned || reserved.is_some()))
            || (action.state != "pending" && !assigned)
            || (!accepted_released && assigned != reserved.is_some())
            || reserved
                .is_some_and(|reservation| reservation.active != (action.state == "checked_out"))
            || (!assigned && action.persisted_gate.as_ref().is_some())
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{} action nullability disagrees with its lifecycle state",
                action.path
            )));
        }
        if let Some(reservation) = action.reservation.as_ref()
            && reservation.worktree_root.is_empty()
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{} reservation omitted worktree root",
                action.path
            )));
        }
        if let Some(gate) = action.persisted_gate.as_ref()
            && (gate.bundle_digest.is_empty()
                || gate.required_gate.is_empty()
                || gate.git_observation_digest.is_empty()
                || gate.recorded_sequence == 0)
        {
            return Err(TopologyExecutionError::PublicReadback(format!(
                "{} persisted gate is incomplete",
                action.path
            )));
        }
    }
    validate_strict_git_set(&scope.git_evidence.direct)?;
    validate_strict_git_set(&scope.git_evidence.recursive)?;
    if let Some(operation) = scope.generated_operation.as_ref() {
        validate_strict_operation(operation, "generated_plans")?;
    }
    if let Some(operation) = scope.publication.as_ref() {
        validate_strict_operation(operation, "publication")?;
    }
    Ok(status)
}

fn initial_project_planning_review_repository<'a>(
    status: &'a StrictStatusContent,
    target: &str,
) -> Result<PublicRepositoryRelation<'a>, TopologyExecutionError> {
    let scope = status.scope.as_ref().ok_or_else(|| {
        TopologyExecutionError::PublicReadback(
            "declared initial Git source requires scoped status".into(),
        )
    })?;
    let mut matches = scope.actions.iter().filter(|action| {
        action.path == target
            && action.role == "reviewer"
            && action.action == "review"
            && action.stage == "planning_review"
            && action.state == "accepted"
    });
    let action = matches.next().ok_or_else(|| {
        TopologyExecutionError::PublicReadback(
            "status omitted the declared accepted project planning-review Git source".into(),
        )
    })?;
    if matches.next().is_some() {
        return Err(TopologyExecutionError::PublicReadback(
            "status duplicated the declared accepted project planning-review Git source".into(),
        ));
    }
    let assignment = action.assignment.as_ref().ok_or_else(|| {
        TopologyExecutionError::PublicReadback(
            "declared accepted project planning-review Git source omitted its assignment".into(),
        )
    })?;
    if assignment.path != action.path
        || assignment.role != action.role
        || assignment.action != action.action
        || assignment.stage != action.stage
        || assignment.state != action.state
    {
        return Err(TopologyExecutionError::PublicReadback(
            "declared accepted project planning-review Git source mismatched its assignment identity"
                .into(),
        ));
    }
    Ok(PublicRepositoryRelation {
        base_commit: &assignment.repository.base_commit,
        status_digest: &assignment.repository.status_digest,
    })
}

fn current_repository_head(
    recursive: &StrictGitEvidenceSet,
    initial_head: &str,
) -> Result<String, TopologyExecutionError> {
    if recursive.commits.is_empty() && recursive.spans.is_empty() {
        return Ok(initial_head.to_owned());
    }
    if recursive.commits.is_empty() || recursive.spans.is_empty() {
        return Err(TopologyExecutionError::PublicReadback(
            "recursive Git evidence has only one of commits or spans".into(),
        ));
    }
    let parents = recursive
        .commits
        .iter()
        .flat_map(|commit| commit.parents.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let mut tips = recursive
        .commits
        .iter()
        .filter(|commit| !parents.contains(commit.commit_id.as_str()));
    let tip = tips.next().ok_or_else(|| {
        TopologyExecutionError::PublicReadback(
            "recursive Git evidence has no unique topology tip".into(),
        )
    })?;
    if tips.next().is_some() {
        return Err(TopologyExecutionError::PublicReadback(
            "recursive Git evidence has ambiguous topology tips".into(),
        ));
    }
    let matching_spans = recursive
        .spans
        .iter()
        .filter(|span| span.head_commit == tip.commit_id)
        .collect::<Vec<_>>();
    if matching_spans.len() != 1 {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "recursive Git topology tip must have one exact producer span, found {}",
            matching_spans.len()
        )));
    }
    let producer = matching_spans[0];
    if producer.commit_ids.is_empty()
        || producer
            .commit_ids
            .iter()
            .filter(|commit| *commit == &producer.head_commit)
            .count()
            != 1
    {
        return Err(TopologyExecutionError::PublicReadback(
            "recursive Git topology tip producer span must include its declared head exactly once"
                .into(),
        ));
    }
    Ok(tip.commit_id.clone())
}

fn validate_strict_operation(
    operation: &StrictGitOperation,
    expected_kind: &str,
) -> Result<(), TopologyExecutionError> {
    if operation.kind != expected_kind
        || operation.state.is_empty()
        || operation.recovery.is_empty()
        || operation.prepared_digest.is_empty()
        || operation.expected_head.is_empty()
        || operation.snapshot_digest.is_empty()
        || operation
            .resulting_commit
            .as_ref()
            .is_some_and(String::is_empty)
        || operation.target.as_ref().is_some_and(Value::is_null)
        || operation.failure.as_ref().is_some_and(String::is_empty)
        || operation
            .attestation_state
            .as_ref()
            .is_some_and(String::is_empty)
    {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "{expected_kind} operation is malformed"
        )));
    }
    Ok(())
}

fn validate_strict_git_set(set: &StrictGitEvidenceSet) -> Result<(), TopologyExecutionError> {
    let commits = set
        .commits
        .iter()
        .map(|commit| commit.commit_id.as_str())
        .collect::<BTreeSet<_>>();
    for commit in &set.commits {
        let changed_paths = commit
            .changes
            .iter()
            .map(|change| change.path.as_str())
            .collect::<BTreeSet<_>>();
        if commit.commit_id.is_empty()
            || commit.tree_id.is_empty()
            || commit.subject.is_empty()
            || commit.changes.iter().any(|change| {
                change.path.is_empty() || !matches!(change.kind.as_str(), "A" | "M" | "D" | "T")
            })
            || changed_paths.len() != commit.changes.len()
            || commit.parents.iter().any(String::is_empty)
        {
            return Err(TopologyExecutionError::PublicReadback(
                "Git commit evidence contains an empty public field".into(),
            ));
        }
    }
    for span in &set.spans {
        if span.path.is_empty()
            || span.head_commit.is_empty()
            || span
                .commit_ids
                .iter()
                .any(|commit| !commits.contains(commit.as_str()))
            || span.repository_basis.repository_root.is_empty()
            || span.repository_basis.worktree_root.is_empty()
            || span.repository_basis.branch.is_empty()
            || span.repository_basis.base_commit.is_empty()
            || span.repository_basis.base_tree.is_empty()
            || span.repository_basis.status_digest.is_empty()
        {
            return Err(TopologyExecutionError::PublicReadback(
                "Git span evidence is incomplete or references an absent commit".into(),
            ));
        }
    }
    Ok(())
}

fn implementation_action<'a>(
    status: &'a Value,
    path: &str,
) -> Result<&'a Value, TopologyExecutionError> {
    let actions = required_array(status, "/structuredContent/scope/actions")?;
    unique_action(actions, path, "implement")
}

fn selected_assignment_repository_basis<'a>(
    status: &'a Value,
    path: &str,
) -> Result<Option<PublicRepositoryRelation<'a>>, TopologyExecutionError> {
    let action = implementation_action(status, path)?;
    let Some(assignment) = action.get("assignment").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    Ok(Some(PublicRepositoryRelation {
        base_commit: required_str(assignment, "/repository/base_commit")?,
        status_digest: required_str(assignment, "/repository/status_digest")?,
    }))
}

fn unique_action<'a>(
    actions: &'a [Value],
    path: &str,
    action: &str,
) -> Result<&'a Value, TopologyExecutionError> {
    optional_unique_action(actions, path, action)?.ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!("missing {action} action for {path}"))
    })
}

fn unique_action_for_snapshot<'a>(
    actions: &'a [Value],
    path: &str,
    action: &str,
    snapshot_id: &str,
) -> Result<&'a Value, TopologyExecutionError> {
    optional_unique_action_for_snapshot(actions, path, action, snapshot_id)?.ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!(
            "missing {action} action for {path} on snapshot {snapshot_id}"
        ))
    })
}

fn optional_unique_action_for_snapshot<'a>(
    actions: &'a [Value],
    path: &str,
    action: &str,
    snapshot_id: &str,
) -> Result<Option<&'a Value>, TopologyExecutionError> {
    let mut matches = actions.iter().filter(|entry| {
        entry.get("path").and_then(Value::as_str) == Some(path)
            && entry.get("action").and_then(Value::as_str) == Some(action)
            && entry
                .pointer("/selected_snapshot/snapshot_id")
                .and_then(Value::as_str)
                == Some(snapshot_id)
    });
    let value = matches.next();
    if matches.next().is_some() {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "duplicate {action} action for {path} on snapshot {snapshot_id}"
        )));
    }
    Ok(value)
}

fn optional_unique_action<'a>(
    actions: &'a [Value],
    path: &str,
    action: &str,
) -> Result<Option<&'a Value>, TopologyExecutionError> {
    let mut matches = actions.iter().filter(|entry| {
        entry.get("path").and_then(Value::as_str) == Some(path)
            && entry.get("action").and_then(Value::as_str) == Some(action)
    });
    let value = matches.next();
    if matches.next().is_some() {
        return Err(TopologyExecutionError::PublicReadback(format!(
            "duplicate {action} action for {path}"
        )));
    }
    Ok(value)
}

fn require_action(
    action: &Action,
    path: &str,
    role: &str,
    kind: &str,
    stage: &str,
) -> Result<(), TopologyExecutionError> {
    if action.path != path || action.role != role || action.action != kind || action.stage != stage
    {
        return Err(TopologyExecutionError::Selection {
            expected: format!("{path} {role}/{kind}/{stage}"),
            observed: format!(
                "{} {}/{}/{}",
                action.path, action.role, action.action, action.stage
            ),
        });
    }
    Ok(())
}

fn required_str<'a>(value: &'a Value, pointer: &str) -> Result<&'a str, TopologyExecutionError> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or_else(|| TopologyExecutionError::PublicReadback(format!("missing text at {pointer}")))
}

fn required_u64(value: &Value, pointer: &str) -> Result<u64, TopologyExecutionError> {
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!("missing number at {pointer}"))
        })
}

fn required_array<'a>(
    value: &'a Value,
    pointer: &str,
) -> Result<&'a [Value], TopologyExecutionError> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!("missing array at {pointer}"))
        })
}

fn required_field_str<'a>(
    value: &'a Value,
    field: &str,
) -> Result<&'a str, TopologyExecutionError> {
    value.get(field).and_then(Value::as_str).ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!("missing text field {field}"))
    })
}

fn required_field_u64(value: &Value, field: &str) -> Result<u64, TopologyExecutionError> {
    value.get(field).and_then(Value::as_u64).ok_or_else(|| {
        TopologyExecutionError::PublicReadback(format!("missing number field {field}"))
    })
}

fn required_field_array<'a>(
    value: &'a Value,
    field: &str,
) -> Result<&'a [Value], TopologyExecutionError> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback(format!("missing array field {field}"))
        })
}

fn numeric_task(path: &str) -> Option<u16> {
    path.rsplit('/').next()?.strip_prefix('T')?.parse().ok()
}

fn fixture(error: impl ToString) -> TopologyExecutionError {
    TopologyExecutionError::Fixture(error.to_string())
}
