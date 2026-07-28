use std::path::Path;

use serde_json::{Value, json};

use super::{
    client::McpClient,
    error::{FailureClass, HarnessError},
    fixture::ScenarioFixture,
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
    fixture: ScenarioFixture,
    process: Option<McpProcess>,
    client: McpClient,
    metadata: Value,
    trace: Vec<String>,
    rerun_filter: &'static str,
}

impl LifecycleScenario {
    pub(crate) fn new(label: &str, rerun_filter: &'static str) -> Result<Self, String> {
        let fixture = ScenarioFixture::new(label)?;
        let process = McpProcess::spawn(fixture.root(), fixture.database())
            .map_err(|error| error.to_string())?;
        let client = process.client();
        client.initialize().map_err(|error| error.to_string())?;
        let metadata = fixture.caller_metadata();
        Ok(Self {
            fixture,
            process: Some(process),
            client,
            metadata,
            trace: vec!["initialize".into()],
            rerun_filter,
        })
    }

    pub(crate) fn start(&mut self, path: &str, title: &str) -> Result<Action, String> {
        self.call("coordinator_start", json!({"path": path, "title": title}))?;
        self.next(path)
    }

    pub(crate) fn next(&mut self, path: &str) -> Result<Action, String> {
        let result = self.call("coordinator_next", json!({"path": path}))?;
        Action::from_result(&result).map_err(|error| self.decorate(error))
    }

    pub(crate) fn prompt(&mut self, action: &Action) -> Result<Value, String> {
        let tool = self.prompt_tool(action)?;
        let result = self.call(tool, json!({"path": action.path, "format": "json"}))?;
        let envelope = result
            .get("structuredContent")
            .ok_or_else(|| self.decorate("prompt has no structuredContent"))?;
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

    pub(crate) fn status(&mut self, path: &str) -> Result<Value, String> {
        self.call(
            "coordinator_status",
            json!({"path": path, "format": "json"}),
        )
    }

    pub(crate) fn call_rejected(
        &mut self,
        tool: &str,
        arguments: Value,
    ) -> Result<HarnessError, String> {
        self.trace.push(trace_entry(tool, &arguments, None));
        match self
            .client
            .call_tool(tool, arguments, Some(self.metadata.clone()))
        {
            Ok(result) => Err(self.decorate(format!("{tool} unexpectedly succeeded: {result}"))),
            Err(error) if error.class == FailureClass::McpTool => Ok(error),
            Err(error) => Err(self.decorate(format!(
                "{tool} failed outside the MCP tool contract: {error}"
            ))),
        }
    }

    pub(crate) fn create_document(&mut self, path: &str, title: &str) -> Result<(), String> {
        self.call(
            "coordinator_edit",
            json!({
                "path": path,
                "expected_generation": 0,
                "create": {"title": title},
                "document_operations": [],
                "dependency_operations": []
            }),
        )?;
        Ok(())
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
        let commit = self
            .fixture
            .commit_file(relative_path, body, message)
            .map_err(|error| self.decorate(error))?;
        self.trace
            .push(format!("git commit {} {}", relative_path.display(), commit));
        Ok(commit)
    }

    pub(crate) fn restart(&mut self) -> Result<(), String> {
        self.process
            .take()
            .ok_or_else(|| self.decorate("scenario process is absent"))?
            .close()
            .map_err(|error| self.decorate(error.to_string()))?;
        let process = McpProcess::spawn(self.fixture.root(), self.fixture.database())
            .map_err(|error| self.decorate(error.to_string()))?;
        let client = process.client();
        client
            .initialize()
            .map_err(|error| self.decorate(error.to_string()))?;
        self.process = Some(process);
        self.client = client;
        self.trace.push("restart initialize".into());
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<(), String> {
        self.process
            .take()
            .ok_or_else(|| self.decorate("scenario process is absent"))?
            .close()
            .map_err(|error| self.decorate(error.to_string()))?;
        let cleanup_context = format!(
            "trace:\n{}\nrerun: {}",
            self.trace.join("\n"),
            self.rerun_filter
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
        Ok(())
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = self
            .client
            .call_tool(tool, arguments.clone(), Some(self.metadata.clone()))
            .map_err(|error| self.decorate(format!("{tool}: {error}")))?;
        let cursor = result
            .pointer("/structuredContent/workspace_cursor")
            .or_else(|| result.pointer("/structuredContent/workspace/cursor"))
            .and_then(Value::as_u64);
        self.trace.push(trace_entry(tool, &arguments, cursor));
        Ok(result)
    }

    pub(crate) fn decorate(&self, detail: impl AsRef<str>) -> String {
        format!(
            "{}\ntrace:\n{}\nrerun: {}",
            detail.as_ref(),
            self.trace.join("\n"),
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

fn trace_entry(tool: &str, arguments: &Value, cursor: Option<u64>) -> String {
    let path = arguments
        .pointer("/path")
        .or_else(|| arguments.pointer("/command/path"))
        .or_else(|| arguments.pointer("/correction/path"))
        .and_then(Value::as_str)
        .unwrap_or("-");
    match cursor {
        Some(cursor) => format!("{tool} {path} cursor={cursor}"),
        None => format!("{tool} {path}"),
    }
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
