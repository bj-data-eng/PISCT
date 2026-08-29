use super::*;

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::support::{caller_workspace, submit_outcome, verify_outcome};
use crate::coordination::{
    command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
    direct_reopen_tests::{
        accepted_sequence_fixture, completed_fixture, document_generations, durable_state,
    },
    domain::ContextDigest,
    role::direct_reopen_contract::{CoordinatorReopenRequest, DirectReopenKind},
    role::{
        CoordinatorCreateReference, CoordinatorEditRequest, CoordinatorPublishOperation,
        CoordinatorPublishRequest, DocumentEditInput, DocumentReadRequest, PlanningSessionView,
        SectionKindInput,
    },
    role_tests::{PolicyRepository, complete_project, lifecycle_store_isolated_with_task_count},
};

fn service(store: CoordinationStore) -> CoordinationService {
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
    .expect("direct reopen service")
}

fn request(path: &str, expected_generation: u64) -> CoordinatorReopenRequest {
    CoordinatorReopenRequest {
        path: path.to_owned(),
        expected_generation,
        reason: "reuse this exact closed generation".to_owned(),
    }
}

async fn direct_reopen_planning_session(
    publish_candidate: bool,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    PlanningSessionView,
) {
    let (store, workspace, project, repository, actor) = completed_fixture(1).await;
    let selected = "P02/I01/S01/C01/T01";
    let generations = document_generations(&store, &workspace).await;
    store
        .direct_reopen(&actor, &workspace, request(selected, generations[selected]))
        .await
        .expect("direct reopen planning fixture");
    let repository_path = repository.path().canonicalize().expect("repository path");
    let caller = caller_workspace(&repository_path).await;
    let service = service(store.clone());
    service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("direct-reopen planning prompt");
    let session = store
        .planning_session_view(&workspace, &project)
        .await
        .expect("direct-reopen planning session readback")
        .expect("current direct-reopen planning session");
    if publish_candidate {
        let guard = CoordinatorCreateReference {
            session_id: session.session_id.clone(),
            project_path: session.project_path.clone(),
            generation: session.generation,
            context_digest: session.context_digest.clone(),
        };
        let boundary = CoordinationCommandBoundary::new(store.clone());
        let document = boundary
            .read_document(
                caller.workspace_key(),
                DocumentReadRequest {
                    path: selected.into(),
                    offset: None,
                    limit: None,
                    body_limit_bytes: None,
                },
            )
            .await
            .expect("selected direct-reopen document");
        let objective = document
            .sections
            .iter()
            .find(|section| section.kind == SectionKindInput::Objective)
            .expect("selected direct-reopen objective");
        let generation = document.generation.expect("selected document generation");
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: selected.into(),
                    planning_session: Some(guard.clone()),
                    expected_generation: generation,
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: objective.section_id.clone(),
                        heading: objective.heading.clone(),
                        body: "Prepare a closure-bound withdrawal candidate.".into(),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                CallerMetadata::for_worktree(&repository_path),
            )
            .await
            .expect("selected direct-reopen planning edit");
        boundary
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new(selected.into(), generation + 1),
            )
            .await
            .expect("selected direct-reopen planning revision");
        let accepted = store
            .latest_snapshot(&workspace, &project)
            .await
            .expect("accepted direct-reopen snapshot");
        let selected_revision = latest_document_revision(&store, &workspace, selected).await;
        let mut revisions = accepted
            .revisions()
            .iter()
            .map(|(path, revision)| {
                if path.to_string() == selected {
                    selected_revision.clone()
                } else {
                    revision.to_string()
                }
            })
            .collect::<Vec<_>>();
        revisions.sort();
        service
            .publish(
                CoordinatorPublishRequest {
                    command: CoordinatorPublishOperation::PlanningSnapshot {
                        path: project.to_string(),
                        session_id: guard.session_id,
                        generation: guard.generation,
                        context_digest: guard.context_digest,
                        repository_basis_digest: session.repository_basis_digest.clone(),
                        revisions,
                    },
                },
                &caller,
            )
            .await
            .expect("direct-reopen planning candidate");
    }
    let session = store
        .planning_session_view(&workspace, &project)
        .await
        .expect("final direct-reopen planning session readback")
        .expect("final current direct-reopen planning session");
    (store, workspace, project, repository, session)
}

async fn substitute_current_reopen_receipt(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &HierarchyPath,
    receipt_id: &str,
) {
    let connection = store.database.connect().expect("stale receipt connection");
    assert_eq!(
        connection
            .sql_execute(
                "UPDATE coordination_direct_reopen_currentness_projection
                 SET reopen_receipt_id = ?
                 WHERE workspace_id = ? AND project_path = ?",
                vec![
                    turso::Value::Text(receipt_id.to_owned()),
                    turso::Value::Text(workspace.to_string()),
                    turso::Value::Text(project.to_string()),
                ],
            )
            .await
            .expect("substitute current direct-reopen receipt"),
        1
    );
}

