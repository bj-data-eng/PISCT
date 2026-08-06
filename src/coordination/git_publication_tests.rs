use super::transaction_boundary::StoreSql as _;

use std::{fs, path::Path, time::Duration};

use super::{
    domain::{ActionKind, AssignmentId, ContentDigest, ContextDigest, WorkspaceId},
    git_publication::{
        PublicationError, PublicationMutationCleanupDisposition, PublicationStop,
        PublicationTarget, RemoteName,
    },
    git_tests::{
        TestRepository, checkout_request_with_paths, git_output, path, ref_exists, registered_store,
    },
    store::CoordinationStore,
};

const FIXTURE_WATCHDOG: Duration = Duration::from_secs(5);

#[cfg(unix)]
#[tokio::test]
async fn blocked_publication_allows_unrelated_writer() {
    let mut repository = TestRepository::with_base();
    let _remote = repository.add_bare_remote("publish");
    let ready = repository.path().join(".git/hooks/publication-ready");
    let release = repository.path().join(".git/hooks/publication-release");
    install_pre_push_hook(
        &repository,
        &format!(
            "#!/bin/sh\nprintf ready > '{}'\nwhile [ ! -f '{}' ]; do :; done\n",
            ready.display(),
            release.display()
        ),
    );
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["owned.txt"],
            ActionKind::Publish,
        ))
        .await
        .expect("publication checkout");
    let prepared = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            digest('1'),
            PublicationTarget::push(
                RemoteName::new("publish").expect("remote"),
                "refs/heads/main",
            )
            .expect("target"),
        )
        .await
        .expect("prepare");
    let attestation = prepared
        .attest("blocked-publication-proof")
        .expect("attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register");

    let publication_store = store.clone();
    let operation_id = prepared.operation_id().clone();
    let publication_attestation = attestation.clone();
    let mut publication = tokio::spawn(async move {
        publication_store
            .execute_publication(&operation_id, Some(&publication_attestation))
            .await
    });
    wait_for_path(&ready, "publication pre-push hook readiness").await;

    let writer_store = store.clone();
    let assignment_id = assignment.assignment_id().clone();
    let mut writer = tokio::spawn(async move {
        writer_store
            .set_assignment_context_digest(
                &assignment_id,
                &ContextDigest::parse(format!("sha256:{}", "a".repeat(64)))
                    .expect("context digest"),
            )
            .await
    });
    let writer_completed_while_blocked =
        tokio::time::timeout(Duration::from_secs(2), &mut writer).await;
    let writer_released_during_git = writer_completed_while_blocked.is_ok();

    fs::write(&release, b"release\n").expect("release publication hook");
    let publication_result = tokio::time::timeout(FIXTURE_WATCHDOG, &mut publication)
        .await
        .expect("publication exceeded its diagnostic watchdog")
        .expect("publication task panicked");
    let writer_result = match writer_completed_while_blocked {
        Ok(result) => result,
        Err(_) => tokio::time::timeout(FIXTURE_WATCHDOG, &mut writer)
            .await
            .expect("unrelated writer remained blocked after publication release"),
    };

    publication_result.expect("publication");
    writer_result
        .expect("unrelated writer task panicked")
        .expect("unrelated writer");
    assert!(
        writer_released_during_git,
        "unrelated coordination writer did not complete while publication was observably blocked"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn publication_failure_preserves_bounded_diagnostics() {
    let mut repository = TestRepository::with_base();
    let _remote = repository.add_bare_remote("publish");
    let payload = repository
        .path()
        .join(".git/hooks/publication-diagnostic-payload");
    fs::write(&payload, vec![b'x'; 70 * 1024]).expect("diagnostic payload");
    install_pre_push_hook(
        &repository,
        &format!(
            "#!/bin/sh\nprintf 'stdout-start\\n'\nprintf 'stderr-start\\n' >&2\ncat '{}'\nprintf '\\nstdout-tail\\n'\ncat '{}' >&2\nprintf '\\nstderr-tail\\n' >&2\nexit 37\n",
            payload.display(),
            payload.display()
        ),
    );
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["owned.txt"],
            ActionKind::Publish,
        ))
        .await
        .expect("publication checkout");
    let prepared = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            digest('2'),
            PublicationTarget::push(
                RemoteName::new("publish").expect("remote"),
                "refs/heads/main",
            )
            .expect("target"),
        )
        .await
        .expect("prepare");
    let attestation = prepared
        .attest("bounded-diagnostic-proof")
        .expect("attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register");

    let error = store
        .execute_publication(prepared.operation_id(), Some(&attestation))
        .await
        .expect_err("hook must reject publication");
    let PublicationError::GitFailed(diagnostic) = error else {
        panic!("expected bounded Git failure, received {error}");
    };

    assert!(diagnostic.contains("stdout-start"));
    assert!(diagnostic.contains("stderr-start"));
    assert!(diagnostic.contains("stdout truncated"));
    assert!(diagnostic.contains("stderr truncated"));
    assert!(!diagnostic.contains("stdout-tail"));
    assert!(!diagnostic.contains("stderr-tail"));
    assert!(
        diagnostic.len() <= (2 * 64 * 1024) + 1024,
        "diagnostic exceeded two bounded streams plus fixed metadata: {} bytes",
        diagnostic.len()
    );
}

