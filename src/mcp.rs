use rmcp::{
    ErrorData, Json, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        ExtensionCapabilities, Implementation, ListResourcesResult, Meta, PaginatedRequestParams,
        ReadResourceRequestParams, ReadResourceResult, Resource, ResourceContents,
        ServerCapabilities, ServerInfo,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde_json::json;

use crate::commit_message::{
    CommitMessageValidationResult, ValidateCommitMessageRequest, validate_commit_message,
};
use crate::model::{
    AddTaskRequest, AdoptSpecRevisionRequest, CheckInNextTaskRequest, CheckOutTaskRequest, Command,
    CoordinationRunsRequest, CoordinationRunsResult, CreateCoordinationRunRequest,
    CreateCycleRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
    DashboardInfo, IssueHandoffRequest, PublishCandidateRequest, PublishSpecRevisionRequest,
    RebaseCycleRequest, RecordGitCommitRequest, RecordResult, ReviewCommitsRequest,
    ReviewCommitsResult, SetCoordinationRunStateRequest, SetEntityArchivedRequest,
    SetHandoffBlockedRequest, SetHandoffStateRequest, SetTaskStateRequest,
    SupersedeGitCommitRequest, TimelineRequest, TimelineResult, UpdateEntityRequest, WorkQueue,
    WorkQueueRequest,
};
use crate::store::TelemetryStore;

const WIDGET_URI: &str = "ui://surgeist/dashboard-launcher.html";
const WIDGET_MIME_TYPE: &str = "text/html;profile=mcp-app";
const WIDGET_HTML: &str = include_str!("../assets/widget.html");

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
        if let Some(route) = tool_router.map.get_mut("open_dashboard") {
            let mut meta = Meta::new();
            meta.0
                .insert("ui".into(), json!({ "resourceUri": WIDGET_URI }));
            meta.0
                .insert("openai/outputTemplate".into(), json!(WIDGET_URI));
            route.attr.meta = Some(meta);
        }
        Self {
            store,
            dashboard,
            tool_router,
        }
    }

    #[tool(
        name = "validate_commit_message",
        description = "Deterministically validate an authored Surgeist commit message, including subject structure, allowed trailers, breaking-change pairing, and revert requirements; this read-only check does not inspect Git or mutate coordination state.",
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
    ) -> Json<CommitMessageValidationResult> {
        Json(validate_commit_message(&request.message))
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "create_initiative",
        description = "Create an ordered initiative under an autonomous project with a stable UUIDv7.",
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "create_cycle",
        description = "Create an ordered cycle under a sequence, optionally with its ordered task definitions.",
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "add_task",
        description = "Add an ordered task and explicit dependencies to an existing cycle.",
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "update_entity",
        description = "Rename, retitle, or deterministically reorder a project, initiative, sequence, cycle, or task without changing its identity.",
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "check_in_next_task",
        description = "Atomically check in the first eligible task in deterministic project hierarchy order, optionally within a project, initiative, sequence, or cycle.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn check_in_next_task(
        &self,
        Parameters(request): Parameters<CheckInNextTaskRequest>,
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "check_out_task",
        description = "Check out a checked-in or blocked task, returning it to pending work without discarding its history.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn check_out_task(
        &self,
        Parameters(request): Parameters<CheckOutTaskRequest>,
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "set_task_state",
        description = "Complete or block a checked-in task through its modeled transition rules.",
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "get_review_commits",
        description = "Return commits for one hierarchy entity; parent scopes recursively include commits attributed to all descendants.",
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
    ) -> Result<Json<ReviewCommitsResult>, String> {
        let request = request.normalize().map_err(|error| error.to_string())?;
        self.store
            .review_commits(&request)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    #[tool(
        name = "get_work_queue",
        description = "Read the ordered hierarchy, current work, eligible work, blockers, and deterministic next task from the materialized projection.",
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
    ) -> Result<Json<WorkQueue>, String> {
        let request = request.normalize().map_err(|error| error.to_string())?;
        self.store
            .work_queue(&request)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    #[tool(
        name = "get_timeline",
        description = "Read append-only coordination events in ledger order, optionally for one subject UUIDv7.",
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
    ) -> Result<Json<TimelineResult>, String> {
        let request = request.normalize().map_err(|error| error.to_string())?;
        let events = self
            .store
            .timeline(&request)
            .await
            .map_err(|error| error.to_string())?;
        Ok(Json(TimelineResult { events }))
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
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
    ) -> Result<Json<RecordResult>, String> {
        self.record(request.normalize().map_err(|error| error.to_string())?)
            .await
    }

    #[tool(
        name = "get_coordination_runs",
        description = "Read optional cross-project runs, ordered participants, handoffs, blockers, and immutable candidates from the projection.",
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
    ) -> Result<Json<CoordinationRunsResult>, String> {
        let request = request.normalize().map_err(|error| error.to_string())?;
        self.store
            .coordination_runs(&request)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    #[tool(
        name = "open_dashboard",
        description = "Return and, in MCP Apps clients, present a launcher for the local read-only coordination dashboard.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn open_dashboard(&self) -> Json<DashboardInfo> {
        Json(self.dashboard.clone())
    }

    async fn record(&self, command: Command) -> Result<Json<RecordResult>, String> {
        self.store
            .execute(&command)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }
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
        .with_instructions(
            "Model autonomous work as project -> initiative -> sequence -> cycle -> task. Workspace is one self-contained storage and concurrency partition; project is the top semantic and review scope. Validate authored commit messages with validate_commit_message before creation and after Git readback. Publish immutable specification revisions, bind sequences and cycles to an exact revision owned by their initiative or containing project, and attribute completed Git commits to the narrowest owning entity with record_git_commit. Correct an erroneous current attribution with supersede_git_commit; audit history remains immutable while review projections expose only its optional replacement. Read get_work_queue before mutation and pass its as_of_sequence as expected_workspace_sequence; command_id idempotency is scoped to that one workspace. Use coordination runs only for explicit cross-project work, with the owner and every participant registered in the run workspace; register root and participating leaves in one shared workspace for root/intercrate coordination. Any project may own a run and no root authority is implied. Plans and specifications remain the semantic authority.",
        )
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
            .with_meta(self.widget_meta());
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
            .with_meta(self.widget_meta());
        Ok(ReadResourceResult::new(vec![contents]))
    }
}

