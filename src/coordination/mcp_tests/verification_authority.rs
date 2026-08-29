use super::support::*;
use super::*;
use crate::coordination::lifecycle::{
    CommitPointOfNoReturnCheckpoint, with_commit_point_of_no_return_checkpoint,
};
use crate::coordination::role::control_contract::{
    CoordinatorNextRequest, CoordinatorSubmitRequest,
};
use crate::coordination::role::{RequiredGateOutcome, VerificationBundle};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

fn empty_policy() -> Vec<u8> {
    required_git_policy(
        &["unrelated-finalization-check"],
        &["coordinator"],
        &["project_finalization"],
    )
}

fn failing_worker_policy() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 2,
        "checks": [{
            "id": "required-cargo-test",
            "provider": {
                "kind": "cargo",
                "operation": "test",
                "target": {"kind": "library"},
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
            "working_directory": {"kind": "repository_root"},
            "timeout_ms": 1000,
            "output_limit_bytes": 4096
        }]
    }))
    .expect("failing worker policy")
}

fn completed_request(assignment: &AssignmentView) -> CoordinatorSubmitRequest {
    serde_json::from_value(serde_json::json!({
        "path": assignment.path,
        "generation": assignment.generation,
        "context_digest": assignment.context_digest,
        "outcome": {"disposition": "completed"}
    }))
    .expect("completed submission")
}

fn planning_accepted_request(assignment: &AssignmentView) -> CoordinatorSubmitRequest {
    serde_json::from_value(serde_json::json!({
        "path": assignment.path,
        "generation": assignment.generation,
        "context_digest": assignment.context_digest,
        "outcome": {
            "disposition": "accepted",
            "report": {"kind": "planning", "disposition": "clean"}
        }
    }))
    .expect("planning acceptance")
}

fn verify_request(assignment: &AssignmentView) -> VerifyRequest {
    VerifyRequest {
        path: assignment.path.clone(),
        generation: assignment.generation,
        context_digest: assignment.context_digest.clone(),
        check_ids: None,
    }
}

#[cfg(unix)]
fn blocking_coordinator_policy() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema": 2,
        "checks": [{
            "id": "blocking-coordinator-verification",
            "provider": {
                "kind": "repository_task",
                "executable": "checks/blocking-coordinator-verification",
                "arguments": []
            },
            "roles": ["coordinator"],
            "profiles": ["cycle_unit"],
            "disposition": "required",
            "working_directory": {"kind": "repository_root"},
            "timeout_ms": 5000,
            "output_limit_bytes": 4096
        }]
    }))
    .expect("blocking coordinator policy")
}

#[cfg(unix)]
async fn blocking_coordinator_fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
    AssignmentView,
) {
    let repository = SubmitRepository::new();
    let executable = repository
        .canonical_path()
        .join("checks/blocking-coordinator-verification");
    fs::create_dir_all(executable.parent().expect("probe parent")).expect("probe directory");
    fs::write(
        &executable,
        b"#!/bin/sh\nset -eu\n: > .git/pisct-verification-started\nwhile [ ! -f .git/pisct-verification-release ]; do sleep 0.01; done\n: > .git/pisct-verification-exited\n",
    )
    .expect("probe executable");
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).expect("probe permissions");
    repository.write_policy(&blocking_coordinator_policy());
    repository.commit_all("add blocking verification probe");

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
        bootstrap_entries(),
        &caller,
    )
    .await;
    service
        .store
        .start_project_lifecycle(&workspace_id, &project)
        .await
        .expect("lifecycle");
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;

    let worker = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("worker action");
    assert_eq!(worker.stage, LifecycleStage::Implementation);
    let worker = service
        .checkout_action(worker, &caller)
        .await
        .expect("worker checkout");
    repository.commit_source_change();
    assert_eq!(
        verify_outcome(&service, &worker, None).await["state"],
        "not_applicable"
    );
    submit_outcome(&service, &worker, SubmissionOutcome::Completed)
        .await
        .expect("worker completion");

    for expected in [
        LifecycleStage::TaskReview,
        LifecycleStage::HolisticCycleReview,
    ] {
        let review = service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("review action");
        assert_eq!(review.stage, expected);
        let review = service
            .checkout_action(review, &caller)
            .await
            .expect("review checkout");
        assert_eq!(
            verify_outcome(&service, &review, None).await["state"],
            "not_applicable"
        );
        service
            .store
            .transition_boundary_review_accepted_closed(
                &workspace_id,
                &HierarchyPath::parse(&review.path).expect("review path"),
                review.generation,
                &ContextDigest::parse(&review.context_digest).expect("review context"),
                usize::MAX,
            )
            .await
            .expect("review acceptance");
    }

    let publication = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("cycle publication action");
    assert_eq!(publication.stage, LifecycleStage::CyclePublication);
    assert_eq!(publication.role, CoordinationRole::Coordinator);
    let assignment = service
        .checkout_action(publication, &caller)
        .await
        .expect("cycle publication checkout");
    (repository, service, workspace_id, project, assignment)
}

