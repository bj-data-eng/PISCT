use super::support::*;
use super::*;
use crate::coordination::role::VerificationBundle;

impl SubmitRepository {
    fn write_followup_source_change(&self) {
        fs::write(
            self.root.join("src/lib.rs"),
            "pub fn implemented() {}\npub fn changed_after_verify() {}\n",
        )
        .expect("follow-up source change");
    }

    fn commit_followup_source_change(&self) {
        self.write_followup_source_change();
        self.commit_all("change assignment after verification");
    }
}

fn failing_required_policy() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 2,
        "checks": [{
            "id": "required-cargo-test",
            "provider": {
                "kind": "cargo",
                "operation": "test",
                "target": {
                    "kind": "library"
                },
                "profile": "dev",
                "offline": true,
                "locked": true,
                "deny_warnings": false,
                "forbid_unsafe": false,
                "lint_levels": []
            },
            "roles": ["worker"],
            "profiles": ["task_focused"],
            "disposition": "required",
            "working_directory": {
                "kind": "repository_root"
            },
            "timeout_ms": 1000,
            "output_limit_bytes": 4096
        }]
    }))
    .expect("failing required policy")
}

#[tokio::test]
async fn worker_completion_without_required_gate_is_rejected_before_role_or_git_mutation() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before ungated submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;

    let result = submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await;

    assert_required_gate_error(result);
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after ungated submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(
                &workspace_id,
                &HierarchyPath::parse(&assignment.path).expect("assignment path"),
                assignment.generation,
                &ContextDigest::parse(assignment.context_digest.clone()).expect("context"),
            )
            .await
            .expect("assignment remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn direct_state_writer_rejects_worker_completion_without_required_gate() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (_repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before direct transition");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;

    assert!(matches!(
        service
            .store
            .transition_assignment(
                &workspace_id,
                &path,
                assignment.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await,
        Err(LifecycleError::IncompleteVerificationGate)
    ));
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after direct transition"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("assignment remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn direct_publication_attestation_rejects_a_non_frozen_snapshot_without_writing() {
    let policy = include_bytes!("../../../.pisct/checks.json");
    let (repository, service, workspace_id, project) = submit_project_fixture(policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_action_projection
             SET state = CASE WHEN action_kind = 'publish' THEN 'pending' ELSE 'accepted' END,
                 assignment_id = NULL
             WHERE workspace_id = ? AND invalidated_sequence IS NULL",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("seed publication prerequisites");
    connection
        .sql_execute(
            "INSERT INTO coordination_review_receipt_projection (
                 workspace_id, receipt_id, review_path, review_generation,
                 action_id, disposition, evidence_id, finding_ids_json,
                 basis_digest, result_json, current, invalidation_id,
                 last_event_sequence
             )
             SELECT workspace_id, 'publication-attestation-project-review', target_path,
                    generation, action_id, 'accepted',
                    'publication-attestation-project-evidence', '[]',
                    ?, '{}', 1, NULL, 10000
             FROM coordination_action_projection
             WHERE workspace_id = ? AND target_path = ?
               AND action_kind = 'review' AND lifecycle_stage = 'project_review'
               AND invalidated_sequence IS NULL",
            vec![
                Value::Text(format!("sha256:{}", "d".repeat(64))),
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
            ],
        )
        .await
        .expect("seed accepted project review receipt");
    connection
        .sql_execute(
            "INSERT INTO coordination_lifecycle_decisions (
                 decision_id, workspace_id, project_path, from_stage, to_stage,
                 basis_digest, recorded_sequence
             ) VALUES (
                 'publication-attestation-stage', ?, ?, 'generated_planning_snapshot',
                 'authorized_publication', ?, 10000
             )",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.to_string()),
                Value::Text(format!("sha256:{}", "a".repeat(64))),
            ],
        )
        .await
        .expect("seed publication lifecycle stage");
    connection
        .sql_execute(
            "UPDATE coordination_action_projection SET state = 'accepted'
             WHERE workspace_id = ? AND lifecycle_stage IN (
                 'cycle_publication', 'cycle_cleanup', 'initiative_review',
                 'sprawl_review', 'project_finalization'
             )",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("seed accepted closure prerequisites");
    let publication = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("publication action");
    assert_eq!(publication.action, StoredActionKind::Publish);
    let assignment = service
        .checkout_action(publication, &caller)
        .await
        .expect("publication checkout");
    let wrong_snapshot = format!("sha256:{}", "b".repeat(64));
    assert_ne!(wrong_snapshot, assignment.planning_snapshot_digest);
    let before = table_count(&service.store, "coordination_git_operations").await;

    let error = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PublicationAttestation {
                    path: project.to_string(),
                    target: PublicationTargetInput::Fsck,
                    snapshot_digest: wrong_snapshot,
                    expected_head: repository.head(),
                    prepared_operation_digest: format!("sha256:{}", "c".repeat(64)),
                    one_use_proof: "proof-must-not-be-consumed".into(),
                },
            },
            &caller,
        )
        .await
        .expect_err("non-frozen publication snapshot must fail");
    assert_eq!(
        error.into_failure().message,
        "publication snapshot digest does not match the frozen assignment"
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_operations").await,
        before
    );
}

