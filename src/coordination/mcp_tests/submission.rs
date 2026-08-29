use super::planning_review_support::{complete_planning_review, planning_review_fixture};
use super::support::{caller_metadata, caller_workspace, tool_failure_json, verify_outcome};
use super::*;
use crate::coordination::role::control_contract::CoordinatorSubmitRequest;
use crate::coordination::{
    lifecycle::{
        ActionRecord, SubmissionReceiptTestCorruption, corrupt_latest_submission_receipt_for_test,
    },
    mcp::{CoordinationServiceConfig, DashboardInfo},
    review_graph_storage,
    role_tests::{
        PolicyRepository, accept_initial_imported_planning, checkout_lifecycle_action,
        checkout_verified_lifecycle_action, lifecycle_store_isolated_with_task_count,
        lifecycle_store_with_task_count_and_dependencies,
        record_not_applicable_lifecycle_verification,
    },
};

#[derive(Debug, PartialEq, Eq)]
struct SubmissionAtomicState {
    role: Vec<u8>,
    assignments: Vec<u8>,
    reviews: Vec<u8>,
    cursor: i64,
    reservations: Vec<(String, Option<String>)>,
}

async fn submission_atomic_state(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
) -> SubmissionAtomicState {
    let connection = service.store.database.connect().expect("state connection");
    let mut cursor = connection
        .sql_query(
            "SELECT COALESCE(MAX(workspace_sequence), 0) FROM coordination_role_events
             WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("cursor query");
    let mut reservations = connection
        .sql_query(
            "SELECT canonical_root, active_assignment_id FROM coordination_git_worktrees
             WHERE workspace_id = ? ORDER BY canonical_root",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("reservation query");
    let mut reservation_rows = Vec::new();
    while let Some(row) = reservations.next().await.expect("reservation row") {
        reservation_rows.push((
            row.get::<String>(0).expect("reservation root"),
            row.get::<Option<String>>(1).expect("reservation owner"),
        ));
    }
    SubmissionAtomicState {
        role: service
            .store
            .role_projection_bytes()
            .await
            .expect("role state"),
        assignments: service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignment state"),
        reviews: review_graph_storage::projection_bytes(&service.store.database)
            .await
            .expect("review state"),
        cursor: cursor
            .next()
            .await
            .expect("cursor row")
            .expect("cursor value")
            .get::<i64>(0)
            .expect("cursor integer"),
        reservations: reservation_rows,
    }
}

fn planning_changes_request(
    fixture: &super::planning_review_support::PlanningReviewFixture,
    finding_count: usize,
) -> CoordinatorSubmitRequest {
    let findings = fixture
        .targets
        .iter()
        .take(finding_count)
        .enumerate()
        .map(|(index, (revision_path, section_id))| {
            serde_json::json!({
                "revision_path": revision_path,
                "section_id": section_id,
                "severity": "high",
                "summary": format!("Atomic planning finding {index}"),
                "detail": format!("Planning correction {index} must commit only with its complete receipt.")
            })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(serde_json::json!({
        "path": fixture.assignment.path,
        "generation": fixture.assignment.generation,
        "context_digest": fixture.assignment.context_digest,
        "outcome": {
            "disposition": "changes_requested",
            "report": {
                "kind": "planning",
                "disposition": "changes_requested",
                "findings": findings
            }
        }
    }))
    .expect("planning changes request")
}

async fn planning_receipt_size(section_count: usize, finding_count: usize) -> usize {
    let fixture =
        super::planning_review_support::planning_review_fixture_with_sections(section_count).await;
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let receipt = fixture
        .service
        .submit_closed(planning_changes_request(&fixture, finding_count), &caller)
        .await
        .expect("planning calibration receipt");
    serde_json::to_vec(&receipt)
        .expect("planning receipt bytes")
        .len()
}

fn planning_accepted_request(
    fixture: &super::planning_review_support::PlanningReviewFixture,
) -> CoordinatorSubmitRequest {
    serde_json::from_value(serde_json::json!({
        "path": fixture.assignment.path,
        "generation": fixture.assignment.generation,
        "context_digest": fixture.assignment.context_digest,
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "planning", "disposition": "clean"}
        }
    }))
    .expect("planning accepted request")
}

async fn planning_accepted_receipt_size() -> usize {
    let fixture = planning_review_fixture().await;
    complete_planning_review(&fixture).await;
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let receipt = fixture
        .service
        .submit_closed(planning_accepted_request(&fixture), &caller)
        .await
        .expect("planning accepted calibration receipt");
    serde_json::to_vec(&receipt)
        .expect("planning accepted receipt bytes")
        .len()
}

async fn boundary_fixture() -> (
    CoordinationService,
    WorkspaceId,
    PolicyRepository,
    AssignmentView,
    [(String, u64); 2],
) {
    let (store, workspace_id, project, repository) =
        lifecycle_store_with_task_count_and_dependencies(2, false).await;
    let (review, tasks) =
        prepare_pending_boundary_review(&store, &workspace_id, &project, &repository).await;
    let targets =
        tasks.map(|(_, task_review)| (task_review.target_path.to_string(), task_review.generation));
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
    .expect("boundary service");
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let assignment = checkout_boundary_review(&service, review, &caller).await;
    (service, workspace_id, repository, assignment, targets)
}

async fn boundary_fixture_isolated(
    database: &Path,
) -> (
    CoordinationService,
    WorkspaceId,
    PolicyRepository,
    AssignmentView,
    [(String, u64); 2],
) {
    let (store, workspace_id, project, repository) =
        lifecycle_store_isolated_with_task_count(database, 2).await;
    let (review, tasks) =
        prepare_pending_boundary_review(&store, &workspace_id, &project, &repository).await;
    let targets =
        tasks.map(|(_, task_review)| (task_review.target_path.to_string(), task_review.generation));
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
    .expect("isolated boundary service");
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let assignment = checkout_boundary_review(&service, review, &caller).await;
    (service, workspace_id, repository, assignment, targets)
}

async fn prepare_pending_boundary_review(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
) -> (ActionRecord, [(ActionRecord, ActionRecord); 2]) {
    accept_initial_imported_planning(store, workspace_id, project, repository).await;
    let task_one = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task one");
    let task_two = HierarchyPath::parse("P02/I01/S01/C01/T02").expect("task two");
    let first = accept_boundary_fixture_task(store, workspace_id, repository, &task_one, 401).await;
    let second =
        accept_boundary_fixture_task(store, workspace_id, repository, &task_two, 403).await;
    let cycle = HierarchyPath::parse("P02/I01/S01/C01").expect("cycle");
    let review = store
        .next_action(workspace_id, &cycle)
        .await
        .expect("pending cycle review");
    (review, [first, second])
}

async fn accept_boundary_fixture_task(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    repository: &PolicyRepository,
    task: &HierarchyPath,
    index: usize,
) -> (ActionRecord, ActionRecord) {
    let implementation = store
        .next_action(workspace_id, task)
        .await
        .expect("task implementation");
    let implementation_context = checkout_verified_lifecycle_action(
        store,
        workspace_id,
        repository,
        implementation.clone(),
        index,
    )
    .await;
    store
        .transition_assignment(
            workspace_id,
            task,
            implementation.generation,
            &implementation_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("implementation completion");

    let review = store
        .next_action(workspace_id, task)
        .await
        .expect("task review");
    let review_context =
        checkout_lifecycle_action(store, repository, review.clone(), index + 1).await;
    let (checked_out_review, frozen_review) = store
        .current_action_for_request(
            workspace_id,
            &review.target_path,
            review.generation,
            &review_context,
        )
        .await
        .expect("checked-out task review");
    record_not_applicable_lifecycle_verification(
        store,
        workspace_id,
        repository,
        &checked_out_review,
        &frozen_review,
    )
    .await;
    store
        .transition_assignment(
            workspace_id,
            task,
            review.generation,
            &review_context,
            SubmissionOutcome::Completed,
        )
        .await
        .expect("review completion");
    store
        .transition_assignment(
            workspace_id,
            task,
            review.generation,
            &review_context,
            SubmissionOutcome::Accepted,
        )
        .await
        .expect("review acceptance");
    (implementation, review)
}

async fn checkout_boundary_review(
    service: &CoordinationService,
    review: ActionRecord,
    caller: &CallerWorkspace,
) -> AssignmentView {
    let assignment = service
        .checkout_action(review, caller)
        .await
        .expect("MCP boundary review checkout");
    service
        .reviewer_prompt(
            Parameters(PromptRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(caller.worktree_root()),
        )
        .await
        .expect("MCP boundary review prompt");
    assert_eq!(
        verify_outcome(service, &assignment, None).await["state"],
        "not_applicable"
    );
    assignment
}

fn boundary_changes_request(
    assignment: &AssignmentView,
    targets: &[(String, u64)],
) -> CoordinatorSubmitRequest {
    let findings = targets
        .iter()
        .map(|target| {
            serde_json::json!({
                "task_path": target.0,
                "task_generation": target.1,
                "severity": "high",
                "summary": "Atomic boundary finding",
                "detail": "Boundary invalidation and reseed commit only with the complete receipt."
            })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(serde_json::json!({
        "path": assignment.path,
        "generation": assignment.generation,
        "context_digest": assignment.context_digest,
        "outcome": {
            "disposition": "changes_requested",
            "report": {
                "kind": "boundary",
                "disposition": "changes_requested",
                "findings": findings
            }
        }
    }))
    .expect("boundary changes request")
}

fn boundary_accepted_request(assignment: &AssignmentView) -> CoordinatorSubmitRequest {
    serde_json::from_value(serde_json::json!({
        "path": assignment.path,
        "generation": assignment.generation,
        "context_digest": assignment.context_digest,
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "boundary", "disposition": "clean"}
        }
    }))
    .expect("boundary accepted request")
}

fn simple_submission_request(
    assignment: &AssignmentView,
    disposition: &str,
) -> CoordinatorSubmitRequest {
    let outcome = match disposition {
        "blocked" | "returned_assignment" => serde_json::json!({
            "disposition": disposition,
            "summary": format!("Atomic {disposition} submission")
        }),
        "completed" => serde_json::json!({"disposition": disposition}),
        _ => panic!("unsupported simple submission disposition"),
    };
    serde_json::from_value(serde_json::json!({
        "path": assignment.path,
        "generation": assignment.generation,
        "context_digest": assignment.context_digest,
        "outcome": outcome
    }))
    .expect("simple submission request")
}

async fn boundary_accepted_receipt_size() -> usize {
    let (service, _workspace_id, repository, assignment, _) = boundary_fixture().await;
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let receipt = service
        .submit_closed(boundary_accepted_request(&assignment), &caller)
        .await
        .expect("boundary accepted calibration receipt");
    serde_json::to_vec(&receipt)
        .expect("boundary accepted receipt bytes")
        .len()
}

async fn boundary_receipt_size(finding_count: usize) -> usize {
    let (service, _workspace_id, repository, assignment, targets) = boundary_fixture().await;
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let receipt = service
        .submit_closed(
            boundary_changes_request(&assignment, &targets[..finding_count]),
            &caller,
        )
        .await
        .expect("boundary calibration receipt");
    serde_json::to_vec(&receipt)
        .expect("boundary receipt bytes")
        .len()
}

#[tokio::test]
async fn simple_submission_response_overflow_rolls_back_every_variant() {
    for disposition in ["blocked", "returned_assignment", "completed"] {
        let policy = super::support::required_git_policy(
            &["unselected-control-check"],
            &["coordinator"],
            &["project_finalization"],
        );
        let (repository, service, workspace_id, _project, assignment) =
            super::support::stale_submit_fixture_with_policy(&policy).await;
        if disposition == "completed" {
            repository.commit_source_change();
            assert_eq!(
                verify_outcome(&service, &assignment, None).await["state"],
                "not_applicable",
                "completed overflow fixture must establish its exact terminal gate first"
            );
        }
        let caller = caller_workspace(&repository.canonical_path()).await;
        let before = submission_atomic_state(&service, &workspace_id).await;
        let error = service
            .submit_closed_with_max_response_bytes(
                simple_submission_request(&assignment, disposition),
                &caller,
                0,
            )
            .await
            .expect_err("oversized simple submission receipt");
        assert_eq!(tool_failure_json(error)["code"], "response_too_large");
        assert_eq!(
            submission_atomic_state(&service, &workspace_id).await,
            before,
            "{disposition} mutated before receipt preflight"
        );
        service
            .store
            .rebuild_projections()
            .await
            .expect("rebuild after simple submission overflow");
        assert_eq!(
            submission_atomic_state(&service, &workspace_id).await,
            before,
            "{disposition} overflow survived rebuild"
        );
    }
}

#[tokio::test]
async fn simple_submission_exact_retry_survives_later_progress_and_rebuild() {
    for disposition in ["blocked", "returned_assignment", "completed"] {
        let policy = super::support::required_git_policy(
            &["unselected-control-check"],
            &["coordinator"],
            &["project_finalization"],
        );
        let (repository, service, workspace_id, project, assignment) =
            super::support::stale_submit_fixture_with_policy(&policy).await;
        if disposition == "completed" {
            repository.commit_source_change();
        }
        let caller = caller_workspace(&repository.canonical_path()).await;
        let request = simple_submission_request(&assignment, disposition);
        let committed = service
            .submit_closed(request.clone(), &caller)
            .await
            .expect("simple submission commit");
        let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
        let context = ContextDigest::parse(&assignment.context_digest).expect("assignment context");
        match disposition {
            "blocked" => {
                service
                    .store
                    .transition_assignment(
                        &workspace_id,
                        &path,
                        assignment.generation,
                        &context,
                        SubmissionOutcome::Returned,
                    )
                    .await
                    .expect("later blocked-assignment progress");
            }
            "returned_assignment" => {
                let returned = service
                    .store
                    .next_action(&workspace_id, &path)
                    .await
                    .expect("returned action");
                service
                    .store
                    .retry_returned(&returned)
                    .await
                    .expect("later returned-assignment progress");
            }
            "completed" => {
                let review = service
                    .store
                    .next_action(&workspace_id, &project)
                    .await
                    .expect("later review action");
                service
                    .checkout_action(review, &caller)
                    .await
                    .expect("later review checkout");
            }
            _ => unreachable!(),
        }
        service
            .store
            .rebuild_projections()
            .await
            .expect("rebuild after later progress");
        let retry = service
            .submit_closed(request, &caller)
            .await
            .expect("exact retry after later progress and rebuild");
        assert_eq!(
            serde_json::to_vec(&retry).unwrap(),
            serde_json::to_vec(&committed).unwrap(),
            "{disposition} retry bytes changed"
        );
    }
}

#[tokio::test]
async fn simple_submission_corrupt_receipt_fails_closed() {
    let policy = super::support::required_git_policy(
        &["unselected-control-check"],
        &["coordinator"],
        &["project_finalization"],
    );
    let (repository, service, workspace_id, _project, assignment) =
        super::support::stale_submit_fixture_with_policy(&policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let request = simple_submission_request(&assignment, "blocked");
    service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("blocked submission");
    corrupt_latest_submission_receipt_for_test(
        &service.store.database,
        "assignment_submitted",
        SubmissionReceiptTestCorruption::CanonicalSubstitution,
    )
    .await
    .expect("corrupt simple submission receipt");
    let before = submission_atomic_state(&service, &workspace_id).await;
    assert!(service.submit_closed(request, &caller).await.is_err());
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );
    assert!(service.store.rebuild_projections().await.is_err());
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );
}

#[tokio::test]
async fn simple_submission_exact_retry_survives_restart() {
    let root = std::env::temp_dir().join(format!(
        "pisct-simple-submission-restart-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("restart directory");
    let database = root.join("coordination.db");
    let policy = super::support::required_git_policy(
        &["unselected-control-check"],
        &["coordinator"],
        &["project_finalization"],
    );
    let repository = super::support::SubmitRepository::new();
    repository.write_policy(&policy);
    repository.commit_all("accepted policy");
    let store = crate::coordination::store::CoordinationStore::open_isolated(&database)
        .await
        .expect("isolated store");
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
    .expect("isolated service");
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
        super::support::bootstrap_entries(),
        &caller,
    )
    .await;
    service
        .store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    super::support::accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("worker action");
    let assignment = service
        .checkout_action(worker, &caller)
        .await
        .expect("worker checkout");
    let request = simple_submission_request(&assignment, "blocked");
    let committed = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("blocked submission");
    drop(service);

    let restarted = crate::coordination::store::CoordinationStore::open_isolated(&database)
        .await
        .expect("restart with valid receipt");
    let restarted = CoordinationService::from_store(
        restarted,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("restarted service");
    let retry = restarted
        .submit_closed(request, &caller)
        .await
        .expect("retry after restart");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
    drop(restarted);
    std::fs::remove_dir_all(root).expect("remove restart directory");
}

#[tokio::test]
async fn review_retry_lookup_is_exact_indexed_and_history_bounded() {
    let fixture = planning_review_fixture().await;
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let request = planning_changes_request(&fixture, 1);
    let committed = fixture
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("planning decision");
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("history connection");
    let mut selected = connection
        .sql_query(
            "SELECT sequence, workspace_sequence, command_digest,
                    historical_allocation_source, historical_allocation_event_sequence
             FROM coordination_role_events
             WHERE workspace_id = ?
               AND command_kind = 'planning_snapshot_returned_with_review'
             ORDER BY sequence DESC LIMIT 1",
            vec![Value::Text(fixture.workspace_id.to_string())],
        )
        .await
        .expect("selected retry row");
    let selected = selected
        .next()
        .await
        .expect("selected row")
        .expect("selected receipt");
    let selected_sequence = selected.get::<i64>(0).expect("selected sequence");
    let selected_workspace_sequence = selected.get::<i64>(1).expect("selected workspace sequence");
    let selected_digest = selected.get::<String>(2).expect("selected digest");
    let selected_allocation_source = selected.get::<String>(3).expect("allocation source");
    let selected_allocation_sequence = selected.get::<i64>(4).expect("allocation sequence");
    for index in 1_i64..=512 {
        let command_json = serde_json::to_string(&serde_json::json!({
            "irrelevant": index
        }))
        .unwrap();
        connection
            .sql_execute(
                "INSERT INTO coordination_role_events (
                    sequence, event_id, workspace_sequence, workspace_id,
                    historical_allocation_cursor, historical_allocation_source,
                    historical_allocation_event_sequence, command_digest, command_kind,
                    subject_path, command_json, payload_json
                 ) VALUES (?, ?, ?, ?,
                    (SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?),
                    ?, ?, ?, 'irrelevant_history', ?, ?, '{}')",
                vec![
                    Value::Integer(selected_sequence + index),
                    Value::Text(uuid::Uuid::now_v7().to_string()),
                    Value::Integer(selected_workspace_sequence + index),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(fixture.workspace_id.to_string()),
                    Value::Text(selected_allocation_source.clone()),
                    Value::Integer(selected_allocation_sequence),
                    Value::Text(crate::coordination::sha256::digest_hex(
                        command_json.as_bytes(),
                    )),
                    Value::Text(fixture.assignment.path.clone()),
                    Value::Text(command_json),
                ],
            )
            .await
            .expect("irrelevant history row");
    }
    let retry = fixture
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("exact old retry through high history");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );

    let duplicate = connection
        .sql_execute(
            "INSERT INTO coordination_role_events (
                sequence, event_id, workspace_sequence, workspace_id,
                historical_allocation_cursor, historical_allocation_source,
                historical_allocation_event_sequence, command_digest, command_kind,
                subject_path, command_json, payload_json
             ) VALUES (?, ?, ?, ?,
                (SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?),
                ?, ?, ?, 'collision', ?, '{}', '{}')",
            vec![
                Value::Integer(selected_sequence + 513),
                Value::Text(uuid::Uuid::now_v7().to_string()),
                Value::Integer(selected_workspace_sequence + 513),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(fixture.workspace_id.to_string()),
                Value::Text(selected_allocation_source),
                Value::Integer(selected_allocation_sequence),
                Value::Text(selected_digest),
                Value::Text(fixture.assignment.path.clone()),
            ],
        )
        .await;
    assert!(duplicate.is_err(), "duplicate retry digest was admitted");

    let mut wrong = serde_json::to_value(request).expect("wrong-key request value");
    wrong["outcome"]["report"]["findings"][0]["detail"] =
        serde_json::json!("A changed report must not retrieve the old receipt.");
    let wrong = serde_json::from_value(wrong).expect("wrong-key request");
    let assignments_before = fixture
        .service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignment projection before wrong key");
    assert!(fixture.service.submit_closed(wrong, &caller).await.is_err());
    assert_eq!(
        fixture
            .service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignment projection after wrong key"),
        assignments_before
    );

    for accepted in [false, true] {
        let (service, workspace_id, repository, assignment, targets) = boundary_fixture().await;
        let caller =
            caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
        let request = if accepted {
            boundary_accepted_request(&assignment)
        } else {
            boundary_changes_request(&assignment, &targets)
        };
        let committed = service
            .submit_closed(request.clone(), &caller)
            .await
            .expect("boundary decision");
        let connection = service.store.database.connect().expect("boundary history");
        let mut selected = connection
            .sql_query(
                "SELECT sequence, workspace_sequence, historical_allocation_source,
                        historical_allocation_event_sequence
                 FROM coordination_role_events
                 WHERE workspace_id = ? AND command_kind = ? ORDER BY sequence DESC LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(
                        if accepted {
                            "boundary_review_accepted"
                        } else {
                            "boundary_review_changes_requested"
                        }
                        .into(),
                    ),
                ],
            )
            .await
            .expect("boundary retry row");
        let selected = selected
            .next()
            .await
            .expect("boundary selected row")
            .expect("boundary receipt");
        let sequence = selected.get::<i64>(0).expect("boundary sequence");
        let workspace_sequence = selected.get::<i64>(1).expect("boundary workspace sequence");
        let allocation_source = selected
            .get::<String>(2)
            .expect("boundary allocation source");
        let allocation_sequence = selected
            .get::<i64>(3)
            .expect("boundary allocation sequence");
        for index in 1_i64..=256 {
            let command_json = serde_json::to_string(&serde_json::json!({
                "irrelevant_boundary": index
            }))
            .unwrap();
            connection
                .sql_execute(
                    "INSERT INTO coordination_role_events (
                        sequence, event_id, workspace_sequence, workspace_id,
                        historical_allocation_cursor, historical_allocation_source,
                        historical_allocation_event_sequence, command_digest, command_kind,
                        subject_path, command_json, payload_json
                     ) VALUES (?, ?, ?, ?,
                        (SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?),
                        ?, ?, ?, 'irrelevant_boundary_history', ?, ?, '{}')",
                    vec![
                        Value::Integer(sequence + index),
                        Value::Text(uuid::Uuid::now_v7().to_string()),
                        Value::Integer(workspace_sequence + index),
                        Value::Text(workspace_id.to_string()),
                        Value::Text(workspace_id.to_string()),
                        Value::Text(allocation_source.clone()),
                        Value::Integer(allocation_sequence),
                        Value::Text(crate::coordination::sha256::digest_hex(
                            command_json.as_bytes(),
                        )),
                        Value::Text(assignment.path.clone()),
                        Value::Text(command_json),
                    ],
                )
                .await
                .expect("irrelevant boundary history row");
        }
        let retry = service
            .submit_closed(request, &caller)
            .await
            .expect("exact old boundary retry through high history");
        assert_eq!(
            serde_json::to_vec(&retry).unwrap(),
            serde_json::to_vec(&committed).unwrap(),
            "boundary retry bytes changed for accepted={accepted}"
        );
    }
}

