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
    dependency_replanning_matrix::{
        CaseFamily, CoordinationIdentity, CycleIdentity, DependencyEdge, DependencyEdit,
        DependencyReplanningMatrix, ExpectedResult, MatrixCase, OracleDependencyGraph,
        ProjectIdentity, TaskIdentity, TaskReadiness,
    },
    dependency_replanning_observation::{
        ObservationClosurePhase, ObservationError, ObservationRelation, PreparedObservationClosure,
        PreparedObservationExpectation, RelationalObservationPreparation,
    },
    dependency_replanning_program::{
        CaptureSlot, CapturedBindings, CapturedValue, CaseSemantic, DependencyMutation,
        DependencyMutationKind, DependencyReplanningPrograms, DocumentMutation, ProgramToken,
        PublicOperation, PublicRequestShape, ReviewLifecycleState, TaskLifecycleState,
        TaskReference, ValidatedPublicProgram,
    },
    dependency_replanning_receipt::{
        AuthoritativeTestReceipt, CapturedAssignmentState, CapturedPlanningState,
        CapturedPublicReadback, CapturedPublicState, CapturedReconciliationState,
        CapturedTransportResult, CleanupReport, NormalizedGitEvidenceState,
        NormalizedPublicReadback, ObservationEvidence, PublicResultClass,
    },
    fixture::ScenarioFixture,
    lifecycle::{Action, LifecycleScenario, revision_paths},
    metrics::ScenarioMetrics,
    process::TrackedTestProcess,
};

const RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance p04_c05_t03_ -- --nocapture";
const INVALID_RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance p04_c05_t04_ -- --nocapture";
const REPLANNING_RERUN: &str =
    "cargo test --offline --locked --test mcp_conformance p04_c05_t05_ -- --nocapture";
const RES03_REQUEST_SCHEMA: &str = "surgeist-agent:test:res03-request:v1";
const RES03_PRE_SCHEMA: &str = "surgeist-agent:test:res03-pre:v1";
const RES03_OBSERVATION_SCHEMA: &str = "surgeist-agent:test:res03-observation:v1";
const RES03_COLD_READINESS_TIMEOUT: Duration = Duration::from_secs(300);
const RES03_EXECUTION_TIMEOUT: Duration = Duration::from_secs(10);
const RES03_PRIVATE_TEST: &str =
    "coordination::role_tests::p04_c05_t06_res03_private_execution_emits_observation_artifact";
const CLIENT: &str = "stdio:primary";
const MATRIX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
));
const RUNNER_CASE_IDS: [&str; 32] = [
    "TOP-01", "TOP-02", "TOP-03", "TOP-04", "TOP-05", "TOP-06", "TOP-07", "TOP-08", "TOP-09",
    "TOP-10", "NEG-01", "NEG-02", "NEG-03", "NEG-04", "NEG-05", "NEG-06", "NEG-07", "NEG-08",
    "NEG-09", "NEG-10", "NEG-11", "NEG-12", "NEG-13", "NEG-14", "RPL-01", "RPL-02", "RPL-03",
    "RES-03", "COV-01", "COV-02", "COV-03", "COV-04",
];

pub(super) fn runner_case_ids_for_test() -> BTreeSet<&'static str> {
    RUNNER_CASE_IDS.into_iter().collect()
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
    findings: Vec<StrictFindingStatus>,
    git_evidence: StrictGitEvidence,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    generated_operation: RequiredNullable<StrictGitOperation>,
    #[serde(deserialize_with = "deserialize_required_nullable")]
    publication: RequiredNullable<StrictGitOperation>,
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
    changed_paths: Vec<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TopologyExpectationMutation {
    Stage,
    Review,
    Assignment,
    PlanningGit,
    Result,
    ResultClass,
    ResultOperation,
    ResultTarget,
    Generation,
    Cursor,
    ReadbackOwner,
    LifecycleRevision,
    AssignmentContext,
    AssignmentGate,
    GitEvidence,
    Cleanup,
    OmittedObservationClosure,
    BaselineGitBasis,
    IntermediateEditStatus,
    WireMethod,
    WireTarget,
    WireErrorIdentity,
    AcceptedSnapshotId,
    CandidateSnapshotId,
    ReservationStructure,
    PersistedGateStructure,
    DirectGitEvidence,
    RecursiveGitEvidence,
    RecursiveGitHeadNotProduced,
    OmittedScope,
    OmittedCursor,
    OmittedPlanningAccepted,
    OmittedPlanningCandidate,
    OmittedInterruptedStage,
    OmittedSelectedSnapshot,
    OmittedAssignment,
    OmittedReservation,
    OmittedPersistedGate,
    OmittedGeneratedOperation,
    OmittedPublication,
    OmittedOperationResultingCommit,
    OmittedOperationTarget,
    OmittedOperationFailure,
    OmittedOperationAttestationState,
    MalformedPlanningBasis,
    MalformedAssignment,
    MalformedReservation,
    MalformedPersistedGate,
    MalformedGeneratedOperation,
    MalformedPublication,
    UnboundRelation,
    MissingInitialGitSource,
    ChangedInitialGitSource,
    ConsumeObservationBeforeNextTransport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TopologyTransportGateEvidence {
    pub(super) phase: ObservationClosurePhase,
    pub(super) committed_receipt: Option<()>,
    pub(super) tool_call_count: u64,
    pub(super) adapter_sequence: Vec<&'static str>,
    pub(super) wire_sequence: Vec<String>,
    pub(super) spawned_processes: usize,
    pub(super) database_residue: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TopologyExecutionError {
    MissingExecutionEvidence,
    Matrix(String),
    Program(String),
    Fixture(String),
    PublicReadback(String),
    Oracle(String),
    Selection {
        expected: String,
        observed: String,
    },
    Receipt(String),
    ObservationNotPendingBeforeTransport {
        phase: ObservationClosurePhase,
        committed_receipt: bool,
    },
    TransportGateProbe(TopologyTransportGateEvidence),
    UnboundRelationUncommitted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreparedTopologyKernelExpectation {
    raw_result: String,
    operation_trace: Vec<String>,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
}

impl PreparedTopologyKernelExpectation {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TopologyKernelDriverEvidence {
    raw_result: String,
    operation_trace: Vec<String>,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
    cleanup: CleanupReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreparedInvalidTopologyKernelExpectation {
    raw_result: String,
    operation_trace: Vec<String>,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
}

impl PreparedInvalidTopologyKernelExpectation {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InvalidTopologyKernelDriverEvidence {
    raw_result: String,
    operation_trace: Vec<String>,
    coordinator_edit_arguments: Value,
    production_response: Value,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
    cleanup: CleanupReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreparedReplanningKernelExpectation {
    raw_result: String,
    operation_trace: Vec<String>,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
}

pub(super) type PreparedRes03KernelExpectation = PreparedReplanningKernelExpectation;

impl PreparedReplanningKernelExpectation {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReplanningKernelDriverEvidence {
    raw_result: String,
    operation_trace: Vec<String>,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
    cleanup: CleanupReport,
}

impl ReplanningKernelDriverEvidence {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }

    pub(super) const fn cleanup(&self) -> &CleanupReport {
        &self.cleanup
    }

    #[cfg(test)]
    pub(super) fn diverge_public_pre_readback_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        diverge_normalized_json_for_test(&mut self.public_pre_readback)
    }

    #[cfg(test)]
    pub(super) fn diverge_public_post_readback_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        diverge_normalized_json_for_test(&mut self.public_post_readback)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Res03KernelDriverEvidence {
    raw_result: String,
    operation_trace: Vec<String>,
    public_pre_readback: String,
    public_post_readback: String,
    readback_request: String,
    interruption_classification: String,
    interruption_point: String,
    failure_code: String,
    failure_retryable: bool,
    failure_interruption: String,
    durable_pre_state: String,
    durable_post_state: String,
    retry_public_readback: Value,
    retry_planning_event_delta: u64,
    retry_role_event_delta: usize,
    cleanup: Res03ObservedCleanup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Res03PrivateControl {
    program_token: ProgramToken,
    readback_request: String,
}

impl Res03PrivateControl {
    pub(super) fn new(program_token: ProgramToken, readback_request: &str) -> Self {
        Self {
            program_token,
            readback_request: readback_request.to_owned(),
        }
    }
}

impl Res03KernelDriverEvidence {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }

    pub(super) fn interruption_classification(&self) -> &str {
        &self.interruption_classification
    }

    pub(super) fn interruption_point(&self) -> &str {
        &self.interruption_point
    }

    pub(super) fn failure_code(&self) -> &str {
        &self.failure_code
    }

    pub(super) const fn failure_retryable(&self) -> bool {
        self.failure_retryable
    }

    pub(super) fn failure_interruption(&self) -> &str {
        &self.failure_interruption
    }

    pub(super) fn durable_pre_state(&self) -> &str {
        &self.durable_pre_state
    }

    pub(super) fn durable_post_state(&self) -> &str {
        &self.durable_post_state
    }

    pub(super) const fn retry_public_readback(&self) -> &Value {
        &self.retry_public_readback
    }

    pub(super) const fn retry_planning_event_delta(&self) -> u64 {
        self.retry_planning_event_delta
    }

    pub(super) const fn retry_role_event_delta(&self) -> usize {
        self.retry_role_event_delta
    }

    pub(super) const fn cleanup(&self) -> &Res03ObservedCleanup {
        &self.cleanup
    }

    #[cfg(test)]
    pub(super) fn diverge_public_pre_readback_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        diverge_normalized_json_for_test(&mut self.public_pre_readback)
    }

    #[cfg(test)]
    pub(super) fn diverge_public_post_readback_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        diverge_normalized_json_for_test(&mut self.public_post_readback)
    }

    #[cfg(test)]
    pub(super) fn diverge_durable_post_readback_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        diverge_normalized_json_for_test(&mut self.durable_post_state)
    }
}

#[cfg(test)]
fn diverge_normalized_json_for_test(value: &mut String) -> Result<(), TopologyExecutionError> {
    let mut parsed: Value = serde_json::from_str(value)
        .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))?;
    let object = parsed.as_object_mut().ok_or_else(|| {
        TopologyExecutionError::PublicReadback(
            "normalized readback mutation requires a JSON object".into(),
        )
    })?;
    object.insert("actual_evidence_divergence".into(), Value::Bool(true));
    *value = serde_json::to_string(&parsed)
        .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))?;
    Ok(())
}

impl InvalidTopologyKernelDriverEvidence {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) const fn coordinator_edit_arguments(&self) -> &Value {
        &self.coordinator_edit_arguments
    }

    pub(super) const fn production_response(&self) -> &Value {
        &self.production_response
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }

    pub(super) const fn cleanup(&self) -> &CleanupReport {
        &self.cleanup
    }

    #[cfg(test)]
    pub(super) fn diverge_raw_target_for_test(&mut self) {
        self.raw_result = self
            .raw_result
            .replace("\"target\":\"P01\"", "\"target\":\"P99\"");
    }

    #[cfg(test)]
    pub(super) fn diverge_edge_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.mutate_post_readback_for_test(|readback| {
            readback["state"]["dependencies"]
                .as_array_mut()
                .expect("normalized dependencies array")
                .push(json!([4, 3]));
        })
    }

    #[cfg(test)]
    pub(super) fn diverge_generation_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.mutate_post_readback_for_test(|readback| {
            readback["assignments"][0]["generation"] = json!(99);
        })
    }

    #[cfg(test)]
    pub(super) fn diverge_cursor_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.mutate_post_readback_for_test(|readback| {
            readback["state"]["allocation_cursor"] = json!(99);
        })
    }

    #[cfg(test)]
    pub(super) fn diverge_post_state_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.mutate_post_readback_for_test(|readback| {
            readback["state"]["stage"] = json!("complete");
        })
    }

    #[cfg(test)]
    pub(super) fn omit_no_effect_readback_for_test(&mut self) {
        self.public_post_readback.clear();
    }

    #[cfg(test)]
    pub(super) fn apply_valid_document_half_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        self.mutate_post_readback_for_test(|readback| {
            readback["state"]["lifecycle_revision"] = json!(1);
            readback["document"]["generation"] = json!(2);
            readback["document"]["total_sections"] = json!(2);
            readback["document"]["sections"]
                .as_array_mut()
                .expect("normalized document sections")
                .push(json!({
                    "number": "02",
                    "heading": "Atomic section",
                    "body": "This section must roll back with the dependency edit.",
                    "kind": "narrative",
                    "archived": false,
                }));
            readback["document_unchanged"] = json!(false);
        })
    }

    #[cfg(test)]
    pub(super) fn apply_valid_dependency_half_for_test(
        &mut self,
    ) -> Result<(), TopologyExecutionError> {
        self.mutate_post_readback_for_test(|readback| {
            readback["state"]["lifecycle_revision"] = json!(1);
            readback["state"]["dependencies"] = json!([[2, 1]]);
            readback["assignments"][1]["dependencies"] = json!([1]);
        })
    }

    #[cfg(test)]
    fn mutate_post_readback_for_test(
        &mut self,
        mutation: impl FnOnce(&mut Value),
    ) -> Result<(), TopologyExecutionError> {
        let mut readback: Value = serde_json::from_str(&self.public_post_readback)
            .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))?;
        mutation(&mut readback);
        self.public_post_readback = serde_json::to_string(&readback)
            .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))?;
        Ok(())
    }
}

impl TopologyKernelDriverEvidence {
    pub(super) fn raw_result(&self) -> &str {
        &self.raw_result
    }

    pub(super) fn operation_trace(&self) -> &[String] {
        &self.operation_trace
    }

    pub(super) fn public_pre_readback(&self) -> &str {
        &self.public_pre_readback
    }

    pub(super) fn public_post_readback(&self) -> &str {
        &self.public_post_readback
    }

    pub(super) fn readback_request(&self) -> &str {
        &self.readback_request
    }

    pub(super) const fn cleanup(&self) -> &CleanupReport {
        &self.cleanup
    }

    #[cfg(test)]
    pub(super) fn diverge_raw_target_for_test(&mut self) {
        self.raw_result = self
            .raw_result
            .replace("\"target\":\"P01\"", "\"target\":\"P99\"");
    }