#[tokio::test]
async fn complete_passed_required_bundle_advances_worker_completion_and_replays() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();

    let verification = verify_outcome(&service, &assignment, None).await;
    assert_eq!(verification["state"], "passed");
    assert_eq!(verification["evidence"]["required_check_count"], 1);
    submit_outcome(&service, &assignment, SubmissionOutcome::Completed)
        .await
        .expect("gated worker completion");

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before replay");
    let status_before = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("status before replay");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        2
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        1
    );

    service
        .store
        .rebuild_projections()
        .await
        .expect("gated completion replay");

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after replay"),
        role_before
    );
    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("status after replay"),
        status_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        2
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        1
    );
}

#[tokio::test]
async fn passed_verification_rejects_committed_source_change_before_submission() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["state"],
        "passed"
    );
    repository.commit_followup_source_change();
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before changed submission");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;

    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after changed submission"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("assignment remains checked out")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn passed_verification_rejects_uncommitted_source_change_before_submission() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["state"],
        "passed"
    );
    repository.write_followup_source_change();
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before dirty submission");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    let spans_before = table_count(&service.store, "coordination_git_spans").await;

    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after dirty submission"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_spans").await,
        spans_before
    );
}

#[tokio::test]
async fn partial_required_bundle_rejects_worker_completion() {
    let policy = required_git_policy(
        &["required-ancestry-one", "required-ancestry-two"],
        &["worker"],
        &["task_focused"],
    );
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();

    let verification = verify_outcome(
        &service,
        &assignment,
        Some(vec!["required-ancestry-one".into()]),
    )
    .await;
    assert_eq!(verification["state"], "incomplete");
    assert_eq!(
        verification["evidence"]["omitted_checks"],
        serde_json::json!([{
            "id": "required-ancestry-two",
            "disposition": "required"
        }])
    );
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before partial submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after partial submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
}

#[tokio::test]
async fn failed_required_bundle_rejects_worker_completion() {
    let policy = failing_required_policy();
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();

    let verification = verify_outcome(&service, &assignment, None).await;
    assert_eq!(verification["state"], "failed");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        2
    );

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before failed submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after failed submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
}

#[tokio::test]
async fn stale_persisted_bundle_rejects_worker_completion() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["state"],
        "passed"
    );
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_verification_runs SET context_digest = ?",
            vec![Value::Text("stale-context".into())],
        )
        .await
        .expect("stale verification projection");

    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before stale evidence submit");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert_required_gate_error(
        submit_outcome(&service, &assignment, SubmissionOutcome::Completed).await,
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after stale evidence submit"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
}

