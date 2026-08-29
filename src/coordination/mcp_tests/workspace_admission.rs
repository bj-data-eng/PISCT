use super::support::*;
use super::*;

#[test]
fn admin_import_io_errors_distinguish_unreadable_from_transient_backend_failure() {
    let unreadable = classify_import_io(
        std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        "manifest.json".into(),
    );
    assert_eq!(unreadable.code(), "unreadable_input");
    assert!(!unreadable.retryable());
    assert_eq!(
        unreadable.public_message(),
        "bootstrap input 'manifest.json' is not readable"
    );

    for kind in [
        std::io::ErrorKind::Interrupted,
        std::io::ErrorKind::WouldBlock,
        std::io::ErrorKind::TimedOut,
        std::io::ErrorKind::Other,
    ] {
        let transient = classify_import_io(std::io::Error::from(kind), "manifest.json".into());
        assert_eq!(transient.code(), "backend_error");
        assert!(transient.retryable());
        assert_eq!(
            transient.public_message(),
            "bootstrap input 'manifest.json' could not be read because a runtime or resource is temporarily unavailable"
        );
    }
}

#[tokio::test]
async fn start_decisions_preserve_wire_result_and_execution_binding() {
    for explicit in [false, true] {
        let owner_repository = SubmitRepository::new();
        owner_repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
        owner_repository.commit_all("owner workspace");
        let service = provenance_bound_test_service().await;
        let owner = caller_workspace(&owner_repository.canonical_path()).await;
        let owner_workspace = service
            .create_test_project(&owner)
            .await
            .expect("owner project");

        let execution_repository = explicit.then(|| {
            let repository = SubmitRepository::new();
            repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
            repository.commit_all("execution workspace");
            repository
        });
        let execution = match execution_repository.as_ref() {
            Some(repository) => {
                let caller = caller_workspace(&repository.canonical_path()).await;
                service
                    .create_test_project(&caller)
                    .await
                    .expect("explicit execution workspace");
                caller
            }
            None => owner.clone(),
        };

        if explicit {
            let events_before = service.store.event_count().await.expect("events before");
            let rejected = match service
                .coordinator_start(
                    Parameters(CoordinatorStartRequest {
                        path: "P01".into(),
                        execution_workspace: Some("not-a-provenance-key".into()),
                    }),
                    caller_metadata(&owner_repository.canonical_path()),
                )
                .await
            {
                Ok(_) => panic!("malformed explicit execution workspace was accepted"),
                Err(error) => error,
            };
            let failure = tool_failure_json(rejected);
            assert_eq!(failure["code"], "invalid_input");
            assert_eq!(failure["retryable"], false);
            assert_eq!(
                service.store.event_count().await.expect("events after"),
                events_before,
                "rejected explicit selection mutated lifecycle state"
            );
        }

        let result = service
            .coordinator_start(
                Parameters(CoordinatorStartRequest {
                    path: "P01".into(),
                    execution_workspace: explicit
                        .then(|| execution.provenance_key().as_str().to_owned()),
                }),
                caller_metadata(&owner_repository.canonical_path()),
            )
            .await
            .expect("selected execution workspace starts project")
            .0;
        assert_eq!(result.path, "P01");
        assert_eq!(result.operation, "coordinator_start");
        assert_eq!(result.workspace_cursor, 1);
        assert_eq!(result.detail, "accepted");

        let connection = service.store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT project_repository.execution_provenance_key
                 FROM coordination_entity_projection entity
                 JOIN coordination_project_repository_projection project_repository
                   ON project_repository.project_entity_id = entity.entity_id
                 WHERE entity.workspace_id = ? AND entity.canonical_path = 'P01'",
                vec![Value::Text(owner_workspace.to_string())],
            )
            .await
            .expect("execution binding query");
        assert_eq!(
            rows.next()
                .await
                .expect("execution binding row")
                .expect("execution binding")
                .get::<String>(0)
                .expect("execution provenance"),
            execution.provenance_key().as_str()
        );
        assert!(rows.next().await.expect("one execution binding").is_none());
    }
}

#[derive(Debug, PartialEq, Eq)]
struct RecoveryProjection {
    role: Vec<u8>,
    assignments: Vec<u8>,
    cursor: u64,
    reservation: Option<AssignmentId>,
}

async fn recovery_projection(fixture: &AcceptedRecoveryFixture) -> RecoveryProjection {
    RecoveryProjection {
        role: fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection"),
        assignments: fixture
            .service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignment projection"),
        cursor: fixture
            .service
            .store
            .core_workspace_cursor(&fixture.workspace_id)
            .await
            .expect("workspace cursor"),
        reservation: fixture
            .service
            .store
            .active_git_reservation(&fixture.workspace_id, &fixture.repository.canonical_path())
            .await
            .expect("active reservation"),
    }
}

pub(super) async fn import_submit_project_with_entries(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    entries: Vec<(String, Vec<u8>)>,
    caller: &CallerWorkspace,
) {
    let packet =
        BootstrapPacket::from_entries("P02-coordination-plane".into(), project.clone(), entries)
            .expect("bootstrap packet");
    service
        .store
        .execute(&NormalizedCommand::BootstrapImport(
            super::super::super::bootstrap::NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                packet,
                caller.repository_directory().clone(),
            ),
        ))
        .await
        .expect("bootstrap import");
}

fn role_metadata_without_workspace() -> CallerMetadata {
    CallerMetadata::without_turn_metadata()
}

fn guarded_recovery_operations(fixture: &AcceptedRecoveryFixture) -> [AdminCorrectionOperation; 2] {
    [
        AdminCorrectionOperation::ReopenAccepted {
            path: fixture.assignment.path.clone(),
            generation: fixture.assignment.generation,
            context_digest: fixture.assignment.context_digest.clone(),
            reason: "reopen accepted review".into(),
        },
        AdminCorrectionOperation::ResolveFinding {
            path: fixture.assignment.path.clone(),
            generation: fixture.assignment.generation,
            context_digest: fixture.assignment.context_digest.clone(),
            finding_id: fixture.finding_id.clone(),
            reason: "resolve review finding".into(),
        },
    ]
}

async fn assert_recovery_rejected(
    fixture: &AcceptedRecoveryFixture,
    linked: &Path,
    correction: AdminCorrectionOperation,
    before: &RecoveryProjection,
) {
    let error = fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest { correction }),
            caller_metadata(linked),
        )
        .await
        .err()
        .expect("another linked worktree must not apply accepted recovery");
    assert_eq!(
        error.into_failure().message,
        "assignment is reserved to a different canonical worktree"
    );
    assert_eq!(&recovery_projection(fixture).await, before);
    assert_eq!(
        finding_disposition(&fixture.service.store, &fixture.finding_id).await,
        "open"
    );
}

async fn assert_reopened_projection(fixture: &AcceptedRecoveryFixture) {
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT generation, state, action_kind, lifecycle_stage
             FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ?
               AND invalidated_sequence IS NULL
             ORDER BY generation DESC, precedence, action_id LIMIT 1",
            vec![
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(fixture.assignment.path.clone()),
            ],
        )
        .await
        .expect("reopened action query");
    let row = rows
        .next()
        .await
        .expect("reopened action row")
        .expect("reopened action exists");
    let generation = u64::try_from(row.get::<i64>(0).expect("reopened generation"))
        .expect("nonnegative generation");
    assert_eq!(
        generation,
        fixture
            .assignment
            .generation
            .checked_add(1)
            .expect("next generation")
    );
    assert_eq!(row.get::<String>(1).expect("reopened state"), "pending");
    assert_eq!(
        row.get::<String>(2).expect("reopened action kind"),
        "implement"
    );
    assert_eq!(
        row.get::<String>(3).expect("reopened lifecycle stage"),
        "implementation"
    );
    let project = HierarchyPath::parse("P02").expect("project path");
    assert_eq!(
        fixture
            .service
            .store
            .lifecycle_status(&fixture.workspace_id, &project)
            .await
            .expect("reopened lifecycle")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::Implementation
    );
    let next = fixture
        .service
        .store
        .next_action(&fixture.workspace_id, &project)
        .await
        .expect("reopened implementation is eligible");
    assert_eq!(next.action, StoredActionKind::Implement);
    assert_eq!(next.target_path.to_string(), fixture.assignment.path);
}

