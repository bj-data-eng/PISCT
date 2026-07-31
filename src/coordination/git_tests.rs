use super::transaction_boundary::StoreSql as _;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use uuid::Uuid;

use super::{
    bootstrap_tests::canonical_projects,
    domain::{
        ActionKind, AssignmentId, ContentDigest, ContextDigest, CoordinationRole,
        PlanningSnapshotId, RepositoryRelativePath, WorkspaceId,
    },
    git_adapter::inspect_worktree,
    git_operation::{GeneratedOperationStop, GitOperationError},
    git_publication::{PublicationError, PublicationStop, PublicationTarget, RemoteName},
    git_span::{
        AuthorizedWriteSet, SpanError, capture_basis, derive_stable_submission_span_with_probe,
        derive_submission_span,
    },
    git_store::{GitCheckoutRequest, GitStoreError, ReservationRelease},
    path::HierarchyPath,
    renderer::test_candidate,
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, ReplayEquivalence, with_interruption,
    },
};

fn exact_retry_replay(point: InterruptionPoint) -> ReplayEquivalence {
    match point {
        InterruptionPoint::BeforeCommit => ReplayEquivalence::NoEffectThenSingleCommit,
        InterruptionPoint::AfterCommitBeforeAcknowledge => {
            ReplayEquivalence::ExactRetryReturnsDurableResult
        }
    }
}

fn state_preserving_retry_replay(point: InterruptionPoint) -> ReplayEquivalence {
    match point {
        InterruptionPoint::BeforeCommit => ReplayEquivalence::NoEffectThenSingleCommit,
        InterruptionPoint::AfterCommitBeforeAcknowledge => {
            ReplayEquivalence::RetryPreservesCommittedState
        }
    }
}

fn assert_git_interrupted<T: std::fmt::Debug, E: std::fmt::Debug>(
    result: Result<T, E>,
    classification: MutationClassification,
) {
    let error = result.expect_err("Git owning operation must be interrupted");
    assert!(
        format!("{error:?}").contains("test-only mutation interruption"),
        "{classification:?} returned the wrong error: {error:?}"
    );
}

async fn git_projection_bytes(store: &CoordinationStore) -> Vec<u8> {
    store
        .git_projection_snapshot()
        .await
        .expect("Git projection")
        .canonical_bytes()
        .expect("Git projection bytes")
}

fn assert_git_atomic_effect(
    classification: MutationClassification,
    point: InterruptionPoint,
    before: &[u8],
    interrupted: &[u8],
) {
    match point {
        InterruptionPoint::BeforeCommit => assert_eq!(interrupted, before, "{classification:?}"),
        InterruptionPoint::AfterCommitBeforeAcknowledge => {
            assert_ne!(interrupted, before, "{classification:?}")
        }
    }
}

#[tokio::test]
async fn strict_inspection_captures_canonical_repository_basis() {
    let repository = TestRepository::new();
    repository.write("owned.txt", "base\n");
    repository.commit_all("base");

    let canonical = repository
        .path()
        .canonicalize()
        .expect("canonical repository");
    let observation = inspect_worktree(&canonical)
        .await
        .expect("trusted repository inspection");

    assert_eq!(
        observation.worktree_root().as_str(),
        canonical.to_str().expect("UTF-8 repository")
    );
    assert_eq!(observation.object_format(), "sha1");
    assert_eq!(observation.head_reference(), "refs/heads/main");
    assert!(observation.status().is_empty());
}

#[tokio::test]
async fn strict_inspection_rejects_noncanonical_non_repository_and_bare_paths() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::with_base();
    let alias = repository
        .path()
        .with_file_name(format!("surgeist-agent-t05-alias-{}", Uuid::now_v7()));
    symlink(repository.path(), &alias).expect("repository alias");
    assert!(inspect_worktree(&alias).await.is_err());
    fs::remove_file(alias).expect("remove alias");

    let non_repository =
        std::env::temp_dir().join(format!("surgeist-agent-t05-nonrepo-{}", Uuid::now_v7()));
    fs::create_dir(&non_repository).expect("non-repository directory");
    let non_repository = non_repository
        .canonicalize()
        .expect("canonical non-repository");
    assert!(inspect_worktree(&non_repository).await.is_err());
    fs::remove_dir(&non_repository).expect("remove non-repository");

    let bare = std::env::temp_dir().join(format!("surgeist-agent-t05-bare-{}", Uuid::now_v7()));
    fs::create_dir(&bare).expect("bare directory");
    git(&bare, &["init", "--bare"]);
    let bare = bare.canonicalize().expect("canonical bare");
    assert!(inspect_worktree(&bare).await.is_err());
    fs::remove_dir_all(&bare).expect("remove bare");
}

#[tokio::test]
async fn status_digest_is_repeatable_for_staged_worktree_and_untracked_entries() {
    let repository = TestRepository::with_base();
    repository.write("owned.txt", "staged\n");
    repository.git(&["add", "--", "owned.txt"]);
    repository.write("owned.txt", "worktree\n");
    repository.write("notes.txt", "untracked\n");

    let left = inspect_worktree(repository.canonical_path())
        .await
        .expect("left status");
    let right = inspect_worktree(repository.canonical_path())
        .await
        .expect("right status");

    assert_eq!(left.status().len(), 2);
    assert_eq!(left.status(), right.status());
}

#[tokio::test]
async fn linear_submission_derives_commit_tree_parents_and_paths() {
    let repository = TestRepository::with_base();
    let basis = capture(&repository, &["owned.txt"]).await;
    repository.write("owned.txt", "result\n");
    let authored = repository.commit_all("result");

    let span = derive_submission_span(basis).await.expect("derived span");

    assert_eq!(span.head().as_str(), authored);
    assert_eq!(span.commits().len(), 1);
    assert_eq!(span.commits()[0].object_id().as_str(), authored);
    assert_eq!(
        span.commits()[0]
            .changed_paths()
            .iter()
            .map(RepositoryRelativePath::as_str)
            .collect::<Vec<_>>(),
        vec!["owned.txt"]
    );
}

#[test]
fn submission_rejects_controlled_status_move_between_complete_observations() {
    let repository = TestRepository::with_base();
    let basis = super::git_adapter::inspect_worktree_blocking(&repository.canonical_path())
        .and_then(|observation| {
            super::git_span::AssignmentGitBasis::capture(
                &observation,
                digest('b'),
                write_set(&["owned.txt"]),
            )
            .map_err(|error| super::git_adapter::GitAdapterError::Open(error.to_string()))
        })
        .expect("basis");
    repository.write("owned.txt", "result\n");
    repository.commit_all("result");

    let result = derive_stable_submission_span_with_probe(&basis, || {
        repository.write("concurrent.txt", "moved during derivation\n");
    });

    assert!(matches!(result, Err(SpanError::IdentityChanged(_))));
}