#[cfg(unix)]
async fn wait_for_verification_marker(path: &Path) {
    tokio::time::timeout(std::time::Duration::from_millis(500), async {
        loop {
            if path.is_file() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("verification probe starts within control deadline");
}

#[tokio::test]
async fn wrong_role_verifiers_reject_before_process_start_and_role_verification_does_not_persist() {
    let policy = required_git_policy(&["required-ancestry"], &["worker"], &["task_focused"]);
    let (repository, service, _workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let metadata = || caller_metadata(&repository.canonical_path());
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let started_before = service.verification_process_owners().started();

    for rejected in [
        service
            .coordinator_verify(Parameters(verify_request(&assignment)), metadata())
            .await,
        service
            .reviewer_verify(Parameters(verify_request(&assignment)), metadata())
            .await,
    ] {
        let failure = rejected
            .expect_err("wrong-role verifier must reject")
            .into_failure();
        assert!(
            failure.message.contains("role"),
            "unexpected failure: {failure:?}"
        );
    }
    assert_eq!(
        service.verification_process_owners().started(),
        started_before
    );
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before
    );

    let result = service
        .worker_verify(Parameters(verify_request(&assignment)), metadata())
        .await
        .expect("worker verifier");
    assert_eq!(
        result.structured_content.expect("worker evidence")["state"],
        "passed"
    );
    assert!(service.verification_process_owners().started() > started_before);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before,
        "worker verification is observational"
    );

    repository.commit_source_change();
    service
        .submit_closed(
            completed_request(&assignment),
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect("coordinator-owned passed worker completion");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1
    );
}

#[tokio::test]
async fn child_terminal_submission_persists_not_applicable_and_replays_without_rerun() {
    let policy = empty_policy();
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    let metadata = || caller_metadata(&repository.canonical_path());
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;

    let observed = service
        .worker_verify(Parameters(verify_request(&assignment)), metadata())
        .await
        .expect("zero-applicability worker verification");
    let observed = observed.structured_content.expect("worker evidence");
    assert_eq!(observed["state"], "not_applicable");
    assert_eq!(observed["evidence"]["required_check_count"], 0);
    assert_eq!(
        observed["evidence"]["omitted_checks"],
        serde_json::json!([])
    );
    assert!(observed["submission"].is_object());
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before
    );

    let rejected = service
        .coordinator_verify(Parameters(verify_request(&assignment)), metadata())
        .await
        .expect_err("coordinator verifier must reject a worker action");
    assert!(rejected.into_failure().message.contains("role"));
    repository.commit_source_change();

    let request = completed_request(&assignment);
    let caller = caller_workspace(&repository.canonical_path()).await;
    let first = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("server-owned child verification and completion");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1
    );
    let connection = service.store.database.connect().expect("bundle connection");
    let mut rows = connection
        .sql_query(
            "SELECT bundle_json FROM coordination_verification_runs
             ORDER BY recorded_sequence DESC LIMIT 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("bundle query");
    let stored = serde_json::from_str::<VerificationBundle>(
        &rows
            .next()
            .await
            .expect("bundle row query")
            .expect("stored bundle")
            .get::<String>(0)
            .expect("bundle JSON"),
    )
    .expect("typed stored bundle");
    assert_eq!(stored.required_gate, RequiredGateOutcome::NotApplicable);
    assert_eq!(stored.required_check_count, 0);
    assert!(stored.omitted_checks.is_empty());
    drop(rows);
    drop(connection);
    let started_after_first = service.verification_process_owners().started();
    let retry = service
        .submit_closed(request, &caller)
        .await
        .expect("exact completion retry");
    assert_eq!(retry, first);
    assert_eq!(
        service.verification_process_owners().started(),
        started_after_first
    );
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1
    );

    service
        .store
        .rebuild_projections()
        .await
        .expect("not-applicable verification replay");
    let path = HierarchyPath::parse(&assignment.path).expect("worker path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("worker context");
    assert_eq!(
        service
            .store
            .assignment_history_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("replayed worker assignment")
            .0
            .state,
        StoredAssignmentState::Completed
    );
}

#[tokio::test]
async fn reviewer_terminal_submission_owns_evidence_after_coordinator_verifier_rejection() {
    let policy = empty_policy();
    let (repository, service, workspace_id, project) = submit_project_fixture(&policy).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let action = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("planning review action");
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("planning review checkout");

    let rejected = service
        .coordinator_verify(
            Parameters(verify_request(&assignment)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("coordinator verifier must reject reviewer action");
    assert!(rejected.into_failure().message.contains("role"));
    let rejected = service
        .worker_verify(
            Parameters(verify_request(&assignment)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect_err("worker verifier must reject reviewer action");
    assert!(rejected.into_failure().message.contains("role"));
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        0
    );

    let observed = service
        .reviewer_verify(
            Parameters(verify_request(&assignment)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("reviewer not-applicable evidence")
        .structured_content
        .expect("reviewer evidence");
    assert_eq!(observed["state"], "not_applicable");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        0,
        "reviewer endpoint remains observational"
    );

    let request = planning_accepted_request(&assignment);
    let first = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("coordinator-owned reviewer verification");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );
    let retry = service
        .submit_closed(request, &caller)
        .await
        .expect("accepted reviewer retry");
    assert_eq!(retry, first);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        1
    );
}

#[tokio::test]
async fn cancelled_child_submission_wait_leaves_no_evidence_and_followup_succeeds() {
    let policy = empty_policy();
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    let request = completed_request(&assignment);
    let path = HierarchyPath::parse(&assignment.path).expect("worker path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("worker context");
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let planning_guard = service.store.planning_transition_guard().await;
    let (cancellation, trigger) = RequestCancellation::controlled();
    let metadata =
        caller_metadata(&repository.canonical_path()).with_request_cancellation(cancellation);

    let submit = service.coordinator_submit(Parameters(request.clone()), metadata);
    let cancel = async move {
        tokio::task::yield_now().await;
        trigger.cancel();
    };
    let (result, ()) = tokio::join!(submit, cancel);
    let failure = result
        .expect_err("cancelled planning-lock wait must fail")
        .into_failure();
    assert_eq!(failure.code, "request_cancelled");
    assert!(failure.retryable);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before
    );
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("worker remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );

    drop(planning_guard);
    service
        .coordinator_submit(
            Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("immediate followup child submission");
}

#[tokio::test]
async fn not_applicable_child_evidence_and_receipt_survive_restart() {
    let root = std::env::temp_dir().join(format!(
        "pisct-verification-not-applicable-restart-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("restart directory");
    let database = root.join("coordination.db");
    let policy = empty_policy();
    let (repository, service, workspace_id, project) =
        submit_project_fixture_at_database(&policy, &database).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace_id, &project, &caller).await;
    let action = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("worker action");
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("worker checkout");
    repository.commit_source_change();
    let request = completed_request(&assignment);
    let receipt = service
        .submit_closed(request.clone(), &caller)
        .await
        .expect("not-applicable completion before restart");
    drop(service);

    let store = crate::coordination::store::CoordinationStore::open_isolated(&database)
        .await
        .expect("restart with not-applicable evidence");
    let restarted = CoordinationService::from_store(
        store,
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
        .expect("receipt retry after restart");
    assert_eq!(retry, receipt);
    assert_eq!(
        table_count(&restarted.store, "coordination_verification_runs").await,
        2,
        "planning and worker not-applicable bundles survive restart"
    );
    drop(restarted);
    drop(repository);
    std::fs::remove_dir_all(root).expect("remove restart directory");
}

#[tokio::test]
async fn failed_child_bundle_persists_without_advancing_or_offering_a_guard() {
    let policy = failing_worker_policy();
    let (repository, service, workspace_id, _project, assignment) =
        stale_submit_fixture_with_policy(&policy).await;
    repository.commit_source_change();
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let observed = service
        .worker_verify(
            Parameters(verify_request(&assignment)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("failed worker evidence")
        .structured_content
        .expect("structured failed evidence");
    assert_eq!(observed["state"], "failed");
    assert!(observed["submission"].is_null());
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before,
        "worker endpoint must not persist failed evidence"
    );

    let failure = service
        .submit_closed(
            completed_request(&assignment),
            &caller_workspace(&repository.canonical_path()).await,
        )
        .await
        .expect_err("failed authoritative gate must reject terminal success")
        .into_failure();
    assert!(failure.message.contains("verification gate"));
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1,
        "coordinator-owned failed evidence remains inspectable"
    );
    let path = HierarchyPath::parse(&assignment.path).expect("worker path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("worker context");
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("failed worker remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[cfg(unix)]
#[tokio::test]
async fn coordinator_verification_releases_planning_control_while_its_process_runs() {
    let (repository, service, _workspace_id, _project, assignment) =
        blocking_coordinator_fixture().await;
    let git_directory = repository.canonical_path().join(".git");
    let started = git_directory.join("pisct-verification-started");
    let release = git_directory.join("pisct-verification-release");
    let exited = git_directory.join("pisct-verification-exited");
    let metadata = caller_metadata(&repository.canonical_path());
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let verify =
        service.coordinator_verify(Parameters(verify_request(&assignment)), metadata.clone());
    let inspect_while_running = async {
        wait_for_verification_marker(&started).await;
        tokio::time::timeout(
            std::time::Duration::from_millis(500),
            service.coordinator_next(
                Parameters(CoordinatorNextRequest::Inspect {
                    scope: assignment.path.clone(),
                }),
                metadata,
            ),
        )
        .await
        .expect("inspect completes while verification process remains blocked")
        .expect("inspect succeeds while verification process remains blocked");
        assert!(
            !exited.is_file(),
            "verification probe must still be blocked"
        );
        fs::write(&release, b"release\n").expect("release verification probe");
    };
    let (result, ()) = tokio::join!(verify, inspect_while_running);
    let result = result.expect("coordinator verification");
    assert_eq!(
        result
            .structured_content
            .as_ref()
            .expect("verification receipt")["state"],
        "passed"
    );
    assert!(exited.is_file(), "verification process exits before return");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1
    );

    let retry = service
        .coordinator_verify(
            Parameters(verify_request(&assignment)),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("exact coordinator verification retry");
    assert_eq!(retry.structured_content, result.structured_content);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1,
        "exact retry must preserve the original immutable evidence"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn coordinator_verification_rejects_a_worktree_change_during_check_execution() {
    let (repository, service, _workspace_id, _project, assignment) =
        blocking_coordinator_fixture().await;
    let git_directory = repository.canonical_path().join(".git");
    let started = git_directory.join("pisct-verification-started");
    let release = git_directory.join("pisct-verification-release");
    let exited = git_directory.join("pisct-verification-exited");
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let verify = service.coordinator_verify(
        Parameters(verify_request(&assignment)),
        caller_metadata(&repository.canonical_path()),
    );
    let change_while_running = async {
        wait_for_verification_marker(&started).await;
        fs::write(
            repository
                .canonical_path()
                .join("src/changed-during-check.rs"),
            "pub fn changed_during_check() {}\n",
        )
        .expect("source change during verification");
        repository.commit_all("change source during verification");
        fs::write(&release, b"release\n").expect("release verification probe");
    };
    let (result, ()) = tokio::join!(verify, change_while_running);
    let failure = result
        .expect_err("changed worktree invalidates verification authority")
        .into_failure();
    assert_eq!(failure.code, "stale_generation");
    assert!(exited.is_file(), "verification process exits before return");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before,
        "stale verification must not persist evidence"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn cancelled_coordinator_verification_reaps_process_without_partial_evidence() {
    let (repository, service, workspace_id, _project, assignment) =
        blocking_coordinator_fixture().await;
    let started = repository
        .canonical_path()
        .join(".git/pisct-verification-started");
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let (cancellation, trigger) = RequestCancellation::controlled();
    let metadata =
        caller_metadata(&repository.canonical_path()).with_request_cancellation(cancellation);
    let verify = service.coordinator_verify(Parameters(verify_request(&assignment)), metadata);
    let cancel_while_running = async {
        wait_for_verification_marker(&started).await;
        trigger.cancel();
    };
    let (result, ()) = tokio::join!(verify, cancel_while_running);
    let failure = result
        .expect_err("cancelled verification must fail")
        .into_failure();
    assert_eq!(failure.code, "request_cancelled");
    assert!(failure.retryable);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before,
        "cancelled verification must not persist evidence"
    );
    assert!(
        service
            .verification_process_owners()
            .wait_for_zero_until(
                tokio::time::Instant::now() + std::time::Duration::from_millis(500)
            )
            .await,
        "cancelled verification process must be reaped"
    );
    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        service.coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: assignment.path.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        ),
    )
    .await
    .expect("follow-up control read completes after cancellation")
    .expect("follow-up control read succeeds after cancellation");

    let path = HierarchyPath::parse(&assignment.path).expect("publication path");
    let context = ContextDigest::parse(&assignment.context_digest).expect("publication context");
    assert_eq!(
        service
            .store
            .current_action_for_request(&workspace_id, &path, assignment.generation, &context,)
            .await
            .expect("publication remains current")
            .0
            .state,
        StoredAssignmentState::CheckedOut
    );
}

#[cfg(unix)]
#[tokio::test]
async fn post_process_cancellation_rolls_back_verification_and_allows_exact_retry() {
    let (repository, service, _workspace_id, _project, assignment) =
        blocking_coordinator_fixture().await;
    let git_directory = repository.canonical_path().join(".git");
    let started = git_directory.join("pisct-verification-started");
    let release = git_directory.join("pisct-verification-release");
    let exited = git_directory.join("pisct-verification-exited");
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let (cancellation, trigger) = RequestCancellation::controlled();
    let checkpoint = VerificationPersistenceCheckpoint::new();
    let verify_call = Box::pin(service.coordinator_verify(
        Parameters(verify_request(&assignment)),
        caller_metadata(&repository.canonical_path()).with_request_cancellation(cancellation),
    ));
    let verify = with_verification_persistence_checkpoint(checkpoint.clone(), verify_call);
    let cancel_before_persistence = async {
        wait_for_verification_marker(&started).await;
        fs::write(&release, b"release\n").expect("release verification probe");
        wait_for_verification_marker(&exited).await;
        tokio::time::timeout(std::time::Duration::from_millis(500), checkpoint.reached())
            .await
            .expect("verification reaches persistence boundary within control deadline");
        trigger.cancel();
        checkpoint.resume();
    };
    let (result, ()) = tokio::join!(verify, cancel_before_persistence);
    let failure = result
        .expect_err("post-process cancellation must fail")
        .into_failure();
    assert_eq!(failure.code, "request_cancelled");
    assert!(failure.retryable);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before,
        "post-process cancellation must not persist verification evidence"
    );
    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        service.coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: assignment.path.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        ),
    )
    .await
    .expect("follow-up control read completes after post-process cancellation")
    .expect("follow-up control read succeeds after post-process cancellation");

    let first = Box::pin(service.coordinator_verify(
        Parameters(verify_request(&assignment)),
        caller_metadata(&repository.canonical_path()),
    ))
    .await
    .expect("retry after post-process cancellation");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1
    );
    let retry = Box::pin(service.coordinator_verify(
        Parameters(verify_request(&assignment)),
        caller_metadata(&repository.canonical_path()),
    ))
    .await
    .expect("exact verification retry after cancellation recovery");
    assert_eq!(retry.structured_content, first.structured_content);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1,
        "exact retry after cancellation recovery must remain idempotent"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn cancellation_after_commit_point_reports_the_committed_verification_receipt() {
    let (repository, service, _workspace_id, _project, assignment) =
        blocking_coordinator_fixture().await;
    let git_directory = repository.canonical_path().join(".git");
    let started = git_directory.join("pisct-verification-started");
    let release = git_directory.join("pisct-verification-release");
    let exited = git_directory.join("pisct-verification-exited");
    let persisted_before = table_count(&service.store, "coordination_verification_runs").await;
    let (cancellation, trigger) = RequestCancellation::controlled();
    let checkpoint = CommitPointOfNoReturnCheckpoint::new();
    let verify_call = Box::pin(service.coordinator_verify(
        Parameters(verify_request(&assignment)),
        caller_metadata(&repository.canonical_path()).with_request_cancellation(cancellation),
    ));
    let verify = with_commit_point_of_no_return_checkpoint(checkpoint.clone(), verify_call);
    let cancel_after_commit_decision = async {
        wait_for_verification_marker(&started).await;
        fs::write(&release, b"release\n").expect("release verification probe");
        wait_for_verification_marker(&exited).await;
        tokio::time::timeout(std::time::Duration::from_millis(500), checkpoint.reached())
            .await
            .expect("verification reaches commit point of no return");
        trigger.cancel();
        checkpoint.resume();
    };
    let (result, ()) = tokio::join!(verify, cancel_after_commit_decision);
    let first = result.expect("commit ownership returns the committed receipt");
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1,
        "cancellation after the commit decision cannot roll back or hide the committed row"
    );
    assert!(
        service
            .verification_process_owners()
            .wait_for_zero_until(
                tokio::time::Instant::now() + std::time::Duration::from_millis(500)
            )
            .await,
        "the completed request cannot leave an owned process or detached future"
    );
    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        service.coordinator_next(
            Parameters(CoordinatorNextRequest::Inspect {
                scope: assignment.path.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        ),
    )
    .await
    .expect("follow-up control read completes after committed cancellation race")
    .expect("follow-up control read succeeds after committed cancellation race");

    let retry = Box::pin(service.coordinator_verify(
        Parameters(verify_request(&assignment)),
        caller_metadata(&repository.canonical_path()),
    ))
    .await
    .expect("exact retry returns the committed receipt");
    assert_eq!(retry.structured_content, first.structured_content);
    assert_eq!(
        table_count(&service.store, "coordination_verification_runs").await,
        persisted_before + 1,
        "exact retry after the commit point remains idempotent"
    );
}