async fn import_receipt_identity(
    store: &CoordinationStore,
    provenance: &WorkspaceProvenanceKey,
) -> Option<(String, String, String, String)> {
    let connection = store.database.connect().expect("receipt connection");
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, incarnation, event_id, result_json
             FROM coordination_import_receipts
             WHERE provenance_key = ?
             LIMIT 1",
            vec![Value::Text(provenance.as_str().to_owned())],
        )
        .await
        .expect("receipt identity query");
    rows.next().await.expect("receipt identity row").map(|row| {
        (
            row.get::<String>(0).expect("receipt workspace"),
            row.get::<String>(1).expect("receipt incarnation"),
            row.get::<String>(2).expect("receipt event"),
            row.get::<String>(3).expect("receipt result"),
        )
    })
}

async fn planning_section_contents(store: &CoordinationStore, workspace_id: &str) -> Vec<String> {
    let connection = store
        .database
        .connect()
        .expect("planning-content connection");
    let queries = [
        (
            "mutable",
            "SELECT json_array(
                        entity.canonical_path, section.section_id,
                        COALESCE(section.parent_section_id, ''), section.ordinal,
                        section.heading, section.body, section.section_kind, section.archived
                    )
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
              AND document.workspace_id = section.workspace_id
             JOIN coordination_entity_projection entity
               ON entity.entity_id = document.entity_id
              AND entity.workspace_id = document.workspace_id
             WHERE section.workspace_id = ?
             ORDER BY entity.canonical_path, section.ordinal, section.section_id",
        ),
        (
            "immutable",
            "SELECT json_array(
                        revision.revision_path, revision.entity_path, section.section_id,
                        COALESCE(section.parent_section_id, ''), section.ordinal,
                        section.heading, section.body, section.section_kind, section.archived
                    )
             FROM coordination_revision_sections section
             JOIN coordination_document_revisions revision
               ON revision.revision_id = section.revision_id
             JOIN coordination_document_sections mutable_section
               ON mutable_section.workspace_id = revision.workspace_id
              AND mutable_section.document_id = revision.document_id
              AND mutable_section.section_id = section.section_id
             WHERE revision.workspace_id = ?
             ORDER BY revision.revision_path, section.ordinal, section.section_id",
        ),
    ];
    let mut contents = Vec::new();
    for (kind, query) in queries {
        let mut rows = connection
            .sql_query(query, vec![Value::Text(workspace_id.to_owned())])
            .await
            .expect("planning-content query");
        while let Some(row) = rows.next().await.expect("planning-content row") {
            contents.push(format!(
                "{kind}\0{}",
                row.get::<String>(0).expect("planning-content JSON")
            ));
        }
    }
    contents
}

async fn caller_failure_for(
    service: &CoordinationService,
    metadata: CallerMetadata,
) -> ToolFailure {
    let before = service.store.event_count().await.expect("events before");
    let failure = match service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: "P01".into(),
                execution_workspace: None,
            }),
            metadata,
        )
        .await
    {
        Ok(_) => panic!("caller resolution must fail"),
        Err(error) => error.into_failure(),
    };
    assert_eq!(
        service.store.event_count().await.expect("events after"),
        before,
        "caller-resolution failure mutated coordination state"
    );
    failure
}

#[tokio::test]
async fn cross_workspace_result_and_retry_survive_planning_session_return() {
    let (actor_repository, service, _actor_workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let actor_worktree = actor_repository.add_worktree();
    let actor = caller_workspace(&actor_worktree).await;

    let target_repository = SubmitRepository::new();
    target_repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    target_repository.commit_all("cross-workspace target");
    let target = caller_workspace(&target_repository.canonical_path()).await;
    let target_workspace_id = service
        .create_test_project(&target)
        .await
        .expect("target workspace");
    import_submit_project_with_entries(
        &service,
        &target_workspace_id,
        &project,
        bootstrap_entries(),
        &actor,
    )
    .await;
    service
        .store
        .start_project_lifecycle_in(&target_workspace_id, &project, actor.provenance_key())
        .await
        .expect("target lifecycle");
    let creation =
        planning_context_for_caller(&service, &target_workspace_id, &project, &actor).await;
    let authorization = creation.authorization;
    let cursor = creation.expected_workspace_cursor;

    let request = CoordinatorCreateRequest::Allocate {
        parent: Some("P02".into()),
        title: "Cross Workspace Initiative".into(),
        expected_workspace_cursor: cursor,
        authorization: Some(authorization.clone()),
    };
    let original = service
        .coordinator_create(
            Parameters(request.clone()),
            CallerMetadata::for_worktree(&actor_worktree),
        )
        .await
        .expect("cross-workspace create")
        .0;
    let CoordinatorCreateResult::Allocated(original) = original else {
        unreachable!("ordinary allocation returned materialization receipt")
    };
    assert_eq!(original.actor_workspace, actor.provenance_key().clone());
    assert_eq!(original.target_workspace, target.provenance_key().clone());
    assert_ne!(original.actor_workspace, original.target_workspace);
    assert_eq!(original.path, "P02/I02");

    service
        .coordinator_submit(
            Parameters(FinalCoordinatorSubmitRequest {
                path: project.to_string(),
                session_id: Some(authorization.session_id.clone()),
                generation: authorization.generation,
                context_digest: authorization.context_digest.clone(),
                outcome: SubmissionOutcomeInput::PlanningSession(
                    PlanningSessionSubmitOutcome::ReturnPlanningSession,
                ),
            }),
            CallerMetadata::for_worktree(&actor_worktree),
        )
        .await
        .expect("return cross-workspace planning session");
    let events_after_original = service.store.event_count().await.expect("event count");
    let changed = match service
        .coordinator_create(
            Parameters(CoordinatorCreateRequest::Allocate {
                parent: Some("P02".into()),
                title: "Changed After Assignment Advance".into(),
                expected_workspace_cursor: original.workspace_cursor,
                authorization: Some(authorization.clone()),
            }),
            CallerMetadata::for_worktree(&actor_worktree),
        )
        .await
    {
        Ok(_) => panic!("changed intent must revalidate the current planning session"),
        Err(error) => error,
    };
    assert_eq!(tool_failure_json(changed)["code"], "authorization_denied");
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        events_after_original
    );
    let retry = service
        .coordinator_create(
            Parameters(request),
            CallerMetadata::for_worktree(&actor_worktree),
        )
        .await
        .expect("cross-workspace exact retry")
        .0;
    let CoordinatorCreateResult::Allocated(retry) = retry else {
        unreachable!("ordinary retry returned materialization receipt")
    };
    assert_eq!(
        serde_json::to_vec(&retry).expect("retry bytes"),
        serde_json::to_vec(&original).expect("original bytes")
    );
    actor_repository.remove_worktree(&actor_worktree);
}

#[tokio::test]
async fn invalid_packet_does_not_register_a_missing_workspace() {
    let repository = SubmitRepository::new();
    repository.write_project_entries(
        "P01-strict-import",
        vec![
            super::super::super::bootstrap_tests::project_entry("P01"),
            ("manifest.json".into(), b"{}".to_vec()),
        ],
    );
    repository.commit_all("invalid strict packet");
    let service = provenance_bound_test_service().await;

    let result = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await;
    let failure = match result {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("invalid manifest must fail before transaction"),
    };
    assert_eq!(
        (failure.code, failure.retryable),
        ("malformed_input", false)
    );
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        0,
        "packet failure must precede workspace registration"
    );
    assert!(
        service
            .store
            .workspace_for_repository(
                caller_workspace(&repository.canonical_path())
                    .await
                    .repository_directory()
                    .as_str()
            )
            .await
            .expect("workspace lookup")
            .is_none()
    );
}

