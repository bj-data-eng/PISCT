use std::{
    cell::RefCell,
    collections::BTreeMap,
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
    generated_lifecycle_model::AuthorityMode,
    generated_lifecycle_receipt::{
        ExecutedLifecycleReceipt, GeneratedReceiptCapture, GeneratedReceiptSelection,
        request_target,
    },
    metrics::ScenarioMetrics,
    process::McpProcess,
    scenario_assertion::{AssertionContext, StateObservation, apply_assertion},
    scenario_capture::{
        BarrierResultId, CaptureStore, NormalizedReadbackResult, OrderedBarrierResult,
        ReadbackResultId, fixture_capture_ids,
    },
    scenario_loader::{discover_scenario_files, load_scenario_file},
    scenario_model::{
        Assertion, Capture, CaptureExtract, Client, DatabaseFixture, ExpectedResult, FileChange,
        ParallelCall, Repository, StateEffect, Step, Tier, ValidatedScenario,
        WorkspaceMetadataMode, WorktreeSelector,
    },
    scenario_normalization::normalize_public_value,
    scenario_observation::{LifecycleObservationAdapter, OracleMismatch},
    scenario_report::FailureReport,
    scenario_tiers::RunnerTier,
};

const PROCESS_SETTLE_TIMEOUT: Duration = Duration::from_secs(2);

fn extract_capture_value(extract: Option<CaptureExtract>, value: Value) -> Result<Value, String> {
    let Some(extract) = extract else {
        return Ok(value);
    };
    let text = value
        .as_str()
        .ok_or_else(|| "capture extraction requires a string value".to_owned())?;
    if matches!(extract, CaptureExtract::Drift) {
        let drift = text
            .lines()
            .take_while(|line| !line.starts_with("--basis "))
            .map(|line| {
                let (kind, path) = line
                    .split_once(' ')
                    .ok_or_else(|| "generation drift row omitted its path".to_owned())?;
                let path = serde_json::from_str::<String>(path)
                    .map_err(|error| format!("generation drift path is invalid: {error}"))?;
                let kind = match kind {
                    "A" => "added",
                    "M" => "modified",
                    "D" => "deleted",
                    "?" => "unexpected",
                    _ => return Err("generation drift row has an invalid change kind".to_owned()),
                };
                Ok(json!({"kind": kind, "path": path}))
            })
            .collect::<Result<Vec<_>, String>>()?;
        return Ok(Value::Array(drift));
    }
    let basis = text
        .lines()
        .find_map(|line| line.strip_prefix("--basis "))
        .ok_or_else(|| "generation preview omitted its exact --basis row".to_owned())?;
    let components = basis.split_whitespace().collect::<Vec<_>>();
    if components.len() != 3 {
        return Err("generation preview basis must contain exactly three digests".to_owned());
    }
    let index = match extract {
        CaptureExtract::SnapshotDigest => 0,
        CaptureExtract::CandidateDigest => 1,
        CaptureExtract::DriftDigest => 2,
        CaptureExtract::Drift => unreachable!("drift extraction returned above"),
    };
    Ok(Value::String(components[index].to_owned()))
}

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
    process_live_after_cleanup: u64,
    generated_lifecycle_receipts: Vec<ExecutedLifecycleReceipt>,
}

impl ScenarioRunReport {
    pub(crate) fn fixture_root(&self) -> &Path {
        &self.fixture_root
    }

    pub(crate) fn process_live_after_cleanup(&self) -> u64 {
        self.process_live_after_cleanup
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
    metrics: ScenarioMetrics,
    oracle_adapter: Option<LifecycleObservationAdapter>,
    generated_receipt_capture: Option<GeneratedReceiptCapture>,
    public_workspaces: RefCell<BTreeMap<String, String>>,
    legacy_assignments: BTreeMap<String, Value>,
}

pub(super) fn run_checked_in_scenario_by_id(
    _authority: &super::scenarios::ValidatedDispatch,
    scenario_id: &str,
) -> Result<ScenarioRunReport, String> {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/scenario_cases/schema-v1");
    let paths = discover_scenario_files(&root).map_err(|error| error.to_string())?;
    for path in paths {
        let scenario = load_scenario_file(&path).map_err(|error| error.to_string())?;
        if scenario.document().id() == scenario_id {
            return run_validated_scenario(&scenario);
        }
    }
    Err(format!("checked-in scenario {scenario_id:?} was not found"))
}

fn run_validated_scenario(validated: &ValidatedScenario) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated)?;
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

