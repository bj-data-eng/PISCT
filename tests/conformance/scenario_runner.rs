use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    time::Duration,
};

use serde_json::{Map, Value, json};

use super::lifecycle_oracle::FixtureRequestAuthority;
use super::{
    client::{McpClient, PendingToolCall},
    error::{FailureClass, HarnessError},
    fixture::ScenarioFixture,
    generated_lifecycle_compatibility::generated_oracle_before_execution,
    generated_lifecycle_model::{AuthorityMode, ExecutedLifecycleReceipt},
    generated_lifecycle_receipt::{
        GeneratedReceiptCapture, GeneratedReceiptSelection, request_target,
    },
    metrics::ScenarioMetrics,
    process::McpProcess,
    scenario_assertion::{AssertionContext, StateObservation, apply_assertion},
    scenario_capture::{
        BarrierResultId, CaptureSource, CaptureStore, NormalizedReadbackResult,
        OrderedBarrierResult, ReadbackResultId, fixture_capture_ids,
    },
    scenario_loader::{discover_scenario_files, load_scenario_file},
    scenario_model::{
        Assertion, Capture, Client, DatabaseFixture, ExpectedResult, FileChange, ParallelCall,
        Repository, StateEffect, Step, Tier, ValidatedScenario, WorkspaceMetadataMode,
        WorktreeSelector,
    },
    scenario_normalization::normalize_public_value,
    scenario_observation::{LifecycleObservationAdapter, OracleMismatch},
    scenario_report::FailureReport,
    scenario_tiers::RunnerTier,
    transaction_boundary::StoreSql as _,
};

const PROCESS_SETTLE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpectedObservation {
    Success,
    ToolError,
    ProtocolError,
    ProcessExit,
    Timeout,
    HarnessFailure,
}

impl ExpectedObservation {
    pub(crate) fn matches(self, expected: ExpectedResult) -> bool {
        matches!(
            (self, expected),
            (Self::Success, ExpectedResult::Success)
                | (Self::ToolError, ExpectedResult::ToolError)
                | (Self::ProtocolError, ExpectedResult::ProtocolError)
                | (Self::ProcessExit, ExpectedResult::ProcessExit)
                | (Self::Timeout, ExpectedResult::Timeout)
        )
    }

    pub(crate) const fn is_harness_failure(self) -> bool {
        matches!(self, Self::HarnessFailure)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::ToolError => "tool_error",
            Self::ProtocolError => "protocol_error",
            Self::ProcessExit => "process_exit",
            Self::Timeout => "timeout",
            Self::HarnessFailure => "harness_failure",
        }
    }
}

pub(crate) fn classify_expected_result(
    result: &Result<Value, HarnessError>,
) -> ExpectedObservation {
    match result {
        Ok(_) => ExpectedObservation::Success,
        Err(error) => match error.class {
            FailureClass::McpTool => ExpectedObservation::ToolError,
            FailureClass::Protocol | FailureClass::JsonRpc => ExpectedObservation::ProtocolError,
            FailureClass::Process => ExpectedObservation::ProcessExit,
            FailureClass::Timeout => ExpectedObservation::Timeout,
            FailureClass::Harness => ExpectedObservation::HarnessFailure,
        },
    }
}

#[derive(Debug)]
pub(crate) struct ScenarioRunReport {
    fixture_root: PathBuf,
    controls: Vec<&'static str>,
    state_effects: Vec<&'static str>,
    process_live_after_cleanup: u64,
    retained_readbacks: BTreeMap<String, NormalizedReadbackResult>,
    ordered_barrier_results: BTreeMap<String, OrderedBarrierResult>,
    oracle_receipts: BTreeSet<String>,
    generated_lifecycle_receipts: Vec<ExecutedLifecycleReceipt>,
}

impl ScenarioRunReport {
    pub(crate) fn fixture_root(&self) -> &Path {
        &self.fixture_root
    }

    pub(crate) fn executed_controls(&self) -> Vec<&'static str> {
        self.controls.clone()
    }

    pub(crate) fn observed_state_effects(&self) -> Vec<&'static str> {
        self.state_effects.clone()
    }

    pub(crate) fn process_live_after_cleanup(&self) -> u64 {
        self.process_live_after_cleanup
    }

    pub(crate) fn retained_readback(&self, id: &str) -> Option<&NormalizedReadbackResult> {
        self.retained_readbacks
            .get(ReadbackResultId::for_step(id).capture_id())
    }

    pub(crate) fn ordered_barrier_result(&self, group: &str) -> Option<&OrderedBarrierResult> {
        self.ordered_barrier_results
            .get(BarrierResultId::for_group(group).capture_id())
    }

    pub(crate) fn oracle_receipts(&self) -> &BTreeSet<String> {
        &self.oracle_receipts
    }

    pub(crate) fn generated_lifecycle_receipts(&self) -> &[ExecutedLifecycleReceipt] {
        &self.generated_lifecycle_receipts
    }
}

#[derive(Debug)]
struct RuntimeRepository {
    root: PathBuf,
    assignment_workspace: String,
    worktrees: BTreeMap<String, PathBuf>,
}

#[derive(Debug)]
struct RuntimeClient {
    repository: String,
    metadata: Value,
    metadata_mode: WorkspaceMetadataMode,
}

#[derive(Debug)]
struct RuntimeCall {
    id: String,
    client: String,
    tool: String,
    arguments: Map<String, Value>,
    expected: ExpectedResult,
    assertions: Vec<Assertion>,
    captures: Vec<Capture>,
    state_effect: StateEffect,
}

impl RuntimeCall {
    fn from_parallel(call: &ParallelCall) -> Self {
        Self {
            id: call.id().to_owned(),
            client: call.client().to_owned(),
            tool: call.tool().to_owned(),
            arguments: call.arguments().clone(),
            expected: call.expected(),
            assertions: call.assertions().to_vec(),
            captures: call.captures().to_vec(),
            state_effect: call.state_effect().clone(),
        }
    }
}

#[derive(Debug)]
struct PendingRuntimeCall {
    call: RuntimeCall,
    request: Value,
    before: Option<Value>,
    pending: Result<PendingToolCall, HarnessError>,
}

#[derive(Debug)]
struct PendingGroup {
    calls: Vec<PendingRuntimeCall>,
}

#[derive(Debug)]
struct CompletedRuntimeCall {
    observed: Value,
    publications: Vec<(String, Value)>,
}

#[derive(Debug, Clone, Copy)]
enum ParallelFinishOrder {
    Declared,
    ReverseForTest,
}

struct CallFailureEvidence<'a> {
    observed: Option<&'a Value>,
    oracle_state: Option<&'a Value>,
    error: Option<&'a HarnessError>,
    detail: String,
}

impl CallFailureEvidence<'_> {
    fn detail(detail: impl Into<String>) -> Self {
        Self {
            observed: None,
            oracle_state: None,
            error: None,
            detail: detail.into(),
        }
    }
}

struct ScenarioRuntime<'a> {
    validated: &'a ValidatedScenario,
    fixture: ScenarioFixture,
    repositories: BTreeMap<String, RuntimeRepository>,
    clients: BTreeMap<String, RuntimeClient>,
    process: Option<McpProcess>,
    transport_client: McpClient,
    captures: CaptureStore,
    groups: BTreeMap<String, PendingGroup>,
    controls: BTreeSet<&'static str>,
    state_effects: BTreeSet<&'static str>,
    metrics: ScenarioMetrics,
    parallel_finish_order: ParallelFinishOrder,
    oracle_adapter: Option<LifecycleObservationAdapter>,
    generated_receipt_capture: Option<GeneratedReceiptCapture>,
    generated_planning_finding: Option<GeneratedPlanningFinding>,
    generated_observation_mutation: Option<GeneratedObservationMutation>,
    generated_observation_mutation_active: bool,
    public_workspaces: RefCell<BTreeMap<String, String>>,
}