#[tokio::test]
async fn admin_import_classifies_missing_and_wrong_kind_sources_without_host_paths() {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("import error fixture");
    let service = provenance_bound_test_service().await;
    let repository_path = repository.canonical_path();

    let missing = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-missing".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository_path),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("missing plans directory must fail"),
    };
    let missing = tool_failure_json(missing);
    assert_eq!(missing["code"], "missing_input");
    assert_eq!(missing["retryable"], false);
    assert_eq!(
        missing["message"],
        "bootstrap input 'plans/' does not exist"
    );
    assert!(
        !missing["message"]
            .as_str()
            .expect("missing message")
            .contains(&repository_path.to_string_lossy().to_string())
    );

    fs::create_dir_all(repository.root.join("plans")).expect("plans directory");
    fs::write(
        repository.root.join("plans/P01-regular-file"),
        "not a directory\n",
    )
    .expect("wrong-kind import source");
    repository.commit_all("wrong-kind import fixture");
    let wrong_kind = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-regular-file".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository_path),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("regular file project source must fail"),
    };
    let wrong_kind = tool_failure_json(wrong_kind);
    assert_eq!(wrong_kind["code"], "wrong_input_kind");
    assert_eq!(wrong_kind["retryable"], false);
    assert_eq!(
        wrong_kind["message"],
        "bootstrap input 'plans/P01-regular-file' has the wrong file kind: expected a real directory"
    );
    assert_eq!(service.store.event_count().await.expect("event count"), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn admin_import_rejects_project_and_nested_symlinks_as_wrong_kind() {
    use std::os::unix::fs::symlink;

    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    let plans = repository.root.join("plans");
    let target = repository.root.join("import-target");
    fs::create_dir_all(&plans).expect("plans directory");
    fs::create_dir_all(&target).expect("symlink target");
    symlink(&target, plans.join("P01-project-link")).expect("project symlink");
    repository.commit_all("project symlink fixture");
    let service = provenance_bound_test_service().await;

    let project_link = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-project-link".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("project symlink must fail"),
    };
    let project_link = tool_failure_json(project_link);
    assert_eq!(project_link["code"], "wrong_input_kind");
    assert_eq!(project_link["retryable"], false);

    fs::remove_file(plans.join("P01-project-link")).expect("remove project symlink");
    let entries = super::super::super::bootstrap_tests::strict_entries(
        "P01",
        vec![super::super::super::bootstrap_tests::project_entry("P01")],
        Vec::new(),
    );
    repository.write_project_entries("P01-nested-link", entries);
    symlink(&target, plans.join("P01-nested-link/initiatives")).expect("nested symlink");
    repository.commit_all("nested symlink fixture");
    let nested_link = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-nested-link".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("nested symlink must fail"),
    };
    let nested_link = tool_failure_json(nested_link);
    assert_eq!(nested_link["code"], "wrong_input_kind");
    assert_eq!(nested_link["retryable"], false);
    assert_eq!(
        nested_link["message"],
        "bootstrap input 'initiatives' has the wrong file kind: symlinks are not importable"
    );
    assert_eq!(service.store.event_count().await.expect("event count"), 0);
}

#[tokio::test]
async fn admin_import_classifies_missing_manifest_as_missing_input() {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    let mut entries = super::super::super::bootstrap_tests::strict_entries(
        "P01",
        vec![super::super::super::bootstrap_tests::project_entry("P01")],
        Vec::new(),
    );
    entries.retain(|(path, _)| path != "manifest.json");
    repository.write_project_entries("P01-strict-import", entries);
    repository.commit_all("manifest-less packet");
    let service = provenance_bound_test_service().await;

    let failure = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("missing manifest must fail"),
    };
    let failure = tool_failure_json(failure);
    assert_eq!(failure["code"], "missing_input");
    assert_eq!(failure["retryable"], false);
    assert_eq!(
        failure["message"],
        "bootstrap input 'manifest.json' does not exist"
    );
    assert_eq!(service.store.event_count().await.expect("event count"), 0);
}

#[tokio::test]
async fn missing_workspace_gap_rolls_back_every_private_bootstrap_effect() {
    let repository = SubmitRepository::new();
    repository.write_project_entries(
        "P02-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P02",
            vec![super::super::super::bootstrap_tests::project_entry("P02")],
            Vec::new(),
        ),
    );
    repository.commit_all("normalized packet with an allocation gap");
    let service = provenance_bound_test_service().await;
    let caller = caller_workspace(&repository.canonical_path()).await;

    let failure = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P02-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("missing P01 evidence must reject the transaction"),
    };
    assert_eq!((failure.code, failure.retryable), ("invalid_input", false));
    assert!(
        service
            .store
            .workspace_for_repository(caller.repository_directory().as_str())
            .await
            .expect("workspace lookup")
            .is_none()
    );

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_workspace_runtime),
                (SELECT COUNT(*) FROM coordination_workspace_cursor),
                (SELECT COUNT(*) FROM coordination_allocation_history),
                (SELECT COUNT(*) FROM coordination_entity_projection),
                (SELECT COUNT(*) FROM coordination_document_projection),
                (SELECT COUNT(*) FROM coordination_document_revisions),
                (SELECT COUNT(*) FROM coordination_planning_snapshots),
                (SELECT COUNT(*) FROM coordination_events),
                (SELECT COUNT(*) FROM coordination_import_receipts)",
            Vec::<Value>::new(),
        )
        .await
        .expect("rollback state query");
    let row = rows
        .next()
        .await
        .expect("rollback state row")
        .expect("rollback state");
    for index in 0..9 {
        assert_eq!(
            row.get::<i64>(index).expect("rollback count"),
            0,
            "failed import left state in count column {index}"
        );
    }
}

#[tokio::test]
async fn missing_workspace_import_is_one_atomic_cursor_one_effect() {
    let repository = SubmitRepository::new();
    repository.write_project_entries(
        "P01-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P01",
            vec![super::super::super::bootstrap_tests::project_entry("P01")],
            Vec::new(),
        ),
    );
    repository.commit_all("strict import packet");
    let service = provenance_bound_test_service().await;
    let caller = caller_workspace(&repository.canonical_path()).await;

    let result = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("missing-workspace import")
        .0;
    assert_eq!(result.workspace, caller.provenance_key().clone());
    assert_eq!(result.workspace_cursor, 1);
    assert_eq!(result.project_path, "P01");
    assert!(result.packet_digest.starts_with("sha256:"));
    assert_eq!(result.document_count, 1);
    assert_eq!(result.retired_allocation_count, 0);
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        1,
        "workspace bootstrap and packet must share one BootstrapImported event"
    );
    let runtime = service
        .store
        .workspace_for_repository(caller.repository_directory().as_str())
        .await
        .expect("workspace lookup")
        .expect("workspace runtime");
    assert_eq!(runtime.workspace_key(), caller.workspace_key());

    let collision = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 1,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("a new intent cannot replace the committed project"),
    };
    assert_eq!(
        (collision.code, collision.retryable),
        ("coordination_rejected", false)
    );
    assert_eq!(service.store.event_count().await.expect("events"), 1);

    repository.write_project_entries(
        "P02-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P02",
            vec![super::super::super::bootstrap_tests::project_entry("P02")],
            Vec::new(),
        ),
    );
    repository.commit_all("second strict import packet");
    let second = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P02-strict-import".into(),
                expected_workspace_cursor: 1,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("active-workspace import")
        .0;
    assert_eq!(second.workspace_cursor, 2);
    assert_eq!(second.project_path, "P02");

    let stale = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P02-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("new intent with stale cursor"),
    };
    assert_eq!((stale.code, stale.retryable), ("stale_generation", true));
    assert_eq!(stale.expected_generation, Some(0));
    assert_eq!(stale.observed_generation, Some(2));

    let retry = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("exact retry after later import")
        .0;
    assert_eq!(
        serde_json::to_vec(&retry).expect("retry bytes"),
        serde_json::to_vec(&result).expect("original bytes")
    );
    assert_eq!(service.store.event_count().await.expect("events"), 2);

    service
        .store
        .rebuild_projections()
        .await
        .expect("single-event bootstrap and import receipt replay");
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT cursor FROM coordination_workspace_cursor LIMIT 1),
                (SELECT COUNT(*) FROM coordination_allocation_history),
                (SELECT COUNT(*) FROM coordination_document_revisions
                 WHERE revision_path LIKE '%/V01'),
                (SELECT COUNT(*) FROM coordination_planning_snapshots),
                (SELECT COUNT(*) FROM coordination_action_projection),
                (SELECT COUNT(*) FROM coordination_import_receipts),
                (SELECT COUNT(*) FROM coordination_events)",
            Vec::<Value>::new(),
        )
        .await
        .expect("atomic import state query");
    let row = rows
        .next()
        .await
        .expect("atomic import state row")
        .expect("atomic import state");
    assert_eq!(
        (0..7)
            .map(|index| row.get::<i64>(index).expect("state count"))
            .collect::<Vec<_>>(),
        [2, 2, 2, 2, 0, 2, 2]
    );
}

