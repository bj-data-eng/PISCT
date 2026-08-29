use super::support::*;
use super::*;
use crate::coordination::{
    direct_reopen_tests::{completed_fixture, document_generations},
    document::NormalizedPublishSnapshot,
    domain::{CommandId, ContentDigest, ContextDigest, SectionId},
    role::{
        DocumentReadInput, DocumentReadSelectionInput, DocumentSearchArchivedInput,
        DocumentSearchBasisInput, DocumentSearchFieldInput, DocumentSearchInput,
        DocumentSearchQueryInput, DocumentSourceInput, FindingSeverityInput,
        PlanningReviewDispositionInput, PlanningReviewFindingInput, PlanningReviewReportInput,
        PlanningSessionView, direct_reopen_contract::CoordinatorReopenRequest,
    },
    sha256,
};

#[derive(Debug)]
struct PublicSectionSelector {
    source: DocumentSourceInput,
    section_id: String,
}

fn service_for_store(store: CoordinationStore) -> CoordinationService {
    CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("matrix coordination service")
}

fn public_draft_source(source: &str) -> DocumentSourceInput {
    let draft = source.strip_prefix("draft:").expect("public draft token");
    let (path, guard) = draft.rsplit_once("/G").expect("public draft generation");
    let (generation, basis_digest) = guard.split_once('@').expect("public draft basis");
    DocumentSourceInput::Draft {
        path: path.into(),
        generation: generation.parse().expect("public numeric generation"),
        basis_digest: basis_digest.into(),
    }
}

fn source_generation(source: &DocumentSourceInput) -> u64 {
    match source {
        DocumentSourceInput::Draft { generation, .. } => *generation,
        DocumentSourceInput::Revision { .. } => panic!("matrix selector must use a draft source"),
    }
}

async fn public_planning_guard(
    service: &CoordinationService,
    repository: &std::path::Path,
    project: &HierarchyPath,
) -> CoordinatorCreateReference {
    let response = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(repository),
        )
        .await
        .expect("public planning prompt");
    let prompt: serde_json::Value = serde_json::from_str(
        &response.content[0]
            .as_text()
            .expect("public planning prompt text")
            .text,
    )
    .expect("public planning prompt JSON");
    assert_eq!(prompt["session"]["state"], "drafting");
    CoordinatorCreateReference {
        session_id: prompt["session"]["session_id"]
            .as_str()
            .expect("public session identity")
            .into(),
        project_path: prompt["session"]["project_path"]
            .as_str()
            .expect("public session project")
            .into(),
        generation: prompt["session"]["generation"]
            .as_u64()
            .expect("public session generation"),
        context_digest: prompt["session"]["context_digest"]
            .as_str()
            .expect("public session context")
            .into(),
    }
}

async fn public_section_selector(
    service: &CoordinationService,
    repository: &std::path::Path,
    path: &str,
    query: &str,
    archived: DocumentSearchArchivedInput,
) -> PublicSectionSelector {
    let result = service
        .document_search(
            Parameters(DocumentSearchInput {
                basis: DocumentSearchBasisInput::Drafts { scope: path.into() },
                scope: path.into(),
                query: DocumentSearchQueryInput::Literal {
                    value: query.into(),
                },
                fields: vec![DocumentSearchFieldInput::Body],
                section_kinds: None,
                archived: Some(archived),
                limit: Some(32),
                continuation: None,
            }),
            caller_metadata(repository),
        )
        .await
        .expect("public section search");
    let row = result.content[0]
        .as_text()
        .expect("public section search text")
        .text
        .lines()
        .find(|line| !line.starts_with("--next "))
        .expect("public section search row");
    let mut columns = row.splitn(3, ' ');
    PublicSectionSelector {
        source: public_draft_source(columns.next().expect("public source token")),
        section_id: columns.next().expect("public section selector").into(),
    }
}

async fn public_section_body(
    service: &CoordinationService,
    repository: &std::path::Path,
    selector: &PublicSectionSelector,
    archived: Option<DocumentSearchArchivedInput>,
) -> Result<String, String> {
    let mut request = serde_json::json!({
        "selection": {
            "kind": "sections",
            "items": [{
                "source": selector.source,
                "section_id": selector.section_id
            }]
        },
        "limit": 1
    });
    if let Some(archived) = archived {
        request["archived"] = serde_json::to_value(archived).expect("archived policy JSON");
    }
    let request = serde_json::from_value::<DocumentReadInput>(request)
        .map_err(|error| format!("public section_id request rejected: {error}"))?;
    service
        .document_read(Parameters(request), caller_metadata(repository))
        .await
        .map(|result| {
            result.content[0]
                .as_text()
                .expect("public body text")
                .text
                .clone()
        })
        .map_err(|error| format!("public section read failed: {error:?}"))
}

