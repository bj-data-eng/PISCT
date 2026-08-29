use super::*;
use crate::coordination::role::DocumentReadRequest;
use crate::coordination::role::control_contract::{
    CheckoutSelectionInput, CoordinatorNextRequest, VerificationState,
};

pub(super) fn caller_metadata(worktree_root: &Path) -> CallerMetadata {
    CallerMetadata::for_worktree(worktree_root)
}

pub(super) async fn caller_workspace(worktree_root: &Path) -> CallerWorkspace {
    CallerWorkspace::resolve(&caller_metadata(worktree_root))
        .await
        .expect("caller workspace")
}

pub(super) async fn frozen_prompt_for_assignment(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    assignment: &AssignmentView,
) -> PromptEnvelope {
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("assignment context");
    let (_, frozen) = service
        .store
        .current_action_for_request(workspace_id, &path, assignment.generation, &context)
        .await
        .expect("current frozen prompt");
    serde_json::from_str(&frozen.prompt_json).expect("typed frozen prompt")
}

pub(super) async fn provenance_bound_test_service() -> CoordinationService {
    CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service")
}

pub(super) async fn checkout_next(
    service: &CoordinationService,
    repository: &SubmitRepository,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> AssignmentView {
    let inspected = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: scope.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("inspect next work");
    let inspected = serde_json::to_value(inspected.0).expect("inspect JSON");
    let selection = inspected["scope_action"]
        .get("checkout_request")
        .or_else(|| {
            inspected["eligible_tasks"]
                .as_array()
                .and_then(|tasks| tasks.first())
                .and_then(|task| task.get("checkout_request"))
        })
        .and_then(|request| request.get("selection"))
        .cloned()
        .expect("one selectable affordance");
    let selection = serde_json::from_value::<CheckoutSelectionInput>(selection)
        .expect("typed checkout selection");
    let checked_out = service
        .coordinator_next(
            Parameters(CoordinatorNextRequest::Checkout {
                scope: scope.to_string(),
                selection,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("checkout selected work");
    let checked_out = serde_json::to_value(checked_out.0).expect("checkout JSON");
    let path = HierarchyPath::parse(
        checked_out["assignment"]["path"]
            .as_str()
            .expect("checked-out path"),
    )
    .expect("checked-out hierarchy path");
    let action = service
        .store
        .next_action(workspace_id, &path)
        .await
        .expect("checked-out action");
    service
        .store
        .assignment_view_for_action(&action)
        .await
        .expect("checked-out assignment")
}

pub(super) async fn create_hierarchy_item(
    service: &CoordinationService,
    repository: &SubmitRepository,
    parent: Option<&str>,
    title: &str,
    expected_workspace_cursor: u64,
    authorization: Option<CoordinatorCreateReference>,
) -> Result<AllocatedCreateResult, ToolError> {
    let result = service
        .coordinator_create(
            Parameters(CoordinatorCreateRequest::Allocate {
                parent: parent.map(str::to_owned),
                title: title.to_owned(),
                expected_workspace_cursor,
                authorization,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await?
        .0;
    let CoordinatorCreateResult::Allocated(result) = result else {
        unreachable!("allocate request returned a materialization receipt")
    };
    Ok(AllocatedCreateResult {
        kind: result.kind,
        path: result.path,
        workspace_cursor: result.workspace_cursor,
        actor_workspace: result.actor_workspace,
        target_workspace: result.target_workspace,
    })
}

pub(super) fn tool_failure_json(error: ToolError) -> serde_json::Value {
    match error {
        ToolError::Domain(failure) => serde_json::to_value(failure).expect("domain failure JSON"),
        ToolError::Authority(failure) => {
            serde_json::to_value(failure).expect("authority failure JSON")
        }
        ToolError::Control(failure) => serde_json::to_value(failure).expect("control failure JSON"),
        ToolError::Issue(failure) => serde_json::to_value(failure).expect("issue failure JSON"),
        ToolError::Status(failure) => serde_json::to_value(failure).expect("status failure JSON"),
        ToolError::Protocol(error) => panic!("unexpected protocol failure: {error:?}"),
    }
}

pub(super) fn status_workspace_request() -> StatusRequest {
    serde_json::from_value(serde_json::json!({"concern": "workspace"}))
        .expect("workspace status request")
}

pub(super) fn status_scope_request(path: impl Into<String>) -> StatusRequest {
    serde_json::from_value(serde_json::json!({
        "concern": "scope",
        "path": path.into()
    }))
    .expect("scope status request")
}

pub(super) fn status_recovery_request(path: impl Into<String>) -> StatusRequest {
    serde_json::from_value(serde_json::json!({
        "concern": "recovery",
        "path": path.into()
    }))
    .expect("recovery status request")
}

pub(super) async fn planning_context_for(
    service: &CoordinationService,
    repository: &SubmitRepository,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
) -> CoordinatorCreationContext {
    let caller = caller_workspace(&repository.canonical_path()).await;
    planning_context_for_caller(service, workspace_id, project, &caller).await
}

pub(super) async fn planning_context_for_caller(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) -> CoordinatorCreationContext {
    if service
        .store
        .planning_session_view(workspace_id, project)
        .await
        .expect("planning session preflight")
        .is_none()
        && matches!(
            service.store.next_action(workspace_id, project).await,
            Ok(action)
                if action.role == CoordinationRole::Reviewer
                    && action.stage == LifecycleStage::PlanningReview
        )
    {
        return_imported_candidate_to_planning(service, workspace_id, project, caller).await;
    }
    let response = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(Path::new(caller.observation().worktree_root().as_str())),
        )
        .await
        .expect("coordinator planning prompt");
    assert!(response.structured_content.is_none());
    let prompt: serde_json::Value = serde_json::from_str(
        &response.content[0]
            .as_text()
            .expect("planning prompt text")
            .text,
    )
    .expect("planning prompt JSON");
    assert_eq!(prompt["mode"], "planning");
    assert_eq!(prompt["session"]["state"], "drafting");
    let target_workspace = WorkspaceProvenanceKey::parse(
        prompt["creation_authority"]["target_workspace"]
            .as_str()
            .expect("planning target workspace"),
    )
    .expect("canonical planning target workspace");
    let session = service
        .store
        .planning_session_view(workspace_id, project)
        .await
        .expect("planning session readback")
        .expect("current planning session");
    let authorization = CoordinatorCreateReference {
        session_id: session.session_id,
        project_path: session.project_path,
        generation: session.generation,
        context_digest: session.context_digest,
    };
    CoordinatorCreationContext {
        authorization,
        target_workspace,
        expected_workspace_cursor: service
            .store
            .workspace_cursor(workspace_id)
            .await
            .expect("planning allocation cursor"),
    }
}

pub(super) fn required_git_policy(ids: &[&str], roles: &[&str], profiles: &[&str]) -> Vec<u8> {
    let profiles = profiles
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    serde_json::to_vec(&serde_json::json!({
        "schema": 2,
        "checks": ids
            .iter()
            .map(|id| serde_json::json!({
                "id": id,
                "provider": {
                    "kind": "git_integrity",
                    "operation": "ancestry"
                },
                "roles": roles,
                "profiles": profiles,
                "disposition": "required",
                "working_directory": {
                    "kind": "repository_root"
                },
                "timeout_ms": 1000,
                "output_limit_bytes": 1024
            }))
            .collect::<Vec<_>>()
    }))
    .expect("required Git policy")
}

pub(super) struct AcceptedRecoveryFixture {
    pub(super) repository: SubmitRepository,
    pub(super) service: CoordinationService,
    pub(super) workspace_id: WorkspaceId,
    pub(super) assignment_id: AssignmentId,
    pub(super) assignment: AssignmentView,
    pub(super) finding_id: String,
}

pub(super) async fn accepted_recovery_fixture() -> AcceptedRecoveryFixture {
    let policy = required_git_policy(
        &["required-ancestry"],
        &["worker", "reviewer"],
        &["task_focused"],
    );
    let (repository, service, workspace_id, project, worker_assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &worker_assignment, None).await["state"],
        "passed"
    );
    submit_outcome(&service, &worker_assignment, SubmissionOutcome::Completed)
        .await
        .expect("worker completion");

    let reviewer = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("review action");
    let assignment = service
        .checkout_action(
            reviewer,
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("review checkout");
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["state"],
        "passed"
    );
    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("review completion");
    submit_outcome(&service, &assignment, SubmissionOutcome::Accepted)
        .await
        .expect("review acceptance");

    let path = HierarchyPath::parse(&assignment.path).expect("review path");
    let context = ContextDigest::parse(assignment.context_digest.clone()).expect("review context");
    let (_, frozen) = service
        .store
        .recovery_action_for_request(&workspace_id, &path, assignment.generation, &context)
        .await
        .expect("accepted recovery action");
    let finding_id = "018f0000-0000-7000-8000-000000900001".to_owned();
    super::assignment_review::insert_implementation_finding(
        &service.store,
        &workspace_id,
        &frozen,
        &finding_id,
    )
    .await;
    AcceptedRecoveryFixture {
        repository,
        service,
        workspace_id,
        assignment_id: frozen.assignment_id,
        assignment,
        finding_id,
    }
}

pub(super) async fn stale_submit_fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
    AssignmentView,
) {
    stale_submit_fixture_with_policy(include_bytes!("../../../.pisct/checks.json")).await
}

pub(super) async fn stale_submit_fixture_with_policy(
    policy: &[u8],
) -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
    AssignmentView,
) {
    let (repository, service, workspace_id, project) = submit_project_fixture(policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("worker action");
    assert_eq!(worker.role, CoordinationRole::Worker);
    let assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("worker checkout");
    (repository, service, workspace_id, project, assignment)
}

pub(super) async fn submit_project_fixture(
    policy: &[u8],
) -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    submit_project_fixture_with_entries(policy, bootstrap_entries()).await
}

pub(super) async fn submit_project_fixture_with_entries(
    policy: &[u8],
    entries: Vec<(String, Vec<u8>)>,
) -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    let repository = SubmitRepository::new();
    repository.write_policy(policy);
    repository.commit_all("accepted policy");
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("coordination service");
    let project = HierarchyPath::parse("P02").expect("project");
    let caller = caller_workspace(&repository.canonical_path()).await;
    let workspace_id = service
        .create_test_project(&caller)
        .await
        .expect("workspace");
    super::workspace_admission::import_submit_project_with_entries(
        &service,
        &workspace_id,
        &project,
        entries,
        &caller,
    )
    .await;
    service
        .store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    (repository, service, workspace_id, project)
}

pub(super) async fn submit_project_fixture_at_database(
    policy: &[u8],
    database: &Path,
) -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    let repository = SubmitRepository::new();
    repository.write_policy(policy);
    repository.commit_all("accepted policy");
    let store = crate::coordination::store::CoordinationStore::open_isolated(database)
        .await
        .expect("file-backed coordination store");
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("file-backed coordination service");
    let project = HierarchyPath::parse("P02").expect("project");
    let caller = caller_workspace(&repository.canonical_path()).await;
    let workspace_id = service
        .create_test_project(&caller)
        .await
        .expect("workspace");
    super::workspace_admission::import_submit_project_with_entries(
        &service,
        &workspace_id,
        &project,
        bootstrap_entries(),
        &caller,
    )
    .await;
    service
        .store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    (repository, service, workspace_id, project)
}

pub(super) async fn return_imported_candidate_to_planning(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    caller: &CallerWorkspace,
) {
    let review = service
        .store
        .next_action(workspace_id, project)
        .await
        .expect("initial imported planning review");
    assert_eq!(review.role, CoordinationRole::Reviewer);
    assert_eq!(review.action, StoredActionKind::Review);
    assert_eq!(review.stage, LifecycleStage::PlanningReview);
    let assignment = service
        .checkout_action(review, caller)
        .await
        .expect("initial imported planning review checkout");
    let assignment_path =
        HierarchyPath::parse(&assignment.path).expect("planning review assignment path");
    let assignment_context =
        ContextDigest::parse(&assignment.context_digest).expect("planning review context");
    service
        .store
        .transition_assignment(
            workspace_id,
            &assignment_path,
            assignment.generation,
            &assignment_context,
            SubmissionOutcome::Returned,
        )
        .await
        .expect("return imported planning for authoring");
    assert!(
        service
            .store
            .next_action(workspace_id, project)
            .await
            .is_err(),
        "planning drafting must not expose a live coordinator action"
    );
}

pub(super) async fn prepare_revised_document_snapshot(
    service: &CoordinationService,
    caller: &CallerWorkspace,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    path: &str,
    objective: &str,
) -> Vec<String> {
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    let document = boundary
        .read_document(
            caller.workspace_key(),
            DocumentReadRequest {
                path: path.into(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("draft document");
    let objective_section = document
        .sections
        .iter()
        .find(|section| section.kind == SectionKindInput::Objective)
        .expect("objective section");
    let generation = document.generation.expect("draft generation");
    boundary
        .edit(
            caller.workspace_key(),
            CoordinatorEditRequest {
                path: path.into(),
                planning_session: None,
                expected_generation: generation,
                document_operations: vec![DocumentEditInput::Replace {
                    section_id: objective_section.section_id.clone(),
                    heading: objective_section.heading.clone(),
                    body: objective.into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("replace objective");
    boundary
        .publish_revision(
            caller.workspace_key(),
            PublishDocumentRevision::new(
                path.into(),
                generation.checked_add(1).expect("next draft generation"),
            ),
        )
        .await
        .expect("publish replacement revision");
    let connection = service.store.database.connect().expect("connection");
    let mut revision_rows = connection
        .sql_query(
            "SELECT revision_path
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND entity_path = ?
             ORDER BY revision_number DESC
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("latest revision query");
    let replacement_revision = RevisionPath::parse(
        &revision_rows
            .next()
            .await
            .expect("latest revision row")
            .expect("published replacement revision")
            .get::<String>(0)
            .expect("replacement revision path"),
    )
    .expect("replacement revision");
    let prior = service
        .store
        .latest_snapshot(workspace_id, project)
        .await
        .expect("prior planning snapshot");
    let mut revisions = prior
        .revisions()
        .iter()
        .map(|(entity, revision)| {
            if entity.to_string() == path {
                replacement_revision.clone()
            } else {
                revision.clone()
            }
        })
        .collect::<Vec<_>>();
    revisions.sort();
    revisions.iter().map(ToString::to_string).collect()
}

pub(super) async fn active_action_exists(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &str,
    action_kind: &str,
) -> bool {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
               AND invalidated_sequence IS NULL LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
                Value::Text(action_kind.to_owned()),
            ],
        )
        .await
        .expect("active action existence query");
    rows.next()
        .await
        .expect("active action existence row")
        .is_some()
}

pub(super) async fn planning_basis(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
) -> (Option<String>, Option<String>, Option<String>) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT accepted_snapshot_id, candidate_snapshot_id, interrupted_stage
             FROM coordination_project_planning_projection
             WHERE workspace_id = ? AND project_path = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("planning basis query");
    let row = rows
        .next()
        .await
        .expect("planning basis row")
        .expect("planning basis exists");
    (
        row.get::<Option<String>>(0).expect("accepted basis"),
        row.get::<Option<String>>(1).expect("candidate basis"),
        row.get::<Option<String>>(2).expect("interrupted stage"),
    )
}

pub(super) async fn tamper_role_event_payload(
    store: &CoordinationStore,
    command_kind: &str,
    mutate: impl FnOnce(&mut serde_json::Value),
) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT sequence, payload_json, command_json FROM coordination_role_events
             WHERE command_kind = ? ORDER BY sequence DESC LIMIT 1",
            vec![Value::Text(command_kind.to_owned())],
        )
        .await
        .expect("role event query");
    let row = rows
        .next()
        .await
        .expect("role event row")
        .expect("role event exists");
    let sequence = row.get::<i64>(0).expect("role event sequence");
    let mut payload =
        serde_json::from_str::<serde_json::Value>(&row.get::<String>(1).expect("role payload"))
            .expect("role payload JSON");
    mutate(&mut payload);
    let payload_json = serde_json::to_string(&payload).expect("tampered role payload JSON");
    let command_json = if matches!(
        command_kind,
        "planning_snapshot_returned_with_review" | "planning_snapshot_accepted_with_review"
    ) {
        row.get::<String>(2)
            .expect("structured review command JSON")
    } else {
        payload_json.clone()
    };
    let command_digest = super::super::super::sha256::digest_hex(command_json.as_bytes());
    connection
        .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
        .await
        .expect("drop role event update guard");
    connection
        .sql_execute(
            "UPDATE coordination_role_events
             SET command_json = ?, payload_json = ?, command_digest = ?
             WHERE sequence = ?",
            vec![
                Value::Text(command_json),
                Value::Text(payload_json),
                Value::Text(command_digest),
                Value::Integer(sequence),
            ],
        )
        .await
        .expect("tamper role event");
}

pub(super) fn submit_outcome<'a>(
    service: &'a CoordinationService,
    assignment: &'a AssignmentView,
    outcome: SubmissionOutcome,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<OperationResult, ToolError>> + 'a>> {
    Box::pin(async move {
        let caller = caller_workspace(Path::new(&assignment.repository.worktree_root)).await;
        if assignment.stage == LifecycleStageInput::PlanningReview
            && outcome == SubmissionOutcome::Returned
        {
            return service
                .correct(
                    AdminCorrectionRequest {
                        correction: AdminCorrectionOperation::ReturnAssignment {
                            path: assignment.path.clone(),
                            generation: assignment.generation,
                            context_digest: assignment.context_digest.clone(),
                            reason: "planning-review test recovery".into(),
                        },
                    },
                    &caller,
                )
                .await;
        }
        let review_report = (assignment.stage == LifecycleStageInput::PlanningReview
            && outcome == SubmissionOutcome::Accepted)
            .then_some(crate::coordination::role::PlanningReviewReportInput {
                disposition: crate::coordination::role::PlanningReviewDispositionInput::Clean,
                findings: Vec::new(),
            });
        service
            .submit(
                CoordinatorSubmitRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    outcome,
                    summary: None,
                    review_report,
                },
                &caller,
            )
            .await
    })
}

pub(super) async fn table_count(store: &CoordinationStore, table: &str) -> u64 {
    assert!(matches!(
        table,
        "coordination_git_events"
            | "coordination_git_spans"
            | "coordination_git_operations"
            | "coordination_verification_runs"
            | "coordination_workspace_runtime"
            | "coordination_closure_events"
            | "coordination_cycle_publication_receipts"
            | "coordination_cycle_cleanup_attempts"
            | "coordination_cycle_cleanup_receipts"
            | "coordination_sprawl_results"
            | "coordination_planning_resolution_links"
            | "coordination_version_decisions"
            | "coordination_project_finalization_receipts"
    ));
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            &format!("SELECT COUNT(*) FROM {table}"),
            Vec::<Value>::new(),
        )
        .await
        .expect("count query");
    u64::try_from(
        rows.next()
            .await
            .expect("count row")
            .expect("count exists")
            .get::<i64>(0)
            .expect("count value"),
    )
    .expect("nonnegative count")
}

pub(super) async fn finding_disposition(store: &CoordinationStore, finding_id: &str) -> String {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT disposition FROM coordination_findings WHERE finding_id = ? LIMIT 1",
            vec![Value::Text(finding_id.to_owned())],
        )
        .await
        .expect("finding query");
    rows.next()
        .await
        .expect("finding row")
        .expect("finding exists")
        .get::<String>(0)
        .expect("finding disposition")
}