#[tokio::test]
async fn projection_backend_failure_rolls_back_every_import_effect() {
    let repository = SubmitRepository::new();
    repository.write_project_entries(
        "P01-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P01",
            vec![super::super::super::bootstrap_tests::project_entry("P01")],
            Vec::new(),
        ),
    );
    repository.commit_all("strict import rollback packet");
    let service = provenance_bound_test_service().await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER force_import_projection_failure
             BEFORE INSERT ON coordination_entity_projection
             BEGIN
                 SELECT RAISE(ABORT, 'forced import projection failure');
             END;",
        )
        .await
        .expect("forced projection failure trigger");

    let failure = match service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("forced projection failure must reject the import"),
    };
    connection
        .sql_execute_batch("DROP TRIGGER force_import_projection_failure;")
        .await
        .expect("remove forced projection failure trigger");
    assert_eq!((failure.code, failure.retryable), ("backend_error", true));

    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_workspace_runtime),
                (SELECT COUNT(*) FROM coordination_workspace_cursor),
                (SELECT COUNT(*) FROM coordination_allocation_history),
                (SELECT COUNT(*) FROM coordination_workspace_projection),
                (SELECT COUNT(*) FROM coordination_repository_projection),
                (SELECT COUNT(*) FROM coordination_entity_projection),
                (SELECT COUNT(*) FROM coordination_document_projection),
                (SELECT COUNT(*) FROM coordination_document_revisions),
                (SELECT COUNT(*) FROM coordination_planning_snapshots),
                (SELECT COUNT(*) FROM coordination_bootstrap_packets),
                (SELECT COUNT(*) FROM coordination_events),
                (SELECT COUNT(*) FROM coordination_import_receipts)",
            Vec::<Value>::new(),
        )
        .await
        .expect("forced rollback state query");
    let row = rows
        .next()
        .await
        .expect("forced rollback state row")
        .expect("forced rollback state");
    for index in 0..12 {
        assert_eq!(
            row.get::<i64>(index).expect("forced rollback count"),
            0,
            "forced import failure left state in count column {index}"
        );
    }
}

#[tokio::test]
async fn concurrent_identical_imports_share_one_receipt_event_and_result() {
    let repository = SubmitRepository::new();
    repository.write_project_entries(
        "P01-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P01",
            vec![super::super::super::bootstrap_tests::project_entry("P01")],
            Vec::new(),
        ),
    );
    repository.commit_all("concurrent strict import packet");
    let service = provenance_bound_test_service().await;
    let repository_path = repository.canonical_path();
    let barrier = Arc::new(Barrier::new(2));
    let first_service = service.clone();
    let first_path = repository_path.clone();
    let first_barrier = Arc::clone(&barrier);
    let second_service = service.clone();
    let second_path = repository_path;
    let second_barrier = Arc::clone(&barrier);

    let (first, second) = tokio::join!(
        async move {
            first_barrier.wait().await;
            first_service
                .admin_import(
                    Parameters(AdminImportRequest {
                        project_folder: "plans/P01-strict-import".into(),
                        expected_workspace_cursor: 0,
                    }),
                    caller_metadata(&first_path),
                )
                .await
                .map(|result| result.0)
        },
        async move {
            second_barrier.wait().await;
            second_service
                .admin_import(
                    Parameters(AdminImportRequest {
                        project_folder: "plans/P01-strict-import".into(),
                        expected_workspace_cursor: 0,
                    }),
                    caller_metadata(&second_path),
                )
                .await
                .map(|result| result.0)
        }
    );
    let first = first.expect("first identical import");
    let second = second.expect("second identical import");
    assert_eq!(
        serde_json::to_vec(&first).expect("first result bytes"),
        serde_json::to_vec(&second).expect("second result bytes")
    );

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_events),
                (SELECT COUNT(*) FROM coordination_import_receipts),
                (SELECT COUNT(*) FROM coordination_workspace_runtime),
                (SELECT cursor FROM coordination_workspace_cursor LIMIT 1)",
            Vec::<Value>::new(),
        )
        .await
        .expect("concurrent import state query");
    let row = rows
        .next()
        .await
        .expect("concurrent import state row")
        .expect("concurrent import state");
    assert_eq!(
        (0..4)
            .map(|index| row.get::<i64>(index).expect("concurrent state value"))
            .collect::<Vec<_>>(),
        [1, 1, 1, 1]
    );
}

