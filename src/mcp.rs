use rmcp::{
    ErrorData, Json, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::IntoCallToolResult, wrapper::Parameters},
    model::{
        CallToolResult, ExtensionCapabilities, Implementation, JsonObject, ListResourcesResult,
        Meta, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResult, Resource,
        ResourceContents, ServerCapabilities, ServerInfo,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::Serialize;
use serde_json::{Value as JsonValue, json};

use crate::commit_message::{
    CommitMessageValidationResult, ValidateCommitMessageRequest, validate_commit_message,
};
use crate::dashboard_launch::{
    DashboardLaunchFailure, LaunchDashboardRequest, launch_dashboard as launch_dashboard_url,
};
use crate::history_import::{
    ApplyRepositoryHistoryImportRequest, ImportIssue, PreviewRepositoryHistoryImportRequest,
    RepositoryHistoryImportPreviewResult, RepositoryHistoryImportResult,
};
use crate::model::{
    AddTaskRequest, AdoptSpecRevisionRequest, CheckInTaskRequest, CheckOutNextTaskRequest,
    CloseCycleRequest, Command, CoordinationRunsRequest, CoordinationRunsResult,
    CreateCoordinationRunRequest, CreateCycleRequest, CreateInitiativeRequest,
    CreateProjectRequest, CreateSequenceRequest, DashboardInfo, EventPayload, GetWorkspacesRequest,
    IssueHandoffRequest, OpenDashboardRequest, PublishCandidateRequest, PublishSpecRevisionRequest,
    PurgeWorkspaceRequest, RebaseCycleRequest, RecordCycleReviewRequest, RecordGitCommitRequest,
    RecordResult, ReopenTaskRequest, ReviewCommitsRequest, ReviewCommitsResult,
    SetCoordinationRunStateRequest, SetEntityArchivedRequest, SetHandoffBlockedRequest,
    SetHandoffStateRequest, SetTaskStateRequest, SupersedeGitCommitRequest, TimelineRequest,
    TimelineResult, UpdateEntityRequest, WorkQueue, WorkQueueRequest, WorkspaceCursor,
    WorkspaceCursorRequest, WorkspacePurgeResult, WorkspacesResult,
};
use crate::read_output::read_response;
use crate::store::StoreError;
use crate::store::TelemetryStore;

pub(crate) const WIDGET_URI: &str = "ui://surgeist/dashboard-launcher.html";
pub(crate) const WIDGET_MIME_TYPE: &str = "text/html;profile=mcp-app";
pub(crate) const WIDGET_HTML: &str = include_str!("../assets/widget.html");
const SERVER_INSTRUCTIONS: &str = concat!(
    "Model autonomous work as project -> initiative -> sequence -> cycle -> task. ",
    "Address every hierarchy object only by its canonical path: P01, P01/I01, ",
    "P01/I01/S01, P01/I01/S01/C01, or P01/I01/S01/C01/T01. Address immutable ",
    "specification revisions by a terminal V segment: P01/V01 or P01/I01/V01. ",
    "Numeric codes determine deterministic order; gaps are valid. Workspace is one ",
    "self-contained storage and concurrency partition; project is the top semantic ",
    "and review scope. Read tools return compact summaries by default; request format ",
    "json only when a required field is absent from the summary. Discover explicit ",
    "workspace IDs with get_workspaces. Choose the smallest sufficient read scope. ",
    "Read get_work_queue before scheduling, dependency, recovery, or review-gate ",
    "decisions; use get_workspace_cursor only for already-decided mechanical write ",
    "sequences. Queue summaries omit Git arrays; JSON queue results contain ",
    "direct_git_commits, while get_review_commits returns recursive_git_commits for ",
    "the requested review scope. Preview a retrospective hierarchy and Git attribution ",
    "manifest with preview_repository_history_import, then apply that exact ",
    "cursor-bound digest atomically with apply_repository_history_import. Validate ",
    "authored commit messages with validate_commit_message before creation and after ",
    "Git readback. Publish immutable specification revisions, bind sequences and cycles ",
    "to an exact revision owned by their initiative or containing project, and ",
    "attribute completed Git commits to the narrowest owning entity with ",
    "record_git_commit. Correct an erroneous current attribution with ",
    "supersede_git_commit; audit history remains immutable while review projections ",
    "expose only its optional replacement. Task completion does not close a cycle; ",
    "appending or reopening work invalidates its current holistic review. Use ",
    "record_cycle_review to record clean or not_clean evidence after active tasks ",
    "complete. Use close_cycle only when a current valid clean review covers the exact ",
    "published commit and the coordinator supplies its publication attestation; closed ",
    "cycles are terminal for execution. Domain failures return structured code, ",
    "message, retryable, and details fields; protocol errors indicate internal failure. ",
    "command_id idempotency is scoped to one workspace. Use coordination runs only for ",
    "explicit cross-project work, with the owner and every participant registered in ",
    "the run workspace. Any project may own a run and no root authority is implied. ",
    "Purge only an entire workspace known to contain no work worth retaining; use ",
    "archive, update, and supersede operations for real work. Before purge, read the ",
    "target queue, then call get_workspace_cursor with format json for its exact ",
    "incarnation and cursor. Purging installed data requires an explicit user ",
    "instruction naming the exact workspace. Confirm with ",
    "purge:<workspace_id>#<workspace_incarnation>@<cursor>. After a result or uncertain ",
    "transport outcome, exact get_workspace_cursor JSON returning unknown_workspace ",
    "proves commit; the same identity and cursor permits retry, the same identity and a ",
    "new cursor requires fresh review, and a different incarnation forbids retrying the ",
    "old request. Never edit Turso directly. Plans and specifications remain the ",
    "semantic authority."
);

#[derive(Debug, Clone, PartialEq, Eq)]
enum ToolSchemaInvariantError {
    UnsupportedReference(String),
    MissingReference(String),
    CyclicReference(String),
    NonObjectRoot,
}

impl std::fmt::Display for ToolSchemaInvariantError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedReference(reference) => {
                write!(formatter, "unsupported schema reference '{reference}'")
            }
            Self::MissingReference(reference) => {
                write!(formatter, "missing schema reference '{reference}'")
            }
            Self::CyclicReference(reference) => {
                write!(formatter, "cyclic schema reference '{reference}'")
            }
            Self::NonObjectRoot => formatter.write_str("expanded schema root is not an object"),
        }
    }
}

pub(crate) fn inline_tool_router_schemas<S>(tool_router: &mut ToolRouter<S>) {
    for route in tool_router.map.values_mut() {
        let name = route.attr.name.clone();
        route.attr.input_schema = inline_schema(route.attr.input_schema.as_ref())
            .unwrap_or_else(|error| panic!("tool '{name}' input schema invariant failed: {error}"))
            .into();
        if let Some(output_schema) = route.attr.output_schema.as_ref() {
            route.attr.output_schema = Some(
                inline_schema(output_schema.as_ref())
                    .unwrap_or_else(|error| {
                        panic!("tool '{name}' output schema invariant failed: {error}")
                    })
                    .into(),
            );
        }
    }
}

pub(crate) fn read_output_schema<T: rmcp::schemars::JsonSchema + 'static>()
-> std::sync::Arc<JsonObject> {
    rmcp::handler::server::tool::schema_for_output::<T>()
        .unwrap_or_else(|error| panic!("read output schema invariant failed: {error}"))
}

fn inline_schema(
    schema: &serde_json::Map<String, JsonValue>,
) -> Result<serde_json::Map<String, JsonValue>, ToolSchemaInvariantError> {
    let root = JsonValue::Object(schema.clone());
    let expanded = expand_schema_value(&root, &root, &mut Vec::new())?;
    expanded
        .as_object()
        .cloned()
        .ok_or(ToolSchemaInvariantError::NonObjectRoot)
}

fn expand_schema_value(
    value: &JsonValue,
    root: &JsonValue,
    active_references: &mut Vec<String>,
) -> Result<JsonValue, ToolSchemaInvariantError> {
    match value {
        JsonValue::Object(object) => {
            if let Some(reference) = object.get("$ref") {
                let reference = reference.as_str().ok_or_else(|| {
                    ToolSchemaInvariantError::UnsupportedReference(reference.to_string())
                })?;
                if !reference.starts_with("#/$defs/") {
                    return Err(ToolSchemaInvariantError::UnsupportedReference(
                        reference.into(),
                    ));
                }
                if active_references.iter().any(|active| active == reference) {
                    return Err(ToolSchemaInvariantError::CyclicReference(reference.into()));
                }
                let target = root
                    .pointer(reference.strip_prefix('#').expect("local reference"))
                    .ok_or_else(|| ToolSchemaInvariantError::MissingReference(reference.into()))?;
                active_references.push(reference.into());
                let mut expanded = expand_schema_value(target, root, active_references)?;
                active_references.pop();

                let siblings = expand_schema_object(object, root, active_references, true)?;
                if siblings.is_empty() {
                    return Ok(expanded);
                }
                if let Some(expanded_object) = expanded.as_object_mut() {
                    expanded_object.extend(siblings);
                    Ok(expanded)
                } else {
                    let mut combined = serde_json::Map::new();
                    combined.insert("allOf".into(), JsonValue::Array(vec![expanded]));
                    combined.extend(siblings);
                    Ok(JsonValue::Object(combined))
                }
            } else {
                expand_schema_object(object, root, active_references, false).map(JsonValue::Object)
            }
        }
        JsonValue::Array(values) => values
            .iter()
            .map(|value| expand_schema_value(value, root, active_references))
            .collect::<Result<Vec<_>, _>>()
            .map(JsonValue::Array),
        _ => Ok(value.clone()),
    }
}

fn expand_schema_object(
    object: &serde_json::Map<String, JsonValue>,
    root: &JsonValue,
    active_references: &mut Vec<String>,
    omit_reference: bool,
) -> Result<serde_json::Map<String, JsonValue>, ToolSchemaInvariantError> {
    object
        .iter()
        .filter(|(key, _)| key.as_str() != "$defs" && (!omit_reference || key.as_str() != "$ref"))
        .map(|(key, value)| {
            expand_schema_value(value, root, active_references)
                .map(|expanded| (key.clone(), expanded))
        })
        .collect()
}

#[derive(Debug, Serialize)]
struct ToolFailure {
    code: &'static str,
    message: String,
    retryable: bool,
    details: JsonValue,
}

#[derive(Debug)]
enum ToolHandlerError {
    Domain(ToolFailure),
    Protocol(ErrorData),
}

impl IntoCallToolResult for ToolHandlerError {
    fn into_call_tool_result(self) -> Result<CallToolResult, ErrorData> {
        match self {
            Self::Domain(failure) => serde_json::to_value(failure)
                .map(CallToolResult::structured_error)
                .map_err(|error| {
                    ErrorData::internal_error(
                        format!("failed to serialize a tool failure: {error}"),
                        None,
                    )
                }),
            Self::Protocol(error) => Err(error),
        }
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the owned error signature allows direct use as a map_err callback"
)]
fn invalid_input(error: impl ToString) -> ToolHandlerError {
    ToolHandlerError::Domain(ToolFailure {
        code: "invalid_input",
        message: error.to_string(),
        retryable: false,
        details: json!({}),
    })
}

#[derive(Debug, Clone)]
pub struct TelemetryService {
    store: TelemetryStore,
    dashboard: DashboardInfo,
    tool_router: ToolRouter<Self>,
}

#[tool_router(router = tool_router)]
impl TelemetryService {
    #[must_use]
    pub fn new(store: TelemetryStore, dashboard: DashboardInfo) -> Self {
        let mut tool_router = Self::tool_router();
        inline_tool_router_schemas(&mut tool_router);
        if let Some(route) = tool_router.map.get_mut("open_dashboard") {
            let mut meta = Meta::new();
            meta.0
                .insert("ui".into(), json!({ "resourceUri": WIDGET_URI }));
            meta.0
                .insert("openai/outputTemplate".into(), json!(WIDGET_URI));
            route.attr.meta = Some(meta);
        }
        if let Some(route) = tool_router.map.get_mut("launch_dashboard") {
            let mut schema = route.attr.input_schema.as_ref().clone();
            schema.entry("properties").or_insert_with(|| json!({}));
            route.attr.input_schema = schema.into();
        }
        Self {
            store,
            dashboard,
            tool_router,
        }
    }