pub(super) fn bootstrap_entries() -> Vec<(String, Vec<u8>)> {
    [
        (
            "P02-coordination-plane-directive.md",
            "P02",
            "Coordination Plane",
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "P02/I01",
            "Path Driven",
        ),
        (
            "sequences/P02-I01-S01-replacement.md",
            "P02/I01/S01",
            "Replacement",
        ),
        (
            "cycles/P02-I01-S01-C01-replacement.md",
            "P02/I01/S01/C01",
            "Replacement",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-role-operations.md",
            "P02/I01/S01/C01/T01",
            "Role Operations",
        ),
    ]
    .into_iter()
    .map(|(relative, path, title)| {
        (
            relative.into(),
            format!("# {path} {title}\n\n## 01. Objective\n\nComplete {path}.\n").into_bytes(),
        )
    })
    .collect()
}

pub(super) struct SubmitRepository {
    pub(super) root: PathBuf,
}

impl SubmitRepository {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pisct-t04-submit-{}", uuid::Uuid::now_v7()));
        fs::create_dir_all(root.join(".pisct")).expect("repository");
        git(&root, &["init", "-b", "main"]);
        git(&root, &["config", "user.name", "PISCT Test"]);
        git(&root, &["config", "user.email", "pisct@example.invalid"]);
        Self { root }
    }

    pub(super) fn canonical_path(&self) -> PathBuf {
        self.root.canonicalize().expect("canonical repository")
    }

    pub(super) fn head(&self) -> String {
        git(&self.root, &["rev-parse", "HEAD"])
    }

    pub(super) fn write_policy(&self, bytes: &[u8]) {
        fs::write(self.root.join(".pisct/checks.json"), bytes).expect("policy");
    }

    pub(super) fn write_project_entries(
        &self,
        project_folder: &str,
        entries: Vec<(String, Vec<u8>)>,
    ) {
        let root = self.root.join("plans").join(project_folder);
        for (relative, bytes) in entries {
            let target = root.join(relative);
            fs::create_dir_all(target.parent().expect("project entry parent"))
                .expect("project entry directory");
            fs::write(target, bytes).expect("project entry");
        }
    }

    pub(super) fn commit_all(&self, message: &str) {
        git(&self.root, &["add", "--all"]);
        git(&self.root, &["commit", "-m", message]);
    }

    pub(super) fn commit_source_change(&self) {
        fs::create_dir_all(self.root.join("src")).expect("source directory");
        fs::write(self.root.join("src/lib.rs"), "pub fn implemented() {}\n")
            .expect("source change");
        self.commit_all("implement assignment");
    }

    pub(super) fn add_worktree(&self) -> PathBuf {
        let linked =
            std::env::temp_dir().join(format!("pisct-linked-submit-{}", uuid::Uuid::now_v7()));
        let output = Command::new("git")
            .args(["worktree", "add", "-b"])
            .arg(format!("linked-{}", uuid::Uuid::now_v7()))
            .arg(&linked)
            .current_dir(&self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("add linked worktree");
        assert!(
            output.status.success(),
            "git worktree add: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        linked.canonicalize().expect("canonical linked worktree")
    }

    pub(super) fn remove_worktree(&self, linked: &Path) {
        let output = Command::new("git")
            .args(["worktree", "remove", "--force"])
            .arg(linked)
            .current_dir(&self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("remove linked worktree");
        assert!(
            output.status.success(),
            "git worktree remove: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

impl Drop for SubmitRepository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(super) fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run Git");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("Git UTF-8")
        .trim()
        .into()
}
pub(super) fn accept_planning_actions<'a>(
    service: &'a CoordinationService,
    workspace_id: &'a WorkspaceId,
    project: &'a HierarchyPath,
    caller: &'a CallerWorkspace,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'a>> {
    Box::pin(async move {
        let verification_runs_before =
            table_count(&service.store, "coordination_verification_runs").await;
        let action = service
            .store
            .next_action(workspace_id, project)
            .await
            .expect("initial imported planning review");
        assert_eq!(action.role, CoordinationRole::Reviewer);
        assert_eq!(action.stage, LifecycleStage::PlanningReview);
        let assignment = service
            .checkout_action(action, caller)
            .await
            .expect("planning review checkout");
        let verification = service
            .reviewer_verify(
                Parameters(VerifyRequest {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    check_ids: None,
                }),
                caller_metadata(caller.worktree_root()),
            )
            .await
            .expect("not-applicable verification output");
        assert_eq!(
            verification
                .structured_content
                .expect("structured verification")["state"],
            "not_applicable"
        );
        service
            .submit_closed(
                FinalCoordinatorSubmitRequest {
                    path: assignment.path.clone(),
                    session_id: None,
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    outcome: serde_json::from_value(serde_json::json!({
                        "disposition": "accepted",
                        "report": {"kind": "planning", "disposition": "clean"}
                    }))
                    .expect("planning acceptance input"),
                },
                caller,
            )
            .await
            .expect("planning review acceptance");
        assert_eq!(
            table_count(&service.store, "coordination_verification_runs").await,
            verification_runs_before + 1,
            "coordinator submission owns not-applicable child gate evidence"
        );
    })
}

pub(super) async fn verify_outcome(
    service: &CoordinationService,
    assignment: &AssignmentView,
    check_ids: Option<Vec<String>>,
) -> serde_json::Value {
    let request = VerifyRequest {
        path: assignment.path.clone(),
        generation: assignment.generation,
        context_digest: assignment.context_digest.clone(),
        check_ids,
    };
    if assignment.role == RoleInput::Coordinator {
        return service
            .coordinator_verify(
                Parameters(request),
                caller_metadata(Path::new(&assignment.repository.worktree_root)),
            )
            .await
            .expect("verification")
            .structured_content
            .expect("structured verification");
    }

    let role = match assignment.role {
        RoleInput::Worker => CoordinationRole::Worker,
        RoleInput::Reviewer => CoordinationRole::Reviewer,
        RoleInput::Coordinator => unreachable!(),
    };
    let caller = caller_workspace(Path::new(&assignment.repository.worktree_root)).await;
    let path = HierarchyPath::parse(&assignment.path).expect("verification path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("verification context");
    let workspace_id = service
        .resolve_workspace(&caller, &path)
        .await
        .expect("verification workspace");
    let (action, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &path, assignment.generation, &context)
        .await
        .expect("current verification assignment");
    let bundle = verify_assignment(
        &service.store,
        &workspace_id,
        &path,
        VerificationRequest::new(
            role,
            assignment.generation,
            &context,
            request.check_ids.as_deref(),
            RequestCancellation::pending(),
            service.verification_process_owners(),
        ),
    )
    .await
    .expect("verification");
    if matches!(
        verification_state(&bundle),
        VerificationState::Passed | VerificationState::Failed | VerificationState::NotApplicable
    ) {
        service
            .store
            .record_verification_bundle(
                &workspace_id,
                &action,
                &frozen,
                &bundle,
                caller.observation(),
            )
            .await
            .expect("coordinator-owned test verification persistence");
    }
    serde_json::to_value(verification_receipt(&bundle)).expect("structured verification")
}