#[tokio::test]
async fn purge_invalidates_old_import_receipt_and_preserves_other_workspace() {
    let first_repository = SubmitRepository::new();
    first_repository.write_project_entries(
        "P01-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P01",
            vec![super::super::super::bootstrap_tests::project_entry("P01")],
            Vec::new(),
        ),
    );
    first_repository.commit_all("first isolated strict import packet");
    let second_repository = SubmitRepository::new();
    second_repository.write_project_entries(
        "P01-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P01",
            vec![super::super::super::bootstrap_tests::project_entry("P01")],
            Vec::new(),
        ),
    );
    second_repository.commit_all("second isolated strict import packet");
    let service = provenance_bound_test_service().await;

    let first_result = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&first_repository.canonical_path()),
        )
        .await
        .expect("first isolated import")
        .0;
    let second_result = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&second_repository.canonical_path()),
        )
        .await
        .expect("second isolated import")
        .0;
    let first_receipt_before = import_receipt_identity(&service.store, &first_result.workspace)
        .await
        .expect("first import receipt");
    let second_receipt_before = import_receipt_identity(&service.store, &second_result.workspace)
        .await
        .expect("second import receipt");
    let first_sections_before =
        planning_section_contents(&service.store, &first_receipt_before.0).await;
    let second_sections_before =
        planning_section_contents(&service.store, &second_receipt_before.0).await;
    assert!(!first_sections_before.is_empty());
    assert_eq!(
        first_sections_before, second_sections_before,
        "equal strict packets must retain equal mutable and immutable section contents"
    );
    let planning_before_rebuild = service
        .store
        .planning_state_bytes()
        .await
        .expect("planning state before rebuild");
    service
        .store
        .rebuild_projections()
        .await
        .expect("multi-workspace planning rebuild");
    assert_eq!(
        service
            .store
            .planning_state_bytes()
            .await
            .expect("planning state after rebuild"),
        planning_before_rebuild
    );
    assert_eq!(
        planning_section_contents(&service.store, &first_receipt_before.0).await,
        first_sections_before
    );
    assert_eq!(
        planning_section_contents(&service.store, &second_receipt_before.0).await,
        second_sections_before
    );
    let second_runtime_before = service
        .store
        .workspace_for_repository(
            caller_workspace(&second_repository.canonical_path())
                .await
                .repository_directory()
                .as_str(),
        )
        .await
        .expect("second runtime lookup")
        .expect("second runtime");

    let preview = service
        .admin_purge(
            Parameters(AdminPurgeRequest {
                path: "P01".into(),
                confirmation: None,
            }),
            caller_metadata(&first_repository.canonical_path()),
        )
        .await
        .expect("purge preview")
        .0;
    assert!(!preview.purged);
    let purge = service
        .admin_purge(
            Parameters(AdminPurgeRequest {
                path: "P01".into(),
                confirmation: Some(preview.confirmation),
            }),
            caller_metadata(&first_repository.canonical_path()),
        )
        .await
        .expect("confirmed purge")
        .0;
    assert!(purge.purged);
    assert!(
        import_receipt_identity(&service.store, &first_result.workspace)
            .await
            .is_none(),
        "purge must invalidate the old incarnation's import receipt"
    );
    assert_eq!(
        import_receipt_identity(&service.store, &second_result.workspace).await,
        Some(second_receipt_before.clone()),
        "purge must preserve the unrelated workspace receipt"
    );
    assert!(
        planning_section_contents(&service.store, &first_receipt_before.0)
            .await
            .is_empty(),
        "purge retained mutable or immutable section content"
    );
    assert_eq!(
        planning_section_contents(&service.store, &second_receipt_before.0).await,
        second_sections_before,
        "purge changed the unrelated workspace's planning content"
    );
    let planning_after_purge = service
        .store
        .planning_state_bytes()
        .await
        .expect("planning state after purge");
    service
        .store
        .rebuild_projections()
        .await
        .expect("post-purge rebuild");
    assert_eq!(
        service
            .store
            .planning_state_bytes()
            .await
            .expect("planning state after post-purge rebuild"),
        planning_after_purge,
        "post-purge rebuild resurrected purged planning content"
    );
    assert!(
        planning_section_contents(&service.store, &first_receipt_before.0)
            .await
            .is_empty()
    );
    assert_eq!(
        planning_section_contents(&service.store, &second_receipt_before.0).await,
        second_sections_before
    );
    let second_runtime_after_purge = service
        .store
        .workspace_for_repository(
            caller_workspace(&second_repository.canonical_path())
                .await
                .repository_directory()
                .as_str(),
        )
        .await
        .expect("second runtime lookup after purge")
        .expect("second runtime after purge");
    assert_eq!(
        (
            second_runtime_after_purge.workspace_id(),
            second_runtime_after_purge.incarnation()
        ),
        (
            second_runtime_before.workspace_id(),
            second_runtime_before.incarnation()
        )
    );

    let first_retry = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&first_repository.canonical_path()),
        )
        .await
        .expect("import after purge")
        .0;
    assert_eq!(
        serde_json::to_vec(&first_retry).expect("replacement result bytes"),
        serde_json::to_vec(&first_result).expect("original result bytes")
    );
    let first_receipt_after = import_receipt_identity(&service.store, &first_retry.workspace)
        .await
        .expect("replacement import receipt");
    assert_ne!(
        first_receipt_after.0, first_receipt_before.0,
        "replacement incarnation must own a new workspace identity"
    );
    assert_ne!(
        first_receipt_after.1, first_receipt_before.1,
        "replacement import must use a new incarnation"
    );
    assert_ne!(
        first_receipt_after.2, first_receipt_before.2,
        "replacement import must use a new event and receipt"
    );
    assert_eq!(
        planning_section_contents(&service.store, &first_receipt_after.0).await,
        first_sections_before,
        "replacement import changed deterministic mutable or immutable section content"
    );
    assert_eq!(
        planning_section_contents(&service.store, &second_receipt_before.0).await,
        second_sections_before
    );
    let planning_after_reimport = service
        .store
        .planning_state_bytes()
        .await
        .expect("planning state after replacement import");
    service
        .store
        .rebuild_projections()
        .await
        .expect("replacement-import rebuild");
    assert_eq!(
        service
            .store
            .planning_state_bytes()
            .await
            .expect("planning state after replacement rebuild"),
        planning_after_reimport
    );

    let first_exact_retry = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&first_repository.canonical_path()),
        )
        .await
        .expect("replacement workspace exact retry")
        .0;
    assert_eq!(
        serde_json::to_vec(&first_exact_retry).expect("replacement retry bytes"),
        serde_json::to_vec(&first_retry).expect("replacement import bytes")
    );
    assert_eq!(
        import_receipt_identity(&service.store, &first_retry.workspace).await,
        Some(first_receipt_after.clone()),
        "exact retry replaced the current import receipt"
    );
    assert_eq!(
        planning_section_contents(&service.store, &first_receipt_after.0).await,
        first_sections_before,
        "exact retry changed replacement planning content"
    );

    let second_retry = service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&second_repository.canonical_path()),
        )
        .await
        .expect("unrelated workspace exact retry")
        .0;
    assert_eq!(
        serde_json::to_vec(&second_retry).expect("second retry bytes"),
        serde_json::to_vec(&second_result).expect("second original bytes")
    );
    assert_eq!(
        import_receipt_identity(&service.store, &second_result.workspace).await,
        Some(second_receipt_before)
    );
    assert_eq!(
        planning_section_contents(
            &service.store,
            &second_runtime_before.workspace_id().to_string()
        )
        .await,
        second_sections_before,
        "unrelated exact retry changed planning content"
    );

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_workspace_runtime),
                (SELECT COUNT(*) FROM coordination_events),
                (SELECT COUNT(*) FROM coordination_import_receipts),
                (SELECT COUNT(*) FROM coordination_document_projection),
                (SELECT COUNT(*) FROM coordination_document_sections),
                (SELECT COUNT(*) FROM coordination_document_revisions),
                (SELECT COUNT(*) FROM coordination_revision_sections),
                (SELECT COUNT(*) FROM coordination_planning_snapshots),
                (SELECT COUNT(*) FROM coordination_snapshot_revisions)",
            Vec::<Value>::new(),
        )
        .await
        .expect("isolated purge state query");
    let row = rows
        .next()
        .await
        .expect("isolated purge state row")
        .expect("isolated purge state");
    assert_eq!(
        (0..9)
            .map(|index| row.get::<i64>(index).expect("isolated state count"))
            .collect::<Vec<_>>(),
        [2, 2, 2, 2, 2, 2, 2, 2, 2]
    );
}