    #[cfg(test)]
    pub(super) fn diverge_public_readback_target_for_test(&mut self) {
        self.public_post_readback =
            self.public_post_readback
                .replacen("\"target\":\"P01\"", "\"target\":\"P99\"", 1);
    }

    #[cfg(test)]
    pub(super) fn remove_operation_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.operation_trace
            .pop()
            .ok_or(TopologyExecutionError::MissingExecutionEvidence)?;
        self.reencode_operations_for_test()
    }

    #[cfg(test)]
    pub(super) fn add_operation_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.operation_trace.push("coordinator_status".into());
        self.reencode_operations_for_test()
    }

    #[cfg(test)]
    pub(super) fn reorder_operations_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        if self.operation_trace.len() < 2 {
            return Err(TopologyExecutionError::MissingExecutionEvidence);
        }
        self.operation_trace.swap(0, 1);
        self.reencode_operations_for_test()
    }

    #[cfg(test)]
    fn reencode_operations_for_test(&mut self) -> Result<(), TopologyExecutionError> {
        self.raw_result =
            encode_raw_driver_result(&self.operation_trace, "P01", PublicResultClass::Success)?;
        Ok(())
    }
}

#[derive(Serialize)]
struct TopologyKernelReadback {
    target: String,
    stage: &'static str,
    allocation_cursor: u64,
    lifecycle_revision: u64,
    dependencies: Vec<[u16; 2]>,
    eligible: Vec<u16>,
    task_lifecycle: Vec<[String; 2]>,
    immediate_review_lifecycle: Vec<[String; 2]>,
    reservations: Vec<u16>,
}