async fn public_outline(
    service: &CoordinationService,
    repository: &std::path::Path,
    source: DocumentSourceInput,
) -> String {
    let result = service
        .document_read(
            Parameters(DocumentReadInput {
                selection: DocumentReadSelectionInput::Outline { source },
                archived: None,
                limit: Some(32),
                continuation: None,
            }),
            caller_metadata(repository),
        )
        .await
        .expect("public outline read");
    result.content[0]
        .as_text()
        .expect("public outline text")
        .text
        .clone()
}

#[derive(Debug, PartialEq, Eq)]
struct PlanningPublicationAtomicState {
    core_cursor: u64,
    planning_event_count: u64,
    planning_projection: Vec<u8>,
    role_projection: Vec<u8>,
    assignment_projection: Vec<u8>,
    session: Option<PlanningSessionView>,
}

impl PlanningPublicationAtomicState {
    async fn capture(
        store: &CoordinationStore,
        workspace_id: &WorkspaceId,
        project: &HierarchyPath,
    ) -> Self {
        Self {
            core_cursor: store
                .core_workspace_cursor(workspace_id)
                .await
                .expect("planning publication core cursor"),
            planning_event_count: store
                .event_count()
                .await
                .expect("planning publication event count"),
            planning_projection: store
                .planning_state_bytes()
                .await
                .expect("planning publication projection"),
            role_projection: store
                .role_projection_bytes()
                .await
                .expect("planning publication role projection"),
            assignment_projection: store
                .assignment_projection_bytes()
                .await
                .expect("planning publication assignment projection"),
            session: store
                .planning_session_view(workspace_id, project)
                .await
                .expect("planning publication session"),
        }
    }
}

async fn started_planning_fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("planning session fixture");
    let service = provenance_bound_test_service().await;
    let created = create_hierarchy_item(&service, &repository, None, "Planning", 0, None)
        .await
        .expect("project allocation");
    let project = HierarchyPath::parse(&created.path).expect("project path");
    service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: project.to_string(),
                execution_workspace: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("project start");
    let caller = caller_workspace(&repository.canonical_path()).await;
    let workspace = service
        .store
        .workspace_for_identity(caller.provenance_key(), caller.repository_directory())
        .await
        .expect("workspace lookup")
        .expect("workspace runtime");
    (
        repository,
        service,
        workspace.workspace_id().clone(),
        project,
    )
}

#[tokio::test]
async fn planning_prompt_opens_initial_and_active_sessions_without_assignment() {
    let (repository, service, workspace_id, project) = started_planning_fixture().await;
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_action_projection WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("action count");
    assert_eq!(
        rows.next()
            .await
            .expect("action row")
            .expect("action count row")
            .get::<i64>(0)
            .expect("action count"),
        0
    );

    let first = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("initial planning prompt");
    let first: serde_json::Value = serde_json::from_str(
        &first.content[0]
            .as_text()
            .expect("planning prompt text")
            .text,
    )
    .expect("planning prompt JSON");
    assert_eq!(first["mode"], "planning");
    assert_eq!(first["session"]["state"], "drafting");
    assert_eq!(first["lifecycle_state"], "planning_draft");

    let retry = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("planning prompt retry");
    let retry: serde_json::Value = serde_json::from_str(
        &retry.content[0]
            .as_text()
            .expect("planning retry text")
            .text,
    )
    .expect("planning retry JSON");
    assert_eq!(retry["session"], first["session"]);
    assert_eq!(
        service
            .store
            .planning_session_view(&workspace_id, &project)
            .await
            .expect("session view")
            .expect("current session")
            .session_id,
        first["session"]["session_id"].as_str().expect("session id")
    );
}