#[tokio::test]
async fn completed_project_planning_prompt_requires_current_direct_reopen() {
    let (store, workspace, project, repository, _actor) = completed_fixture(1).await;
    let service = self::service(store.clone());
    let repository_path = repository.path().canonicalize().expect("repository path");
    let before = durable_state(&store, &workspace).await;

    service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect_err("completed project needs exact direct-reopen authority");

    assert_eq!(
        durable_state(&store, &workspace).await,
        before,
        "rejected planning prompt must not mutate the ledger or projections"
    );
    assert!(
        store
            .planning_session_view(&workspace, &project)
            .await
            .expect("planning session readback")
            .is_none(),
        "rejected prompt must not open a planning session"
    );
}

#[tokio::test]
async fn stale_direct_reopen_receipt_rejects_planning_return_atomically_but_not_exact_retry() {
    let (store, workspace, project, repository, session) =
        direct_reopen_planning_session(false).await;
    let authority = session
        .reopen_authority
        .as_ref()
        .expect("planning session reopen authority");
    let repository_identity = repository.path().join(".git").canonicalize().unwrap();
    let runtime = store
        .workspace_for_repository(&repository_identity.to_string_lossy())
        .await
        .unwrap()
        .unwrap();
    let worktree = CanonicalRepositoryRoot::normalize(
        repository.path().canonicalize().unwrap().to_string_lossy(),
    )
    .expect("canonical planning worktree");
    let context = ContextDigest::parse(&session.context_digest).expect("planning context");

    substitute_current_reopen_receipt(&store, &workspace, &project, "substituted-return-receipt")
        .await;
    let before = planning_authority_state(&store, &workspace).await;
    let stale = store
        .return_planning_session(
            &workspace,
            &project,
            &session.session_id,
            session.generation,
            &context,
            runtime.canonical_repository(),
            &worktree,
        )
        .await;
    assert!(
        matches!(stale, Err(LifecycleError::StaleContext)),
        "substituted return authority must fail closed: {stale:?}"
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before,
        "stale planning return must write nothing"
    );

    substitute_current_reopen_receipt(&store, &workspace, &project, &authority.receipt_id).await;
    let returned = store
        .return_planning_session(
            &workspace,
            &project,
            &session.session_id,
            session.generation,
            &context,
            runtime.canonical_repository(),
            &worktree,
        )
        .await
        .expect("current planning return");
    substitute_current_reopen_receipt(
        &store,
        &workspace,
        &project,
        "substituted-return-retry-receipt",
    )
    .await;
    let retry_before = planning_authority_state(&store, &workspace).await;
    assert_eq!(
        store
            .return_planning_session(
                &workspace,
                &project,
                &session.session_id,
                session.generation,
                &context,
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect("receipt-first exact planning return retry"),
        returned
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        retry_before,
        "exact return retry must not rewrite stale live state"
    );
}

#[tokio::test]
async fn stale_direct_reopen_receipt_rejects_candidate_withdrawal_atomically_but_not_exact_retry() {
    let (store, workspace, project, repository, session) =
        direct_reopen_planning_session(true).await;
    let authority = session
        .reopen_authority
        .as_ref()
        .expect("candidate session reopen authority");
    let repository_identity = repository.path().join(".git").canonicalize().unwrap();
    let runtime = store
        .workspace_for_repository(&repository_identity.to_string_lossy())
        .await
        .unwrap()
        .unwrap();
    let worktree = CanonicalRepositoryRoot::normalize(
        repository.path().canonicalize().unwrap().to_string_lossy(),
    )
    .expect("canonical planning worktree");
    let context = ContextDigest::parse(&session.context_digest).expect("candidate context");

    substitute_current_reopen_receipt(
        &store,
        &workspace,
        &project,
        "substituted-withdrawal-receipt",
    )
    .await;
    let before = planning_authority_state(&store, &workspace).await;
    let stale = store
        .withdraw_planning_candidate(
            &workspace,
            &project,
            &session.session_id,
            session.generation,
            &context,
            runtime.canonical_repository(),
            &worktree,
        )
        .await;
    assert!(
        matches!(stale, Err(LifecycleError::StaleContext)),
        "substituted withdrawal authority must fail closed: {stale:?}"
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before,
        "stale candidate withdrawal must write nothing"
    );

    substitute_current_reopen_receipt(&store, &workspace, &project, &authority.receipt_id).await;
    let withdrawn = store
        .withdraw_planning_candidate(
            &workspace,
            &project,
            &session.session_id,
            session.generation,
            &context,
            runtime.canonical_repository(),
            &worktree,
        )
        .await
        .expect("current candidate withdrawal");
    substitute_current_reopen_receipt(
        &store,
        &workspace,
        &project,
        "substituted-withdrawal-retry-receipt",
    )
    .await;
    let retry_before = planning_authority_state(&store, &workspace).await;
    assert_eq!(
        store
            .withdraw_planning_candidate(
                &workspace,
                &project,
                &session.session_id,
                session.generation,
                &context,
                runtime.canonical_repository(),
                &worktree,
            )
            .await
            .expect("receipt-first exact withdrawal retry"),
        withdrawn
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        retry_before,
        "exact withdrawal retry must not rewrite stale live state"
    );
}

#[tokio::test]
async fn stale_direct_reopen_receipt_rejects_every_planning_readback_replay_and_restart() {
    let root = std::env::temp_dir().join(format!(
        "pisct-stale-planning-readback-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("stale readback directory");
    let database = root.join("coordination.db");
    let (store, workspace, project, repository) =
        lifecycle_store_isolated_with_task_count(&database, 1).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let identity = repository.path().join(".git").canonicalize().unwrap();
    let runtime = store
        .workspace_for_repository(&identity.to_string_lossy())
        .await
        .unwrap()
        .unwrap();
    let actor = runtime.provenance_key().clone();
    let selected = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[selected];
    store
        .direct_reopen(&actor, &workspace, request(selected, generation))
        .await
        .expect("direct reopen readback fixture");
    let worktree = CanonicalRepositoryRoot::normalize(
        repository.path().canonicalize().unwrap().to_string_lossy(),
    )
    .expect("canonical planning worktree");
    store
        .open_planning_session(
            &workspace,
            &project,
            runtime.canonical_repository(),
            &worktree,
        )
        .await
        .expect("direct-reopen readback session");
    substitute_current_reopen_receipt(&store, &workspace, &project, "substituted-readback-receipt")
        .await;
    let before = planning_authority_state(&store, &workspace).await;

    assert!(matches!(
        store.planning_session_view(&workspace, &project).await,
        Err(LifecycleError::StaleContext)
    ));
    assert!(matches!(
        store.lifecycle_status(&workspace, &project).await,
        Err(LifecycleError::StaleContext)
    ));
    assert!(matches!(
        store.concern_scope_status(&workspace, &project).await,
        Err(LifecycleError::StaleContext)
    ));
    assert!(matches!(
        store.planning_readback(&workspace, &project).await,
        Err(LifecycleError::StaleContext)
    ));
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before,
        "stale planning readbacks must not mutate durable state"
    );
    store
        .rebuild_projections()
        .await
        .expect_err("stale persisted reopen receipt must reject projection replay");
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before,
        "failed stale-authority replay must preserve projection bytes"
    );
    drop(store);
    drop(repository);
    CoordinationStore::open_isolated(&database)
        .await
        .expect_err("stale persisted reopen receipt must reject restart");
    std::fs::remove_dir_all(root).expect("stale planning readback cleanup");
}

fn raw_meta(repository: &std::path::Path) -> serde_json::Value {
    serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "x-codex-turn-metadata": {
            "workspaces": {
                repository.to_string_lossy(): {
                    "associated_remote_urls": {},
                    "has_changes": false
                }
            }
        }
    })
}