#[derive(Serialize)]
struct InvalidAssignmentKernelReadback {
    task: u16,
    generation: u64,
    state: &'static str,
    dependencies: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct InvalidDocumentSectionKernelReadback {
    number: Option<String>,
    heading: String,
    body: String,
    kind: String,
    archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct InvalidDocumentKernelReadback {
    path: String,
    title: String,
    generation: u64,
    total_sections: u64,
    sections: Vec<InvalidDocumentSectionKernelReadback>,
}

#[derive(Serialize)]
struct InvalidTopologyKernelReadback {
    owner_client: String,
    owner_target: String,
    owner_workspace_matches_state: bool,
    state: TopologyKernelReadback,
    assignments: Vec<InvalidAssignmentKernelReadback>,
    accepted_basis_active: bool,
    candidate_active: bool,
    document: InvalidDocumentKernelReadback,
    document_unchanged: bool,
    foreign_project_unchanged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ReplanningKernelReadback {
    target: String,
    stage: String,
    allocation_cursor: u64,
    lifecycle_revision: u64,
    accepted_basis_active: bool,
    candidate_active: bool,
    candidate_review_state: Option<String>,
    candidate_review_matches_candidate: bool,
    interrupted_stage: Option<String>,
    task_one_state: String,
}

pub(super) fn prepare_topology_kernel_expectation(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<PreparedTopologyKernelExpectation, TopologyExecutionError> {
    if case.family() != CaseFamily::Topology || program.case_id() != case.id() {
        return Err(TopologyExecutionError::Program(
            "topology kernel expectation requires one matching TOP program".into(),
        ));
    }
    let tasks = TopologyTasks::new();
    let mut pre_oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    if program.descriptor().semantic == CaseSemantic::Top07 {
        pre_oracle
            .apply_proposed_batch(&[DependencyEdit::add(
                CoordinationIdentity::Task(tasks.identities[1]),
                CoordinationIdentity::Task(tasks.identities[0]),
            )])
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    }
    let final_oracle = predicted_final_oracle(program, &tasks, &pre_oracle)?;
    let (selected_tasks, accepted_count) = predicted_selected_tasks(program, &tasks, &pre_oracle)?;
    let operation_trace = expected_topology_transport_trace(program)?;
    let public_pre_readback = expected_kernel_readback(&pre_oracle, &tasks, &[], 0, 0, &[])?;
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
    let lifecycle_revision =
        u64::try_from(edit_calls + accepted_count * 7 + usize::from(accepted_count == 0))
            .map_err(|_| TopologyExecutionError::Oracle("predicted revision overflow".into()))?;
    let public_post_readback = expected_kernel_readback(
        &final_oracle,
        &tasks,
        &selected_tasks,
        accepted_count,
        lifecycle_revision,
        if accepted_count == 0 {
            &selected_tasks[..1]
        } else {
            &[]
        },
    )?;
    Ok(PreparedTopologyKernelExpectation {
        raw_result: encode_raw_driver_result(
            &operation_trace,
            "P01",
            expected_public_result_class(case.expected_result()),
        )?,
        operation_trace,
        public_pre_readback,
        public_post_readback,
        readback_request: program.required_readback().to_owned(),
    })
}

pub(super) fn execute_topology_for_kernel(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<TopologyKernelDriverEvidence, TopologyExecutionError> {
    let (receipt, transport_trace) =
        TopologyCaseExecution::start(case, program, None)?.execute_with_transport_trace()?;
    let operation_trace = transport_trace;
    Ok(TopologyKernelDriverEvidence {
        raw_result: encode_raw_driver_result(
            &operation_trace,
            &receipt.result().target,
            receipt.result().class,
        )?,
        operation_trace,
        public_pre_readback: actual_kernel_readback(receipt.pre_readback())?,
        public_post_readback: actual_kernel_readback(receipt.post_readback())?,
        readback_request: receipt.required_readback().to_owned(),
        cleanup: receipt.cleanup().clone(),
    })
}

pub(super) fn prepare_invalid_topology_kernel_expectation(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<PreparedInvalidTopologyKernelExpectation, TopologyExecutionError> {
    if case.family() != CaseFamily::InvalidTopology || program.case_id() != case.id() {
        return Err(TopologyExecutionError::Program(
            "invalid topology kernel expectation requires one matching NEG program".into(),
        ));
    }
    let tasks = TopologyTasks::new();
    let (pre_oracle, oracle_expectation) = invalid_oracle_expectation(case, program, &tasks)?;
    let mut post_oracle = pre_oracle.clone();
    if case.expected_result() == ExpectedResult::Success {
        let edits = program
            .requests()
            .filter_map(|request| match request {
                PublicRequestShape::DependencyEdit(edit) => Some(edit.edits),
                _ => None,
            })
            .flatten()
            .map(|mutation| oracle_edit_for_any(&tasks, mutation))
            .collect::<Result<Vec<_>, _>>()?;
        post_oracle
            .apply_proposed_batch(&edits)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    }
    if post_oracle.edges() != oracle_expectation.expected_edges()
        || post_oracle.eligible_tasks() != oracle_expectation.expected_eligible()
    {
        return Err(TopologyExecutionError::Oracle(
            "invalid topology kernel expectation diverged before transport".into(),
        ));
    }

    let operation_trace = expected_invalid_topology_transport_trace(program);
    let public_pre_readback = expected_invalid_kernel_readback(&pre_oracle, &tasks, program, 0)?;
    let public_post_readback = expected_invalid_kernel_readback(
        &post_oracle,
        &tasks,
        program,
        u64::from(program.descriptor().semantic == CaseSemantic::Neg01),
    )?;
    let class = match case.expected_result() {
        ExpectedResult::Success => PublicResultClass::Success,
        ExpectedResult::CoordinationRejected => PublicResultClass::CoordinationRejected,
        ExpectedResult::StaleGeneration => PublicResultClass::StaleGeneration {
            expected: 0,
            observed: 1,
        },
        other => {
            return Err(TopologyExecutionError::Program(format!(
                "unsupported invalid topology result {other:?}"
            )));
        }
    };
    Ok(PreparedInvalidTopologyKernelExpectation {
        raw_result: encode_raw_driver_result(&operation_trace, "P01", class)?,
        operation_trace,
        public_pre_readback,
        public_post_readback,
        readback_request: program.required_readback().to_owned(),
    })
}

pub(super) fn execute_invalid_topology_for_kernel(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<InvalidTopologyKernelDriverEvidence, TopologyExecutionError> {
    let execution = execute_invalid_topology_case_with_evidence(case, program)?;
    Ok(InvalidTopologyKernelDriverEvidence {
        raw_result: encode_raw_driver_result(
            &execution.operation_trace,
            &execution.result.target,
            execution.result.class,
        )?,
        operation_trace: execution.operation_trace,
        coordinator_edit_arguments: execution.coordinator_edit_arguments,
        production_response: execution.production_response,
        public_pre_readback: actual_invalid_kernel_readback(
            &execution.pre_readback,
            &execution.pre_document,
            execution.document_unchanged,
            execution.foreign_project_unchanged,
        )?,
        public_post_readback: actual_invalid_kernel_readback(
            &execution.post_readback,
            &execution.post_document,
            execution.document_unchanged,
            execution.foreign_project_unchanged,
        )?,
        readback_request: program.required_readback().to_owned(),
        cleanup: execution.cleanup,
    })
}

pub(super) fn prepare_replanning_kernel_expectation(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<PreparedReplanningKernelExpectation, TopologyExecutionError> {
    if case.family() != CaseFamily::Replanning || program.case_id() != case.id() {
        return Err(TopologyExecutionError::Program(
            "replanning kernel expectation requires one matching RPL program".into(),
        ));
    }
    let operation_trace = program
        .result_operations()
        .into_iter()
        .map(|operation| operation.tool().to_owned())
        .collect::<Vec<_>>();
    let (public_pre_readback, public_post_readback) =
        expected_replanning_kernel_readbacks(program)?;
    Ok(PreparedReplanningKernelExpectation {
        raw_result: encode_raw_driver_result(
            &operation_trace,
            "P01",
            expected_public_result_class(case.expected_result()),
        )?,
        operation_trace,
        public_pre_readback,
        public_post_readback,
        readback_request: program.required_readback().to_owned(),
    })
}

pub(super) fn execute_replanning_for_kernel(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<ReplanningKernelDriverEvidence, TopologyExecutionError> {
    if case.family() != CaseFamily::Replanning || program.case_id() != case.id() {
        return Err(TopologyExecutionError::Program(
            "replanning kernel driver requires one matching RPL program".into(),
        ));
    }
    let tasks = TopologyTasks::new();
    let label = format!("p04-c07-t05-{}", case.id().as_str().to_lowercase());
    let mut scenario = LifecycleScenario::new(&label, REPLANNING_RERUN).map_err(fixture)?;
    establish_four_task_project(&mut scenario, "P01")?;
    let semantic = program.descriptor().semantic;
    let active_worker = (semantic == CaseSemantic::Rpl02)
        .then(|| reserve_replanning_worker(&mut scenario))
        .transpose()?;
    let prepared = prepare_and_execute_replanning_row(
        &mut scenario,
        &tasks,
        semantic,
        active_worker.as_ref(),
    )?;
    let pre_readback = captured_readback(&prepared.pre_status, &tasks, 0)?;
    let (transport_result, post_status) = prepared.execute(&mut scenario, &tasks)?;
    let post_readback = captured_readback(
        &post_status,
        &tasks,
        u64::from(semantic == CaseSemantic::Rpl01),
    )?;
    let repeated = scenario.status("P01").map_err(fixture)?;
    if repeated != post_status {
        return Err(TopologyExecutionError::PublicReadback(
            "replanning final status was not byte-stable".into(),
        ));
    }
    let operation_trace = transport_result.operation_names.clone();
    let raw_result = encode_raw_driver_result(
        &operation_trace,
        &transport_result.target,
        transport_result.class,
    )?;
    let public_pre_readback = actual_replanning_kernel_readback(&pre_readback, &tasks)?;
    let public_post_readback = actual_replanning_kernel_readback(&post_readback, &tasks)?;
    let workspace = pre_readback.workspace.clone();
    let cleanup = scenario.finish_with_cleanup_report().map_err(fixture)?;
    Ok(ReplanningKernelDriverEvidence {
        raw_result,
        operation_trace,
        public_pre_readback,
        public_post_readback,
        readback_request: program.required_readback().to_owned(),
        cleanup: CleanupReport {
            owner: label,
            workspace,
            spawned_processes: cleanup.spawned_processes,
            database_residue: cleanup.database_residue,
        },
    })
}

pub(super) fn prepare_res03_kernel_expectation(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<PreparedRes03KernelExpectation, TopologyExecutionError> {
    if case.family() != CaseFamily::Resumption
        || case.id().as_str() != "RES-03"
        || program.case_id() != case.id()
    {
        return Err(TopologyExecutionError::Program(
            "RES-03 kernel expectation requires the reviewed resumption program".into(),
        ));
    }
    let operation_trace = program
        .result_operations()
        .into_iter()
        .map(|operation| operation.tool().to_owned())
        .collect::<Vec<_>>();
    let readback = serialize_replanning_kernel_readback(ReplanningKernelReadback {
        target: "P02".into(),
        stage: "implementation".into(),
        allocation_cursor: 2,
        lifecycle_revision: 0,
        accepted_basis_active: true,
        candidate_active: false,
        candidate_review_state: None,
        candidate_review_matches_candidate: false,
        interrupted_stage: None,
        task_one_state: "checked_out".into(),
    })?;
    Ok(PreparedReplanningKernelExpectation {
        raw_result: encode_raw_driver_result(
            &operation_trace,
            "P02",
            PublicResultClass::RetryableBackendFailure,
        )?,
        operation_trace,
        public_pre_readback: readback.clone(),
        public_post_readback: readback,
        readback_request: program.required_readback().to_owned(),
    })
}

pub(super) fn execute_res03_for_kernel(
    control: &Res03PrivateControl,
) -> Result<Res03KernelDriverEvidence, TopologyExecutionError> {
    let mut tasks = TopologyTasks::new();
    tasks.paths = [1_u16, 2, 3, 4].map(|number| format!("P02/I01/S01/C01/T{number:02}"));
    let execution = execute_res03_private_artifact(&control.program_token, &tasks)?;
    let operation_trace = execution.evidence.result.operation_names.clone();
    Ok(Res03KernelDriverEvidence {
        raw_result: encode_raw_driver_result(
            &operation_trace,
            execution.evidence.result.target.as_str(),
            execution.evidence.result.class,
        )?,
        operation_trace,
        public_pre_readback: actual_replanning_kernel_readback(
            &execution.evidence.pre_readback,
            &tasks,
        )?,
        public_post_readback: actual_replanning_kernel_readback(
            &execution.evidence.post_readback,
            &tasks,
        )?,
        readback_request: control.readback_request.clone(),
        interruption_classification: execution.artifact.interruption_classification.clone(),
        interruption_point: execution.artifact.interruption_point.clone(),
        failure_code: execution.artifact.failure.code.clone(),
        failure_retryable: execution.artifact.failure.retryable,
        failure_interruption: execution.artifact.failure.interruption.clone(),
        durable_pre_state: serde_json::to_string(&execution.artifact.pre_state)
            .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?,
        durable_post_state: serde_json::to_string(&execution.artifact.post_state)
            .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?,
        retry_public_readback: execution.artifact.retry_state.public.clone(),
        retry_planning_event_delta: execution.artifact.retry_planning_event_delta,
        retry_role_event_delta: execution.artifact.retry_role_event_delta,
        cleanup: execution.cleanup,
    })
}

fn expected_replanning_kernel_readbacks(
    program: &ValidatedPublicProgram,
) -> Result<(String, String), TopologyExecutionError> {
    let (pre, post) = match program.descriptor().semantic {
        CaseSemantic::Rpl01 => (
            ReplanningKernelReadback {
                target: "P01".into(),
                stage: "implementation".into(),
                allocation_cursor: 8,
                lifecycle_revision: 0,
                accepted_basis_active: true,
                candidate_active: false,
                candidate_review_state: None,
                candidate_review_matches_candidate: false,
                interrupted_stage: None,
                task_one_state: "pending".into(),
            },
            ReplanningKernelReadback {
                target: "P01".into(),
                stage: "replanning_review".into(),
                allocation_cursor: 8,
                lifecycle_revision: 1,
                accepted_basis_active: true,
                candidate_active: true,
                candidate_review_state: Some("checked_out".into()),
                candidate_review_matches_candidate: true,
                interrupted_stage: Some("implementation".into()),
                task_one_state: "pending".into(),
            },
        ),
        CaseSemantic::Rpl02 => {
            let state = ReplanningKernelReadback {
                target: "P01".into(),
                stage: "replanning_review".into(),
                allocation_cursor: 8,
                lifecycle_revision: 0,
                accepted_basis_active: true,
                candidate_active: true,
                candidate_review_state: Some("pending".into()),
                candidate_review_matches_candidate: true,
                interrupted_stage: Some("implementation".into()),
                task_one_state: "checked_out".into(),
            };
            (state.clone(), state)
        }
        CaseSemantic::Rpl03 => {
            let state = ReplanningKernelReadback {
                target: "P01".into(),
                stage: "replanning_review".into(),
                allocation_cursor: 8,
                lifecycle_revision: 0,
                accepted_basis_active: true,
                candidate_active: true,
                candidate_review_state: Some("pending".into()),
                candidate_review_matches_candidate: true,
                interrupted_stage: Some("implementation".into()),
                task_one_state: "pending".into(),
            };
            (state.clone(), state)
        }
        other => {
            return Err(TopologyExecutionError::Program(format!(
                "non-RPL semantic {other:?} reached replanning expectation preparation"
            )));
        }
    };
    Ok((
        serialize_replanning_kernel_readback(pre)?,
        serialize_replanning_kernel_readback(post)?,
    ))
}

fn actual_replanning_kernel_readback(
    readback: &CapturedPublicReadback,
    tasks: &TopologyTasks,
) -> Result<String, TopologyExecutionError> {
    let candidate = readback.state.planning.candidate_snapshot_id.as_deref();
    let review = readback.state.planning.review_assignment.as_ref();
    serialize_replanning_kernel_readback(ReplanningKernelReadback {
        target: readback.target.clone(),
        stage: readback.state.stage.clone(),
        allocation_cursor: readback.state.allocation_cursor,
        lifecycle_revision: readback.state.lifecycle_revision,
        accepted_basis_active: readback.state.planning.accepted_snapshot_id.is_some(),
        candidate_active: candidate.is_some()
            && readback.state.planning.candidate_snapshot.is_some(),
        candidate_review_state: candidate
            .and_then(|_| review.map(|assignment| assignment.state.clone())),
        candidate_review_matches_candidate: candidate.is_some_and(|candidate| {
            review.is_some_and(|assignment| assignment.context_key == candidate)
        }),
        interrupted_stage: readback.state.planning.interrupted_stage.clone(),
        task_one_state: readback
            .state
            .task_lifecycle
            .get(&tasks.identities[0])
            .cloned()
            .ok_or_else(|| {
                TopologyExecutionError::PublicReadback(
                    "replanning readback omitted task one lifecycle".into(),
                )
            })?,
    })
}

fn serialize_replanning_kernel_readback(
    readback: ReplanningKernelReadback,
) -> Result<String, TopologyExecutionError> {
    serde_json::to_string(&readback)
        .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))
}

fn expected_invalid_topology_transport_trace(program: &ValidatedPublicProgram) -> Vec<String> {
    let mut trace = vec![
        PublicOperation::CoordinatorStatus.tool().to_owned(),
        "document_read".to_owned(),
    ];
    if program.descriptor().semantic == CaseSemantic::Neg09 {
        trace.push(PublicOperation::CoordinatorStatus.tool().to_owned());
    }
    trace.extend([
        PublicOperation::CoordinatorEdit.tool().to_owned(),
        PublicOperation::CoordinatorStatus.tool().to_owned(),
        PublicOperation::CoordinatorStatus.tool().to_owned(),
        "document_read".to_owned(),
    ]);
    if program.descriptor().semantic == CaseSemantic::Neg09 {
        trace.push(PublicOperation::CoordinatorStatus.tool().to_owned());
    }
    trace
}

fn expected_invalid_kernel_readback(
    oracle: &OracleDependencyGraph,
    tasks: &TopologyTasks,
    program: &ValidatedPublicProgram,
    lifecycle_revision: u64,
) -> Result<String, TopologyExecutionError> {
    let semantic = program.descriptor().semantic;
    let accepted = semantic == CaseSemantic::Neg11;
    let checked_out = semantic == CaseSemantic::Neg12;
    let task_state = |task: TaskIdentity| {
        if accepted && matches!(task.task_number(), 1 | 2) {
            "accepted"
        } else if checked_out && task.task_number() == 1 {
            "checked_out"
        } else {
            "pending"
        }
    };
    let review_state = |task: TaskIdentity| {
        if accepted && matches!(task.task_number(), 1 | 2) {
            "accepted"
        } else {
            "not_started"
        }
    };
    let state = TopologyKernelReadback {
        target: "P01".into(),
        stage: if checked_out {
            "replanning_review"
        } else {
            "implementation"
        },
        allocation_cursor: if semantic == CaseSemantic::Neg09 {
            16
        } else {
            8
        },
        lifecycle_revision,
        dependencies: oracle
            .edges()
            .iter()
            .map(|edge| {
                [
                    edge.target().task_number(),
                    edge.prerequisite().task_number(),
                ]
            })
            .collect(),
        eligible: oracle
            .eligible_tasks()
            .into_iter()
            .map(TaskIdentity::task_number)
            .collect(),
        task_lifecycle: tasks
            .identities
            .iter()
            .copied()
            .map(|task| [task.task_number().to_string(), task_state(task).to_owned()])
            .collect(),
        immediate_review_lifecycle: tasks
            .identities
            .iter()
            .copied()
            .map(|task| {
                [
                    task.task_number().to_string(),
                    review_state(task).to_owned(),
                ]
            })
            .collect(),
        reservations: if checked_out { vec![1] } else { Vec::new() },
    };
    let assignments = tasks
        .identities
        .iter()
        .copied()
        .map(|task| InvalidAssignmentKernelReadback {
            task: task.task_number(),
            generation: 1,
            state: task_state(task),
            dependencies: oracle
                .dependencies(task)
                .expect("fixed task remains in invalid topology oracle")
                .into_iter()
                .map(TaskIdentity::task_number)
                .collect(),
        })
        .collect();
    serialize_invalid_kernel_readback(InvalidTopologyKernelReadback {
        owner_client: CLIENT.into(),
        owner_target: "P01".into(),
        owner_workspace_matches_state: true,
        state,
        assignments,
        accepted_basis_active: true,
        candidate_active: checked_out,
        document: expected_invalid_document_readback(program, tasks)?,
        document_unchanged: true,
        foreign_project_unchanged: true,
    })
}

fn actual_invalid_kernel_readback(
    readback: &NormalizedPublicReadback,
    document: &InvalidDocumentKernelReadback,
    document_unchanged: bool,
    foreign_project_unchanged: bool,
) -> Result<String, TopologyExecutionError> {
    let state = actual_kernel_readback_value(readback);
    let assignments = readback
        .state
        .assignments
        .iter()
        .map(|(task, assignment)| InvalidAssignmentKernelReadback {
            task: task.task_number(),
            generation: assignment.generation,
            state: match assignment.state {
                super::dependency_replanning_receipt::NormalizedActionState::Pending => "pending",
                super::dependency_replanning_receipt::NormalizedActionState::CheckedOut => {
                    "checked_out"
                }
                super::dependency_replanning_receipt::NormalizedActionState::Completed => {
                    "completed"
                }
                super::dependency_replanning_receipt::NormalizedActionState::Accepted => "accepted",
                super::dependency_replanning_receipt::NormalizedActionState::Returned => "returned",
                super::dependency_replanning_receipt::NormalizedActionState::Invalidated => {
                    "invalidated"
                }
            },
            dependencies: assignment
                .dependencies
                .iter()
                .map(|path| numeric_task(path).unwrap_or(u16::MAX))
                .collect(),
        })
        .collect();
    serialize_invalid_kernel_readback(InvalidTopologyKernelReadback {
        owner_client: readback.owner.client.clone(),
        owner_target: readback.owner.target.clone(),
        owner_workspace_matches_state: readback.owner.workspace == readback.state.workspace,
        state,
        assignments,
        accepted_basis_active: readback.state.planning.accepted_snapshot_id.is_some(),
        candidate_active: readback.state.planning.candidate_snapshot_id.is_some(),
        document: document.clone(),
        document_unchanged,
        foreign_project_unchanged,
    })
}

fn expected_invalid_document_readback(
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
) -> Result<InvalidDocumentKernelReadback, TopologyExecutionError> {
    let path = invalid_target_path(program, tasks)?;
    let task = numeric_task(&path).ok_or_else(|| {
        TopologyExecutionError::Oracle(format!("invalid topology target is not a task: {path}"))
    })?;
    Ok(InvalidDocumentKernelReadback {
        path: path.clone(),
        title: format!("Topology Task {task:02}"),
        generation: 1,
        total_sections: 1,
        sections: vec![InvalidDocumentSectionKernelReadback {
            number: Some("01".into()),
            heading: "Objective".into(),
            body: format!("Complete {path}."),
            kind: "objective".into(),
            archived: false,
        }],
    })
}

fn actual_invalid_document_readback(
    document: &Value,
) -> Result<InvalidDocumentKernelReadback, TopologyExecutionError> {
    let content = document.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("document read omitted structuredContent".into())
    })?;
    let sections = required_array(content, "/sections")?
        .iter()
        .map(|section| {
            Ok(InvalidDocumentSectionKernelReadback {
                number: section
                    .get("number")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                heading: required_str(section, "/heading")?.to_owned(),
                body: required_str(section, "/body")?.to_owned(),
                kind: required_str(section, "/kind")?.to_owned(),
                archived: section
                    .get("archived")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| {
                        TopologyExecutionError::PublicReadback(
                            "document section omitted archived state".into(),
                        )
                    })?,
            })
        })
        .collect::<Result<Vec<_>, TopologyExecutionError>>()?;
    Ok(InvalidDocumentKernelReadback {
        path: required_str(content, "/path")?.to_owned(),
        title: required_str(content, "/title")?.to_owned(),
        generation: required_u64(content, "/generation")?,
        total_sections: required_u64(content, "/total_sections")?,
        sections,
    })
}

fn serialize_invalid_kernel_readback(
    readback: InvalidTopologyKernelReadback,
) -> Result<String, TopologyExecutionError> {
    serde_json::to_string(&readback)
        .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))
}

fn expected_topology_transport_trace(
    program: &ValidatedPublicProgram,
) -> Result<Vec<String>, TopologyExecutionError> {
    let mut trace = vec![PublicOperation::CoordinatorStatus.tool().to_owned()];
    if program.descriptor().semantic == CaseSemantic::Top07 {
        trace.extend([
            PublicOperation::CoordinatorStatus.tool().to_owned(),
            PublicOperation::CoordinatorEdit.tool().to_owned(),
            PublicOperation::CoordinatorStatus.tool().to_owned(),
        ]);
    }

    for request in program.requests() {
        if let PublicRequestShape::DependencyEdit(edit) = request {
            for _ in emitted_edit_calls(&edit.edits)? {
                push_operation_with_readback(&mut trace, PublicOperation::CoordinatorEdit);
            }
        }
    }

    let accepted_count = match program.descriptor().semantic {
        CaseSemantic::Top01 | CaseSemantic::Top07 | CaseSemantic::Top08 | CaseSemantic::Top10 => {
            push_operation_with_readback(&mut trace, PublicOperation::CoordinatorNext);
            0
        }
        CaseSemantic::Top02 | CaseSemantic::Top05 | CaseSemantic::Top06 | CaseSemantic::Top09 => 1,
        CaseSemantic::Top03 | CaseSemantic::Top04 => 2,
        semantic => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T03 semantic {semantic:?} reached topology trace preparation"
            )));
        }
    };
    for _ in 0..accepted_count {
        for operation in [
            PublicOperation::CoordinatorNext,
            PublicOperation::CoordinatorPrompt,
            PublicOperation::CoordinatorVerify,
            PublicOperation::CoordinatorSubmit,
            PublicOperation::CoordinatorNext,
            PublicOperation::CoordinatorPrompt,
            PublicOperation::CoordinatorVerify,
            PublicOperation::CoordinatorSubmit,
            PublicOperation::CoordinatorNext,
            PublicOperation::CoordinatorSubmit,
        ] {
            push_operation_with_readback(&mut trace, operation);
        }
    }
    trace.extend([
        PublicOperation::CoordinatorStatus.tool().to_owned(),
        PublicOperation::CoordinatorStatus.tool().to_owned(),
    ]);
    Ok(trace)
}

