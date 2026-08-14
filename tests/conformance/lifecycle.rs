use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{
    client::{McpClient, PendingToolCall, ToolCallOutcome, ToolCallWireRecord},
    dependency_replanning_observation::ObservationPhaseGate,
    error::{FailureClass, HarnessError},
    fixture::ScenarioFixture,
    metrics::ScenarioMetrics,
    process::McpProcess,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Action {
    pub(crate) path: String,
    pub(crate) generation: u64,
    pub(crate) context_digest: String,
    pub(crate) role: String,
    pub(crate) action: String,
    pub(crate) stage: String,
    pub(crate) base_commit: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LifecycleCleanupReport {
    pub(crate) spawned_processes: usize,
    pub(crate) database_residue: usize,
}

impl Action {
    pub(super) fn from_result(result: &Value) -> Result<Self, String> {
        let assignment = result
            .pointer("/structuredContent/assignment")
            .or_else(|| result.get("structuredContent"))
            .ok_or_else(|| format!("assignment result has no structuredContent: {result}"))?;
        Ok(Self {
            path: required_str(assignment, "/path")?.to_owned(),
            generation: required_u64(assignment, "/generation")?,
            context_digest: required_str(assignment, "/context_digest")?.to_owned(),
            role: required_str(assignment, "/role")?.to_owned(),
            action: required_str(assignment, "/action")?.to_owned(),
            stage: required_str(assignment, "/stage")?.to_owned(),
            base_commit: required_str(assignment, "/repository_basis/base_commit")
                .or_else(|_| required_str(assignment, "/repository/base_commit"))?
                .to_owned(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct LifecycleScenario {
    process: Option<McpProcess>,
    fixture: ScenarioFixture,
    client: McpClient,
    metadata: Value,
    label: String,
    captures: BTreeMap<String, Value>,
    metrics: ScenarioMetrics,
    trace: Vec<String>,
    rerun_filter: &'static str,
}

impl LifecycleScenario {
    pub(crate) fn new(label: &str, rerun_filter: &'static str) -> Result<Self, String> {
        let metrics = ScenarioMetrics::new();
        let mut trace = Vec::new();
        let fixture_request = json!({
            "label": label,
            "repository_steps": [
                "git init --initial-branch=main",
                "git config user.name",
                "git config user.email",
                "write accepted-tree fixture files",
                "git add -- .",
                "git commit -m test fixture"
            ]
        });
        let mut fixture = match ScenarioFixture::new(label, metrics.clone()) {
            Ok(fixture) => fixture,
            Err(error) => {
                trace.push(step_trace(
                    "fixture/setup",
                    label,
                    &fixture_request,
                    &json!({"error": error}),
                    None,
                    "failure",
                ));
                return Err(decorate_trace(
                    "fixture setup failed",
                    &trace,
                    rerun_filter,
                    &metrics.report(label),
                ));
            }
        };
        trace.push(step_trace(
            "fixture/setup",
            label,
            &fixture_request,
            &json!({
                "root": fixture.root().to_string_lossy(),
                "database": fixture.database().to_string_lossy()
            }),
            None,
            "success",
        ));
        trace.push(step_trace(
            "git/commit",
            "initial-basis",
            &json!({
                "message": "test fixture",
                "files": [".surgeist/checks.json", "AGENTS.md", "fixture.txt"]
            }),
            &json!({"commit": fixture.initial_commit()}),
            None,
            "success",
        ));
        let process = match spawn_process(&fixture, &mut trace, "process/spawn") {
            Ok(process) => process,
            Err(error) => {
                return Err(setup_failure(
                    &mut fixture,
                    error,
                    &trace,
                    rerun_filter,
                    &metrics,
                    label,
                ));
            }
        };
        let client = process.client();
        if let Err(error) = discover_client(&client, &mut trace) {
            return Err(setup_failure(
                &mut fixture,
                error.to_string(),
                &trace,
                rerun_filter,
                &metrics,
                label,
            ));
        }
        let metadata = fixture.caller_metadata();
        Ok(Self {
            process: Some(process),
            fixture,
            client,
            metadata,
            label: label.to_owned(),
            captures: BTreeMap::new(),
            metrics,
            trace,
            rerun_filter,
        })
    }

    pub(crate) fn start(&mut self, path: &str, title: &str) -> Result<Action, String> {
        self.create_project(path, title)?;
        self.call("coordinator_start", json!({"path": path}))?;
        self.next(path)
    }

    pub(crate) fn create_project(&mut self, path: &str, title: &str) -> Result<Value, String> {
        let status = self.call("coordinator_status", json!({"concern": "workspace"}))?;
        let cursor = workspace_cursor(&status).map_err(|error| self.decorate(error))?;
        let result = self.call(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": null,
                "title": title,
                "expected_workspace_cursor": cursor,
                "authorization": null
            }),
        )?;
        let allocated = required_str(&result, "/structuredContent/path")
            .map_err(|error| self.decorate(error))?;
        if allocated != path {
            return Err(self.decorate(format!(
                "server allocated project {allocated}, expected {path}"
            )));
        }
        Ok(result)
    }

    pub(crate) fn next(&mut self, path: &str) -> Result<Action, String> {
        self.next_with_response(path).map(|(_, action)| action)
    }

    pub(crate) fn next_with_response(&mut self, path: &str) -> Result<(Value, Action), String> {
        let inspected = self.call(
            "coordinator_next",
            json!({"mode": "inspect", "scope": path}),
        )?;
        if inspected.pointer("/structuredContent/assignment").is_some()
            && inspected
                .pointer("/structuredContent/scope_action")
                .is_none()
        {
            let action = Action::from_result(&inspected).map_err(|error| self.decorate(error))?;
            return Ok((inspected, action));
        }
        let request = inspected
            .pointer("/structuredContent/scope_action/checkout_request")
            .or_else(|| inspected.pointer("/structuredContent/eligible_tasks/0/checkout_request"))
            .cloned()
            .ok_or_else(|| {
                self.decorate(format!(
                    "inspect returned no selectable action: {inspected}"
                ))
            })?;
        let result = self.call("coordinator_next", request)?;
        let action = Action::from_result(&result).map_err(|error| self.decorate(error))?;
        Ok((result, action))
    }

    pub(crate) fn next_recorded(
        &mut self,
        path: &str,
    ) -> Result<(ToolCallWireRecord, Action), String> {
        let inspected = self.call(
            "coordinator_next",
            json!({"mode": "inspect", "scope": path}),
        )?;
        let request = inspected
            .pointer("/structuredContent/scope_action/checkout_request")
            .or_else(|| inspected.pointer("/structuredContent/eligible_tasks/0/checkout_request"))
            .cloned()
            .ok_or_else(|| {
                self.decorate(format!(
                    "inspect returned no selectable action: {inspected}"
                ))
            })?;
        let record = self.call_recorded("coordinator_next", request)?;
        let result = recorded_success(&record).map_err(|error| self.decorate(error))?;
        let action = Action::from_result(result).map_err(|error| self.decorate(error))?;
        Ok((record, action))
    }

    pub(crate) fn prompt(&mut self, action: &Action) -> Result<Value, String> {
        let tool = self.prompt_tool(action)?;
        let result = self.call(tool, prompt_guard(action))?;
        let envelope =
            prompt_compatibility_envelope(&result).map_err(|error| self.decorate(error))?;
        let prompt_path = required_str(&envelope, "/path").map_err(|error| self.decorate(error))?;
        let return_generation = required_u64(&envelope, "/return_contract/exact_generation")
            .map_err(|error| self.decorate(error))?;
        let context_digest =
            required_str(&envelope, "/context_digest").map_err(|error| self.decorate(error))?;
        let return_context_digest =
            required_str(&envelope, "/return_contract/exact_context_digest")
                .map_err(|error| self.decorate(error))?;
        if prompt_path != action.path
            || return_generation != action.generation
            || context_digest != action.context_digest
            || return_context_digest != action.context_digest
        {
            return Err(self.decorate(format!(
                "prompt envelope does not match checkout: {envelope}"
            )));
        }
        Ok(json!({
            "content": result.get("content").cloned().unwrap_or_else(|| json!([])),
            "isError": false,
            "structuredContent": if action.role == "coordinator" {
                json!({"prompt": envelope, "creation_context": creation_context(&result)})
            } else {
                envelope
            }
        }))
    }

    pub(crate) fn prompt_recorded(
        &mut self,
        action: &Action,
    ) -> Result<ToolCallWireRecord, String> {
        let tool = self.prompt_tool(action)?;
        let record = self.call_recorded(tool, prompt_guard(action))?;
        let result = recorded_success(&record).map_err(|error| self.decorate(error))?;
        let envelope =
            prompt_compatibility_envelope(result).map_err(|error| self.decorate(error))?;
        let prompt_path = required_str(&envelope, "/path").map_err(|error| self.decorate(error))?;
        let return_generation = required_u64(&envelope, "/return_contract/exact_generation")
            .map_err(|error| self.decorate(error))?;
        let context_digest =
            required_str(&envelope, "/context_digest").map_err(|error| self.decorate(error))?;
        let return_context_digest =
            required_str(&envelope, "/return_contract/exact_context_digest")
                .map_err(|error| self.decorate(error))?;
        if prompt_path != action.path
            || return_generation != action.generation
            || context_digest != action.context_digest
            || return_context_digest != action.context_digest
        {
            return Err(self.decorate(format!(
                "prompt envelope does not match checkout: {envelope}"
            )));
        }
        Ok(record)
    }

    pub(crate) fn compact_prompt(&mut self, action: &Action) -> Result<String, String> {
        let tool = self.prompt_tool(action)?;
        let result = self.call(tool, prompt_guard(action))?;
        if result.get("structuredContent").is_some() {
            return Err(self.decorate("compact prompt unexpectedly returned structured content"));
        }
        result
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| self.decorate(format!("compact prompt has no text content: {result}")))
    }

    pub(crate) fn verify(&mut self, action: &Action) -> Result<Value, String> {
        self.call(
            "coordinator_verify",
            json!({
                "path": action.path,
                "generation": action.generation,
                "context_digest": action.context_digest
            }),
        )
    }

    pub(crate) fn verify_recorded(
        &mut self,
        action: &Action,
    ) -> Result<ToolCallWireRecord, String> {
        self.call_recorded(
            "coordinator_verify",
            json!({
                "path": action.path,
                "generation": action.generation,
                "context_digest": action.context_digest
            }),
        )
    }

    pub(crate) fn submit(&mut self, action: &Action, outcome: &str) -> Result<Value, String> {
        if action.action == "review" && outcome == "completed" {
            return Ok(json!({
                "content": [],
                "isError": false,
                "structuredContent": {"compatibility": "review_decision_is_atomic"}
            }));
        }
        if action.action != "review" && outcome == "accepted" {
            return Ok(json!({
                "content": [],
                "isError": false,
                "structuredContent": {"compatibility": "completion_is_terminal"}
            }));
        }
        let outcome = submission_outcome(action, outcome, None);
        self.call(
            "coordinator_submit",
            json!({
                "path": action.path,
                "generation": action.generation,
                "context_digest": action.context_digest,
                "outcome": outcome
            }),
        )
    }

    pub(crate) fn submit_recorded(
        &mut self,
        action: &Action,
        outcome: &str,
    ) -> Result<ToolCallWireRecord, String> {
        if action.action == "review" && outcome == "completed" {
            return Err(self.decorate(
                "review completion is no longer a separate public submission; record the atomic decision",
            ));
        }
        let outcome = submission_outcome(action, outcome, None);
        self.call_recorded(
            "coordinator_submit",
            json!({
                "path": action.path,
                "generation": action.generation,
                "context_digest": action.context_digest,
                "outcome": outcome
            }),
        )
    }

    pub(crate) fn submit_review_recorded(
        &mut self,
        action: &Action,
        outcome: &str,
        review_report: Value,
    ) -> Result<ToolCallWireRecord, String> {
        self.call_recorded(
            "coordinator_submit",
            json!({
                "path": action.path,
                "generation": action.generation,
                "context_digest": action.context_digest,
                "outcome": submission_outcome(action, outcome, Some(review_report))
            }),
        )
    }

    pub(crate) fn status(&mut self, path: &str) -> Result<Value, String> {
        self.call(
            "coordinator_status",
            json!({"concern": "scope", "path": path}),
        )
    }

    pub(crate) fn status_recorded(&mut self, path: &str) -> Result<ToolCallWireRecord, String> {
        self.call_recorded(
            "coordinator_status",
            json!({"concern": "scope", "path": path}),
        )
    }

    pub(crate) fn process_startup_count(&self) -> u64 {
        self.metrics.snapshot().startup_count
    }

    pub(super) fn install_observation_phase_gate(
        &mut self,
        gate: ObservationPhaseGate,
    ) -> Result<(), String> {
        self.client
            .install_observation_phase_gate(gate)
            .map_err(|error| self.decorate(error.to_string()))
    }

    pub(super) fn tool_call_sequence(&self) -> Vec<String> {
        self.client.tool_call_sequence()
    }

    pub(crate) fn begin_call(
        &mut self,
        tool: &str,
        arguments: Value,
    ) -> Result<PendingToolCall, String> {
        let pending = self
            .client
            .begin_tool_call(tool, arguments.clone(), Some(self.metadata.clone()))
            .map_err(|error| {
                let response = error_trace_value(&error);
                self.trace.push(tool_trace_entry(
                    tool,
                    &arguments,
                    &self.metadata,
                    &response,
                    None,
                    "send_failure",
                ));
                self.decorate(format!("{tool}: {error}"))
            })?;
        self.trace.push(tool_trace_entry(
            tool,
            &arguments,
            &self.metadata,
            &json!({"status": "response withheld"}),
            None,
            "pending",
        ));
        Ok(pending)
    }

    pub(crate) fn spawn_peer(&mut self) -> Result<McpProcess, String> {
        let process = spawn_process(&self.fixture, &mut self.trace, "process/peer-spawn")
            .map_err(|error| self.decorate(error))?;
        discover_client(&process.client(), &mut self.trace)
            .map_err(|error| self.decorate(error.to_string()))?;
        Ok(process)
    }

    pub(crate) fn peer_call(
        &mut self,
        peer: &McpProcess,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        self.call_with_client(&peer.client(), tool, arguments)
    }

    pub(crate) fn repository_head(&self) -> Result<String, String> {
        self.fixture.head().map_err(|error| self.decorate(error))
    }

    pub(crate) fn repository(&self) -> &Path {
        self.fixture.repository()
    }

    pub(crate) fn add_linked_worktree(&mut self, label: &str) -> Result<PathBuf, String> {
        let request = json!({"label": label});
        match self.fixture.add_linked_worktree(label) {
            Ok(worktree) => {
                self.trace.push(step_trace(
                    "git/worktree-add",
                    label,
                    &request,
                    &json!({"worktree": worktree.to_string_lossy()}),
                    None,
                    "success",
                ));
                Ok(worktree)
            }
            Err(error) => {
                self.trace.push(step_trace(
                    "git/worktree-add",
                    label,
                    &request,
                    &json!({"error": error}),
                    None,
                    "failure",
                ));
                Err(self.decorate("linked-worktree creation failed"))
            }
        }
    }

    pub(crate) fn add_repository(&mut self, label: &str) -> Result<PathBuf, String> {
        let request = json!({"label": label});
        match self.fixture.add_repository(label) {
            Ok(repository) => {
                self.trace.push(step_trace(
                    "git/repository-add",
                    label,
                    &request,
                    &json!({"repository": repository.to_string_lossy()}),
                    None,
                    "success",
                ));
                Ok(repository)
            }
            Err(error) => {
                self.trace.push(step_trace(
                    "git/repository-add",
                    label,
                    &request,
                    &json!({"error": error}),
                    None,
                    "failure",
                ));
                Err(self.decorate("fixture repository creation failed"))
            }
        }
    }

    pub(crate) fn install_strict_import_packet(&mut self) -> Result<String, String> {
        let request = json!({"folder": "plans/P01-imported-fixture"});
        match self.fixture.install_strict_import_packet() {
            Ok(commit) => {
                self.trace.push(step_trace(
                    "git/commit",
                    "strict-import-packet",
                    &request,
                    &json!({"commit": commit.clone()}),
                    None,
                    "success",
                ));
                Ok(commit)
            }
            Err(error) => {
                self.trace.push(step_trace(
                    "git/commit",
                    "strict-import-packet",
                    &request,
                    &json!({"error": error}),
                    None,
                    "failure",
                ));
                Err(self.decorate("strict import fixture setup failed"))
            }
        }
    }

    pub(crate) fn create_project_from(
        &mut self,
        worktree: &Path,
        path: &str,
        title: &str,
    ) -> Result<Value, String> {
        let status = self.call_from(
            worktree,
            "coordinator_status",
            json!({"concern": "workspace"}),
        )?;
        let cursor = workspace_cursor(&status).map_err(|error| self.decorate(error))?;
        let result = self.call_from(
            worktree,
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": null,
                "title": title,
                "expected_workspace_cursor": cursor,
                "authorization": null
            }),
        )?;
        let allocated = required_str(&result, "/structuredContent/path")
            .map_err(|error| self.decorate(error))?;
        if allocated != path {
            return Err(self.decorate(format!(
                "server allocated project {allocated}, expected {path}"
            )));
        }
        Ok(result)
    }

    pub(crate) fn call_from(
        &mut self,
        worktree: &Path,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let client = self.client.clone();
        let metadata = ScenarioFixture::metadata_for(worktree);
        self.call_with_client_and_metadata(&client, &metadata, tool, arguments)
    }

    pub(crate) fn call_from_rejected(
        &mut self,
        worktree: &Path,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        let client = self.client.clone();
        let metadata = ScenarioFixture::metadata_for(worktree);
        self.call_rejected_with_client_and_metadata(&client, &metadata, tool, arguments)
    }

    pub(crate) fn call_from_error(
        &mut self,
        worktree: &Path,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        let client = self.client.clone();
        let metadata = ScenarioFixture::metadata_for(worktree);
        self.call_error_with_client_and_metadata(&client, &metadata, tool, arguments)
    }

    pub(crate) fn call_error_with_metadata(
        &mut self,
        metadata: &Value,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        let client = self.client.clone();
        self.call_error_with_client_and_metadata(&client, metadata, tool, arguments)
    }

    pub(crate) fn call_rejected(
        &mut self,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        let client = self.client.clone();
        let metadata = self.metadata.clone();
        self.call_rejected_with_client_and_metadata(&client, &metadata, tool, arguments)
    }

    pub(crate) fn call_error(
        &mut self,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        let client = self.client.clone();
        let metadata = self.metadata.clone();
        self.call_error_with_client_and_metadata(&client, &metadata, tool, arguments)
    }

    fn call_rejected_with_client_and_metadata(
        &mut self,
        client: &McpClient,
        metadata: &Value,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        let error = self.call_error_with_client_and_metadata(client, metadata, tool, arguments)?;
        if error.class != FailureClass::McpTool {
            return Err(self.decorate(format!(
                "{tool} failed outside the MCP tool contract: {error}"
            )));
        }
        error
            .structured_tool_failure()
            .map_err(|detail| self.decorate(detail))?;
        Ok(error)
    }

    fn call_error_with_client_and_metadata(
        &mut self,
        client: &McpClient,
        metadata: &Value,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        match client.call_tool(tool, arguments.clone(), Some(metadata.clone())) {
            Ok(result) => {
                self.trace.push(tool_trace_entry(
                    tool,
                    &arguments,
                    metadata,
                    &result,
                    None,
                    "unexpected_success",
                ));
                Err(self.decorate(format!("{tool} unexpectedly succeeded: {result}")))
            }
            Err(error) => {
                let response = error_trace_value(&error);
                self.trace.push(tool_trace_entry(
                    tool, &arguments, metadata, &response, None, "rejected",
                ));
                Ok(error)
            }
        }
    }

    pub(crate) fn create_document(&mut self, path: &str, title: &str) -> Result<Value, String> {
        let project = path
            .split('/')
            .next()
            .ok_or_else(|| self.decorate(format!("child path has no project: {path}")))?
            .to_owned();
        self.create_document_with_prompt(path, title, &project)
    }

    pub(crate) fn create_document_from_author(
        &mut self,
        path: &str,
        title: &str,
        author: &Action,
    ) -> Result<Value, String> {
        if author.role != "coordinator" || author.action != "author" {
            return Err(self.decorate(format!(
                "child creation requires a coordinator author action: {author:?}"
            )));
        }
        self.create_document_with_prompt(path, title, &author.path)
    }

    fn create_document_with_prompt(
        &mut self,
        path: &str,
        title: &str,
        prompt_path: &str,
    ) -> Result<Value, String> {
        let (parent, _) = path
            .rsplit_once('/')
            .ok_or_else(|| self.decorate(format!("child path has no parent: {path}")))?;
        let prompt_action = self.next(prompt_path)?;
        let prompt = self.call("coordinator_prompt", prompt_guard(&prompt_action))?;
        let creation = creation_context(&prompt)
            .as_object()
            .cloned()
            .ok_or_else(|| self.decorate("coordinator prompt has no creation context"))?;
        let authorization = creation
            .get("authorization")
            .cloned()
            .ok_or_else(|| self.decorate("creation context has no authorization"))?;
        let cursor = creation
            .get("expected_workspace_cursor")
            .and_then(Value::as_u64)
            .ok_or_else(|| self.decorate("creation context has no target cursor"))?;
        let result = self.call(
            "coordinator_create",
            json!({
                "operation": "allocate",
                "parent": parent,
                "title": title,
                "expected_workspace_cursor": cursor,
                "authorization": authorization
            }),
        )?;
        let allocated = required_str(&result, "/structuredContent/path")
            .map_err(|error| self.decorate(error))?;
        if allocated != path {
            return Err(self.decorate(format!(
                "server allocated child {allocated}, expected {path}"
            )));
        }
        let expected_kind = match path.split('/').count() {
            2 => "initiative",
            3 => "sequence",
            4 => "cycle",
            5 => "task",
            depth => {
                return Err(self.decorate(format!(
                    "child path has unsupported hierarchy depth {depth}: {path}"
                )));
            }
        };
        let expected_cursor = cursor
            .checked_add(1)
            .ok_or_else(|| self.decorate("child cursor overflow"))?;
        let structured = result
            .get("structuredContent")
            .and_then(Value::as_object)
            .ok_or_else(|| self.decorate("child create has no structured result"))?;
        let fields = structured
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        let expected_fields = BTreeSet::from([
            "actor_workspace",
            "kind",
            "path",
            "target_workspace",
            "workspace_cursor",
        ]);
        if fields != expected_fields
            || structured.get("kind").and_then(Value::as_str) != Some(expected_kind)
            || structured.get("workspace_cursor").and_then(Value::as_u64) != Some(expected_cursor)
            || structured.get("actor_workspace") != structured.get("target_workspace")
        {
            return Err(self.decorate(format!(
                "child create result does not match its exact five-field allocation contract: \
                 expected path={path} kind={expected_kind} cursor={expected_cursor} \
                 actor and target must match, observed={result}"
            )));
        }
        Ok(result)
    }

    pub(crate) fn insert_objective(&mut self, path: &str, body: &str) -> Result<(), String> {
        self.call(
            "coordinator_edit",
            json!({
                "path": path,
                "expected_generation": 0,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 1,
                    "heading": "Objective",
                    "body": body,
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )?;
        Ok(())
    }

    pub(crate) fn insert_dependency_section(
        &mut self,
        path: &str,
        generation: u64,
        body: &str,
    ) -> Result<(), String> {
        self.call(
            "coordinator_edit",
            json!({
                "path": path,
                "expected_generation": generation,
                "document_operations": [{
                    "operation": "insert",
                    "parent_section_id": null,
                    "ordinal": 2,
                    "heading": "Dependencies",
                    "body": body,
                    "section_kind": "dependency"
                }],
                "dependency_operations": []
            }),
        )?;
        Ok(())
    }

    pub(crate) fn publish_revision(&mut self, path: &str, generation: u64) -> Result<(), String> {
        self.call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "document_revision",
                    "path": path,
                    "expected_generation": generation
                }
            }),
        )?;
        Ok(())
    }

    pub(crate) fn publish_snapshot(
        &mut self,
        project: &str,
        revisions: &[String],
    ) -> Result<(), String> {
        self.call(
            "coordinator_publish",
            json!({
                "command": {
                    "operation": "planning_snapshot",
                    "path": project,
                    "revisions": revisions
                }
            }),
        )?;
        Ok(())
    }

    pub(crate) fn document(&mut self, path: &str) -> Result<Value, String> {
        let result = self.call(
            "coordinator_prompt",
            json!({"path": path, "format": "json"}),
        )?;
        let structured = result
            .get("structuredContent")
            .ok_or_else(|| self.decorate("coordinator prompt omitted structured content"))?;
        let prompt = structured.get("prompt").unwrap_or(structured);
        let generation = prompt
            .pointer("/return_contract/exact_generation")
            .and_then(Value::as_u64)
            .ok_or_else(|| self.decorate("coordinator prompt omitted exact generation"))?;
        let sections = prompt
            .get("relevant_sections")
            .and_then(Value::as_array)
            .ok_or_else(|| self.decorate("coordinator prompt omitted relevant sections"))?
            .iter()
            .filter(|section| section.get("document_path").and_then(Value::as_str) == Some(path))
            .map(|section| {
                json!({
                    "section_id": section.get("section_id").cloned().unwrap_or(Value::Null),
                    "parent_section_id": Value::Null,
                    "number": section.get("number").cloned().unwrap_or(Value::Null),
                    "kind": section.get("kind").cloned().unwrap_or(Value::Null),
                    "heading": section.get("heading").cloned().unwrap_or(Value::Null),
                    "body": section.get("body").cloned().unwrap_or(Value::Null),
                    "archived": false
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "content": result.get("content").cloned().unwrap_or_else(|| json!([])),
            "isError": false,
            "structuredContent": {
                "path": path,
                "generation": generation,
                "revision_path": Value::Null,
                "title": path,
                "planning": false,
                "total_sections": sections.len(),
                "sections": sections
            }
        }))
    }

    pub(crate) fn replace_objective(
        &mut self,
        path: &str,
        generation: u64,
        section_id: &str,
        body: &str,
    ) -> Result<(), String> {
        self.call(
            "coordinator_edit",
            json!({
                "path": path,
                "expected_generation": generation,
                "document_operations": [{
                    "operation": "replace",
                    "section_id": section_id,
                    "heading": "Objective",
                    "body": body,
                    "section_kind": "objective"
                }],
                "dependency_operations": []
            }),
        )?;
        Ok(())
    }

    pub(crate) fn reopen(&mut self, action: &Action, reason: &str) -> Result<(), String> {
        self.call(
            "admin_correct",
            json!({
                "correction": {
                    "operation": "reopen_accepted",
                    "path": action.path,
                    "generation": action.generation,
                    "context_digest": action.context_digest,
                    "reason": reason
                }
            }),
        )?;
        Ok(())
    }

    pub(crate) fn commit_implementation(
        &mut self,
        relative_path: &Path,
        body: &str,
        message: &str,
    ) -> Result<String, String> {
        let repository = self.fixture.repository().to_owned();
        self.commit_implementation_from(&repository, relative_path, body, message)
    }

    pub(crate) fn commit_implementation_from(
        &mut self,
        repository: &Path,
        relative_path: &Path,
        body: &str,
        message: &str,
    ) -> Result<String, String> {
        let request = json!({
            "repository": repository.to_string_lossy(),
            "path": relative_path.to_string_lossy(),
            "message": message,
            "body_bytes": body.len()
        });
        let commit = match ScenarioFixture::commit_file_at(repository, relative_path, body, message)
        {
            Ok(commit) => commit,
            Err(error) => {
                self.trace.push(step_trace(
                    "git/commit",
                    &relative_path.display().to_string(),
                    &request,
                    &json!({"error": error}),
                    None,
                    "failure",
                ));
                return Err(self.decorate("fixture implementation commit failed"));
            }
        };
        self.trace.push(step_trace(
            "git/commit",
            &relative_path.display().to_string(),
            &request,
            &json!({"commit": commit.clone()}),
            None,
            "success",
        ));
        Ok(commit)
    }

    pub(crate) fn capture(&mut self, name: &str, value: impl Into<Value>) {
        self.captures.insert(name.to_owned(), value.into());
    }

    pub(crate) fn restart(&mut self) -> Result<(), String> {
        let process = self
            .process
            .take()
            .ok_or_else(|| self.decorate("scenario process is absent"))?;
        match process.close() {
            Ok(status) => self.trace.push(step_trace(
                "process/restart-close",
                "-",
                &json!({"operation": "close stdin and await exit"}),
                &json!({"status": status.to_string()}),
                None,
                "success",
            )),
            Err(error) => {
                let response = error_trace_value(&error);
                self.trace.push(step_trace(
                    "process/restart-close",
                    "-",
                    &json!({"operation": "close stdin and await exit"}),
                    &response,
                    None,
                    "failure",
                ));
                return Err(self.decorate(error.to_string()));
            }
        }
        let process = spawn_process(&self.fixture, &mut self.trace, "process/restart-spawn")
            .map_err(|error| self.decorate(error))?;
        let client = process.client();
        discover_client(&client, &mut self.trace)
            .map_err(|error| self.decorate(error.to_string()))?;
        self.process = Some(process);
        self.client = client;
        Ok(())
    }

    pub(crate) fn terminate_for_recovery(&mut self) -> Result<(), String> {
        let process = self
            .process
            .take()
            .ok_or_else(|| self.decorate("scenario process is absent"))?;
        match process.terminate() {
            Ok(status) => {
                self.trace.push(step_trace(
                    "process/leader-terminate",
                    "-",
                    &json!({"operation": "force terminate leader"}),
                    &json!({"status": status.to_string()}),
                    None,
                    "success",
                ));
                Ok(())
            }
            Err(error) => {
                let response = error_trace_value(&error);
                self.trace.push(step_trace(
                    "process/leader-terminate",
                    "-",
                    &json!({"operation": "force terminate leader"}),
                    &response,
                    None,
                    "failure",
                ));
                Err(self.decorate(error.to_string()))
            }
        }
    }

    pub(crate) fn recover_process(&mut self) -> Result<(), String> {
        if self.process.is_some() {
            return Err(self.decorate("scenario process is still present"));
        }
        let process = spawn_process(&self.fixture, &mut self.trace, "process/recovery-spawn")
            .map_err(|error| self.decorate(error))?;
        let client = process.client();
        discover_client(&client, &mut self.trace)
            .map_err(|error| self.decorate(error.to_string()))?;
        self.process = Some(process);
        self.client = client;
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        self.finish_with_cleanup_report().map(|_| ())
    }

    pub(crate) fn finish_with_cleanup_report(mut self) -> Result<LifecycleCleanupReport, String> {
        let process = match self.process.take() {
            Some(process) => process,
            None => {
                self.fixture.retain_on_failure();
                return Err(self.decorate("scenario process is absent"));
            }
        };
        match process.close() {
            Ok(status) => self.trace.push(step_trace(
                "process/finish-close",
                "-",
                &json!({"operation": "close stdin and await exit"}),
                &json!({"status": status.to_string()}),
                None,
                "success",
            )),
            Err(error) => {
                let response = error_trace_value(&error);
                self.trace.push(step_trace(
                    "process/finish-close",
                    "-",
                    &json!({"operation": "close stdin and await exit"}),
                    &response,
                    None,
                    "failure",
                ));
                self.fixture.retain_on_failure();
                return Err(self.decorate(error.to_string()));
            }
        }
        let cleanup_context = format!(
            "trace:\n{}\ncaptured_values={}\n{}\nrerun: {}",
            render_trace(&self.trace),
            render_captures(&self.captures),
            self.metrics.report(&self.label),
            self.rerun_filter,
        );
        let root = self
            .fixture
            .cleanup()
            .map_err(|error| format!("{error}\n{cleanup_context}"))?;
        if root.exists() {
            return Err(format!(
                "scenario fixture remained at {}\n{cleanup_context}",
                root.display()
            ));
        }
        let spawned_processes =
            usize::try_from(self.metrics.snapshot().process_live).unwrap_or(usize::MAX);
        let database_residue = usize::from(root.exists());
        eprintln!("{}", self.metrics.report(&self.label));
        Ok(LifecycleCleanupReport {
            spawned_processes,
            database_residue,
        })
    }

    pub(crate) fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let client = self.client.clone();
        self.call_with_client(&client, tool, arguments)
    }

    pub(crate) fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        self.client
            .request(method, params)
            .map_err(|error| self.decorate(format!("{method}: {error}")))
    }

    pub(crate) fn call_recorded(
        &mut self,
        tool: &str,
        arguments: Value,
    ) -> Result<ToolCallWireRecord, String> {
        let client = self.client.clone();
        let metadata = self.metadata.clone();
        let record = client
            .call_tool_recorded(tool, arguments.clone(), Some(metadata.clone()))
            .map_err(|error| self.decorate(format!("{tool}: {error}")))?;
        let (response, outcome) = match &record.outcome {
            ToolCallOutcome::Success(result) => (result, "success"),
            ToolCallOutcome::Failure(error) => {
                let response = error_trace_value(error);
                self.trace.push(tool_trace_entry(
                    tool, &arguments, &metadata, &response, None, "failure",
                ));
                return Ok(record);
            }
        };
        let cursor = response
            .pointer("/structuredContent/workspace_cursor")
            .or_else(|| response.pointer("/structuredContent/workspace/cursor"))
            .and_then(Value::as_u64);
        self.trace.push(tool_trace_entry(
            tool, &arguments, &metadata, response, cursor, outcome,
        ));
        Ok(record)
    }

    fn call_with_client(
        &mut self,
        client: &McpClient,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let metadata = self.metadata.clone();
        self.call_with_client_and_metadata(client, &metadata, tool, arguments)
    }

    fn call_with_client_and_metadata(
        &mut self,
        client: &McpClient,
        metadata: &Value,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, String> {
        let result = match client.call_tool(tool, arguments.clone(), Some(metadata.clone())) {
            Ok(result) => result,
            Err(error) => {
                let response = error_trace_value(&error);
                self.trace.push(tool_trace_entry(
                    tool, &arguments, metadata, &response, None, "failure",
                ));
                return Err(self.decorate(format!("{tool}: {error}")));
            }
        };
        let cursor = result
            .pointer("/structuredContent/workspace_cursor")
            .or_else(|| result.pointer("/structuredContent/workspace/cursor"))
            .and_then(Value::as_u64);
        self.trace.push(tool_trace_entry(
            tool, &arguments, metadata, &result, cursor, "success",
        ));
        Ok(result)
    }

    pub(crate) fn decorate(&self, detail: impl AsRef<str>) -> String {
        let diagnostics = self.client.diagnostics_snapshot();
        let last_message = diagnostics.last_message.as_deref().unwrap_or("-");
        let stderr = if diagnostics.stderr.is_empty() {
            "-"
        } else {
            diagnostics.stderr.as_str()
        };
        format!(
            "{}\ntrace:\n{}\ncaptured_values={}\nlast_protocol_message={}\nserver_stderr={}\n{}\nrerun: {}",
            detail.as_ref(),
            render_trace(&self.trace),
            render_captures(&self.captures),
            last_message,
            stderr,
            self.metrics.report(&self.label),
            self.rerun_filter
        )
    }

    fn prompt_tool(&self, action: &Action) -> Result<&'static str, String> {
        match action.role.as_str() {
            "coordinator" => Ok("coordinator_prompt"),
            "worker" => Ok("worker_prompt"),
            "reviewer" => Ok("reviewer_prompt"),
            role => Err(self.decorate(format!("unknown assignment role {role}"))),
        }
    }
}