#[tokio::test]
async fn merge_submission_is_parent_before_child_and_retains_merge_parents() {
    let repository = TestRepository::new();
    repository.write("owned/base.txt", "base\n");
    repository.commit_all("base");
    let basis = capture(&repository, &["owned"]).await;

    repository.git(&["switch", "-c", "feature"]);
    repository.write("owned/feature.txt", "feature\n");
    let feature = repository.commit_all("feature");
    repository.git(&["switch", "main"]);
    repository.write("owned/main.txt", "main\n");
    let main = repository.commit_all("main");
    repository.git(&["merge", "--no-ff", "feature", "-m", "merge"]);
    let merge = repository.head();

    let span = derive_submission_span(basis).await.expect("merge span");
    let commits = span
        .commits()
        .iter()
        .map(|commit| commit.object_id().as_str())
        .collect::<Vec<_>>();

    assert_eq!(commits.last(), Some(&merge.as_str()));
    assert!(
        commits
            .iter()
            .position(|id| *id == feature)
            .expect("feature")
            < 2
    );
    assert!(commits.iter().position(|id| *id == main).expect("main") < 2);
    assert_eq!(
        span.commits().last().expect("merge commit").parents().len(),
        2
    );
}

#[tokio::test]
async fn checkout_rejects_dirty_owned_path_and_submission_preserves_unrelated_status() {
    let dirty = TestRepository::with_base();
    dirty.write("owned.txt", "dirty\n");
    assert!(matches!(
        capture_basis(
            dirty.canonical_path(),
            digest('c'),
            write_set(&["owned.txt"])
        )
        .await,
        Err(SpanError::DirtyAuthorizedPath(_))
    ));

    let repository = TestRepository::with_base();
    repository.write("notes.txt", "preexisting\n");
    let basis = capture(&repository, &["owned.txt"]).await;
    repository.write("owned.txt", "result\n");
    repository.commit_paths("result", &["owned.txt"]);
    derive_submission_span(basis.clone())
        .await
        .expect("unchanged preexisting status");

    repository.write("notes.txt", "changed\n");
    assert!(matches!(
        derive_submission_span(basis).await,
        Err(SpanError::PreexistingStatusChanged(_))
    ));
}

#[tokio::test]
async fn submission_rejects_out_of_scope_and_non_descendant_history() {
    let out_of_scope = TestRepository::with_base();
    let basis = capture(&out_of_scope, &["owned.txt"]).await;
    out_of_scope.write("other.txt", "other\n");
    out_of_scope.commit_all("other");
    assert!(matches!(
        derive_submission_span(basis).await,
        Err(SpanError::OutOfScope(_))
    ));

    let rewritten = TestRepository::with_base();
    let basis = capture(&rewritten, &["owned.txt"]).await;
    rewritten.git(&["switch", "--orphan", "replacement"]);
    rewritten.write("owned.txt", "replacement\n");
    rewritten.commit_all("replacement");
    rewritten.git(&["branch", "-M", "main"]);
    assert!(matches!(
        derive_submission_span(basis).await,
        Err(SpanError::NonDescendant)
    ));
}

#[tokio::test]
async fn p04_c02_t06_reservation_is_atomic_per_worktree_and_distinct_worktrees_remain_concurrent() {
    let mut repository = TestRepository::with_base();
    let linked = repository.add_worktree();
    let linked = linked.canonicalize().expect("canonical linked");
    let main_observation = inspect_worktree(repository.canonical_path())
        .await
        .expect("main observation");
    let linked_observation = inspect_worktree(&linked).await.expect("linked observation");
    assert_eq!(
        main_observation.repository_directory(),
        linked_observation.repository_directory()
    );
    assert_ne!(
        main_observation.worktree_root(),
        linked_observation.worktree_root()
    );
    let (store, workspace_id) = registered_store(&repository).await;
    store
        .register_git_worktree(&workspace_id, &path("P02"), &linked)
        .await
        .expect("register linked worktree");

    let first = checkout_request(&workspace_id, repository.canonical_path(), "T01");
    let second = checkout_request(&workspace_id, repository.canonical_path(), "T02");
    let (left, right) = tokio::join!(
        store.checkout_git_assignment(first),
        store.checkout_git_assignment(second)
    );
    assert_eq!(
        usize::from(left.is_ok()) + usize::from(right.is_ok()),
        1,
        "exactly one same-worktree reservation must win"
    );
    assert!(
        [left.as_ref().err(), right.as_ref().err()]
            .into_iter()
            .flatten()
            .any(|error| matches!(error, GitStoreError::WorktreeReserved))
    );
    let winner = left
        .as_ref()
        .ok()
        .or_else(|| right.as_ref().ok())
        .expect("reservation winner");
    store
        .release_git_reservation(
            winner.assignment_id(),
            ReservationRelease::CoordinatorRecovery,
        )
        .await
        .expect("recovery release");
    store
        .release_git_reservation(
            winner.assignment_id(),
            ReservationRelease::CoordinatorRecovery,
        )
        .await
        .expect("idempotent recovery release");

    let main = checkout_request(&workspace_id, repository.canonical_path(), "T03");
    let linked_request = checkout_request(&workspace_id, linked, "T04");
    let (main, linked_assignment) = tokio::join!(
        store.checkout_git_assignment(main),
        store.checkout_git_assignment(linked_request)
    );
    assert!(main.is_ok(), "main worktree: {main:?}");
    assert!(
        linked_assignment.is_ok(),
        "linked worktree: {linked_assignment:?}"
    );
}