fn push_operation_with_readback(trace: &mut Vec<String>, operation: PublicOperation) {
    trace.push(operation.tool().to_owned());
    trace.push(PublicOperation::CoordinatorStatus.tool().to_owned());
}

fn expected_public_result_class(result: ExpectedResult) -> PublicResultClass {
    match result {
        ExpectedResult::Success => PublicResultClass::Success,
        ExpectedResult::CoordinationRejected => PublicResultClass::CoordinationRejected,
        ExpectedResult::StaleGeneration => PublicResultClass::StaleGeneration {
            expected: 0,
            observed: 0,
        },
        ExpectedResult::AuthorizationDenied => PublicResultClass::AuthorizationDenied,
        ExpectedResult::RetryableBackendFailure => PublicResultClass::RetryableBackendFailure,
    }
}

fn encode_raw_driver_result(
    operations: &[String],
    target: &str,
    class: PublicResultClass,
) -> Result<String, TopologyExecutionError> {
    let operations = serde_json::to_string(operations)
        .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?;
    let target = serde_json::to_string(target)
        .map_err(|error| TopologyExecutionError::Receipt(error.to_string()))?;
    let class = match class {
        PublicResultClass::Success => "{\"kind\":\"success\"}".to_owned(),
        PublicResultClass::CoordinationRejected => {
            "{\"kind\":\"coordination_rejected\"}".to_owned()
        }
        PublicResultClass::StaleGeneration { expected, observed } => format!(
            "{{\"kind\":\"stale_generation\",\"expected\":{expected},\"observed\":{observed}}}"
        ),
        PublicResultClass::RetryableBackendFailure => {
            "{\"kind\":\"retryable_backend_failure\"}".to_owned()
        }
        PublicResultClass::AuthorizationDenied => {
            return Err(TopologyExecutionError::Receipt(
                "authorization_denied is outside RawDriverResult's closed class domain".into(),
            ));
        }
    };
    Ok(format!(
        "{{\"operations\":{operations},\"target\":{target},\"class\":{class}}}"
    ))
}

fn expected_kernel_readback(
    oracle: &OracleDependencyGraph,
    tasks: &TopologyTasks,
    selected_tasks: &[TaskIdentity],
    accepted_count: usize,
    lifecycle_revision: u64,
    reservations: &[TaskIdentity],
) -> Result<String, TopologyExecutionError> {
    let accepted = selected_tasks
        .iter()
        .take(accepted_count)
        .copied()
        .collect::<BTreeSet<_>>();
    let reserved = reservations.iter().copied().collect::<BTreeSet<_>>();
    let task_lifecycle = tasks
        .identities
        .iter()
        .map(|task| {
            let state = if accepted.contains(task) {
                "accepted"
            } else if reserved.contains(task) {
                "checked_out"
            } else {
                "pending"
            };
            [task.task_number().to_string(), state.to_owned()]
        })
        .collect();
    let immediate_review_lifecycle = tasks
        .identities
        .iter()
        .map(|task| {
            let state = if accepted.contains(task) {
                "accepted"
            } else {
                "not_started"
            };
            [task.task_number().to_string(), state.to_owned()]
        })
        .collect();
    serialize_kernel_readback(TopologyKernelReadback {
        target: "P01".into(),
        stage: "implementation",
        allocation_cursor: 8,
        lifecycle_revision,
        dependencies: oracle
            .edges()
            .iter()
            .map(|edge| {
                [
                    edge.target().task_number(),
                    edge.prerequisite().task_number(),
                ]
            })
            .collect(),
        eligible: oracle
            .eligible_tasks()
            .into_iter()
            .map(TaskIdentity::task_number)
            .collect(),
        task_lifecycle,
        immediate_review_lifecycle,
        reservations: reservations
            .iter()
            .copied()
            .map(TaskIdentity::task_number)
            .collect(),
    })
}

fn actual_kernel_readback(
    readback: &NormalizedPublicReadback,
) -> Result<String, TopologyExecutionError> {
    serialize_kernel_readback(actual_kernel_readback_value(readback))
}

fn actual_kernel_readback_value(readback: &NormalizedPublicReadback) -> TopologyKernelReadback {
    TopologyKernelReadback {
        target: readback.state.target.clone(),
        stage: normalized_stage_name(readback.state.stage),
        allocation_cursor: readback.state.allocation_cursor,
        lifecycle_revision: readback.state.lifecycle_revision,
        dependencies: readback
            .state
            .dependencies
            .iter()
            .map(|edge| {
                [
                    edge.target().task_number(),
                    edge.prerequisite().task_number(),
                ]
            })
            .collect(),
        eligible: readback
            .state
            .eligible
            .iter()
            .copied()
            .map(TaskIdentity::task_number)
            .collect(),
        task_lifecycle: readback
            .state
            .task_lifecycle
            .iter()
            .map(|(task, state)| {
                [
                    task.task_number().to_string(),
                    task_lifecycle_name(*state).to_owned(),
                ]
            })
            .collect(),
        immediate_review_lifecycle: readback
            .state
            .immediate_review_lifecycle
            .iter()
            .map(|(task, state)| {
                [
                    task.task_number().to_string(),
                    review_lifecycle_name(*state).to_owned(),
                ]
            })
            .collect(),
        reservations: readback
            .state
            .reservations
            .iter()
            .copied()
            .map(TaskIdentity::task_number)
            .collect(),
    }
}

fn serialize_kernel_readback(
    readback: TopologyKernelReadback,
) -> Result<String, TopologyExecutionError> {
    serde_json::to_string(&readback)
        .map_err(|error| TopologyExecutionError::PublicReadback(error.to_string()))
}

fn normalized_stage_name(
    stage: super::dependency_replanning_receipt::NormalizedStage,
) -> &'static str {
    use super::dependency_replanning_receipt::NormalizedStage;
    match stage {
        NormalizedStage::Planning => "planning",
        NormalizedStage::Implementation => "implementation",
        NormalizedStage::ImmediateReview => "immediate_review",
        NormalizedStage::ReplanningReview => "replanning_review",
        NormalizedStage::Interrupted => "interrupted",
        NormalizedStage::Complete => "complete",
    }
}

fn task_lifecycle_name(state: TaskLifecycleState) -> &'static str {
    match state {
        TaskLifecycleState::Pending => "pending",
        TaskLifecycleState::CheckedOut => "checked_out",
        TaskLifecycleState::Completed => "completed",
        TaskLifecycleState::Accepted => "accepted",
        TaskLifecycleState::Returned => "returned",
        TaskLifecycleState::Invalidated => "invalidated",
    }
}

fn review_lifecycle_name(state: ReviewLifecycleState) -> &'static str {
    match state {
        ReviewLifecycleState::NotStarted => "not_started",
        ReviewLifecycleState::Pending => "pending",
        ReviewLifecycleState::CheckedOut => "checked_out",
        ReviewLifecycleState::Completed => "completed",
        ReviewLifecycleState::Accepted => "accepted",
        ReviewLifecycleState::Invalidated => "invalidated",
    }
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
struct PreparedTopologyIntent {
    case_id: String,
    program_id: super::dependency_replanning_program::ProgramId,
    expected_final_edges: BTreeSet<DependencyEdge>,
    expected_final_eligible: Vec<TaskIdentity>,
    prepared: bool,
    committed: bool,
    observation: PreparedObservationClosure,
    capture_relations: BTreeMap<ObservationRelation, IntentCaptureRelation>,
}

#[derive(Debug, Default)]
struct ClosureGatedTopologyTransport {
    sequence: Vec<&'static str>,
}