#[tokio::test]
async fn publication_attestation_is_exact_one_use_and_fail_closed() {
    let mut repository = TestRepository::with_base();
    let bare = repository.add_bare_remote("publish");
    let (store, workspace_id) = registered_store(&repository).await;
    let request = checkout_request_with_paths(
        &workspace_id,
        repository.canonical_path(),
        "T05",
        &["owned.txt"],
        ActionKind::Publish,
    );
    let assignment = store
        .checkout_git_assignment(request)
        .await
        .expect("publication checkout");
    let target = PublicationTarget::push(
        RemoteName::new("publish").expect("remote"),
        "refs/heads/main",
    )
    .expect("typed push");
    let snapshot = digest('f');

    let prepared = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            snapshot.clone(),
            target.clone(),
        )
        .await
        .expect("prepare publication");
    let retried = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            snapshot.clone(),
            target.clone(),
        )
        .await
        .expect("lost prepare response retry");
    assert_eq!(retried.operation_id(), prepared.operation_id());
    assert_eq!(retried.prepared_digest(), prepared.prepared_digest());
    let attestation = prepared
        .attest("caller-one-use-proof-0001")
        .expect("attestation");
    let mismatch = prepared
        .attest("caller-one-use-proof-wrong")
        .expect("mismatch attestation");
    assert!(matches!(
        store
            .execute_publication(prepared.operation_id(), None)
            .await,
        Err(PublicationError::MissingAttestation)
    ));
    assert!(!ref_exists(&bare, "refs/heads/main"));
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register attestation");
    assert!(matches!(
        store
            .execute_publication(prepared.operation_id(), Some(&mismatch))
            .await,
        Err(PublicationError::AttestationMismatch)
    ));
    assert!(!ref_exists(&bare, "refs/heads/main"));
    store
        .execute_publication(prepared.operation_id(), Some(&attestation))
        .await
        .expect("attested local push");
    assert_eq!(
        git_output(&bare, &["rev-parse", "refs/heads/main"]),
        repository.head()
    );
    assert!(matches!(
        store
            .execute_publication(prepared.operation_id(), Some(&attestation))
            .await,
        Err(PublicationError::AttestationUnavailable(consumed_state)) if consumed_state == "consumed"
    ));

    assert_cancelled_and_fsck(&store, assignment.assignment_id(), &snapshot).await;
    assert_stale_and_superseded(&store, &repository, assignment.assignment_id()).await;
}