async fn raw_reopen(
    service: CoordinationService,
    repository: &std::path::Path,
    requests: &[serde_json::Value],
) -> Vec<serde_json::Value> {
    let (client, server) = tokio::io::duplex(2 * 1_048_576);
    let (server_read, server_write) = tokio::io::split(server);
    let server = tokio::spawn(async move {
        let running = service
            .serve((server_read, server_write))
            .await
            .map_err(|error| error.to_string())?;
        running
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
    let (client_read, mut client_write) = tokio::io::split(client);
    let mut client_read = BufReader::new(client_read);
    let mut responses = Vec::with_capacity(requests.len());
    for (index, arguments) in requests.iter().enumerate() {
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": index + 1,
            "method": "tools/call",
            "params": {
                "name": "coordinator_reopen",
                "arguments": arguments,
                "_meta": raw_meta(repository)
            }
        });
        let mut encoded = serde_json::to_vec(&request).expect("raw reopen request");
        encoded.push(b'\n');
        client_write
            .write_all(&encoded)
            .await
            .expect("write raw reopen request");
        let mut line = String::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            client_read.read_line(&mut line),
        )
        .await
        .expect("raw reopen response deadline")
        .expect("read raw reopen response");
        responses.push(serde_json::from_str(&line).expect("raw reopen response JSON"));
    }
    drop(client_write);
    drop(client_read);
    server
        .await
        .expect("raw reopen server join")
        .expect("raw reopen server");
    responses
}