#[tokio::test]
async fn linked_worktrees_share_full_provenance_and_repositories_do_not() {
    let first = SubmitRepository::new();
    first.write_policy(include_bytes!("../../../.pisct/checks.json"));
    first.commit_all("first repository");
    let linked = first.add_worktree();
    let second = SubmitRepository::new();
    second.write_policy(include_bytes!("../../../.pisct/checks.json"));
    second.commit_all("second repository");

    let primary = caller_workspace(&first.canonical_path()).await;
    let linked_caller = caller_workspace(&linked).await;
    let distinct = caller_workspace(&second.canonical_path()).await;

    assert_eq!(primary.workspace_key(), linked_caller.workspace_key());
    assert_ne!(primary.workspace_key(), distinct.workspace_key());
    assert_eq!(primary.workspace_key().len(), 76);
    assert!(
        primary
            .workspace_key()
            .strip_prefix("repo-sha256:")
            .is_some_and(|hex| hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    );

    first.remove_worktree(&linked);
}

#[tokio::test]
async fn full_key_collision_is_corrupt_and_display_label_is_not_authority() {
    let (repository, service, _workspace_id, _project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let events_before = service.store.event_count().await.expect("events before");

    assert_ne!(caller.display_label(), caller.workspace_key());
    assert!(matches!(
        service
            .store
            .workspace_for_key(caller.display_label())
            .await,
        Err(LifecycleError::Model(_))
    ));
    let status = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("workspace status")
        .content[0]
        .as_text()
        .expect("workspace status text")
        .text
        .clone();
    assert!(status.contains(caller.workspace_key()));
    assert!(!status.contains(caller.display_label()));

    let colliding_repository = SubmitRepository::new();
    colliding_repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    colliding_repository.commit_all("colliding identity");
    let colliding_caller = caller_workspace(&colliding_repository.canonical_path()).await;
    let connection = service
        .store
        .database
        .connect()
        .expect("collision connection");
    connection
        .sql_execute(
            "UPDATE coordination_workspace_runtime
             SET canonical_repository = ?
             WHERE provenance_key = ?",
            vec![
                Value::Text(colliding_caller.repository_directory().as_str().to_owned()),
                Value::Text(caller.workspace_key().to_owned()),
            ],
        )
        .await
        .expect("seed same-key/different-identity corruption");
    assert!(matches!(
        service
            .store
            .workspace_for_repository(caller.repository_directory().as_str())
            .await,
        Err(LifecycleError::Corrupt(_))
    ));
    assert_eq!(
        service.store.event_count().await.expect("events after"),
        events_before,
        "authority reads must not append events"
    );
}

#[tokio::test]
async fn caller_failures_are_stable_and_have_no_state_effect() {
    let service = provenance_bound_test_service().await;
    let missing = caller_failure_for(&service, CallerMetadata::without_turn_metadata()).await;
    assert_eq!(
        (missing.code, missing.retryable),
        ("workspace_unavailable", true)
    );

    let empty = caller_failure_for(&service, CallerMetadata::with_workspaces(json!({}))).await;
    assert_eq!(
        (empty.code, empty.retryable),
        ("workspace_unavailable", true)
    );

    let ambiguous = caller_failure_for(
        &service,
        CallerMetadata::with_workspaces(json!({
            "/tmp/one": {},
            "/tmp/two": {}
        })),
    )
    .await;
    assert_eq!(
        (ambiguous.code, ambiguous.retryable),
        ("workspace_ambiguous", true)
    );

    let malformed = caller_failure_for(
        &service,
        CallerMetadata::with_workspaces(json!({
            "/tmp/not-details": false
        })),
    )
    .await;
    assert_eq!(
        (malformed.code, malformed.retryable),
        ("workspace_untrusted", false)
    );

    let relative = caller_failure_for(
        &service,
        CallerMetadata::with_workspaces(json!({
            "relative/worktree": {}
        })),
    )
    .await;
    assert_eq!(
        (relative.code, relative.retryable),
        ("workspace_untrusted", false)
    );

    let non_git =
        std::env::temp_dir().join(format!("pisct-non-git-worktree-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&non_git).expect("non-Git worktree");
    let non_git_failure = caller_failure_for(
        &service,
        CallerMetadata::for_worktree(&non_git.canonicalize().expect("canonical non-Git worktree")),
    )
    .await;
    fs::remove_dir_all(&non_git).expect("remove non-Git worktree");
    assert_eq!(
        (non_git_failure.code, non_git_failure.retryable),
        ("workspace_untrusted", false)
    );

    let bare = std::env::temp_dir().join(format!("pisct-bare-worktree-{}", uuid::Uuid::now_v7()));
    let bare_output = Command::new("git")
        .args(["init", "--bare"])
        .arg(&bare)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("initialize bare repository");
    assert!(bare_output.status.success());
    let bare_failure = caller_failure_for(
        &service,
        CallerMetadata::for_worktree(&bare.canonicalize().expect("canonical bare repository")),
    )
    .await;
    fs::remove_dir_all(&bare).expect("remove bare repository");
    assert_eq!(
        (bare_failure.code, bare_failure.retryable),
        ("workspace_untrusted", false)
    );

    let detached_repository = SubmitRepository::new();
    detached_repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    detached_repository.commit_all("detached caller");
    git(&detached_repository.root, &["checkout", "--detach"]);
    let detached = caller_failure_for(
        &service,
        CallerMetadata::for_worktree(&detached_repository.canonical_path()),
    )
    .await;
    assert_eq!(
        (detached.code, detached.retryable),
        ("workspace_untrusted", false)
    );

    let missing_head_repository = SubmitRepository::new();
    let missing_head = caller_failure_for(
        &service,
        CallerMetadata::for_worktree(&missing_head_repository.canonical_path()),
    )
    .await;
    assert_eq!(
        (missing_head.code, missing_head.retryable),
        ("workspace_untrusted", false)
    );

    let unavailable_path =
        std::env::temp_dir().join(format!("pisct-missing-worktree-{}", uuid::Uuid::now_v7()));
    let transient =
        caller_failure_for(&service, CallerMetadata::for_worktree(&unavailable_path)).await;
    assert_eq!(
        (transient.code, transient.retryable),
        ("backend_error", true)
    );

    for failure in [
        missing,
        empty,
        ambiguous,
        malformed,
        relative,
        non_git_failure,
        bare_failure,
        detached,
        missing_head,
        transient,
    ] {
        let value = serde_json::to_value(failure).expect("failure JSON");
        assert!(value.get("path").is_none());
        assert!(value.get("expected_generation").is_none());
        assert!(value.get("observed_generation").is_none());
        assert!(value.get("actor_workspace").is_none());
        assert!(value.get("target_workspace").is_none());
    }
}

#[tokio::test]
async fn high_cardinality_prompt_filters_unrelated_authorities_before_bound() {
    let service = provenance_bound_test_service().await;
    let project = HierarchyPath::parse("P02").expect("project");
    let mut repositories = Vec::with_capacity(257);
    let mut authority_keys = BTreeSet::new();
    let mut authorized_context = None;
    let mut authorized_workspace_id = None;
    let mut authorized_provenance = None;

    for index in 0..257 {
        let repository = SubmitRepository::new();
        repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
        repository.commit_all("accepted policy");
        let caller = caller_workspace(&repository.canonical_path()).await;
        assert!(
            authority_keys.insert(caller.workspace_key().to_owned()),
            "repository authority must be distinct"
        );
        let workspace_id = service
            .create_test_project(&caller)
            .await
            .expect("workspace");
        import_submit_project_with_entries(
            &service,
            &workspace_id,
            &project,
            bootstrap_entries(),
            &caller,
        )
        .await;
        service
            .store
            .register_git_worktree(&workspace_id, &project, repository.canonical_path())
            .await
            .expect("Git worktree");
        service
            .store
            .start_project_lifecycle(&workspace_id, &project)
            .await
            .expect("lifecycle");
        let context = planning_context_for_caller(&service, &workspace_id, &project, &caller).await;

        if index == 256 {
            authorized_context = Some(context);
            authorized_workspace_id = Some(workspace_id);
            authorized_provenance = Some(caller.provenance_key().clone());
        }
        repositories.push(repository);
    }
    assert_eq!(authority_keys.len(), 257);

    let context = authorized_context.expect("authorized planning context");
    let workspace_id = authorized_workspace_id.expect("authorized workspace");
    let provenance = authorized_provenance.expect("authorized provenance");
    let repository = repositories.last().expect("authorized repository");
    let caller = caller_workspace(&repository.canonical_path()).await;
    assert_eq!(caller.provenance_key(), &provenance);
    let response = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(caller.worktree_root()),
        )
        .await
        .expect("authorized high-cardinality prompt");
    assert!(response.structured_content.is_none());
    let prompt: serde_json::Value = serde_json::from_str(
        &response.content[0]
            .as_text()
            .expect("high-cardinality prompt text")
            .text,
    )
    .expect("high-cardinality prompt JSON");
    assert_eq!(prompt["mode"], "planning");
    assert_eq!(
        prompt["creation_authority"]["authorization"]["session_id"],
        context.authorization.session_id
    );
    assert_eq!(
        prompt["creation_authority"]["target_workspace"],
        provenance.as_str()
    );
    assert_eq!(
        prompt["creation_authority"]["expected_workspace_cursor"],
        context.expected_workspace_cursor
    );
    assert_eq!(
        service
            .store
            .planning_session_view(&workspace_id, &project)
            .await
            .expect("high-cardinality session readback")
            .expect("authorized session")
            .session_id,
        context.authorization.session_id
    );
}

#[tokio::test]
async fn live_cursor_refresh_preserves_planning_authorization_and_return_reopens() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let creation = planning_context_for_caller(&service, &workspace_id, &project, &caller).await;
    let authorization = creation.authorization;
    let first_cursor = creation.expected_workspace_cursor;
    let planning = service
        .store
        .planning_session_view(&workspace_id, &project)
        .await
        .expect("planning session readback")
        .expect("current planning session");
    let descendant_parent = HierarchyPath::parse("P02/I01").expect("authorized descendant parent");
    let planning_context =
        ContextDigest::parse(&planning.context_digest).expect("planning session context");
    let resolved = service
        .store
        .resolve_planning_create_authorization(
            caller.provenance_key(),
            caller.repository_directory(),
            caller.observation().worktree_root(),
            &workspace_id,
            &planning.session_id,
            &project,
            planning.generation,
            &planning_context,
            &descendant_parent,
            WorkspaceAllocationCursor::new(first_cursor).expect("first cursor"),
        )
        .await
        .expect("descendant creation authority");
    assert_eq!(resolved.parent_path, descendant_parent);
    assert_eq!(
        resolved.parent_entity_id,
        resolved.frozen.authorized_scope_id
    );
    assert_eq!(
        resolved.actor().workspace_id,
        resolved.target().workspace_id
    );

    create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Cursor Refresh",
        first_cursor,
        Some(authorization.clone()),
    )
    .await
    .expect("advance allocation cursor");
    assert!(matches!(
        service
            .store
            .resolve_planning_create_authorization(
                caller.provenance_key(),
                caller.repository_directory(),
                caller.observation().worktree_root(),
                &workspace_id,
                &planning.session_id,
                &project,
                planning.generation,
                &planning_context,
                &resolved.parent_path,
                WorkspaceAllocationCursor::new(first_cursor).expect("stale cursor"),
            )
            .await,
        Err(LifecycleError::StaleGeneration {
            expected,
            observed
        }) if expected == first_cursor && observed == first_cursor + 1
    ));

    let second = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("refreshed planning prompt");
    assert!(second.structured_content.is_none());
    let second: serde_json::Value = serde_json::from_str(
        &second.content[0]
            .as_text()
            .expect("refreshed planning prompt text")
            .text,
    )
    .expect("refreshed planning prompt JSON");
    assert_eq!(
        second["creation_authority"]["authorization"]["project_path"],
        authorization.project_path
    );
    assert_eq!(
        second["creation_authority"]["authorization"]["context_digest"],
        authorization.context_digest
    );
    assert_eq!(
        second["creation_authority"]["expected_workspace_cursor"],
        first_cursor + 1
    );

    let compact = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("compact planning prompt")
        .content[0]
        .as_text()
        .expect("compact prompt")
        .text
        .clone();
    assert!(compact.contains(&format!(
        "\"project_path\":\"{}\"",
        authorization.project_path
    )));
    assert!(compact.contains(&format!(
        "\"context_digest\":\"{}\"",
        authorization.context_digest
    )));
    assert!(compact.contains(&format!(
        "\"expected_workspace_cursor\":{}",
        first_cursor + 1
    )));

    service
        .coordinator_submit(
            Parameters(FinalCoordinatorSubmitRequest {
                path: project.to_string(),
                session_id: Some(authorization.session_id.clone()),
                generation: authorization.generation,
                context_digest: authorization.context_digest.clone(),
                outcome: SubmissionOutcomeInput::PlanningSession(
                    PlanningSessionSubmitOutcome::ReturnPlanningSession,
                ),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("return refreshed planning session");
    let reopened = planning_context_for_caller(&service, &workspace_id, &project, &caller).await;
    assert_ne!(reopened.authorization.session_id, authorization.session_id);
    assert_eq!(
        reopened.expected_workspace_cursor,
        first_cursor + 1,
        "return archives session-created hierarchy but never rewinds allocation"
    );
}

#[tokio::test]
async fn same_and_cross_workspace_authority_are_exact_and_ambiguity_is_denied() {
    let (actor_repository, service, actor_workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let actor = caller_workspace(&actor_repository.canonical_path()).await;
    let same_context =
        planning_context_for_caller(&service, &actor_workspace_id, &project, &actor).await;
    assert_eq!(
        same_context.target_workspace,
        actor.provenance_key().clone()
    );

    let target_repository = SubmitRepository::new();
    target_repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    target_repository.commit_all("target repository");
    let target = caller_workspace(&target_repository.canonical_path()).await;
    let target_workspace_id = service
        .create_test_project(&target)
        .await
        .expect("target workspace");
    let linked_actor_worktree = actor_repository.add_worktree();
    let cross_actor = caller_workspace(&linked_actor_worktree).await;
    import_submit_project_with_entries(
        &service,
        &target_workspace_id,
        &project,
        bootstrap_entries(),
        &cross_actor,
    )
    .await;
    service
        .store
        .start_project_lifecycle_in(&target_workspace_id, &project, cross_actor.provenance_key())
        .await
        .expect("target lifecycle");
    let cross_context =
        planning_context_for_caller(&service, &target_workspace_id, &project, &cross_actor).await;
    assert_ne!(
        cross_context.target_workspace,
        *cross_actor.provenance_key()
    );
    assert_eq!(
        cross_context.target_workspace,
        target.provenance_key().clone()
    );

    let ambiguous_target_repository = SubmitRepository::new();
    ambiguous_target_repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    ambiguous_target_repository.commit_all("ambiguous target repository");
    let ambiguous_target = caller_workspace(&ambiguous_target_repository.canonical_path()).await;
    let ambiguous_workspace_id = service
        .create_test_project(&ambiguous_target)
        .await
        .expect("ambiguous target workspace");
    import_submit_project_with_entries(
        &service,
        &ambiguous_workspace_id,
        &project,
        bootstrap_entries(),
        &cross_actor,
    )
    .await;
    let connection = service
        .store
        .database
        .connect()
        .expect("worktree transfer connection");
    connection
        .sql_execute(
            "DELETE FROM coordination_git_worktrees WHERE workspace_id = ?",
            vec![Value::Text(target_workspace_id.to_string())],
        )
        .await
        .expect("release synthetic cross-workspace registration");
    service
        .store
        .start_project_lifecycle_in(
            &ambiguous_workspace_id,
            &project,
            cross_actor.provenance_key(),
        )
        .await
        .expect("ambiguous target lifecycle");
    return_imported_candidate_to_planning(
        &service,
        &ambiguous_workspace_id,
        &project,
        &cross_actor,
    )
    .await;

    let ambiguous = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&linked_actor_worktree),
        )
        .await
        .expect_err("ambiguous actor assignments");
    assert_eq!(
        ambiguous.into_failure().code,
        "authorization_denied",
        "multiple matching planning sessions must not be selected by order"
    );

    service
        .store
        .purge_workspace(&ambiguous_workspace_id)
        .await
        .expect("remove ambiguous foreign binding");
    let public = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&linked_actor_worktree),
        )
        .await
        .expect("public cross-workspace prompt");
    assert!(public.structured_content.is_none());
    let public_json = public
        .content
        .first()
        .and_then(|content| content.as_text())
        .expect("cross-workspace prompt text")
        .text
        .clone();
    assert!(!public_json.contains(target.display_label()));
    assert!(!public_json.contains(cross_actor.display_label()));
    assert_ne!(
        same_context.authorization.context_digest,
        cross_context.authorization.context_digest
    );
    actor_repository.remove_worktree(&linked_actor_worktree);
}

#[tokio::test]
async fn planning_session_digest_mismatch_is_corrupt_ledger() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let context = planning_context_for_caller(&service, &workspace_id, &project, &caller).await;
    let connection = service
        .store
        .database
        .connect()
        .expect("session connection");
    connection
        .sql_execute(
            "UPDATE coordination_planning_session_projection
             SET context_digest = ?
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                Value::Text(format!("sha256:{}", "0".repeat(64))),
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("tamper planning session context");
    let error = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("tampered planning session authority");
    match error {
        ToolError::Authority(failure) => {
            assert_eq!(failure.failure.code, "corrupt_ledger");
            assert!(!failure.failure.retryable);
            assert!(failure.actor_workspace.is_none());
        }
        other => panic!("unexpected planning-session authority error: {other:?}"),
    }
    assert_ne!(
        context.authorization.context_digest,
        format!("sha256:{}", "0".repeat(64))
    );
}

#[tokio::test]
async fn concurrent_repository_initialization_returns_one_bound_workspace() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let service = CoordinationService::from_store(
        store.clone(),
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("coordination service");
    let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical worktree");
    let caller = caller_workspace(&worktree_root).await;

    let barrier = Arc::new(Barrier::new(18));
    let mut initializers = Vec::new();
    for _ in 0..17 {
        let service = service.clone();
        let caller = caller.clone();
        let barrier = Arc::clone(&barrier);
        initializers.push(tokio::spawn(async move {
            barrier.wait().await;
            service.create_test_project(&caller).await
        }));
    }
    barrier.wait().await;
    let mut workspace_ids = Vec::new();
    for initializer in initializers {
        workspace_ids.push(
            initializer
                .await
                .expect("initializer join")
                .expect("workspace initialization"),
        );
    }

    assert!(workspace_ids.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(
        store.snapshot().await.expect("snapshot").workspaces().len(),
        1
    );
    assert_eq!(store.event_count().await.expect("event count"), 1);
    let runtime = store
        .workspace_for_repository(caller.repository_directory().as_str())
        .await
        .expect("runtime read")
        .expect("runtime binding");
    assert_eq!(runtime.workspace_id(), &workspace_ids[0]);
}

#[tokio::test]
async fn coordinator_status_without_path_never_registers_the_caller_workspace() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let service = CoordinationService::from_store(
        store.clone(),
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("coordination service");
    let worktree_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical worktree");
    let caller = caller_workspace(&worktree_root).await;
    let before_events = store.event_count().await.expect("event count");

    let compact = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&worktree_root),
        )
        .await
        .expect("compact workspace discovery")
        .content
        .first()
        .and_then(|content| content.as_text())
        .expect("compact workspace discovery text")
        .text
        .clone();
    assert!(compact.contains("registered=false allocation_cursor=-"));

    let result = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&worktree_root),
        )
        .await
        .expect("workspace discovery")
        .content[0]
        .as_text()
        .expect("workspace discovery text")
        .text
        .clone();
    assert!(result.contains("registered=false allocation_cursor=- projects=0"));
    assert!(result.contains(caller.workspace_key()));
    assert_eq!(
        store.event_count().await.expect("event count after read"),
        before_events
    );
    assert_eq!(
        table_count(&store, "coordination_workspace_runtime").await,
        0
    );
}