#[tokio::test]
async fn store_attributes_once_and_review_evidence_is_direct_or_recursive() {
    let repository = TestRepository::with_base();
    let (store, workspace_id) = registered_store(&repository).await;
    let request = checkout_request(&workspace_id, repository.canonical_path(), "T01");
    let assignment_id = request.assignment_id.clone();
    store
        .checkout_git_assignment(request)
        .await
        .expect("checkout");
    repository.write("owned.txt", "result\n");
    let commit = repository.commit_all("result");

    let span = store
        .submit_git_assignment(&assignment_id, None)
        .await
        .expect("submission");
    assert_eq!(span.head().as_str(), commit);
    assert_eq!(
        store
            .submit_git_assignment(&assignment_id, None)
            .await
            .expect("idempotent assignment readback"),
        span
    );
    let direct = store
        .review_git_evidence(&workspace_id, &path("P02/I01/S01/C01/T01"), false)
        .await
        .expect("direct evidence");
    let recursive = store
        .review_git_evidence(&workspace_id, &path("P02/I01/S01/C01"), true)
        .await
        .expect("recursive evidence");
    let cycle_direct = store
        .review_git_evidence(&workspace_id, &path("P02/I01/S01/C01"), false)
        .await
        .expect("cycle direct evidence");
    assert_eq!(direct.commits(), span.commits());
    assert_eq!(recursive.commits(), span.commits());
    assert!(cycle_direct.commits().is_empty());
    store
        .validate_git_event_replay()
        .await
        .expect("Git event replay is filesystem-independent");
}

#[tokio::test]
async fn duplicate_commit_ownership_is_rejected_across_isolated_worktrees() {
    let mut repository = TestRepository::with_base();
    let linked = repository.add_worktree();
    let (store, workspace_id) = registered_store(&repository).await;
    store
        .register_git_worktree(
            &workspace_id,
            &path("P02"),
            linked.canonicalize().expect("linked"),
        )
        .await
        .expect("register linked");
    let main_request = checkout_request(&workspace_id, repository.canonical_path(), "T01");
    let linked_request = checkout_request(
        &workspace_id,
        linked.canonicalize().expect("canonical linked"),
        "T02",
    );
    let main_id = main_request.assignment_id.clone();
    let linked_id = linked_request.assignment_id.clone();
    let (main, other) = tokio::join!(
        store.checkout_git_assignment(main_request),
        store.checkout_git_assignment(linked_request)
    );
    main.expect("main checkout");
    other.expect("linked checkout");

    repository.write("owned.txt", "shared commit\n");
    let commit = repository.commit_all("shared");
    git(&linked, &["reset", "--hard", &commit]);
    store
        .submit_git_assignment(&main_id, None)
        .await
        .expect("first attribution");
    assert!(matches!(
        store.submit_git_assignment(&linked_id, None).await,
        Err(GitStoreError::DuplicateCommitOwnership(_))
    ));
}

#[tokio::test]
async fn identical_commit_ids_are_independent_across_repositories() {
    let primary = TestRepository::with_base();
    let replica = TestRepository::independent_clone(&primary);
    let store = CoordinationStore::open_memory().await.expect("store");
    let primary_workspace = register_repository(&store, &primary).await;
    let replica_workspace = register_repository(&store, &replica).await;
    let primary_request = checkout_request(&primary_workspace, primary.canonical_path(), "T01");
    let replica_request = checkout_request(&replica_workspace, replica.canonical_path(), "T01");
    let primary_assignment = primary_request.assignment_id.clone();
    let replica_assignment = replica_request.assignment_id.clone();
    store
        .checkout_git_assignment(primary_request)
        .await
        .expect("primary checkout");
    store
        .checkout_git_assignment(replica_request)
        .await
        .expect("replica checkout");

    primary.write("owned.txt", "shared commit\n");
    let commit = primary.commit_all("shared");
    replica.git(&["fetch", "origin", "main"]);
    replica.git(&["reset", "--hard", &commit]);
    assert_eq!(replica.head(), commit);

    store
        .submit_git_assignment(&primary_assignment, None)
        .await
        .expect("primary attribution");
    store
        .submit_git_assignment(&replica_assignment, None)
        .await
        .expect("independent repository attribution");
}

#[tokio::test]
async fn generated_plan_operation_reconciles_prepared_and_recorded_boundaries() {
    let repository = generated_repository();
    repository.write("plans/P02-generated/removed.md", "remove me\n");
    repository.commit_all("add obsolete generated file");
    repository.write("staged.txt", "staged\n");
    repository.git(&["add", "--", "staged.txt"]);
    repository.write("notes.txt", "preexisting\n");
    let (store, workspace_id) = registered_store(&repository).await;
    let request = checkout_request_with_paths(
        &workspace_id,
        repository.canonical_path(),
        "T05",
        &["plans/P02-generated"],
        ActionKind::Generate,
    );
    let assignment = store
        .checkout_git_assignment(request)
        .await
        .expect("generated checkout");
    let candidate = test_candidate(
        "plans/P02-generated",
        vec![
            (
                "plans/P02-generated/P02-generated-directive.md".to_owned(),
                b"new\n".to_vec(),
            ),
            (
                "plans/P02-generated/manifest.json".to_owned(),
                b"{\"generated\":true}\n".to_vec(),
            ),
            (
                "plans/P02-generated/added.md".to_owned(),
                b"added\n".to_vec(),
            ),
        ],
    );
    let before = repository.head();
    let prepared = store
        .prepare_generated_operation(assignment.assignment_id(), &candidate)
        .await
        .expect("prepare operation");
    assert_eq!(repository.head(), before, "prepare must not mutate Git");
    assert!(prepared.digest().as_str().starts_with("sha256:"));

    let recorded = store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect("reconcile prepared operation");
    assert_ne!(recorded.commit().as_str(), before);
    assert_eq!(
        fs::read_to_string(
            repository
                .path()
                .join("plans/P02-generated/P02-generated-directive.md")
        )
        .expect("generated directive"),
        "new\n"
    );
    assert!(
        git_output(repository.path(), &["diff", "--cached", "--name-only"])
            .lines()
            .any(|path| path == "staged.txt")
    );
    assert!(
        git_output(
            repository.path(),
            &["status", "--short", "--", "plans/P02-generated"]
        )
        .is_empty(),
        "the committed generated folder must be clean in the caller's real index"
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("notes.txt")).expect("notes"),
        "preexisting\n"
    );
    assert!(
        git_output(
            repository.path(),
            &["show", "--format=", "--name-only", "HEAD"]
        )
        .lines()
        .all(|path| path.starts_with("plans/P02-generated/"))
    );
    let committed_paths = git_output(
        repository.path(),
        &["show", "--format=", "--name-status", "HEAD"],
    );
    assert!(committed_paths.contains("A\tplans/P02-generated/added.md"));
    assert!(committed_paths.contains("D\tplans/P02-generated/removed.md"));
    assert_eq!(
        store
            .reconcile_generated_operation(prepared.id())
            .await
            .expect("recorded reconciliation")
            .commit(),
        recorded.commit()
    );
    let retried = store
        .prepare_generated_operation(assignment.assignment_id(), &candidate)
        .await
        .expect("lost prepare response retry");
    assert_eq!(retried.id(), prepared.id());
}

