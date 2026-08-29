#![forbid(unsafe_code)]

use serde_json::{Value, json};

use super::client::ToolCallWireRecord;
use super::contract::validate_compact_help;
use super::coverage::{
    ActorRole, AssignmentState, Authority, BoundaryProvider, ClaimId, CoverageBinding,
    CoverageBindings, CoverageModel, DomainId, Freshness, LifecycleState, McpExercise, OperationId,
    OracleId, Profile, ProfileId, RuleBook, RuleDefinition, RuleId, Scope, StateExpectation,
    SurfaceCell, SurfaceId, SurfaceInventory, SurfaceKey, TerminalOutcome, VariantId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PublicOperationSpec {
    tool: &'static str,
    behavior_variant: &'static str,
    scope: PublicScope,
    lifecycle: LifecycleState,
    actor: ActorRole,
    authority: Authority,
    outcome: ExpectedOutcome,
}

impl PublicOperationSpec {
    pub(super) const fn tool(&self) -> &'static str {
        self.tool
    }

    pub(super) const fn behavior_variant(&self) -> &'static str {
        self.behavior_variant
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublicScope {
    Unscoped,
    Missing,
    Existing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedOutcome {
    Success(SuccessKind),
    McpRejection {
        code: &'static str,
        message: &'static str,
    },
    McpSchemaRejection {
        text: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SuccessKind {
    InvalidCommitMessage,
    RegisteredWorkspace,
    ScopedDashboard,
}

const INVALID_PATH: ExpectedOutcome = ExpectedOutcome::McpRejection {
    code: "invalid_input",
    message: "hierarchy path contains an unknown component kind",
};
const INVALID_REOPEN_PATH: ExpectedOutcome = ExpectedOutcome::McpRejection {
    code: "invalid_input",
    message: "invalid path path 'not-a-canonical-path'",
};
const INVALID_REVISION_PATH: ExpectedOutcome = ExpectedOutcome::McpRejection {
    code: "invalid_input",
    message: "a revision path must follow a PISCT entity path",
};
const MALFORMED_IMPORT_FOLDER: ExpectedOutcome = ExpectedOutcome::McpRejection {
    code: "malformed_input",
    message: "bootstrap input 'project_folder' is malformed: expected one direct child of caller plans/",
};
const UNKNOWN_ISSUE: ExpectedOutcome = ExpectedOutcome::McpRejection {
    code: "not_found",
    message: "issue does not exist in the authorized workspace",
};
const UNKNOWN_TOOL_SCHEMA_TEXT: &str = concat!(
    "failed to deserialize parameters: unknown variant `not-a-public-tool`, expected one of ",
    "`coordinator_start`, `coordinator_next`, `coordinator_prompt`, `coordinator_create`, ",
    "`coordinator_reopen`, `coordinator_edit`, `coordinator_publish`, `coordinator_verify`, ",
    "`coordinator_submit`, `coordinator_status`, `coordinator_generate`, `worker_prompt`, ",
    "`worker_verify`, `reviewer_prompt`, `reviewer_verify`, `document_read`, `document_search`, ",
    "`issue_create`, `issue_search`, `issue_read`, `issue_update`, `git_evidence`, ",
    "`commit_validate`, `dashboard_open`, `tool_help`, `admin_correct`, `admin_import`, `admin_purge`"
);
const UNKNOWN_TOOL: ExpectedOutcome = ExpectedOutcome::McpSchemaRejection {
    text: UNKNOWN_TOOL_SCHEMA_TEXT,
};

impl PublicScope {
    const fn materialize(self) -> Scope {
        match self {
            Self::Unscoped => Scope::Unscoped,
            Self::Missing => Scope::Missing,
            Self::Existing => Scope::Existing { assignment: None },
        }
    }
}

const fn public_operation(
    tool: &'static str,
    behavior_variant: &'static str,
    scope: PublicScope,
    lifecycle: LifecycleState,
    actor: ActorRole,
    authority: Authority,
    outcome: ExpectedOutcome,
) -> PublicOperationSpec {
    PublicOperationSpec {
        tool,
        behavior_variant,
        scope,
        lifecycle,
        actor,
        authority,
        outcome,
    }
}

/// An independently authored public-operation universe. It deliberately does
/// not consume transport discovery or `EXPECTED_TOOLS`; drift is detected by
/// comparing those independent sources in the contract test.
pub(super) const PUBLIC_OPERATION_SPECS: [PublicOperationSpec; 28] = [
    public_operation(
        "admin_correct",
        "release-reservation-noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Unscoped,
        ActorRole::Administrator,
        Authority::Administrative,
        INVALID_PATH,
    ),
    public_operation(
        "admin_import",
        "outside-repository-folder",
        PublicScope::Unscoped,
        LifecycleState::Unscoped,
        ActorRole::Administrator,
        Authority::Administrative,
        MALFORMED_IMPORT_FOLDER,
    ),
    public_operation(
        "admin_purge",
        "noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Unscoped,
        ActorRole::Administrator,
        Authority::Administrative,
        INVALID_PATH,
    ),
    public_operation(
        "commit_validate",
        "invalid-message",
        PublicScope::Unscoped,
        LifecycleState::Unscoped,
        ActorRole::Observer,
        Authority::ReadOnly,
        ExpectedOutcome::Success(SuccessKind::InvalidCommitMessage),
    ),
    public_operation(
        "coordinator_create",
        "allocate-noncanonical-parent",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_edit",
        "noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_generate",
        "preview-noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_next",
        "inspect-noncanonical-scope",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_prompt",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_publish",
        "document-revision-noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_reopen",
        "noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Complete,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_REOPEN_PATH,
    ),
    public_operation(
        "coordinator_start",
        "noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_status",
        "registered-workspace",
        PublicScope::Unscoped,
        LifecycleState::Unscoped,
        ActorRole::Coordinator,
        Authority::ReadOnly,
        ExpectedOutcome::Success(SuccessKind::RegisteredWorkspace),
    ),
    public_operation(
        "coordinator_submit",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "coordinator_verify",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "dashboard_open",
        "scoped-loopback-url",
        PublicScope::Existing,
        LifecycleState::Planning,
        ActorRole::Observer,
        Authority::ReadOnly,
        ExpectedOutcome::Success(SuccessKind::ScopedDashboard),
    ),
    public_operation(
        "document_read",
        "noncanonical-revision-path",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Observer,
        Authority::ReadOnly,
        INVALID_REVISION_PATH,
    ),
    public_operation(
        "document_search",
        "noncanonical-draft-scope",
        PublicScope::Existing,
        LifecycleState::Planning,
        ActorRole::Observer,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "git_evidence",
        "noncanonical-path",
        PublicScope::Missing,
        LifecycleState::Unscoped,
        ActorRole::Observer,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "issue_create",
        "noncanonical-scope",
        PublicScope::Missing,
        LifecycleState::Planning,
        ActorRole::Coordinator,
        Authority::Mutating,
        INVALID_PATH,
    ),
    public_operation(
        "issue_read",
        "unknown-issue-id",
        PublicScope::Missing,
        LifecycleState::Unscoped,
        ActorRole::Observer,
        Authority::ReadOnly,
        UNKNOWN_ISSUE,
    ),
    public_operation(
        "issue_search",
        "noncanonical-scope",
        PublicScope::Missing,
        LifecycleState::Unscoped,
        ActorRole::Observer,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "issue_update",
        "unknown-issue-id",
        PublicScope::Missing,
        LifecycleState::Unscoped,
        ActorRole::Coordinator,
        Authority::Mutating,
        UNKNOWN_ISSUE,
    ),
    public_operation(
        "reviewer_prompt",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Review,
        ActorRole::Reviewer,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "reviewer_verify",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Review,
        ActorRole::Reviewer,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "tool_help",
        "unknown-tool-enum-rejected",
        PublicScope::Unscoped,
        LifecycleState::Unscoped,
        ActorRole::Observer,
        Authority::ReadOnly,
        UNKNOWN_TOOL,
    ),
    public_operation(
        "worker_prompt",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Implementation,
        ActorRole::Worker,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
    public_operation(
        "worker_verify",
        "noncanonical-path-guard",
        PublicScope::Missing,
        LifecycleState::Implementation,
        ActorRole::Worker,
        Authority::ReadOnly,
        INVALID_PATH,
    ),
];

fn operation_spec(tool: &str) -> Option<&'static PublicOperationSpec> {
    PUBLIC_OPERATION_SPECS.iter().find(|spec| spec.tool == tool)
}

pub(super) fn public_operation_variant(tool: &str) -> Option<&'static str> {
    operation_spec(tool).map(PublicOperationSpec::behavior_variant)
}

pub(super) fn mcp_help_arguments(tool: &str) -> Option<Value> {
    operation_spec(tool).map(|spec| json!({"tool":spec.tool}))
}

pub(super) fn mcp_behavior_arguments(tool: &str) -> Option<Value> {
    let spec = operation_spec(tool)?;
    behavior_arguments(spec.tool)
}

pub(super) fn classify_mcp_receipt(receipt: &ToolCallWireRecord) -> Option<McpExercise> {
    if !sealed_tool_call(receipt) {
        return None;
    }
    if receipt.tool_name() == "tool_help" {
        if mcp_behavior_arguments("tool_help").as_ref() == Some(receipt.arguments()) {
            return mcp_behavior_exercise("tool_help");
        }
        let target = receipt.arguments().get("tool")?.as_str()?;
        if receipt.arguments().as_object()?.len() != 1
            || mcp_help_arguments(target).as_ref() != Some(receipt.arguments())
        {
            return None;
        }
        return mcp_help_exercise(target);
    }
    if mcp_behavior_arguments(receipt.tool_name()).as_ref() != Some(receipt.arguments()) {
        return None;
    }
    mcp_behavior_exercise(receipt.tool_name())
}

fn sealed_tool_call(receipt: &ToolCallWireRecord) -> bool {
    let request = receipt.raw_request();
    receipt.request_method() == "tools/call"
        && request
            .as_object()
            .is_some_and(|request| request.len() == 4)
        && request
            .get("params")
            .and_then(Value::as_object)
            .is_some_and(|params| params.len() == 3)
        && request.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && request.get("id").and_then(Value::as_u64).is_some()
        && request.get("method").and_then(Value::as_str) == Some("tools/call")
        && request.pointer("/params/name").and_then(Value::as_str) == Some(receipt.tool_name())
        && request.pointer("/params/arguments") == Some(receipt.arguments())
        && request
            .pointer("/params/_meta/io.modelcontextprotocol~1protocolVersion")
            .and_then(Value::as_str)
            == Some("2026-07-28")
        && request
            .pointer("/params/_meta/x-codex-turn-metadata")
            .is_some_and(Value::is_object)
}

pub(super) fn mcp_help_exercise(tool: &str) -> Option<McpExercise> {
    let spec = operation_spec(tool)?;
    Some(McpExercise::new(
        operation_id(spec.tool),
        variant_id("help"),
        Scope::Unscoped,
        LifecycleState::Unscoped,
        Profile::Unprofiled,
        ActorRole::Observer,
        Authority::ReadOnly,
        Freshness::Current,
    ))
}

pub(super) fn mcp_behavior_exercise(tool: &str) -> Option<McpExercise> {
    let spec = operation_spec(tool)?;
    Some(McpExercise::new(
        operation_id(spec.tool),
        variant_id(spec.behavior_variant),
        spec.scope.materialize(),
        spec.lifecycle,
        Profile::Unprofiled,
        spec.actor,
        spec.authority,
        Freshness::Current,
    ))
}

pub(super) fn mcp_public_model() -> CoverageModel {
    let mut surfaces = Vec::with_capacity(PUBLIC_OPERATION_SPECS.len() * 2);
    let mut bindings = Vec::with_capacity(PUBLIC_OPERATION_SPECS.len() * 2);
    let mut rules = Vec::with_capacity(PUBLIC_OPERATION_SPECS.len() * 2);

    for spec in PUBLIC_OPERATION_SPECS {
        let help_surface = surface_id(&format!("mcp-{}-help-v1", spec.tool));
        let help_rule = rule_id(&format!("mcp-{}-help-rule-v1", spec.tool));
        surfaces.push(SurfaceCell::new(
            help_surface.clone(),
            mcp_help_exercise(spec.tool)
                .expect("compiled public operation has a help exercise")
                .key_for_registry(),
        ));
        bindings.push(CoverageBinding::new(help_surface, help_rule.clone()));
        rules.push(RuleDefinition::new(
            help_rule,
            BoundaryProvider::McpStdio,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            oracle_id(&format!("mcp-{}-help-oracle-v1", spec.tool)),
            public_help_oracle,
        ));

        let behavior_surface =
            surface_id(&format!("mcp-{}-{}-v1", spec.tool, spec.behavior_variant));
        let behavior_rule = rule_id(&format!(
            "mcp-{}-{}-rule-v1",
            spec.tool, spec.behavior_variant
        ));
        surfaces.push(SurfaceCell::new(
            behavior_surface.clone(),
            mcp_behavior_exercise(spec.tool)
                .expect("compiled public operation has a behavior exercise")
                .key_for_registry(),
        ));
        bindings.push(CoverageBinding::new(
            behavior_surface,
            behavior_rule.clone(),
        ));
        rules.push(RuleDefinition::new(
            behavior_rule,
            BoundaryProvider::McpStdio,
            match spec.outcome {
                ExpectedOutcome::Success(_) => TerminalOutcome::CompletedSuccess,
                ExpectedOutcome::McpRejection { .. }
                | ExpectedOutcome::McpSchemaRejection { .. } => TerminalOutcome::CompletedRejection,
            },
            StateExpectation::CoordinationProjectionUnchanged,
            oracle_id(&format!(
                "mcp-{}-{}-oracle-v1",
                spec.tool, spec.behavior_variant
            )),
            public_behavior_oracle,
        ));
    }

    build_model(
        "mcp-public-operations",
        "all-mcp-public-help-and-bounded-behaviors",
        surfaces,
        bindings,
        rules,
    )
}

fn public_help_oracle(observation: &super::coverage::CapturedObservation<'_>) -> bool {
    if observation.variant().as_str() != "help"
        || observation.state() != StateExpectation::CoordinationProjectionUnchanged
    {
        return false;
    }
    let tool = observation.operation().as_str();
    if operation_spec(tool).is_none()
        || !exact_raw_tool_call(observation.request(), "tool_help", &json!({"tool":tool}))
    {
        return false;
    }
    exact_compact_help(tool, observation.response())
}

fn public_behavior_oracle(observation: &super::coverage::CapturedObservation<'_>) -> bool {
    let tool = observation.operation().as_str();
    let Some(spec) = operation_spec(tool) else {
        return false;
    };
    if observation.variant().as_str() != spec.behavior_variant
        || observation.state() != StateExpectation::CoordinationProjectionUnchanged
        || !mcp_behavior_arguments(tool)
            .as_ref()
            .is_some_and(|arguments| exact_raw_tool_call(observation.request(), tool, arguments))
    {
        return false;
    }
    match spec.outcome {
        ExpectedOutcome::Success(SuccessKind::InvalidCommitMessage) => {
            invalid_commit_result(observation.response())
        }
        ExpectedOutcome::Success(SuccessKind::RegisteredWorkspace) => {
            registered_workspace_result(observation)
        }
        ExpectedOutcome::Success(SuccessKind::ScopedDashboard) => {
            scoped_dashboard_result(observation)
        }
        ExpectedOutcome::McpRejection { code, message } => {
            exact_mcp_rejection(observation.response(), code, message)
        }
        ExpectedOutcome::McpSchemaRejection { text } => {
            exact_mcp_schema_rejection(observation.response(), text)
        }
    }
}

fn exact_raw_tool_call(request: &Value, tool: &str, arguments: &Value) -> bool {
    request.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && request.get("id").and_then(Value::as_u64).is_some()
        && request.get("method").and_then(Value::as_str) == Some("tools/call")
        && request.pointer("/params/name").and_then(Value::as_str) == Some(tool)
        && request.pointer("/params/arguments") == Some(arguments)
}

fn single_text(response: &Value) -> Option<&str> {
    if response.get("resultType").and_then(Value::as_str) != Some("complete")
        || response.get("isError").and_then(Value::as_bool) != Some(false)
        || response.get("structuredContent").is_some()
    {
        return None;
    }
    let content = response.get("content")?.as_array()?;
    if content.len() != 1
        || content[0].get("type").and_then(Value::as_str) != Some("text")
        || content[0].as_object().is_none_or(|block| block.len() != 2)
    {
        return None;
    }
    content[0].get("text")?.as_str()
}

fn exact_compact_help(target: &str, response: &Value) -> bool {
    single_text(response).is_some_and(|text| validate_compact_help(target, text).is_ok())
}

fn invalid_commit_result(response: &Value) -> bool {
    single_text(response).is_some_and(|text| {
        text == "invalid\nsubject_format 1 \"subject must match type(scope)!: imperative summary with an allowed type and lowercase kebab-case scope\"\n"
    })
}

fn registered_workspace_result(observation: &super::coverage::CapturedObservation<'_>) -> bool {
    let response = observation.response();
    let Some(text) = single_text(response) else {
        return false;
    };
    let Some((summary, project)) = text
        .strip_suffix('\n')
        .and_then(|text| text.split_once('\n'))
    else {
        return false;
    };
    let mut fields = summary.split_whitespace();
    fields.next() == Some("workspace")
        && fields.next() == expected_workspace_key(observation.before_state())
        && fields.next() == Some("registered=true")
        && fields.next() == Some("allocation_cursor=1")
        && fields.next() == Some("projects=1")
        && fields.next().is_none()
        && project == "P01"
}

fn scoped_dashboard_result(observation: &super::coverage::CapturedObservation<'_>) -> bool {
    let response = observation.response();
    if response.get("resultType").and_then(Value::as_str) != Some("complete")
        || response.get("isError").and_then(Value::as_bool) != Some(false)
    {
        return false;
    }
    if !response
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        || response
            .get("structuredContent")
            .and_then(Value::as_object)
            .is_none_or(|structured| structured.len() != 2)
        || response
            .pointer("/structuredContent/dashboard")
            .and_then(Value::as_object)
            .is_none_or(|dashboard| dashboard.len() != 3)
    {
        return false;
    }
    let Some(url) = response
        .pointer("/structuredContent/dashboard/dashboard_url")
        .and_then(Value::as_str)
    else {
        return false;
    };
    let Some(binding) = response
        .pointer("/structuredContent/dashboard/binding")
        .and_then(Value::as_str)
    else {
        return false;
    };
    let Some(port) = binding.strip_prefix("127.0.0.1:") else {
        return false;
    };
    let Some(workspace_digest) = url
        .strip_prefix(&format!(
            "http://{binding}/dashboard?workspace=repo-sha256%3A"
        ))
        .and_then(|remainder| remainder.strip_suffix("&project=P01&path=P01"))
    else {
        return false;
    };
    let expected_workspace_digest = expected_workspace_key(observation.before_state())
        .and_then(|key| key.strip_prefix("repo-sha256:"));
    port.parse::<u16>().is_ok_and(|port| port != 0)
        && workspace_digest_from_projection(observation.before_state()) == expected_workspace_digest
        && Some(workspace_digest) == expected_workspace_digest
        && response
            .pointer("/structuredContent/project_path")
            .and_then(Value::as_str)
            == Some("P01")
        && response
            .pointer("/structuredContent/dashboard/local_only")
            .and_then(Value::as_bool)
            == Some(true)
}

fn expected_workspace_key(projection: &Value) -> Option<&str> {
    projection
        .get("expected_workspace_key")?
        .as_str()
        .filter(|key| valid_repository_digest(key))
}

fn workspace_digest_from_projection(projection: &Value) -> Option<&str> {
    let summary = projection
        .pointer("/workspace/content/0/text")?
        .as_str()?
        .lines()
        .next()?;
    let mut fields = summary.split_whitespace();
    if fields.next() != Some("workspace") {
        return None;
    }
    let digest = fields.next()?.strip_prefix("repo-sha256:")?;
    (valid_hex_digest(digest)
        && fields.next() == Some("registered=true")
        && fields.next() == Some("allocation_cursor=1")
        && fields.next() == Some("projects=1")
        && fields.next().is_none())
    .then_some(digest)
}

fn valid_repository_digest(value: &str) -> bool {
    value
        .strip_prefix("repo-sha256:")
        .is_some_and(valid_hex_digest)
}

fn valid_hex_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn exact_mcp_rejection(response: &Value, code: &str, message: &str) -> bool {
    response.get("isError").and_then(Value::as_bool) == Some(true)
        && response.get("resultType").and_then(Value::as_str) == Some("complete")
        && response
            .pointer("/structuredContent/code")
            .and_then(Value::as_str)
            == Some(code)
        && response
            .pointer("/structuredContent/retryable")
            .and_then(Value::as_bool)
            == Some(false)
        && response
            .pointer("/structuredContent/message")
            .and_then(Value::as_str)
            == Some(message)
}

fn exact_mcp_schema_rejection(response: &Value, expected_text: &str) -> bool {
    response.get("resultType").and_then(Value::as_str) == Some("complete")
        && response.get("isError").and_then(Value::as_bool) == Some(true)
        && response.get("structuredContent").is_none()
        && response
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|content| {
                content.len() == 1
                    && content[0].as_object().is_some_and(|block| block.len() == 2)
                    && content[0].get("type").and_then(Value::as_str) == Some("text")
                    && content[0].get("text").and_then(Value::as_str) == Some(expected_text)
            })
}

fn behavior_arguments(tool: &str) -> Option<Value> {
    let invalid_path = "not-a-canonical-path";
    let digest = "0".repeat(64);
    Some(match tool {
        "admin_correct" => json!({"correction":{"operation":"release_reservation",
            "path":invalid_path,"generation":1,"reason":"generated rejection"}}),
        "admin_import" => {
            json!({"project_folder":"../outside-repository","expected_workspace_cursor":1})
        }
        "admin_purge" => json!({"path":invalid_path}),
        "commit_validate" => json!({"message":"not a commit message"}),
        "coordinator_create" => json!({"operation":"allocate","parent":invalid_path,
            "title":"Rejected child","expected_workspace_cursor":1,"authorization":null}),
        "coordinator_edit" => json!({"path":invalid_path,"expected_generation":0,
            "document_operations":[],"dependency_operations":[]}),
        "coordinator_generate" => json!({"path":invalid_path,"mode":"preview"}),
        "coordinator_next" => json!({"mode":"inspect","scope":invalid_path}),
        "coordinator_prompt" => {
            json!({"mode":"assignment","path":invalid_path,"generation":1,
                "context_digest":digest})
        }
        "coordinator_publish" => json!({"command":{"operation":"document_revision",
            "path":invalid_path,"expected_generation":1}}),
        "coordinator_reopen" => json!({"path":invalid_path,"expected_generation":1,
            "reason":"generated rejection"}),
        "coordinator_start" => json!({"path":invalid_path}),
        "coordinator_status" => json!({"concern":"workspace"}),
        "coordinator_submit" => json!({"path":invalid_path,"generation":1,
            "context_digest":digest,"outcome":{"disposition":"completed"}}),
        "coordinator_verify" | "reviewer_verify" | "worker_verify" => {
            json!({"path":invalid_path,"generation":1,"context_digest":digest})
        }
        "dashboard_open" => json!({"path":"P01"}),
        "document_read" => json!({"selection":{"kind":"outline","source":{
            "kind":"revision","revision_path":invalid_path}},"limit":1}),
        "document_search" => json!({"basis":{"kind":"drafts","scope":invalid_path},
            "scope":"P01","query":{"kind":"literal","value":"objective"},
            "fields":["heading"],"section_kinds":null,"archived":"exclude","limit":1}),
        "git_evidence" => json!({"path":invalid_path,"aggregation":"direct"}),
        "issue_create" => json!({"expected_issue_cursor":0,"rows":[{"path":invalid_path,
            "title":"Rejected issue","body":"Reject invalid scope.","priority":"normal",
            "labels":[],"attributes":{},"references":[]}]}),
        "issue_read" => {
            json!({"issue_id":"018f0000-0000-7000-8000-000000000000","limit":1})
        }
        "issue_search" => json!({"scope":invalid_path,"include_descendants":false,
            "sort":"updated_desc","limit":1}),
        "issue_update" => json!({"expected_issue_cursor":0,"rows":[{
            "issue_id":"018f0000-0000-7000-8000-000000000000","expected_revision":1,
            "actions":[{"action":"comment","body":"Rejected unknown issue"}]}]}),
        "reviewer_prompt" | "worker_prompt" => {
            json!({"path":invalid_path,"generation":1,"context_digest":digest})
        }
        "tool_help" => json!({"tool":"not-a-public-tool"}),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UxObligationSpec {
    surface_id: &'static str,
    provider: BoundaryProvider,
    operation: &'static str,
    variant: &'static str,
    profile: Option<&'static str>,
}

impl UxObligationSpec {
    pub(super) const fn surface_id(&self) -> &'static str {
        self.surface_id
    }

    pub(super) const fn provider(&self) -> BoundaryProvider {
        self.provider
    }

    pub(super) const fn profile(&self) -> Option<&'static str> {
        self.profile
    }
}

const fn ux_obligation(
    surface_id: &'static str,
    provider: BoundaryProvider,
    operation: &'static str,
    variant: &'static str,
    profile: Option<&'static str>,
) -> UxObligationSpec {
    UxObligationSpec {
        surface_id,
        provider,
        operation,
        variant,
        profile,
    }
}

pub(super) const UX_OBLIGATION_SPECS: [UxObligationSpec; 14] = [
    ux_obligation(
        "ux-dashboard-http-live-snapshot-v1",
        BoundaryProvider::DashboardHttp,
        "dashboard-snapshot",
        "live-snapshot",
        None,
    ),
    ux_obligation(
        "ux-dashboard-js-refresh-state-v1",
        BoundaryProvider::DashboardJsNode,
        "dashboard-refresh",
        "refresh-state",
        None,
    ),
    ux_obligation(
        "ux-dashboard-real-browser-refresh-v1",
        BoundaryProvider::RealBrowser,
        "dashboard-refresh",
        "real-browser-refresh",
        None,
    ),
    ux_obligation(
        "ux-installed-codex-plugin-activation-v1",
        BoundaryProvider::InstalledCodex,
        "codex-plugin",
        "plugin-activation",
        None,
    ),
    ux_obligation(
        "ux-installed-codex-dashboard-external-open-v1",
        BoundaryProvider::InstalledCodex,
        "codex-plugin",
        "dashboard-external-open",
        None,
    ),
    ux_obligation(
        "ux-profile-pisct-adjudicator-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-adjudicator"),
    ),
    ux_obligation(
        "ux-profile-pisct-holistic-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-holistic-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-instruction-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-instruction-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-planning-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-planning-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-root-integration-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-root-integration-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-sprawl-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-sprawl-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-sprawl-sub-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-sprawl-sub-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-task-reviewer-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-task-reviewer"),
    ),
    ux_obligation(
        "ux-profile-pisct-worker-dispatch-v1",
        BoundaryProvider::RealAgent,
        "agent-profile-dispatch",
        "exact-profile-dispatch",
        Some("pisct-worker"),
    ),
];

pub(super) fn ux_profile_model() -> CoverageModel {
    let mut surfaces = Vec::with_capacity(UX_OBLIGATION_SPECS.len());
    let mut bindings = Vec::with_capacity(UX_OBLIGATION_SPECS.len());
    let mut rules = Vec::with_capacity(UX_OBLIGATION_SPECS.len());

    for spec in UX_OBLIGATION_SPECS {
        let profile = spec.profile.map_or(Profile::Unprofiled, |profile| {
            Profile::Identified(profile_id(profile))
        });
        let lifecycle = if spec.profile == Some("pisct-worker") {
            LifecycleState::Implementation
        } else if spec.profile == Some("pisct-planning-reviewer") {
            LifecycleState::Planning
        } else if spec.profile.is_some() {
            LifecycleState::Review
        } else {
            LifecycleState::Unscoped
        };
        let scope = if spec.profile.is_some() {
            Scope::Existing {
                assignment: Some(AssignmentState::Active),
            }
        } else {
            Scope::Unscoped
        };
        let actor = if spec.profile == Some("pisct-worker") {
            ActorRole::Worker
        } else if spec.profile.is_some() {
            ActorRole::Reviewer
        } else {
            ActorRole::Observer
        };
        let authority = if spec.profile == Some("pisct-worker") {
            Authority::Mutating
        } else {
            Authority::ReadOnly
        };
        let surface = surface_id(spec.surface_id);
        let rule = rule_id(&format!("{}-rule", spec.surface_id));
        surfaces.push(SurfaceCell::new(
            surface.clone(),
            SurfaceKey::new(
                spec.provider,
                operation_id(spec.operation),
                variant_id(spec.variant),
                scope,
                lifecycle,
                profile,
                actor,
                authority,
                Freshness::Current,
            ),
        ));
        bindings.push(CoverageBinding::new(surface, rule.clone()));
        rules.push(RuleDefinition::new(
            rule,
            spec.provider,
            TerminalOutcome::CompletedSuccess,
            StateExpectation::CoordinationProjectionUnchanged,
            oracle_id(&format!("{}-oracle", spec.surface_id)),
            unavailable_provider_oracle,
        ));
    }

    build_model(
        "pisct-ux-boundaries",
        "all-dashboard-codex-and-agent-boundaries-demonstrated",
        surfaces,
        bindings,
        rules,
    )
}

fn unavailable_provider_oracle(_: &super::coverage::CapturedObservation<'_>) -> bool {
    false
}

fn build_model(
    domain: &str,
    claim: &str,
    surfaces: Vec<SurfaceCell>,
    bindings: Vec<CoverageBinding>,
    rules: Vec<RuleDefinition>,
) -> CoverageModel {
    let inventory = SurfaceInventory::try_new(domain_id(domain), claim_id(claim), surfaces)
        .expect("compiled coverage inventory is valid");
    let bindings = CoverageBindings::try_new(&inventory, bindings)
        .expect("compiled coverage bindings are total and disjoint");
    let rules = RuleBook::try_new(rules).expect("compiled coverage rules are valid");
    CoverageModel::try_new(inventory, bindings, rules)
        .expect("compiled coverage providers and rules agree")
}

fn domain_id(value: &str) -> DomainId {
    DomainId::try_new(value).expect("compiled domain ID is valid")
}

fn claim_id(value: &str) -> ClaimId {
    ClaimId::try_new(value).expect("compiled claim ID is valid")
}

fn surface_id(value: &str) -> SurfaceId {
    SurfaceId::try_new(value).expect("compiled surface ID is valid")
}

fn rule_id(value: &str) -> RuleId {
    RuleId::try_new(value).expect("compiled rule ID is valid")
}

fn oracle_id(value: &str) -> OracleId {
    OracleId::try_new(value).expect("compiled oracle ID is valid")
}

fn operation_id(value: &str) -> OperationId {
    OperationId::try_new(value).expect("compiled operation ID is valid")
}

fn variant_id(value: &str) -> VariantId {
    VariantId::try_new(value).expect("compiled variant ID is valid")
}

fn profile_id(value: &str) -> ProfileId {
    ProfileId::try_new(value).expect("compiled profile ID is valid")
}

trait RegistryExerciseKey {
    fn key_for_registry(&self) -> SurfaceKey;
}

impl RegistryExerciseKey for McpExercise {
    fn key_for_registry(&self) -> SurfaceKey {
        // These values are generated from the same closed specification as the
        // exercise. Reconstructing the key keeps production recording opaque.
        let spec = operation_spec(self.operation().as_str())
            .expect("compiled exercise names a public operation");
        if self.variant().as_str() == "help" {
            SurfaceKey::new(
                BoundaryProvider::McpStdio,
                operation_id(spec.tool),
                variant_id("help"),
                Scope::Unscoped,
                LifecycleState::Unscoped,
                Profile::Unprofiled,
                ActorRole::Observer,
                Authority::ReadOnly,
                Freshness::Current,
            )
        } else {
            SurfaceKey::new(
                BoundaryProvider::McpStdio,
                operation_id(spec.tool),
                variant_id(spec.behavior_variant),
                spec.scope.materialize(),
                spec.lifecycle,
                Profile::Unprofiled,
                spec.actor,
                spec.authority,
                Freshness::Current,
            )
        }
    }
}