#[test]
fn bootstrap_project_folder_is_confined_to_caller_plans() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .expect("canonical repository");
    let accepted = canonical_project_folder(&root, "plans/P02-coordination-plane")
        .expect("committed project folder");
    assert_eq!(accepted.parent(), Some(root.join("plans").as_path()));

    let outside =
        std::env::temp_dir().join(format!("pisct-bootstrap-outside-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&outside).expect("outside folder");
    let rejected = canonical_project_folder(&root, &outside.to_string_lossy())
        .expect_err("outside project folder");
    fs::remove_dir(&outside).expect("remove outside folder");
    assert_eq!(
        rejected.into_failure().message,
        "bootstrap input 'project_folder' is malformed: expected one direct child of caller plans/"
    );
}

#[tokio::test]
async fn assignment_prompt_rejects_another_linked_worktree_without_mutation() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let linked = repository.add_worktree();
    let before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role state before mismatch");
    let error = service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(&linked),
        )
        .await
        .expect_err("another linked worktree must not receive the frozen assignment");
    assert_eq!(
        error.into_failure().message,
        "assignment is reserved to a different canonical worktree"
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role state after mismatch"),
        before
    );
    repository.remove_worktree(&linked);
}

pub(crate) async fn verify_role_tools_require_one_current_workspace() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (_repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;

    let worker_prompt = service
        .worker_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            role_metadata_without_workspace(),
        )
        .await
        .expect_err("worker prompt without a workspace");
    let worker_prompt = worker_prompt.into_failure();
    assert_eq!(
        (worker_prompt.code, worker_prompt.retryable),
        ("workspace_unavailable", true)
    );

    let worker_verify = service
        .worker_verify(
            Parameters(VerifyRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
                check_ids: None,
            }),
            role_metadata_without_workspace(),
        )
        .await
        .expect_err("worker verification without a workspace");
    let worker_verify = worker_verify.into_failure();
    assert_eq!(
        (worker_verify.code, worker_verify.retryable),
        ("workspace_unavailable", true)
    );

    let reviewer_prompt = service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            role_metadata_without_workspace(),
        )
        .await
        .expect_err("reviewer prompt without a workspace");
    let reviewer_prompt = reviewer_prompt.into_failure();
    assert_eq!(
        (reviewer_prompt.code, reviewer_prompt.retryable),
        ("workspace_unavailable", true)
    );

    let reviewer_verify = service
        .reviewer_verify(
            Parameters(VerifyRequest {
                path: assignment.path,
                generation: assignment.generation,
                context_digest: assignment.context_digest,
                check_ids: None,
            }),
            role_metadata_without_workspace(),
        )
        .await
        .expect_err("reviewer verification without a workspace");
    let reviewer_verify = reviewer_verify.into_failure();
    assert_eq!(
        (reviewer_verify.code, reviewer_verify.retryable),
        ("workspace_unavailable", true)
    );
}