impl ClosureGatedTopologyTransport {
    fn record<T>(
        &mut self,
        receipt_intent: &PreparedTopologyIntent,
        operation: PublicOperation,
        send: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, TopologyExecutionError> {
        receipt_intent.require_transport_ready()?;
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

impl PreparedTopologyIntent {
    fn prepare(
        case: &MatrixCase,
        program: &ValidatedPublicProgram,
        final_oracle: &OracleDependencyGraph,
        selected_tasks: &[TaskIdentity],
        accepted_count: usize,
    ) -> Result<Self, TopologyExecutionError> {
        if case.id() != program.case_id() {
            return Err(TopologyExecutionError::Receipt(
                "topology receipt intent case/program mismatch".into(),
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
            committed: false,
            observation: PreparedObservationClosure::new(),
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
        if !self.prepared || self.committed {
            return Err(TopologyExecutionError::Receipt(
                "topology transport attempted without one pending pre-transport receipt intent"
                    .into(),
            ));
        }
        Ok(())
    }

    fn require_transport_ready(&self) -> Result<(), TopologyExecutionError> {
        self.require_pending()?;
        let phase = self.observation.phase();
        if phase != ObservationClosurePhase::Pending {
            return Err(
                TopologyExecutionError::ObservationNotPendingBeforeTransport {
                    phase,
                    committed_receipt: self.observation.committed_receipt().is_some(),
                },
            );
        }
        Ok(())
    }

    fn commit(
        &mut self,
        receipt: &AuthoritativeTestReceipt,
        oracle: &OracleDependencyGraph,
    ) -> Result<(), TopologyExecutionError> {
        self.require_pending()?;
        if receipt.case_id() != self.case_id
            || receipt.program_id() != &self.program_id
            || oracle.edges() != &self.expected_final_edges
            || oracle.eligible_tasks() != self.expected_final_eligible
        {
            return Err(TopologyExecutionError::Receipt(
                "receipt did not satisfy the immutable pre-transport topology intent".into(),
            ));
        }
        self.committed = true;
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
    case: &'a MatrixCase,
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
    evidence_mutation: Option<TopologyExpectationMutation>,
    lifecycle_revision: u64,
    receipt_intent: PreparedTopologyIntent,
    transport: ClosureGatedTopologyTransport,
    edit_checkpoints: usize,
    mutation_applied: bool,
}

fn registered_program<'a>(
    programs: &'a DependencyReplanningPrograms,
    case: &MatrixCase,
) -> Result<&'a ValidatedPublicProgram, TopologyExecutionError> {
    let case_id = case.id().as_str();
    if !RUNNER_CASE_IDS.contains(&case_id.as_str()) {
        return Err(TopologyExecutionError::Program(format!(
            "unregistered C05 case {case_id}"
        )));
    }
    programs
        .program(&case_id)
        .ok_or_else(|| TopologyExecutionError::Program(format!("missing program for {case_id}")))
}

pub(super) fn execute_valid_topology(
    matrix: &DependencyReplanningMatrix,
    programs: &DependencyReplanningPrograms,
) -> Result<Vec<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let topology = matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Topology)
        .collect::<Vec<_>>();
    if topology.len() != 10 {
        return Err(TopologyExecutionError::Matrix(format!(
            "expected ten topology rows, found {}",
            topology.len()
        )));
    }
    let mut receipts = Vec::with_capacity(topology.len());
    for case in topology {
        let program = registered_program(programs, case)?;
        let execution = TopologyCaseExecution::start(case, program, None)?;
        receipts.push(execution.execute()?);
    }
    if receipts.len() != 10 {
        return Err(TopologyExecutionError::MissingExecutionEvidence);
    }
    Ok(receipts)
}

pub(super) fn execute_reviewed_topology()
-> Result<Vec<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    execute_valid_topology(&matrix, &programs)
}

pub(super) struct RetainedLegacyC05Execution {
    pub(super) family: CaseFamily,
    pub(super) receipt: AuthoritativeTestReceipt,
    pub(super) operation_trace: Vec<String>,
    pub(super) pre_document: Option<Value>,
    pub(super) post_document: Option<Value>,
    pub(super) document_unchanged: Option<bool>,
    pub(super) foreign_project_unchanged: Option<bool>,
    pub(super) interruption: Option<(String, String)>,
    pub(super) cleanup_closed: bool,
}

pub(super) fn execute_retained_legacy_c05_product_cases()
-> Result<Vec<RetainedLegacyC05Execution>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let mut executions = Vec::with_capacity(28);

    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Topology)
    {
        let program = registered_program(&programs, case)?;
        let (receipt, operation_trace) =
            TopologyCaseExecution::start(case, program, None)?.execute_with_transport_trace()?;
        let cleanup_closed =
            receipt.cleanup().spawned_processes == 0 && receipt.cleanup().database_residue == 0;
        executions.push(RetainedLegacyC05Execution {
            family: CaseFamily::Topology,
            receipt,
            operation_trace,
            pre_document: None,
            post_document: None,
            document_unchanged: None,
            foreign_project_unchanged: None,
            interruption: None,
            cleanup_closed,
        });
    }

    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::InvalidTopology)
    {
        let program = registered_program(&programs, case)?;
        let execution = execute_invalid_topology_case_with_evidence(case, program)?;
        let receipt = execution.receipt.ok_or_else(|| {
            TopologyExecutionError::Receipt(format!(
                "retained legacy execution produced no receipt for {}",
                case.id().as_str()
            ))
        })?;
        let cleanup_closed =
            receipt.cleanup().spawned_processes == 0 && receipt.cleanup().database_residue == 0;
        executions.push(RetainedLegacyC05Execution {
            family: CaseFamily::InvalidTopology,
            receipt,
            operation_trace: execution.operation_trace,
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

    for case in matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Replanning)
    {
        let program = registered_program(&programs, case)?;
        let receipt = execute_replanning_case(case, program)?;
        let operation_trace = receipt.result().operation_names.clone();
        let cleanup_closed =
            receipt.cleanup().spawned_processes == 0 && receipt.cleanup().database_residue == 0;
        executions.push(RetainedLegacyC05Execution {
            family: CaseFamily::Replanning,
            receipt,
            operation_trace,
            pre_document: None,
            post_document: None,
            document_unchanged: None,
            foreign_project_unchanged: None,
            interruption: None,
            cleanup_closed,
        });
    }

    let resumption = execute_reviewed_resumption()?;
    let receipt = resumption.authoritative_receipt().clone();
    let operation_trace = receipt.result().operation_names.clone();
    let cleanup = resumption.cleanup();
    let cleanup_closed =
        cleanup.live_processes == 0 && !cleanup.pending_reaper && !cleanup.retained_fixture;
    executions.push(RetainedLegacyC05Execution {
        family: CaseFamily::Resumption,
        receipt,
        operation_trace,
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

pub(super) fn execute_reviewed_invalid_topology()
-> Result<Vec<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let cases = matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::InvalidTopology)
        .collect::<Vec<_>>();
    if cases.len() != 14 {
        return Err(TopologyExecutionError::Matrix(format!(
            "expected fourteen invalid-topology rows, found {}",
            cases.len()
        )));
    }
    cases
        .into_iter()
        .map(|case| {
            let program = registered_program(&programs, case)?;
            execute_invalid_topology_case(case, program)
        })
        .collect()
}

pub(super) fn execute_reviewed_replanning()
-> Result<Vec<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let cases = matrix
        .cases()
        .iter()
        .filter(|case| case.family() == CaseFamily::Replanning)
        .collect::<Vec<_>>();
    if cases.len() != 3 {
        return Err(TopologyExecutionError::Matrix(format!(
            "expected three replanning rows, found {}",
            cases.len()
        )));
    }
    cases
        .into_iter()
        .map(|case| {
            let program = registered_program(&programs, case)?;
            execute_replanning_case(case, program)
        })
        .collect()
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
pub(super) struct ReviewedResumptionReceipt {
    receipt: AuthoritativeTestReceipt,
    result_class: String,
    interruption_classification: String,
    interruption_point: String,
    durable_state_unchanged: bool,
    clean_retry_committed_once: bool,
    cleanup: Res03ObservedCleanup,
}

impl ReviewedResumptionReceipt {
    pub(super) const fn authoritative_receipt(&self) -> &AuthoritativeTestReceipt {
        &self.receipt
    }

    pub(super) fn case_id(&self) -> &str {
        self.receipt.case_id()
    }

    pub(super) fn operation(&self) -> &str {
        &self.receipt.result().operation_names[0]
    }

    pub(super) fn result_class(&self) -> &str {
        &self.result_class
    }

    pub(super) fn interruption_classification(&self) -> &str {
        &self.interruption_classification
    }

    pub(super) fn interruption_point(&self) -> &str {
        &self.interruption_point
    }

    pub(super) fn public_readback_unchanged(&self) -> bool {
        self.receipt.pre_readback() == self.receipt.post_readback()
    }

    pub(super) const fn durable_state_unchanged(&self) -> bool {
        self.durable_state_unchanged
    }

    pub(super) const fn clean_retry_committed_once(&self) -> bool {
        self.clean_retry_committed_once
    }

    pub(super) const fn authoritative_receipt_count(&self) -> usize {
        1
    }

    pub(super) const fn cleanup(&self) -> &Res03ObservedCleanup {
        &self.cleanup
    }
}

pub(super) fn execute_reviewed_resumption()
-> Result<ReviewedResumptionReceipt, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let cases = matrix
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
    let program = registered_program(&programs, case)?;
    if case.id().as_str() != "RES-03"
        || program.expected_result() != ExpectedResult::RetryableBackendFailure
        || program.operations().collect::<Vec<_>>()
            != [
                PublicOperation::CoordinatorPublishPlanning,
                PublicOperation::CoordinatorStatus,
            ]
        || program.result_operations() != [PublicOperation::CoordinatorPublishPlanning]
        || program.descriptor().transition.effect
            != super::dependency_replanning_program::TransitionEffect::TransactionRolledBack
        || program.descriptor().precondition.lifecycle != program.descriptor().transition.post
    {
        return Err(TopologyExecutionError::Program(
            "RES-03 is not the reviewed proposal-plus-readback rollback descriptor".into(),
        ));
    }

    let mut tasks = TopologyTasks::new();
    tasks.paths = [1_u16, 2, 3, 4].map(|number| format!("P02/I01/S01/C01/T{number:02}"));
    let oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    let expectation = PreparedObservationExpectation::current(case, &oracle);
    let bindings = schematic_bindings_for_target(program, &tasks, "p04-c05-t06-res03", "P02")?;
    let mut observation = PreparedObservationClosure::new();
    observation
        .prepare_deferred_exact(program, expectation, &bindings)
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!(
                "RES-03 prepared observation closure failed: {error:?}"
            ))
        })?;
    if observation.phase() != ObservationClosurePhase::Pending
        || observation.committed_receipt().is_some()
    {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 received receipt credit before private execution".into(),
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
    let mut absent_preparation = PreparedObservationClosure::new();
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
            "RES-03 cleanup tampering received receipt credit".into(),
        ));
    }
    let receipt = observation
        .observe(execution.evidence.clone())
        .map_err(|error| TopologyExecutionError::Receipt(format!("RES-03 observation: {error:?}")))?
        .clone();
    if observation.observe(execution.evidence) != Err(ObservationError::SecondCommit) {
        return Err(TopologyExecutionError::Receipt(
            "RES-03 accepted a second observation".into(),
        ));
    }
    Ok(ReviewedResumptionReceipt {
        receipt,
        result_class: execution.artifact.result_class.clone(),
        interruption_classification: execution.artifact.interruption_classification.clone(),
        interruption_point: execution.artifact.interruption_point.clone(),
        durable_state_unchanged: execution.artifact.pre_state == execution.artifact.post_state,
        clean_retry_committed_once: execution.artifact.retry_planning_event_delta == 1
            && execution.artifact.retry_role_event_delta == 1,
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
    let lifecycle = &program.descriptor().precondition.lifecycle;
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
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<AuthoritativeTestReceipt, TopologyExecutionError> {
    let tasks = TopologyTasks::new();
    let oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    let expectation = PreparedObservationExpectation::current(case, &oracle);
    let label = format!("p04-c05-t05-{}", case.id().as_str().to_lowercase());
    let schematic_bindings = schematic_bindings(program, &tasks, &label)?;
    let mut observation = PreparedObservationClosure::new();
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

    let semantic = program.descriptor().semantic;
    let active_worker = (semantic == CaseSemantic::Rpl02)
        .then(|| reserve_replanning_worker(&mut scenario))
        .transpose()?;
    let result = prepare_and_execute_replanning_row(
        &mut scenario,
        &tasks,
        semantic,
        active_worker.as_ref(),
    )?;

    let pre_status = result.pre_status.clone();
    let pre_readback = captured_readback(&pre_status, &tasks, 0)?;
    let bindings = captured_bindings(program, &pre_readback, &tasks, &label)?;
    let expected_post = predicted_replanning_post(semantic, &pre_readback)?;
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
        u64::from(!matches!(
            semantic,
            CaseSemantic::Rpl02 | CaseSemantic::Rpl03
        )),
    )?;
    assert_replanning_relations(semantic, &pre_readback, &post_readback)?;
    observation
        .materialize_relational_post(post_readback.clone(), relations)
        .map_err(|error| {
            TopologyExecutionError::Receipt(format!(
                "{error:?}; semantic={semantic:?}; expected={expected_post:?}; actual={post_readback:?}"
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
    let receipt = observation
        .observe(evidence.clone())
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?
        .clone();
    if observation.observe(evidence) != Err(ObservationError::SecondCommit) {
        return Err(TopologyExecutionError::Receipt(
            "replanning receipt was reusable".into(),
        ));
    }
    Ok(receipt)
}

struct PreparedReplanningRow {
    semantic: CaseSemantic,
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
    semantic: CaseSemantic,
    active_worker: Option<&Action>,
) -> Result<PreparedReplanningRow, TopologyExecutionError> {
    let mut revisions = None;
    match semantic {
        CaseSemantic::Rpl01 => {
            revisions = Some(prepare_replanning_revisions(
                scenario,
                "Replacement candidate objective.",
            )?);
        }
        CaseSemantic::Rpl02 => {
            let candidate = prepare_replanning_revisions(scenario, "Frozen candidate objective.")?;
            publish_planning_snapshot(scenario, &candidate)?;
        }
        CaseSemantic::Rpl03 => {
            let candidate = prepare_replanning_revisions(scenario, "Nested-candidate objective.")?;
            publish_planning_snapshot(scenario, &candidate)?;
            revisions = Some(candidate);
        }
        other => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T05 semantic {other:?} reached replanning execution"
            )));
        }
    }
    let pre_status = scenario.status("P01").map_err(fixture)?;
    let _ = captured_readback(&pre_status, tasks, 0)?;
    Ok(PreparedReplanningRow {
        semantic,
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
        match self.semantic {
            CaseSemantic::Rpl01 => self.execute_rpl01(scenario),
            CaseSemantic::Rpl02 => self.execute_rpl02(scenario, tasks),
            CaseSemantic::Rpl03 => self.execute_rpl03(scenario),
            other => Err(TopologyExecutionError::Program(format!(
                "non-T05 semantic {other:?} reached replanning row execution"
            ))),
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
    let document = scenario.document(path).map_err(fixture)?;
    let content = document.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("candidate document omitted content".into())
    })?;
    let generation = required_u64(content, "/generation")?;
    let section_id = required_array(content, "/sections")?
        .iter()
        .find(|section| section.get("kind").and_then(Value::as_str) == Some("objective"))
        .and_then(|section| section.get("section_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback("candidate objective is absent".into())
        })?;
    scenario
        .replace_objective(path, generation, section_id, objective)
        .map_err(fixture)?;
    scenario
        .publish_revision(path, generation + 1)
        .map_err(fixture)?;
    Ok(revision_paths("P01", 4, 1)
        .into_iter()
        .map(|revision| {
            if revision.starts_with(&format!("{path}/V")) {
                format!("{path}/V{:02}", generation + 1)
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
    semantic: CaseSemantic,
    pre: &CapturedPublicReadback,
) -> Result<CapturedPublicReadback, TopologyExecutionError> {
    let mut post = pre.clone();
    post.state.lifecycle_revision = u64::from(!matches!(
        semantic,
        CaseSemantic::Rpl02 | CaseSemantic::Rpl03
    ));
    match semantic {
        CaseSemantic::Rpl01 => {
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
        CaseSemantic::Rpl02 | CaseSemantic::Rpl03 => {}
        other => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T05 semantic {other:?} reached replanning prediction"
            )));
        }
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
    semantic: CaseSemantic,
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
    match semantic {
        CaseSemantic::Rpl01 => {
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
        CaseSemantic::Rpl02 | CaseSemantic::Rpl03 => {
            if post != pre {
                return Err(TopologyExecutionError::Oracle(
                    "rejected replanning operation changed normalized state".into(),
                ));
            }
        }
        other => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T05 semantic {other:?} reached replanning relation validation"
            )));
        }
    }
    Ok(())
}

fn execute_invalid_topology_case(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<AuthoritativeTestReceipt, TopologyExecutionError> {
    execute_invalid_topology_case_with_evidence(case, program).and_then(|execution| {
        execution.receipt.ok_or_else(|| {
            TopologyExecutionError::Receipt(
                "ordinary invalid-topology execution produced no characterization receipt".into(),
            )
        })
    })
}

struct InvalidTopologyCaseExecution {
    receipt: Option<AuthoritativeTestReceipt>,
    result: CapturedTransportResult,
    pre_readback: NormalizedPublicReadback,
    post_readback: NormalizedPublicReadback,
    cleanup: CleanupReport,
    operation_trace: Vec<String>,
    coordinator_edit_arguments: Value,
    production_response: Value,
    pre_document: InvalidDocumentKernelReadback,
    post_document: InvalidDocumentKernelReadback,
    document_unchanged: bool,
    foreign_project_unchanged: bool,
}

fn execute_invalid_topology_case_with_evidence(
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
) -> Result<InvalidTopologyCaseExecution, TopologyExecutionError> {
    let tasks = TopologyTasks::new();
    let (mut oracle, oracle_expectation) = invalid_oracle_expectation(case, program, &tasks)?;
    let pre_oracle = oracle.clone();
    if case.expected_result() == ExpectedResult::Success {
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
    let mut observation = PreparedObservationClosure::new();
    observation
        .prepare_deferred_exact(program, oracle_expectation, &schematic_bindings)
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
    let mut scenario = LifecycleScenario::new(&label, INVALID_RERUN).map_err(fixture)?;
    scenario
        .install_observation_phase_gate(observation.phase_gate())
        .map_err(fixture)?;
    establish_four_task_project(&mut scenario, "P01")?;
    if program.descriptor().semantic == CaseSemantic::Neg09 {
        establish_four_task_project(&mut scenario, "P02")?;
    }
    for mutation in invalid_precondition_edits(program.descriptor().semantic) {
        apply_dependency_edit_direct(&mut scenario, &tasks, &[mutation], None, None)?;
    }
    match program.descriptor().semantic {
        CaseSemantic::Neg11 => {
            let case_id = case.id().as_str();
            accept_public_task(&mut scenario, &case_id)?;
            accept_public_task(&mut scenario, &case_id)?;
        }
        CaseSemantic::Neg12 => {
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
    if program.descriptor().semantic == CaseSemantic::Neg01 {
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
    let pre_document = scenario.document(&target_path).map_err(fixture)?;
    let foreign_pre = if program.descriptor().semantic == CaseSemantic::Neg09 {
        Some(scenario.status("P02").map_err(fixture)?)
    } else {
        None
    };
    let record = execute_invalid_edit(&mut scenario, program, &tasks, &pre_readback)?;
    let coordinator_edit_arguments = record.arguments.clone();
    let production_response = record.raw_response.clone();
    let result = match case.expected_result() {
        ExpectedResult::Success => {
            let expectation = PreparedTransportExpectation {
                path: Some(target_path.clone()),
                ..PreparedTransportExpectation::success(PublicOperation::CoordinatorEdit, "P01")
            };
            captured_success_result(&expectation, &record)?
        }
        ExpectedResult::CoordinationRejected => PreparedFailureExpectation {
            operation: PublicOperation::CoordinatorEdit,
            target: "P01".into(),
            class: PublicResultClass::CoordinationRejected,
        }
        .observe(&record)?,
        ExpectedResult::StaleGeneration => PreparedFailureExpectation {
            operation: PublicOperation::CoordinatorEdit,
            target: "P01".into(),
            class: PublicResultClass::StaleGeneration {
                expected: bindings.number(CaptureSlot::RequestedGeneration),
                observed: bindings.number(CaptureSlot::ObservedGeneration),
            },
        }
        .observe(&record)?,
        other => {
            return Err(TopologyExecutionError::Program(format!(
                "unsupported invalid-topology result {other:?}"
            )));
        }
    };
    let post_status = scenario.status("P01").map_err(fixture)?;
    let post_readback =
        captured_readback(&post_status, &tasks, expected_post.state.lifecycle_revision)?;
    let repeated_status = scenario.status("P01").map_err(fixture)?;
    if repeated_status != post_status {
        return Err(TopologyExecutionError::PublicReadback(
            "repeated invalid-topology status was not byte-stable".into(),
        ));
    }
    let post_document = scenario.document(&target_path).map_err(fixture)?;
    let pre_document = actual_invalid_document_readback(&pre_document)?;
    let post_document = actual_invalid_document_readback(&post_document)?;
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
    let normalized_pre_readback = pre_readback
        .clone()
        .normalize()
        .map_err(|error| TopologyExecutionError::PublicReadback(format!("{error:?}")))?;
    let normalized_post_readback = post_readback
        .clone()
        .normalize()
        .map_err(|error| TopologyExecutionError::PublicReadback(format!("{error:?}")))?;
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
    let receipt = observation
        .observe(evidence.clone())
        .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?
        .clone();
    if observation.observe(evidence) != Err(ObservationError::SecondCommit) {
        return Err(TopologyExecutionError::Receipt(
            "invalid-topology receipt was reusable".into(),
        ));
    }
    Ok(InvalidTopologyCaseExecution {
        receipt: Some(receipt),
        result,
        pre_readback: normalized_pre_readback,
        post_readback: normalized_post_readback,
        cleanup,
        operation_trace,
        coordinator_edit_arguments,
        production_response,
        pre_document,
        post_document,
        document_unchanged,
        foreign_project_unchanged,
    })
}

#[cfg(test)]
pub(super) fn execute_topology_with_actual_mutation_for_test(
    mutation: TopologyExpectationMutation,
) -> Result<(), TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let mutation_case = if mutation == TopologyExpectationMutation::IntermediateEditStatus {
        "TOP-03"
    } else {
        "TOP-02"
    };
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == mutation_case)
        .ok_or_else(|| TopologyExecutionError::Matrix(format!("{mutation_case} is absent")))?;
    let program = programs
        .program(&case.id().as_str())
        .ok_or_else(|| TopologyExecutionError::Program("TOP-02 program is absent".into()))?;
    let execution = TopologyCaseExecution::start(case, program, Some(mutation))?;
    execution.execute().map(|_| ())
}

#[cfg(test)]
pub(super) fn execute_topology_with_unbound_relation_for_test()
-> Result<Option<AuthoritativeTestReceipt>, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "TOP-01")
        .ok_or_else(|| TopologyExecutionError::Matrix("TOP-01 is absent".into()))?;
    let program = programs
        .program("TOP-01")
        .ok_or_else(|| TopologyExecutionError::Program("TOP-01 program is absent".into()))?;
    let execution = TopologyCaseExecution::start(
        case,
        program,
        Some(TopologyExpectationMutation::UnboundRelation),
    )?;
    match execution.execute() {
        Err(TopologyExecutionError::UnboundRelationUncommitted) => Ok(None),
        Ok(receipt) => Ok(Some(receipt)),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
pub(super) fn execute_topology_without_observation_for_test()
-> Result<TopologyTransportGateEvidence, TopologyExecutionError> {
    execute_topology_setup_gate_probe(TopologyExpectationMutation::OmittedObservationClosure)
}

#[cfg(test)]
pub(super) fn execute_topology_after_consuming_observation_for_test()
-> Result<TopologyTransportGateEvidence, TopologyExecutionError> {
    execute_topology_setup_gate_probe(
        TopologyExpectationMutation::ConsumeObservationBeforeNextTransport,
    )
}

#[cfg(test)]
fn execute_topology_setup_gate_probe(
    mutation: TopologyExpectationMutation,
) -> Result<TopologyTransportGateEvidence, TopologyExecutionError> {
    let matrix = DependencyReplanningMatrix::parse(MATRIX)
        .map_err(|error| TopologyExecutionError::Matrix(format!("{error:?}")))?;
    let programs = DependencyReplanningPrograms::lower(&matrix)
        .map_err(|error| TopologyExecutionError::Program(format!("{error:?}")))?;
    let case = matrix
        .cases()
        .iter()
        .find(|case| case.id().as_str() == "TOP-02")
        .ok_or_else(|| TopologyExecutionError::Matrix("TOP-02 is absent".into()))?;
    let program = programs
        .program("TOP-02")
        .ok_or_else(|| TopologyExecutionError::Program("TOP-02 program is absent".into()))?;
    match TopologyCaseExecution::start(case, program, Some(mutation)) {
        Err(TopologyExecutionError::TransportGateProbe(evidence)) => Ok(evidence),
        Ok(_) => Err(TopologyExecutionError::Receipt(format!(
            "{mutation:?} unexpectedly permitted topology fixture establishment"
        ))),
        Err(error) => Err(error),
    }
}

fn finish_setup_gate_probe(
    scenario: LifecycleScenario,
    receipt_intent: &PreparedTopologyIntent,
    transport: &ClosureGatedTopologyTransport,
) -> Result<TopologyTransportGateEvidence, TopologyExecutionError> {
    let phase = receipt_intent.observation.phase();
    let committed_receipt = receipt_intent.observation.committed_receipt().map(|_| ());
    let tool_call_count = scenario.tool_call_count();
    let wire_sequence = scenario.tool_call_sequence();
    let adapter_sequence = transport.sequence.clone();
    let cleanup = scenario.finish_with_cleanup_report().map_err(fixture)?;
    Ok(TopologyTransportGateEvidence {
        phase,
        committed_receipt,
        tool_call_count,
        adapter_sequence,
        wire_sequence,
        spawned_processes: cleanup.spawned_processes,
        database_residue: cleanup.database_residue,
    })
}

impl<'a> TopologyCaseExecution<'a> {
    fn start(
        case: &'a MatrixCase,
        program: &'a ValidatedPublicProgram,
        evidence_mutation: Option<TopologyExpectationMutation>,
    ) -> Result<Self, TopologyExecutionError> {
        let label = format!("p04-c05-t03-{}", case.id().as_str().to_lowercase());
        let tasks = TopologyTasks::new();
        let mut oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        let authored_oracle = oracle.clone();
        if program.descriptor().semantic == CaseSemantic::Top07 {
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
        let mut receipt_intent = PreparedTopologyIntent::prepare(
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
        let oracle_expectation = PreparedObservationExpectation::current(case, &final_oracle);
        if evidence_mutation != Some(TopologyExpectationMutation::OmittedObservationClosure) {
            receipt_intent.install_schematic_observation(
                program,
                &pre_oracle,
                oracle_expectation,
                &schematic_bindings,
                deterministic_pre_schema,
                deterministic_post_schema,
            )?;
        }
        let mut transport = ClosureGatedTopologyTransport::default();
        let mut scenario = LifecycleScenario::new(&label, RERUN).map_err(fixture)?;
        scenario
            .install_observation_phase_gate(receipt_intent.observation.phase_gate())
            .map_err(fixture)?;
        if evidence_mutation
            == Some(TopologyExpectationMutation::ConsumeObservationBeforeNextTransport)
        {
            receipt_intent
                .observation
                .consume_for_transport_test()
                .map_err(|error| TopologyExecutionError::Receipt(format!("{error:?}")))?;
        }
        let author_result =
            scenario.start("P01", &format!("{} topology fixture", case.id().as_str()));
        if matches!(
            evidence_mutation,
            Some(
                TopologyExpectationMutation::OmittedObservationClosure
                    | TopologyExpectationMutation::ConsumeObservationBeforeNextTransport
            )
        ) {
            let error = author_result.expect_err(
                "non-pending observation closure unexpectedly permitted fixture establishment",
            );
            if !error.contains("tools/call requires Pending") {
                return Err(fixture(error));
            }
            return Err(TopologyExecutionError::TransportGateProbe(
                finish_setup_gate_probe(scenario, &receipt_intent, &transport)?,
            ));
        }
        let author = author_result.map_err(fixture)?;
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
        let initial_status_record =
            transport.record(&receipt_intent, PublicOperation::CoordinatorStatus, || {
                scenario.status_recorded("P01")
            })?;
        status_expectation.observe_success(&initial_status_record)?;
        let mut initial_status = recorded_success_payload(&initial_status_record)?.clone();
        let initial_git_mutation_applied = evidence_mutation
            .is_some_and(|mutation| mutate_initial_git_source(&mut initial_status, mutation));
        let initial_readback = captured_topology_readback(&initial_status, &tasks, 0)?;
        let bindings = captured_bindings(program, &initial_readback, &tasks, &label)?;
        receipt_intent.bind_initial_status(&initial_readback)?;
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
        receipt_intent.bind_observation_pre(&bindings, expected_pre_readback.clone())?;
        let pre_readback = if program.descriptor().semantic == CaseSemantic::Top07 {
            apply_public_edits(
                &mut transport,
                &receipt_intent,
                &mut scenario,
                &tasks,
                &[DependencyMutation {
                    kind: DependencyMutationKind::Add,
                    target: TaskReference::Two,
                    prerequisite: TaskReference::One,
                }],
            )?;
            let seeded_status_record =
                transport.record(&receipt_intent, PublicOperation::CoordinatorStatus, || {
                    scenario.status_recorded("P01")
                })?;
            status_expectation.observe_success(&seeded_status_record)?;
            let seeded_status = recorded_success_payload(&seeded_status_record)?;
            let seeded = captured_topology_readback(seeded_status, &tasks, 0)?;
            receipt_intent.verify_readback_relations(&seeded, seeded_status, &tasks)?;
            if seeded != expected_pre_readback {
                return Err(TopologyExecutionError::PublicReadback(
                    "TOP-07 public seed did not produce its predeclared receipt pre-state".into(),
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
            evidence_mutation,
            lifecycle_revision: 0,
            receipt_intent,
            transport,
            edit_checkpoints: 0,
            mutation_applied: initial_git_mutation_applied,
        })
    }

    fn execute(self) -> Result<AuthoritativeTestReceipt, TopologyExecutionError> {
        self.execute_with_transport_trace()
            .map(|(receipt, _transport_trace)| receipt)
    }

    fn execute_with_transport_trace(
        mut self,
    ) -> Result<(AuthoritativeTestReceipt, Vec<String>), TopologyExecutionError> {
        let requests = self.program.requests().collect::<Vec<_>>();
        for request in requests {
            if let PublicRequestShape::DependencyEdit(edit) = request {
                for emitted in emitted_edit_calls(&edit.edits)? {
                    let oracle_edits = emitted
                        .iter()
                        .map(|mutation| self.oracle_edit(*mutation))
                        .collect::<Result<Vec<_>, _>>()?;
                    let prepared = self
                        .oracle
                        .prepare_batch_expectation(self.case, &oracle_edits)
                        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
                    self.oracle
                        .apply_proposed_batch(&oracle_edits)
                        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
                    if prepared.expected_edges() != self.oracle.edges()
                        || prepared.expected_eligible() != self.oracle.eligible_tasks()
                    {
                        return Err(TopologyExecutionError::Oracle(
                            "prepared edit expectation diverged before transport".into(),
                        ));
                    }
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
                        &self.receipt_intent,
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

        match self.program.descriptor().semantic {
            CaseSemantic::Top01 | CaseSemantic::Top10 => {
                self.reserve_expected_implementation()?;
            }
            CaseSemantic::Top02 => self.accept_next_task()?,
            CaseSemantic::Top03 | CaseSemantic::Top04 => {
                self.accept_next_task()?;
                self.accept_next_task()?;
            }
            CaseSemantic::Top05 | CaseSemantic::Top06 | CaseSemantic::Top09 => {
                self.accept_next_task()?;
            }
            CaseSemantic::Top07 | CaseSemantic::Top08 => {
                self.reserve_expected_implementation()?;
            }
            semantic => {
                return Err(TopologyExecutionError::Program(format!(
                    "non-T03 semantic {semantic:?} reached topology execution"
                )));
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
                "receipt pre-state edges={:?} eligible={:?} no longer match edges={:?} eligible={:?}",
                self.pre_readback.state.dependencies,
                self.pre_readback.state.eligible,
                self.pre_oracle.edges(),
                self.pre_oracle.eligible_tasks()
            )));
        }
        let status_expectation =
            PreparedTransportExpectation::success(PublicOperation::CoordinatorStatus, "P01");
        let repeated_status_record = self.transport.record(
            &self.receipt_intent,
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
        if let Err(error) = self.receipt_intent.require_bound_relations() {
            if self.evidence_mutation == Some(TopologyExpectationMutation::UnboundRelation)
                && self
                    .receipt_intent
                    .observation
                    .committed_receipt()
                    .is_none()
            {
                return Err(TopologyExecutionError::UnboundRelationUncommitted);
            }
            return Err(error);
        }
        let bound_relations = self.receipt_intent.bound_relation_names();
        self.receipt_intent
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
        let mut evidence = ObservationEvidence {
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
        if let Some(mutation) = self.evidence_mutation.filter(|_| !self.mutation_applied) {
            mutate_actual_evidence(&mut evidence, mutation)?;
        }
        let receipt = match self
            .receipt_intent
            .observation
            .observe(evidence.clone())
            .cloned()
        {
            Ok(receipt) => receipt,
            Err(error) => {
                if self
                    .receipt_intent
                    .observation
                    .committed_receipt()
                    .is_some()
                {
                    return Err(TopologyExecutionError::Receipt(
                        "mutated evidence committed a receipt before failure".into(),
                    ));
                }
                return Err(TopologyExecutionError::Receipt(format!("{error:?}")));
            }
        };
        if self.receipt_intent.observation.observe(evidence) != Err(ObservationError::SecondCommit)
            || self.receipt_intent.observation.committed_receipt() != Some(&receipt)
        {
            return Err(TopologyExecutionError::Receipt(
                "a committed execution receipt was reusable or replaceable".into(),
            ));
        }
        self.receipt_intent.commit(&receipt, &self.oracle)?;
        let transport_trace = self
            .transport
            .sequence
            .iter()
            .map(|operation| (*operation).to_owned())
            .collect();
        Ok((receipt, transport_trace))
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
        let mut status_record = self.transport.record(
            &self.receipt_intent,
            PublicOperation::CoordinatorStatus,
            || self.scenario.status_recorded("P01"),
        )?;
        if !self.mutation_applied {
            match self.evidence_mutation {
                Some(TopologyExpectationMutation::WireMethod) => {
                    status_record.request_method = "resources/read".into();
                    self.mutation_applied = true;
                }
                Some(TopologyExpectationMutation::WireTarget) => {
                    status_record.arguments["path"] = Value::String("P99".into());
                    self.mutation_applied = true;
                }
                _ => {}
            }
        }
        expectation.observe_success(&status_record)?;
        let mut status = recorded_success_payload(&status_record)?.clone();
        if !self.mutation_applied
            && self
                .evidence_mutation
                .is_some_and(|mutation| mutate_status_payload(&mut status, mutation))
        {
            self.mutation_applied = true;
        }
        let mut readback =
            captured_topology_readback(&status, &self.tasks, self.lifecycle_revision)?;
        if !self.mutation_applied {
            match self.evidence_mutation {
                Some(TopologyExpectationMutation::ReadbackOwner) => {
                    readback.client = "stdio:wrong".into();
                    self.mutation_applied = true;
                }
                Some(TopologyExpectationMutation::LifecycleRevision) => {
                    readback.state.lifecycle_revision += 1;
                    self.mutation_applied = true;
                }
                _ => {}
            }
        }
        if label == "dependency edit"
            && self.edit_checkpoints == 1
            && self.evidence_mutation == Some(TopologyExpectationMutation::IntermediateEditStatus)
        {
            readback.state.allocation_cursor += 1;
        }
        self.receipt_intent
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
            &self.receipt_intent,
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
            &self.receipt_intent,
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
            &self.receipt_intent,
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
            &self.receipt_intent,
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
            &self.receipt_intent,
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
            &self.receipt_intent,
            PublicOperation::CoordinatorPrompt,
            || self.scenario.prompt_recorded(&review),
        )?;
        captured_success_result(&prompt_expectation, &prompt)?;
        self.checkpoint("review prompt leaves full status unchanged")?;
        self.prepare_expected_review_checkpoint(task, "checked_out", true)?;
        let verify_expectation = PreparedTransportExpectation::for_verification("P01", &review);
        let verification = self.transport.record(
            &self.receipt_intent,
            PublicOperation::CoordinatorVerify,
            || self.scenario.verify_recorded(&review),
        )?;
        captured_success_result(&verify_expectation, &verification)?;
        self.checkpoint("review verification preserves full checked-out status")?;
        self.prepare_expected_review_checkpoint(task, "completed", true)?;
        let review_completion_expectation =
            PreparedTransportExpectation::for_submission("P01", &review);
        let review_completion = self.transport.record(
            &self.receipt_intent,
            PublicOperation::CoordinatorSubmit,
            || self.scenario.submit_recorded(&review, "completed"),
        )?;
        self.last_transport_result = Some(captured_success_result(
            &review_completion_expectation,
            &review_completion,
        )?);
        let before_acceptance = self.oracle.eligible_tasks();
        self.checkpoint("immediate review completed but not accepted")?;
        let rejection_expectation = PreparedFailureExpectation {
            operation: PublicOperation::CoordinatorNext,
            target: "P01".into(),
            class: PublicResultClass::CoordinationRejected,
        };
        let mut rejection = self.transport.record(
            &self.receipt_intent,
            PublicOperation::CoordinatorNext,
            || {
                self.scenario
                    .call_recorded("coordinator_next", json!({"path": "P01"}))
            },
        )?;
        if !self.mutation_applied
            && self.evidence_mutation == Some(TopologyExpectationMutation::WireErrorIdentity)
        {
            rejection.tool_name = "coordinator_submit".into();
            self.mutation_applied = true;
        }
        rejection_expectation.observe(&rejection)?;
        self.checkpoint("rejected next leaves completed review unchanged")?;
        if self.oracle.eligible_tasks() != before_acceptance {
            return Err(TopologyExecutionError::Oracle(
                "rejected selection changed oracle readiness".into(),
            ));
        }
        self.oracle
            .accept_immediate_review(task)
            .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
        self.prepare_state_changing_checkpoint("implementation")?;
        let review_acceptance_expectation =
            PreparedTransportExpectation::for_submission("P01", &review);
        let review_acceptance = self.transport.record(
            &self.receipt_intent,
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
        self.receipt_intent.bind_capture(
            ObservationRelation::AssignmentPath(task),
            IntentCaptureSource::Public(PublicOperation::CoordinatorNext),
            &action.path,
        )?;
        if self.evidence_mutation != Some(TopologyExpectationMutation::UnboundRelation) {
            self.receipt_intent.bind_capture(
                ObservationRelation::AssignmentContext(task),
                IntentCaptureSource::Public(PublicOperation::CoordinatorNext),
                &action.context_digest,
            )?;
        }
        self.receipt_intent.bind_capture(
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
        self.receipt_intent.bind_capture(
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
        self.receipt_intent.bind_capture(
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
    let accepted = match program.descriptor().semantic {
        CaseSemantic::Top01 | CaseSemantic::Top10 | CaseSemantic::Top07 | CaseSemantic::Top08 => 0,
        CaseSemantic::Top02 | CaseSemantic::Top05 | CaseSemantic::Top06 | CaseSemantic::Top09 => 1,
        CaseSemantic::Top03 | CaseSemantic::Top04 => 2,
        semantic => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T03 semantic {semantic:?} reached topology prediction"
            )));
        }
    };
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
    let accepted_count = match program.descriptor().semantic {
        CaseSemantic::Top01 | CaseSemantic::Top10 | CaseSemantic::Top07 | CaseSemantic::Top08 => 0,
        CaseSemantic::Top02 | CaseSemantic::Top05 | CaseSemantic::Top06 | CaseSemantic::Top09 => 1,
        CaseSemantic::Top03 | CaseSemantic::Top04 => 2,
        semantic => {
            return Err(TopologyExecutionError::Program(format!(
                "non-T03 semantic {semantic:?} reached topology selection prediction"
            )));
        }
    };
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

fn mutate_actual_evidence(
    evidence: &mut ObservationEvidence,
    mutation: TopologyExpectationMutation,
) -> Result<(), TopologyExecutionError> {
    let state = &mut evidence.post_readback.state;
    match mutation {
        TopologyExpectationMutation::Stage => state.stage = "immediate_review".into(),
        TopologyExpectationMutation::Review => {
            *state
                .immediate_review_lifecycle
                .values_mut()
                .next()
                .ok_or_else(|| {
                    TopologyExecutionError::PublicReadback("no review state".into())
                })? = "pending".into();
        }
        TopologyExpectationMutation::Assignment => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .state = "reserved".into();
        }
        TopologyExpectationMutation::PlanningGit => {
            state.planning.accepted_snapshot = "sha256:wrong-planning".into();
            state.git_evidence.repository_head = "commit:wrong-head".into();
        }
        TopologyExpectationMutation::Result | TopologyExpectationMutation::ResultOperation => {
            evidence.result.operation_names = vec!["coordinator_next".into()];
        }
        TopologyExpectationMutation::ResultClass => {
            evidence.result.class = PublicResultClass::CoordinationRejected;
        }
        TopologyExpectationMutation::ResultTarget => evidence.result.target = "P99".into(),
        TopologyExpectationMutation::Generation => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .generation += 1;
        }
        TopologyExpectationMutation::Cursor => state.allocation_cursor += 1,
        TopologyExpectationMutation::ReadbackOwner => {
            evidence.post_readback.client = "stdio:wrong".into();
        }
        TopologyExpectationMutation::LifecycleRevision => state.lifecycle_revision += 1,
        TopologyExpectationMutation::AssignmentContext => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .context_digest = Some("sha256:wrong-context".into());
        }
        TopologyExpectationMutation::AssignmentGate => {
            state
                .assignments
                .values_mut()
                .next()
                .ok_or_else(|| TopologyExecutionError::PublicReadback("no assignment".into()))?
                .persisted_gate_digest = Some("sha256:wrong-gate".into());
        }
        TopologyExpectationMutation::GitEvidence => {
            state.git_evidence.status_digest = "sha256:wrong-status".into();
        }
        TopologyExpectationMutation::Cleanup => evidence.cleanup.database_residue += 1,
        TopologyExpectationMutation::OmittedObservationClosure
        | TopologyExpectationMutation::BaselineGitBasis
        | TopologyExpectationMutation::IntermediateEditStatus
        | TopologyExpectationMutation::WireMethod
        | TopologyExpectationMutation::WireTarget
        | TopologyExpectationMutation::WireErrorIdentity
        | TopologyExpectationMutation::AcceptedSnapshotId
        | TopologyExpectationMutation::CandidateSnapshotId
        | TopologyExpectationMutation::ReservationStructure
        | TopologyExpectationMutation::PersistedGateStructure
        | TopologyExpectationMutation::DirectGitEvidence
        | TopologyExpectationMutation::RecursiveGitEvidence
        | TopologyExpectationMutation::RecursiveGitHeadNotProduced
        | TopologyExpectationMutation::OmittedScope
        | TopologyExpectationMutation::OmittedCursor
        | TopologyExpectationMutation::OmittedPlanningAccepted
        | TopologyExpectationMutation::OmittedPlanningCandidate
        | TopologyExpectationMutation::OmittedInterruptedStage
        | TopologyExpectationMutation::OmittedSelectedSnapshot
        | TopologyExpectationMutation::OmittedAssignment
        | TopologyExpectationMutation::OmittedReservation
        | TopologyExpectationMutation::OmittedPersistedGate
        | TopologyExpectationMutation::OmittedGeneratedOperation
        | TopologyExpectationMutation::OmittedPublication
        | TopologyExpectationMutation::OmittedOperationResultingCommit
        | TopologyExpectationMutation::OmittedOperationTarget
        | TopologyExpectationMutation::OmittedOperationFailure
        | TopologyExpectationMutation::OmittedOperationAttestationState
        | TopologyExpectationMutation::MalformedPlanningBasis
        | TopologyExpectationMutation::MalformedAssignment
        | TopologyExpectationMutation::MalformedReservation
        | TopologyExpectationMutation::MalformedPersistedGate
        | TopologyExpectationMutation::MalformedGeneratedOperation
        | TopologyExpectationMutation::MalformedPublication
        | TopologyExpectationMutation::UnboundRelation
        | TopologyExpectationMutation::MissingInitialGitSource
        | TopologyExpectationMutation::ChangedInitialGitSource
        | TopologyExpectationMutation::ConsumeObservationBeforeNextTransport => {}
    }
    Ok(())
}

fn mutate_initial_git_source(status: &mut Value, mutation: TopologyExpectationMutation) -> bool {
    let Some(actions) = status
        .pointer_mut("/structuredContent/scope/actions")
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    let Some(index) = actions.iter().position(|action| {
        action.get("path").and_then(Value::as_str) == Some("P01")
            && action.get("role").and_then(Value::as_str) == Some("reviewer")
            && action.get("action").and_then(Value::as_str) == Some("review")
            && action.get("stage").and_then(Value::as_str) == Some("planning_review")
            && action.get("state").and_then(Value::as_str) == Some("accepted")
    }) else {
        return false;
    };
    match mutation {
        TopologyExpectationMutation::MissingInitialGitSource => {
            actions.remove(index);
            true
        }
        TopologyExpectationMutation::ChangedInitialGitSource => actions[index]
            .pointer_mut("/assignment/repository/base_commit")
            .is_some_and(|base_commit| {
                *base_commit = Value::String("commit:changed-declared-source".into());
                true
            }),
        _ => false,
    }
}

fn mutate_status_payload(status: &mut Value, mutation: TopologyExpectationMutation) -> bool {
    let Some(structured) = status.get_mut("structuredContent") else {
        return false;
    };
    match mutation {
        TopologyExpectationMutation::Stage => structured
            .pointer_mut("/scope/lifecycle_stage")
            .is_some_and(|value| {
                *value = Value::String("task_review".into());
                true
            }),
        TopologyExpectationMutation::Review => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions
                    .iter_mut()
                    .find(|action| action.get("action").and_then(Value::as_str) == Some("review"))
            })
            .and_then(|action| action.get_mut("state"))
            .is_some_and(|state| {
                *state = Value::String("pending".into());
                true
            }),
        TopologyExpectationMutation::Assignment => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions.iter_mut().find(|action| {
                    action.get("action").and_then(Value::as_str) == Some("implement")
                })
            })
            .and_then(|action| action.get_mut("state"))
            .is_some_and(|state| {
                *state = Value::String("returned".into());
                true
            }),
        TopologyExpectationMutation::PlanningGit => {
            let planning = structured
                .pointer_mut("/scope/planning/accepted/snapshot_digest")
                .is_some_and(|value| {
                    *value = Value::String("sha256:wrong-planning".into());
                    true
                });
            let git = structured
                .pointer_mut("/scope/git_evidence/recursive/spans/0/head_commit")
                .is_some_and(|value| {
                    *value = Value::String("commit:wrong-head".into());
                    true
                });
            planning || git
        }
        TopologyExpectationMutation::Generation => structured
            .pointer_mut("/scope/actions/0/generation")
            .is_some_and(|value| {
                if let Some(generation) = value.as_u64() {
                    *value = Value::from(generation + 1);
                    true
                } else {
                    false
                }
            }),
        TopologyExpectationMutation::Cursor => structured
            .pointer_mut("/workspace/cursor")
            .is_some_and(|value| {
                if let Some(cursor) = value.as_u64() {
                    *value = Value::from(cursor + 1);
                    true
                } else {
                    false
                }
            }),
        TopologyExpectationMutation::AssignmentContext => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions.iter_mut().find_map(|action| {
                    (action.get("action").and_then(Value::as_str) == Some("implement"))
                        .then(|| action.get_mut("assignment"))
                        .flatten()
                        .filter(|assignment| !assignment.is_null())
                })
            })
            .and_then(|assignment| assignment.get_mut("context_digest"))
            .is_some_and(|digest| {
                *digest = Value::String("sha256:wrong-context".into());
                true
            }),
        TopologyExpectationMutation::AssignmentGate => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions.iter_mut().find_map(|action| {
                    (action.get("action").and_then(Value::as_str) == Some("implement"))
                        .then(|| action.get_mut("persisted_gate"))
                        .flatten()
                        .filter(|gate| !gate.is_null())
                })
            })
            .and_then(|gate| gate.get_mut("bundle_digest"))
            .is_some_and(|digest| {
                *digest = Value::String("sha256:wrong-gate".into());
                true
            }),
        TopologyExpectationMutation::GitEvidence => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .is_some_and(|actions| {
                let mut changed = false;
                for action in actions {
                    if let Some(digest) = action.pointer_mut("/assignment/repository/status_digest")
                    {
                        *digest = Value::String("sha256:wrong-status".into());
                        changed = true;
                    }
                }
                changed
            }),
        TopologyExpectationMutation::BaselineGitBasis => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions.iter_mut().find_map(|action| {
                    (action.get("action").and_then(Value::as_str) == Some("implement"))
                        .then(|| action.pointer_mut("/assignment/repository/base_commit"))
                        .flatten()
                })
            })
            .is_some_and(|base_commit| {
                *base_commit = Value::String("commit:wrong-baseline".into());
                true
            }),
        TopologyExpectationMutation::AcceptedSnapshotId => structured
            .pointer_mut("/scope/planning/accepted/snapshot_id")
            .is_some_and(|value| {
                *value = Value::String("snapshot:wrong-accepted".into());
                true
            }),
        TopologyExpectationMutation::CandidateSnapshotId => {
            let Some(candidate) = structured.pointer_mut("/scope/planning/candidate") else {
                return false;
            };
            if candidate.is_null() {
                *candidate = json!({
                    "snapshot_id": "snapshot:wrong-candidate",
                    "snapshot_digest": "sha256:wrong-candidate"
                });
                true
            } else {
                false
            }
        }
        TopologyExpectationMutation::ReservationStructure => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions.iter_mut().find_map(|action| {
                    action
                        .get_mut("reservation")
                        .filter(|reservation| !reservation.is_null())
                })
            })
            .and_then(Value::as_object_mut)
            .and_then(|reservation| reservation.remove("active"))
            .is_some(),
        TopologyExpectationMutation::PersistedGateStructure => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| {
                actions.iter_mut().find_map(|action| {
                    action
                        .get_mut("persisted_gate")
                        .filter(|gate| !gate.is_null())
                })
            })
            .and_then(Value::as_object_mut)
            .and_then(|gate| gate.remove("required_gate"))
            .is_some(),
        TopologyExpectationMutation::DirectGitEvidence => structured
            .pointer_mut("/scope/git_evidence/direct/aggregation")
            .is_some_and(|value| {
                *value = Value::String("recursive".into());
                true
            }),
        TopologyExpectationMutation::RecursiveGitEvidence => structured
            .pointer_mut("/scope/git_evidence/recursive/commits")
            .and_then(Value::as_array_mut)
            .and_then(|commits| commits.first_mut())
            .and_then(|commit| commit.get_mut("tree_id"))
            .is_some_and(|tree| {
                *tree = Value::String(String::new());
                true
            }),
        TopologyExpectationMutation::RecursiveGitHeadNotProduced => {
            remove_recursive_tip_from_producer_span(structured)
        }
        TopologyExpectationMutation::OmittedScope => structured
            .as_object_mut()
            .and_then(|object| object.remove("scope"))
            .is_some(),
        TopologyExpectationMutation::OmittedCursor => structured
            .pointer_mut("/workspace")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.remove("cursor"))
            .is_some(),
        TopologyExpectationMutation::OmittedPlanningAccepted => structured
            .pointer_mut("/scope/planning")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.remove("accepted"))
            .is_some(),
        TopologyExpectationMutation::OmittedPlanningCandidate => structured
            .pointer_mut("/scope/planning")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.remove("candidate"))
            .is_some(),
        TopologyExpectationMutation::OmittedInterruptedStage => structured
            .pointer_mut("/scope/planning")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.remove("interrupted_stage"))
            .is_some(),
        TopologyExpectationMutation::OmittedSelectedSnapshot => {
            remove_action_member(structured, "selected_snapshot")
        }
        TopologyExpectationMutation::OmittedAssignment => {
            remove_action_member(structured, "assignment")
        }
        TopologyExpectationMutation::OmittedReservation => {
            remove_action_member(structured, "reservation")
        }
        TopologyExpectationMutation::OmittedPersistedGate => {
            remove_action_member(structured, "persisted_gate")
        }
        TopologyExpectationMutation::OmittedGeneratedOperation => structured
            .pointer_mut("/scope")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.remove("generated_operation"))
            .is_some(),
        TopologyExpectationMutation::OmittedPublication => structured
            .pointer_mut("/scope")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.remove("publication"))
            .is_some(),
        TopologyExpectationMutation::OmittedOperationResultingCommit => {
            install_operation_with_omission(structured, "resulting_commit")
        }
        TopologyExpectationMutation::OmittedOperationTarget => {
            install_operation_with_omission(structured, "target")
        }
        TopologyExpectationMutation::OmittedOperationFailure => {
            install_operation_with_omission(structured, "failure")
        }
        TopologyExpectationMutation::OmittedOperationAttestationState => {
            install_operation_with_omission(structured, "attestation_state")
        }
        TopologyExpectationMutation::MalformedPlanningBasis => structured
            .pointer_mut("/scope/planning/accepted")
            .is_some_and(|value| {
                *value = Value::Null;
                true
            }),
        TopologyExpectationMutation::MalformedAssignment => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| actions.first_mut())
            .and_then(|action| action.get_mut("assignment"))
            .is_some_and(|value| {
                *value = json!({"path": "P01/I01/S01/C01/T01"});
                true
            }),
        TopologyExpectationMutation::MalformedReservation => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| actions.first_mut())
            .and_then(|action| action.get_mut("reservation"))
            .is_some_and(|value| {
                *value = json!({"active": true});
                true
            }),
        TopologyExpectationMutation::MalformedPersistedGate => structured
            .pointer_mut("/scope/actions")
            .and_then(Value::as_array_mut)
            .and_then(|actions| actions.first_mut())
            .and_then(|action| action.get_mut("persisted_gate"))
            .is_some_and(|value| {
                *value = json!({"bundle_digest": "sha256:malformed"});
                true
            }),
        TopologyExpectationMutation::MalformedGeneratedOperation => structured
            .pointer_mut("/scope/generated_operation")
            .is_some_and(|value| {
                *value = json!({"kind": "generated_plans"});
                true
            }),
        TopologyExpectationMutation::MalformedPublication => structured
            .pointer_mut("/scope/publication")
            .is_some_and(|value| {
                *value = json!({"kind": "publication"});
                true
            }),
        _ => false,
    }
}

