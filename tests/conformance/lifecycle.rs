use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{
    client::{
        McpClient, MixedBatchPartialCommitFault, PendingToolCall, ToolCallOutcome,
        ToolCallWireRecord,
    },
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
    fn from_result(result: &Value) -> Result<Self, String> {
        let assignment = result
            .get("structuredContent")
            .ok_or_else(|| format!("assignment result has no structuredContent: {result}"))?;
        Ok(Self {
            path: required_str(assignment, "/path")?.to_owned(),
            generation: required_u64(assignment, "/generation")?,
            context_digest: required_str(assignment, "/context_digest")?.to_owned(),
            role: required_str(assignment, "/role")?.to_owned(),
            action: required_str(assignment, "/action")?.to_owned(),
            stage: required_str(assignment, "/stage")?.to_owned(),
            base_commit: required_str(assignment, "/repository/base_commit")?.to_owned(),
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
        if let Err(error) = initialize_client(&client, &mut trace) {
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
        let status = self.call("coordinator_status", json!({"format": "json"}))?;
        let cursor = status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let result = self.call(
            "coordinator_create",
            json!({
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
        let result = self.call("coordinator_next", json!({"path": path}))?;
        let action = Action::from_result(&result).map_err(|error| self.decorate(error))?;
        Ok((result, action))
    }

    pub(crate) fn next_recorded(
        &mut self,
        path: &str,
    ) -> Result<(ToolCallWireRecord, Action), String> {
        let record = self.call_recorded("coordinator_next", json!({"path": path}))?;
        let result = recorded_success(&record).map_err(|error| self.decorate(error))?;
        let action = Action::from_result(result).map_err(|error| self.decorate(error))?;
        Ok((record, action))
    }

    pub(crate) fn prompt(&mut self, action: &Action) -> Result<Value, String> {
        let tool = self.prompt_tool(action)?;
        let result = self.call(tool, json!({"path": action.path, "format": "json"}))?;
        let structured = result
            .get("structuredContent")
            .ok_or_else(|| self.decorate("prompt has no structuredContent"))?;
        let envelope = if action.role == "coordinator" {
            structured
                .get("prompt")
                .ok_or_else(|| self.decorate("coordinator prompt wrapper omitted prompt"))?
        } else {
            structured
        };
        let prompt_path = required_str(envelope, "/path").map_err(|error| self.decorate(error))?;
        let return_generation = required_u64(envelope, "/return_contract/exact_generation")
            .map_err(|error| self.decorate(error))?;
        let context_digest =
            required_str(envelope, "/context_digest").map_err(|error| self.decorate(error))?;
        let return_context_digest = required_str(envelope, "/return_contract/exact_context_digest")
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
        Ok(result)
    }

    pub(crate) fn prompt_recorded(
        &mut self,
        action: &Action,
    ) -> Result<ToolCallWireRecord, String> {
        let tool = self.prompt_tool(action)?;
        let record = self.call_recorded(tool, json!({"path": action.path, "format": "json"}))?;
        let result = recorded_success(&record).map_err(|error| self.decorate(error))?;
        let structured = result
            .get("structuredContent")
            .ok_or_else(|| self.decorate("prompt has no structuredContent"))?;
        let envelope = if action.role == "coordinator" {
            structured
                .get("prompt")
                .ok_or_else(|| self.decorate("coordinator prompt wrapper omitted prompt"))?
        } else {
            structured
        };
        let prompt_path = required_str(envelope, "/path").map_err(|error| self.decorate(error))?;
        let return_generation = required_u64(envelope, "/return_contract/exact_generation")
            .map_err(|error| self.decorate(error))?;
        let context_digest =
            required_str(envelope, "/context_digest").map_err(|error| self.decorate(error))?;
        let return_context_digest = required_str(envelope, "/return_contract/exact_context_digest")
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
        let result = self.call(tool, json!({"path": action.path}))?;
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
                "context_digest": action.context_digest,
                "format": "json"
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
                "context_digest": action.context_digest,
                "format": "json"
            }),
        )
    }

    pub(crate) fn submit(&mut self, action: &Action, outcome: &str) -> Result<Value, String> {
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

    pub(crate) fn status(&mut self, path: &str) -> Result<Value, String> {
        self.call(
            "coordinator_status",
            json!({"path": path, "format": "json"}),
        )
    }

    pub(crate) fn status_recorded(&mut self, path: &str) -> Result<ToolCallWireRecord, String> {
        self.call_recorded(
            "coordinator_status",
            json!({"path": path, "format": "json"}),
        )
    }

    pub(crate) fn process_startup_count(&self) -> u64 {
        self.metrics.snapshot().startup_count
    }

    pub(crate) fn tool_call_count(&self) -> u64 {
        self.metrics.snapshot().tool_call_count
    }

    #[cfg(test)]
    pub(super) fn request_count(&self) -> u64 {
        self.metrics.snapshot().request_count
    }

    #[cfg(test)]
    pub(super) fn client_for_test(&self) -> McpClient {
        self.client.clone()
    }

    #[cfg(test)]
    pub(super) fn metadata_for_test(&self) -> Value {
        self.metadata.clone()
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
        initialize_client(&process.client(), &mut self.trace)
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
        let status = self.call_from(worktree, "coordinator_status", json!({"format": "json"}))?;
        let cursor = status
            .pointer("/structuredContent/workspace/cursor")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let result = self.call_from(
            worktree,
            "coordinator_create",
            json!({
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
        let (parent, _) = path
            .rsplit_once('/')
            .ok_or_else(|| self.decorate(format!("child path has no parent: {path}")))?;
        let project = path
            .split('/')
            .next()
            .ok_or_else(|| self.decorate(format!("child path has no project: {path}")))?;
        let prompt = self.call(
            "coordinator_prompt",
            json!({"path": project, "format": "json"}),
        )?;
        let creation = prompt
            .pointer("/structuredContent/creation_context")
            .and_then(Value::as_object)
            .ok_or_else(|| self.decorate("coordinator prompt has no creation context"))?;
        let authorization = creation
            .get("authorization")
            .cloned()
            .ok_or_else(|| self.decorate("creation context has no authorization"))?;
        let cursor = creation
            .get("expected_workspace_cursor")
            .and_then(Value::as_u64)
            .ok_or_else(|| self.decorate("creation context has no target cursor"))?;
        let target_workspace = creation
            .get("target_workspace")
            .and_then(Value::as_str)
            .ok_or_else(|| self.decorate("creation context has no target provenance"))?
            .to_owned();
        let result = self.call(
            "coordinator_create",
            json!({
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
            || structured.get("actor_workspace").and_then(Value::as_str)
                != Some(target_workspace.as_str())
            || structured.get("target_workspace").and_then(Value::as_str)
                != Some(target_workspace.as_str())
        {
            return Err(self.decorate(format!(
                "child create result does not match its exact five-field allocation contract: \
                 expected path={path} kind={expected_kind} cursor={expected_cursor} \
                 actor={target_workspace} target={target_workspace}, observed={result}"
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
        self.call("document_read", json!({"path": path, "format": "json"}))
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
        initialize_client(&client, &mut self.trace)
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
        initialize_client(&client, &mut self.trace)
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
        self.record_tool_call(tool, &arguments, &metadata, &record);
        Ok(record)
    }

    pub(crate) fn call_recorded_with_mixed_batch_partial_commit_fault(
        &mut self,
        tool: &str,
        arguments: Value,
        fault: MixedBatchPartialCommitFault,
    ) -> Result<ToolCallWireRecord, String> {
        let client = self.client.clone();
        let metadata = self.metadata.clone();
        let record = client
            .call_tool_recorded_with_mixed_batch_partial_commit_fault(
                tool,
                arguments.clone(),
                Some(metadata.clone()),
                fault,
            )
            .map_err(|error| self.decorate(format!("{tool}: {error}")))?;
        self.record_tool_call(tool, &arguments, &metadata, &record);
        Ok(record)
    }

    fn record_tool_call(
        &mut self,
        tool: &str,
        arguments: &Value,
        metadata: &Value,
        record: &ToolCallWireRecord,
    ) {
        let (response, outcome) = match &record.outcome {
            ToolCallOutcome::Success(result) => (result, "success"),
            ToolCallOutcome::Failure(error) => {
                let response = error_trace_value(error);
                self.trace.push(tool_trace_entry(
                    tool, arguments, metadata, &response, None, "failure",
                ));
                return;
            }
        };
        let cursor = response
            .pointer("/structuredContent/workspace_cursor")
            .or_else(|| response.pointer("/structuredContent/workspace/cursor"))
            .and_then(Value::as_u64);
        self.trace.push(tool_trace_entry(
            tool, arguments, metadata, response, cursor, outcome,
        ));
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

fn initialize_client(client: &McpClient, trace: &mut Vec<String>) -> Result<Value, HarnessError> {
    let request = json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {
            "name": "surgeist-rust-conformance",
            "version": "1.0.0"
        }
    });
    let initialized = match client.request("initialize", request.clone()) {
        Ok(response) => {
            trace.push(step_trace(
                "initialize",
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
                "initialize",
                "-",
                &request,
                &error_trace_value(&error),
                None,
                "failure",
            ));
            return Err(error);
        }
    };
    let notification = json!({});
    match client.notify("notifications/initialized", notification.clone()) {
        Ok(()) => trace.push(step_trace(
            "notifications/initialized",
            "-",
            &notification,
            &json!({"status": "sent"}),
            None,
            "success",
        )),
        Err(error) => {
            trace.push(step_trace(
                "notifications/initialized",
                "-",
                &notification,
                &error_trace_value(&error),
                None,
                "failure",
            ));
            return Err(error);
        }
    }
    Ok(initialized)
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

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use serde_json::json;

    use super::{
        FailureClass, HarnessError, LifecycleScenario, TRACE_REQUEST_BYTES, TRACE_RESPONSE_BYTES,
        error_trace_value, setup_failure, step_trace,
    };
    use crate::conformance::error::Diagnostics;
    use crate::conformance::{ScenarioFixture, metrics::ScenarioMetrics};

    #[test]
    fn error_trace_retains_transport_diagnostics() {
        let error = HarnessError::new(FailureClass::Timeout, "restart timed out").with_diagnostics(
            &Diagnostics {
                stderr: "server detail".into(),
                last_message: Some(r#"{"jsonrpc":"2.0","id":7}"#.into()),
            },
        );
        let trace = error_trace_value(&error);

        assert_eq!(
            trace.pointer("/class").and_then(serde_json::Value::as_str),
            Some("Timeout")
        );
        assert!(
            trace
                .pointer("/diagnostic")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|diagnostic| {
                    diagnostic.contains("last MCP message") && diagnostic.contains("server detail")
                })
        );
    }

    #[test]
    fn lifecycle_trace_covers_setup_handshake_and_restart_boundaries() {
        let mut scenario = LifecycleScenario::new(
            "trace-boundaries",
            "cargo test --test mcp_conformance conformance::lifecycle::tests::lifecycle_trace_covers_setup_handshake_and_restart_boundaries -- --exact",
        )
        .expect("scenario starts");
        scenario.restart().expect("scenario restarts");
        scenario.capture("captured_commit", "abc123");
        let trace = scenario.trace.join("\n");

        for required in [
            "fixture/setup trace-boundaries",
            "git/commit initial-basis",
            "process/spawn -",
            "initialize -",
            "notifications/initialized -",
            "process/restart-close -",
            "process/restart-spawn -",
        ] {
            assert!(trace.contains(required), "missing {required}:\n{trace}");
        }
        assert_eq!(trace.matches("initialize -").count(), 2);
        assert_eq!(trace.matches("notifications/initialized -").count(), 2);
        let decorated = scenario.decorate("deliberate diagnostic snapshot");
        for required in [
            "01. fixture/setup",
            r#"captured_values={"captured_commit":"abc123"}"#,
            "last_protocol_message=",
            "server_stderr=",
            "SURGEIST_CONFORMANCE_METRICS",
            "seed=none",
            "rerun: cargo test --test mcp_conformance",
        ] {
            assert!(
                decorated.contains(required),
                "missing {required}:\n{decorated}"
            );
        }
        scenario.finish().expect("scenario finishes");
    }

    #[test]
    fn trace_retains_bounded_request_and_response_payloads() {
        let oversized = "é".repeat(2048);
        let trace = step_trace(
            "tool",
            "P01",
            &json!({"request": oversized}),
            &json!({"response": oversized}),
            Some(7),
            "rejected",
        );

        assert!(trace.contains("cursor=7 outcome=rejected"));
        assert!(trace.contains("\n  request="));
        assert!(trace.contains("\n  response="));
        assert_eq!(trace.matches("<truncated>").count(), 2);
        assert!(
            trace.len()
                <= TRACE_REQUEST_BYTES
                    + TRACE_RESPONSE_BYTES
                    + "tool P01 cursor=7 outcome=rejected\n  request=\n  response=".len()
        );
    }

    #[test]
    fn post_fixture_setup_failure_marks_artifacts_for_retention() {
        let metrics = ScenarioMetrics::new();
        let mut fixture =
            ScenarioFixture::new_with_retention("setup-failure", true, metrics.clone())
                .expect("fixture");
        let root = fixture.root().to_owned();
        let diagnostic = setup_failure(
            &mut fixture,
            "process spawn failed",
            &[],
            "cargo test --test mcp_conformance fast -- --exact",
            &metrics,
            "setup-failure",
        );
        drop(fixture);

        assert!(diagnostic.contains("process spawn failed"));
        assert!(root.exists(), "failed setup fixture was removed");
        fs::remove_dir_all(root).expect("remove retained setup fixture");
    }

    #[test]
    fn lifecycle_fixture_retains_while_process_reaping_is_pending() {
        let mut scenario = LifecycleScenario::new(
            "lifecycle-pending-reaper",
            "cargo test --test mcp_conformance \
lifecycle_fixture_retains_while_process_reaping_is_pending -- --nocapture",
        )
        .expect("scenario");
        let root = scenario.fixture.root().to_owned();
        let metrics = scenario.metrics.clone();
        let release = scenario
            .process
            .as_mut()
            .expect("scenario process")
            .defer_reaping_until_released();
        drop(scenario);

        assert_eq!(
            metrics.snapshot().process_live,
            1,
            "scenario process should stop before fixture cleanup"
        );
        assert!(
            root.exists(),
            "lifecycle fixture was removed while a process was live"
        );
        release.send(()).expect("release background reaper");
        assert!(
            metrics.wait_until_no_processes(Duration::from_secs(3)),
            "background reaper did not confirm process exit"
        );
        fs::remove_dir_all(root).expect("remove retained lifecycle fixture");
    }
}