pub(crate) async fn verify_coordinator_reopen_routes_all_pisct_and_returns_complete_receipt() {
    for (path, expected_kind) in [
        ("P02", DirectReopenKind::Project),
        ("P02/I01", DirectReopenKind::Initiative),
        ("P02/I01/S01", DirectReopenKind::Sequence),
        ("P02/I01/S01/C01", DirectReopenKind::Cycle),
        ("P02/I01/S01/C01/T01", DirectReopenKind::Task),
    ] {
        let (store, workspace, _project, repository, actor) = if path.ends_with("/S01") {
            accepted_sequence_fixture(false).await
        } else {
            completed_fixture(2).await
        };
        let generation = if path.ends_with("/S01") {
            1
        } else {
            document_generations(&store, &workspace).await[path]
        };
        let authored = request(path, generation);
        let direct = store
            .direct_reopen(&actor, &workspace, authored.clone())
            .await
            .expect("direct reopen service");
        assert_eq!(direct.kind, expected_kind);
        assert_eq!(direct.path, path);
        assert_eq!(direct.from_generation, generation);
        assert_eq!(direct.to_generation, generation + 1);
        assert!(!direct.invalidated_reviews.is_empty());
        assert_eq!(
            direct.invalidated_reviews.len(),
            direct.reseeded_actions.len()
        );

        let expected = serde_json::to_value(&direct).expect("direct receipt JSON");
        let raw = raw_reopen(
            service(store),
            &repository.path().canonicalize().unwrap(),
            &[serde_json::to_value(authored).expect("raw authored request")],
        )
        .await;
        assert_eq!(raw[0]["result"]["resultType"], "complete");
        assert_eq!(raw[0]["result"]["isError"], false);
        assert_eq!(raw[0]["result"]["structuredContent"], expected);
        assert_eq!(raw[0]["result"]["content"], serde_json::json!([]));
    }
}

pub(crate) async fn verify_reopen_boundary_rejects_unknown_null_overflow_without_writes() {
    let (store, workspace, _project, repository, _actor) = completed_fixture(1).await;
    let before = store
        .role_projection_bytes()
        .await
        .expect("role projection before");
    let generation = document_generations(&store, &workspace).await["P02/I01/S01/C01/T01"];
    let invalid = [
        serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "expected_generation": generation,
            "reason": "unknown field",
            "extra": true
        }),
        serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "expected_generation": null,
            "reason": "null guard"
        }),
        serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "expected_generation": 9_223_372_036_854_775_808_u64,
            "reason": "overflowing guard"
        }),
    ];
    let responses = raw_reopen(
        service(store.clone()),
        &repository.path().canonicalize().unwrap(),
        &invalid,
    )
    .await;
    for response in responses {
        assert_eq!(response["result"]["resultType"], "complete", "{response}");
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_eq!(
            response["result"]["structuredContent"]["code"], "invalid_input",
            "{response}"
        );
        assert_eq!(
            response["result"]["content"],
            serde_json::json!([]),
            "{response}"
        );
    }
    assert_eq!(
        store
            .role_projection_bytes()
            .await
            .expect("role projection after"),
        before,
        "invalid raw requests must not mutate coordination state"
    );
}

pub(crate) async fn verify_changed_occupied_reopen_retry_is_coordination_rejected_without_writes() {
    let (store, workspace, _project, repository, actor) = completed_fixture(1).await;
    let path = "P02/I01/S01/C01/T01";
    let generation = document_generations(&store, &workspace).await[path];
    let original = request(path, generation);
    store
        .direct_reopen(&actor, &workspace, original.clone())
        .await
        .expect("occupy direct reopen retry key");
    let committed = durable_state(&store, &workspace).await;
    let changed = CoordinatorReopenRequest {
        reason: "changed occupied retry".to_owned(),
        ..original
    };

    let direct_error = store
        .direct_reopen(&actor, &workspace, changed.clone())
        .await
        .expect_err("changed direct retry must reject");
    assert_eq!(
        durable_state(&store, &workspace).await,
        committed,
        "changed direct retry must not mutate the durable census"
    );

    let responses = raw_reopen(
        service(store.clone()),
        &repository.path().canonicalize().unwrap(),
        &[serde_json::to_value(changed).expect("changed raw request")],
    )
    .await;
    assert_eq!(
        durable_state(&store, &workspace).await,
        committed,
        "changed raw retry must not mutate the durable census"
    );
    assert_eq!(responses[0]["result"]["resultType"], "complete");
    assert_eq!(responses[0]["result"]["isError"], true);
    assert_eq!(
        responses[0]["result"]["structuredContent"]["code"],
        "coordination_rejected"
    );
    assert_eq!(
        responses[0]["result"]["structuredContent"]["message"],
        direct_error.to_string(),
        "direct and raw boundaries must preserve the same changed-retry reason"
    );
    assert_eq!(
        responses[0]["result"]["structuredContent"]["retryable"],
        false
    );
    assert_eq!(responses[0]["result"]["structuredContent"]["path"], path);
    assert_eq!(responses[0]["result"]["content"], serde_json::json!([]));
}