#[tokio::test]
async fn planning_draft_assignment_only_operations_preserve_existing_scope_identity() {
    let (repository, service, workspace_id, project) = started_planning_fixture().await;
    let guard = public_planning_guard(&service, &repository.canonical_path(), &project).await;
    let before =
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await;
    let expected_recovery = serde_json::json!({
        "mode": "inspect",
        "scope": project.to_string(),
    });

    let generation = service
        .coordinator_generate(
            Parameters(CoordinatorGenerateRequest {
                path: project.to_string(),
                mode: GenerationMode::Preview,
                basis: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("planning draft has no generated-planning assignment");
    let generation = tool_failure_json(generation);
    assert_eq!(generation["code"], "action_unavailable");
    assert_eq!(generation["path"], project.to_string());
    assert_eq!(generation["recovery"], expected_recovery);
    assert!(
        !generation["message"]
            .as_str()
            .expect("generation failure message")
            .contains("does not exist")
    );

    let release = service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReleaseReservation {
                    path: project.to_string(),
                    generation: guard.generation,
                    reason: "adversarial release without an assignment".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .err()
        .expect("planning draft has no reservation to release");
    let release = tool_failure_json(release);
    assert_eq!(release["code"], "action_unavailable");
    assert_eq!(release["path"], project.to_string());
    assert_eq!(release["recovery"], expected_recovery);
    assert!(
        !release["message"]
            .as_str()
            .expect("release failure message")
            .contains("does not exist")
    );

    let missing_path = format!("{project}/I99");
    let missing = service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReleaseReservation {
                    path: missing_path.clone(),
                    generation: guard.generation,
                    reason: "adversarial release for an unknown scope".into(),
                },
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .err()
        .expect("unknown scope has no reservation to release");
    let missing = tool_failure_json(missing);
    assert_eq!(missing["code"], "coordination_rejected");
    assert_eq!(missing["path"], serde_json::Value::Null);
    assert!(
        missing["message"]
            .as_str()
            .expect("missing-scope failure message")
            .contains("does not exist")
    );
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        before,
        "inapplicable and unknown-scope commands must not mutate planning or assignments"
    );
}

#[tokio::test]
async fn public_section_identity_round_trips_across_every_drafting_capable_state() {
    let mut acquisition_failures = Vec::new();

    // Initial planning draft: public search -> replace -> body readback.
    let (repository, service, _workspace, project) = started_planning_fixture().await;
    let guard = public_planning_guard(&service, &repository.canonical_path(), &project).await;
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: project.to_string(),
                planning_session: Some(guard.clone()),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Initial objective".into(),
                    body: "Initial matrix body.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("initial matrix section");
    let initial = public_section_selector(
        &service,
        &repository.canonical_path(),
        &project.to_string(),
        "Initial matrix body",
        DocumentSearchArchivedInput::Exclude,
    )
    .await;
    if SectionId::parse(&initial.section_id).is_err() {
        acquisition_failures.push(format!(
            "initial planning draft returned {:?}",
            initial.section_id
        ));
    } else {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: project.to_string(),
                    planning_session: Some(guard),
                    expected_generation: source_generation(&initial.source),
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: initial.section_id.clone(),
                        heading: "Initial objective".into(),
                        body: "Initial matrix replacement.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("initial public replacement");
        let readback = public_section_selector(
            &service,
            &repository.canonical_path(),
            &project.to_string(),
            "Initial matrix replacement",
            DocumentSearchArchivedInput::Exclude,
        )
        .await;
        assert_eq!(readback.section_id, initial.section_id);
        assert!(
            public_section_body(&service, &repository.canonical_path(), &readback, None)
                .await
                .expect("initial public readback")
                .contains("Initial matrix replacement.")
        );
    }

    // Concurrent replacement draft: active implementation + planning move -> outline readback.
    let (repository, service, workspace, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace, &project, &caller).await;
    let implementation = service
        .store
        .next_action(&workspace, &project)
        .await
        .expect("concurrent implementation action");
    service
        .checkout_action(implementation, &caller)
        .await
        .expect("concurrent implementation checkout");
    let guard = public_planning_guard(&service, &repository.canonical_path(), &project).await;
    let path = "P02/I01/S01/C01/T01";
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: path.into(),
                planning_session: Some(guard.clone()),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 2,
                    heading: "Replacement parent".into(),
                    body: "Concurrent matrix parent.".into(),
                    section_kind: SectionKindInput::Constraint,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("concurrent parent setup");
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    let document = boundary
        .read_document(
            caller.workspace_key(),
            crate::coordination::role::DocumentReadRequest {
                path: path.into(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("concurrent parent fixture document");
    let parent_fixture_id = document
        .sections
        .iter()
        .find(|section| section.heading == "Replacement parent")
        .expect("concurrent parent fixture section")
        .section_id
        .clone();
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: path.into(),
                planning_session: Some(guard.clone()),
                expected_generation: 1,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: Some(parent_fixture_id),
                    ordinal: 1,
                    heading: "Concurrent child".into(),
                    body: "Concurrent child body.".into(),
                    section_kind: SectionKindInput::Acceptance,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("concurrent child setup");
    let target = public_section_selector(
        &service,
        &repository.canonical_path(),
        path,
        "Concurrent child body",
        DocumentSearchArchivedInput::Exclude,
    )
    .await;
    let parent = public_section_selector(
        &service,
        &repository.canonical_path(),
        path,
        "Concurrent matrix parent",
        DocumentSearchArchivedInput::Exclude,
    )
    .await;
    assert_eq!(
        target.source, parent.source,
        "move selectors must originate from the same public draft source"
    );
    if SectionId::parse(&target.section_id).is_err()
        || SectionId::parse(&parent.section_id).is_err()
    {
        acquisition_failures.push(format!(
            "concurrent replacement draft returned target={:?}, parent={:?}",
            target.section_id, parent.section_id
        ));
    } else {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: Some(guard),
                    expected_generation: source_generation(&target.source),
                    document_operations: vec![DocumentEditInput::Move {
                        section_id: target.section_id.clone(),
                        parent_section_id: None,
                        ordinal: 3,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("concurrent public move");
        let moved = public_section_selector(
            &service,
            &repository.canonical_path(),
            path,
            "Concurrent child body",
            DocumentSearchArchivedInput::Exclude,
        )
        .await;
        let outline = public_outline(&service, &repository.canonical_path(), moved.source).await;
        assert!(outline.contains(&format!(" {} root ", target.section_id)));
        assert!(
            outline
                .find(&parent.section_id)
                .expect("parent outline row")
                < outline.find(&target.section_id).expect("moved outline row"),
            "moved root section must retain its requested order"
        );
    }

    // Eligible candidate withdrawal: archive -> default rejection + archived-policy readback.
    let (repository, service, workspace, project, _) = publish_candidate_fixture().await;
    let candidate = service
        .store
        .planning_session_view(&workspace, &project)
        .await
        .expect("withdrawal session")
        .expect("withdrawal candidate");
    service
        .coordinator_submit(
            Parameters(FinalCoordinatorSubmitRequest {
                path: project.to_string(),
                session_id: Some(candidate.session_id),
                generation: candidate.generation,
                context_digest: candidate.context_digest,
                outcome: SubmissionOutcomeInput::PlanningSession(
                    PlanningSessionSubmitOutcome::WithdrawCandidate,
                ),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("matrix candidate withdrawal");
    let guard = public_planning_guard(&service, &repository.canonical_path(), &project).await;
    let withdrawn = public_section_selector(
        &service,
        &repository.canonical_path(),
        &project.to_string(),
        "Complete the planned outcome",
        DocumentSearchArchivedInput::Exclude,
    )
    .await;
    if SectionId::parse(&withdrawn.section_id).is_err() {
        acquisition_failures.push(format!(
            "withdrawn-returned draft returned {:?}",
            withdrawn.section_id
        ));
    } else {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: project.to_string(),
                    planning_session: Some(guard),
                    expected_generation: source_generation(&withdrawn.source),
                    document_operations: vec![DocumentEditInput::Archive {
                        section_id: withdrawn.section_id.clone(),
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("withdrawn public archive");
        let archived = public_section_selector(
            &service,
            &repository.canonical_path(),
            &project.to_string(),
            "Complete the planned outcome",
            DocumentSearchArchivedInput::Only,
        )
        .await;
        assert_eq!(archived.section_id, withdrawn.section_id);
        assert!(
            public_section_body(&service, &repository.canonical_path(), &archived, None)
                .await
                .is_err(),
            "default public read must reject archived section"
        );
        assert!(
            public_section_body(
                &service,
                &repository.canonical_path(),
                &archived,
                Some(DocumentSearchArchivedInput::Include),
            )
            .await
            .expect("archived-policy public read")
            .contains(&archived.section_id)
        );
    }

    // Planning-review changes requested: restore fixture-archived section -> active readback.
    let (repository, service, workspace, project, _) = publish_candidate_fixture().await;
    let review = service
        .store
        .next_action(&workspace, &project)
        .await
        .expect("matrix planning review");
    let assignment = service
        .checkout_action(
            review,
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("matrix planning review checkout");
    let prompt = frozen_prompt_for_assignment(&service, &workspace, &assignment).await;
    let finding_target = prompt
        .relevant_sections
        .first()
        .expect("matrix review target");
    service
        .submit(
            CoordinatorSubmitRequest {
                path: assignment.path,
                generation: assignment.generation,
                context_digest: assignment.context_digest,
                outcome: SubmissionOutcome::Returned,
                summary: None,
                review_report: Some(PlanningReviewReportInput {
                    disposition: PlanningReviewDispositionInput::ChangesRequested,
                    findings: vec![PlanningReviewFindingInput {
                        revision_path: finding_target.revision_path.clone(),
                        section_id: finding_target.section_id.clone(),
                        severity: FindingSeverityInput::High,
                        summary: "Restore the archived matrix fixture".into(),
                        detail: "The returned draft must expose its archived identity.".into(),
                    }],
                }),
            },
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("matrix changes-requested decision");
    let guard = public_planning_guard(&service, &repository.canonical_path(), &project).await;
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: project.to_string(),
                planning_session: Some(guard.clone()),
                expected_generation: 1,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 2,
                    heading: "Archived fixture".into(),
                    body: "Changes-requested archived fixture.".into(),
                    section_kind: SectionKindInput::Constraint,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("changes-requested fixture insert");
    let boundary = CoordinationCommandBoundary::new(service.store.clone());
    let document = boundary
        .read_document(
            caller_workspace(&repository.canonical_path())
                .await
                .workspace_key(),
            crate::coordination::role::DocumentReadRequest {
                path: project.to_string(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("changes-requested fixture document");
    let fixture_id = document
        .sections
        .iter()
        .find(|section| section.heading == "Archived fixture")
        .expect("changes-requested fixture section")
        .section_id
        .clone();
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: project.to_string(),
                planning_session: Some(guard.clone()),
                expected_generation: 2,
                document_operations: vec![DocumentEditInput::Archive {
                    section_id: fixture_id,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("changes-requested fixture archive");
    let archived = public_section_selector(
        &service,
        &repository.canonical_path(),
        &project.to_string(),
        "Changes-requested archived fixture",
        DocumentSearchArchivedInput::Only,
    )
    .await;
    if SectionId::parse(&archived.section_id).is_err() {
        acquisition_failures.push(format!(
            "changes-requested draft returned {:?}",
            archived.section_id
        ));
    } else {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: project.to_string(),
                    planning_session: Some(guard),
                    expected_generation: source_generation(&archived.source),
                    document_operations: vec![DocumentEditInput::Restore {
                        section_id: archived.section_id.clone(),
                        parent_section_id: None,
                        ordinal: 2,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("changes-requested public restore");
        let restored = public_section_selector(
            &service,
            &repository.canonical_path(),
            &project.to_string(),
            "Changes-requested archived fixture",
            DocumentSearchArchivedInput::Exclude,
        )
        .await;
        assert_eq!(restored.section_id, archived.section_id);
        assert!(
            public_section_body(&service, &repository.canonical_path(), &restored, None)
                .await
                .expect("restored public read")
                .contains("Changes-requested archived fixture.")
        );
    }

    // Direct reopen draft: public reopen + prompt + replace -> body readback.
    let (store, workspace, project, repository, _actor) = completed_fixture(1).await;
    let path = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[path];
    let service = service_for_store(store);
    let repository_path = repository
        .path()
        .canonicalize()
        .expect("matrix repository path");
    service
        .coordinator_reopen(
            Parameters(CoordinatorReopenRequest {
                path: path.into(),
                expected_generation: generation,
                reason: "exercise the public direct-reopen planning round trip".into(),
            }),
            caller_metadata(&repository_path),
        )
        .await
        .expect("matrix direct reopen");
    let guard = public_planning_guard(&service, &repository_path, &project).await;
    let reopened = public_section_selector(
        &service,
        &repository_path,
        path,
        "Complete P02",
        DocumentSearchArchivedInput::Exclude,
    )
    .await;
    if SectionId::parse(&reopened.section_id).is_err() {
        acquisition_failures.push(format!(
            "direct-reopen draft returned {:?}",
            reopened.section_id
        ));
    } else {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: Some(guard),
                    expected_generation: source_generation(&reopened.source),
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: reopened.section_id.clone(),
                        heading: "Objective".into(),
                        body: "Direct-reopen matrix replacement.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                caller_metadata(&repository_path),
            )
            .await
            .expect("direct-reopen public replacement");
        let readback = public_section_selector(
            &service,
            &repository_path,
            path,
            "Direct-reopen matrix replacement",
            DocumentSearchArchivedInput::Exclude,
        )
        .await;
        assert_eq!(readback.section_id, reopened.section_id);
        assert!(
            public_section_body(&service, &repository_path, &readback, None)
                .await
                .expect("direct-reopen public readback")
                .contains("Direct-reopen matrix replacement.")
        );
    }

    assert!(
        acquisition_failures.is_empty(),
        "every drafting-state row must acquire a canonical public section_id: {}",
        acquisition_failures.join("; ")
    );
}

#[tokio::test]
async fn planning_session_single_current_context_and_serial_creation_authority() {
    let (repository, service, workspace_id, project) = started_planning_fixture().await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let session = service
        .store
        .open_planning_session(
            &workspace_id,
            &project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("planning session");
    let authorization = CoordinatorCreateReference {
        session_id: session.session_id.clone(),
        project_path: session.project_path.clone(),
        generation: session.generation,
        context_digest: session.context_digest.clone(),
    };
    let first = create_hierarchy_item(
        &service,
        &repository,
        Some(&project.to_string()),
        "First initiative",
        1,
        Some(authorization.clone()),
    )
    .await
    .expect("first session allocation");
    let second = create_hierarchy_item(
        &service,
        &repository,
        Some(&project.to_string()),
        "Second initiative",
        first.workspace_cursor,
        Some(authorization.clone()),
    )
    .await
    .expect("serial session allocation");
    assert_eq!(first.path, "P01/I01");
    assert_eq!(second.path, "P01/I02");

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_planning_session_projection
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("session census");
    assert_eq!(
        rows.next()
            .await
            .expect("session row")
            .expect("session count")
            .get::<i64>(0)
            .expect("session count value"),
        1
    );
}

async fn publish_candidate_fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
    crate::coordination::role::PlanningSessionView,
) {
    let (repository, service, workspace_id, project) = started_planning_fixture().await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let session = service
        .store
        .open_planning_session(
            &workspace_id,
            &project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("planning session");
    let authorization = CoordinatorCreateReference {
        session_id: session.session_id.clone(),
        project_path: session.project_path.clone(),
        generation: session.generation,
        context_digest: session.context_digest.clone(),
    };
    create_hierarchy_item(
        &service,
        &repository,
        Some(&project.to_string()),
        "Initiative",
        1,
        Some(authorization.clone()),
    )
    .await
    .expect("initiative allocation");
    let initiative = HierarchyPath::parse("P01/I01").expect("initiative path");
    let mut revisions = Vec::new();
    for path in [&project, &initiative] {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: path.to_string(),
                    planning_session: Some(authorization.clone()),
                    expected_generation: 0,
                    document_operations: vec![DocumentEditInput::Insert {
                        parent_section_id: None,
                        ordinal: 1,
                        heading: "Outcome".into(),
                        body: "Complete the planned outcome.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                caller_metadata(&repository.canonical_path()),
            )
            .await
            .expect("planning draft edit");
        let result = service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::DocumentRevision {
                        path: path.to_string(),
                        expected_generation: 1,
                    },
                },
                &caller,
            )
            .await
            .expect("planning revision");
        let CoordinatorPublishResult::DocumentRevision(receipt) = result else {
            panic!("document publication returned an ordinary operation receipt");
        };
        revisions.push(receipt.revision_path);
    }
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: session.session_id.clone(),
                    generation: session.generation,
                    context_digest: session.context_digest.clone(),
                    repository_basis_digest: session.repository_basis_digest.clone(),
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("planning candidate");
    (repository, service, workspace_id, project, session)
}

#[tokio::test]
async fn candidate_review_is_immutable_and_rejects_draft_mutations() {
    let (repository, service, workspace_id, project, session) = publish_candidate_fixture().await;
    let candidate = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .expect("session view")
        .expect("candidate session");
    assert_eq!(
        candidate.state,
        crate::coordination::role::PlanningSessionStateInput::CandidateReview
    );
    let frozen_candidate = candidate
        .candidate_snapshot
        .clone()
        .expect("candidate snapshot");

    let denied = create_hierarchy_item(
        &service,
        &repository,
        Some(&project.to_string()),
        "Forbidden while reviewed",
        2,
        Some(CoordinatorCreateReference {
            session_id: session.session_id.clone(),
            project_path: session.project_path.clone(),
            generation: session.generation,
            context_digest: session.context_digest.clone(),
        }),
    )
    .await
    .expect_err("candidate review must reject allocation");
    assert!(matches!(
        denied,
        ToolError::Authority(_) | ToolError::Control(_)
    ));
    let after = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .expect("session view")
        .expect("candidate session");
    assert_eq!(after.candidate_snapshot, Some(frozen_candidate));
    assert_eq!(after.generation, candidate.generation);
    assert_eq!(after.context_digest, candidate.context_digest);

    let immutable_selector = public_section_selector(
        &service,
        &repository.canonical_path(),
        &project.to_string(),
        "Complete the planned outcome",
        DocumentSearchArchivedInput::Exclude,
    )
    .await;
    let edit_denied = service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: project.to_string(),
                planning_session: Some(CoordinatorCreateReference {
                    session_id: candidate.session_id.clone(),
                    project_path: candidate.project_path.clone(),
                    generation: candidate.generation,
                    context_digest: candidate.context_digest.clone(),
                }),
                expected_generation: source_generation(&immutable_selector.source),
                document_operations: vec![DocumentEditInput::Replace {
                    section_id: immutable_selector.section_id,
                    heading: "Outcome".into(),
                    body: "Candidate review must remain immutable.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await;
    assert!(
        edit_denied.is_err(),
        "candidate review must reject document edits"
    );
}

#[tokio::test]
async fn unreserved_candidate_withdrawal_resumes_draft_and_loses_race_to_review() {
    let (repository, service, workspace_id, project, _opened) = publish_candidate_fixture().await;
    let candidate = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .expect("session view")
        .expect("candidate session");
    let request = FinalCoordinatorSubmitRequest {
        path: project.to_string(),
        session_id: Some(candidate.session_id.clone()),
        generation: candidate.generation,
        context_digest: candidate.context_digest.clone(),
        outcome: SubmissionOutcomeInput::PlanningSession(
            PlanningSessionSubmitOutcome::WithdrawCandidate,
        ),
    };
    let response = service
        .coordinator_submit(
            Parameters(request.clone()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("withdraw unreserved candidate");
    let response = response.structured_content.expect("withdrawal receipt");
    assert_eq!(response["detail"], "candidate_withdrawn");
    assert_eq!(response["state"], "drafting");
    assert_eq!(response["session_id"], candidate.session_id);
    assert_eq!(response["generation"], candidate.generation + 1);
    assert_ne!(response["context_digest"], candidate.context_digest);
    let retry = service
        .coordinator_submit(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("exact withdrawal retry");
    assert_eq!(retry.structured_content.expect("retry receipt"), response);

    let (race_repository, race_service, race_workspace, race_project, _) =
        publish_candidate_fixture().await;
    let race_candidate = race_service
        .store
        .planning_session_view(&race_workspace, &race_project)
        .await
        .expect("race session view")
        .expect("race candidate session");
    let review = race_service
        .store
        .next_action(&race_workspace, &race_project)
        .await
        .expect("pending planning review");
    race_service
        .checkout_action(
            review,
            &caller_workspace(&race_repository.canonical_path()).await,
        )
        .await
        .expect("review checkout wins race");
    let denied = race_service
        .coordinator_submit(
            Parameters(FinalCoordinatorSubmitRequest {
                path: race_project.to_string(),
                session_id: Some(race_candidate.session_id.clone()),
                generation: race_candidate.generation,
                context_digest: race_candidate.context_digest.clone(),
                outcome: SubmissionOutcomeInput::PlanningSession(
                    PlanningSessionSubmitOutcome::WithdrawCandidate,
                ),
            }),
            caller_metadata(&race_repository.canonical_path()),
        )
        .await;
    assert!(denied.is_err(), "reserved review must defeat withdrawal");
    assert_eq!(
        race_service
            .store
            .planning_session_view(&race_workspace, &race_project)
            .await
            .expect("race session readback")
            .expect("candidate remains current"),
        race_candidate
    );
}

#[tokio::test]
async fn returned_planning_session_archives_only_session_allocations_and_keeps_history() {
    let (repository, service, workspace_id, project) = started_planning_fixture().await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let session = service
        .store
        .open_planning_session(
            &workspace_id,
            &project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("planning session");
    create_hierarchy_item(
        &service,
        &repository,
        Some(&project.to_string()),
        "Abandoned initiative",
        1,
        Some(CoordinatorCreateReference {
            session_id: session.session_id.clone(),
            project_path: session.project_path.clone(),
            generation: session.generation,
            context_digest: session.context_digest.clone(),
        }),
    )
    .await
    .expect("session allocation");
    let request = FinalCoordinatorSubmitRequest {
        path: project.to_string(),
        session_id: Some(session.session_id.clone()),
        generation: session.generation,
        context_digest: session.context_digest.clone(),
        outcome: SubmissionOutcomeInput::PlanningSession(
            PlanningSessionSubmitOutcome::ReturnPlanningSession,
        ),
    };
    let returned = service
        .coordinator_submit(
            Parameters(request.clone()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("return planning session")
        .structured_content
        .expect("return receipt");
    let retry = service
        .coordinator_submit(
            Parameters(request.clone()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("exact return retry")
        .structured_content
        .expect("return retry receipt");
    assert_eq!(retry, returned);
    assert!(
        service
            .store
            .planning_session_view(&workspace_id, &project)
            .await
            .expect("session view")
            .is_none()
    );
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT entity.archived, history.disposition,
                    (SELECT COUNT(*) FROM coordination_planning_session_history
                     WHERE workspace_id = ? AND session_id = ?)
             FROM coordination_entity_projection entity
             JOIN coordination_allocation_history history
               ON history.workspace_id = entity.workspace_id
              AND history.canonical_path = entity.canonical_path
             WHERE entity.workspace_id = ? AND entity.canonical_path = 'P01/I01'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(session.session_id),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await
        .expect("abandoned allocation readback");
    let row = rows
        .next()
        .await
        .expect("row read")
        .expect("allocation row");
    assert_eq!(row.get::<i64>(0).expect("archived"), 1);
    assert_eq!(row.get::<String>(1).expect("disposition"), "active");
    assert_eq!(row.get::<i64>(2).expect("history count"), 2);
    service
        .store
        .rebuild_projections()
        .await
        .expect("returned planning session replay");
    let replay_retry = service
        .coordinator_submit(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("exact return retry after replay")
        .structured_content
        .expect("replayed return receipt");
    assert_eq!(replay_retry, returned);
    assert!(
        service
            .store
            .planning_session_view(&workspace_id, &project)
            .await
            .expect("replayed session view")
            .is_none()
    );
}

#[tokio::test]
async fn planning_publication_requires_current_guard_and_preserves_retry_atomicity() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("accepted planning snapshot");
    let revisions = snapshot
        .revisions()
        .iter()
        .map(|(_, revision)| revision.clone())
        .collect::<Vec<_>>();
    let absent_command = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace_id.clone(),
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("planning publication cursor"),
        project.clone(),
        revisions.clone(),
    )
    .expect("planning publication command");
    let absent_before =
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await;
    let absent = service
        .store
        .publish_planning_candidate(
            absent_command,
            "missing-planning-session",
            1,
            &ContextDigest::parse(sha256::digest_hex(b"missing planning context"))
                .expect("missing planning context digest"),
            &ContentDigest::parse(sha256::digest_hex(b"missing repository basis"))
                .expect("missing repository basis digest"),
        )
        .await;
    assert!(matches!(absent, Err(LifecycleError::StaleContext)));
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        absent_before
    );

    let session = service
        .store
        .open_planning_session(
            &workspace_id,
            &project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("current planning session");
    let context_digest =
        ContextDigest::parse(&session.context_digest).expect("current planning context");
    let repository_basis = ContentDigest::parse(&session.repository_basis_digest)
        .expect("current planning repository basis");
    let revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "Guarded planning publication replacement.",
    )
    .await
    .into_iter()
    .map(|revision| RevisionPath::parse(&revision).expect("replacement revision path"))
    .collect::<Vec<_>>();
    let command_id = CommandId::generate();
    let command = NormalizedPublishSnapshot::new(
        command_id.clone(),
        workspace_id.clone(),
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("guarded publication cursor"),
        project.clone(),
        revisions.clone(),
    )
    .expect("guarded planning publication command");
    let guarded_before =
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await;
    let stale = service
        .store
        .publish_planning_candidate(
            command.clone(),
            &session.session_id,
            session.generation + 1,
            &context_digest,
            &repository_basis,
        )
        .await;
    assert!(matches!(stale, Err(LifecycleError::StaleContext)));
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        guarded_before
    );
    let wrong_basis = service
        .store
        .publish_planning_candidate(
            command.clone(),
            &session.session_id,
            session.generation,
            &context_digest,
            &ContentDigest::parse(sha256::digest_hex(b"wrong repository basis"))
                .expect("wrong repository basis digest"),
        )
        .await;
    assert!(matches!(wrong_basis, Err(LifecycleError::StaleContext)));
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        guarded_before
    );

    let published = service
        .store
        .publish_planning_candidate(
            command.clone(),
            &session.session_id,
            session.generation,
            &context_digest,
            &repository_basis,
        )
        .await
        .expect("guarded planning publication");
    let published_state =
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await;
    let exact_retry = service
        .store
        .publish_planning_candidate(
            command,
            &session.session_id,
            session.generation,
            &context_digest,
            &repository_basis,
        )
        .await
        .expect("exact planning publication retry");
    assert_eq!(exact_retry, published);
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        published_state
    );

    let duplicate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace_id.clone(),
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("duplicate publication cursor"),
        project.clone(),
        revisions.clone(),
    )
    .expect("duplicate planning publication command");
    let duplicate = service
        .store
        .publish_planning_candidate(
            duplicate,
            &session.session_id,
            session.generation,
            &context_digest,
            &repository_basis,
        )
        .await;
    assert!(matches!(
        duplicate,
        Err(LifecycleError::PlanningCandidateActive(_))
    ));
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        published_state
    );

    let changed = NormalizedPublishSnapshot::new(
        command_id,
        workspace_id.clone(),
        guarded_before.core_cursor,
        project.clone(),
        revisions[..revisions.len() - 1].to_vec(),
    )
    .expect("changed planning publication retry");
    assert!(
        service
            .store
            .publish_planning_candidate(
                changed,
                &session.session_id,
                session.generation,
                &context_digest,
                &repository_basis,
            )
            .await
            .is_err(),
        "changed occupied retry must fail"
    );
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        published_state
    );
}

#[tokio::test]
async fn planning_candidate_publish_requires_project_quiescence() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let implementation = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("implementation action");
    let assignment = service
        .checkout_action(implementation, &caller)
        .await
        .expect("active implementation checkout");
    let session = service
        .store
        .open_planning_session(
            &workspace_id,
            &project,
            caller.repository_directory(),
            caller.observation().worktree_root(),
        )
        .await
        .expect("active replanning session");
    let snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("accepted snapshot");
    let active_before =
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await;
    let blocked = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: session.session_id.clone(),
                    generation: session.generation,
                    context_digest: session.context_digest.clone(),
                    repository_basis_digest: session.repository_basis_digest.clone(),
                    revisions: snapshot
                        .revisions()
                        .iter()
                        .map(|(_, revision)| revision.to_string())
                        .collect(),
                },
            },
            &caller,
        )
        .await
        .expect_err("active assignment must block planning publication");
    assert!(
        tool_failure_json(blocked)["message"]
            .as_str()
            .expect("failure message")
            .contains("quiescence")
    );
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        active_before
    );
    let current = service
        .store
        .current_action_any_role(
            &workspace_id,
            &HierarchyPath::parse(&assignment.path).expect("assignment path"),
        )
        .await
        .expect("active assignment remains checked out")
        .0;
    assert_eq!(current.generation, assignment.generation);
    assert_eq!(current.state, StoredAssignmentState::CheckedOut);

    submit_outcome(&service, &assignment, SubmissionOutcome::Blocked)
        .await
        .expect("record blocked assignment");
    let blocked_before =
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await;
    let blocked_again = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: session.session_id,
                    generation: session.generation,
                    context_digest: session.context_digest,
                    repository_basis_digest: session.repository_basis_digest,
                    revisions: snapshot
                        .revisions()
                        .iter()
                        .map(|(_, revision)| revision.to_string())
                        .collect(),
                },
            },
            &caller,
        )
        .await
        .expect_err("blocked assignment must block planning publication");
    assert!(
        tool_failure_json(blocked_again)["message"]
            .as_str()
            .expect("blocked failure message")
            .contains("blocked")
    );
    assert_eq!(
        PlanningPublicationAtomicState::capture(&service.store, &workspace_id, &project).await,
        blocked_before
    );
    let current = service
        .store
        .current_action_any_role(
            &workspace_id,
            &HierarchyPath::parse(&assignment.path).expect("assignment path"),
        )
        .await
        .expect("blocked assignment remains current")
        .0;
    assert_eq!(current.state, StoredAssignmentState::Blocked);
}