pub(crate) fn revision_paths(project: &str, task_count: usize, version: u64) -> Vec<String> {
    let mut paths = vec![
        project.to_owned(),
        format!("{project}/I01"),
        format!("{project}/I01/S01"),
        format!("{project}/I01/S01/C01"),
    ];
    paths.extend((1..=task_count).map(|task| format!("{project}/I01/S01/C01/T{task:02}")));
    paths
        .into_iter()
        .map(|path| format!("{path}/V{version:02}"))
        .collect()
}

const TRACE_REQUEST_BYTES: usize = 768;
const TRACE_RESPONSE_BYTES: usize = 1024;

fn spawn_process(
    fixture: &ScenarioFixture,
    trace: &mut Vec<String>,
    label: &str,
) -> Result<McpProcess, String> {
    let request = json!({
        "working_directory": fixture.root().to_string_lossy(),
        "database": fixture.database().to_string_lossy(),
        "dashboard": "127.0.0.1:0"
    });
    match McpProcess::spawn(fixture) {
        Ok(process) => {
            trace.push(step_trace(
                label,
                "-",
                &request,
                &json!({"status": "spawned"}),
                None,
                "success",
            ));
            Ok(process)
        }
        Err(error) => {
            trace.push(step_trace(
                label,
                "-",
                &request,
                &error_trace_value(&error),
                None,
                "failure",
            ));
            Err(error.to_string())
        }
    }
}