#[tokio::test]
async fn role_tools_require_one_current_workspace() {
    verify_role_tools_require_one_current_workspace().await;
}

#[tokio::test]
async fn recovery_rejects_another_linked_worktree_without_mutation() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let linked = repository.add_worktree();
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let (_, frozen) = service
        .store
        .current_action_any_role(&workspace_id, &path)
        .await
        .expect("frozen assignment");
    let before_role = service
        .store
        .role_projection_bytes()
        .await
        .expect("role state before recovery mismatch");
    let before_assignments = service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignment state before recovery mismatch");
    let before_cursor = service
        .store
        .core_workspace_cursor(&workspace_id)
        .await
        .expect("cursor before recovery mismatch");
    let before_reservation = service
        .store
        .active_git_reservation(&workspace_id, &repository.canonical_path())
        .await
        .expect("reservation before recovery mismatch");
    assert_eq!(before_reservation, Some(frozen.assignment_id));

    let corrections = [
        AdminCorrectionOperation::ReturnAssignment {
            path: assignment.path.clone(),
            generation: assignment.generation,
            context_digest: assignment.context_digest.clone(),
            reason: "recover returned assignment".into(),
        },
        AdminCorrectionOperation::ReleaseReservation {
            path: assignment.path,
            generation: assignment.generation,
            reason: "recover reservation".into(),
        },
    ];
    for correction in corrections {
        let error = service
            .admin_correct(
                Parameters(AdminCorrectionRequest { correction }),
                caller_metadata(&linked),
            )
            .await
            .err()
            .expect("another linked worktree must not recover the assignment");
        assert_eq!(
            error.into_failure().message,
            "assignment is reserved to a different canonical worktree"
        );
        assert_eq!(
            service
                .store
                .role_projection_bytes()
                .await
                .expect("role state after recovery mismatch"),
            before_role
        );
        assert_eq!(
            service
                .store
                .assignment_projection_bytes()
                .await
                .expect("assignment state after recovery mismatch"),
            before_assignments
        );
        assert_eq!(
            service
                .store
                .core_workspace_cursor(&workspace_id)
                .await
                .expect("cursor after recovery mismatch"),
            before_cursor
        );
        assert_eq!(
            service
                .store
                .active_git_reservation(&workspace_id, &repository.canonical_path())
                .await
                .expect("reservation after recovery mismatch"),
            before_reservation
        );
    }
    repository.remove_worktree(&linked);
}

#[tokio::test]
async fn accepted_and_finding_recovery_require_the_frozen_worktree() {
    let fixture = accepted_recovery_fixture().await;
    let linked = fixture.repository.add_worktree();
    let before = recovery_projection(&fixture).await;
    for correction in guarded_recovery_operations(&fixture) {
        assert_recovery_rejected(&fixture, &linked, correction, &before).await;
    }

    fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ResolveFinding {
                    path: fixture.assignment.path.clone(),
                    generation: fixture.assignment.generation,
                    context_digest: fixture.assignment.context_digest.clone(),
                    finding_id: fixture.finding_id.clone(),
                    reason: "resolve from frozen worktree".into(),
                },
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("frozen worktree resolves finding");
    assert_eq!(
        finding_disposition(&fixture.service.store, &fixture.finding_id).await,
        "resolved"
    );
    let assignment_path = HierarchyPath::parse(&fixture.assignment.path).expect("assignment path");
    assert_eq!(
        fixture
            .service
            .store
            .review_git_evidence(&fixture.workspace_id, &assignment_path, false)
            .await
            .expect("accepted Git evidence")
            .commits()
            .len(),
        1
    );
    fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReopenAccepted {
                    path: fixture.assignment.path.clone(),
                    generation: fixture.assignment.generation,
                    context_digest: fixture.assignment.context_digest.clone(),
                    reason: "reopen from frozen worktree".into(),
                },
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("frozen worktree reopens accepted action");
    assert_reopened_projection(&fixture).await;
    assert!(
        fixture
            .service
            .store
            .review_git_evidence(&fixture.workspace_id, &assignment_path, false)
            .await
            .expect("invalidated Git evidence")
            .commits()
            .is_empty()
    );
    let current = fixture
        .service
        .store
        .git_evidence(&fixture.workspace_id, &assignment_path)
        .await
        .expect("typed invalidated evidence");
    assert!(current.direct.commits.is_empty());
    assert_eq!(
        table_count(&fixture.service.store, "coordination_git_spans").await,
        1
    );
    fixture.repository.remove_worktree(&linked);
}

#[tokio::test]
async fn git_evidence_rejects_a_workspace_key_collision_from_an_unregistered_repository() {
    let (_repository, service, workspace_id, _, assignment) = stale_submit_fixture().await;
    let unregistered = SubmitRepository::new();
    unregistered.write_policy(include_bytes!("../../../.pisct/checks.json"));
    unregistered.commit_all("unregistered caller");
    let unregistered_caller = caller_workspace(&unregistered.canonical_path()).await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_workspace_runtime
             SET display_label = ? WHERE workspace_id = ?",
            vec![
                Value::Text(unregistered_caller.workspace_key().to_owned()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await
        .expect("seed shortened-key collision");

    let error = service
        .git_evidence(
            Parameters(GitEvidenceRequest {
                path: assignment.path,
                aggregation: GitEvidenceAggregation::Direct,
                limit: None,
                continuation: None,
            }),
            caller_metadata(&unregistered.canonical_path()),
        )
        .await
        .expect_err("unregistered repository must not inherit colliding workspace evidence");
    let failure = error.into_failure();
    assert_eq!(failure.code, "stale_workspace");
    assert_eq!(
        failure.message,
        "caller repository has no active workspace mapping"
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        0
    );
}