#[cfg(test)]
#[derive(Debug, Clone)]
struct GeneratedPlanningFinding {
    before_step: String,
    finding_id: String,
    path: String,
    activate_request_correction_oracle: bool,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GeneratedObservationMutation {
    ShiftGeneration,
    ReplaceDependencies,
    RetainInvalidatedTaskReview,
}

#[cfg(test)]
impl GeneratedObservationMutation {
    fn apply(self, observed: &mut Value) {
        match self {
            Self::ShiftGeneration => {
                if let Some(actions) = observed
                    .pointer_mut("/structuredContent/scope/actions")
                    .and_then(Value::as_array_mut)
                {
                    for action in actions {
                        if let Some(generation) = action.get("generation").and_then(Value::as_u64) {
                            action["generation"] = json!(generation.saturating_add(1));
                        }
                    }
                }
            }
            Self::ReplaceDependencies => {
                if let Some(actions) = observed
                    .pointer_mut("/structuredContent/scope/actions")
                    .and_then(Value::as_array_mut)
                {
                    for action in actions {
                        if action.get("dependencies").is_some() {
                            action["dependencies"] = json!(["P99"]);
                        }
                    }
                }
            }
            Self::RetainInvalidatedTaskReview => {
                let Some(actions) = observed
                    .pointer_mut("/structuredContent/scope/actions")
                    .and_then(Value::as_array_mut)
                else {
                    return;
                };
                let Some(corrective) = actions.iter().find(|action| {
                    action.get("path").and_then(Value::as_str) == Some("P01/I01/S01/C01/T01")
                        && action.get("action").and_then(Value::as_str) == Some("implement")
                        && action.get("stage").and_then(Value::as_str) == Some("implementation")
                        && action.get("state").and_then(Value::as_str) == Some("pending")
                        && action
                            .get("generation")
                            .and_then(Value::as_u64)
                            .is_some_and(|generation| generation > 1)
                }) else {
                    return;
                };
                let mut retained = corrective.clone();
                retained["action"] = json!("review");
                retained["assignment"] = Value::Null;
                retained["generation"] = json!(
                    retained["generation"]
                        .as_u64()
                        .expect("selected corrective generation")
                        .saturating_sub(1)
                );
                retained["persisted_gate"] = Value::Null;
                retained["reservation"] = Value::Null;
                retained["role"] = json!("reviewer");
                retained["stage"] = json!("task_review");
                retained["state"] = json!("accepted");
                actions.push(retained);
            }
        }
    }
}

pub(super) fn run_checked_in_scenario_by_id(
    _authority: &super::scenarios::ValidatedDispatch,
    scenario_id: &str,
) -> Result<ScenarioRunReport, String> {
    run_checked_in_scenario_by_id_with_order(scenario_id, ParallelFinishOrder::Declared)
}

#[cfg(test)]
pub(super) fn run_checked_in_scenario_reversing_parallel_for_test(
    _authority: &super::scenarios::ValidatedDispatch,
    scenario_id: &str,
) -> Result<ScenarioRunReport, String> {
    run_checked_in_scenario_by_id_with_order(scenario_id, ParallelFinishOrder::ReverseForTest)
}

fn run_checked_in_scenario_by_id_with_order(
    scenario_id: &str,
    parallel_finish_order: ParallelFinishOrder,
) -> Result<ScenarioRunReport, String> {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/scenario_cases/schema-v1");
    let paths = discover_scenario_files(&root).map_err(|error| error.to_string())?;
    for path in paths {
        let scenario = load_scenario_file(&path).map_err(|error| error.to_string())?;
        if scenario.document().id() == scenario_id {
            return run_validated_scenario(&scenario, parallel_finish_order);
        }
    }
    Err(format!("checked-in scenario {scenario_id:?} was not found"))
}

fn run_validated_scenario(
    validated: &ValidatedScenario,
    parallel_finish_order: ParallelFinishOrder,
) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated, parallel_finish_order)?;
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

#[cfg(test)]
pub(super) fn run_validated_scenario_for_generated_test(
    validated: &ValidatedScenario,
) -> Result<ScenarioRunReport, String> {
    run_validated_scenario(validated, ParallelFinishOrder::Declared)
}

pub(super) fn run_validated_scenario_for_generated_receipt_test(
    validated: &ValidatedScenario,
    selection: GeneratedReceiptSelection,
) -> Result<ScenarioRunReport, String> {
    run_validated_scenario_for_generated_receipt_test_with_observation_mutation(
        validated, selection, None,
    )
}

pub(super) fn run_validated_scenario_for_generated_receipt_test_with_observation_mutation(
    validated: &ValidatedScenario,
    selection: GeneratedReceiptSelection,
    observation_mutation: Option<GeneratedObservationMutation>,
) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated, ParallelFinishOrder::Declared)?;
    runtime.generated_receipt_capture = Some(GeneratedReceiptCapture::new(selection));
    runtime.generated_observation_mutation = observation_mutation;
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

pub(super) fn run_validated_scenario_with_open_planning_finding_for_generated_receipt_test(
    validated: &ValidatedScenario,
    selection: GeneratedReceiptSelection,
    observation_mutation: Option<GeneratedObservationMutation>,
    before_step: &str,
    finding_id: &str,
    path: &str,
) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated, ParallelFinishOrder::Declared)?;
    runtime.generated_receipt_capture = Some(GeneratedReceiptCapture::new(selection));
    runtime.generated_observation_mutation = observation_mutation;
    runtime.generated_planning_finding = Some(GeneratedPlanningFinding {
        before_step: before_step.to_owned(),
        finding_id: finding_id.to_owned(),
        path: path.to_owned(),
        activate_request_correction_oracle: false,
    });
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

#[cfg(test)]
pub(super) fn run_validated_scenario_with_open_planning_finding_for_generated_test(
    validated: &ValidatedScenario,
    before_step: &str,
    finding_id: &str,
    path: &str,
) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated, ParallelFinishOrder::Declared)?;
    runtime.oracle_adapter = None;
    runtime.generated_planning_finding = Some(GeneratedPlanningFinding {
        before_step: before_step.to_owned(),
        finding_id: finding_id.to_owned(),
        path: path.to_owned(),
        activate_request_correction_oracle: true,
    });
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

#[cfg(test)]
pub(super) fn run_validated_scenario_with_open_planning_finding_without_oracle_for_generated_test(
    validated: &ValidatedScenario,
    before_step: &str,
    finding_id: &str,
    path: &str,
) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated, ParallelFinishOrder::Declared)?;
    runtime.oracle_adapter = None;
    runtime.generated_planning_finding = Some(GeneratedPlanningFinding {
        before_step: before_step.to_owned(),
        finding_id: finding_id.to_owned(),
        path: path.to_owned(),
        activate_request_correction_oracle: false,
    });
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

#[cfg(test)]
pub(super) fn run_failing_validated_scenario_for_test(
    _authority: &super::scenarios::ValidatedDispatch,
    validated: &ValidatedScenario,
) -> Result<(String, PathBuf), String> {
    run_failing_validated_scenario_for_characterization(validated)
}

#[cfg(test)]
fn run_failing_validated_scenario_for_characterization(
    validated: &ValidatedScenario,
) -> Result<(String, PathBuf), String> {
    let mut runtime = ScenarioRuntime::new(validated, ParallelFinishOrder::Declared)?;
    let fixture_root = runtime.fixture.root().to_owned();
    let error = runtime
        .execute()
        .expect_err("diagnostic regression scenario must fail");
    runtime.fixture.retain_on_failure();
    runtime.stop_gracefully()?;
    Ok((error, fixture_root))
}

#[cfg(test)]
fn run_checked_in_scenario_by_id_for_characterization(
    scenario_id: &str,
) -> Result<ScenarioRunReport, String> {
    run_checked_in_scenario_by_id_with_order(scenario_id, ParallelFinishOrder::Declared)
}

#[cfg(test)]
fn run_checked_in_scenario_reversing_parallel_for_characterization(
    scenario_id: &str,
) -> Result<ScenarioRunReport, String> {
    run_checked_in_scenario_by_id_with_order(scenario_id, ParallelFinishOrder::ReverseForTest)
}