fn discover_client(client: &McpClient, trace: &mut Vec<String>) -> Result<Value, HarnessError> {
    let request = json!({
        "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {
                "name": "surgeist-rust-conformance",
                "version": "1.0.0"
            }
        }
    });
    let discovery = match client.discover() {
        Ok(response) => {
            trace.push(step_trace(
                "server/discover",
                "-",
                &request,
                &response,
                None,
                "success",
            ));
            response
        }
        Err(error) => {
            trace.push(step_trace(
                "server/discover",
                "-",
                &request,
                &error_trace_value(&error),
                None,
                "failure",
            ));
            return Err(error);
        }
    };
    Ok(discovery)
}

fn tool_trace_entry(
    tool: &str,
    arguments: &Value,
    metadata: &Value,
    response: &Value,
    cursor: Option<u64>,
    outcome: &str,
) -> String {
    let path = arguments
        .pointer("/path")
        .or_else(|| arguments.pointer("/command/path"))
        .or_else(|| arguments.pointer("/correction/path"))
        .and_then(Value::as_str)
        .unwrap_or("-");
    step_trace(
        tool,
        path,
        &json!({
            "name": tool,
            "arguments": arguments,
            "_meta": metadata
        }),
        response,
        cursor,
        outcome,
    )
}

fn step_trace(
    label: &str,
    path: &str,
    request: &Value,
    response: &Value,
    cursor: Option<u64>,
    outcome: &str,
) -> String {
    let cursor = cursor.map_or_else(String::new, |cursor| format!(" cursor={cursor}"));
    format!(
        "{label} {path}{cursor} outcome={outcome}\n  request={}\n  response={}",
        bounded_trace_json(request, TRACE_REQUEST_BYTES),
        bounded_trace_json(response, TRACE_RESPONSE_BYTES)
    )
}