#[tokio::test]
async fn planning_changes_requested_response_overflow_rolls_back_and_smaller_retry_commits() {
    let small_size = planning_receipt_size(1, 1).await;
    let large_size = planning_receipt_size(64, 64).await;
    assert!(large_size > small_size, "planning receipt calibration");
    let limit = small_size + (large_size - small_size) / 2;

    let fixture = super::planning_review_support::planning_review_fixture_with_sections(64).await;
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let before = submission_atomic_state(&fixture.service, &fixture.workspace_id).await;
    let error = fixture
        .service
        .submit_closed_with_max_response_bytes(
            planning_changes_request(&fixture, 64),
            &caller,
            limit,
        )
        .await
        .expect_err("oversized planning receipt");
    assert_eq!(tool_failure_json(error)["code"], "response_too_large");
    assert_eq!(
        submission_atomic_state(&fixture.service, &fixture.workspace_id,).await,
        before
    );
    fixture
        .service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild after planning overflow");
    assert_eq!(
        submission_atomic_state(&fixture.service, &fixture.workspace_id,).await,
        before
    );

    let request = planning_changes_request(&fixture, 1);
    let committed = fixture
        .service
        .submit_closed_with_max_response_bytes(request.clone(), &caller, limit)
        .await
        .expect("smaller planning retry");
    fixture
        .service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild committed planning receipt");
    let retry = fixture
        .service
        .submit_closed_with_max_response_bytes(request, &caller, limit)
        .await
        .expect("planning commit-before-ack retry");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
}