#[tokio::test]
async fn frozen_git_basis_rejects_advertised_write_scope_drift() {
    let (_repository, service, workspace_id, _project, assignment) = stale_submit_fixture().await;
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context = ContextDigest::parse(assignment.context_digest).expect("assignment context");
    let (action, frozen) = service
        .store
        .current_action_for_request(&workspace_id, &path, assignment.generation, &context)
        .await
        .expect("frozen assignment");
    let assignment_id = action.assignment_id.expect("assignment Git basis");
    service
        .store
        .validate_frozen_git_basis(&assignment_id, &frozen.repository_basis)
        .await
        .expect("unchanged frozen basis");

    let mut drifted = frozen.repository_basis;
    drifted.authorized_write_paths = vec!["src".into()];
    let error = service
        .store
        .validate_frozen_git_basis(&assignment_id, &drifted)
        .await
        .expect_err("write-scope drift must fail");
    assert!(matches!(
        error,
        GitStoreError::WorktreeIdentityMismatch("frozen assignment basis")
    ));
}

#[tokio::test]
async fn direct_state_writer_rejects_every_wrong_verification_binding() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (_repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    assert_eq!(
        verify_outcome(&service, &assignment, None).await["state"],
        "passed"
    );
    let path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let context =
        ContextDigest::parse(assignment.context_digest.clone()).expect("assignment context");
    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT bundle_json FROM coordination_verification_runs",
            Vec::<Value>::new(),
        )
        .await
        .expect("verification row query");
    let original: VerificationBundle = serde_json::from_str(
        &rows
            .next()
            .await
            .expect("verification row")
            .expect("verification exists")
            .get::<String>(0)
            .expect("verification JSON"),
    )
    .expect("verification bundle");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before wrong bindings");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;

    for wrong in 0..8 {
        let mut bundle = original.clone();
        match wrong {
            0 => bundle.workspace_id = "wrong-workspace".into(),
            1 => bundle.path = "P02/I01/S01/C01/T99".into(),
            2 => bundle.generation += 1,
            3 => bundle.context_digest = "sha256:wrong-context".into(),
            4 => bundle.policy_blob = "wrong-policy-blob".into(),
            5 => bundle.policy_digest = "sha256:wrong-policy".into(),
            6 => bundle.repository_basis.base_commit = "wrong-git-basis".into(),
            7 => bundle.workflow_contract_digest = "sha256:wrong-workflow".into(),
            _ => unreachable!("bounded wrong binding"),
        }
        bundle.bundle_digest =
            crate::coordination::verification::verification_bundle_digest(&bundle)
                .expect("wrong bundle digest");
        connection
            .sql_execute(
                "UPDATE coordination_verification_runs
                 SET bundle_digest = ?, bundle_json = ?",
                vec![
                    Value::Text(bundle.bundle_digest.clone()),
                    Value::Text(serde_json::to_string(&bundle).expect("wrong bundle JSON")),
                ],
            )
            .await
            .expect("seed wrong verification binding");
        assert!(matches!(
            service
                .store
                .transition_assignment(
                    &workspace_id,
                    &path,
                    assignment.generation,
                    &context,
                    SubmissionOutcome::Completed,
                )
                .await,
            Err(LifecycleError::IncompleteVerificationGate)
        ));
    }

    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after wrong bindings"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("assignment remains checked out")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[tokio::test]