fn error_trace_value(error: &HarnessError) -> Value {
    json!({
        "class": format!("{:?}", error.class),
        "detail": error.detail.clone(),
        "response": error.response.clone(),
        "diagnostic": error.to_string()
    })
}

fn bounded_trace_json(value: &Value, limit: usize) -> String {
    const TRUNCATED: &str = "<truncated>";

    let encoded = value.to_string();
    if encoded.len() <= limit {
        return encoded;
    }
    let content_limit = limit.saturating_sub(TRUNCATED.len());
    let mut bounded = String::with_capacity(limit);
    for character in encoded.chars() {
        if bounded.len() + character.len_utf8() > content_limit {
            break;
        }
        bounded.push(character);
    }
    bounded.push_str(TRUNCATED);
    bounded
}

fn decorate_trace(
    detail: impl AsRef<str>,
    trace: &[String],
    rerun_filter: &str,
    metrics: &str,
) -> String {
    format!(
        "{}\ntrace:\n{}\ncaptured_values={{}}\n{metrics}\nrerun: {rerun_filter}",
        detail.as_ref(),
        render_trace(trace),
    )
}

fn setup_failure(
    fixture: &mut ScenarioFixture,
    detail: impl AsRef<str>,
    trace: &[String],
    rerun_filter: &str,
    metrics: &ScenarioMetrics,
    label: &str,
) -> String {
    fixture.retain_on_failure();
    decorate_trace(detail, trace, rerun_filter, &metrics.report(label))
}