#[tokio::test]
async fn planning_accepted_response_overflow_rolls_back_before_clean_retry_commits() {
    let limit = planning_accepted_receipt_size()
        .await
        .checked_sub(1)
        .expect("accepted receipt is nonempty");
    let fixture = planning_review_fixture().await;
    complete_planning_review(&fixture).await;
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let before = submission_atomic_state(&fixture.service, &fixture.workspace_id).await;
    let request = planning_accepted_request(&fixture);
    let error = fixture
        .service
        .submit_closed_with_max_response_bytes(request.clone(), &caller, limit)
        .await
        .expect_err("oversized accepted planning receipt");
    assert_eq!(tool_failure_json(error)["code"], "response_too_large");
    assert_eq!(
        submission_atomic_state(&fixture.service, &fixture.workspace_id,).await,
        before
    );
    fixture
        .service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild after accepted overflow");
    assert_eq!(
        submission_atomic_state(&fixture.service, &fixture.workspace_id,).await,
        before
    );

    let committed = fixture
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("accepted clean retry");
    fixture
        .service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild committed accepted receipt");
    let retry = fixture
        .service
        .submit_closed(request, &caller)
        .await
        .expect("accepted commit-before-ack retry");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
}

#[tokio::test]
async fn boundary_changes_requested_response_overflow_rolls_back_and_smaller_retry_commits() {
    let small_size = boundary_receipt_size(1).await;
    let large_size = boundary_receipt_size(2).await;
    assert!(large_size > small_size, "boundary receipt calibration");
    let limit = small_size + (large_size - small_size) / 2;

    let (service, workspace_id, repository, assignment, targets) = boundary_fixture().await;
    let before = submission_atomic_state(&service, &workspace_id).await;
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let error = service
        .submit_closed_with_max_response_bytes(
            boundary_changes_request(&assignment, &targets),
            &caller,
            limit,
        )
        .await
        .expect_err("oversized boundary receipt");
    assert_eq!(tool_failure_json(error)["code"], "response_too_large");
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild after boundary overflow");
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );

    let request = boundary_changes_request(&assignment, &targets[..1]);
    let committed = service
        .submit_closed_with_max_response_bytes(request.clone(), &caller, limit)
        .await
        .expect("smaller boundary retry");
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild committed boundary receipt");
    let retry = service
        .submit_closed_with_max_response_bytes(request, &caller, limit)
        .await
        .expect("boundary commit-before-ack retry");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
}