    #[tool(
        name = "validate_commit_message",
        description = "Validate an authored Surgeist commit message without reading Git or coordination state. Returns a compact summary by default; use format json only for the complete typed validation result.",
        output_schema = read_output_schema::<CommitMessageValidationResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn validate_commit_message(
        &self,
        Parameters(request): Parameters<ValidateCommitMessageRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let result = validate_commit_message(&request.message);
        read_response(request.format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "create_project",
        description = "Register an autonomous project and its repository as the top semantic and review scope; a repository is unique within a workspace and may be registered independently in another workspace.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn create_project(
        &self,
        Parameters(request): Parameters<CreateProjectRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "create_initiative",
        description = "Create an initiative at a canonical path such as P01/I01; the numeric code determines its deterministic order.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn create_initiative(
        &self,
        Parameters(request): Parameters<CreateInitiativeRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "publish_spec_revision",
        description = "Publish an immutable project or initiative specification revision and its local artifact reference.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn publish_spec_revision(
        &self,
        Parameters(request): Parameters<PublishSpecRevisionRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "preview_repository_history_import",
        description = "Resolve and validate a complete repository-history manifest without writing state. Returns the compact summary decision plan by default; use format json only when the complete typed preview is required.",
        output_schema = read_output_schema::<RepositoryHistoryImportPreviewResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn preview_repository_history_import(
        &self,
        Parameters(request): Parameters<PreviewRepositoryHistoryImportRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize().map_err(invalid_input)?;
        let preview = self
            .store
            .preview_repository_history_import(&request)
            .await
            .map_err(store_error)?;
        if !preview.applicable {
            return Err(repository_history_import_rejected(&preview.issues));
        }
        let Some(preview_digest) = preview.preview_digest else {
            return Err(ToolHandlerError::Protocol(ErrorData::internal_error(
                "applicable repository history preview omitted its digest",
                None,
            )));
        };
        let Some(plan) = preview.plan else {
            return Err(ToolHandlerError::Protocol(ErrorData::internal_error(
                "applicable repository history preview omitted its plan",
                None,
            )));
        };
        let result = RepositoryHistoryImportPreviewResult {
            workspace_id: preview.workspace_id,
            based_on_workspace_sequence: preview.based_on_workspace_sequence,
            preview_digest,
            plan,
            effects: preview.effects,
        };
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "apply_repository_history_import",
        description = "Atomically apply an exactly previewed repository-history manifest as one ledger event and one projection transaction.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn apply_repository_history_import(
        &self,
        Parameters(request): Parameters<ApplyRepositoryHistoryImportRequest>,
    ) -> Result<Json<RepositoryHistoryImportResult>, ToolHandlerError> {
        let command = request.normalize().map_err(invalid_input)?;
        let result = self.store.execute(&command).await.map_err(store_error)?;
        let EventPayload::RepositoryHistoryImported {
            preview_digest,
            import,
            ..
        } = &result.event.payload
        else {
            return Err(ToolHandlerError::Protocol(ErrorData::internal_error(
                "repository history import returned an unexpected event",
                None,
            )));
        };
        Ok(Json(RepositoryHistoryImportResult {
            event: result.event.clone(),
            workspace_sequence: result.workspace_sequence,
            preview_digest: preview_digest.clone(),
            effects: import.effects.clone(),
        }))
    }

    #[tool(
        name = "create_sequence",
        description = "Create an ordered sequence under an initiative and bind it to an exact revision owned by that initiative or its containing project.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn create_sequence(
        &self,
        Parameters(request): Parameters<CreateSequenceRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "create_cycle",
        description = "Create a cycle and optional tasks at canonical paths; every task dependency must name a task path in that same cycle.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn create_cycle(
        &self,
        Parameters(request): Parameters<CreateCycleRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "add_task",
        description = "Add a task at a canonical path and dependencies named by canonical task paths in that same cycle.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn add_task(
        &self,
        Parameters(request): Parameters<AddTaskRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "update_entity",
        description = "Move an entity to an unused canonical path under the same parent, retitle it, or both; the new numeric code determines order and gaps are valid.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn update_entity(
        &self,
        Parameters(request): Parameters<UpdateEntityRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "set_entity_archived",
        description = "Archive or restore a hierarchy entity while retaining its identity and event history.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_entity_archived(
        &self,
        Parameters(request): Parameters<SetEntityArchivedRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "adopt_spec_revision",
        description = "Adopt a revision owned by the sequence's initiative or containing project for future planning without recreating the sequence.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn adopt_spec_revision(
        &self,
        Parameters(request): Parameters<AdoptSpecRevisionRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "rebase_cycle",
        description = "Bind an existing incomplete cycle to another revision owned by its initiative or containing project without recreating the cycle or tasks.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn rebase_cycle(
        &self,
        Parameters(request): Parameters<RebaseCycleRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "reopen_task",
        description = "Reopen one completed task at its canonical path, atomically returning it and every active completed transitive dependent to pending and invalidating the current cycle review.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn reopen_task(
        &self,
        Parameters(request): Parameters<ReopenTaskRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "record_cycle_review",
        description = "Record the current holistic review verdict and immutable artifact evidence for one complete open cycle at its canonical path.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn record_cycle_review(
        &self,
        Parameters(request): Parameters<RecordCycleReviewRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "close_cycle",
        description = "Close one fully completed cycle at its canonical path against its current valid clean review and matching coordinator-supplied publication attestation.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn close_cycle(
        &self,
        Parameters(request): Parameters<CloseCycleRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "check_out_next_task",
        description = "Atomically check out the first eligible pending task in deterministic project hierarchy order, optionally within a canonical project, initiative, sequence, or cycle scope.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn check_out_next_task(
        &self,
        Parameters(request): Parameters<CheckOutNextTaskRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "check_in_task",
        description = "Return a checked-out or blocked task to pending work without discarding its history.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn check_in_task(
        &self,
        Parameters(request): Parameters<CheckInTaskRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "set_task_state",
        description = "Complete or block checked-out work through its modeled transition rules.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_task_state(
        &self,
        Parameters(request): Parameters<SetTaskStateRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "record_git_commit",
        description = "Attribute one full Git commit object ID to a project, initiative, sequence, cycle, or task for scoped review aggregation.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn record_git_commit(
        &self,
        Parameters(request): Parameters<RecordGitCommitRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "supersede_git_commit",
        description = "Retire one current Git attribution and optionally replace it with a corrected SHA and hierarchy target while preserving immutable audit history.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn supersede_git_commit(
        &self,
        Parameters(request): Parameters<SupersedeGitCommitRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "get_review_commits",
        description = "Read current Git attributions for one review target: task scope is direct and parent scopes are recursive through descendants. Returns a compact summary by default; use format json only for the complete typed review result.",
        output_schema = read_output_schema::<ReviewCommitsResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_review_commits(
        &self,
        Parameters(request): Parameters<ReviewCommitsRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize().map_err(invalid_input)?;
        let result = self
            .store
            .review_commits(&request)
            .await
            .map_err(store_error)?;
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "get_work_queue",
        description = "Read the smallest sufficient hierarchy scope for current work, eligibility, blockers, and next-task decisions. Returns a compact summary without direct Git arrays by default; use get_review_commits for recursive Git scope or format json for the complete typed queue.",
        output_schema = read_output_schema::<WorkQueue>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_work_queue(
        &self,
        Parameters(request): Parameters<WorkQueueRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize().map_err(invalid_input)?;
        let result = self.store.work_queue(&request).await.map_err(store_error)?;
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "get_workspaces",
        description = "Discover recently active workspace IDs, cursors, and project paths without loading hierarchy payloads. Returns a compact summary by default; use format json only for the complete typed workspace result.",
        output_schema = read_output_schema::<WorkspacesResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_workspaces(
        &self,
        Parameters(request): Parameters<GetWorkspacesRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize();
        let result = self
            .store
            .workspace_summaries(request.limit())
            .await
            .map(|workspaces| WorkspacesResult { workspaces })
            .map_err(store_error)?;
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "get_workspace_cursor",
        description = "Read one already-decided workspace cursor without loading hierarchy or queue state. Returns a compact summary by default; use format json only for the complete typed cursor.",
        output_schema = read_output_schema::<WorkspaceCursor>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_workspace_cursor(
        &self,
        Parameters(request): Parameters<WorkspaceCursorRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize().map_err(invalid_input)?;
        let result = self
            .store
            .workspace_cursor(request.workspace_id())
            .await
            .map_err(store_error)?;
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "purge_workspace",
        description = "Permanently delete one exact workspace's complete event ledger and projection after an exact confirmation bound to its current incarnation and cursor.",
        output_schema = read_output_schema::<WorkspacePurgeResult>(),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn purge_workspace(
        &self,
        Parameters(request): Parameters<PurgeWorkspaceRequest>,
    ) -> Result<Json<WorkspacePurgeResult>, ToolHandlerError> {
        let request = request.normalize().map_err(invalid_input)?;
        self.store
            .purge_workspace(&request)
            .await
            .map(Json)
            .map_err(store_error)
    }

    #[tool(
        name = "get_timeline",
        description = "Read append-only coordination events in ledger order at the smallest sufficient workspace or subject scope. Returns a compact summary by default; use format json only for the complete typed audit timeline.",
        output_schema = read_output_schema::<TimelineResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_timeline(
        &self,
        Parameters(request): Parameters<TimelineRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize().map_err(invalid_input)?;
        let events = self.store.timeline(&request).await.map_err(store_error)?;
        let result = TimelineResult { events };
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "create_coordination_run",
        description = "Create an optional cross-project coordination run whose owner and every participant are registered in one shared workspace; this shared workspace is the root/intercrate pattern, and no root authority is implied.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn create_coordination_run(
        &self,
        Parameters(request): Parameters<CreateCoordinationRunRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "set_coordination_run_state",
        description = "Activate, block, resume, complete, or supersede a coordination run through explicit transitions.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_coordination_run_state(
        &self,
        Parameters(request): Parameters<SetCoordinationRunStateRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "issue_handoff",
        description = "Issue an ordered, neutral handoff between two participants in an active coordination run.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn issue_handoff(
        &self,
        Parameters(request): Parameters<IssueHandoffRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "publish_candidate",
        description = "Publish an immutable recipient-project commit and report candidate against a handoff.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn publish_candidate(
        &self,
        Parameters(request): Parameters<PublishCandidateRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "set_handoff_state",
        description = "Accept, reject, integrate, or supersede a handoff candidate through explicit transitions.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_handoff_state(
        &self,
        Parameters(request): Parameters<SetHandoffStateRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "set_handoff_blocked",
        description = "Set or clear an orthogonal, reversible handoff blocker while retaining the handoff's lifecycle state.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn set_handoff_blocked(
        &self,
        Parameters(request): Parameters<SetHandoffBlockedRequest>,
    ) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.record(request.normalize().map_err(invalid_input)?)
            .await
    }

    #[tool(
        name = "get_coordination_runs",
        description = "Read cross-project runs, participants, handoffs, blockers, and candidates at the smallest sufficient scope. Returns a compact summary by default; use format json only for the complete typed run result.",
        output_schema = read_output_schema::<CoordinationRunsResult>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_coordination_runs(
        &self,
        Parameters(request): Parameters<CoordinationRunsRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        let format = request.format;
        let request = request.normalize().map_err(invalid_input)?;
        let result = self
            .store
            .coordination_runs(&request)
            .await
            .map_err(store_error)?;
        read_response(format, &result).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "open_dashboard",
        description = "Return and present the local read-only dashboard URL without launching it. Returns a compact summary by default; use format json only for the complete typed dashboard information.",
        output_schema = read_output_schema::<DashboardInfo>(),
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn open_dashboard(
        &self,
        Parameters(request): Parameters<OpenDashboardRequest>,
    ) -> Result<CallToolResult, ToolHandlerError> {
        read_response(request.format, &self.dashboard).map_err(ToolHandlerError::Protocol)
    }

    #[tool(
        name = "launch_dashboard",
        description = "Open the service-owned local dashboard with the platform URL opener.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn launch_dashboard(
        &self,
        Parameters(_request): Parameters<LaunchDashboardRequest>,
    ) -> Result<String, ToolHandlerError> {
        launch_dashboard_url(&self.dashboard.dashboard_url)
            .await
            .map_err(dashboard_launch_error)
    }

    async fn record(&self, command: Command) -> Result<Json<RecordResult>, ToolHandlerError> {
        self.store
            .execute(&command)
            .await
            .map(Json)
            .map_err(store_error)
    }
}

fn store_error(error: StoreError) -> ToolHandlerError {
    match error {
        error @ (StoreError::RepositoryHistoryImportRejected(_)
        | StoreError::PreviewDigestMismatch { .. }) => import_store_error(error),
        error @ (StoreError::StaleWorkspace { .. }
        | StoreError::WorkspaceIncarnationMismatch { .. }
        | StoreError::UnknownWorkspace(_)
        | StoreError::IdempotencyConflict { .. }
        | StoreError::WriteContention { .. }) => workspace_store_error(error),
        error @ (StoreError::EntityPathNotFound { .. }
        | StoreError::RevisionPathNotFound(_)
        | StoreError::NotFound { .. }
        | StoreError::SpecRevisionNotFound { .. }
        | StoreError::RepositoryMismatch { .. }
        | StoreError::InvalidHierarchyDependency { .. }
        | StoreError::InvalidHierarchyTransition { .. }
        | StoreError::InvalidHierarchyFilter { .. }
        | StoreError::ArchivedHierarchyEntity { .. }
        | StoreError::ArchivedEntity { .. }
        | StoreError::NoReadyTask) => hierarchy_store_error(error),
        error @ (StoreError::DuplicateCode { .. }
        | StoreError::DuplicateOrdinal { .. }
        | StoreError::DuplicateRevision { .. }
        | StoreError::DuplicateRepository(_)) => duplicate_store_error(error),
        error @ (StoreError::CoordinationRunNotFound(_)
        | StoreError::HandoffNotFound(_)
        | StoreError::InvalidTransition(_)
        | StoreError::InvalidFilter(_)) => coordination_store_error(error),
        internal => {
            eprintln!("surgeist-agent internal telemetry failure: {internal}");
            ToolHandlerError::Protocol(ErrorData::internal_error(
                "local telemetry operation failed",
                Some(json!({ "code": "internal_failure" })),
            ))
        }
    }
}

fn import_store_error(error: StoreError) -> ToolHandlerError {
    match error {
        StoreError::RepositoryHistoryImportRejected(issues) => {
            repository_history_import_rejected(&issues)
        }
        StoreError::PreviewDigestMismatch { supplied, resolved } => domain_error(
            "preview_digest_mismatch",
            "repository history preview no longer matches the supplied digest",
            true,
            json!({ "supplied": supplied, "resolved": resolved }),
        ),
        _ => unreachable!("import errors are routed by store_error"),
    }
}

fn workspace_store_error(error: StoreError) -> ToolHandlerError {
    match error {
        StoreError::StaleWorkspace {
            workspace_id,
            expected,
            actual,
        } => domain_error(
            "stale_workspace_cursor",
            format!(
                "workspace '{workspace_id}' changed: expected sequence {expected}, current sequence is {actual}"
            ),
            true,
            json!({
                "workspace_id": workspace_id,
                "expected": expected,
                "actual": actual,
            }),
        ),
        StoreError::UnknownWorkspace(workspace_id) => domain_error(
            "unknown_workspace",
            format!("workspace '{workspace_id}' was not found"),
            false,
            json!({ "workspace_id": workspace_id }),
        ),
        StoreError::WorkspaceIncarnationMismatch {
            workspace_id,
            expected,
            actual,
        } => domain_error(
            "workspace_incarnation_mismatch",
            format!(
                "workspace '{workspace_id}' incarnation changed: expected '{expected}', current incarnation is '{actual}'"
            ),
            false,
            json!({
                "workspace_id": workspace_id,
                "expected": expected,
                "actual": actual,
            }),
        ),
        StoreError::IdempotencyConflict { command_id } => domain_error(
            "idempotency_conflict",
            format!("command_id '{command_id}' was already used for a different command"),
            false,
            json!({ "command_id": command_id }),
        ),
        StoreError::WriteContention { attempts } => domain_error(
            "write_contention",
            format!("local Turso write remained busy after {attempts} attempts"),
            true,
            json!({ "attempts": attempts }),
        ),
        _ => unreachable!("workspace errors are routed by store_error"),
    }
}

fn hierarchy_store_error(error: StoreError) -> ToolHandlerError {
    match error {
        StoreError::EntityPathNotFound { entity_kind, path } => domain_error(
            "entity_path_not_found",
            format!("{} path '{path}' was not found", entity_kind.as_str()),
            false,
            json!({ "entity_kind": entity_kind, "path": path }),
        ),
        StoreError::RevisionPathNotFound(path) => domain_error(
            "revision_path_not_found",
            format!("specification revision path '{path}' was not found"),
            false,
            json!({ "revision_path": path }),
        ),
        StoreError::NotFound { entity_kind, .. } => domain_error(
            "entity_not_found",
            format!("{} was not found in this workspace", entity_kind.as_str()),
            false,
            json!({ "entity_kind": entity_kind }),
        ),
        StoreError::SpecRevisionNotFound { .. } => domain_error(
            "revision_not_found",
            "specification revision was not found for its owner",
            false,
            json!({}),
        ),
        StoreError::RepositoryMismatch { expected, actual } => domain_error(
            "repository_mismatch",
            format!("repository '{actual}' does not match registered repository '{expected}'"),
            false,
            json!({ "expected": expected, "actual": actual }),
        ),
        StoreError::InvalidHierarchyDependency {
            path,
            dependency_path,
            reason,
        } => {
            let message = format!("path '{path}' {reason}");
            domain_error(
                "invalid_dependency",
                message,
                false,
                json!({
                    "path": path,
                    "dependency_path": dependency_path,
                }),
            )
        }
        StoreError::InvalidHierarchyTransition { path, reason } => {
            let message = format!("path '{path}' {reason}");
            domain_error(
                "invalid_transition",
                message,
                false,
                json!({ "path": path }),
            )
        }
        StoreError::InvalidHierarchyFilter { path, reason } => {
            let message = format!("path '{path}' {reason}");
            domain_error("invalid_filter", message, false, json!({ "path": path }))
        }
        StoreError::ArchivedHierarchyEntity { entity_kind, path } => domain_error(
            "archived_entity",
            format!("{} path '{path}' is archived", entity_kind.as_str()),
            false,
            json!({ "entity_kind": entity_kind, "path": path }),
        ),
        StoreError::ArchivedEntity { entity_kind, .. } => domain_error(
            "archived_entity",
            format!("{} is archived", entity_kind.as_str()),
            false,
            json!({ "entity_kind": entity_kind }),
        ),
        StoreError::NoReadyTask => domain_error(
            "no_ready_task",
            "no eligible task is ready to check out",
            true,
            json!({}),
        ),
        _ => unreachable!("hierarchy errors are routed by store_error"),
    }
}

fn duplicate_store_error(error: StoreError) -> ToolHandlerError {
    match error {
        StoreError::DuplicateCode { code, .. } => domain_error(
            "duplicate_path",
            format!("path component '{code}' already exists under its parent"),
            false,
            json!({ "code": code }),
        ),
        StoreError::DuplicateOrdinal { ordinal, .. } => domain_error(
            "duplicate_ordinal",
            format!("ordinal {ordinal} already exists under this parent"),
            false,
            json!({ "ordinal": ordinal }),
        ),
        StoreError::DuplicateRevision { revision, .. } => domain_error(
            "duplicate_revision",
            format!("revision '{revision}' already exists for its owner"),
            false,
            json!({ "revision": revision }),
        ),
        StoreError::DuplicateRepository(repository) => domain_error(
            "duplicate_repository",
            format!("repository '{repository}' is already registered in this workspace"),
            false,
            json!({ "repository": repository }),
        ),
        _ => unreachable!("duplicate errors are routed by store_error"),
    }
}

fn coordination_store_error(error: StoreError) -> ToolHandlerError {
    match error {
        StoreError::CoordinationRunNotFound(run_id) => domain_error(
            "coordination_run_not_found",
            format!("coordination run '{run_id}' was not found"),
            false,
            json!({ "run_id": run_id }),
        ),
        StoreError::HandoffNotFound(handoff_id) => domain_error(
            "handoff_not_found",
            format!("handoff '{handoff_id}' was not found"),
            false,
            json!({ "handoff_id": handoff_id }),
        ),
        StoreError::InvalidTransition(message) => {
            domain_error("invalid_transition", message, false, json!({}))
        }
        StoreError::InvalidFilter(message) => {
            domain_error("invalid_filter", message, false, json!({}))
        }
        _ => unreachable!("coordination errors are routed by store_error"),
    }
}

fn repository_history_import_rejected(issues: &[ImportIssue]) -> ToolHandlerError {
    domain_error(
        "repository_history_import_rejected",
        format!(
            "repository history import was rejected with {} issue(s)",
            issues.len()
        ),
        false,
        json!({ "issues": issues }),
    )
}

fn domain_error(
    code: &'static str,
    message: impl Into<String>,
    retryable: bool,
    details: JsonValue,
) -> ToolHandlerError {
    ToolHandlerError::Domain(ToolFailure {
        code,
        message: message.into(),
        retryable,
        details,
    })
}

fn dashboard_launch_error(failure: DashboardLaunchFailure) -> ToolHandlerError {
    domain_error(
        "dashboard_launch_failed",
        failure.message,
        failure.retryable,
        failure.details,
    )
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TelemetryService {
    fn get_info(&self) -> ServerInfo {
        let mut extensions = ExtensionCapabilities::new();
        extensions.insert(
            "io.modelcontextprotocol/ui".into(),
            rmcp::object!({ "mimeTypes": [WIDGET_MIME_TYPE] }),
        );
        ServerInfo::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_extensions_with(extensions)
                .build(),
        )
        .with_server_info(
            Implementation::new("surgeist-agent", env!("CARGO_PKG_VERSION"))
                .with_title("Surgeist Agent Telemetry")
                .with_description("Local Turso coordination ledger and work projection"),
        )
        .with_instructions(SERVER_INSTRUCTIONS)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resource = Resource::new(WIDGET_URI, "surgeist-dashboard-launcher")
            .with_title("Surgeist telemetry dashboard")
            .with_description("Launches the local read-only coordination dashboard")
            .with_mime_type(WIDGET_MIME_TYPE)
            .with_size(WIDGET_HTML.len().try_into().unwrap_or(u64::MAX))
            .with_meta(Self::widget_meta());
        Ok(ListResourcesResult::with_all_items(vec![resource]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, ErrorData> {
        if request.uri != WIDGET_URI {
            return Err(ErrorData::resource_not_found(
                format!("resource '{}' was not found", request.uri),
                None,
            ));
        }
        let contents = ResourceContents::text(WIDGET_HTML, WIDGET_URI)
            .with_mime_type(WIDGET_MIME_TYPE)
            .with_meta(Self::widget_meta());
        Ok(ReadResourceResult::new(vec![contents]))
    }
}

impl TelemetryService {
    pub(crate) fn widget_meta() -> Meta {
        let mut meta = Meta::new();
        meta.0.insert(
            "ui".into(),
            json!({
                "prefersBorder": true,
                "csp": {
                    "connectDomains": [],
                    "resourceDomains": []
                }
            }),
        );
        meta.0.insert(
            "openai/widgetDescription".into(),
            json!("Opens the local Surgeist telemetry dashboard."),
        );
        meta.0
            .insert("openai/widgetPrefersBorder".into(), json!(true));
        meta.0.insert(
            "openai/widgetCSP".into(),
            json!({
                "connect_domains": [],
                "resource_domains": []
            }),
        );
        meta
    }
}

#[cfg(test)]
mod compact_mcp_tests {
    use rmcp::handler::server::tool::IntoCallToolResult;
    use serde::de::DeserializeOwned;

    use crate::{
        history_import::{
            AuthoredRepositoryHistoryImport, HistoryProjectInput, IMPORT_FORMAT_VERSION,
            ImportAction, PreviewRepositoryHistoryImportRequest,
            RepositoryHistoryImportPreviewResult,
        },
        model::{
            CoordinationRunsRequest, CreateProjectRequest, GetWorkspacesRequest,
            OpenDashboardRequest, ReadFormat, ReviewCommitsRequest, TimelineRequest,
            WorkQueueRequest, WorkspaceCursorRequest, WorkspacesResult,
        },
        read_output::CompactRead,
    };

    use super::*;

    const WORKSPACE: &str = "/compact-mcp";
    const DASHBOARD_URL: &str = "http://127.0.0.1:4242/";

    async fn compact_service() -> TelemetryService {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: DASHBOARD_URL.into(),
                binding: "127.0.0.1:4242".into(),
                local_only: true,
            },
        );
        service
            .create_project(Parameters(CreateProjectRequest {
                command_id: "compact-mcp-project".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Compact MCP".into(),
                repository: "/repos/compact-mcp".into(),
            }))
            .await
            .expect("project");
        service
    }

    fn complete<T: IntoCallToolResult>(value: T) -> CallToolResult {
        value
            .into_call_tool_result()
            .expect("successful read route")
    }

    fn assert_summary(result: &CallToolResult, expected: &str) {
        assert_eq!(result.is_error, Some(false));
        assert!(result.structured_content.is_none());
        assert_eq!(result.content.len(), 1);
        assert_eq!(
            result.content[0].as_text().expect("text block").text,
            expected
        );
    }

    fn assert_json(result: &CallToolResult, expected: JsonValue) {
        assert_eq!(result.is_error, Some(false));
        assert!(result.content.is_empty());
        assert_eq!(result.structured_content, Some(expected));
    }

    fn assert_modes(
        omitted: &CallToolResult,
        summary: &CallToolResult,
        json_result: &CallToolResult,
        expected_text: &str,
        expected_json: JsonValue,
    ) {
        assert_summary(omitted, expected_text);
        assert_eq!(omitted, summary, "omitted format must equal summary");
        assert_summary(summary, expected_text);
        assert_json(json_result, expected_json);
    }

    fn work_queue_request(format: Option<ReadFormat>) -> WorkQueueRequest {
        WorkQueueRequest {
            workspace_id: WORKSPACE.into(),
            scope: Some("P01".into()),
            include_archived: Some(true),
            format,
        }
    }

    fn preview_request(format: Option<ReadFormat>) -> PreviewRepositoryHistoryImportRequest {
        PreviewRepositoryHistoryImportRequest {
            workspace_id: WORKSPACE.into(),
            manifest: AuthoredRepositoryHistoryImport {
                format_version: IMPORT_FORMAT_VERSION,
                projects: vec![HistoryProjectInput {
                    action: ImportAction::Match,
                    current_path: Some("P01".into()),
                    path: "P01".into(),
                    title: "Compact MCP".into(),
                    repository: "/repos/compact-mcp".into(),
                    archived: false,
                    spec_revisions: Vec::new(),
                    initiatives: Vec::new(),
                }],
                git_commits: Vec::new(),
            },
            format,
        }
    }

    async fn expected_preview(service: &TelemetryService) -> RepositoryHistoryImportPreviewResult {
        let preview = service
            .store
            .preview_repository_history_import(
                &preview_request(None)
                    .normalize()
                    .expect("normalized preview"),
            )
            .await
            .expect("preview");
        assert!(preview.applicable, "preview issues: {:?}", preview.issues);
        RepositoryHistoryImportPreviewResult {
            workspace_id: preview.workspace_id,
            based_on_workspace_sequence: preview.based_on_workspace_sequence,
            preview_digest: preview.preview_digest.expect("digest"),
            plan: preview.plan.expect("plan"),
            effects: preview.effects,
        }
    }

    #[tokio::test]
    async fn compact_mcp_validate_commit_message_supports_both_modes() {
        let service = compact_service().await;
        let expected = validate_commit_message("fix(mcp): preserve read shape");
        let invoke = |format| {
            service.validate_commit_message(Parameters(ValidateCommitMessageRequest {
                message: "fix(mcp): preserve read shape".into(),
                format,
            }))
        };
        let omitted = complete(invoke(None).await);
        let summary = complete(invoke(Some(ReadFormat::Summary)).await);
        let json_result = complete(invoke(Some(ReadFormat::Json)).await);
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("validation JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_preview_history_import_supports_both_modes() {
        let service = compact_service().await;
        let expected = expected_preview(&service).await;
        let omitted = complete(
            service
                .preview_repository_history_import(Parameters(preview_request(None)))
                .await,
        );
        let summary = complete(
            service
                .preview_repository_history_import(Parameters(preview_request(Some(
                    ReadFormat::Summary,
                ))))
                .await,
        );
        let json_result = complete(
            service
                .preview_repository_history_import(Parameters(preview_request(Some(
                    ReadFormat::Json,
                ))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("preview JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_review_commits_supports_both_modes() {
        let service = compact_service().await;
        let request = |format| ReviewCommitsRequest {
            workspace_id: WORKSPACE.into(),
            target_path: "P01".into(),
            format,
        };
        let expected = service
            .store
            .review_commits(&request(None).normalize().expect("normalized review"))
            .await
            .expect("review");
        let omitted = complete(service.get_review_commits(Parameters(request(None))).await);
        let summary = complete(
            service
                .get_review_commits(Parameters(request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .get_review_commits(Parameters(request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("review JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_work_queue_supports_both_modes() {
        let service = compact_service().await;
        let expected = service
            .store
            .work_queue(
                &work_queue_request(None)
                    .normalize()
                    .expect("normalized queue"),
            )
            .await
            .expect("queue");
        let omitted = complete(
            service
                .get_work_queue(Parameters(work_queue_request(None)))
                .await,
        );
        let summary = complete(
            service
                .get_work_queue(Parameters(work_queue_request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .get_work_queue(Parameters(work_queue_request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("queue JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_get_workspaces_supports_both_modes() {
        let service = compact_service().await;
        let request = |format| GetWorkspacesRequest {
            limit: Some(20),
            format,
        };
        let expected = WorkspacesResult {
            workspaces: service
                .store
                .workspace_summaries(20)
                .await
                .expect("workspaces"),
        };
        let omitted = complete(service.get_workspaces(Parameters(request(None))).await);
        let summary = complete(
            service
                .get_workspaces(Parameters(request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .get_workspaces(Parameters(request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("workspaces JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_workspace_cursor_supports_both_modes() {
        let service = compact_service().await;
        let request = |format| WorkspaceCursorRequest {
            workspace_id: WORKSPACE.into(),
            format,
        };
        let expected = service
            .store
            .workspace_cursor(WORKSPACE)
            .await
            .expect("cursor");
        let omitted = complete(
            service
                .get_workspace_cursor(Parameters(request(None)))
                .await,
        );
        let summary = complete(
            service
                .get_workspace_cursor(Parameters(request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .get_workspace_cursor(Parameters(request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("cursor JSON"),
        );
    }

    #[tokio::test]
    async fn workspace_cursor_json_exposes_incarnation_without_expanding_summary() {
        let service = compact_service().await;
        let summary = complete(
            service
                .get_workspace_cursor(Parameters(WorkspaceCursorRequest {
                    workspace_id: WORKSPACE.into(),
                    format: Some(ReadFormat::Summary),
                }))
                .await,
        );
        let json_result = complete(
            service
                .get_workspace_cursor(Parameters(WorkspaceCursorRequest {
                    workspace_id: WORKSPACE.into(),
                    format: Some(ReadFormat::Json),
                }))
                .await,
        );
        assert_summary(&summary, "W\t/compact-mcp\t@1\n");
        let incarnation = json_result
            .structured_content
            .as_ref()
            .and_then(|content| content.get("workspace_incarnation"))
            .and_then(JsonValue::as_str)
            .expect("cursor JSON incarnation");
        assert_eq!(
            uuid::Uuid::parse_str(incarnation)
                .expect("UUID incarnation")
                .to_string(),
            incarnation
        );

        let route = service
            .tool_router
            .map
            .get("get_workspace_cursor")
            .expect("cursor route");
        let output = JsonValue::Object(
            route
                .attr
                .output_schema
                .as_ref()
                .expect("cursor output schema")
                .as_ref()
                .clone(),
        );
        assert!(output["properties"].get("workspace_incarnation").is_some());
        assert!(output["required"].as_array().is_some_and(|required| {
            required
                .iter()
                .any(|field| field == "workspace_incarnation")
        }));
        assert!(!output.to_string().contains("\"$ref\""));
    }

    #[tokio::test]
    async fn compact_mcp_timeline_supports_both_modes() {
        let service = compact_service().await;
        let request = |format| TimelineRequest {
            workspace_id: WORKSPACE.into(),
            subject_path: None,
            limit: Some(20),
            format,
        };
        let normalized = request(None).normalize().expect("normalized timeline");
        let expected = TimelineResult {
            events: service.store.timeline(&normalized).await.expect("timeline"),
        };
        let omitted = complete(service.get_timeline(Parameters(request(None))).await);
        let summary = complete(
            service
                .get_timeline(Parameters(request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .get_timeline(Parameters(request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("timeline JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_coordination_runs_supports_both_modes() {
        let service = compact_service().await;
        let request = |format| CoordinationRunsRequest {
            workspace_id: Some(WORKSPACE.into()),
            owner_project_path: None,
            include_terminal: Some(true),
            format,
        };
        let expected = service
            .store
            .coordination_runs(&request(None).normalize().expect("normalized runs"))
            .await
            .expect("runs");
        let omitted = complete(
            service
                .get_coordination_runs(Parameters(request(None)))
                .await,
        );
        let summary = complete(
            service
                .get_coordination_runs(Parameters(request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .get_coordination_runs(Parameters(request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("runs JSON"),
        );
    }

    #[tokio::test]
    async fn compact_mcp_open_dashboard_supports_both_modes() {
        let service = compact_service().await;
        let request = |format| OpenDashboardRequest { format };
        let expected = service.dashboard.clone();
        let omitted = complete(service.open_dashboard(Parameters(request(None))).await);
        let summary = complete(
            service
                .open_dashboard(Parameters(request(Some(ReadFormat::Summary))))
                .await,
        );
        let json_result = complete(
            service
                .open_dashboard(Parameters(request(Some(ReadFormat::Json))))
                .await,
        );
        assert_modes(
            &omitted,
            &summary,
            &json_result,
            &expected.compact_read(),
            serde_json::to_value(expected).expect("dashboard JSON"),
        );
    }

    fn reject_unknown_format<T: DeserializeOwned>(arguments: JsonValue, route: &str) {
        let error = serde_json::from_value::<T>(arguments)
            .err()
            .unwrap_or_else(|| panic!("{route} accepted an unknown format"));
        assert!(
            error.to_string().contains("unknown variant"),
            "{route} returned an unexpected error: {error}"
        );
    }

    #[test]
    fn compact_mcp_unknown_formats_fail_typed_parameter_deserialization() {
        reject_unknown_format::<ValidateCommitMessageRequest>(
            json!({"message": "fix(mcp): reject bad format", "format": "yaml"}),
            "validate_commit_message",
        );
        reject_unknown_format::<PreviewRepositoryHistoryImportRequest>(
            json!({
                "workspace_id": WORKSPACE,
                "manifest": {"format_version": IMPORT_FORMAT_VERSION, "projects": [], "git_commits": []},
                "format": "yaml"
            }),
            "preview_repository_history_import",
        );
        reject_unknown_format::<ReviewCommitsRequest>(
            json!({"workspace_id": WORKSPACE, "target_path": "P01", "format": "yaml"}),
            "get_review_commits",
        );
        reject_unknown_format::<WorkQueueRequest>(
            json!({"workspace_id": WORKSPACE, "format": "yaml"}),
            "get_work_queue",
        );
        reject_unknown_format::<GetWorkspacesRequest>(json!({"format": "yaml"}), "get_workspaces");
        reject_unknown_format::<WorkspaceCursorRequest>(
            json!({"workspace_id": WORKSPACE, "format": "yaml"}),
            "get_workspace_cursor",
        );
        reject_unknown_format::<TimelineRequest>(
            json!({"workspace_id": WORKSPACE, "format": "yaml"}),
            "get_timeline",
        );
        reject_unknown_format::<CoordinationRunsRequest>(
            json!({"workspace_id": WORKSPACE, "format": "yaml"}),
            "get_coordination_runs",
        );
        reject_unknown_format::<OpenDashboardRequest>(json!({"format": "yaml"}), "open_dashboard");
    }

    fn schema_violations(value: &JsonValue, location: &str, output: &mut Vec<String>) {
        match value {
            JsonValue::Object(object) => {
                if object.contains_key("$ref") || object.contains_key("$defs") {
                    output.push(location.into());
                }
                if object.get("type") == Some(&json!("array")) && !object.contains_key("items") {
                    output.push(format!("{location}/items"));
                }
                for (key, nested) in object {
                    schema_violations(nested, &format!("{location}/{key}"), output);
                }
            }
            JsonValue::Array(values) => {
                for (index, nested) in values.iter().enumerate() {
                    schema_violations(nested, &format!("{location}/{index}"), output);
                }
            }
            _ => {}
        }
    }

    fn expected_read_description(name: &str) -> &'static str {
        match name {
            "validate_commit_message" => {
                "Validate an authored Surgeist commit message without reading Git or coordination state. Returns a compact summary by default; use format json only for the complete typed validation result."
            }
            "preview_repository_history_import" => {
                "Resolve and validate a complete repository-history manifest without writing state. Returns the compact summary decision plan by default; use format json only when the complete typed preview is required."
            }
            "get_review_commits" => {
                "Read current Git attributions for one review target: task scope is direct and parent scopes are recursive through descendants. Returns a compact summary by default; use format json only for the complete typed review result."
            }
            "get_work_queue" => {
                "Read the smallest sufficient hierarchy scope for current work, eligibility, blockers, and next-task decisions. Returns a compact summary without direct Git arrays by default; use get_review_commits for recursive Git scope or format json for the complete typed queue."
            }
            "get_workspaces" => {
                "Discover recently active workspace IDs, cursors, and project paths without loading hierarchy payloads. Returns a compact summary by default; use format json only for the complete typed workspace result."
            }
            "get_workspace_cursor" => {
                "Read one already-decided workspace cursor without loading hierarchy or queue state. Returns a compact summary by default; use format json only for the complete typed cursor."
            }
            "get_timeline" => {
                "Read append-only coordination events in ledger order at the smallest sufficient workspace or subject scope. Returns a compact summary by default; use format json only for the complete typed audit timeline."
            }
            "get_coordination_runs" => {
                "Read cross-project runs, participants, handoffs, blockers, and candidates at the smallest sufficient scope. Returns a compact summary by default; use format json only for the complete typed run result."
            }
            "open_dashboard" => {
                "Return and present the local read-only dashboard URL without launching it. Returns a compact summary by default; use format json only for the complete typed dashboard information."
            }
            _ => panic!("unexpected read route {name}"),
        }
    }

    #[tokio::test]
    async fn compact_mcp_read_roster_schemas_descriptions_and_annotations_are_exact() {
        let service = compact_service().await;
        let obsolete_name = ["list", "workspaces"].join("_");
        assert!(!service.tool_router.map.contains_key(obsolete_name.as_str()));
        let expected = [
            ("validate_commit_message", ["valid", "errors"].as_slice()),
            (
                "preview_repository_history_import",
                ["workspace_id", "preview_digest", "plan", "effects"].as_slice(),
            ),
            (
                "get_review_commits",
                ["workspace_id", "recursive_git_commits"].as_slice(),
            ),
            (
                "get_work_queue",
                ["workspace_id", "projects", "direct_git_commits"].as_slice(),
            ),
            ("get_workspaces", ["workspaces"].as_slice()),
            (
                "get_workspace_cursor",
                ["workspace_id", "workspace_incarnation", "as_of_sequence"].as_slice(),
            ),
            ("get_timeline", ["events"].as_slice()),
            (
                "get_coordination_runs",
                ["as_of_sequence", "runs"].as_slice(),
            ),
            (
                "open_dashboard",
                ["dashboard_url", "binding", "local_only"].as_slice(),
            ),
        ];
        for (name, output_fields) in expected {
            let route = service.tool_router.map.get(name).expect("read route");
            let input = JsonValue::Object(route.attr.input_schema.as_ref().clone());
            let input_text = input.to_string();
            assert!(input["properties"].get("format").is_some(), "{name}");
            assert!(input_text.contains("summary") && input_text.contains("json"));
            assert!(
                !input["required"]
                    .as_array()
                    .is_some_and(|required| required.iter().any(|field| field == "format")),
                "{name} requires format"
            );
            let output = JsonValue::Object(
                route
                    .attr
                    .output_schema
                    .as_ref()
                    .expect("JSON output schema")
                    .as_ref()
                    .clone(),
            );
            let mut violations = Vec::new();
            schema_violations(&input, &format!("{name}/input"), &mut violations);
            schema_violations(&output, &format!("{name}/output"), &mut violations);
            assert!(violations.is_empty(), "{violations:?}");
            let properties = output["properties"].as_object().expect("output properties");
            for field in output_fields {
                assert!(
                    properties.contains_key(*field) || output.to_string().contains(field),
                    "{name} output omitted {field}"
                );
            }
            let annotations = route.attr.annotations.as_ref().expect("annotations");
            assert_eq!(annotations.read_only_hint, Some(true), "{name}");
            assert_eq!(annotations.destructive_hint, Some(false), "{name}");
            assert_eq!(annotations.idempotent_hint, Some(true), "{name}");
            assert_eq!(annotations.open_world_hint, Some(false), "{name}");
            let description = route.attr.description.as_deref().expect("description");
            assert_eq!(description, expected_read_description(name), "{name}");
        }
        assert_eq!(
            service.get_info().instructions.as_deref(),
            Some(SERVER_INSTRUCTIONS)
        );
        let dashboard = service
            .tool_router
            .map
            .get("open_dashboard")
            .expect("dashboard");
        let meta = dashboard.attr.meta.as_ref().expect("dashboard metadata");
        assert_eq!(
            meta.0.get("openai/outputTemplate"),
            Some(&json!(WIDGET_URI))
        );
    }

    #[tokio::test]
    async fn dashboard_launch_schema_annotations_and_metadata_are_exact() {
        let service = compact_service().await;
        let route = service
            .tool_router
            .map
            .get("launch_dashboard")
            .expect("launch route");
        let input = JsonValue::Object(route.attr.input_schema.as_ref().clone());
        assert_eq!(input["properties"], json!({}));
        assert_eq!(input["additionalProperties"], json!(false));
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(false));
        assert_eq!(annotations.open_world_hint, Some(false));
        assert!(route.attr.meta.is_none());

        let open_dashboard = service
            .tool_router
            .map
            .get("open_dashboard")
            .expect("open dashboard");
        assert!(open_dashboard.attr.meta.is_some());
        let widget_meta = TelemetryService::widget_meta();
        assert!(
            !JsonValue::Object(widget_meta.0)
                .to_string()
                .contains("redirect")
        );
    }

    #[test]
    fn dashboard_launch_unknown_arguments_are_mcp_invalid_params() {
        let empty = json!({}).as_object().expect("object").clone();
        rmcp::handler::server::tool::parse_json_object::<LaunchDashboardRequest>(empty)
            .expect("empty arguments");
        let arguments = json!({"url": DASHBOARD_URL})
            .as_object()
            .expect("object")
            .clone();
        let failure =
            rmcp::handler::server::tool::parse_json_object::<LaunchDashboardRequest>(arguments)
                .expect_err("unknown argument must fail");
        assert_eq!(failure.code.0, -32602);
        assert!(
            failure.message.contains("unknown field `url`"),
            "{}",
            failure.message
        );
    }

    #[test]
    fn dashboard_launch_failure_is_an_exact_visible_domain_error() {
        let failure = dashboard_launch_error(DashboardLaunchFailure {
            message: "failed to open the local dashboard with the platform URL opener",
            retryable: true,
            details: json!({"dashboard_url": DASHBOARD_URL}),
        })
        .into_call_tool_result()
        .expect("visible failure");
        assert_eq!(failure.is_error, Some(true));
        assert_eq!(
            failure.structured_content,
            Some(json!({
                "code": "dashboard_launch_failed",
                "message": "failed to open the local dashboard with the platform URL opener",
                "retryable": true,
                "details": {"dashboard_url": DASHBOARD_URL},
            }))
        );
    }

    #[tokio::test]
    async fn compact_mcp_read_failures_preserve_structured_contracts() {
        let service = compact_service().await;
        let invalid = |format| WorkQueueRequest {
            workspace_id: WORKSPACE.into(),
            scope: Some("P01/I01/S01/C01/T01".into()),
            include_archived: None,
            format,
        };
        let summary = complete(service.get_work_queue(Parameters(invalid(None))).await);
        let json_result = complete(
            service
                .get_work_queue(Parameters(invalid(Some(ReadFormat::Json))))
                .await,
        );
        assert_eq!(summary, json_result);
        assert_eq!(summary.is_error, Some(true));
        assert_eq!(
            summary.structured_content,
            Some(json!({
                "code": "invalid_input",
                "message": "invalid input: scope must identify a project, initiative, sequence, or cycle",
                "retryable": false,
                "details": {}
            }))
        );
        let missing_cursor = |format| WorkspaceCursorRequest {
            workspace_id: "/missing-compact-mcp".into(),
            format,
        };
        let cursor_summary = complete(
            service
                .get_workspace_cursor(Parameters(missing_cursor(None)))
                .await,
        );
        let cursor_json = complete(
            service
                .get_workspace_cursor(Parameters(missing_cursor(Some(ReadFormat::Json))))
                .await,
        );
        assert_eq!(cursor_summary, cursor_json);
        assert_eq!(
            cursor_summary.structured_content,
            Some(json!({
                "code": "unknown_workspace",
                "message": "workspace '/missing-compact-mcp' was not found",
                "retryable": false,
                "details": {"workspace_id": "/missing-compact-mcp"}
            }))
        );
        let rejected_preview = |format| PreviewRepositoryHistoryImportRequest {
            workspace_id: "/missing-compact-mcp".into(),
            manifest: preview_request(None).manifest,
            format,
        };
        let preview_summary = complete(
            service
                .preview_repository_history_import(Parameters(rejected_preview(None)))
                .await,
        );
        let preview_json = complete(
            service
                .preview_repository_history_import(Parameters(rejected_preview(Some(
                    ReadFormat::Json,
                ))))
                .await,
        );
        assert_eq!(preview_summary, preview_json);
        assert_eq!(
            preview_summary
                .structured_content
                .as_ref()
                .and_then(|failure| failure["code"].as_str()),
            Some("repository_history_import_rejected")
        );
        let protocol = store_error(StoreError::CorruptProjection("private".into()))
            .into_call_tool_result()
            .expect_err("internal failure");
        assert_eq!(protocol.code.0, -32603);
        assert_eq!(protocol.data, Some(json!({"code": "internal_failure"})));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::history_import::{AuthoredRepositoryHistoryImport, IMPORT_FORMAT_VERSION};
    use crate::model::{
        CloseCycleRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
        PublishSpecRevisionRequest, PurgeWorkspaceRequest, RecordCycleReviewRequest,
        ReopenTaskRequest, SetTaskStateRequest, TaskDefinitionInput, TaskTransition,
        WorkspacePurgeResult,
    };

    use super::*;

    fn visible_failure(error: ToolHandlerError) -> serde_json::Value {
        let result = error
            .into_call_tool_result()
            .expect("domain failure must remain a tool result");
        assert_eq!(result.is_error, Some(true));
        result.structured_content.expect("structured failure")
    }

    async fn workspace_purge_service() -> (TelemetryService, WorkspaceCursor) {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        service
            .create_project(Parameters(CreateProjectRequest {
                command_id: "workspace-purge-project".into(),
                workspace_id: "/workspace-purge-mcp".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Purge MCP".into(),
                repository: "/repos/workspace-purge-mcp".into(),
            }))
            .await
            .expect("project");
        let cursor = service
            .store
            .workspace_cursor("/workspace-purge-mcp")
            .await
            .expect("cursor");
        (service, cursor)
    }

    fn workspace_purge_request(
        workspace_id: &str,
        workspace_incarnation: &str,
        expected_workspace_sequence: i64,
    ) -> PurgeWorkspaceRequest {
        PurgeWorkspaceRequest {
            workspace_id: workspace_id.into(),
            workspace_incarnation: workspace_incarnation.into(),
            expected_workspace_sequence,
            confirmation: format!(
                "purge:{workspace_id}#{workspace_incarnation}@{expected_workspace_sequence}"
            ),
        }
    }

    fn assert_workspace_purge_failure(
        error: ToolHandlerError,
        code: &str,
        retryable: bool,
        details: &serde_json::Value,
    ) {
        let failure = visible_failure(error);
        assert_eq!(failure["code"], code);
        assert_eq!(failure["retryable"], retryable);
        assert_eq!(&failure["details"], details);
    }

    fn workspace_purge_error(
        result: Result<Json<WorkspacePurgeResult>, ToolHandlerError>,
        context: &str,
    ) -> ToolHandlerError {
        match result {
            Ok(_) => panic!("{context} was accepted"),
            Err(error) => error,
        }
    }

    fn schema_field_names(schema: &JsonObject, section: &str) -> BTreeSet<String> {
        schema
            .get(section)
            .and_then(serde_json::Value::as_object)
            .map(|fields| fields.keys().cloned().collect())
            .or_else(|| {
                schema
                    .get(section)
                    .and_then(serde_json::Value::as_array)
                    .map(|fields| {
                        fields
                            .iter()
                            .map(|field| field.as_str().expect("field name").to_owned())
                            .collect()
                    })
            })
            .unwrap_or_else(|| panic!("schema omitted {section}"))
    }

    #[tokio::test]
    async fn workspace_purge_schema_and_annotations_are_exact() {
        let (service, _) = workspace_purge_service().await;
        let route = service
            .tool_router
            .map
            .get("purge_workspace")
            .expect("purge route");
        assert_eq!(
            route.attr.description.as_deref(),
            Some(
                "Permanently delete one exact workspace's complete event ledger and projection after an exact confirmation bound to its current incarnation and cursor."
            )
        );
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.destructive_hint, Some(true));
        assert_eq!(annotations.idempotent_hint, Some(false));
        assert_eq!(annotations.open_world_hint, Some(false));
        assert_eq!(
            schema_field_names(route.attr.input_schema.as_ref(), "properties"),
            [
                "confirmation",
                "expected_workspace_sequence",
                "workspace_id",
                "workspace_incarnation",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        );
        assert_eq!(
            schema_field_names(route.attr.input_schema.as_ref(), "required"),
            [
                "confirmation",
                "expected_workspace_sequence",
                "workspace_id",
                "workspace_incarnation",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        );
        let output = route.attr.output_schema.as_ref().expect("output schema");
        assert_eq!(
            schema_field_names(output.as_ref(), "properties"),
            [
                "deleted_events",
                "deleted_projection_rows",
                "purged_through_sequence",
                "workspace_id",
                "workspace_incarnation",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        );
        let schema_text = format!(
            "{}{}",
            serde_json::to_string(route.attr.input_schema.as_ref()).expect("input schema"),
            serde_json::to_string(output.as_ref()).expect("output schema")
        );
        assert!(!schema_text.contains("\"$ref\""));
    }

    #[tokio::test]
    async fn workspace_purge_returns_bounded_deletion_evidence() {
        let (service, cursor) = workspace_purge_service().await;
        let result = service
            .purge_workspace(Parameters(workspace_purge_request(
                &cursor.workspace_id,
                &cursor.workspace_incarnation,
                cursor.as_of_sequence,
            )))
            .await
            .expect("purge");
        assert_eq!(
            result.0,
            WorkspacePurgeResult {
                workspace_id: cursor.workspace_id.clone(),
                workspace_incarnation: cursor.workspace_incarnation.clone(),
                purged_through_sequence: cursor.as_of_sequence,
                deleted_events: 1,
                deleted_projection_rows: 1,
            }
        );
        assert!(matches!(
            service.store.workspace_cursor(&cursor.workspace_id).await,
            Err(StoreError::UnknownWorkspace(workspace_id)) if workspace_id == cursor.workspace_id
        ));
    }

    #[tokio::test]
    async fn workspace_purge_failures_preserve_structured_workspace_contracts() {
        let (service, cursor) = workspace_purge_service().await;
        let mut invalid = workspace_purge_request(
            &cursor.workspace_id,
            &cursor.workspace_incarnation,
            cursor.as_of_sequence,
        );
        invalid.confirmation.push(' ');
        assert_workspace_purge_failure(
            workspace_purge_error(
                service.purge_workspace(Parameters(invalid)).await,
                "invalid confirmation",
            ),
            "invalid_input",
            false,
            &json!({}),
        );

        let missing_incarnation = uuid::Uuid::nil().to_string();
        assert_workspace_purge_failure(
            workspace_purge_error(
                service
                    .purge_workspace(Parameters(workspace_purge_request(
                        "/missing-workspace",
                        &missing_incarnation,
                        1,
                    )))
                    .await,
                "unknown workspace",
            ),
            "unknown_workspace",
            false,
            &json!({ "workspace_id": "/missing-workspace" }),
        );
        assert_workspace_purge_failure(
            workspace_purge_error(
                service
                    .purge_workspace(Parameters(workspace_purge_request(
                        &cursor.workspace_id,
                        &cursor.workspace_incarnation,
                        cursor.as_of_sequence + 1,
                    )))
                    .await,
                "stale cursor",
            ),
            "stale_workspace_cursor",
            true,
            &json!({
                "workspace_id": cursor.workspace_id,
                "expected": cursor.as_of_sequence + 1,
                "actual": cursor.as_of_sequence,
            }),
        );

        let replacement_incarnation = uuid::Uuid::nil().to_string();
        assert_workspace_purge_failure(
            workspace_purge_error(
                service
                    .purge_workspace(Parameters(workspace_purge_request(
                        &cursor.workspace_id,
                        &replacement_incarnation,
                        cursor.as_of_sequence,
                    )))
                    .await,
                "replaced incarnation",
            ),
            "workspace_incarnation_mismatch",
            false,
            &json!({
                "workspace_id": cursor.workspace_id,
                "expected": replacement_incarnation,
                "actual": cursor.workspace_incarnation,
            }),
        );
        assert_workspace_purge_failure(
            store_error(StoreError::WriteContention { attempts: 8 }),
            "write_contention",
            true,
            &json!({ "attempts": 8 }),
        );
        let protocol = store_error(StoreError::CorruptProjection("injected".into()))
            .into_call_tool_result()
            .expect_err("corruption must remain a protocol error");
        assert_eq!(protocol.data, Some(json!({ "code": "internal_failure" })));
    }

    #[tokio::test]
    async fn workspace_purge_roster_has_no_entity_delete_route() {
        let (service, _) = workspace_purge_service().await;
        let purge_routes = service
            .tool_router
            .map
            .keys()
            .filter(|name| name.contains("purge"))
            .map(std::convert::AsRef::as_ref)
            .collect::<Vec<&str>>();
        assert_eq!(purge_routes, ["purge_workspace"]);
        assert!(
            service
                .tool_router
                .map
                .keys()
                .all(|name| !name.contains("delete"))
        );
    }

    fn schema_object_properties(
        object: &serde_json::Map<String, serde_json::Value>,
        output: &mut BTreeSet<String>,
    ) {
        if let Some(serde_json::Value::Object(properties)) = object.get("properties") {
            output.extend(properties.keys().cloned());
        }
        for value in object.values() {
            schema_properties(value, output);
        }
    }

    fn schema_properties(value: &serde_json::Value, output: &mut BTreeSet<String>) {
        match value {
            serde_json::Value::Object(object) => schema_object_properties(object, output),
            serde_json::Value::Array(values) => {
                for value in values {
                    schema_properties(value, output);
                }
            }
            _ => {}
        }
    }

    fn assert_schema_is_fully_inlined(
        value: &serde_json::Value,
        location: &str,
        violations: &mut Vec<String>,
    ) {
        match value {
            serde_json::Value::Object(object) => {
                if object.contains_key("$ref") {
                    violations.push(format!("{location} contains $ref"));
                }
                if object.contains_key("$defs") {
                    violations.push(format!("{location} contains $defs"));
                }
                if object.get("type").and_then(serde_json::Value::as_str) == Some("array")
                    && !object.contains_key("items")
                {
                    violations.push(format!("{location} array omits items"));
                }
                for (key, value) in object {
                    assert_schema_is_fully_inlined(value, &format!("{location}/{key}"), violations);
                }
            }
            serde_json::Value::Array(values) => {
                for (index, value) in values.iter().enumerate() {
                    assert_schema_is_fully_inlined(
                        value,
                        &format!("{location}/{index}"),
                        violations,
                    );
                }
            }
            _ => {}
        }
    }

    fn schema_property<'a>(
        schema: &'a serde_json::Value,
        property: &str,
        location: &str,
    ) -> &'a serde_json::Value {
        schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .and_then(|properties| properties.get(property))
            .unwrap_or_else(|| {
                panic!("{location} did not expose concrete property '{property}': {schema}")
            })
    }

    fn schema_array_items<'a>(
        schema: &'a serde_json::Value,
        location: &str,
    ) -> &'a serde_json::Value {
        schema
            .get("items")
            .unwrap_or_else(|| panic!("{location} did not expose concrete array items: {schema}"))
    }

    fn schema_non_null_variant<'a>(
        schema: &'a serde_json::Value,
        location: &str,
    ) -> &'a serde_json::Value {
        schema
            .get("anyOf")
            .and_then(serde_json::Value::as_array)
            .and_then(|variants| {
                variants.iter().find(|variant| {
                    variant.get("type").and_then(serde_json::Value::as_str) != Some("null")
                })
            })
            .unwrap_or_else(|| {
                panic!("{location} did not expose a concrete non-null variant: {schema}")
            })
    }

    fn assert_schema_enum_contains(schema: &serde_json::Value, expected: &str, location: &str) {
        let values = schema
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("{location} did not expose concrete enum values: {schema}"));
        assert!(
            values.iter().any(|value| value == expected),
            "{location} enum omitted '{expected}': {schema}"
        );
    }

    fn assert_schema_enum_equals(schema: &serde_json::Value, expected: &[&str], location: &str) {
        let values = schema
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .map(|value| {
                        value.as_str().unwrap_or_else(|| {
                            panic!("{location} exposed a non-string enum value: {value}")
                        })
                    })
                    .collect::<BTreeSet<_>>()
            })
            .or_else(|| {
                schema
                    .get("oneOf")
                    .and_then(serde_json::Value::as_array)
                    .map(|variants| {
                        variants
                            .iter()
                            .map(|variant| {
                                variant.get("const").and_then(serde_json::Value::as_str).unwrap_or_else(
                                    || panic!("{location} exposed an enum variant without a string const: {variant}"),
                                )
                            })
                            .collect()
                    })
            })
            .unwrap_or_else(|| panic!("{location} did not expose concrete enum values: {schema}"));
        assert_eq!(
            values,
            expected.iter().copied().collect(),
            "{location} exposed unexpected enum values: {schema}"
        );
    }

    fn schema_tagged_variant<'a>(
        schema: &'a serde_json::Value,
        tag: &str,
        location: &str,
    ) -> &'a serde_json::Value {
        schema
            .get("oneOf")
            .and_then(serde_json::Value::as_array)
            .and_then(|variants| {
                variants.iter().find(|variant| {
                    schema_property(variant, "type", location)
                        .get("const")
                        .and_then(serde_json::Value::as_str)
                        == Some(tag)
                })
            })
            .unwrap_or_else(|| panic!("{location} omitted tagged variant '{tag}': {schema}"))
    }

    fn assert_history_manifest_schema(service: &TelemetryService) {
        let preview = service
            .tool_router
            .map
            .get("preview_repository_history_import")
            .expect("preview route");
        let input = serde_json::Value::Object(preview.attr.input_schema.as_ref().clone());
        let manifest = schema_property(&input, "manifest", "preview input");
        assert_eq!(
            manifest
                .get("description")
                .and_then(serde_json::Value::as_str),
            Some("Complete authored hierarchy and attribution manifest.")
        );
        assert_eq!(
            schema_property(manifest, "format_version", "manifest").get("const"),
            Some(&json!(IMPORT_FORMAT_VERSION))
        );
        assert_eq!(manifest.get("additionalProperties"), Some(&json!(false)));
        let projects = schema_array_items(
            schema_property(manifest, "projects", "manifest"),
            "projects",
        );
        let initiatives = schema_array_items(
            schema_property(projects, "initiatives", "project"),
            "initiatives",
        );
        assert_schema_enum_equals(
            schema_property(projects, "action", "project"),
            &["create", "match", "update"],
            "entity action",
        );
        let revisions = schema_array_items(
            schema_property(initiatives, "spec_revisions", "initiative"),
            "specification revisions",
        );
        assert_schema_enum_equals(
            schema_property(revisions, "action", "specification revision"),
            &["create", "match"],
            "specification revision action",
        );
        let sequences = schema_array_items(
            schema_property(initiatives, "sequences", "initiative"),
            "sequences",
        );
        let cycles = schema_array_items(schema_property(sequences, "cycles", "sequence"), "cycles");
        let tasks = schema_array_items(schema_property(cycles, "tasks", "cycle"), "tasks");
        assert!(schema_property(tasks, "path", "task").is_object());
        assert_schema_enum_contains(
            schema_property(tasks, "state", "task"),
            "completed",
            "task status",
        );
        let git_commit = schema_array_items(
            schema_property(manifest, "git_commits", "manifest"),
            "git_commits",
        );
        assert_schema_enum_equals(
            schema_property(git_commit, "action", "Git attribution"),
            &["create", "match"],
            "Git attribution action",
        );
        let properties = git_commit["properties"]
            .as_object()
            .expect("Git attribution properties");
        assert_eq!(
            properties.keys().cloned().collect::<BTreeSet<_>>(),
            ["action", "commit_sha", "repository", "target_path"]
                .into_iter()
                .map(str::to_owned)
                .collect()
        );
        assert_eq!(git_commit.get("additionalProperties"), Some(&json!(false)));
    }

    fn assert_representative_nested_input_schemas(service: &TelemetryService) {
        let participants = service
            .tool_router
            .map
            .get("create_coordination_run")
            .map(|route| serde_json::Value::Object(route.attr.input_schema.as_ref().clone()))
            .expect("coordination route");
        let participant = schema_array_items(
            schema_property(&participants, "participants", "coordination input"),
            "participants",
        );
        assert!(schema_property(participant, "project_path", "participant").is_object());

        let transition = service
            .tool_router
            .map
            .get("set_task_state")
            .map(|route| serde_json::Value::Object(route.attr.input_schema.as_ref().clone()))
            .expect("task transition route");
        assert_schema_enum_contains(
            schema_property(&transition, "transition", "task transition input"),
            "complete",
            "task transition",
        );

        let supersede = service
            .tool_router
            .map
            .get("supersede_git_commit")
            .map(|route| serde_json::Value::Object(route.attr.input_schema.as_ref().clone()))
            .expect("supersession route");
        let replacement = schema_non_null_variant(
            schema_property(&supersede, "replacement", "supersession input"),
            "replacement",
        );
        assert!(schema_property(replacement, "target_path", "replacement").is_object());
    }

    fn assert_history_import_output_schemas(service: &TelemetryService) {
        let preview = service
            .tool_router
            .map
            .get("preview_repository_history_import")
            .expect("preview route");
        let output = serde_json::Value::Object(
            preview
                .attr
                .output_schema
                .as_ref()
                .expect("preview output schema")
                .as_ref()
                .clone(),
        );
        let plan = schema_property(&output, "plan", "preview output");
        let operations =
            schema_array_items(schema_property(plan, "operations", "plan"), "operations");
        assert!(
            operations
                .get("oneOf")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|variants| !variants.is_empty()),
            "plan operations did not expose concrete variants: {operations}"
        );
        let git_operation = schema_tagged_variant(operations, "git_commit", "plan operations");
        assert!(
            schema_property(git_operation, "git_author_time_ms", "Git plan operation").is_object()
        );
        assert!(
            schema_property(git_operation, "git_committer_time_ms", "Git plan operation")
                .is_object()
        );
        assert!(
            git_operation["properties"]
                .as_object()
                .is_some_and(|properties| !properties.contains_key("source"))
        );
        let effects = schema_property(&output, "effects", "preview output");
        assert!(schema_property(effects, "git_commits_created", "effects").is_object());

        let apply = service
            .tool_router
            .map
            .get("apply_repository_history_import")
            .expect("apply route");
        let apply_output = serde_json::Value::Object(
            apply
                .attr
                .output_schema
                .as_ref()
                .expect("apply output schema")
                .as_ref()
                .clone(),
        );
        let event = schema_property(&apply_output, "event", "apply output");
        assert_schema_enum_contains(
            schema_property(event, "kind", "event"),
            "repository_history_imported",
            "event kind",
        );
    }

    async fn create_cycle_with_task(
        service: &TelemetryService,
        workspace: &str,
        sequence: RecordResult,
    ) -> RecordResult {
        service
            .record(
                CreateCycleRequest {
                    command_id: "cmd-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: sequence.workspace_sequence,
                    path: "P01/I01/S01/C01".into(),
                    title: "Cycle".into(),
                    tasks: vec![TaskDefinitionInput {
                        path: "P01/I01/S01/C01/T01".into(),
                        title: "Task".into(),
                        depends_on: Vec::new(),
                    }],
                }
                .normalize()
                .expect("cycle command"),
            )
            .await
            .expect("cycle")
            .0
    }

    async fn service_with_task(workspace: &str) -> (TelemetryService, String, i64) {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let project = service
            .record(
                CreateProjectRequest {
                    command_id: "cmd-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Project".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project")
            .0;
        let initiative = service
            .record(
                CreateInitiativeRequest {
                    command_id: "cmd-initiative".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project.workspace_sequence,
                    path: "P01/I01".into(),
                    title: "Initiative".into(),
                }
                .normalize()
                .expect("initiative command"),
            )
            .await
            .expect("initiative")
            .0;
        let revision = service
            .record(
                PublishSpecRevisionRequest {
                    command_id: "cmd-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: initiative.workspace_sequence,
                    revision_path: "P01/I01/V01".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: format!("sha256:{}", "a".repeat(64)),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision")
            .0;
        let sequence = service
            .record(
                CreateSequenceRequest {
                    command_id: "cmd-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    path: "P01/I01/S01".into(),
                    spec_revision_path: "P01/I01/V01".into(),
                    title: "Sequence".into(),
                }
                .normalize()
                .expect("sequence command"),
            )
            .await
            .expect("sequence")
            .0;
        let cycle = create_cycle_with_task(&service, workspace, sequence).await;
        let task_path = service
            .store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .ready[0]
            .path
            .clone();
        (service, task_path, cycle.workspace_sequence)
    }

    fn checkout_request(workspace: &str, cursor: i64, command_id: &str) -> CheckOutNextTaskRequest {
        CheckOutNextTaskRequest {
            command_id: command_id.into(),
            workspace_id: workspace.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: cursor,
            scope: None,
        }
    }

    #[tokio::test]
    async fn tool_schemas_are_fully_inlined() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let mut routes = service.tool_router.map.values().collect::<Vec<_>>();
        routes.sort_by(|left, right| left.attr.name.cmp(&right.attr.name));
        let mut violations = Vec::new();
        for route in routes {
            assert_schema_is_fully_inlined(
                &serde_json::Value::Object(route.attr.input_schema.as_ref().clone()),
                &format!("{}/inputSchema", route.attr.name),
                &mut violations,
            );
            if let Some(schema) = route.attr.output_schema.as_ref() {
                assert_schema_is_fully_inlined(
                    &serde_json::Value::Object(schema.as_ref().clone()),
                    &format!("{}/outputSchema", route.attr.name),
                    &mut violations,
                );
            }
        }
        assert!(
            violations.is_empty(),
            "registered tool schemas are not fully inlined:\n{}",
            violations.join("\n")
        );
    }

    async fn empty_service() -> TelemetryService {
        TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        )
    }

    #[tokio::test]
    async fn cycle_lifecycle_tool_roster_is_exact() {
        let service = empty_service().await;
        let actual = service
            .tool_router
            .map
            .keys()
            .map(std::convert::AsRef::as_ref)
            .collect::<BTreeSet<_>>();
        let expected = [
            "add_task",
            "adopt_spec_revision",
            "apply_repository_history_import",
            "check_in_task",
            "check_out_next_task",
            "close_cycle",
            "create_coordination_run",
            "create_cycle",
            "create_initiative",
            "create_project",
            "create_sequence",
            "get_coordination_runs",
            "get_review_commits",
            "get_timeline",
            "get_work_queue",
            "get_workspace_cursor",
            "get_workspaces",
            "issue_handoff",
            "launch_dashboard",
            "open_dashboard",
            "preview_repository_history_import",
            "publish_candidate",
            "publish_spec_revision",
            "purge_workspace",
            "rebase_cycle",
            "record_cycle_review",
            "record_git_commit",
            "reopen_task",
            "set_coordination_run_state",
            "set_entity_archived",
            "set_handoff_blocked",
            "set_handoff_state",
            "set_task_state",
            "supersede_git_commit",
            "update_entity",
            "validate_commit_message",
        ]
        .into_iter()
        .collect::<BTreeSet<_>>();
        assert_eq!(actual, expected);
        for obsolete in ["reopen_cycle", "review_cycle", "complete_cycle"] {
            assert!(!service.tool_router.map.contains_key(obsolete));
        }
    }

    fn assert_lifecycle_tool_schema(
        service: &TelemetryService,
        name: &str,
        properties: &[&str],
        required: &[&str],
    ) {
        let route = service.tool_router.map.get(name).expect("lifecycle route");
        assert_eq!(
            schema_field_names(route.attr.input_schema.as_ref(), "properties"),
            properties.iter().copied().map(str::to_owned).collect(),
            "{name} properties"
        );
        assert_eq!(
            schema_field_names(route.attr.input_schema.as_ref(), "required"),
            required.iter().copied().map(str::to_owned).collect(),
            "{name} required fields"
        );
        let schema = JsonValue::Object(route.attr.input_schema.as_ref().clone());
        assert!(!schema.to_string().contains("\"$ref\""), "{name}");
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false), "{name}");
        assert_eq!(annotations.destructive_hint, Some(false), "{name}");
        assert_eq!(annotations.idempotent_hint, Some(true), "{name}");
        assert_eq!(annotations.open_world_hint, Some(false), "{name}");
    }

    #[tokio::test]
    async fn cycle_lifecycle_tool_schemas_and_annotations_are_exact() {
        let service = empty_service().await;
        assert_lifecycle_tool_schema(
            &service,
            "reopen_task",
            &[
                "actor_workspace_id",
                "command_id",
                "expected_workspace_sequence",
                "reason",
                "task_path",
                "workspace_id",
            ],
            &[
                "command_id",
                "expected_workspace_sequence",
                "reason",
                "task_path",
                "workspace_id",
            ],
        );
        assert_lifecycle_tool_schema(
            &service,
            "record_cycle_review",
            &[
                "actor_workspace_id",
                "artifact_digest",
                "artifact_uri",
                "command_id",
                "cycle_path",
                "expected_workspace_sequence",
                "reviewed_commit_sha",
                "verdict",
                "workspace_id",
            ],
            &[
                "artifact_digest",
                "artifact_uri",
                "command_id",
                "cycle_path",
                "expected_workspace_sequence",
                "reviewed_commit_sha",
                "verdict",
                "workspace_id",
            ],
        );
        assert_lifecycle_tool_schema(
            &service,
            "close_cycle",
            &[
                "actor_workspace_id",
                "command_id",
                "cycle_path",
                "expected_workspace_sequence",
                "publication_attestation_digest",
                "publication_attestation_uri",
                "published_commit_sha",
                "workspace_id",
            ],
            &[
                "command_id",
                "cycle_path",
                "expected_workspace_sequence",
                "publication_attestation_digest",
                "publication_attestation_uri",
                "published_commit_sha",
                "workspace_id",
            ],
        );
        let review = service
            .tool_router
            .map
            .get("record_cycle_review")
            .expect("review route");
        assert_schema_enum_equals(
            schema_property(
                &JsonValue::Object(review.attr.input_schema.as_ref().clone()),
                "verdict",
                "record_cycle_review",
            ),
            &["clean", "not_clean"],
            "holistic review verdict",
        );
    }

    #[tokio::test]
    async fn cycle_lifecycle_descriptions_and_instructions_are_exact() {
        let service = empty_service().await;
        assert_eq!(
            service
                .tool_router
                .map
                .get("reopen_task")
                .and_then(|route| route.attr.description.as_deref()),
            Some(
                "Reopen one completed task at its canonical path, atomically returning it and every active completed transitive dependent to pending and invalidating the current cycle review."
            )
        );
        assert_eq!(
            service
                .tool_router
                .map
                .get("record_cycle_review")
                .and_then(|route| route.attr.description.as_deref()),
            Some(
                "Record the current holistic review verdict and immutable artifact evidence for one complete open cycle at its canonical path."
            )
        );
        assert_eq!(
            service
                .tool_router
                .map
                .get("close_cycle")
                .and_then(|route| route.attr.description.as_deref()),
            Some(
                "Close one fully completed cycle at its canonical path against its current valid clean review and matching coordinator-supplied publication attestation."
            )
        );

        let instructions = service.get_info().instructions.expect("instructions");
        for lifecycle_fact in [
            "completion does not close a cycle",
            "record_cycle_review",
            "close_cycle",
            "publication attestation",
        ] {
            assert!(
                instructions.contains(lifecycle_fact),
                "instructions omitted {lifecycle_fact}"
            );
        }
    }

    #[tokio::test]
    async fn work_queue_schema_exposes_exact_cycle_review_and_closure_shapes() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let route = service
            .tool_router
            .map
            .get("get_work_queue")
            .expect("queue route");
        let output = JsonValue::Object(
            route
                .attr
                .output_schema
                .as_ref()
                .expect("queue output")
                .as_ref()
                .clone(),
        );
        let project = schema_array_items(schema_property(&output, "projects", "queue"), "projects");
        let initiative = schema_array_items(
            schema_property(project, "initiatives", "project"),
            "initiatives",
        );
        let sequence = schema_array_items(
            schema_property(initiative, "sequences", "initiative"),
            "sequences",
        );
        let cycle = schema_array_items(schema_property(sequence, "cycles", "sequence"), "cycles");
        let review = schema_non_null_variant(
            schema_property(cycle, "holistic_review", "cycle"),
            "holistic_review",
        );
        let closure =
            schema_non_null_variant(schema_property(cycle, "closure", "cycle"), "closure");
        assert_eq!(
            review["properties"]
                .as_object()
                .expect("review properties")
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            [
                "artifact_digest",
                "artifact_uri",
                "invalidated_sequence",
                "recorded_sequence",
                "reviewed_commit_sha",
                "valid",
                "verdict",
            ]
            .into_iter()
            .collect()
        );
        assert_schema_enum_equals(
            schema_property(review, "verdict", "cycle review"),
            &["clean", "not_clean"],
            "cycle review verdict",
        );
        assert_eq!(
            closure["properties"]
                .as_object()
                .expect("closure properties")
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            [
                "closed_sequence",
                "publication_attestation_digest",
                "publication_attestation_uri",
                "published_commit_sha",
                "review_sequence",
            ]
            .into_iter()
            .collect()
        );
    }

    #[tokio::test]
    async fn cycle_lifecycle_failures_name_canonical_paths_without_internal_ids() {
        let workspace = "/mcp-cycle-lifecycle-errors";
        let (service, task_path, cursor) = service_with_task(workspace).await;
        let cycle_path = task_path
            .rsplit_once('/')
            .expect("task parent")
            .0
            .to_owned();
        let queue = service
            .store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let internal_cycle_id = &queue.projects[0].initiatives[0].sequences[0].cycles[0].entity_id;

        let Err(reopen) = service
            .reopen_task(Parameters(ReopenTaskRequest {
                command_id: "cmd-reopen-pending".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                task_path: task_path.clone(),
                reason: "Review follow-up".into(),
            }))
            .await
        else {
            panic!("pending task reopened");
        };
        let reopen = visible_failure(reopen);
        assert_eq!(reopen["code"], "invalid_transition");
        assert_eq!(reopen["details"]["path"], task_path);

        let Err(review) = service
            .record_cycle_review(Parameters(RecordCycleReviewRequest {
                command_id: "cmd-review-incomplete".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                cycle_path: cycle_path.clone(),
                verdict: crate::model::HolisticReviewVerdict::Clean,
                reviewed_commit_sha: "a".repeat(40),
                artifact_uri: "artifact://review".into(),
                artifact_digest: format!("sha256:{}", "b".repeat(64)),
            }))
            .await
        else {
            panic!("incomplete cycle reviewed");
        };
        let review = visible_failure(review);
        assert_eq!(review["code"], "invalid_transition");
        assert_eq!(review["details"]["path"], cycle_path);

        let Err(closure) = service
            .close_cycle(Parameters(CloseCycleRequest {
                command_id: "cmd-close-incomplete".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                cycle_path: cycle_path.clone(),
                published_commit_sha: "a".repeat(40),
                publication_attestation_uri: "artifact://publication".into(),
                publication_attestation_digest: format!("sha256:{}", "c".repeat(64)),
            }))
            .await
        else {
            panic!("incomplete cycle closed");
        };
        let closure = visible_failure(closure);
        assert_eq!(closure["code"], "invalid_transition");
        assert_eq!(closure["details"]["path"], cycle_path);
        assert!(
            !format!("{reopen}{review}{closure}").contains(internal_cycle_id),
            "lifecycle failure leaked an internal cycle ID"
        );
    }

    #[tokio::test]
    async fn history_import_schema_exposes_nested_manifest_types() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );

        assert_history_manifest_schema(&service);
        assert_representative_nested_input_schemas(&service);
        assert_history_import_output_schemas(&service);
    }

    #[tokio::test]
    async fn history_import_revision_schema_exposes_only_create_or_match() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let preview = service
            .tool_router
            .map
            .get("preview_repository_history_import")
            .expect("preview route");
        let input = serde_json::Value::Object(preview.attr.input_schema.as_ref().clone());
        let manifest = schema_property(&input, "manifest", "preview input");
        let project = schema_array_items(
            schema_property(manifest, "projects", "manifest"),
            "projects",
        );
        let initiative = schema_array_items(
            schema_property(project, "initiatives", "project"),
            "initiatives",
        );
        let revision = schema_array_items(
            schema_property(initiative, "spec_revisions", "initiative"),
            "specification revisions",
        );

        assert_schema_enum_equals(
            schema_property(revision, "action", "specification revision"),
            &["create", "match"],
            "specification revision action",
        );
    }

    #[tokio::test]
    async fn history_import_git_schema_exposes_only_create_or_match() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let preview = service
            .tool_router
            .map
            .get("preview_repository_history_import")
            .expect("preview route");
        let input = serde_json::Value::Object(preview.attr.input_schema.as_ref().clone());
        let manifest = schema_property(&input, "manifest", "preview input");
        let git_commit = schema_array_items(
            schema_property(manifest, "git_commits", "manifest"),
            "git_commits",
        );

        assert_schema_enum_equals(
            schema_property(git_commit, "action", "Git attribution"),
            &["create", "match"],
            "Git attribution action",
        );
    }

    #[test]
    fn schema_expansion_rejects_unresolvable_references() {
        let external = json!({
            "type": "object",
            "properties": {
                "value": { "$ref": "https://example.com/schema.json" }
            }
        });
        assert_eq!(
            inline_schema(external.as_object().expect("external schema")),
            Err(ToolSchemaInvariantError::UnsupportedReference(
                "https://example.com/schema.json".into()
            ))
        );

        let missing = json!({
            "type": "object",
            "properties": {
                "value": { "$ref": "#/$defs/Missing" }
            }
        });
        assert_eq!(
            inline_schema(missing.as_object().expect("missing schema")),
            Err(ToolSchemaInvariantError::MissingReference(
                "#/$defs/Missing".into()
            ))
        );

        let cyclic = json!({
            "$defs": {
                "First": { "$ref": "#/$defs/Second" },
                "Second": { "$ref": "#/$defs/First" }
            },
            "type": "object",
            "properties": {
                "value": { "$ref": "#/$defs/First" }
            }
        });
        assert_eq!(
            inline_schema(cyclic.as_object().expect("cyclic schema")),
            Err(ToolSchemaInvariantError::CyclicReference(
                "#/$defs/First".into()
            ))
        );
    }

    #[tokio::test]
    async fn checkout_semantics_mcp_routes_expose_only_canonical_contract() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );

        let checkout = service
            .tool_router
            .map
            .get("check_out_next_task")
            .expect("check_out_next_task route");
        let schema = checkout.attr.input_schema.as_ref();
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("checkout properties");
        assert!(properties.contains_key("actor_workspace_id"));
        assert!(!properties.contains_key("actor_id"));
        assert!(!properties.contains_key("lease_seconds"));
        let required = schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("required checkout fields");
        assert!(!required.iter().any(|field| field == "actor_workspace_id"));

        let checkin = service
            .tool_router
            .map
            .get("check_in_task")
            .expect("check_in_task route");
        let annotations = checkin.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        let queue = service
            .tool_router
            .map
            .get("get_work_queue")
            .expect("get_work_queue route");
        let queue_output =
            serde_json::to_string(&queue.attr.output_schema).expect("queue output schema");
        assert!(queue_output.contains("checked_out_by_workspace_id"));
        assert_eq!(
            checkout.attr.description.as_deref(),
            Some(
                "Atomically check out the first eligible pending task in deterministic project hierarchy order, optionally within a canonical project, initiative, sequence, or cycle scope."
            )
        );
        assert_eq!(
            checkin.attr.description.as_deref(),
            Some(
                "Return a checked-out or blocked task to pending work without discarding its history."
            )
        );

        let supersede = service
            .tool_router
            .map
            .get("supersede_git_commit")
            .expect("supersede_git_commit route");
        let annotations = supersede.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        let properties = supersede
            .attr
            .input_schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("supersession properties");
        assert!(properties.contains_key("replacement"));
        assert!(properties.contains_key("reason"));

        assert!(!service.tool_router.map.contains_key("claim_next_task"));
        assert!(!service.tool_router.map.contains_key("recover_task"));
        let removed_reservation = ["check", "in", "next", "task"].join("_");
        let removed_release = ["check", "out", "task"].join("_");
        let removed_domain = ["checked", "in", "by", "workspace", "id"].join("_");
        assert!(!queue_output.contains(&removed_domain));
        assert!(
            !service
                .tool_router
                .map
                .contains_key(removed_reservation.as_str())
        );
        assert!(
            !service
                .tool_router
                .map
                .contains_key(removed_release.as_str())
        );
    }

    #[tokio::test]
    async fn commit_message_validation_is_read_only_and_returns_typed_errors() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let route = service
            .tool_router
            .map
            .get("validate_commit_message")
            .expect("validate_commit_message route");
        let annotations = route.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(true));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(false));
        let properties = route
            .attr
            .input_schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("validation properties");
        assert_eq!(properties.len(), 2);
        assert!(properties.contains_key("message"));
        assert!(properties.contains_key("format"));
        let required = route
            .attr
            .input_schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("required validation fields");
        assert_eq!(required, &[serde_json::Value::String("message".into())]);

        let invalid = validate_commit_message("feat(api)!: remove legacy parser");
        assert!(!invalid.valid);
        assert!(invalid.errors.iter().any(|error| {
            error.code == crate::commit_message::CommitMessageViolationCode::BreakingChangeMismatch
        }));
    }

    #[tokio::test]
    async fn history_import_and_workspace_routes_expose_precise_annotations() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );

        let preview = service
            .tool_router
            .map
            .get("preview_repository_history_import")
            .expect("preview route");
        let annotations = preview.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(true));
        assert_eq!(annotations.destructive_hint, Some(false));
        let schema_text =
            serde_json::to_string(preview.attr.input_schema.as_ref()).expect("serialize schema");
        for value in [
            "create",
            "match",
            "update",
            "current_path",
            "path",
            "revision_path",
        ] {
            assert!(schema_text.contains(value), "schema omitted {value}");
        }
        let output = preview
            .attr
            .output_schema
            .as_ref()
            .expect("preview output schema");
        let properties = output
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("preview output properties");
        assert!(!properties.contains_key("applicable"));
        assert!(!properties.contains_key("issues"));
        let required = output
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("required preview output fields");
        for field in ["preview_digest", "plan"] {
            assert!(
                required.contains(&serde_json::Value::String(field.into())),
                "preview output did not require {field}"
            );
        }

        let apply = service
            .tool_router
            .map
            .get("apply_repository_history_import")
            .expect("apply route");
        let annotations = apply.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.destructive_hint, Some(true));
        assert_eq!(annotations.idempotent_hint, Some(true));

        for name in ["get_workspaces", "get_workspace_cursor"] {
            let route = service.tool_router.map.get(name).expect("workspace route");
            let annotations = route.attr.annotations.as_ref().expect("annotations");
            assert_eq!(annotations.read_only_hint, Some(true));
            assert_eq!(annotations.destructive_hint, Some(false));
        }
    }

    #[tokio::test]
    async fn domain_failures_are_visible_structured_tool_results() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let route = service
            .tool_router
            .map
            .get("create_project")
            .expect("create_project route");
        assert!(route.attr.output_schema.is_some());

        let Err(invalid) = service
            .create_project(Parameters(CreateProjectRequest {
                command_id: "cmd-invalid-path".into(),
                workspace_id: "/mcp-errors".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P1".into(),
                title: "Invalid".into(),
                repository: "/mcp-errors".into(),
            }))
            .await
        else {
            panic!("invalid path was accepted");
        };
        let invalid = visible_failure(invalid);
        assert_eq!(invalid["code"], "invalid_input");
        assert_eq!(invalid["retryable"], false);

        service
            .create_project(Parameters(CreateProjectRequest {
                command_id: "cmd-project".into(),
                workspace_id: "/mcp-errors".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Project".into(),
                repository: "/mcp-errors".into(),
            }))
            .await
            .expect("project");
        let Err(stale) = service
            .create_project(Parameters(CreateProjectRequest {
                command_id: "cmd-stale".into(),
                workspace_id: "/mcp-errors".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P02".into(),
                title: "Stale".into(),
                repository: "/mcp-errors-two".into(),
            }))
            .await
        else {
            panic!("stale cursor was accepted");
        };
        let stale = visible_failure(stale);
        assert_eq!(stale["code"], "stale_workspace_cursor");
        assert_eq!(stale["retryable"], true);
        assert_eq!(stale["details"]["actual"], 1);

        let Err(preview) = service
            .preview_repository_history_import(Parameters(PreviewRepositoryHistoryImportRequest {
                workspace_id: "/missing-import-workspace".into(),
                format: None,
                manifest: AuthoredRepositoryHistoryImport {
                    format_version: IMPORT_FORMAT_VERSION,
                    projects: Vec::new(),
                    git_commits: Vec::new(),
                },
            }))
            .await
        else {
            panic!("rejected preview was returned as success");
        };
        let preview = visible_failure(preview);
        assert_eq!(preview["code"], "repository_history_import_rejected");
        assert_eq!(preview["retryable"], false);
        assert_eq!(preview["details"]["issues"][0]["code"], "unknown_workspace");

        let protocol = store_error(StoreError::CorruptProjection("injected".into()))
            .into_call_tool_result()
            .expect_err("corruption must remain a protocol error");
        let protocol = serde_json::to_value(protocol).expect("serialize protocol error");
        assert_eq!(protocol["data"]["code"], "internal_failure");
        assert!(
            !protocol.to_string().contains("injected"),
            "protocol failure exposed an internal diagnostic"
        );
    }

    #[tokio::test]
    async fn hierarchy_failures_report_paths_without_internal_ids() {
        let workspace = "/mcp-path-error";
        let (service, task_path, cursor) = service_with_task(workspace).await;
        let task_queue = service
            .store
            .work_queue_for_workspace(workspace)
            .await
            .expect("task queue");
        let task_id = task_queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0]
            .entity_id
            .clone();
        let Err(transition) = service
            .check_in_task(Parameters(CheckInTaskRequest {
                command_id: "cmd-pending-check-out".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                task_path: task_path.clone(),
                note: None,
            }))
            .await
        else {
            panic!("pending task was checked out");
        };
        let transition = visible_failure(transition);
        assert_eq!(transition["code"], "invalid_transition");
        assert_eq!(transition["details"]["path"], task_path);
        assert!(
            transition["message"]
                .as_str()
                .expect("transition message")
                .contains(&task_path)
        );
        assert!(
            !serde_json::to_string(&transition)
                .expect("serialize transition")
                .contains(&task_id),
            "visible hierarchy failure leaked its internal entity ID"
        );
    }

    #[tokio::test]
    async fn mcp_schemas_expose_only_paths_for_hierarchy_references() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );
        let forbidden = [
            "entity_id",
            "project_id",
            "initiative_id",
            "sequence_id",
            "cycle_id",
            "task_id",
            "spec_revision_id",
            "owner_id",
            "owner_project_id",
            "issuer_project_id",
            "recipient_project_id",
            "attributed_entity_id",
            "depends_on_task_ids",
            "subject_id",
            "payload",
            "selector",
        ];
        for route in service.tool_router.map.values() {
            let mut properties = BTreeSet::new();
            schema_object_properties(route.attr.input_schema.as_ref(), &mut properties);
            if let Some(schema) = route.attr.output_schema.as_ref() {
                schema_object_properties(schema.as_ref(), &mut properties);
            }
            for field in forbidden {
                assert!(
                    !properties.contains(field),
                    "tool '{}' exposes hierarchy UUID field '{field}'",
                    route.attr.name
                );
            }
        }
    }

    #[tokio::test]
    async fn checkout_semantics_checkout_replays_identically_after_completion() {
        let workspace = "/mcp-check-in-complete";
        let (service, task_path, cursor) = service_with_task(workspace).await;
        let request = checkout_request(workspace, cursor, "cmd-check-in-replay-complete");
        let first = service
            .check_out_next_task(Parameters(request.clone()))
            .await
            .expect("check in");
        service
            .set_task_state(Parameters(SetTaskStateRequest {
                command_id: "cmd-complete".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.0.workspace_sequence,
                task_path,
                transition: TaskTransition::Complete,
                note: None,
            }))
            .await
            .expect("complete");

        let replay = service
            .check_out_next_task(Parameters(request))
            .await
            .expect("replay check-in after completion");
        assert_eq!(first.0, replay.0);
    }

    #[tokio::test]
    async fn checkout_semantics_checkout_replays_identically_after_checkin() {
        let workspace = "/mcp-check-out";
        let (service, task_path, cursor) = service_with_task(workspace).await;
        let request = checkout_request(workspace, cursor, "cmd-check-in-replay-check-out");
        let first = service
            .check_out_next_task(Parameters(request.clone()))
            .await
            .expect("check in");
        service
            .check_in_task(Parameters(CheckInTaskRequest {
                command_id: "cmd-check-out".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.0.workspace_sequence,
                task_path,
                note: None,
            }))
            .await
            .expect("check out");

        let replay = service
            .check_out_next_task(Parameters(request))
            .await
            .expect("replay check-in after check-out");
        assert_eq!(first.0, replay.0);
    }

    #[tokio::test]
    async fn checkout_semantics_checkout_records_actor_workspace() {
        let workspace = "/mcp-target";
        let (service, _, cursor) = service_with_task(workspace).await;
        let mut request = checkout_request(workspace, cursor, "cmd-cross-domain-check-in");
        request.actor_workspace_id = Some("/mcp-source".into());

        let result = service
            .check_out_next_task(Parameters(request))
            .await
            .expect("cross-domain check in");
        assert_eq!(result.0.event.actor_workspace_id, "/mcp-source");

        let queue = service
            .store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        assert_eq!(
            queue.current[0].checked_out_by_workspace_id.as_deref(),
            Some("/mcp-source")
        );
    }
}