async fn zero_required_stage_advances_with_persisted_not_applicable_evidence() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let action = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("imported planning review action");
    assert_eq!(action.role, CoordinationRole::Reviewer);
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("imported planning review checkout");

    let observed = service
        .reviewer_verify(
            Parameters(VerifyRequest {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
                check_ids: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("zero-required reviewer evidence")
        .structured_content
        .expect("structured reviewer evidence");
    assert_eq!(observed["state"], "not_applicable");
    service
        .submit_closed(
            serde_json::from_value(serde_json::json!({
                "path": assignment.path,
                "generation": assignment.generation,
                "context_digest": assignment.context_digest,
                "outcome": {
                    "disposition": "accepted",
                    "report": {"kind": "planning", "disposition": "clean"}
                }
            }))
            .expect("zero-required planning acceptance"),
            &caller,
        )
        .await
        .expect("zero-required acceptance");

    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );
    assert_eq!(
        service
            .store
            .lifecycle_status(&workspace_id, &project)
            .await
            .expect("planning-review status")
            .scope
            .expect("scoped status")
            .lifecycle_stage,
        LifecycleStageInput::Implementation
    );
}

#[tokio::test]
async fn blocked_and_returned_outcomes_do_not_require_verification_evidence() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;

    submit_outcome(&service, &assignment, SubmissionOutcome::Blocked)
        .await
        .expect("ungated blocked outcome");
    submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
        .await
        .expect("ungated returned outcome");

    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );
    let retry = checkout_next(
        &service,
        &repository,
        &workspace_id,
        &HierarchyPath::parse(&assignment.path).expect("assignment path"),
    )
    .await;
    assert_eq!(retry.generation, assignment.generation + 1);
    assert_ne!(retry.context_digest, assignment.context_digest);
    assert_eq!(retry.state, AssignmentStateInput::CheckedOut);
}

#[tokio::test]
async fn reviewer_acceptance_requires_its_own_applicable_passed_bundle() {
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
    assert_eq!(reviewer.role, CoordinationRole::Reviewer);
    let reviewer_assignment = service
        .checkout_action(
            reviewer.clone(),
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("review checkout");
    let reviewer_context =
        ContextDigest::parse(reviewer_assignment.context_digest.clone()).expect("context");
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "UPDATE coordination_action_projection SET state = 'completed' WHERE action_id = ?",
            vec![Value::Text(reviewer.action_id.clone())],
        )
        .await
        .expect("seed completed reviewer fixture");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role events before direct acceptance");
    let git_events_before = table_count(&service.store, "coordination_git_events").await;
    assert!(matches!(
        service
            .store
            .transition_assignment(
                &workspace_id,
                &reviewer.target_path,
                reviewer.generation,
                &reviewer_context,
                SubmissionOutcome::Accepted,
            )
            .await,
        Err(LifecycleError::IncompleteVerificationGate)
    ));
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role events after direct acceptance"),
        role_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_git_events").await,
        git_events_before
    );
    connection
        .sql_execute(
            "UPDATE coordination_action_projection SET state = 'checked_out' WHERE action_id = ?",
            vec![Value::Text(reviewer.action_id.clone())],
        )
        .await
        .expect("restore checked-out reviewer fixture");

    assert_eq!(
        verify_outcome(&service, &reviewer_assignment, None).await["state"],
        "passed"
    );
    submit_outcome(&service, &reviewer_assignment, SubmissionOutcome::Completed)
        .await
        .expect("gated reviewer completion");
    let completed_reviewer = service
        .store
        .current_action_for_request(
            &workspace_id,
            &reviewer.target_path,
            reviewer.generation,
            &reviewer_context,
        )
        .await
        .expect("completed review action")
        .0;
    assert_eq!(completed_reviewer.state, StoredAssignmentState::Completed);
    submit_outcome(&service, &reviewer_assignment, SubmissionOutcome::Accepted)
        .await
        .expect("gated reviewer acceptance");
}

fn assert_required_gate_error(result: Result<OperationResult, ToolError>) {
    let error = result.expect_err("ungated terminal outcome was submitted");
    match error {
        ToolError::Domain(failure) => assert_eq!(
            failure.message,
            "assignment has no complete passing required verification gate"
        ),
        ToolError::Authority(failure) => {
            panic!("unexpected authority error: {}", failure.failure.message)
        }
        ToolError::Control(failure) => {
            panic!("unexpected control error: {}", failure.message)
        }
        ToolError::Issue(failure) => {
            panic!("unexpected issue error: {}", failure.message)
        }
        ToolError::Status(failure) => {
            panic!("unexpected status error: {}", failure.message)
        }
        ToolError::Protocol(error) => panic!("unexpected protocol error: {error}"),
    }
}