#[tokio::test]
async fn p04_c02_t06_generated_plan_operation_recovers_commit_before_journal_without_duplication() {
    let repository = generated_repository();
    let (store, workspace_id) = registered_store(&repository).await;
    let request = checkout_request_with_paths(
        &workspace_id,
        repository.canonical_path(),
        "T05",
        &["plans/P02-generated"],
        ActionKind::Generate,
    );
    let assignment = store
        .checkout_git_assignment(request)
        .await
        .expect("checkout");
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("restart\n"),
        )
        .await
        .expect("prepared");
    assert!(matches!(
        store
            .advance_generated_operation(
                prepared.id(),
                GeneratedOperationStop::AfterGitCommitBeforeJournal
            )
            .await,
        Err(GitOperationError::InterruptedAfterGitCommit)
    ));
    let committed = repository.head();

    let reconciled = store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect("restart reconciliation");
    assert_eq!(reconciled.commit().as_str(), committed);
    assert!(
        git_output(
            repository.path(),
            &["status", "--short", "--", "plans/P02-generated"]
        )
        .is_empty(),
        "restart reconciliation must align the generated path in the caller index"
    );
    assert_eq!(
        store
            .review_git_evidence(&workspace_id, &path("P02/I01/S01/C01/T05"), false)
            .await
            .expect("attribution")
            .commits()
            .len(),
        1
    );
    assert_eq!(
        store
            .reconcile_generated_operation(prepared.id())
            .await
            .expect("idempotent reconciliation")
            .commit(),
        reconciled.commit()
    );
}