#[tokio::test]
async fn publication_pushes_attested_object_when_local_ref_moves_during_push() {
    use std::os::unix::fs::PermissionsExt;

    let mut repository = TestRepository::with_base();
    repository.write("owned.txt", "attested\n");
    repository.commit_all("attested");
    let expected = repository.head();
    let bare = repository.add_bare_remote("publish");
    let hook = repository.path().join(".git/hooks/pre-push");
    fs::write(&hook, "#!/bin/sh\ngit update-ref refs/heads/main HEAD^\n")
        .expect("write pre-push hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("hook permissions");
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["owned.txt"],
            ActionKind::Publish,
        ))
        .await
        .expect("checkout");
    let prepared = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            digest('a'),
            PublicationTarget::push(
                RemoteName::new("publish").expect("remote"),
                "refs/heads/main",
            )
            .expect("target"),
        )
        .await
        .expect("prepare");
    let attestation = prepared
        .attest("immutable-source-proof")
        .expect("attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register");

    store
        .execute_publication(prepared.operation_id(), Some(&attestation))
        .await
        .expect("publish immutable object");

    assert_eq!(
        git_output(&bare, &["rev-parse", "refs/heads/main"]),
        expected,
        "remote destination must contain exactly the attested object"
    );
}

#[tokio::test]
async fn publication_reconciles_every_durable_external_boundary_idempotently() {
    for stop in [
        PublicationStop::AfterConsuming,
        PublicationStop::AfterExternalBeforeApplied,
        PublicationStop::AfterExternalApplied,
    ] {
        let mut repository = TestRepository::with_base();
        let expected = repository.head();
        let bare = repository.add_bare_remote("publish");
        let (store, workspace_id) = registered_store(&repository).await;
        let assignment = store
            .checkout_git_assignment(checkout_request_with_paths(
                &workspace_id,
                repository.canonical_path(),
                "T05",
                &["owned.txt"],
                ActionKind::Publish,
            ))
            .await
            .expect("checkout");
        let prepared = store
            .prepare_publication_operation(
                assignment.assignment_id(),
                &path("P02"),
                digest('c'),
                PublicationTarget::push(
                    RemoteName::new("publish").expect("remote"),
                    "refs/heads/main",
                )
                .expect("target"),
            )
            .await
            .expect("prepare");
        let attestation = prepared
            .attest(format!("restart-boundary-{stop:?}"))
            .expect("attestation");
        store
            .register_publication_attestation(prepared.operation_id(), &attestation)
            .await
            .expect("register");
        assert!(matches!(
            store
                .execute_publication_until(prepared.operation_id(), &attestation, stop)
                .await,
            Err(PublicationError::Interrupted(_))
        ));

        store
            .reconcile_publication_operation(prepared.operation_id())
            .await
            .expect("reconcile");
        store
            .reconcile_publication_operation(prepared.operation_id())
            .await
            .expect("idempotent reconcile");
        assert_eq!(
            git_output(&bare, &["rev-parse", "refs/heads/main"]),
            expected
        );
    }
}

#[tokio::test]
async fn rejected_non_force_push_enters_explicit_retryable_state() {
    let mut repository = TestRepository::with_base();
    let base = repository.head();
    let _bare = repository.add_bare_remote("publish");
    repository.git(&["push", "publish", "main:refs/heads/main"]);
    repository.write("owned.txt", "remote ahead\n");
    repository.commit_all("remote ahead");
    repository.git(&["push", "publish", "main:refs/heads/main"]);
    repository.git(&["reset", "--hard", &base]);
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["owned.txt"],
            ActionKind::Publish,
        ))
        .await
        .expect("checkout");
    let prepared = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            digest('d'),
            PublicationTarget::push(
                RemoteName::new("publish").expect("remote"),
                "refs/heads/main",
            )
            .expect("target"),
        )
        .await
        .expect("prepare");
    let attestation = prepared.attest("known-failure-proof").expect("attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register");

    assert!(matches!(
        store
            .execute_publication(prepared.operation_id(), Some(&attestation))
            .await,
        Err(PublicationError::GitFailed(_))
    ));
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state, attestation.state
             FROM coordination_git_operations operation
             JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
             WHERE operation.operation_id = ?",
            vec![turso::Value::Text(prepared.operation_id().to_string())],
        )
        .await
        .expect("state query");
    let row = rows.next().await.expect("row read").expect("state row");
    assert_eq!(
        row.get::<String>(0).expect("operation state"),
        "failed_no_mutation"
    );
    assert_eq!(
        row.get::<String>(1).expect("attestation state"),
        "retryable"
    );
}

