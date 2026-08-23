use super::*;

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::support::{caller_workspace, submit_outcome};
use crate::coordination::{
    direct_reopen_tests::{
        accepted_sequence_fixture, completed_fixture, document_generations, durable_state,
    },
    role::direct_reopen_contract::{CoordinatorReopenRequest, DirectReopenKind},
    role_tests::{complete_project, lifecycle_store_isolated_with_task_count},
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
async fn reconciliation_reallocates_remaining_work_without_reparenting_materialized_paths() {
    use crate::coordination::{
        command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
        role::{
            CoordinatorCreateReference, CoordinatorEditRequest, CoordinatorPromptRequest,
            CoordinatorPublishOperation, CoordinatorPublishRequest, DocumentEditInput,
            DocumentReadRequest, SectionKindInput, SequenceEditInput, SubmissionOutcome,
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
    let new_initiative = "P02/I02";
    let new_sequence = "P02/I02/S01";
    let new_cycle = "P02/I02/S01/C01";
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
    let guard = CoordinatorCreateReference {
        session_id: session.session_id.clone(),
        project_path: session.project_path.clone(),
        generation: session.generation,
        context_digest: session.context_digest.clone(),
    };

    let boundary = CoordinationCommandBoundary::new(store.clone());
    let mut cursor = store
        .workspace_cursor(&workspace)
        .await
        .expect("planning allocation cursor");
    for (parent, title, expected_path) in [
        ("P02", "Remaining Work", new_initiative),
        (new_initiative, "Remaining Work Sequence", new_sequence),
    ] {
        let created = service
            .coordinator_create(
                Parameters(CoordinatorCreateRequest::Allocate {
                    parent: Some(parent.into()),
                    title: title.into(),
                    expected_workspace_cursor: cursor,
                    authorization: Some(guard.clone()),
                }),
                CallerMetadata::for_worktree(&repository_path),
            )
            .await
            .expect("remaining-work allocation")
            .0;
        let CoordinatorCreateResult::Allocated(created) = created else {
            panic!("ordinary remaining-work allocation returned materialization")
        };
        assert_eq!(created.path, expected_path);
        cursor = created.workspace_cursor;
    }
    for path in [new_initiative] {
        service
            .coordinator_edit(
                Parameters(CoordinatorEditRequest {
                    path: path.into(),
                    planning_session: Some(guard.clone()),
                    expected_generation: 0,
                    document_operations: vec![DocumentEditInput::Insert {
                        parent_section_id: None,
                        ordinal: 1,
                        heading: "Objective".into(),
                        body: format!(
                            "Allocate remaining work to {new_initiative} through {new_cycle}."
                        ),
                        section_kind: SectionKindInput::Objective,
                    }],
                    dependency_operations: Vec::new(),
                    sequence_operations: Vec::new(),
                    expected_workspace_cursor: None,
                }),
                CallerMetadata::for_worktree(&repository_path),
            )
            .await
            .expect("remaining-work planning document");
        boundary
            .publish_revision_in_workspace(&workspace, PublishDocumentRevision::new(path.into(), 1))
            .await
            .expect("remaining-work immutable revision");
    }
    let declaration: SequenceEditInput = serde_json::from_value(serde_json::json!({
        "operation": "declare_cycle",
        "title": "Remaining Work Cycle",
        "outcome": "Complete the exact remaining work moved from the underestimated materialized cycle",
        "repository": "pisct",
        "specification_sections": ["P13-S04.4"],
        "entry_conditions": ["Prior completed evidence remains retained"],
        "exit_evidence": ["Remaining work is accepted through planning review"],
        "handoff": "Materialize the reviewed cycle when it becomes available"
    }))
    .expect("remaining-work cycle declaration");
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: new_sequence.into(),
                planning_session: Some(guard.clone()),
                expected_generation: 0,
                document_operations: vec![DocumentEditInput::Insert {
                    parent_section_id: None,
                    ordinal: 1,
                    heading: "Objective".into(),
                    body: format!(
                        "Allocate remaining work to {new_initiative} through {new_cycle}."
                    ),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: vec![declaration],
                expected_workspace_cursor: Some(cursor),
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("remaining-work sequence planning");
    boundary
        .publish_revision_in_workspace(
            &workspace,
            PublishDocumentRevision::new(new_sequence.into(), 1),
        )
        .await
        .expect("remaining-work sequence immutable revision");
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
        .expect("reopened task document");
    let objective = document
        .sections
        .iter()
        .find(|section| section.kind == SectionKindInput::Objective)
        .expect("task objective");
    service
        .coordinator_edit(
            Parameters(CoordinatorEditRequest {
                path: selected.into(),
                planning_session: Some(guard.clone()),
                expected_generation: before_generations[selected] + 1,
                document_operations: vec![DocumentEditInput::Replace {
                    section_id: objective.section_id.clone(),
                    heading: objective.heading.clone(),
                    body: "Reallocate the remaining task through the reopened cycle without changing its materialized path.".into(),
                    section_kind: SectionKindInput::Objective,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            }),
            CallerMetadata::for_worktree(&repository_path),
        )
        .await
        .expect("direct-reopen planning edit");
    boundary
        .publish_revision_in_workspace(
            &workspace,
            PublishDocumentRevision::new(selected.into(), before_generations[selected] + 2),
        )
        .await
        .expect("fresh immutable reopened revision");
    let accepted = store
        .latest_snapshot(&workspace, &project)
        .await
        .expect("accepted planning snapshot");
    let replacement_revision = latest_document_revision(&store, &workspace, selected).await;
    let mut revisions = accepted
        .revisions()
        .iter()
        .map(|(path, revision)| {
            if path.to_string() == selected {
                replacement_revision.clone()
            } else {
                revision.to_string()
            }
        })
        .collect::<Vec<_>>();
    for path in [new_initiative, new_sequence] {
        revisions.push(latest_document_revision(&store, &workspace, path).await);
    }
    revisions.sort();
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
    submit_outcome(&service, &review, SubmissionOutcome::Completed)
        .await
        .expect("planning review completion");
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
    let project_identity = entity_identity(&store, &workspace, "P02").await.0;
    let initiative_identity = entity_identity(&store, &workspace, new_initiative).await;
    let sequence_identity = entity_identity(&store, &workspace, new_sequence).await;
    assert_eq!(
        initiative_identity.1.as_deref(),
        Some(project_identity.as_str())
    );
    assert_eq!(
        sequence_identity.1.as_deref(),
        Some(initiative_identity.0.as_str())
    );
    assert!(
        sequence_declaration_exists(&store, &workspace, new_sequence, new_cycle).await,
        "remaining work must be allocated to the exact new initiative and future cycle"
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
    assert!(sequence_declaration_exists(&restarted, &workspace, new_sequence, new_cycle).await);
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

async fn sequence_declaration_exists(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    sequence: &str,
    cycle: &str,
) -> bool {
    let connection = store
        .database
        .connect()
        .expect("sequence declaration connection");
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_sequence_declaration_projection
             WHERE workspace_id = ? AND sequence_path = ? AND cycle_path = ?
               AND status = 'declared' LIMIT 1",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(sequence.into()),
                turso::Value::Text(cycle.into()),
            ],
        )
        .await
        .expect("sequence declaration lookup");
    rows.next()
        .await
        .expect("sequence declaration row")
        .is_some()
}