#[tokio::test]
async fn direct_reopen_reconciliation_allows_selected_task_and_ancestor_changes() {
    use crate::coordination::{
        command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
        role::{
            CoordinatorCreateReference, CoordinatorEditRequest, CoordinatorPromptRequest,
            CoordinatorPublishOperation, CoordinatorPublishRequest, DocumentEditInput,
            DocumentReadRequest, SectionKindInput, SubmissionOutcome,
        },
    };

    let root = std::env::temp_dir().join(format!(
        "pisct-front-door-reconciliation-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("front-door reconciliation directory");
    let database = root.join("coordination.db");
    let (store, workspace, project, repository) =
        lifecycle_store_isolated_with_task_count(&database, 2).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let service = service(store.clone());
    let repository_path = repository.path().canonicalize().expect("repository path");
    let caller = caller_workspace(&repository_path).await;
    let selected = "P02/I01/S01/C01/T01";
    let sibling = "P02/I01/S01/C01/T02";
    let ancestor = "P02/I01/S01/C01";
    let before_generations = document_generations(&store, &workspace).await;
    let before_sibling_revision = latest_document_revision(&store, &workspace, sibling).await;
    let selected_identity = entity_identity(&store, &workspace, selected).await;
    let sibling_identity = entity_identity(&store, &workspace, sibling).await;
    let completed_evidence = accepted_action_ids(&store, &workspace, selected).await;
    assert!(
        !completed_evidence.is_empty(),
        "completed task evidence fixture"
    );
    let reopen_request = request(selected, before_generations[selected]);

    let reopened = service
        .coordinator_reopen(
            Parameters(reopen_request.clone()),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("direct reopen front door");
    let reopened_receipt = reopened
        .structured_content
        .clone()
        .expect("complete reopen receipt");
    assert_eq!(reopened_receipt["path"], selected);
    assert_eq!(
        reopened_receipt["from_generation"],
        before_generations[selected]
    );
    assert_eq!(
        reopened_receipt["to_generation"],
        before_generations[selected] + 1
    );
    assert!(
        reopened_receipt["opened_reconciliation"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["path"] == "P02/I01/S01/C01"))
    );

    let planning = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("direct-reopen planning prompt");
    let planning_json: serde_json::Value = serde_json::from_str(
        &planning.content[0]
            .as_text()
            .expect("planning prompt text")
            .text,
    )
    .expect("planning prompt JSON");
    assert_eq!(planning_json["mode"], "planning");
    assert_eq!(planning_json["session"]["state"], "drafting");
    let session = store
        .planning_session_view(&workspace, &project)
        .await
        .expect("session readback")
        .expect("current direct-reopen session");
    let reopen_authority = session
        .reopen_authority
        .as_ref()
        .expect("direct-reopen session authority");
    assert!(!reopen_authority.receipt_id.is_empty());
    assert_eq!(reopen_authority.selected_path, selected);
    assert_eq!(
        reopen_authority.selected_generation,
        before_generations[selected] + 1
    );
    assert_eq!(
        reopen_authority.closure_paths,
        vec![
            "P02".to_owned(),
            "P02/I01".to_owned(),
            "P02/I01/S01/C01".to_owned(),
            selected.to_owned(),
        ]
    );
    let guard = CoordinatorCreateReference {
        session_id: session.session_id.clone(),
        project_path: session.project_path.clone(),
        generation: session.generation,
        context_digest: session.context_digest.clone(),
    };
    store
        .rebuild_projections()
        .await
        .expect("direct-reopen planning-session replay");
    assert_eq!(
        store
            .planning_session_view(&workspace, &project)
            .await
            .expect("replayed session readback")
            .expect("replayed current session"),
        session,
        "replay must retain the exact direct-reopen binding"
    );
    drop(service);
    drop(store);
    let store = CoordinationStore::open_isolated(&database)
        .await
        .expect("restart closure-bound planning store");
    let status = store
        .lifecycle_status(&workspace, &project)
        .await
        .expect("restarted closure-bound status");
    assert_eq!(
        status
            .scope
            .expect("project status")
            .planning
            .session
            .expect("status planning session"),
        session,
        "restart and status must retain the exact direct-reopen binding"
    );
    let service = self::service(store.clone());

    let boundary = CoordinationCommandBoundary::new(store.clone());
    let before_rejected_create = durable_state(&store, &workspace).await;
    let rejected_create = service
        .coordinator_create(
            Parameters(CoordinatorCreateRequest::Allocate {
                parent: Some(project.to_string()),
                title: "Out of closure initiative".into(),
                expected_workspace_cursor: store
                    .workspace_cursor(&workspace)
                    .await
                    .expect("allocation cursor"),
                authorization: Some(guard.clone()),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await;
    assert!(
        rejected_create.is_err(),
        "direct-reopen session must reject new out-of-closure paths"
    );
    assert_eq!(
        durable_state(&store, &workspace).await,
        before_rejected_create,
        "rejected out-of-closure allocation must be atomic"
    );
    let sibling_document = boundary
        .read_document(
            caller.workspace_key(),
            DocumentReadRequest {
                path: sibling.into(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("sibling document");
    let sibling_objective = sibling_document
        .sections
        .iter()
        .find(|section| section.kind == SectionKindInput::Objective)
        .expect("sibling objective");
    let before_rejected_edit = durable_state(&store, &workspace).await;
    let rejected_edit = service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: sibling.into(),
                planning_session: Some(guard.clone()),
                expected_generation: before_generations[sibling],
                document_operations: vec![DocumentEditInput::Replace {
                    section_id: sibling_objective.section_id.clone(),
                    heading: sibling_objective.heading.clone(),
                    body: "Forbidden sibling change.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await;
    assert!(
        rejected_edit.is_err(),
        "direct-reopen session must reject sibling edits"
    );
    assert_eq!(
        durable_state(&store, &workspace).await,
        before_rejected_edit,
        "rejected sibling edit must be atomic"
    );
    for path in [selected, ancestor] {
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
            .expect("selected-closure document");
        let objective = document
            .sections
            .iter()
            .find(|section| section.kind == SectionKindInput::Objective)
            .expect("selected-closure objective");
        let expected_generation = document.generation.expect("current document generation");
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: Some(guard.clone()),
                    expected_generation,
                    document_operations: vec![DocumentEditInput::Replace {
                        section_id: objective.section_id.clone(),
                        heading: objective.heading.clone(),
                        body: format!("Reconcile the exact selected closure at {path}."),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                CallerMetadata::for_worktree(&repository_path),
            )
            .await
            .expect("selected-closure planning edit");
        boundary
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new(path.into(), expected_generation + 1),
            )
            .await
            .expect("fresh selected-closure revision");
    }
    let accepted = store
        .latest_snapshot(&workspace, &project)
        .await
        .expect("accepted planning snapshot");
    let mut revisions = Vec::new();
    for (path, revision) in accepted.revisions() {
        let path_text = path.to_string();
        revisions.push(if [selected, ancestor].contains(&path_text.as_str()) {
            latest_document_revision(&store, &workspace, &path_text).await
        } else {
            revision.to_string()
        });
    }
    revisions.sort();
    let authority = session
        .reopen_authority
        .as_ref()
        .expect("session reopen authority");
    let connection = store.database.connect().expect("stale receipt connection");
    connection
        .sql_execute(
            "UPDATE coordination_direct_reopen_currentness_projection
             SET reopen_receipt_id = 'substituted-direct-reopen-receipt'
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("substitute direct-reopen receipt");
    let before_stale_publish = planning_authority_state(&store, &workspace).await;
    let stale_publish = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: guard.session_id.clone(),
                    generation: guard.generation,
                    context_digest: guard.context_digest.clone(),
                    repository_basis_digest: session.repository_basis_digest.clone(),
                    revisions: revisions.clone(),
                },
            },
            &caller,
        )
        .await;
    assert!(
        stale_publish.is_err(),
        "substituted direct-reopen receipt must reject candidate publication"
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before_stale_publish,
        "stale-receipt publication rejection must be atomic"
    );
    connection
        .sql_execute(
            "UPDATE coordination_direct_reopen_currentness_projection
             SET reopen_receipt_id = ?
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                turso::Value::Text(authority.receipt_id.clone()),
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("restore exact direct-reopen receipt");
    service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: guard.session_id,
                    generation: guard.generation,
                    context_digest: guard.context_digest,
                    repository_basis_digest: session.repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await
        .expect("direct-reopen planning candidate");
    let review = store
        .next_action(&workspace, &project)
        .await
        .expect("direct-reopen planning review");
    let review = service
        .checkout_action(review, &caller)
        .await
        .expect("planning review checkout");
    service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: review.path.clone(),
                generation: review.generation,
                context_digest: review.context_digest.clone(),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("planning review prompt");
    assert_eq!(
        verify_outcome(&service, &review, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &review, SubmissionOutcome::Completed)
        .await
        .expect("planning review completion");
    connection
        .sql_execute(
            "UPDATE coordination_direct_reopen_currentness_projection
             SET reopen_receipt_id = 'substituted-direct-reopen-receipt'
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("substitute reconciliation receipt");
    let before_stale_reconciliation = planning_authority_state(&store, &workspace).await;
    let stale_reconciliation = submit_outcome(&service, &review, SubmissionOutcome::Accepted).await;
    assert!(
        stale_reconciliation.is_err(),
        "substituted direct-reopen receipt must reject reconciliation acceptance"
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before_stale_reconciliation,
        "stale-receipt reconciliation rejection must be atomic"
    );
    connection
        .sql_execute(
            "UPDATE coordination_direct_reopen_currentness_projection
             SET reopen_receipt_id = ?
             WHERE workspace_id = ? AND project_path = ?",
            vec![
                turso::Value::Text(authority.receipt_id.clone()),
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("restore reconciliation receipt");
    submit_outcome(&service, &review, SubmissionOutcome::Accepted)
        .await
        .expect("planning review acceptance");

    let after_generations = document_generations(&store, &workspace).await;
    assert_eq!(
        after_generations[selected],
        before_generations[selected] + 1
    );
    assert_eq!(
        latest_document_revision(&store, &workspace, sibling).await,
        before_sibling_revision,
        "unaffected sibling immutable revision must remain unchanged"
    );
    assert_eq!(
        entity_identity(&store, &workspace, selected).await,
        selected_identity,
        "reconciliation must retain the materialized selected identity"
    );
    assert_eq!(
        entity_identity(&store, &workspace, sibling).await,
        sibling_identity,
        "reconciliation must not reparent or rewrite the materialized sibling"
    );
    assert!(
        action_ids_in_event_ledger(&store, &workspace, &completed_evidence).await,
        "accepted implementation evidence remains in the append-only ledger"
    );
    let action = store
        .next_action(
            &workspace,
            &HierarchyPath::parse(selected).expect("selected task path"),
        )
        .await
        .expect("fresh selected task work");
    assert_eq!(action.target_path.to_string(), selected);
    assert!(action.generation > 1);

    let retry = service
        .coordinator_reopen(
            Parameters(reopen_request.clone()),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("exact reopen retry");
    assert_eq!(retry.structured_content, Some(reopened_receipt));
    let changed = service
        .coordinator_reopen(
            Parameters(CoordinatorReopenRequest {
                reason: "changed occupied reconciliation intent".into(),
                ..reopen_request
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect_err("changed reopen retry");
    assert!(!changed.into_failure().retryable);

    let before_rebuild = store
        .role_projection_bytes()
        .await
        .expect("projection before rebuild");
    store
        .rebuild_projections()
        .await
        .expect("direct-reopen reconciliation replay");
    assert_eq!(
        store
            .role_projection_bytes()
            .await
            .expect("projection after rebuild"),
        before_rebuild
    );
    drop(connection);
    drop(boundary);
    drop(service);
    drop(store);
    let restarted = CoordinationStore::open_isolated(&database)
        .await
        .expect("restart reconciled coordination store");
    assert_eq!(
        entity_identity(&restarted, &workspace, selected).await,
        selected_identity
    );
    assert!(action_ids_in_event_ledger(&restarted, &workspace, &completed_evidence).await);
    assert_eq!(
        latest_document_revision(&restarted, &workspace, sibling).await,
        before_sibling_revision
    );
    restarted
        .purge_workspace(&workspace)
        .await
        .expect("purge direct-reopen session history");
    assert!(
        restarted
            .planning_session_view(&workspace, &project)
            .await
            .expect("purged session readback")
            .is_none()
    );
    drop(restarted);
    std::fs::remove_dir_all(root).expect("front-door reconciliation cleanup");
}

#[tokio::test]
async fn direct_reopen_candidate_rejects_out_of_closure_revision_atomically() {
    use crate::coordination::{
        command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
        role::{
            CoordinatorCreateReference, CoordinatorEditRequest, CoordinatorPromptRequest,
            CoordinatorPublishOperation, CoordinatorPublishRequest, DocumentEditInput,
            DocumentReadRequest, SectionKindInput,
        },
    };

    let (store, workspace, project, repository, actor) = completed_fixture(2).await;
    let repository_path = repository.path().canonicalize().expect("repository path");
    let service = self::service(store.clone());
    let caller = caller_workspace(&repository_path).await;
    let selected = "P02/I01/S01/C01/T01";
    let sibling = "P02/I01/S01/C01/T02";
    let generations = document_generations(&store, &workspace).await;
    store
        .direct_reopen(&actor, &workspace, request(selected, generations[selected]))
        .await
        .expect("direct reopen selected task");
    service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("closure-bound planning prompt");
    let session = store
        .planning_session_view(&workspace, &project)
        .await
        .expect("session readback")
        .expect("current closure-bound session");
    let guard = CoordinatorCreateReference {
        session_id: session.session_id.clone(),
        project_path: session.project_path.clone(),
        generation: session.generation,
        context_digest: session.context_digest.clone(),
    };
    let boundary = CoordinationCommandBoundary::new(store.clone());
    let sibling_document = boundary
        .read_document(
            caller.workspace_key(),
            DocumentReadRequest {
                path: sibling.into(),
                offset: None,
                limit: None,
                body_limit_bytes: None,
            },
        )
        .await
        .expect("sibling document");
    let sibling_objective = sibling_document
        .sections
        .iter()
        .find(|section| section.kind == SectionKindInput::Objective)
        .expect("sibling objective");
    let sibling_generation = sibling_document
        .generation
        .expect("sibling document generation");
    boundary
        .edit_in_workspace(
            &workspace,
            CoordinatorEditRequest {
                path: sibling.into(),
                planning_session: None,
                expected_generation: sibling_generation,
                document_operations: vec![DocumentEditInput::Replace {
                    section_id: sibling_objective.section_id.clone(),
                    heading: sibling_objective.heading.clone(),
                    body: "Pre-existing sibling draft outside the selected closure.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("test-only pre-existing sibling draft");
    boundary
        .publish_revision_in_workspace(
            &workspace,
            PublishDocumentRevision::new(sibling.into(), sibling_generation + 1),
        )
        .await
        .expect("sibling immutable revision");
    let accepted = store
        .latest_snapshot(&workspace, &project)
        .await
        .expect("accepted snapshot");
    let mut revisions = Vec::new();
    for (path, revision) in accepted.revisions() {
        revisions.push(if path.to_string() == sibling {
            latest_document_revision(&store, &workspace, sibling).await
        } else {
            revision.to_string()
        });
    }
    revisions.sort();
    let before = planning_authority_state(&store, &workspace).await;
    let rejected = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: guard.session_id,
                    generation: guard.generation,
                    context_digest: guard.context_digest,
                    repository_basis_digest: session.repository_basis_digest,
                    revisions,
                },
            },
            &caller,
        )
        .await;
    assert!(
        rejected.is_err(),
        "candidate publication must reject an out-of-closure sibling revision"
    );
    assert_eq!(
        planning_authority_state(&store, &workspace).await,
        before,
        "out-of-closure candidate rejection must be atomic"
    );
}

async fn latest_document_revision(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> String {
    let connection = store.database.connect().expect("revision connection");
    let mut rows = connection
        .sql_query(
            "SELECT revision_path FROM coordination_document_revisions
             WHERE workspace_id = ? AND entity_path = ?
             ORDER BY revision_number DESC LIMIT 1",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(path.into()),
            ],
        )
        .await
        .expect("latest document revision lookup");
    rows.next()
        .await
        .expect("revision row")
        .expect("latest document revision")
        .get::<String>(0)
        .expect("revision path")
}

async fn planning_authority_state(store: &CoordinationStore, workspace: &WorkspaceId) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "core_cursor": store
            .core_workspace_cursor(workspace)
            .await
            .expect("planning authority core cursor"),
        "event_count": store.event_count().await.expect("planning authority event count"),
        "planning": String::from_utf8(
            store
                .planning_state_bytes()
                .await
                .expect("planning authority projection")
        )
        .expect("planning projection UTF-8"),
        "role": String::from_utf8(
            store
                .role_projection_bytes()
                .await
                .expect("planning authority role projection")
        )
        .expect("role projection UTF-8"),
        "durable": durable_state(store, workspace).await,
    }))
    .expect("planning authority state")
}

async fn entity_identity(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> (String, Option<String>) {
    let connection = store.database.connect().expect("entity connection");
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, parent_entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND archived = 0",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(path.into()),
            ],
        )
        .await
        .expect("entity identity lookup");
    let row = rows
        .next()
        .await
        .expect("entity row")
        .expect("current entity identity");
    (
        row.get::<String>(0).expect("entity ID"),
        row.get::<Option<String>>(1).expect("parent entity ID"),
    )
}

async fn accepted_action_ids(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &str,
) -> Vec<String> {
    let connection = store.database.connect().expect("action connection");
    let mut rows = connection
        .sql_query(
            "SELECT action_id FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ? AND state = 'accepted'
             ORDER BY action_id",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(path.into()),
            ],
        )
        .await
        .expect("accepted action evidence lookup");
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await.expect("accepted action row") {
        ids.push(row.get::<String>(0).expect("accepted action ID"));
    }
    ids
}

async fn action_ids_in_event_ledger(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    action_ids: &[String],
) -> bool {
    let connection = store.database.connect().expect("event ledger connection");
    for action_id in action_ids {
        let mut rows = connection
            .sql_query(
                "SELECT 1 FROM coordination_role_events
                 WHERE workspace_id = ?
                   AND (instr(command_json, ?) > 0 OR instr(payload_json, ?) > 0)
                 LIMIT 1",
                vec![
                    turso::Value::Text(workspace.to_string()),
                    turso::Value::Text(action_id.clone()),
                    turso::Value::Text(action_id.clone()),
                ],
            )
            .await
            .expect("action evidence event lookup");
        if rows
            .next()
            .await
            .expect("action evidence event row")
            .is_none()
        {
            return false;
        }
    }
    true
}