impl TelemetryService {
    fn widget_meta(&self) -> Meta {
        let redirect_domain = self.dashboard.dashboard_url.trim_end_matches('/');
        let mut meta = Meta::new();
        meta.0.insert(
            "ui".into(),
            json!({
                "prefersBorder": true,
                "csp": {
                    "connectDomains": [],
                    "resourceDomains": [],
                    "redirectDomains": [redirect_domain]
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
                "resource_domains": [],
                "redirect_domains": [redirect_domain]
            }),
        );
        meta
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{
        CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
        PublishSpecRevisionRequest, RevisionOwnerKind, SetTaskStateRequest, TaskDefinitionInput,
        TaskTransition,
    };

    use super::*;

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
                    sequence_id: sequence.event.subject_id,
                    code: "C01".into(),
                    ordinal: 1,
                    title: "Cycle".into(),
                    tasks: vec![TaskDefinitionInput {
                        code: "T01".into(),
                        ordinal: 1,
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
                    code: "P01".into(),
                    ordinal: 1,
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
                    project_id: project.event.subject_id,
                    code: "I01".into(),
                    ordinal: 1,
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
                    owner_kind: RevisionOwnerKind::Initiative,
                    owner_id: initiative.event.subject_id.clone(),
                    revision: "R01".into(),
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
                    initiative_id: initiative.event.subject_id,
                    spec_revision_id: revision.event.subject_id,
                    code: "S01".into(),
                    ordinal: 1,
                    title: "Sequence".into(),
                }
                .normalize()
                .expect("sequence command"),
            )
            .await
            .expect("sequence")
            .0;
        let cycle = create_cycle_with_task(&service, workspace, sequence).await;
        let task_id = service
            .store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .ready[0]
            .task_id
            .clone();
        (service, task_id, cycle.workspace_sequence)
    }

    fn check_in_request(workspace: &str, cursor: i64, command_id: &str) -> CheckInNextTaskRequest {
        CheckInNextTaskRequest {
            command_id: command_id.into(),
            workspace_id: workspace.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: cursor,
            project_id: None,
            initiative_id: None,
            sequence_id: None,
            cycle_id: None,
        }
    }

    #[tokio::test]
    async fn task_coordination_routes_expose_only_the_check_in_out_contract() {
        let service = TelemetryService::new(
            TelemetryStore::open_memory().await.expect("store"),
            DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        );

        let check_in = service
            .tool_router
            .map
            .get("check_in_next_task")
            .expect("check_in_next_task route");
        let schema = check_in.attr.input_schema.as_ref();
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("check-in properties");
        assert!(properties.contains_key("actor_workspace_id"));
        assert!(!properties.contains_key("actor_id"));
        assert!(!properties.contains_key("lease_seconds"));
        let required = schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("required check-in fields");
        assert!(!required.iter().any(|field| field == "actor_workspace_id"));

        let check_out = service
            .tool_router
            .map
            .get("check_out_task")
            .expect("check_out_task route");
        let annotations = check_out.attr.annotations.as_ref().expect("annotations");
        assert_eq!(annotations.read_only_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));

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
        assert_eq!(properties.len(), 1);
        assert!(properties.contains_key("message"));
        let required = route
            .attr
            .input_schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("required validation fields");
        assert_eq!(required, &[serde_json::Value::String("message".into())]);

        let invalid = service
            .validate_commit_message(Parameters(ValidateCommitMessageRequest {
                message: "feat(api)!: remove legacy parser".into(),
            }))
            .await;
        assert!(!invalid.0.valid);
        assert!(invalid.0.errors.iter().any(|error| {
            error.code == crate::commit_message::CommitMessageViolationCode::BreakingChangeMismatch
        }));
    }