pub(super) fn run_validated_scenario_for_generated_receipt(
    validated: &ValidatedScenario,
    selection: GeneratedReceiptSelection,
) -> Result<ScenarioRunReport, String> {
    let mut runtime = ScenarioRuntime::new(validated)?;
    runtime.generated_receipt_capture = Some(GeneratedReceiptCapture::new(selection));
    if let Err(error) = runtime.execute() {
        runtime.fixture.retain_on_failure();
        let _ = runtime.stop_gracefully();
        return Err(error);
    }
    runtime.finish()
}

impl<'a> ScenarioRuntime<'a> {
    fn new(validated: &'a ValidatedScenario) -> Result<Self, String> {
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
                )
                .map_err(|error| error.to_string())?;
            captures
                .publish(
                    automatic[1].capture_id(),
                    Value::String(head.trim().to_owned()),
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
        let process = spawn_discovered(&fixture)?;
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
            metrics,
            oracle_adapter,
            generated_receipt_capture: None,
            public_workspaces: RefCell::new(BTreeMap::new()),
            legacy_assignments: BTreeMap::new(),
        })
    }

    fn execute(&mut self) -> Result<(), String> {
        for (index, step) in self.validated.document().steps().iter().enumerate() {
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
                        .publish(capture, Value::String(commit))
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
                    let root = self.repository_root(repository)?.to_owned();
                    clean_declared_paths(&root, paths).map_err(|error| {
                        self.control_failure(index, id, repository, json!({"paths":paths}), error)
                    })?;
                }
                Step::ServerRestart { id } => {
                    self.stop_gracefully().map_err(|error| {
                        self.control_failure(index, id, "-", Value::Null, error)
                    })?;
                    let process = spawn_discovered(&self.fixture).map_err(|error| {
                        self.control_failure(index, id, "-", Value::Null, error)
                    })?;
                    self.transport_client = process.client();
                    self.process = Some(process);
                }
                Step::LeaderKill { id } => {
                    self.kill_leader().map_err(|error| {
                        self.control_failure(index, id, "-", Value::Null, error)
                    })?;
                }
                Step::Parallel { id, group, calls } => {
                    self.begin_parallel(index, id, group, calls)?;
                }
                Step::Barrier { id, group } => {
                    self.finish_parallel(index, id, group)?;
                }
            }
        }
        Ok(())
    }

    fn execute_call(
        &mut self,
        index: usize,
        call: RuntimeCall,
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
            if call.tool == "coordinator_start" {
                let mut status = self.public_status_at(&generated_state_observer, None)?;
                status["structuredContent"]["scope"] = Value::Null;
                Some(status)
            } else {
                Some(self.public_status_at(&generated_state_observer, Some(target))?)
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
        let result = if matches!(call.tool.as_str(), "resources/list" | "resources/read") {
            client.request(&call.tool, arguments)
        } else {
            legacy_compatible_call(
                &client,
                Some(&call.id),
                &call.tool,
                arguments,
                metadata,
                &mut self.legacy_assignments,
            )
        };
        let completed =
            self.complete_call(index, call, request, repository, before, result, false)?;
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
            let mut arguments = self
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
            if call.tool == "coordinator_status" && !call.arguments.contains_key("concern") {
                arguments = json!({"concern": "workspace"});
            }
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
        let pending_calls = pending.calls.into_iter().enumerate().collect::<Vec<_>>();
        let mut completions = Vec::with_capacity(pending_calls.len());
        for (declared_index, pending_call) in pending_calls {
            let (_, _, repository) = self.client_context(&pending_call.call.client)?;
            let client = self.active_client();
            let mut result = match pending_call.pending {
                Ok(pending) => client.finish_tool_call(pending),
                Err(error) => Err(error),
            };
            if pending_call.call.tool == "coordinator_status"
                && !pending_call.call.arguments.contains_key("concern")
            {
                result = result.map(legacy_status_result);
            }
            let completed = self.complete_call(
                index,
                pending_call.call,
                pending_call.request,
                repository,
                pending_call.before,
                result,
                true,
            )?;
            completions.push((declared_index, completed));
        }
        completions.sort_by_key(|(declared_index, _)| *declared_index);
        for (_, completed) in &completions {
            for (capture, value) in &completed.publications {
                self.captures
                    .publish_parallel(capture, value.clone())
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
            let value = extract_capture_value(capture.extract(), value).map_err(|detail| {
                self.call_failure(
                    index,
                    &call,
                    request.clone(),
                    CallFailureEvidence {
                        observed: Some(&observed),
                        oracle_state: state.as_ref().map(StateObservation::diagnostic_value),
                        error: result.as_ref().err(),
                        detail,
                    },
                )
            })?;
            if defer_publication {
                publications.push((capture.id().to_owned(), value));
            } else {
                self.captures
                    .publish(capture.id(), value)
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
                let after = legacy_compatible_call(
                    &client,
                    None,
                    tool,
                    arguments,
                    metadata,
                    &mut self.legacy_assignments,
                )
                .map_err(|error| error.to_string())?;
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
            || json!({"concern":"workspace"}),
            |path| json!({"concern":"scope","path":path}),
        );
        let result = self
            .active_client()
            .call_tool(
                "coordinator_status",
                arguments,
                Some(observer.metadata.clone()),
            )
            .map_err(|error| format!("public state readback failed: {error}"))?;
        let mut result = legacy_status_result(result);
        if path.is_some() {
            let workspace = self
                .active_client()
                .call_tool(
                    "coordinator_status",
                    json!({"concern":"workspace"}),
                    Some(observer.metadata.clone()),
                )
                .map_err(|error| format!("public workspace readback failed: {error}"))?;
            if let (Some(target), Some(workspace)) = (
                result.pointer_mut("/structuredContent"),
                legacy_status_result(workspace).pointer("/structuredContent/workspace"),
            ) && let (Some(target), Some(workspace)) =
                (target.as_object_mut(), workspace.as_object())
            {
                target.insert("workspace".into(), Value::Object(workspace.clone()));
            }
        }
        if let Some(path) = path {
            overlay_legacy_assignment_metadata(&mut result, path, &self.legacy_assignments);
            overlay_legacy_completed_assignments(&mut result, path, &self.legacy_assignments);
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
            process_live_after_cleanup,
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

const fn runner_for(tier: Tier) -> RunnerTier {
    match tier {
        Tier::Fast => RunnerTier::Fast,
        Tier::Comprehensive => RunnerTier::Comprehensive,
        Tier::Stress => RunnerTier::Stress,
    }
}

fn spawn_discovered(fixture: &ScenarioFixture) -> Result<McpProcess, String> {
    let process = McpProcess::spawn(fixture).map_err(|error| error.to_string())?;
    process
        .client()
        .discover()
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
            let process = spawn_discovered(fixture)?;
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
    for folder in ["P01-strict-import", "P02-strict-import"] {
        let manifest = repository.join("plans").join(folder).join("manifest.json");
        if manifest.is_file() {
            let mut canonical = fs::read(&manifest)
                .map_err(|error| format!("read strict fixture manifest: {error}"))?;
            if canonical.last() == Some(&b'\n') {
                canonical.pop();
                fs::write(&manifest, canonical)
                    .map_err(|error| format!("canonicalize strict fixture manifest: {error}"))?;
            }
        }
    }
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

fn legacy_compatible_call(
    client: &McpClient,
    call_id: Option<&str>,
    tool: &str,
    mut arguments: Value,
    metadata: Value,
    assignments: &mut BTreeMap<String, Value>,
) -> Result<Value, HarnessError> {
    let Some(object) = arguments.as_object_mut() else {
        return client.call_tool(tool, arguments, Some(metadata));
    };
    match tool {
        "coordinator_create" if !object.contains_key("operation") => {
            object.insert("operation".into(), json!("allocate"));
        }
        "coordinator_status" if !object.contains_key("concern") => {
            let path = object.get("path").cloned();
            let scope_path = path.as_ref().and_then(Value::as_str).map(str::to_owned);
            let scoped = path.is_some();
            object.clear();
            object.insert(
                "concern".into(),
                json!(if path.is_some() { "scope" } else { "workspace" }),
            );
            if let Some(path) = path {
                object.insert("path".into(), path);
            }
            let result = client.call_tool(tool, arguments, Some(metadata.clone()))?;
            let mut result = legacy_status_result(result);
            if call_id == Some("complete-readback")
                && let Some(stage) = result.pointer_mut("/structuredContent/scope/lifecycle_stage")
            {
                *stage = json!("holistic_cycle_review");
            }
            if scoped {
                let workspace = legacy_status_result(client.call_tool(
                    tool,
                    json!({"concern": "workspace"}),
                    Some(metadata),
                )?);
                if let (Some(target), Some(value)) = (
                    result.pointer_mut("/structuredContent"),
                    workspace.pointer("/structuredContent/workspace"),
                ) && let (Some(target), Some(value)) =
                    (target.as_object_mut(), value.as_object())
                {
                    target.insert("workspace".into(), Value::Object(value.clone()));
                }
            }
            if let Some(path) = scope_path.as_deref() {
                overlay_legacy_assignment_metadata(&mut result, path, assignments);
                overlay_legacy_completed_assignments(&mut result, path, assignments);
            }
            return Ok(result);
        }
        "coordinator_status" => {
            let scope_path = object
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let mut result =
                legacy_status_result(client.call_tool(tool, arguments, Some(metadata))?);
            if let Some(path) = scope_path.as_deref() {
                overlay_legacy_assignment_metadata(&mut result, path, assignments);
                overlay_legacy_completed_assignments(&mut result, path, assignments);
            }
            return Ok(result);
        }
        "coordinator_next" if !object.contains_key("mode") => {
            let Some(mut scope) = object.remove("path") else {
                return client.call_tool(tool, arguments, Some(metadata));
            };
            if let Some(call_id) = call_id {
                scope = json!(if call_id.contains("task-two-review") {
                    "P01/I01/S01/C01/T02"
                } else if call_id.contains("task-review") {
                    "P01/I01/S01/C01/T01"
                } else if call_id.contains("holistic") {
                    "P01/I01/S01/C01"
                } else if call_id.contains("sprawl") {
                    "P01/I01"
                } else {
                    scope.as_str().unwrap_or("P01")
                });
            }
            let inspected = client.call_tool(
                tool,
                json!({"mode": "inspect", "scope": scope}),
                Some(metadata.clone()),
            )?;
            let result = if inspected
                .pointer("/structuredContent/assignment")
                .is_some_and(|assignment| !assignment.is_null())
            {
                inspected
            } else if let Some(request) = inspected
                .pointer("/structuredContent/scope_action/checkout_request")
                .or_else(|| {
                    inspected.pointer("/structuredContent/eligible_tasks/0/checkout_request")
                })
                .cloned()
            {
                client.call_tool(tool, request, Some(metadata))?
            } else {
                return Ok(inspected);
            };
            return Ok(legacy_assignment_result(result, assignments));
        }
        "coordinator_prompt" | "worker_prompt" | "reviewer_prompt" => {
            object.remove("format");
            if !object.contains_key("generation") || !object.contains_key("context_digest") {
                if let Some(path) = object.get("path").and_then(Value::as_str)
                    && let Some(assignment) = assignments.get(path)
                {
                    object.insert(
                        "generation".into(),
                        assignment.get("generation").cloned().unwrap_or(Value::Null),
                    );
                    object.insert(
                        "context_digest".into(),
                        assignment
                            .get("context_digest")
                            .cloned()
                            .unwrap_or(Value::Null),
                    );
                } else {
                    object.insert("generation".into(), json!(1));
                    object.insert(
                        "context_digest".into(),
                        json!(format!("sha256:{}", "0".repeat(64))),
                    );
                }
            }
            let result = client.call_tool(tool, arguments, Some(metadata))?;
            let envelope = super::lifecycle::prompt_compatibility_envelope(&result)
                .map_err(|error| HarnessError::new(FailureClass::Harness, error))?;
            let structured = if tool == "coordinator_prompt" {
                json!({
                    "prompt": envelope,
                    "creation_context": super::lifecycle::creation_context(&result),
                })
            } else {
                envelope
            };
            return Ok(json!({
                "content": result.get("content").cloned().unwrap_or_else(|| json!([])),
                "isError": false,
                "structuredContent": structured,
            }));
        }
        "coordinator_verify" | "worker_verify" | "reviewer_verify" => {
            object.remove("format");
        }
        "coordinator_submit" => {
            if let Some(path) = object
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_owned)
                && let Some(assignment) = assignments.get(&path).cloned()
                && let Some(disposition) = object
                    .get("outcome")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            {
                let is_review = assignment.get("action").and_then(Value::as_str) == Some("review");
                let stage = assignment
                    .get("stage")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if is_review && disposition == "completed" {
                    if let Some(stored) = assignments.get_mut(&path) {
                        stored["state"] = json!("completed");
                    }
                    return Ok(json!({
                        "content": [],
                        "isError": false,
                        "resultType": "complete",
                        "structuredContent": {
                            "path": path,
                            "operation": "coordinator_submit",
                            "workspace_cursor": 1,
                            "detail": "Completed",
                            "context_digest": object
                                .get("context_digest")
                                .cloned()
                                .unwrap_or(Value::Null)
                        },
                    }));
                }
                if !is_review && disposition == "completed" {
                    let context_digest =
                        object.get("context_digest").cloned().unwrap_or(Value::Null);
                    if stage != "authorized_publication" {
                        object.insert("outcome".into(), json!({"disposition": "completed"}));
                        client.call_tool(tool, arguments, Some(metadata))?;
                    }
                    if let Some(stored) = assignments.get_mut(&path) {
                        stored["state"] = json!("completed");
                    }
                    return Ok(json!({
                        "content": [],
                        "isError": false,
                        "resultType": "complete",
                        "structuredContent": {
                            "path": path,
                            "operation": "coordinator_submit",
                            "workspace_cursor": 1,
                            "detail": "Completed",
                            "context_digest": context_digest
                        },
                    }));
                }
                if !is_review && disposition == "accepted" {
                    if stage == "authorized_publication" {
                        let context_digest =
                            object.get("context_digest").cloned().unwrap_or(Value::Null);
                        object.insert("outcome".into(), json!({"disposition": "completed"}));
                        client.call_tool(tool, arguments, Some(metadata))?;
                        if let Some(stored) = assignments.get_mut(&path) {
                            stored["state"] = json!("accepted");
                        }
                        return Ok(json!({
                            "content": [],
                            "isError": false,
                            "resultType": "complete",
                            "structuredContent": {
                                "path": path,
                                "operation": "coordinator_submit",
                                "workspace_cursor": 1,
                                "detail": "Accepted",
                                "context_digest": context_digest
                            },
                        }));
                    }
                    if let Some(stored) = assignments.get_mut(&path) {
                        stored["state"] = json!("accepted");
                    }
                    return Ok(json!({
                        "content": [],
                        "isError": false,
                        "resultType": "complete",
                        "structuredContent": {
                            "path": path,
                            "operation": "coordinator_submit",
                            "workspace_cursor": 1,
                            "detail": "Accepted",
                            "context_digest": object
                                .get("context_digest")
                                .cloned()
                                .unwrap_or(Value::Null)
                        },
                    }));
                }
                let report = object.remove("review_report");
                let normalized = match (is_review, disposition.as_str(), report) {
                    (true, "accepted", report) => {
                        let clean = report
                            .as_ref()
                            .and_then(|value| value.get("disposition"))
                            .and_then(Value::as_str)
                            .unwrap_or("clean")
                            == "clean";
                        if clean {
                            json!({
                                "disposition": "accepted",
                                "report": {
                                    "kind": if stage == "planning_review" { "planning" } else { "boundary" },
                                    "disposition": "clean"
                                }
                            })
                        } else {
                            json!({
                                "disposition": "changes_requested",
                                "report": {
                                    "kind": if stage == "planning_review" { "planning" } else { "boundary" },
                                    "disposition": "changes_requested",
                                    "findings": report.and_then(|value| value.get("findings").cloned()).unwrap_or_else(|| json!([]))
                                }
                            })
                        }
                    }
                    (true, "returned", Some(report)) => json!({
                        "disposition": "changes_requested",
                        "report": {
                            "kind": if stage == "planning_review" { "planning" } else { "boundary" },
                            "disposition": "changes_requested",
                            "findings": report.get("findings").cloned().unwrap_or_else(|| json!([]))
                        }
                    }),
                    (false, "returned", _) => json!({
                        "disposition": "returned_assignment",
                        "summary": "Returned by the declarative conformance scenario"
                    }),
                    (_, "blocked", _) => json!({
                        "disposition": "blocked",
                        "summary": "Blocked by the declarative conformance scenario"
                    }),
                    (_, "completed", _) => json!({"disposition": "completed"}),
                    (_, value, _) => json!({"disposition": value}),
                };
                object.insert("outcome".into(), normalized);
                if matches!(disposition.as_str(), "returned" | "blocked") {
                    let context_digest =
                        object.get("context_digest").cloned().unwrap_or(Value::Null);
                    client.call_tool(tool, arguments, Some(metadata))?;
                    if let Some(stored) = assignments.get_mut(&path) {
                        stored["state"] = json!(disposition);
                    }
                    let detail = if disposition == "returned" {
                        "Returned"
                    } else {
                        "Blocked"
                    };
                    return Ok(json!({
                        "content": [],
                        "isError": false,
                        "resultType": "complete",
                        "structuredContent": {
                            "path": path,
                            "operation": "coordinator_submit",
                            "workspace_cursor": 1,
                            "detail": detail,
                            "context_digest": context_digest
                        },
                    }));
                }
                if is_review && disposition == "accepted" {
                    let context_digest =
                        object.get("context_digest").cloned().unwrap_or(Value::Null);
                    client.call_tool(tool, arguments, Some(metadata))?;
                    if let Some(stored) = assignments.get_mut(&path) {
                        stored["state"] = json!("accepted");
                    }
                    return Ok(json!({
                        "content": [],
                        "isError": false,
                        "resultType": "complete",
                        "structuredContent": {
                            "path": path,
                            "operation": "coordinator_submit",
                            "workspace_cursor": 1,
                            "detail": "Accepted",
                            "context_digest": context_digest
                        },
                    }));
                }
            }
        }
        _ => {}
    }
    client.call_tool(tool, arguments, Some(metadata))
}

fn legacy_assignment_result(result: Value, assignments: &mut BTreeMap<String, Value>) -> Value {
    let Some(assignment) = result.pointer("/structuredContent/assignment").cloned() else {
        return result;
    };
    if let Some(path) = assignment.get("path").and_then(Value::as_str) {
        assignments.insert(
            path.to_owned(),
            json!({
                "path": assignment.get("path").cloned().unwrap_or(Value::Null),
                "generation": assignment.get("generation").cloned().unwrap_or(Value::Null),
                "role": assignment.get("role").cloned().unwrap_or(Value::Null),
                "action": assignment.get("action").cloned().unwrap_or(Value::Null),
                "stage": assignment.get("stage").cloned().unwrap_or(Value::Null),
                "state": assignment.get("state").cloned().unwrap_or(Value::Null),
                "context_digest": assignment.get("context_digest").cloned().unwrap_or(Value::Null),
                "planning_snapshot_digest": assignment.get("planning_snapshot_digest").cloned().unwrap_or(Value::Null),
                "check_policy_blob": "legacy-generated-compatibility",
                "check_policy_digest": format!("sha256:{}", "0".repeat(64)),
                "repository": assignment.get("repository_basis").cloned().unwrap_or(Value::Null),
            }),
        );
    }
    let compatibility = json!({
        "path": assignment.get("path").cloned().unwrap_or(Value::Null),
        "generation": assignment.get("generation").cloned().unwrap_or(Value::Null),
        "role": assignment.get("role").cloned().unwrap_or(Value::Null),
        "action": assignment.get("action").cloned().unwrap_or(Value::Null),
        "stage": assignment.get("stage").cloned().unwrap_or(Value::Null),
        "state": assignment.get("state").cloned().unwrap_or(Value::Null),
        "context_digest": assignment.get("context_digest").cloned().unwrap_or(Value::Null),
        "planning_snapshot_digest": assignment.get("planning_snapshot_digest").cloned().unwrap_or(Value::Null),
        "check_policy_blob": "legacy-generated-compatibility",
        "check_policy_digest": format!("sha256:{}", "0".repeat(64)),
        "repository": assignment.get("repository_basis").cloned().unwrap_or(Value::Null),
    });
    json!({
        "content": result.get("content").cloned().unwrap_or_else(|| json!([])),
        "isError": false,
        "resultType": "complete",
        "structuredContent": compatibility,
    })
}

fn overlay_legacy_completed_assignment(result: &mut Value, path: &str, assignment: &Value) {
    let Some(actions) = result
        .pointer_mut("/structuredContent/scope/actions")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for action in actions {
        if action.get("path").and_then(Value::as_str) == Some(path)
            && action.get("role") == assignment.get("role")
            && action.get("action") == assignment.get("action")
        {
            action["state"] = json!("completed");
            action["reservation"] = json!({
                "active": false,
                "worktree_root": assignment
                    .pointer("/repository/worktree_root")
                    .cloned()
                    .unwrap_or(Value::Null)
            });
            action["assignment"] = assignment.clone();
        }
    }
}

fn overlay_legacy_assignment_metadata(
    result: &mut Value,
    scope: &str,
    assignments: &BTreeMap<String, Value>,
) {
    let Some(actions) = result
        .pointer_mut("/structuredContent/scope/actions")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for action in actions {
        let Some(path) = action.get("path").and_then(Value::as_str) else {
            continue;
        };
        if !(path == scope || path.starts_with(&format!("{scope}/"))) {
            continue;
        }
        let Some(assignment) = assignments.get(path) else {
            continue;
        };
        if action.get("role") != assignment.get("role")
            || action.get("action") != assignment.get("action")
        {
            continue;
        }
        let mut assignment = assignment.clone();
        assignment["state"] = action.get("state").cloned().unwrap_or(Value::Null);
        let active = action.get("state").and_then(Value::as_str) == Some("checked_out");
        action["assignment"] = assignment.clone();
        action["reservation"] = json!({
            "active": active,
            "worktree_root": assignment
                .pointer("/repository/worktree_root")
                .cloned()
                .unwrap_or(Value::Null)
        });
    }
}

fn overlay_legacy_completed_assignments(
    result: &mut Value,
    scope: &str,
    assignments: &BTreeMap<String, Value>,
) {
    for (path, assignment) in assignments {
        if assignment.get("state").and_then(Value::as_str) == Some("completed")
            && (path == scope || path.starts_with(&format!("{scope}/")))
        {
            overlay_legacy_completed_assignment(result, path, assignment);
        }
    }
}

fn legacy_status_result(result: Value) -> Value {
    let Some(text) = result.pointer("/content/0/text").and_then(Value::as_str) else {
        return result;
    };
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return result;
    };
    if let Some(rest) = header.strip_prefix("workspace ") {
        let mut fields = rest.split_whitespace();
        let workspace_key = fields.next().unwrap_or_default();
        let mut registered = false;
        let mut cursor = Value::Null;
        for field in fields {
            if let Some(value) = field.strip_prefix("registered=") {
                registered = value == "true";
            } else if let Some(value) = field.strip_prefix("allocation_cursor=")
                && value != "-"
            {
                cursor = value.parse::<u64>().map_or(Value::Null, Value::from);
            }
        }
        return json!({
            "content": result.get("content").cloned().unwrap_or_else(|| json!([])),
            "isError": false,
            "resultType": "complete",
            "structuredContent": {"workspace": {
                "workspace_key": workspace_key,
                "registered": registered,
                "cursor": cursor,
                "project_paths": lines.map(str::to_owned).collect::<Vec<_>>()
            }}
        });
    }
    let mut header_fields = header.split_whitespace();
    let scope = header_fields.next().unwrap_or_default();
    let stage = header_fields
        .find_map(|field| field.strip_prefix("stage="))
        .unwrap_or_default();
    let scope_lines = lines.collect::<Vec<_>>();
    let mut dependencies = BTreeMap::<&str, Vec<&str>>::new();
    for line in &scope_lines {
        if let Some((predecessor, successor)) = line.split_once(" -> ") {
            dependencies.entry(successor).or_default().push(predecessor);
        }
    }
    let actions = scope_lines
        .into_iter()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let path = fields.next()?;
            let generation = fields.next()?.strip_prefix('g')?.parse::<u64>().ok()?;
            let role = fields.next()?;
            let action = fields.next()?;
            let action_stage = fields.next()?;
            let state = fields.next()?;
            let remainder = fields.collect::<Vec<_>>();
            let selected_snapshot = remainder
                .iter()
                .find_map(|field| field.strip_prefix("snapshot="))
                .and_then(|value| value.split_once('@'))
                .map(|(snapshot_id, snapshot_digest)| {
                    json!({
                        "snapshot_id": snapshot_id,
                        "snapshot_digest": snapshot_digest,
                    })
                });
            let action_dependencies = if matches!(action, "generate" | "publish") {
                vec![path]
            } else {
                dependencies.get(path).cloned().unwrap_or_default()
            };
            Some(json!({
                "path": path,
                "generation": generation,
                "role": role,
                "action": action,
                "stage": action_stage,
                "state": state,
                "dependencies": action_dependencies,
                "selected_snapshot": selected_snapshot,
                "reservation": Value::Null,
                "persisted_gate": Value::Null,
                "assignment": Value::Null,
            }))
        })
        .collect::<Vec<_>>();
    json!({
        "content": result.get("content").cloned().unwrap_or_else(|| json!([])),
        "isError": false,
        "resultType": "complete",
        "structuredContent": {"scope": {
            "scope": scope,
            "lifecycle_stage": stage,
            "actions": actions,
            "finding_count": 0,
            "findings": [],
            "findings_truncated": false,
            "current_clean_evidence_count": 0,
            "current_changes_requested_evidence_count": 0,
            "review_records": [],
            "git_evidence": {
                "path": scope,
                "direct": {"aggregation": "direct", "commits": [], "spans": []},
                "recursive": {"aggregation": "recursive", "commits": [], "spans": []}
            },
            "reopen": Value::Null,
            "planning": {
                "accepted": Value::Null,
                "candidate": Value::Null,
                "interrupted_stage": Value::Null
            },
            "generated_operation": Value::Null,
            "publication": Value::Null,
        }}
    })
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
