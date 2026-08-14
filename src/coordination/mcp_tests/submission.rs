use super::planning_review_support::{complete_planning_review, planning_review_fixture};
use super::support::{caller_workspace, tool_failure_json};
use super::*;
use crate::coordination::role::control_contract::CoordinatorSubmitRequest;
use crate::coordination::{
    lifecycle::{SubmissionReceiptTestCorruption, corrupt_latest_submission_receipt_for_test},
    mcp::{CoordinationServiceConfig, DashboardInfo},
    review_graph_storage,
    review_graph_tests::{lifecycle_boundary_fixture, lifecycle_boundary_fixture_isolated},
    role_tests::PolicyRepository,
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
    let (store, workspace_id, repository, _cycle, review, _context, tasks) =
        lifecycle_boundary_fixture().await;
    let checked_out_review = store
        .next_action(&workspace_id, &review.target_path)
        .await
        .expect("checked-out boundary review");
    let assignment = store
        .assignment_view_for_action(&checked_out_review)
        .await
        .expect("boundary assignment");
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
    (service, workspace_id, repository, assignment, targets)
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

async fn complete_boundary_review(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    assignment: &AssignmentView,
) {
    service
        .store
        .transition_assignment(
            workspace_id,
            &HierarchyPath::parse(&assignment.path).expect("boundary path"),
            assignment.generation,
            &ContextDigest::parse(&assignment.context_digest).expect("boundary context"),
            SubmissionOutcome::Completed,
        )
        .await
        .expect("boundary review completion");
}

async fn boundary_accepted_receipt_size() -> usize {
    let (service, workspace_id, repository, assignment, _) = boundary_fixture().await;
    complete_boundary_review(&service, &workspace_id, &assignment).await;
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
    complete_boundary_review(&service, &workspace_id, &assignment).await;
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
            "surgeist-agent-boundary-row-restart-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).expect("boundary row directory");
        let database = root.join("coordination.db");
        let (store, workspace_id, repository, _cycle, review, _context, tasks) =
            lifecycle_boundary_fixture_isolated(&database).await;
        let checked_out_review = store
            .next_action(&workspace_id, &review.target_path)
            .await
            .expect("checked-out boundary review");
        let assignment = store
            .assignment_view_for_action(&checked_out_review)
            .await
            .expect("boundary assignment");
        let targets = tasks
            .map(|(_, task_review)| (task_review.target_path.to_string(), task_review.generation));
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
        "surgeist-agent-boundary-receipt-startup-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("boundary receipt directory");
    let database = root.join("coordination.db");
    let (store, workspace_id, repository, _cycle, review, _context, _tasks) =
        lifecycle_boundary_fixture_isolated(&database).await;
    let checked_out_review = store
        .next_action(&workspace_id, &review.target_path)
        .await
        .expect("checked-out boundary review");
    let assignment = store
        .assignment_view_for_action(&checked_out_review)
        .await
        .expect("boundary assignment");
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
    complete_boundary_review(&service, &workspace_id, &assignment).await;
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
    assert!(!first.reseeded.is_empty());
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