    #[tokio::test]
    async fn check_in_response_replays_identically_after_completion() {
        let workspace = "/mcp-check-in-complete";
        let (service, task_id, cursor) = service_with_task(workspace).await;
        let request = check_in_request(workspace, cursor, "cmd-check-in-replay-complete");
        let first = service
            .check_in_next_task(Parameters(request.clone()))
            .await
            .expect("check in");
        service
            .set_task_state(Parameters(SetTaskStateRequest {
                command_id: "cmd-complete".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.0.workspace_sequence,
                task_id,
                transition: TaskTransition::Complete,
                note: None,
            }))
            .await
            .expect("complete");

        let replay = service
            .check_in_next_task(Parameters(request))
            .await
            .expect("replay check-in after completion");
        assert_eq!(first.0, replay.0);
    }

    #[tokio::test]
    async fn check_in_response_replays_identically_after_checkout() {
        let workspace = "/mcp-check-out";
        let (service, task_id, cursor) = service_with_task(workspace).await;
        let request = check_in_request(workspace, cursor, "cmd-check-in-replay-check-out");
        let first = service
            .check_in_next_task(Parameters(request.clone()))
            .await
            .expect("check in");
        service
            .check_out_task(Parameters(CheckOutTaskRequest {
                command_id: "cmd-check-out".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: first.0.workspace_sequence,
                task_id,
                note: None,
            }))
            .await
            .expect("check out");

        let replay = service
            .check_in_next_task(Parameters(request))
            .await
            .expect("replay check-in after check-out");
        assert_eq!(first.0, replay.0);
    }

    #[tokio::test]
    async fn check_in_records_an_explicit_actor_workspace() {
        let workspace = "/mcp-target";
        let (service, _, cursor) = service_with_task(workspace).await;
        let mut request = check_in_request(workspace, cursor, "cmd-cross-domain-check-in");
        request.actor_workspace_id = Some("/mcp-source".into());

        let result = service
            .check_in_next_task(Parameters(request))
            .await
            .expect("cross-domain check in");
        assert_eq!(result.0.event.actor_workspace_id, "/mcp-source");

        let queue = service
            .store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        assert_eq!(
            queue.current[0].checked_in_by_workspace_id.as_deref(),
            Some("/mcp-source")
        );
    }
}
