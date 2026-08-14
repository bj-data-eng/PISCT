use super::planning_review_support::*;
use super::support::*;
use super::*;

#[tokio::test]
#[cfg(any())]
async fn parent_candidate_admin_recovery_keeps_review_and_allows_fresh_reviewer() {
    let (store, workspace, project, repository, session_id) =
        crate::coordination::parent_reauthoring_tests::review::enter_candidate_review().await;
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
    .unwrap();
    let caller = caller_workspace(&repository.path().canonicalize().unwrap()).await;
    let action = service
        .store
        .next_action(&workspace, &project)
        .await
        .unwrap();
    let assignment = service.checkout_action(action, &caller).await.unwrap();
    let result = service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReturnAssignment {
                    path: project.to_string(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    reason: "replace unavailable reviewer".into(),
                },
            }),
            caller_metadata(&repository.path().canonicalize().unwrap()),
        )
        .await
        .unwrap()
        .0;
    assert_eq!(
        result.operation,
        "planning_review_administratively_returned"
    );
    assert!(result.review_report.is_none());
    let returned = service
        .store_for_test()
        .next_action(&workspace, &project)
        .await
        .unwrap();
    assert_eq!(returned.state, StoredAssignmentState::Returned);
    let fresh = service
        .store_for_test()
        .retry_returned(&returned)
        .await
        .unwrap();
    assert_eq!(fresh.generation, assignment.generation + 1);
    let connection = service.store_for_test().database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT state FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND session_id = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(session_id),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap(),
        "candidate_review"
    );
}

#[tokio::test]
async fn planning_review_admin_recovery_is_explicit_and_report_free() {
    for release in [false, true] {
        let fixture = planning_review_fixture().await;
        let correction = if release {
            AdminCorrectionOperation::ReleaseReservation {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                reason: "reviewer process exited".into(),
            }
        } else {
            AdminCorrectionOperation::ReturnAssignment {
                path: fixture.assignment.path.clone(),
                generation: fixture.assignment.generation,
                context_digest: fixture.assignment.context_digest.clone(),
                reason: "reviewer process exited".into(),
            }
        };
        let result = fixture
            .service
            .admin_correct(
                Parameters(AdminCorrectionRequest { correction }),
                caller_metadata(&fixture.repository.canonical_path()),
            )
            .await
            .expect("planning-review administrative recovery")
            .0;
        assert_eq!(
            result.operation,
            "planning_review_administratively_returned"
        );
        assert_eq!(result.detail, "planning review administratively returned");
        assert_eq!(
            result.context_digest.as_deref(),
            Some(fixture.assignment.context_digest.as_str())
        );
        assert!(result.review_report.is_none());

        let (command_kind, event) = latest_role_event(&fixture).await;
        assert_eq!(command_kind, "planning_snapshot_administratively_returned");
        assert_eq!(
            event["event"],
            "planning_snapshot_administratively_returned"
        );
        assert_eq!(event["recovery"]["reason"], "reviewer process exited");
        assert!(event["recovery"].get("review_report").is_none());

        let status = public_status(&fixture, &fixture.project.to_string()).await;
        assert_eq!(status["scope"]["review_records"]["findings"]["total"], 0);
        assert_eq!(status["scope"]["review_records"]["evidence"]["total"], 0);
    }
}

#[tokio::test]
async fn planning_review_admin_recovery_preserves_errors_and_non_planning_behavior() {
    let fixture = planning_review_fixture().await;
    let error = fixture
        .service
        .admin_correct(
            Parameters(AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReturnAssignment {
                    path: fixture.assignment.path.clone(),
                    generation: fixture.assignment.generation + 1,
                    context_digest: fixture.assignment.context_digest.clone(),
                    reason: "stale recovery".into(),
                },
            }),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .err()
        .expect("stale planning-review recovery");
    assert_eq!(tool_failure_json(error)["code"], "stale_generation");

    let (_repository, service, _workspace_id, _project, assignment) = stale_submit_fixture().await;
    let caller = caller_workspace(Path::new(&assignment.repository.worktree_root)).await;
    let result = service
        .correct(
            AdminCorrectionRequest {
                correction: AdminCorrectionOperation::ReturnAssignment {
                    path: assignment.path.clone(),
                    generation: assignment.generation,
                    context_digest: assignment.context_digest.clone(),
                    reason: "generic return remains generic".into(),
                },
            },
            &caller,
        )
        .await
        .expect("non-planning return");
    assert_eq!(result.operation, "coordinator_submit");
    assert_eq!(result.detail, "generic return remains generic");
    assert!(result.review_report.is_none());
}

#[tokio::test]
async fn planning_review_admin_recovery_rolls_back_and_replays_explicitly() {
    let fixture = planning_review_fixture().await;
    let before = fixture
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before forced recovery failure");
    let basis_before = planning_basis(
        &fixture.service.store,
        &fixture.workspace_id,
        &fixture.project,
    )
    .await;
    let connection = fixture
        .service
        .store
        .database
        .connect()
        .expect("recovery failure connection");
    connection
        .sql_execute_batch(
            "CREATE TRIGGER fail_administrative_planning_return
             BEFORE INSERT ON coordination_role_events
             WHEN NEW.command_kind = 'planning_snapshot_administratively_returned'
             BEGIN
                 SELECT RAISE(ABORT, 'forced administrative planning return failure');
             END;",
        )
        .await
        .expect("recovery failure trigger");
    let correction = || AdminCorrectionRequest {
        correction: AdminCorrectionOperation::ReturnAssignment {
            path: fixture.assignment.path.clone(),
            generation: fixture.assignment.generation,
            context_digest: fixture.assignment.context_digest.clone(),
            reason: "recover interrupted reviewer".into(),
        },
    };
    fixture
        .service
        .admin_correct(
            Parameters(correction()),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .err()
        .expect("forced administrative return failure");
    connection
        .sql_execute_batch("DROP TRIGGER fail_administrative_planning_return;")
        .await
        .expect("drop recovery failure trigger");
    assert_eq!(
        fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after rollback"),
        before
    );
    assert_eq!(
        planning_basis(
            &fixture.service.store,
            &fixture.workspace_id,
            &fixture.project,
        )
        .await,
        basis_before
    );

    fixture
        .service
        .admin_correct(
            Parameters(correction()),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .expect("administrative return after rollback");
    let committed = fixture
        .service
        .store
        .role_projection_bytes()
        .await
        .expect("committed administrative projection");
    fixture
        .service
        .store
        .rebuild_projections()
        .await
        .expect("administrative recovery replay");
    assert_eq!(
        fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("replayed administrative projection"),
        committed
    );
    let repeated_before = committed;
    fixture
        .service
        .admin_correct(
            Parameters(correction()),
            caller_metadata(&fixture.repository.canonical_path()),
        )
        .await
        .err()
        .expect("repeated administrative recovery has no effect");
    assert_eq!(
        fixture
            .service
            .store
            .role_projection_bytes()
            .await
            .expect("projection after repeated recovery"),
        repeated_before
    );
}