#[tokio::test]
async fn failed_generated_commit_restores_owned_folder_and_unrelated_work() {
    use std::os::unix::fs::PermissionsExt;

    let repository = generated_repository();
    repository.write("notes.txt", "unrelated\n");
    let hook = repository.path().join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("write hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("hook permissions");
    let (store, workspace_id) = registered_store(&repository).await;
    let request = checkout_request_with_paths(
        &workspace_id,
        repository.canonical_path(),
        "T05",
        &["plans/P02-generated"],
        ActionKind::Generate,
    );
    let assignment = store
        .checkout_git_assignment(request)
        .await
        .expect("checkout");
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("rejected\n"),
        )
        .await
        .expect("prepared");
    let before = repository.head();

    assert!(matches!(
        store
            .advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue)
            .await,
        Err(GitOperationError::GitFailed(_))
    ));
    assert_eq!(repository.head(), before);
    assert_eq!(
        fs::read_to_string(
            repository
                .path()
                .join("plans/P02-generated/P02-generated-directive.md")
        )
        .expect("restored directive"),
        "old\n"
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("notes.txt")).expect("notes"),
        "unrelated\n"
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
async fn p04_c02_t06_publication_reconciles_every_durable_external_boundary_idempotently() {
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
async fn p04_c02_t06_complete_git_journal_rebuilds_byte_identical_without_git_or_filesystem() {
    let mut repository = generated_repository();
    let _bare = repository.add_bare_remote("publish");
    let (store, workspace_id) = registered_store(&repository).await;
    exercise_generated_journal_transitions(&store, &repository, &workspace_id).await;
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
        "reservation_released",
        "basis_checked_out",
        "span_recorded",
        "attribution_recorded",
        "generated_prepared",
        "generated_git_committed",
        "generated_recorded",
        "generated_cancelled",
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

async fn exercise_generated_journal_transitions(
    store: &CoordinationStore,
    repository: &TestRepository,
    workspace_id: &WorkspaceId,
) {
    let cancelled = store
        .checkout_git_assignment(checkout_request_with_paths(
            workspace_id,
            repository.canonical_path(),
            "T05",
            &["plans/P02-generated"],
            ActionKind::Generate,
        ))
        .await
        .expect("generated checkout");
    let cancelled_operation = store
        .prepare_generated_operation(
            cancelled.assignment_id(),
            &generated_candidate("cancelled\n"),
        )
        .await
        .expect("cancel prepare");
    store
        .cancel_generated_operation(cancelled_operation.id())
        .await
        .expect("cancel operation");
    store
        .release_git_reservation(cancelled.assignment_id(), ReservationRelease::CheckIn)
        .await
        .expect("release reservation");
    let generated = store
        .checkout_git_assignment(checkout_request_with_paths(
            workspace_id,
            repository.canonical_path(),
            "T06",
            &["plans/P02-generated"],
            ActionKind::Generate,
        ))
        .await
        .expect("generated checkout");
    let operation = store
        .prepare_generated_operation(generated.assignment_id(), &generated_candidate("journal\n"))
        .await
        .expect("generated prepare");
    store
        .reconcile_generated_operation(operation.id())
        .await
        .expect("generated reconcile");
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

#[tokio::test]
async fn corrupt_git_event_is_rejected_before_projection_deletion() {
    let repository = TestRepository::with_base();
    let (store, _workspace_id) = registered_store(&repository).await;
    let before = store
        .git_projection_snapshot()
        .await
        .expect("before snapshot")
        .canonical_bytes()
        .expect("before bytes");
    let connection = store.database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "DROP TRIGGER coordination_git_events_no_update;
             UPDATE coordination_git_events SET envelope_json = '{}'
             WHERE sequence = 1;",
        )
        .await
        .expect("corrupt event");

    assert!(store.rebuild_projections().await.is_err());
    let after = store
        .git_projection_snapshot()
        .await
        .expect("after snapshot")
        .canonical_bytes()
        .expect("after bytes");
    assert_eq!(after, before);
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

async fn prove_register_git_worktree(point: InterruptionPoint) -> ReplayEquivalence {
    let repository = TestRepository::with_base();
    let store = CoordinationStore::open_memory().await.expect("store");
    let workspace_id = canonical_projects(
        &store,
        repository
            .canonical_path()
            .to_str()
            .expect("UTF-8 repository"),
        &["Reserved project", "Git project"],
    )
    .await;
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::GitRegisterWorktree,
            point,
            store.register_git_worktree(&workspace_id, &path("P02"), repository.canonical_path()),
        )
        .await,
        MutationClassification::GitRegisterWorktree,
    );
    assert_git_atomic_effect(
        MutationClassification::GitRegisterWorktree,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .register_git_worktree(&workspace_id, &path("P02"), repository.canonical_path())
        .await
        .expect("worktree-registration retry");
    let committed = git_projection_bytes(&store).await;
    assert_ne!(committed, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn prove_checkout(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    let repository = TestRepository::with_base();
    let (store, workspace_id) =
        if classification == MutationClassification::GitRegisterAndCheckoutAssignment {
            let store = CoordinationStore::open_memory().await.expect("store");
            let workspace_id = canonical_projects(
                &store,
                repository
                    .canonical_path()
                    .to_str()
                    .expect("UTF-8 repository"),
                &["Reserved project", "Git project"],
            )
            .await;
            (store, workspace_id)
        } else {
            registered_store(&repository).await
        };
    let request = checkout_request(&workspace_id, repository.canonical_path(), "T01");
    let before = git_projection_bytes(&store).await;
    let interrupted = match classification {
        MutationClassification::GitCheckoutAssignment => {
            with_interruption(
                classification,
                point,
                store.checkout_git_assignment(request.clone()),
            )
            .await
        }
        MutationClassification::GitRegisterAndCheckoutAssignment => {
            with_interruption(
                classification,
                point,
                store.register_and_checkout_git_assignment(request.clone()),
            )
            .await
        }
        _ => unreachable!("not a checkout classification"),
    };
    assert_git_interrupted(interrupted, classification);
    assert_git_atomic_effect(
        classification,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    let retry = match classification {
        MutationClassification::GitCheckoutAssignment => {
            store.checkout_git_assignment(request).await
        }
        MutationClassification::GitRegisterAndCheckoutAssignment => {
            store.register_and_checkout_git_assignment(request).await
        }
        _ => unreachable!("not a checkout classification"),
    };
    if point == InterruptionPoint::BeforeCommit {
        retry.expect("checkout retry");
    } else {
        assert!(
            retry.is_err(),
            "a durable reservation is not acquired twice"
        );
    }
    let committed = git_projection_bytes(&store).await;
    assert_ne!(committed, before);
    store.validate_git_event_replay().await.expect("Git replay");
    state_preserving_retry_replay(point)
}

async fn prove_release(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    let repository = TestRepository::with_base();
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request(
            &workspace_id,
            repository.canonical_path(),
            "T01",
        ))
        .await
        .expect("checkout");
    let release = match classification {
        MutationClassification::GitReleaseCompletion => ReservationRelease::Completion,
        MutationClassification::GitReleaseCheckIn => ReservationRelease::CheckIn,
        MutationClassification::GitReleasePlanningRevision => ReservationRelease::PlanningRevision,
        MutationClassification::GitReleaseCoordinatorRecovery => {
            ReservationRelease::CoordinatorRecovery
        }
        _ => unreachable!("not a reservation release"),
    };
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            classification,
            point,
            store.release_git_reservation(assignment.assignment_id(), release),
        )
        .await,
        classification,
    );
    assert_git_atomic_effect(
        classification,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .release_git_reservation(assignment.assignment_id(), release)
        .await
        .expect("release retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn prove_record_submission(point: InterruptionPoint) -> ReplayEquivalence {
    let repository = TestRepository::with_base();
    let (store, workspace_id) = registered_store(&repository).await;
    let request = checkout_request(&workspace_id, repository.canonical_path(), "T01");
    let assignment_id = request.assignment_id.clone();
    store
        .checkout_git_assignment(request)
        .await
        .expect("checkout");
    repository.write("owned.txt", "interruption submission\n");
    repository.commit_all("interruption submission");
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::GitRecordSubmission,
            point,
            store.submit_git_assignment(&assignment_id, None),
        )
        .await,
        MutationClassification::GitRecordSubmission,
    );
    assert_git_atomic_effect(
        MutationClassification::GitRecordSubmission,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .submit_git_assignment(&assignment_id, None)
        .await
        .expect("submission retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn generated_operation_fixture() -> (
    TestRepository,
    CoordinationStore,
    WorkspaceId,
    super::git_store::CheckedOutGitAssignment,
) {
    let repository = generated_repository();
    let (store, workspace_id) = registered_store(&repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["plans/P02-generated"],
            ActionKind::Generate,
        ))
        .await
        .expect("generated checkout");
    (repository, store, workspace_id, assignment)
}

async fn prove_prepare_generated(point: InterruptionPoint) -> ReplayEquivalence {
    let (_repository, store, _workspace_id, assignment) = generated_operation_fixture().await;
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::GitPrepareGeneratedOperation,
            point,
            store.prepare_generated_operation(
                assignment.assignment_id(),
                &generated_candidate("interruption prepare\n"),
            ),
        )
        .await,
        MutationClassification::GitPrepareGeneratedOperation,
    );
    assert_git_atomic_effect(
        MutationClassification::GitPrepareGeneratedOperation,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("interruption prepare\n"),
        )
        .await
        .expect("generated-prepare retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn prove_advance_generated(point: InterruptionPoint) -> ReplayEquivalence {
    let (repository, store, _workspace_id, assignment) = generated_operation_fixture().await;
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("interruption advance\n"),
        )
        .await
        .expect("prepare generated");
    let before = git_projection_bytes(&store).await;
    let head_before = repository.head();
    assert_git_interrupted(
        with_interruption(
            MutationClassification::GitAdvanceGeneratedOperation,
            point,
            store.advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue),
        )
        .await,
        MutationClassification::GitAdvanceGeneratedOperation,
    );
    assert_git_atomic_effect(
        MutationClassification::GitAdvanceGeneratedOperation,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    let committed_head = repository.head();
    assert_ne!(
        committed_head, head_before,
        "the owning operation reached its Git effect"
    );
    store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect("generated advance recovery");
    assert_eq!(
        repository.head(),
        committed_head,
        "recovery must not duplicate Git commit"
    );
    store.validate_git_event_replay().await.expect("Git replay");
    ReplayEquivalence::RecoveryCompletesExternalEffect
}

async fn prove_record_reconciled_generated(point: InterruptionPoint) -> ReplayEquivalence {
    let (repository, store, _workspace_id, assignment) = generated_operation_fixture().await;
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("interruption reconcile\n"),
        )
        .await
        .expect("prepare generated");
    assert!(matches!(
        store
            .advance_generated_operation(
                prepared.id(),
                GeneratedOperationStop::AfterGitCommitBeforeJournal,
            )
            .await,
        Err(GitOperationError::InterruptedAfterGitCommit)
    ));
    let committed_head = repository.head();
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::GitRecordReconciledGeneratedOperation,
            point,
            store.reconcile_generated_operation(prepared.id()),
        )
        .await,
        MutationClassification::GitRecordReconciledGeneratedOperation,
    );
    let interrupted = git_projection_bytes(&store).await;
    match point {
        InterruptionPoint::BeforeCommit => {
            assert_ne!(
                interrupted, before,
                "advance journal is durably reconciled first"
            );
        }
        InterruptionPoint::AfterCommitBeforeAcknowledge => assert_ne!(interrupted, before),
    }
    store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect("record-reconciled retry");
    assert_eq!(repository.head(), committed_head);
    store.validate_git_event_replay().await.expect("Git replay");
    ReplayEquivalence::RecoveryCompletesExternalEffect
}