#[tokio::test]
async fn boundary_accepted_response_overflow_rolls_back_before_clean_retry_commits() {
    let limit = boundary_accepted_receipt_size()
        .await
        .checked_sub(1)
        .expect("accepted boundary receipt is nonempty");
    let (service, workspace_id, repository, assignment, _) = boundary_fixture().await;
    let before = submission_atomic_state(&service, &workspace_id).await;
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let request = boundary_accepted_request(&assignment);
    let error = service
        .submit_closed_with_max_response_bytes(request.clone(), &caller, limit)
        .await
        .expect_err("oversized accepted boundary receipt");
    assert_eq!(tool_failure_json(error)["code"], "response_too_large");
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild after accepted boundary overflow");
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );

    let committed = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("accepted boundary retry");
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild committed accepted boundary receipt");
    let retry = service
        .submit_closed(request, &caller)
        .await
        .expect("accepted boundary commit-before-ack retry");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
}

#[tokio::test]
async fn boundary_canonical_submission_receipt_corruption_fails_live_restart_and_rebuild() {
    for corruption in [
        SubmissionReceiptTestCorruption::OrderedRows,
        SubmissionReceiptTestCorruption::RowOmission,
    ] {
        let root = std::env::temp_dir().join(format!(
            "pisct-boundary-row-restart-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("boundary row directory");
        let database = root.join("coordination.db");
        let (service, workspace_id, repository, assignment, targets) =
            boundary_fixture_isolated(&database).await;
        let caller =
            caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
        let request = boundary_changes_request(&assignment, &targets);
        let committed = service
            .submit_closed(request.clone(), &caller)
            .await
            .expect("boundary changes decision");
        drop(service);
        let restarted = crate::coordination::store::CoordinationStore::open_isolated(&database)
            .await
            .expect("valid boundary row receipt restarts");
        let service = CoordinationService::from_store(
            restarted,
            CoordinationServiceConfig {
                dashboard: DashboardInfo {
                    dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                    binding: "127.0.0.1:1".into(),
                    local_only: true,
                },
            },
        )
        .expect("restarted boundary service");
        assert_eq!(
            serde_json::to_vec(
                &service
                    .submit_closed(request.clone(), &caller)
                    .await
                    .expect("boundary row retry after restart")
            )
            .unwrap(),
            serde_json::to_vec(&committed).unwrap()
        );
        corrupt_latest_submission_receipt_for_test(
            &service.store.database,
            "boundary_review_changes_requested",
            corruption,
        )
        .await
        .expect("canonical boundary receipt corruption");
        let before = submission_atomic_state(&service, &workspace_id).await;
        assert!(service.submit_closed(request, &caller).await.is_err());
        assert_eq!(
            submission_atomic_state(&service, &workspace_id).await,
            before
        );
        assert!(service.store.rebuild_projections().await.is_err());
        assert_eq!(
            submission_atomic_state(&service, &workspace_id).await,
            before
        );
        drop(service);
        assert!(
            crate::coordination::store::CoordinationStore::open_isolated(&database)
                .await
                .is_err()
        );
        std::fs::remove_dir_all(root).expect("remove boundary row directory");
    }

    let root = std::env::temp_dir().join(format!(
        "pisct-boundary-receipt-startup-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("boundary receipt directory");
    let database = root.join("coordination.db");
    let (service, workspace_id, repository, assignment, _targets) =
        boundary_fixture_isolated(&database).await;
    let caller =
        caller_workspace(&repository.path().canonicalize().expect("boundary worktree")).await;
    let request = boundary_accepted_request(&assignment);
    let committed = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("accepted boundary decision");
    drop(service);
    let restarted_store = crate::coordination::store::CoordinationStore::open_isolated(&database)
        .await
        .expect("valid accepted boundary receipt restarts");
    let service = CoordinationService::from_store(
        restarted_store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("restarted boundary service");
    let restarted_retry = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("accepted boundary retry after restart");
    assert_eq!(
        serde_json::to_vec(&restarted_retry).unwrap(),
        serde_json::to_vec(&committed).unwrap()
    );
    corrupt_latest_submission_receipt_for_test(
        &service.store.database,
        "boundary_review_accepted",
        SubmissionReceiptTestCorruption::CoherentReviewDecisionSubstitution,
    )
    .await
    .expect("accepted boundary receipt corruption");
    let before = submission_atomic_state(&service, &workspace_id).await;
    assert!(service.submit_closed(request, &caller).await.is_err());
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );
    assert!(service.store.rebuild_projections().await.is_err());
    assert_eq!(
        submission_atomic_state(&service, &workspace_id).await,
        before
    );
    drop(service);
    assert!(
        crate::coordination::store::CoordinationStore::open_isolated(&database)
            .await
            .is_err()
    );
    std::fs::remove_dir_all(root).expect("remove boundary receipt directory");
}

#[tokio::test]
pub(crate) async fn submission_receipt_is_complete_retryable_and_scope_exact() {
    let request = serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
        "path": "P09/I01/S01/C05/T07",
        "generation": 7,
        "context_digest": format!("sha256:{}", "a".repeat(64)),
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "boundary", "disposition": "clean"}
        }
    }));

    assert!(
        request.is_ok(),
        "the final closed submit union must deserialize"
    );
    assert!(
        serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
            "path": "P09/I01/S01/C05/T07",
            "generation": 7,
            "context_digest": format!("sha256:{}", "a".repeat(64)),
            "outcome": {"disposition": "completed", "report": null}
        }))
        .is_err()
    );

    let fixture = planning_review_fixture().await;
    let (revision_path, section_id) = &fixture.targets[0];
    let request = serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
        "path": fixture.assignment.path,
        "generation": fixture.assignment.generation,
        "context_digest": fixture.assignment.context_digest,
        "outcome": {
            "disposition": "changes_requested",
            "report": {
                "kind": "planning",
                "disposition": "changes_requested",
                "findings": [{
                    "revision_path": revision_path,
                    "section_id": section_id,
                    "severity": "high",
                    "summary": "Frozen target needs correction.",
                    "detail": "The finding is bound to this exact frozen revision and section."
                }]
            }
        }
    }))
    .expect("closed planning changes request");
    let caller = caller_workspace(&fixture.repository.canonical_path()).await;
    let first = fixture
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("closed submission");
    assert_eq!(first.path, fixture.assignment.path);
    assert_eq!(first.generation, fixture.assignment.generation);
    assert_eq!(first.assignment_id.len(), 36);
    assert_eq!(first.outcome, SubmissionDisposition::ChangesRequested);
    let review = first.review_receipt.as_ref().expect("review receipt");
    assert_eq!(
        review.finding_targets,
        vec![format!("{revision_path}#{section_id}")]
    );
    assert!(
        first.reseeded.is_empty(),
        "planning return resumes the session without seeding a live author action"
    );
    assert_eq!(review.invalidated, first.invalidated);
    assert_eq!(review.reseeded, first.reseeded);
    let after_first = fixture
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("projection after first submission");
    let retry = fixture
        .service
        .submit_closed(request, &caller)
        .await
        .expect("exact submission retry");
    assert_eq!(retry, first);
    assert_eq!(
        fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("projection after retry"),
        after_first
    );

    let clean = planning_review_fixture().await;
    complete_planning_review(&clean).await;
    let request = serde_json::from_value::<CoordinatorSubmitRequest>(serde_json::json!({
        "path": clean.assignment.path,
        "generation": clean.assignment.generation,
        "context_digest": clean.assignment.context_digest,
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "planning", "disposition": "clean"}
        }
    }))
    .expect("closed planning clean request");
    let caller = caller_workspace(&clean.repository.canonical_path()).await;
    let accepted = clean
        .service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("closed clean submission");
    let accepted_projection = clean
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("projection after clean submission");
    let accepted_retry = clean
        .service
        .submit_closed(request, &caller)
        .await
        .expect("closed clean exact retry");
    assert_eq!(accepted_retry, accepted);
    assert_eq!(accepted.before.state, AssignmentStateInput::CheckedOut);
    assert_eq!(accepted.after.state, AssignmentStateInput::Accepted);
    assert_eq!(accepted.outcome, SubmissionDisposition::Accepted);
    assert!(accepted.review_receipt.is_some());
    assert_eq!(
        clean
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("projection after clean retry"),
        accepted_projection
    );
}