impl<'a> ScenarioRuntime<'a> {
    fn new(
        validated: &'a ValidatedScenario,
        parallel_finish_order: ParallelFinishOrder,
    ) -> Result<Self, String> {
        let document = validated.document();
        let metrics = ScenarioMetrics::new();
        let fixture = ScenarioFixture::new(document.id(), metrics.clone())?;
        let mut repositories = BTreeMap::new();
        let mut captures = CaptureStore::new();

        for (index, declaration) in document.repositories().iter().enumerate() {
            let root = if index == 0 {
                fixture.repository().to_owned()
            } else {
                fixture.add_repository(declaration.id())?
            };
            install_fixture_packet(declaration, &root)?;
            let mut worktrees = BTreeMap::new();
            for worktree in declaration.linked_worktrees() {
                let path = if index == 0 {
                    fixture.add_linked_worktree(&format!("{}-{worktree}", declaration.id()))?
                } else {
                    add_linked_worktree(&fixture, declaration.id(), worktree, &root)?
                };
                worktrees.insert(worktree.clone(), path);
            }
            let head = git_output(&root, ["rev-parse", "HEAD"])?;
            let assignment_workspace = git_output(
                &root,
                ["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?
            .trim()
            .to_owned();
            let automatic = fixture_capture_ids(
                declaration.id(),
                declaration.linked_worktrees().iter().map(String::as_str),
            );
            captures
                .publish(
                    automatic[0].capture_id(),
                    Value::String(root.to_string_lossy().into_owned()),
                    CaptureSource::FixturePath,
                )
                .map_err(|error| error.to_string())?;
            captures
                .publish(
                    automatic[1].capture_id(),
                    Value::String(head.trim().to_owned()),
                    CaptureSource::FixtureHead,
                )
                .map_err(|error| error.to_string())?;
            for (capture, worktree) in automatic.iter().skip(2).zip(declaration.linked_worktrees())
            {
                let path = worktrees
                    .get(worktree)
                    .expect("each declared worktree has a fixture path");
                captures
                    .publish(
                        capture.capture_id(),
                        Value::String(path.to_string_lossy().into_owned()),
                        CaptureSource::FixturePath,
                    )
                    .map_err(|error| error.to_string())?;
            }
            repositories.insert(
                declaration.id().to_owned(),
                RuntimeRepository {
                    root,
                    assignment_workspace,
                    worktrees,
                },
            );
        }

        prepare_database_fixture(document.database_fixture(), &fixture, &metrics)?;
        let process = spawn_initialized(&fixture)?;
        let transport_client = process.client();
        let clients = build_clients(document.clients(), &repositories, &fixture)?;
        let oracle_adapter = document.lifecycle_oracle().map(|_| {
            let import_authority = document
                .repositories()
                .first()
                .and_then(|repository| validated.import_authority(repository.id()))
                .cloned();
            let oracle_workspace = document
                .repositories()
                .first()
                .and_then(|repository| repositories.get(repository.id()))
                .map(|repository| repository.assignment_workspace.clone())
                .expect("validated lifecycle fixture has one normalized repository");
            LifecycleObservationAdapter::for_fixture(oracle_workspace, import_authority)
        });
        Ok(Self {
            validated,
            fixture,
            repositories,
            clients,
            process: Some(process),
            transport_client,
            captures,
            groups: BTreeMap::new(),
            controls: BTreeSet::new(),
            state_effects: BTreeSet::new(),
            metrics,
            parallel_finish_order,
            oracle_adapter,
            generated_receipt_capture: None,
            generated_planning_finding: None,
            generated_observation_mutation: None,
            generated_observation_mutation_active: false,
            public_workspaces: RefCell::new(BTreeMap::new()),
        })
    }

    fn execute(&mut self) -> Result<(), String> {
        for (index, step) in self.validated.document().steps().iter().enumerate() {
            let pending_finding = self
                .generated_planning_finding
                .as_ref()
                .filter(|finding| finding.before_step == step.id())
                .cloned();
            if let Some(finding) = pending_finding {
                let client = match step {
                    Step::McpCall { client, .. } => Some(client.clone()),
                    _ => None,
                };
                self.install_generated_planning_finding(&finding, client.as_deref())?;
                self.generated_planning_finding = None;
            }
            match step {
                Step::McpCall {
                    id,
                    client,
                    tool,
                    arguments,
                    expected,
                    assertions,
                    captures,
                    state_effect,
                } => {
                    self.controls.insert("mcp_call");
                    self.execute_call(
                        index,
                        RuntimeCall {
                            id: id.clone(),
                            client: client.clone(),
                            tool: tool.clone(),
                            arguments: arguments.clone(),
                            expected: *expected,
                            assertions: assertions.clone(),
                            captures: captures.clone(),
                            state_effect: state_effect.clone(),
                        },
                        CaptureSource::Response,
                    )?;
                }
                Step::Readback {
                    id,
                    client,
                    tool,
                    arguments,
                    expected,
                    assertions,
                    captures,
                    state_effect,
                } => {
                    self.controls.insert("readback");
                    let completed = self.execute_call(
                        index,
                        RuntimeCall {
                            id: id.clone(),
                            client: client.clone(),
                            tool: tool.clone(),
                            arguments: arguments.clone(),
                            expected: *expected,
                            assertions: assertions.clone(),
                            captures: captures.clone(),
                            state_effect: state_effect.clone(),
                        },
                        CaptureSource::Response,
                    )?;
                    self.captures
                        .publish_readback(
                            ReadbackResultId::for_step(id),
                            NormalizedReadbackResult::new(&completed.observed),
                        )
                        .map_err(|error| {
                            self.control_failure(index, id, "-", Value::Null, error.to_string())
                        })?;
                }
                Step::GitCommit {
                    id,
                    repository,
                    changes,
                    author_time,
                    committer_time,
                    message,
                    capture,
                } => {
                    self.controls.insert("git_commit");
                    let root = self.repository_root(repository)?.to_owned();
                    apply_file_changes(&root, changes).map_err(|error| {
                        self.control_failure(
                            index,
                            id,
                            repository,
                            json!({"changes":format!("{changes:?}")}),
                            error,
                        )
                    })?;
                    let commit =
                        commit_changes(&root, changes, *author_time, *committer_time, message)
                            .map_err(|error| {
                                self.control_failure(
                                    index,
                                    id,
                                    repository,
                                    json!({"message":message}),
                                    error,
                                )
                            })?;
                    self.captures
                        .publish(capture, Value::String(commit), CaptureSource::GitCommit)
                        .map_err(|error| {
                            self.control_failure(
                                index,
                                id,
                                repository,
                                Value::Null,
                                error.to_string(),
                            )
                        })?;
                }
                Step::GitDirty {
                    id,
                    repository,
                    changes,
                } => {
                    self.controls.insert("git_dirty");
                    let root = self.repository_root(repository)?.to_owned();
                    apply_file_changes(&root, changes).map_err(|error| {
                        self.control_failure(
                            index,
                            id,
                            repository,
                            json!({"changes":format!("{changes:?}")}),
                            error,
                        )
                    })?;
                }
                Step::GitClean {
                    id,
                    repository,
                    paths,
                } => {
                    self.controls.insert("git_clean");
                    let root = self.repository_root(repository)?.to_owned();
                    clean_declared_paths(&root, paths).map_err(|error| {
                        self.control_failure(index, id, repository, json!({"paths":paths}), error)
                    })?;
                }
                Step::ServerRestart { id } => {
                    self.controls.insert("server_restart");
                    self.stop_gracefully().map_err(|error| {
                        self.control_failure(index, id, "-", Value::Null, error)
                    })?;
                    let process = spawn_initialized(&self.fixture).map_err(|error| {
                        self.control_failure(index, id, "-", Value::Null, error)
                    })?;
                    self.transport_client = process.client();
                    self.process = Some(process);
                }
                Step::LeaderKill { id } => {
                    self.controls.insert("leader_kill");
                    self.kill_leader().map_err(|error| {
                        self.control_failure(index, id, "-", Value::Null, error)
                    })?;
                }
                Step::Parallel { id, group, calls } => {
                    self.controls.insert("parallel");
                    self.begin_parallel(index, id, group, calls)?;
                }
                Step::Barrier { id, group } => {
                    self.controls.insert("barrier");
                    self.finish_parallel(index, id, group)?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn install_generated_planning_finding(
        &mut self,
        finding: &GeneratedPlanningFinding,
        oracle_client: Option<&str>,
    ) -> Result<(), String> {
        self.stop_gracefully()?;
        insert_open_planning_finding(self.fixture.database(), finding)?;
        let process = spawn_initialized(&self.fixture)?;
        self.transport_client = process.client();
        self.process = Some(process);
        if finding.activate_request_correction_oracle {
            let client = oracle_client.ok_or_else(|| {
                "generated request-correction oracle requires an MCP call step".to_owned()
            })?;
            let last_public_state = self.public_status(client)?;
            let repository = self
                .validated
                .document()
                .repositories()
                .first()
                .and_then(|repository| self.repositories.get(repository.id()))
                .ok_or_else(|| {
                    "generated request-correction fixture has no primary repository".to_owned()
                })?;
            self.oracle_adapter = Some(
                LifecycleObservationAdapter::for_generated_request_correction(
                    repository.assignment_workspace.clone(),
                    last_public_state,
                ),
            );
        }
        Ok(())
    }

    fn execute_call(
        &mut self,
        index: usize,
        call: RuntimeCall,
        source: CaptureSource,
    ) -> Result<CompletedRuntimeCall, String> {
        let arguments = self
            .captures
            .substitute(&Value::Object(call.arguments.clone()))
            .map_err(|error| {
                self.call_failure(
                    index,
                    &call,
                    Value::Null,
                    CallFailureEvidence::detail(error.to_string()),
                )
            })?;
        let before = self.capture_before_state(&call)?;
        let generated_target = self
            .generated_receipt_capture
            .as_ref()
            .is_some_and(|capture| capture.is_target_step(&call.id));
        let generated_state_observer = self
            .generated_receipt_capture
            .as_ref()
            .and_then(|capture| capture.state_observer_client(&call.id))
            .unwrap_or(call.client.as_str())
            .to_owned();
        let generated_public_before = if generated_target {
            let target = request_target(&arguments);
            let target = target.as_str().ok_or_else(|| {
                format!(
                    "generated receipt target {} is not a canonical path",
                    call.id
                )
            })?;
            match self.public_status_at(&generated_state_observer, Some(target)) {
                Ok(status) => Some(status),
                Err(_) if call.tool == "coordinator_start" => before.clone(),
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        let has_fixture_authority = self
            .clients
            .get(&call.client)
            .is_some_and(|client| client.metadata_mode == WorkspaceMetadataMode::Canonical);
        let (client, metadata, repository) = self.client_context(&call.client)?;
        let assignment_workspace = self
            .repositories
            .get(&repository)
            .map(|repository| repository.assignment_workspace.as_str())
            .ok_or_else(|| format!("runtime repository {repository:?} is missing"))?;
        if generated_target {
            self.oracle_adapter = None;
        }
        let generated_oracle_activated = generated_target;
        let mut generated_authority_mode = None;
        if generated_oracle_activated {
            let inputs =
                generated_oracle_before_execution(self.validated, &call.id, assignment_workspace)
                    .ok_or_else(|| {
                    format!(
                        "generated receipt target {} has no authoritative oracle pre-state",
                        call.id
                    )
                })?;
            let mut adapter = LifecycleObservationAdapter::for_generated_receipt_case(
                inputs.oracle,
                generated_public_before.clone().unwrap_or(Value::Null),
            );
            generated_authority_mode = Some(inputs.authority_mode);
            let generated_actor_public_workspace =
                self.public_workspace_for_client(&call.client)?;
            adapter.seed_generated_workspace_alias(
                assignment_workspace.to_owned(),
                generated_actor_public_workspace.to_owned(),
            );
            for input in inputs.assignment_keys {
                let workspace = self.public_workspace_for_repository(&input.repository)?;
                let repository_assignment_workspace = self
                    .repositories
                    .get(&input.repository)
                    .map(|repository| repository.assignment_workspace.clone())
                    .ok_or_else(|| {
                        format!(
                            "generated oracle assignment repository {:?} is missing",
                            input.repository
                        )
                    })?;
                let context_digest = self
                    .captures
                    .get(&input.context_reference)
                    .map_err(|error| error.to_string())?
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        format!(
                            "generated oracle assignment context {:?} is not text",
                            input.context_reference
                        )
                    })?;
                adapter.seed_generated_workspace_alias(
                    repository_assignment_workspace,
                    workspace.clone(),
                );
                adapter.seed_generated_assignment_key(
                    workspace,
                    input.path,
                    input.action.to_owned(),
                    input.generation,
                    context_digest,
                );
            }
            self.oracle_adapter = Some(adapter);
        }
        let oracle_authority = match generated_authority_mode {
            Some(AuthorityMode::WrongAssignmentKey) => {
                FixtureRequestAuthority::GeneratedWrongAssignmentKey(assignment_workspace)
            }
            Some(AuthorityMode::StaleGeneration) => {
                FixtureRequestAuthority::GeneratedStaleGeneration(assignment_workspace)
            }
            Some(AuthorityMode::WrongWorkspace) => {
                FixtureRequestAuthority::GeneratedWrongWorkspace(assignment_workspace)
            }
            Some(AuthorityMode::Authorized) | None if has_fixture_authority => {
                FixtureRequestAuthority::CanonicalWorkspace(assignment_workspace)
            }
            Some(AuthorityMode::Authorized) | None => FixtureRequestAuthority::Unavailable,
        };
        let request = json!({
            "method":"tools/call",
            "name":call.tool,
            "arguments":arguments,
            "_meta":metadata
        });
        let oracle_prepare = self.oracle_adapter.as_mut().map(|adapter| {
            adapter.prepare_in_workspace(
                &call.id,
                &call.tool,
                request.get("arguments").unwrap_or(&Value::Null),
                oracle_authority,
            )
        });
        if let Some(Err(mismatch)) = oracle_prepare {
            return Err(self.oracle_failure(index, &call, request, mismatch));
        }
        let prepared_receipt_intent = self.oracle_adapter.as_ref().and_then(|adapter| {
            adapter.prepared_receipt_intent(
                &call.id,
                &call.tool,
                request.get("arguments").unwrap_or(&Value::Null),
            )
        });
        let generated_client_workspace = generated_target
            .then(|| self.public_workspace_for_client(&call.client))
            .transpose()?;
        if let Some(capture) = &mut self.generated_receipt_capture
            && capture.is_target_step(&call.id)
        {
            capture
                .prepare_target(
                    &call.id,
                    &call.client,
                    &call.tool,
                    request.get("arguments").unwrap_or(&Value::Null),
                    generated_client_workspace
                        .as_deref()
                        .expect("generated target workspace was resolved"),
                    &request_target(request.get("arguments").unwrap_or(&Value::Null)),
                    generated_public_before.as_ref().unwrap_or(&Value::Null),
                    prepared_receipt_intent,
                )
                .map_err(|error| format!("generated receipt preparation failed: {error:?}"))?;
        }
        let mut result = if matches!(call.tool.as_str(), "resources/list" | "resources/read") {
            client.request(&call.tool, arguments)
        } else {
            client.call_tool(&call.tool, arguments, Some(metadata))
        };
        if generated_target {
            self.generated_observation_mutation_active = true;
        }
        if self.generated_observation_mutation_active
            && let (Some(mutation), Ok(observed)) =
                (self.generated_observation_mutation, result.as_mut())
        {
            mutation.apply(observed);
        }
        let completed = self.complete_call(
            index, call, request, repository, before, result, source, false,
        )?;
        if generated_target {
            self.oracle_adapter = None;
        }
        Ok(completed)
    }

    fn begin_parallel(
        &mut self,
        index: usize,
        id: &str,
        group: &str,
        calls: &[ParallelCall],
    ) -> Result<(), String> {
        self.captures
            .reserve_barrier(BarrierResultId::for_group(group))
            .map_err(|error| {
                self.control_failure(index, id, "-", json!({"group":group}), error.to_string())
            })?;
        for capture in calls.iter().flat_map(ParallelCall::captures) {
            self.captures
                .reserve_parallel([capture.id()])
                .map_err(|error| {
                    self.control_failure(index, id, "-", json!({"group":group}), error.to_string())
                })?;
        }
        let mut pending_calls = Vec::with_capacity(calls.len());
        for authored in calls {
            let call = RuntimeCall::from_parallel(authored);
            let arguments = self
                .captures
                .substitute(&Value::Object(call.arguments.clone()))
                .map_err(|error| {
                    self.call_failure(
                        index,
                        &call,
                        Value::Null,
                        CallFailureEvidence::detail(error.to_string()),
                    )
                })?;
            let before = self.capture_before_state(&call)?;
            let has_fixture_authority = self
                .clients
                .get(&call.client)
                .is_some_and(|client| client.metadata_mode == WorkspaceMetadataMode::Canonical);
            let (client, metadata, repository) = self.client_context(&call.client)?;
            let assignment_workspace = self
                .repositories
                .get(&repository)
                .map(|repository| repository.assignment_workspace.as_str())
                .ok_or_else(|| format!("runtime repository {repository:?} is missing"))?;
            let oracle_authority = if has_fixture_authority {
                FixtureRequestAuthority::CanonicalWorkspace(assignment_workspace)
            } else {
                FixtureRequestAuthority::Unavailable
            };
            let request = json!({
                "method":"tools/call",
                "name":call.tool,
                "arguments":arguments,
                "_meta":metadata
            });
            let oracle_prepare = self.oracle_adapter.as_mut().map(|adapter| {
                adapter.prepare_in_workspace(
                    &call.id,
                    &call.tool,
                    request.get("arguments").unwrap_or(&Value::Null),
                    oracle_authority,
                )
            });
            if let Some(Err(mismatch)) = oracle_prepare {
                return Err(self.oracle_failure(index, &call, request, mismatch));
            }
            let pending = if matches!(call.tool.as_str(), "resources/list" | "resources/read") {
                Err(HarnessError::new(
                    super::error::FailureClass::Harness,
                    "resource protocol methods are not supported inside parallel controls",
                ))
            } else {
                client.begin_tool_call(&call.tool, arguments, Some(metadata))
            };
            pending_calls.push(PendingRuntimeCall {
                call,
                request,
                before,
                pending,
            });
        }
        self.groups.insert(
            group.to_owned(),
            PendingGroup {
                calls: pending_calls,
            },
        );
        Ok(())
    }

    fn finish_parallel(&mut self, index: usize, id: &str, group: &str) -> Result<(), String> {
        let pending = self.groups.remove(group).ok_or_else(|| {
            self.control_failure(
                index,
                id,
                "-",
                json!({"group":group}),
                "parallel group is not active",
            )
        })?;
        let mut pending_calls = pending.calls.into_iter().enumerate().collect::<Vec<_>>();
        if matches!(
            self.parallel_finish_order,
            ParallelFinishOrder::ReverseForTest
        ) {
            pending_calls.reverse();
        }
        let mut completions = Vec::with_capacity(pending_calls.len());
        for (declared_index, pending_call) in pending_calls {
            let (_, _, repository) = self.client_context(&pending_call.call.client)?;
            let client = self.active_client();
            let result = match pending_call.pending {
                Ok(pending) => client.finish_tool_call(pending),
                Err(error) => Err(error),
            };
            let completed = self.complete_call(
                index,
                pending_call.call,
                pending_call.request,
                repository,
                pending_call.before,
                result,
                CaptureSource::ParallelResponse,
                true,
            )?;
            completions.push((declared_index, completed));
        }
        completions.sort_by_key(|(declared_index, _)| *declared_index);
        for (_, completed) in &completions {
            for (capture, value) in &completed.publications {
                self.captures
                    .publish_parallel(capture, value.clone(), CaptureSource::ParallelResponse)
                    .map_err(|error| {
                        self.control_failure(
                            index,
                            id,
                            "-",
                            json!({"group":group}),
                            error.to_string(),
                        )
                    })?;
            }
        }
        let barrier =
            OrderedBarrierResult::new(completions.iter().map(|(_, completed)| &completed.observed));
        self.captures
            .publish_barrier(BarrierResultId::for_group(group), barrier)
            .map_err(|error| {
                self.control_failure(index, id, "-", json!({"group":group}), error.to_string())
            })?;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one completed typed call carries its authored and observed execution phases"
    )]
    fn complete_call(
        &mut self,
        index: usize,
        call: RuntimeCall,
        request: Value,
        repository: String,
        before: Option<Value>,
        result: Result<Value, HarnessError>,
        source: CaptureSource,
        defer_publication: bool,
    ) -> Result<CompletedRuntimeCall, String> {
        let observed_class = classify_expected_result(&result);
        if observed_class.is_harness_failure() || !observed_class.matches(call.expected) {
            let observed = observed_value(&result);
            return Err(self.call_failure(
                index,
                &call,
                request,
                CallFailureEvidence {
                    observed: Some(&observed),
                    oracle_state: None,
                    error: result.as_ref().err(),
                    detail: format!(
                        "expected {:?}, observed {}",
                        call.expected,
                        observed_class.label()
                    ),
                },
            ));
        }
        let observed = observed_value(&result);
        let state = self.capture_after_state(&call, before).map_err(|error| {
            self.call_failure(
                index,
                &call,
                request.clone(),
                CallFailureEvidence {
                    observed: Some(&observed),
                    oracle_state: None,
                    error: result.as_ref().err(),
                    detail: error,
                },
            )
        })?;
        let captured_public_state = state.as_ref().map(StateObservation::public_readback);
        let oracle_public_state = self.oracle_adapter.as_ref().and_then(|adapter| {
            adapter.public_state_for_prepared_request(&observed, captured_public_state)
        });
        let oracle_result = self.oracle_adapter.as_mut().map(|adapter| {
            adapter.observe_prepared(
                &call.id,
                &call.tool,
                request.get("arguments").unwrap_or(&Value::Null),
                &observed,
                oracle_public_state,
            )
        });
        let oracle_closure = match oracle_result {
            Some(Ok(closed)) => Some(closed),
            Some(Err(mismatch)) => {
                return Err(self.oracle_failure(index, &call, request.clone(), mismatch));
            }
            None => None,
        };
        let context = AssertionContext {
            observed: &observed,
            error: result.as_ref().err(),
            captures: &self.captures,
            state: state.as_ref(),
        };
        for assertion in &call.assertions {
            apply_assertion(assertion, &context).map_err(|error| {
                self.call_failure(
                    index,
                    &call,
                    request.clone(),
                    CallFailureEvidence {
                        observed: Some(&observed),
                        oracle_state: state.as_ref().map(StateObservation::diagnostic_value),
                        error: result.as_ref().err(),
                        detail: error.to_string(),
                    },
                )
            })?;
        }
        let mut publications = Vec::new();
        for capture in &call.captures {
            let value = observed
                .pointer(capture.pointer())
                .cloned()
                .ok_or_else(|| {
                    self.call_failure(
                        index,
                        &call,
                        request.clone(),
                        CallFailureEvidence {
                            observed: Some(&observed),
                            oracle_state: state.as_ref().map(StateObservation::diagnostic_value),
                            error: result.as_ref().err(),
                            detail: format!(
                                "capture {:?} pointer {:?} did not resolve",
                                capture.id(),
                                capture.pointer()
                            ),
                        },
                    )
                })?;
            if defer_publication {
                publications.push((capture.id().to_owned(), value));
            } else {
                self.captures
                    .publish(capture.id(), value, source)
                    .map_err(|error| {
                        self.call_failure(
                            index,
                            &call,
                            request.clone(),
                            CallFailureEvidence {
                                observed: Some(&observed),
                                oracle_state: state
                                    .as_ref()
                                    .map(StateObservation::diagnostic_value),
                                error: result.as_ref().err(),
                                detail: error.to_string(),
                            },
                        )
                    })?;
            }
        }
        if let Some(capture) = &mut self.generated_receipt_capture {
            capture
                .close_target(&call.id, &observed, captured_public_state, oracle_closure)
                .map_err(|error| format!("generated receipt call closure failed: {error:?}"))?;
            capture
                .close_explicit_readback(&call.id, &observed)
                .map_err(|error| format!("generated receipt readback closure failed: {error:?}"))?;
        }
        let _repository = repository;
        Ok(CompletedRuntimeCall {
            observed,
            publications,
        })
    }

    fn capture_before_state(&mut self, call: &RuntimeCall) -> Result<Option<Value>, String> {
        self.state_effects
            .insert(state_effect_label(&call.state_effect));
        if matches!(call.state_effect, StateEffect::None) {
            return Ok(None);
        }
        let observer = self
            .generated_receipt_capture
            .as_ref()
            .and_then(|capture| capture.state_observer_client(&call.id))
            .unwrap_or(call.client.as_str())
            .to_owned();
        self.public_status(&observer).map(Some)
    }

    fn capture_after_state(
        &mut self,
        call: &RuntimeCall,
        before: Option<Value>,
    ) -> Result<Option<StateObservation>, String> {
        let Some(before) = before else {
            return Ok(None);
        };
        let (after, cursor_after) = match &call.state_effect {
            StateEffect::None => return Ok(None),
            StateEffect::Unchanged | StateEffect::CursorDelta { .. } => {
                let observer = self
                    .generated_receipt_capture
                    .as_ref()
                    .and_then(|capture| capture.state_observer_client(&call.id))
                    .unwrap_or(call.client.as_str())
                    .to_owned();
                let after = self.public_status(&observer)?;
                let cursor_after = public_cursor(&after);
                (after, cursor_after)
            }
            StateEffect::Readback {
                tool, arguments, ..
            } => {
                let arguments = self
                    .captures
                    .substitute(&Value::Object(arguments.clone()))
                    .map_err(|error| error.to_string())?;
                let (client, metadata, _) = self.client_context(&call.client)?;
                let mut after = client
                    .call_tool(tool, arguments, Some(metadata))
                    .map_err(|error| error.to_string())?;
                if self.generated_observation_mutation_active
                    && let Some(mutation) = self.generated_observation_mutation
                {
                    mutation.apply(&mut after);
                }
                let cursor_after = public_cursor(&self.public_status(&call.client)?);
                (after, cursor_after)
            }
        };
        let observation = StateObservation::new(
            before.clone(),
            after.clone(),
            public_cursor(&before),
            cursor_after,
        );
        match &call.state_effect {
            StateEffect::Unchanged => {
                if normalize_public_value(&before) != normalize_public_value(&after) {
                    return Err(format!(
                        "declared unchanged state effect changed public state: before={} after={}",
                        normalize_public_value(&before),
                        normalize_public_value(&after)
                    ));
                }
            }
            StateEffect::CursorDelta { delta } => {
                let before_cursor = public_cursor(&before).unwrap_or(0);
                let observed = public_cursor(&after)
                    .and_then(|after_cursor| after_cursor.checked_sub(before_cursor));
                if observed != Some(*delta) {
                    return Err(format!(
                        "declared cursor delta {delta} observed {observed:?}"
                    ));
                }
            }
            StateEffect::Readback { assertions, .. } => {
                let context = AssertionContext {
                    observed: &after,
                    error: None,
                    captures: &self.captures,
                    state: Some(&observation),
                };
                for assertion in assertions {
                    apply_assertion(assertion, &context)
                        .map_err(|error| format!("state readback assertion failed: {error}"))?;
                }
            }
            StateEffect::None => {}
        }
        Ok(Some(observation))
    }

    fn public_status(&self, client_id: &str) -> Result<Value, String> {
        self.public_status_at(client_id, None)
    }

    fn public_status_at(&self, client_id: &str, path: Option<&str>) -> Result<Value, String> {
        let declaration = self
            .clients
            .get(client_id)
            .ok_or_else(|| format!("runtime client {client_id:?} is missing"))?;
        let observer = if declaration.metadata_mode == WorkspaceMetadataMode::Canonical {
            declaration
        } else {
            self.clients
                .values()
                .find(|candidate| {
                    candidate.repository == declaration.repository
                        && candidate.metadata_mode == WorkspaceMetadataMode::Canonical
                })
                .ok_or_else(|| {
                    format!("client {client_id:?} needs a canonical same-repository state observer")
                })?
        };
        let arguments = path.map_or_else(
            || json!({"format":"json"}),
            |path| json!({"path":path,"format":"json"}),
        );
        let mut result = self
            .active_client()
            .call_tool(
                "coordinator_status",
                arguments,
                Some(observer.metadata.clone()),
            )
            .map_err(|error| format!("public state readback failed: {error}"))?;
        if self.generated_observation_mutation_active
            && let Some(mutation) = self.generated_observation_mutation
        {
            mutation.apply(&mut result);
        }
        if let Some(workspace) = public_workspace_key(&result) {
            let mut cache = self.public_workspaces.borrow_mut();
            cache.insert(client_id.to_owned(), workspace.to_owned());
            cache.insert(observer.repository.clone(), workspace.to_owned());
        }
        Ok(result)
    }

    fn public_workspace_for_client(&self, client_id: &str) -> Result<String, String> {
        if let Some(workspace) = self.public_workspaces.borrow().get(client_id) {
            return Ok(workspace.clone());
        }
        let status = self.public_status(client_id)?;
        public_workspace_key(&status)
            .map(str::to_owned)
            .ok_or_else(|| format!("runtime client {client_id:?} has no public provenance"))
    }

    fn public_workspace_for_repository(&self, repository: &str) -> Result<String, String> {
        if let Some(workspace) = self.public_workspaces.borrow().get(repository) {
            return Ok(workspace.clone());
        }
        let client = self
            .clients
            .iter()
            .find(|(_, client)| {
                client.repository == repository
                    && client.metadata_mode == WorkspaceMetadataMode::Canonical
            })
            .map(|(id, _)| id.as_str())
            .ok_or_else(|| {
                format!(
                    "generated oracle assignment repository {repository:?} has no canonical client"
                )
            })?;
        self.public_workspace_for_client(client).map_err(|_| {
            format!(
                "generated oracle assignment repository {repository:?} has no public provenance"
            )
        })
    }

    fn client_context(&self, id: &str) -> Result<(McpClient, Value, String), String> {
        let client = self
            .clients
            .get(id)
            .ok_or_else(|| format!("runtime client {id:?} is missing"))?;
        Ok((
            self.active_client(),
            client.metadata.clone(),
            client.repository.clone(),
        ))
    }

    fn active_client(&self) -> McpClient {
        self.transport_client.clone()
    }

    fn repository_root(&self, id: &str) -> Result<&Path, String> {
        self.repositories
            .get(id)
            .map(|repository| repository.root.as_path())
            .ok_or_else(|| format!("runtime repository {id:?} is missing"))
    }

    fn stop_gracefully(&mut self) -> Result<(), String> {
        if let Some(process) = self.process.take() {
            process.close().map_err(|error| error.to_string())?;
        }
        if !self.metrics.wait_until_no_processes(PROCESS_SETTLE_TIMEOUT) {
            return Err(format!(
                "process cleanup deadline expired with process_live={}",
                self.metrics.snapshot().process_live
            ));
        }
        Ok(())
    }

    fn kill_leader(&mut self) -> Result<(), String> {
        let process = self
            .process
            .take()
            .ok_or_else(|| "leader_kill requires an active process".to_owned())?;
        process.terminate().map_err(|error| error.to_string())?;
        if !self.metrics.wait_until_no_processes(PROCESS_SETTLE_TIMEOUT) {
            return Err(format!(
                "leader exit deadline expired with process_live={}",
                self.metrics.snapshot().process_live
            ));
        }
        Ok(())
    }

    fn finish(mut self) -> Result<ScenarioRunReport, String> {
        if let Some(adapter) = &self.oracle_adapter
            && let Err(mismatch) = adapter.ensure_closed()
        {
            return Err(render_oracle_failure(
                OracleFailureContext {
                    scenario: self.validated.document().id(),
                    runner: runner_for(self.validated.document().tier()),
                    source: self.validated.source(),
                    step: "scenario-completion",
                    index: self.validated.document().steps().len(),
                    client: "-",
                    repository: "-",
                },
                Value::Null,
                mismatch,
            ));
        }
        self.stop_gracefully()?;
        let controls = self.controls.iter().copied().collect();
        let state_effects = self.state_effects.iter().copied().collect();
        let retained_readbacks = self.captures.retained_readbacks();
        let ordered_barrier_results = self.captures.ordered_barrier_results();
        let oracle_receipts = self
            .oracle_adapter
            .as_ref()
            .map(|adapter| adapter.receipts().clone())
            .unwrap_or_default();
        let generated_lifecycle_receipts = self
            .generated_receipt_capture
            .take()
            .map(GeneratedReceiptCapture::finish)
            .transpose()
            .map_err(|error| format!("generated receipt completion failed: {error:?}"))?
            .unwrap_or_default();
        let root = self.fixture.cleanup()?;
        let process_live_after_cleanup = self.metrics.snapshot().process_live;
        Ok(ScenarioRunReport {
            fixture_root: root,
            controls,
            state_effects,
            process_live_after_cleanup,
            retained_readbacks,
            ordered_barrier_results,
            oracle_receipts,
            generated_lifecycle_receipts,
        })
    }

    fn call_failure(
        &self,
        index: usize,
        call: &RuntimeCall,
        request: Value,
        evidence: CallFailureEvidence<'_>,
    ) -> String {
        let repository = self
            .clients
            .get(&call.client)
            .map(|client| client.repository.as_str())
            .unwrap_or("-");
        FailureReport::builder(
            self.validated.document().id(),
            runner_for(self.validated.document().tier()),
            self.validated.source(),
            &call.id,
            index,
        )
        .client(&call.client)
        .repository(repository)
        .request(request)
        .expected(json!({
            "class":format!("{:?}",call.expected),
            "assertions":format!("{:?}",call.assertions)
        }))
        .observed(json!({
            "detail":evidence.detail,
            "value":evidence.observed.cloned().unwrap_or(Value::Null)
        }))
        .oracle_state(evidence.oracle_state.cloned().unwrap_or(Value::Null))
        .stderr(evidence.error.map_or("", HarnessError::stderr))
        .protocol(
            evidence
                .error
                .and_then(HarnessError::last_message)
                .unwrap_or(""),
        )
        .finish()
        .to_string()
    }

    fn control_failure(
        &self,
        index: usize,
        step: &str,
        repository: &str,
        request: Value,
        detail: impl Into<String>,
    ) -> String {
        FailureReport::builder(
            self.validated.document().id(),
            runner_for(self.validated.document().tier()),
            self.validated.source(),
            step,
            index,
        )
        .repository(repository)
        .request(request)
        .expected(json!({"control":"success"}))
        .observed(json!({"detail":detail.into()}))
        .oracle_state(Value::Null)
        .finish()
        .to_string()
    }

    fn oracle_failure(
        &self,
        index: usize,
        call: &RuntimeCall,
        request: Value,
        mismatch: OracleMismatch,
    ) -> String {
        let repository = self
            .clients
            .get(&call.client)
            .map(|client| client.repository.as_str())
            .unwrap_or("-");
        render_oracle_failure(
            OracleFailureContext {
                scenario: self.validated.document().id(),
                runner: runner_for(self.validated.document().tier()),
                source: self.validated.source(),
                step: &call.id,
                index,
                client: &call.client,
                repository,
            },
            request,
            mismatch,
        )
    }
}

struct OracleFailureContext<'a> {
    scenario: &'a str,
    runner: RunnerTier,
    source: &'a Path,
    step: &'a str,
    index: usize,
    client: &'a str,
    repository: &'a str,
}

fn render_oracle_failure(
    context: OracleFailureContext<'_>,
    request: Value,
    mismatch: OracleMismatch,
) -> String {
    FailureReport::builder(
        context.scenario,
        context.runner,
        context.source,
        context.step,
        context.index,
    )
    .client(context.client)
    .repository(context.repository)
    .request(request)
    .expected(mismatch.expected)
    .observed(json!({"detail": mismatch.detail, "public_state": mismatch.observed}))
    .oracle_state(mismatch.prior)
    .finish()
    .to_string()
}

#[cfg(test)]
pub(crate) fn deliberate_oracle_failure_report_for_test(raw_status: &Value) -> String {
    render_oracle_failure(
        OracleFailureContext {
            scenario: "canonical-lifecycle-oracle",
            runner: RunnerTier::Fast,
            source: Path::new(
                "tests/conformance/scenario_cases/schema-v1/canonical-lifecycle-oracle.json",
            ),
            step: "injected-oracle-mismatch",
            index: 17,
            client: "primary",
            repository: "main",
        },
        json!({"name":"coordinator_status","arguments":{"path":"P01","format":"json"}}),
        super::scenario_observation::deliberate_mismatch(raw_status),
    )
}

const fn runner_for(tier: Tier) -> RunnerTier {
    match tier {
        Tier::Fast => RunnerTier::Fast,
        Tier::Comprehensive => RunnerTier::Comprehensive,
        Tier::Stress => RunnerTier::Stress,
    }
}

#[cfg(test)]
fn insert_open_planning_finding(
    database_path: &Path,
    finding: &GeneratedPlanningFinding,
) -> Result<(), String> {
    let database_path = database_path
        .to_str()
        .ok_or_else(|| "generated finding database path is not UTF-8".to_owned())?
        .to_owned();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("build generated finding runtime: {error}"))?
        .block_on(async move {
            let database = turso::Builder::new_local(&database_path)
                .build()
                .await
                .map_err(|error| format!("open generated finding database: {error}"))?;
            let connection = database
                .connect()
                .map_err(|error| format!("connect generated finding database: {error}"))?;
            let mut rows = connection
                .sql_query(
                    "SELECT planning.workspace_id,
                            COALESCE(planning.candidate_snapshot_id,
                                     planning.accepted_snapshot_id),
                            selection.revision_id,
                            section.section_id,
                            planning.last_sequence
                     FROM coordination_project_planning_projection planning
                     JOIN coordination_snapshot_revisions selection
                       ON selection.snapshot_id = COALESCE(
                            planning.candidate_snapshot_id,
                            planning.accepted_snapshot_id
                          )
                      AND selection.entity_path = ?
                     JOIN coordination_revision_sections section
                       ON section.revision_id = selection.revision_id
                      AND section.archived = 0
                     WHERE planning.project_path = ?
                     ORDER BY section.ordinal
                     LIMIT 1",
                    turso::params![finding.path.as_str(), finding.path.as_str()],
                )
                .await
                .map_err(|error| format!("query generated finding target: {error}"))?;
            let row = rows
                .next()
                .await
                .map_err(|error| format!("read generated finding target: {error}"))?
                .ok_or_else(|| {
                    format!(
                        "generated finding target {:?} has no current planning revision",
                        finding.path
                    )
                })?;
            let workspace_id = row
                .get::<String>(0)
                .map_err(|error| format!("read generated finding workspace: {error}"))?;
            let snapshot_id = row
                .get::<String>(1)
                .map_err(|error| format!("read generated finding snapshot: {error}"))?;
            let revision_id = row
                .get::<String>(2)
                .map_err(|error| format!("read generated finding revision: {error}"))?;
            let section_id = row
                .get::<String>(3)
                .map_err(|error| format!("read generated finding section: {error}"))?;
            let recorded_sequence = row
                .get::<i64>(4)
                .map_err(|error| format!("read generated finding sequence: {error}"))?
                .checked_add(1)
                .ok_or_else(|| "generated finding sequence overflowed".to_owned())?;
            let changed = connection
                .sql_execute(
                    "INSERT INTO coordination_findings (
                        finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                        section_id, assignment_id, severity, summary, detail, disposition,
                        recorded_sequence, invalidated_sequence
                     ) VALUES (?, ?, 'planning', ?, ?, ?, NULL, 'high', ?, ?, 'open', ?, NULL)",
                    turso::params![
                        finding.finding_id.as_str(),
                        workspace_id,
                        snapshot_id,
                        revision_id,
                        section_id,
                        "Generated planning review finding",
                        "Exercise the compatible public request-correction transition.",
                        recorded_sequence,
                    ],
                )
                .await
                .map_err(|error| format!("insert generated planning finding: {error}"))?;
            if changed == 1 {
                Ok(())
            } else {
                Err(format!(
                    "generated planning finding inserted {changed} rows instead of one"
                ))
            }
        })
}

fn spawn_initialized(fixture: &ScenarioFixture) -> Result<McpProcess, String> {
    let process = McpProcess::spawn(fixture).map_err(|error| error.to_string())?;
    process
        .client()
        .initialize()
        .map_err(|error| error.to_string())?;
    Ok(process)
}

fn prepare_database_fixture(
    fixture_kind: DatabaseFixture,
    fixture: &ScenarioFixture,
    metrics: &ScenarioMetrics,
) -> Result<(), String> {
    match fixture_kind {
        DatabaseFixture::FamilyAbsent => Ok(()),
        DatabaseFixture::ExactV5 => {
            let process = spawn_initialized(fixture)?;
            process.close().map_err(|error| error.to_string())?;
            if metrics.wait_until_no_processes(PROCESS_SETTLE_TIMEOUT) {
                Ok(())
            } else {
                Err("exact-v5 priming process did not exit by its deadline".to_owned())
            }
        }
        other => Err(format!(
            "database fixture {other:?} requires its dedicated classifier scenario executor"
        )),
    }
}

fn build_clients(
    declarations: &[Client],
    repositories: &BTreeMap<String, RuntimeRepository>,
    fixture: &ScenarioFixture,
) -> Result<BTreeMap<String, RuntimeClient>, String> {
    let mut clients = BTreeMap::new();
    let mut ambiguous_repository: Option<PathBuf> = None;
    for declaration in declarations {
        let repository = repositories.get(declaration.repository()).ok_or_else(|| {
            format!(
                "client repository {:?} is missing",
                declaration.repository()
            )
        })?;
        let worktree = match declaration.worktree() {
            WorktreeSelector::Primary => repository.root.as_path(),
            WorktreeSelector::Named { id } => repository
                .worktrees
                .get(id)
                .map(PathBuf::as_path)
                .ok_or_else(|| format!("client worktree {id:?} is missing"))?,
        };
        let metadata = match declaration.metadata() {
            WorkspaceMetadataMode::Canonical => ScenarioFixture::metadata_for(worktree),
            WorkspaceMetadataMode::MissingTurn => json!({}),
            WorkspaceMetadataMode::MissingWorkspaces => {
                json!({"x-codex-turn-metadata":{"workspace_kind":"project"}})
            }
            WorkspaceMetadataMode::EmptyWorkspaces => json!({
                "x-codex-turn-metadata":{"workspace_kind":"project","workspaces":{}}
            }),
            WorkspaceMetadataMode::AmbiguousWorkspaces => {
                let shadow = match &ambiguous_repository {
                    Some(path) => path.clone(),
                    None => {
                        let path = fixture.add_repository("metadata-ambiguous")?;
                        ambiguous_repository = Some(path.clone());
                        path
                    }
                };
                json!({
                    "x-codex-turn-metadata":{
                        "workspace_kind":"project",
                        "workspaces":{
                            worktree.to_string_lossy().into_owned():{},
                            shadow.to_string_lossy().into_owned():{}
                        }
                    }
                })
            }
            WorkspaceMetadataMode::MalformedDetails => json!({
                "x-codex-turn-metadata":{
                    "workspace_kind":"project",
                    "workspaces":{worktree.to_string_lossy().into_owned():false}
                }
            }),
            WorkspaceMetadataMode::RelativePath => json!({
                "x-codex-turn-metadata":{
                    "workspace_kind":"project",
                    "workspaces":{"relative/repository":{}}
                }
            }),
            WorkspaceMetadataMode::MissingWorktree => json!({
                "x-codex-turn-metadata":{
                    "workspace_kind":"project",
                    "workspaces":{
                        fixture.root().join("missing-worktree").to_string_lossy().into_owned():{}
                    }
                }
            }),
            WorkspaceMetadataMode::OverLimitPath => json!({
                "x-codex-turn-metadata":{
                    "workspace_kind":"project",
                    "workspaces":{format!("/{}", "x".repeat(5000)):{}}
                }
            }),
            WorkspaceMetadataMode::ControlPath => json!({
                "x-codex-turn-metadata":{
                    "workspace_kind":"project",
                    "workspaces":{"/tmp/control\npath":{}}
                }
            }),
        };
        clients.insert(
            declaration.id().to_owned(),
            RuntimeClient {
                repository: declaration.repository().to_owned(),
                metadata,
                metadata_mode: declaration.metadata(),
            },
        );
    }
    Ok(clients)
}

fn install_fixture_packet(declaration: &Repository, repository: &Path) -> Result<(), String> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/conformance/fixtures")
        .join(declaration.fixture());
    copy_packet_directory(&source, repository)?;
    run_git(repository, ["add", "--all"])?;
    let staged = Command::new("git")
        .args(["diff", "--cached", "--quiet", "--exit-code"])
        .current_dir(repository)
        .status()
        .map_err(|error| format!("inspect staged fixture packet: {error}"))?;
    if !staged.success() {
        let output = Command::new("git")
            .args([
                "commit",
                "-m",
                "test: install strict scenario fixture packet",
            ])
            .current_dir(repository)
            .env("GIT_AUTHOR_DATE", "@1700000001 +0000")
            .env("GIT_COMMITTER_DATE", "@1700000001 +0000")
            .output()
            .map_err(|error| format!("commit runner-owned fixture packet: {error}"))?;
        checked_git_output(output)?;
    }
    Ok(())
}

fn copy_packet_directory(source: &Path, target: &Path) -> Result<(), String> {
    for entry in fs::read_dir(source)
        .map_err(|error| format!("read fixture packet {}: {error}", source.display()))?
    {
        let entry = entry.map_err(|error| format!("read fixture packet entry: {error}"))?;
        let kind = entry
            .file_type()
            .map_err(|error| format!("read fixture packet entry type: {error}"))?;
        if kind.is_symlink() {
            return Err(format!(
                "fixture packet contains symbolic link {}",
                entry.path().display()
            ));
        }
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir_all(&destination)
                .map_err(|error| format!("create fixture packet directory: {error}"))?;
            copy_packet_directory(&entry.path(), &destination)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &destination)
                .map_err(|error| format!("copy fixture packet file: {error}"))?;
        }
    }
    Ok(())
}