fn render_trace(trace: &[String]) -> String {
    trace
        .iter()
        .enumerate()
        .map(|(index, entry)| format!("{:02}. {entry}", index + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_captures(captures: &BTreeMap<String, Value>) -> String {
    serde_json::to_string(captures)
        .unwrap_or_else(|error| format!(r#"{{"harness_capture_serialization_error":"{error}"}}"#))
}

fn prompt_guard(action: &Action) -> Value {
    json!({
        "path": action.path,
        "generation": action.generation,
        "context_digest": action.context_digest,
    })
}

fn submission_outcome(action: &Action, disposition: &str, report: Option<Value>) -> Value {
    let review = action.action == "review";
    match (review, disposition, report) {
        (true, "accepted", None) => json!({
            "disposition": "accepted",
            "report": {
                "kind": if action.stage == "planning_review" { "planning" } else { "boundary" },
                "disposition": "clean"
            }
        }),
        (true, "returned", Some(report)) | (true, "accepted", Some(report)) => {
            let report_disposition = report
                .get("disposition")
                .and_then(Value::as_str)
                .unwrap_or("changes_requested");
            if report_disposition == "clean" {
                json!({
                    "disposition": "accepted",
                    "report": {
                        "kind": if action.stage == "planning_review" { "planning" } else { "boundary" },
                        "disposition": "clean"
                    }
                })
            } else {
                json!({
                    "disposition": "changes_requested",
                    "report": {
                        "kind": if action.stage == "planning_review" { "planning" } else { "boundary" },
                        "disposition": "changes_requested",
                        "findings": report.get("findings").cloned().unwrap_or_else(|| json!([]))
                    }
                })
            }
        }
        (false, "returned", _) => json!({
            "disposition": "returned_assignment",
            "summary": "Returned by the conformance scenario"
        }),
        (_, "blocked", _) => json!({
            "disposition": "blocked",
            "summary": "Blocked by the conformance scenario"
        }),
        (_, "completed", _) => json!({"disposition": "completed"}),
        (_, other, _) => json!({"disposition": other}),
    }
}

fn workspace_cursor(result: &Value) -> Result<u64, String> {
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("workspace status omitted concise text: {result}"))?;
    let cursor = text
        .lines()
        .next()
        .and_then(|line| {
            line.split_whitespace()
                .find(|token| token.starts_with("allocation_cursor="))
        })
        .and_then(|token| token.strip_prefix("allocation_cursor="))
        .ok_or_else(|| format!("workspace status omitted allocation cursor: {text:?}"))?;
    if cursor == "-" {
        Ok(0)
    } else {
        cursor
            .parse::<u64>()
            .map_err(|error| format!("workspace allocation cursor is invalid: {error}"))
    }
}

fn concise_text(result: &Value) -> Result<&str, String> {
    result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("concise result omitted text: {result}"))
}

pub(super) fn creation_context(result: &Value) -> Value {
    concise_text(result)
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("coordinator_create "))
        })
        .and_then(|request| serde_json::from_str::<Value>(request).ok())
        .map(|request| {
            json!({
                "authorization": request.get("authorization").cloned().unwrap_or(Value::Null),
                "expected_workspace_cursor": request.get("expected_workspace_cursor").cloned().unwrap_or(Value::Null),
                "target_workspace": Value::Null,
            })
        })
        .unwrap_or(Value::Null)
}