fn remove_recursive_tip_from_producer_span(structured: &mut Value) -> bool {
    let Some(recursive) = structured
        .pointer_mut("/scope/git_evidence/recursive")
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let parents = recursive
        .get("commits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|commit| {
            commit
                .get("parents")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
        })
        .collect::<BTreeSet<_>>();
    let mut tips = recursive
        .get("commits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|commit| commit.get("commit_id").and_then(Value::as_str))
        .filter(|commit| !parents.contains(commit))
        .map(str::to_owned);
    let Some(tip) = tips.next() else {
        return false;
    };
    if tips.next().is_some() {
        return false;
    }
    let Some(spans) = recursive.get_mut("spans").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut matching = spans
        .iter_mut()
        .filter(|span| span.get("head_commit").and_then(Value::as_str) == Some(tip.as_str()));
    let Some(span) = matching.next() else {
        return false;
    };
    if matching.next().is_some() {
        return false;
    }
    let Some(commit_ids) = span.get_mut("commit_ids").and_then(Value::as_array_mut) else {
        return false;
    };
    let Some(position) = commit_ids
        .iter()
        .position(|commit| commit.as_str() == Some(tip.as_str()))
    else {
        return false;
    };
    commit_ids.remove(position);
    true
}

fn remove_action_member(structured: &mut Value, member: &str) -> bool {
    structured
        .pointer_mut("/scope/actions")
        .and_then(Value::as_array_mut)
        .and_then(|actions| actions.first_mut())
        .and_then(Value::as_object_mut)
        .and_then(|action| action.remove(member))
        .is_some()
}