fn add_linked_worktree(
    fixture: &ScenarioFixture,
    repository_id: &str,
    worktree_id: &str,
    repository: &Path,
) -> Result<PathBuf, String> {
    let target = fixture
        .root()
        .join("worktrees")
        .join(format!("{repository_id}-{worktree_id}"));
    fs::create_dir_all(
        target
            .parent()
            .ok_or_else(|| "linked worktree target has no parent".to_owned())?,
    )
    .map_err(|error| format!("create linked worktree parent: {error}"))?;
    let arguments = vec![
        OsString::from("worktree"),
        OsString::from("add"),
        OsString::from("-b"),
        OsString::from(format!("conformance-{repository_id}-{worktree_id}")),
        target.as_os_str().to_owned(),
    ];
    run_git(repository, arguments)?;
    target
        .canonicalize()
        .map_err(|error| format!("canonicalize linked worktree: {error}"))
}

pub(crate) fn confined_target(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "fixture path is not normalized and relative: {}",
            relative.display()
        ));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("canonicalize fixture repository: {error}"))?;
    let mut current = canonical_root.clone();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("fixture path contains a non-normal component".to_owned());
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "fixture path crosses symbolic link {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "inspect fixture path {}: {error}",
                    current.display()
                ));
            }
        }
    }
    if !current.starts_with(&canonical_root) {
        return Err("fixture path escaped its repository".to_owned());
    }
    Ok(current)
}