#[tokio::test]
async fn incomplete_cleanup_leaves_publication_unknown_and_attestation_unresolved() {
    assert_unproven_publication_cleanup_is_fail_closed(false).await;
}

#[tokio::test]
async fn owner_loss_leaves_publication_unknown_and_attestation_unresolved() {
    assert_unproven_publication_cleanup_is_fail_closed(true).await;
}

async fn assert_unproven_publication_cleanup_is_fail_closed(owner_loss: bool) {
    let repository = TestRepository::with_base();
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["owned.txt"],
            ActionKind::Publish,
        ))
        .await
        .expect("publication checkout");
    let prepared = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            digest(if owner_loss { '6' } else { '5' }),
            PublicationTarget::Fsck,
        )
        .await
        .expect("prepare publication");
    let attestation = prepared
        .attest(if owner_loss {
            "publication-owner-loss-proof"
        } else {
            "publication-incomplete-cleanup-proof"
        })
        .expect("publication attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register publication attestation");
    let repository_directory = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical Git directory")
        .to_str()
        .expect("UTF-8 Git directory")
        .to_owned();
    let _release = store
        .repository_mutation_registry()
        .release_fail_closed_on_drop(repository_directory.clone());
    let state_before = publication_operation_state(&store, prepared.operation_id()).await;
    assert_eq!(state_before.operation, "prepared");
    assert_eq!(state_before.attestation, "available");

    let error = if owner_loss {
        store
            .execute_publication_with_owner_loss(prepared.operation_id(), &attestation)
            .await
    } else {
        store
            .execute_publication_with_incomplete_cleanup(prepared.operation_id(), &attestation)
            .await
    }
    .expect_err("unproven cleanup must leave publication outcome unknown");
    let PublicationError::ExternalOutcomeUnknown(reason) = error else {
        panic!("expected unknown external publication outcome, received {error}");
    };
    let Some(super::store::RetainedRepositoryMutationDiagnostic::Publication {
        reason: returned_reason,
        ..
    }) = reason.retained_diagnostic()
    else {
        panic!("originating publication ambiguity did not return typed retained evidence");
    };
    assert!(
        returned_reason.contains(if owner_loss {
            "executor owner lost"
        } else {
            "incomplete cleanup"
        }),
        "unexpected bounded publication ambiguity reason: {reason}"
    );
    assert!(
        returned_reason.len() < 1024,
        "publication ambiguity was not bounded"
    );
    drop(reason);

    let retained = tokio::time::timeout(
        FIXTURE_WATCHDOG,
        store.repository_mutation_guard(&repository_directory),
    )
    .await
    .expect("retained publication admission exceeded its diagnostic deadline")
    .expect_err("publication admission must remain fail-closed");
    let super::store::RetainedRepositoryMutationDiagnostic::Publication {
        cleanup_disposition,
        operation_id,
        prepared_operation_digest,
        attestation_digest,
        expected_object,
        reason: retained_reason,
    } = retained
    else {
        panic!("publication fail-closed admission retained the wrong evidence")
    };
    let expected_cleanup = if owner_loss {
        PublicationMutationCleanupDisposition::ExecutorOwnerLost
    } else {
        PublicationMutationCleanupDisposition::IncompleteCleanup
    };
    assert_eq!(cleanup_disposition, expected_cleanup);
    assert_eq!(&operation_id, prepared.operation_id());
    assert_eq!(&prepared_operation_digest, prepared.prepared_digest());
    assert_eq!(
        attestation_digest.as_str(),
        state_before.attestation_digest.as_str()
    );
    assert_eq!(&expected_object, prepared.expected_head());
    assert!(retained_reason.contains(if owner_loss {
        "executor owner lost"
    } else {
        "incomplete cleanup"
    }));
    assert!(retained_reason.len() < 1024);

    let state_after_first = publication_operation_state(&store, prepared.operation_id()).await;
    assert_eq!(state_after_first.operation, "prepared");
    assert_eq!(state_after_first.attestation, "consuming");
    assert!(state_after_first.external_before.is_some());
    assert_eq!(state_after_first.events, state_before.events + 1);

    let repeat = tokio::time::timeout(FIXTURE_WATCHDOG, async {
        if owner_loss {
            store
                .execute_publication_with_owner_loss(prepared.operation_id(), &attestation)
                .await
        } else {
            store
                .execute_publication_with_incomplete_cleanup(prepared.operation_id(), &attestation)
                .await
        }
    })
    .await
    .expect("fail-closed publication repeat exceeded its diagnostic deadline")
    .expect_err("fail-closed publication repeat must reject");
    assert!(matches!(
        repeat,
        PublicationError::ExternalOutcomeUnknown(_)
    ));

    let state_after_repeat = publication_operation_state(&store, prepared.operation_id()).await;
    assert_eq!(state_after_repeat.operation, "prepared");
    assert_eq!(state_after_repeat.attestation, "consuming");
    assert_eq!(
        state_after_repeat.external_before,
        state_after_first.external_before
    );
    assert_eq!(
        state_after_repeat.events, state_after_first.events,
        "fail-closed repeat wrote a publication journal transition"
    );
}