fn install_operation_with_omission(structured: &mut Value, omitted: &str) -> bool {
    let mut operation = serde_json::Map::from_iter([
        ("kind".into(), Value::String("generated_plans".into())),
        ("state".into(), Value::String("prepared".into())),
        ("recovery".into(), Value::String("resume".into())),
        (
            "prepared_digest".into(),
            Value::String("sha256:prepared".into()),
        ),
        ("expected_head".into(), Value::String("commit:head".into())),
        ("resulting_commit".into(), Value::Null),
        (
            "snapshot_digest".into(),
            Value::String("sha256:snapshot".into()),
        ),
        ("target".into(), Value::Null),
        ("failure".into(), Value::Null),
        ("attestation_state".into(), Value::Null),
    ]);
    operation.remove(omitted);
    structured
        .pointer_mut("/scope/generated_operation")
        .is_some_and(|value| {
            *value = Value::Object(operation);
            true
        })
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
    case: &MatrixCase,
    program: &ValidatedPublicProgram,
    tasks: &TopologyTasks,
) -> Result<(OracleDependencyGraph, PreparedObservationExpectation), TopologyExecutionError> {
    let mut oracle = OracleDependencyGraph::try_new(tasks.project, tasks.identities)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    let seed_edits = invalid_precondition_edits(program.descriptor().semantic)
        .into_iter()
        .map(|mutation| oracle_edit_for_any(tasks, mutation))
        .collect::<Result<Vec<_>, _>>()?;
    oracle
        .apply_proposed_batch(&seed_edits)
        .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?;
    if program.descriptor().semantic == CaseSemantic::Neg11 {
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
    let expectation = match program.descriptor().semantic {
        CaseSemantic::Neg10 | CaseSemantic::Neg11 | CaseSemantic::Neg12 | CaseSemantic::Neg14 => {
            PreparedObservationExpectation::external_no_effect(case, &oracle)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?
        }
        _ => PreparedObservationExpectation::from_batch(
            oracle
                .prepare_batch_expectation(case, &request_edits)
                .map_err(|error| TopologyExecutionError::Oracle(format!("{error:?}")))?,
        ),
    };
    Ok((oracle, expectation))
}

fn invalid_precondition_edits(semantic: CaseSemantic) -> Vec<DependencyMutation> {
    let add = |target, prerequisite| DependencyMutation {
        kind: DependencyMutationKind::Add,
        target,
        prerequisite,
    };
    match semantic {
        CaseSemantic::Neg02 => vec![add(TaskReference::Two, TaskReference::One)],
        CaseSemantic::Neg05 => vec![add(TaskReference::One, TaskReference::Two)],
        CaseSemantic::Neg06 => vec![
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
    let generation = if edit.semantic == CaseSemantic::Neg10 {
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
    let document = scenario.document(path).map_err(fixture)?;
    let content = document.get("structuredContent").ok_or_else(|| {
        TopologyExecutionError::PublicReadback("candidate document omitted content".into())
    })?;
    let generation = required_u64(content, "/generation")?;
    let section_id = required_array(content, "/sections")?
        .iter()
        .find(|section| section.get("kind").and_then(Value::as_str) == Some("objective"))
        .and_then(|section| section.get("section_id"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            TopologyExecutionError::PublicReadback("candidate objective is absent".into())
        })?;
    scenario
        .replace_objective(
            path,
            generation,
            section_id,
            "Replacement candidate objective.",
        )
        .map_err(fixture)?;
    scenario
        .publish_revision(path, generation + 1)
        .map_err(fixture)?;
    let revisions = revision_paths("P01", 4, 1)
        .into_iter()
        .map(|revision| {
            if revision.starts_with(&format!("{path}/V")) {
                format!("{path}/V{:02}", generation + 1)
            } else {
                revision
            }
        })
        .collect::<Vec<_>>();
    scenario
        .publish_snapshot("P01", &revisions)
        .map_err(fixture)
}

fn apply_public_edits(
    transport: &mut ClosureGatedTopologyTransport,
    receipt_intent: &PreparedTopologyIntent,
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
    let status_record =
        transport.record(receipt_intent, PublicOperation::CoordinatorStatus, || {
            scenario.status_recorded("P01")
        })?;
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
        receipt_intent,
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
    receipt_intent: &PreparedTopologyIntent,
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
    let response = transport.record(receipt_intent, PublicOperation::CoordinatorEdit, || {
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
        if program.descriptor().semantic == CaseSemantic::Neg10 {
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
        if program.descriptor().semantic == CaseSemantic::Neg10 {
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
        if commit.commit_id.is_empty()
            || commit.tree_id.is_empty()
            || commit.changed_paths.iter().any(String::is_empty)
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