fn apply_file_changes(repository: &Path, changes: &[FileChange]) -> Result<(), String> {
    for change in changes {
        match change {
            FileChange::Write { path, content } => {
                let target = confined_target(repository, Path::new(path))?;
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|error| format!("create declared file parent: {error}"))?;
                }
                fs::write(&target, content)
                    .map_err(|error| format!("write declared fixture file: {error}"))?;
            }
            FileChange::Delete { path } => {
                let target = confined_target(repository, Path::new(path))?;
                match fs::remove_file(&target) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(format!(
                            "delete declared fixture file {}: {error}",
                            target.display()
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn commit_changes(
    repository: &Path,
    changes: &[FileChange],
    author_time: i64,
    committer_time: i64,
    message: &str,
) -> Result<String, String> {
    let mut add_arguments = vec![
        OsString::from("add"),
        OsString::from("--all"),
        OsString::from("--"),
    ];
    add_arguments.extend(changes.iter().map(|change| {
        OsString::from(match change {
            FileChange::Write { path, .. } | FileChange::Delete { path } => path,
        })
    }));
    run_git(repository, add_arguments)?;
    let output = Command::new("git")
        .args(["commit", "-m", message])
        .current_dir(repository)
        .env("GIT_AUTHOR_DATE", format!("@{author_time} +0000"))
        .env("GIT_COMMITTER_DATE", format!("@{committer_time} +0000"))
        .output()
        .map_err(|error| format!("start runner-owned Git commit: {error}"))?;
    checked_git_output(output)?;
    Ok(git_output(repository, ["rev-parse", "HEAD"])?
        .trim()
        .to_owned())
}

fn clean_declared_paths(repository: &Path, paths: &[String]) -> Result<(), String> {
    for path in paths {
        let target = confined_target(repository, Path::new(path))?;
        let tracked = Command::new("git")
            .args(["ls-files", "--error-unmatch", "--", path])
            .current_dir(repository)
            .output()
            .map_err(|error| format!("start runner-owned Git path query: {error}"))?
            .status
            .success();
        if tracked {
            run_git(
                repository,
                [
                    "restore",
                    "--source=HEAD",
                    "--staged",
                    "--worktree",
                    "--",
                    path,
                ],
            )?;
        } else {
            match fs::remove_file(&target) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "remove declared untracked path {}: {error}",
                        target.display()
                    ));
                }
            }
        }
    }
    Ok(())
}