async fn prove_cancel_generated(point: InterruptionPoint) -> ReplayEquivalence {
    let (_repository, store, _workspace_id, assignment) = generated_operation_fixture().await;
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("interruption cancel\n"),
        )
        .await
        .expect("prepare generated");
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::GitCancelGeneratedOperation,
            point,
            store.cancel_generated_operation(prepared.id()),
        )
        .await,
        MutationClassification::GitCancelGeneratedOperation,
    );
    assert_git_atomic_effect(
        MutationClassification::GitCancelGeneratedOperation,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .cancel_generated_operation(prepared.id())
        .await
        .expect("generated-cancel retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

fn publication_target(classification: MutationClassification) -> PublicationTarget {
    match classification {
        MutationClassification::PublicationPreparePush => PublicationTarget::push(
            RemoteName::new("publish").expect("remote"),
            "refs/heads/main",
        )
        .expect("push target"),
        MutationClassification::PublicationPrepareFsck => PublicationTarget::Fsck,
        _ => unreachable!("not a publication-prepare classification"),
    }
}

async fn publication_fixture(
    target: PublicationTarget,
) -> (
    TestRepository,
    CoordinationStore,
    super::git_store::CheckedOutGitAssignment,
    super::git_publication::PreparedPublication,
) {
    let mut repository = TestRepository::with_base();
    if matches!(target, PublicationTarget::Push { .. }) {
        repository.add_bare_remote("publish");
    }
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
            digest('a'),
            target,
        )
        .await
        .expect("prepare publication");
    (repository, store, assignment, prepared)
}

async fn publication_state(
    store: &CoordinationStore,
    operation_id: &super::domain::GitOperationId,
) -> String {
    let connection = store
        .database
        .connect()
        .expect("publication state connection");
    let mut rows = connection
        .sql_query(
            "SELECT state FROM coordination_git_operations WHERE operation_id = ?",
            vec![turso::Value::Text(operation_id.to_string())],
        )
        .await
        .expect("publication state query");
    rows.next()
        .await
        .expect("publication state row")
        .expect("publication operation")
        .get::<String>(0)
        .expect("publication state")
}

async fn publication_states(
    store: &CoordinationStore,
    operation_id: &super::domain::GitOperationId,
) -> (String, String) {
    let connection = store
        .database
        .connect()
        .expect("publication state connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state, attestation.state
             FROM coordination_git_operations operation
             JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
             WHERE operation.operation_id = ?",
            vec![turso::Value::Text(operation_id.to_string())],
        )
        .await
        .expect("publication states query");
    let row = rows
        .next()
        .await
        .expect("publication states row")
        .expect("publication operation and attestation");
    (
        row.get::<String>(0).expect("operation state"),
        row.get::<String>(1).expect("attestation state"),
    )
}

async fn prove_prepare_publication(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    let mut repository = TestRepository::with_base();
    let target = publication_target(classification);
    if matches!(target, PublicationTarget::Push { .. }) {
        repository.add_bare_remote("publish");
    }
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
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            classification,
            point,
            store.prepare_publication_operation(
                assignment.assignment_id(),
                &path("P02"),
                digest('a'),
                target.clone(),
            ),
        )
        .await,
        classification,
    );
    assert_git_atomic_effect(
        classification,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            digest('a'),
            target,
        )
        .await
        .expect("publication-prepare retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn prove_register_attestation(point: InterruptionPoint) -> ReplayEquivalence {
    let (_repository, store, _assignment, prepared) =
        publication_fixture(PublicationTarget::Fsck).await;
    let attestation = prepared
        .attest("interruption-register-proof")
        .expect("attestation");
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::PublicationRegisterAttestation,
            point,
            store.register_publication_attestation(prepared.operation_id(), &attestation),
        )
        .await,
        MutationClassification::PublicationRegisterAttestation,
    );
    assert_git_atomic_effect(
        MutationClassification::PublicationRegisterAttestation,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("attestation-register retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn registered_attestation_fixture() -> (
    TestRepository,
    CoordinationStore,
    super::git_publication::PreparedPublication,
    super::git_publication::PublicationAttestation,
) {
    let (repository, store, _assignment, prepared) =
        publication_fixture(PublicationTarget::Fsck).await;
    let attestation = prepared
        .attest("interruption-registered-proof")
        .expect("attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register attestation");
    (repository, store, prepared, attestation)
}

async fn prove_cancel_attestation(point: InterruptionPoint) -> ReplayEquivalence {
    let (_repository, store, prepared, _attestation) = registered_attestation_fixture().await;
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::PublicationCancelAttestation,
            point,
            store.cancel_publication_attestation(prepared.operation_id()),
        )
        .await,
        MutationClassification::PublicationCancelAttestation,
    );
    assert_git_atomic_effect(
        MutationClassification::PublicationCancelAttestation,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .cancel_publication_attestation(prepared.operation_id())
        .await
        .expect("attestation-cancel retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn prove_supersede_attestations(point: InterruptionPoint) -> ReplayEquivalence {
    let (_repository, store, _prepared, _attestation) = registered_attestation_fixture().await;
    let before = git_projection_bytes(&store).await;
    assert_git_interrupted(
        with_interruption(
            MutationClassification::PublicationSupersedeAttestations,
            point,
            store.supersede_publication_attestations(&path("P02")),
        )
        .await,
        MutationClassification::PublicationSupersedeAttestations,
    );
    assert_git_atomic_effect(
        MutationClassification::PublicationSupersedeAttestations,
        point,
        &before,
        &git_projection_bytes(&store).await,
    );
    store
        .supersede_publication_attestations(&path("P02"))
        .await
        .expect("attestation-supersede retry");
    assert_ne!(git_projection_bytes(&store).await, before);
    store.validate_git_event_replay().await.expect("Git replay");
    exact_retry_replay(point)
}

async fn prove_publication_execution(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    let (_repository, store, prepared, attestation) = registered_attestation_fixture().await;
    assert_git_interrupted(
        with_interruption(
            classification,
            point,
            store.execute_publication(prepared.operation_id(), Some(&attestation)),
        )
        .await,
        classification,
    );
    let interrupted_states = publication_states(&store, prepared.operation_id()).await;
    let (expected_states, observed_replay) = match (classification, point) {
        (MutationClassification::PublicationBeginAttempt, InterruptionPoint::BeforeCommit) => (
            ("prepared", "available"),
            ReplayEquivalence::NoEffectThenSingleCommit,
        ),
        (
            MutationClassification::PublicationBeginAttempt,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
        ) => (
            ("prepared", "consuming"),
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::PublicationMarkExternalApplied,
            InterruptionPoint::BeforeCommit,
        ) => (
            ("prepared", "consuming"),
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::PublicationMarkExternalApplied,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
        ) => (
            ("external_applied", "consuming"),
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (MutationClassification::PublicationRecord, InterruptionPoint::BeforeCommit) => (
            ("external_applied", "consuming"),
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        (
            MutationClassification::PublicationRecord,
            InterruptionPoint::AfterCommitBeforeAcknowledge,
        ) => (
            ("recorded", "consumed"),
            ReplayEquivalence::RecoveryCompletesExternalEffect,
        ),
        _ => unreachable!("not a successful publication execution classification"),
    };
    assert_eq!(
        interrupted_states,
        (expected_states.0.to_owned(), expected_states.1.to_owned()),
        "{classification:?}"
    );
    store
        .reconcile_publication_operation(prepared.operation_id())
        .await
        .expect("publication recovery");
    assert_eq!(
        publication_state(&store, prepared.operation_id()).await,
        "recorded"
    );
    store
        .reconcile_publication_operation(prepared.operation_id())
        .await
        .expect("idempotent publication recovery");
    store.validate_git_event_replay().await.expect("Git replay");
    observed_replay
}

async fn prove_known_no_mutation(point: InterruptionPoint) -> ReplayEquivalence {
    let mut repository = TestRepository::with_base();
    let base = repository.head();
    repository.add_bare_remote("publish");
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
        .expect("publication checkout");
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
        .expect("prepare publication");
    let attestation = prepared
        .attest("interruption-no-mutation-proof")
        .expect("attestation");
    store
        .register_publication_attestation(prepared.operation_id(), &attestation)
        .await
        .expect("register attestation");
    assert_git_interrupted(
        with_interruption(
            MutationClassification::PublicationMarkKnownNoMutation,
            point,
            store.execute_publication(prepared.operation_id(), Some(&attestation)),
        )
        .await,
        MutationClassification::PublicationMarkKnownNoMutation,
    );
    assert_eq!(
        publication_state(&store, prepared.operation_id()).await,
        if point == InterruptionPoint::BeforeCommit {
            "prepared"
        } else {
            "failed_no_mutation"
        }
    );
    assert!(matches!(
        store
            .execute_publication(prepared.operation_id(), Some(&attestation))
            .await,
        Err(PublicationError::GitFailed(_))
    ));
    assert_eq!(
        publication_state(&store, prepared.operation_id()).await,
        "failed_no_mutation"
    );
    assert_eq!(
        repository.head(),
        base,
        "a rejected push does not mutate local Git"
    );
    store.validate_git_event_replay().await.expect("Git replay");
    ReplayEquivalence::RetryConfirmsKnownNoMutation
}

pub(super) async fn prove_git_interruption(
    classification: MutationClassification,
    point: InterruptionPoint,
) -> ReplayEquivalence {
    match classification {
        MutationClassification::GitRegisterWorktree => prove_register_git_worktree(point).await,
        MutationClassification::GitCheckoutAssignment
        | MutationClassification::GitRegisterAndCheckoutAssignment => {
            prove_checkout(classification, point).await
        }
        MutationClassification::GitReleaseCompletion
        | MutationClassification::GitReleaseCheckIn
        | MutationClassification::GitReleasePlanningRevision
        | MutationClassification::GitReleaseCoordinatorRecovery => {
            prove_release(classification, point).await
        }
        MutationClassification::GitRecordSubmission => prove_record_submission(point).await,
        MutationClassification::GitPrepareGeneratedOperation => {
            prove_prepare_generated(point).await
        }
        MutationClassification::GitAdvanceGeneratedOperation => {
            prove_advance_generated(point).await
        }
        MutationClassification::GitRecordReconciledGeneratedOperation => {
            prove_record_reconciled_generated(point).await
        }
        MutationClassification::GitCancelGeneratedOperation => prove_cancel_generated(point).await,
        MutationClassification::PublicationPreparePush
        | MutationClassification::PublicationPrepareFsck => {
            prove_prepare_publication(classification, point).await
        }
        MutationClassification::PublicationRegisterAttestation => {
            prove_register_attestation(point).await
        }
        MutationClassification::PublicationCancelAttestation => {
            prove_cancel_attestation(point).await
        }
        MutationClassification::PublicationSupersedeAttestations => {
            prove_supersede_attestations(point).await
        }
        MutationClassification::PublicationBeginAttempt
        | MutationClassification::PublicationMarkExternalApplied
        | MutationClassification::PublicationRecord => {
            prove_publication_execution(classification, point).await
        }
        MutationClassification::PublicationMarkKnownNoMutation => {
            prove_known_no_mutation(point).await
        }
        MutationClassification::InitializeSchema
        | MutationClassification::CreateHierarchy
        | MutationClassification::CoordinationCreate
        | MutationClassification::CoordinationEditDocument
        | MutationClassification::CoordinationPublishRevision
        | MutationClassification::CoordinationPublishSnapshot
        | MutationClassification::CoordinationRecordFinding
        | MutationClassification::CoordinationBootstrapImport
        | MutationClassification::RebuildProjections
        | MutationClassification::LifecycleProjectStarted
        | MutationClassification::LifecycleAssignmentCheckedOut
        | MutationClassification::LifecycleAssignmentTransitioned
        | MutationClassification::LifecyclePlanningSnapshotProposed
        | MutationClassification::LifecyclePlanningSnapshotReturned
        | MutationClassification::LifecyclePlanningSnapshotAccepted
        | MutationClassification::LifecycleReturnedRetried
        | MutationClassification::LifecycleTransitioned
        | MutationClassification::LifecycleDependenciesEdited
        | MutationClassification::LifecycleAcceptedReopened
        | MutationClassification::LifecycleFindingResolved
        | MutationClassification::LifecycleVerificationRecorded
        | MutationClassification::LifecyclePurgeWorkspace => unreachable!("not Git-owned"),
    }
}

fn generated_repository() -> TestRepository {
    let repository = TestRepository::new();
    repository.write("plans/P02-generated/P02-generated-directive.md", "old\n");
    repository.write("plans/P02-generated/manifest.json", "{}");
    repository.commit_all("base generated plans");
    repository
}

fn generated_candidate(contents: &str) -> super::renderer::GeneratedProjectCandidate {
    test_candidate(
        "plans/P02-generated",
        vec![
            (
                "plans/P02-generated/P02-generated-directive.md".to_owned(),
                contents.as_bytes().to_vec(),
            ),
            (
                "plans/P02-generated/manifest.json".to_owned(),
                b"{\"generated\":true}".to_vec(),
            ),
        ],
    )
}

async fn registered_store(repository: &TestRepository) -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory().await.expect("store");
    let workspace_id = register_repository(&store, repository).await;
    (store, workspace_id)
}

async fn register_repository(
    store: &CoordinationStore,
    repository: &TestRepository,
) -> WorkspaceId {
    let workspace_id = canonical_projects(
        store,
        repository
            .canonical_path()
            .to_str()
            .expect("UTF-8 repository"),
        &["Reserved project", "Git project"],
    )
    .await;
    store
        .register_git_worktree(&workspace_id, &path("P02"), repository.canonical_path())
        .await
        .expect("register main worktree");
    workspace_id
}

fn checkout_request(
    workspace_id: &WorkspaceId,
    worktree_root: PathBuf,
    task: &str,
) -> GitCheckoutRequest {
    checkout_request_with_paths(
        workspace_id,
        worktree_root,
        task,
        &["owned.txt"],
        ActionKind::Implement,
    )
}

fn checkout_request_with_paths(
    workspace_id: &WorkspaceId,
    worktree_root: PathBuf,
    task: &str,
    paths: &[&str],
    action: ActionKind,
) -> GitCheckoutRequest {
    GitCheckoutRequest {
        assignment_id: AssignmentId::generate(),
        workspace_id: workspace_id.clone(),
        project_path: path("P02"),
        target_path: path(&format!("P02/I01/S01/C01/{task}")),
        generation: 1,
        role: CoordinationRole::Worker,
        action,
        context_digest: ContextDigest::parse(format!("sha256:{}", "d".repeat(64)))
            .expect("context digest"),
        planning_snapshot_id: PlanningSnapshotId::generate(),
        worktree_root,
        check_policy_digest: digest('e'),
        authorized_write_set: write_set(paths),
    }
}

fn path(value: &str) -> HierarchyPath {
    HierarchyPath::parse(value).expect("hierarchy path")
}

async fn capture(
    repository: &TestRepository,
    paths: &[&str],
) -> super::git_span::AssignmentGitBasis {
    capture_basis(repository.canonical_path(), digest('b'), write_set(paths))
        .await
        .expect("assignment basis")
}

fn write_set(paths: &[&str]) -> AuthorizedWriteSet {
    AuthorizedWriteSet::new(
        paths
            .iter()
            .map(|path| RepositoryRelativePath::normalize((*path).to_owned()).expect("write path")),
    )
    .expect("write set")
}

fn digest(character: char) -> ContentDigest {
    ContentDigest::parse(format!("sha256:{}", character.to_string().repeat(64)))
        .expect("test digest")
}

struct TestRepository {
    root: PathBuf,
    linked: Vec<PathBuf>,
}

impl TestRepository {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("surgeist-agent-t05-{}", Uuid::now_v7()));
        fs::create_dir(&root).expect("create repository");
        git(&root, &["init", "--initial-branch=main"]);
        git(&root, &["config", "user.name", "T05 Test"]);
        git(&root, &["config", "user.email", "t05@example.invalid"]);
        Self {
            root,
            linked: Vec::new(),
        }
    }

    fn with_base() -> Self {
        let repository = Self::new();
        repository.write("owned.txt", "base\n");
        repository.commit_all("base");
        repository
    }

    fn independent_clone(source: &Self) -> Self {
        let root =
            std::env::temp_dir().join(format!("surgeist-agent-t05-clone-{}", Uuid::now_v7()));
        let output = Command::new("git")
            .args([
                "clone",
                "--no-hardlinks",
                source.path().to_str().expect("UTF-8 source repository"),
                root.to_str().expect("UTF-8 clone repository"),
            ])
            .output()
            .expect("start git clone");
        assert!(
            output.status.success(),
            "git clone failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let repository = Self {
            root,
            linked: Vec::new(),
        };
        repository.git(&["config", "user.name", "T05 Test"]);
        repository.git(&["config", "user.email", "t05@example.invalid"]);
        repository
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn canonical_path(&self) -> PathBuf {
        self.root.canonicalize().expect("canonical repository")
    }

    fn add_worktree(&mut self) -> PathBuf {
        let linked = self.root.with_file_name(format!(
            "{}-linked-{}",
            self.root
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .expect("repository name"),
            Uuid::now_v7()
        ));
        let linked_text = linked.to_str().expect("UTF-8 linked path");
        self.git(&["worktree", "add", "-b", "worker-two", linked_text]);
        self.linked.push(linked.clone());
        linked
    }

    fn add_bare_remote(&mut self, name: &str) -> PathBuf {
        let bare = self.root.with_file_name(format!(
            "{}-bare-{}",
            self.root
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .expect("repository name"),
            Uuid::now_v7()
        ));
        fs::create_dir(&bare).expect("bare directory");
        git(&bare, &["init", "--bare"]);
        self.git(&[
            "remote",
            "add",
            name,
            bare.to_str().expect("UTF-8 bare repository"),
        ]);
        self.linked.push(bare.clone());
        bare
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, contents).expect("write fixture");
    }

    fn commit_all(&self, message: &str) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "-m", message]);
        self.head()
    }

    fn commit_paths(&self, message: &str, paths: &[&str]) -> String {
        let mut add = vec!["add", "--"];
        add.extend_from_slice(paths);
        self.git(&add);
        self.git(&["commit", "-m", message]);
        self.head()
    }

    fn head(&self) -> String {
        git_output(&self.root, &["rev-parse", "HEAD"])
    }

    fn git(&self, arguments: &[&str]) {
        git(&self.root, arguments);
    }
}

impl Drop for TestRepository {
    fn drop(&mut self) {
        for linked in &self.linked {
            let _ = fs::remove_dir_all(linked);
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(root: &Path, arguments: &[&str]) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run canonical Git");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn git_output(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run canonical Git");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("Git UTF-8")
        .trim()
        .to_owned()
}

fn ref_exists(repository: &Path, reference: &str) -> bool {
    Command::new("git")
        .args(["show-ref", "--verify", "--quiet", reference])
        .current_dir(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("check Git ref")
        .success()
}