struct PublicationOperationState {
    operation: String,
    attestation: String,
    attestation_digest: String,
    external_before: Option<String>,
    events: i64,
}

async fn publication_operation_state(
    store: &CoordinationStore,
    operation_id: &super::domain::GitOperationId,
) -> PublicationOperationState {
    let connection = store.database.connect().expect("state connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state, attestation.state, attestation.attestation_digest,
                    operation.external_before,
                    (SELECT COUNT(*) FROM coordination_git_events event
                     WHERE event.operation_id = operation.operation_id)
             FROM coordination_git_operations operation
             JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
             WHERE operation.operation_id = ?",
            vec![turso::Value::Text(operation_id.to_string())],
        )
        .await
        .expect("publication durable-state query");
    let row = rows
        .next()
        .await
        .expect("publication state row read")
        .expect("publication state row");
    PublicationOperationState {
        operation: row.get::<String>(0).expect("publication operation state"),
        attestation: row.get::<String>(1).expect("publication attestation state"),
        attestation_digest: row
            .get::<String>(2)
            .expect("publication attestation digest"),
        external_before: row
            .get::<Option<String>>(3)
            .expect("publication external observation"),
        events: row.get::<i64>(4).expect("publication journal event count"),
    }
}

#[tokio::test]
async fn publication_git_journal_rebuilds_byte_identical_without_git_or_filesystem() {
    let mut repository = TestRepository::with_base();
    let _bare = repository.add_bare_remote("publish");
    let (store, workspace_id) = registered_store(&repository).await;
    exercise_publication_journal_transitions(&store, &repository, &workspace_id).await;

    let connection = store.database.connect().expect("connection");
    let mut kind_rows = connection
        .sql_query(
            "SELECT DISTINCT event_kind FROM coordination_git_events ORDER BY event_kind",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("event kinds");
    let mut kinds = std::collections::BTreeSet::new();
    while let Some(row) = kind_rows.next().await.expect("kind row") {
        kinds.insert(row.get::<String>(0).expect("kind"));
    }
    for required in [
        "repository_registered",
        "worktree_registered",
        "reservation_acquired",
        "basis_checked_out",
        "publication_prepared",
        "attestation_registered",
        "attestation_consuming",
        "publication_external_applied",
        "publication_recorded",
        "attestation_cancelled",
        "attestation_superseded",
    ] {
        assert!(kinds.contains(required), "missing Git event {required}");
    }

    let before = store
        .git_projection_snapshot()
        .await
        .expect("before snapshot")
        .canonical_bytes()
        .expect("before bytes");
    connection
        .sql_execute_batch(
            "DELETE FROM coordination_publication_attestations;
             DELETE FROM coordination_git_operation_files;
             DELETE FROM coordination_git_operations;
             DELETE FROM coordination_git_span_commits;
             DELETE FROM coordination_git_spans;
             DELETE FROM coordination_assignments;
             DELETE FROM coordination_git_bases;
             DELETE FROM coordination_git_worktrees;
             UPDATE coordination_repository_projection
             SET object_format = 'corrupt', common_directory = '/corrupt';",
        )
        .await
        .expect("corrupt projections");
    fs::remove_dir_all(repository.path()).expect("remove Git worktree before replay");
    store
        .rebuild_projections()
        .await
        .expect("event-only rebuild");
    let after = store
        .git_projection_snapshot()
        .await
        .expect("after snapshot")
        .canonical_bytes()
        .expect("after bytes");
    assert_eq!(after, before);
}

async fn exercise_publication_journal_transitions(
    store: &CoordinationStore,
    repository: &TestRepository,
    workspace_id: &WorkspaceId,
) {
    let published = store
        .checkout_git_assignment(checkout_request_with_paths(
            workspace_id,
            repository.canonical_path(),
            "T07",
            &["owned.txt"],
            ActionKind::Publish,
        ))
        .await
        .expect("publication checkout");
    let target = PublicationTarget::push(
        RemoteName::new("publish").expect("remote"),
        "refs/heads/main",
    )
    .expect("target");
    let cancelled = store
        .prepare_publication_operation(
            published.assignment_id(),
            &path("P02"),
            digest('7'),
            target.clone(),
        )
        .await
        .expect("cancelled publication");
    let cancelled_attestation = cancelled
        .attest("cancelled-journal-proof")
        .expect("cancelled attestation");
    store
        .register_publication_attestation(cancelled.operation_id(), &cancelled_attestation)
        .await
        .expect("register cancelled");
    store
        .cancel_publication_attestation(cancelled.operation_id())
        .await
        .expect("cancel attestation");
    let superseded = store
        .prepare_publication_operation(
            published.assignment_id(),
            &path("P02"),
            digest('8'),
            target.clone(),
        )
        .await
        .expect("superseded publication");
    let superseded_attestation = superseded
        .attest("superseded-journal-proof")
        .expect("superseded attestation");
    store
        .register_publication_attestation(superseded.operation_id(), &superseded_attestation)
        .await
        .expect("register superseded");
    store
        .supersede_publication_attestations(&path("P02"))
        .await
        .expect("supersede");
    let completed = store
        .prepare_publication_operation(published.assignment_id(), &path("P02"), digest('9'), target)
        .await
        .expect("completed publication");
    let attestation = completed
        .attest("completed-journal-proof")
        .expect("completed attestation");
    store
        .register_publication_attestation(completed.operation_id(), &attestation)
        .await
        .expect("register completed");
    store
        .execute_publication(completed.operation_id(), Some(&attestation))
        .await
        .expect("complete publication");
}

async fn assert_cancelled_and_fsck(
    store: &CoordinationStore,
    assignment_id: &AssignmentId,
    snapshot: &ContentDigest,
) {
    let cancelled = store
        .prepare_publication_operation(
            assignment_id,
            &path("P02"),
            snapshot.clone(),
            PublicationTarget::Fsck,
        )
        .await
        .expect("cancelled operation");
    let cancelled_attestation = cancelled
        .attest("caller-one-use-proof-0002")
        .expect("cancelled attestation");
    store
        .register_publication_attestation(cancelled.operation_id(), &cancelled_attestation)
        .await
        .expect("register cancelled");
    store
        .cancel_publication_attestation(cancelled.operation_id())
        .await
        .expect("cancel");
    assert!(matches!(
        store
            .execute_publication(cancelled.operation_id(), Some(&cancelled_attestation))
            .await,
        Err(PublicationError::AttestationUnavailable(cancelled_state)) if cancelled_state == "cancelled"
    ));

    let fsck = store
        .prepare_publication_operation(
            assignment_id,
            &path("P02"),
            snapshot.clone(),
            PublicationTarget::Fsck,
        )
        .await
        .expect("fsck operation");
    let fsck_attestation = fsck
        .attest("caller-one-use-proof-fsck")
        .expect("fsck attestation");
    store
        .register_publication_attestation(fsck.operation_id(), &fsck_attestation)
        .await
        .expect("register fsck");
    store
        .execute_publication(fsck.operation_id(), Some(&fsck_attestation))
        .await
        .expect("fixed fsck publication");
    store
        .require_recorded_publication_operation(assignment_id)
        .await
        .expect("latest applicable publication is recorded");
}

async fn assert_stale_and_superseded(
    store: &CoordinationStore,
    repository: &TestRepository,
    assignment_id: &AssignmentId,
) {
    let superseded = store
        .prepare_publication_operation(
            assignment_id,
            &path("P02"),
            digest('d'),
            PublicationTarget::Fsck,
        )
        .await
        .expect("superseded operation");
    let superseded_attestation = superseded
        .attest("caller-one-use-proof-0003")
        .expect("superseded attestation");
    store
        .register_publication_attestation(superseded.operation_id(), &superseded_attestation)
        .await
        .expect("register superseded");

    let stale = store
        .prepare_publication_operation(
            assignment_id,
            &path("P02"),
            digest('e'),
            PublicationTarget::Fsck,
        )
        .await
        .expect("stale operation");
    let stale_attestation = stale
        .attest("caller-one-use-proof-0004")
        .expect("stale attestation");
    store
        .register_publication_attestation(stale.operation_id(), &stale_attestation)
        .await
        .expect("register stale");
    repository.write("owned.txt", "new head\n");
    repository.commit_all("new head");
    assert!(matches!(
        store
            .execute_publication(stale.operation_id(), Some(&stale_attestation))
            .await,
        Err(PublicationError::Stale)
    ));
    store
        .supersede_publication_attestations(&path("P02"))
        .await
        .expect("supersede");
    assert!(matches!(
        store
            .execute_publication(
                superseded.operation_id(),
                Some(&superseded_attestation)
            )
            .await,
        Err(PublicationError::AttestationUnavailable(superseded_state))
            if superseded_state == "superseded"
    ));
}

fn digest(character: char) -> ContentDigest {
    ContentDigest::parse(format!("sha256:{}", character.to_string().repeat(64)))
        .expect("test digest")
}

#[cfg(unix)]
fn install_pre_push_hook(repository: &TestRepository, script: &str) {
    use std::os::unix::fs::PermissionsExt;

    let hook = repository.path().join(".git/hooks/pre-push");
    fs::write(&hook, script).expect("write publication hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("hook permissions");
}

async fn wait_for_path(path: &Path, context: &str) {
    tokio::time::timeout(FIXTURE_WATCHDOG, async {
        let mut interval = tokio::time::interval(Duration::from_millis(10));
        loop {
            interval.tick().await;
            if path.is_file() {
                break;
            }
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "{context} was not observed within {FIXTURE_WATCHDOG:?}; expected marker '{}'",
            path.display()
        )
    });
}