fn run_git<I, S>(repository: &Path, arguments: I) -> Result<(), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repository)
        .output()
        .map_err(|error| format!("start runner-owned Git: {error}"))?;
    checked_git_output(output).map(|_| ())
}

fn git_output<I, S>(repository: &Path, arguments: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repository)
        .output()
        .map_err(|error| format!("start runner-owned Git: {error}"))?;
    let stdout = checked_git_output(output)?;
    String::from_utf8(stdout)
        .map_err(|error| format!("runner-owned Git output is not UTF-8: {error}"))
}

fn checked_git_output(output: std::process::Output) -> Result<Vec<u8>, String> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "runner-owned Git failed as {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn observed_value(result: &Result<Value, HarnessError>) -> Value {
    match result {
        Ok(value) => value.clone(),
        Err(error) => error.response.clone().unwrap_or_else(|| {
            json!({
                "failure_class":format!("{:?}",error.class),
                "detail":error.detail
            })
        }),
    }
}

fn public_cursor(value: &Value) -> Option<u64> {
    value
        .pointer("/structuredContent/workspace/cursor")
        .or_else(|| value.pointer("/structuredContent/workspace_cursor"))
        .and_then(Value::as_u64)
}

fn public_workspace_key(value: &Value) -> Option<&str> {
    value
        .pointer("/structuredContent/workspace/workspace_key")
        .and_then(Value::as_str)
}

#[cfg(test)]
#[path = "scenario_runner_tests.rs"]
mod tests;

fn state_effect_label(effect: &StateEffect) -> &'static str {
    match effect {
        StateEffect::None => "none",
        StateEffect::Unchanged => "unchanged",
        StateEffect::CursorDelta { .. } => "cursor_delta",
        StateEffect::Readback { .. } => "readback",
    }
}