pub(super) fn prompt_compatibility_envelope(result: &Value) -> Result<Value, String> {
    let text = concise_text(result)?;
    let mut lines = text.lines();
    let header = lines
        .next()
        .ok_or_else(|| "concise prompt omitted header".to_owned())?;
    let mut header = header.split_whitespace();
    let path = header
        .next()
        .ok_or_else(|| "concise prompt omitted path".to_owned())?;
    let generation = header
        .next()
        .and_then(|token| token.strip_prefix('g'))
        .ok_or_else(|| "concise prompt omitted generation".to_owned())?
        .parse::<u64>()
        .map_err(|error| format!("concise prompt generation is invalid: {error}"))?;
    let context_digest = header
        .next()
        .ok_or_else(|| "concise prompt omitted context digest".to_owned())?;
    let role_line = lines
        .next()
        .ok_or_else(|| "concise prompt omitted role line".to_owned())?;
    let mut role = None;
    let mut action = None;
    let mut stage = None;
    for token in role_line.split_whitespace() {
        if let Some(value) = token.strip_prefix("role=") {
            role = Some(value);
        } else if let Some(value) = token.strip_prefix("action=") {
            action = Some(value);
        } else if let Some(value) = token.strip_prefix("stage=") {
            stage = Some(value);
        }
    }
    let mut sections = Vec::new();
    let mut candidates = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("evidence ") {
            let mut fields = rest.splitn(6, ' ');
            let revision_path = fields.next().unwrap_or_default();
            let number = fields.next().unwrap_or_default();
            let kind = fields.next().unwrap_or_default();
            let section_id = fields.next().unwrap_or_default();
            let heading_and_body = fields.next().unwrap_or_default().to_owned()
                + " "
                + fields.next().unwrap_or_default();
            let values = serde_json::Deserializer::from_str(&heading_and_body)
                .into_iter::<String>()
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("concise prompt evidence strings are invalid: {error}"))?;
            if values.len() == 2 {
                sections.push(json!({
                    "document_path": revision_path.rsplit_once('/').map_or(revision_path, |pair| pair.0),
                    "revision_path": revision_path,
                    "section_id": section_id,
                    "number": number,
                    "kind": kind,
                    "heading": values[0],
                    "body": values[1],
                }));
            }
        } else if let Some(rest) = line.strip_prefix("sequence ") {
            let mut fields = rest.splitn(5, ' ');
            let sequence_path = fields.next().unwrap_or_default();
            let sequence_generation = fields
                .next()
                .and_then(|token| token.strip_prefix('g'))
                .and_then(|token| token.parse::<u64>().ok())
                .unwrap_or(0);
            let revision_path = fields.next().unwrap_or_default();
            let sequence_digest = fields.next().unwrap_or_default();
            let markdown = fields
                .next()
                .and_then(|value| serde_json::from_str::<String>(value).ok())
                .unwrap_or_default();
            candidates.push(json!({
                "sequence_path": sequence_path,
                "generation": sequence_generation,
                "revision_path": revision_path,
                "sequence_digest": sequence_digest,
                "markdown": markdown,
            }));
        }
    }
    Ok(json!({
        "path": path,
        "role": role.unwrap_or_default(),
        "action": action.unwrap_or_default(),
        "stage": stage.unwrap_or_default(),
        "context_digest": context_digest,
        "relevant_sections": sections,
        "sequence_candidates": candidates,
        "return_contract": {
            "exact_generation": generation,
            "exact_context_digest": context_digest,
        }
    }))
}

fn required_str<'a>(value: &'a Value, pointer: &str) -> Result<&'a str, String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string at {pointer}: {value}"))
}

fn required_u64(value: &Value, pointer: &str) -> Result<u64, String> {
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing integer at {pointer}: {value}"))
}

fn recorded_success(record: &ToolCallWireRecord) -> Result<&Value, String> {
    match &record.outcome {
        ToolCallOutcome::Success(result) => Ok(result),
        ToolCallOutcome::Failure(error) => Err(format!(
            "{} returned failure at the recorded wire boundary: {error}",
            record.tool_name
        )),
    }
}
