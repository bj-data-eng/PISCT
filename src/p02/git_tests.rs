use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use uuid::Uuid;

use super::{
    domain::{
        ActionKind, AssignmentId, AuthoredCreateWorkspace, AuthoredRegisterProject, CommandId,
        ContentDigest, ContextDigest, CoordinationRole, NormalizedCommand, PlanningSnapshotId,
        RepositoryRelativePath, WorkspaceId,
    },
    git_adapter::inspect_worktree,
    git_operation::{GeneratedOperationStop, GitOperationError},
    git_publication::{PublicationError, PublicationTarget, RemoteName},
    git_span::{AuthorizedWriteSet, SpanError, capture_basis, derive_submission_span},
    git_store::{GitCheckoutRequest, GitStoreError, ReservationRelease},
    path::HierarchyPath,
    renderer::test_candidate,
    store::P02Store,
};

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
async fn reservation_is_atomic_per_worktree_and_distinct_worktrees_remain_concurrent() {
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
    let linked_request = checkout_request(
        &workspace_id,
        linked.canonicalize().expect("canonical linked"),
        "T04",
    );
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
        .submit_git_assignment(&assignment_id)
        .await
        .expect("submission");
    assert_eq!(span.head().as_str(), commit);
    assert_eq!(
        store
            .submit_git_assignment(&assignment_id)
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
        .submit_git_assignment(&main_id)
        .await
        .expect("first attribution");
    assert!(matches!(
        store.submit_git_assignment(&linked_id).await,
        Err(GitStoreError::DuplicateCommitOwnership(_))
    ));
}

#[tokio::test]
async fn generated_plan_operation_reconciles_prepared_and_recorded_boundaries() {
    let repository = generated_repository();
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
    let candidate = generated_candidate("new\n");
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
    assert_eq!(
        git_output(repository.path(), &["diff", "--cached", "--name-only"]),
        "staged.txt"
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
    assert_eq!(
        store
            .reconcile_generated_operation(prepared.id())
            .await
            .expect("recorded reconciliation")
            .commit(),
        recorded.commit()
    );
}

#[tokio::test]
async fn generated_plan_operation_recovers_commit_before_journal_without_duplication() {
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
    assert_stale_and_superseded(&store, &repository, assignment.assignment_id(), snapshot).await;
}

async fn assert_cancelled_and_fsck(
    store: &P02Store,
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
}

async fn assert_stale_and_superseded(
    store: &P02Store,
    repository: &TestRepository,
    assignment_id: &AssignmentId,
    snapshot: ContentDigest,
) {
    let superseded = store
        .prepare_publication_operation(
            assignment_id,
            &path("P02"),
            snapshot.clone(),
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
            snapshot,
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

async fn registered_store(repository: &TestRepository) -> (P02Store, WorkspaceId) {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                title: "Git tests".to_owned(),
                expected_workspace_sequence: 0,
            }
            .normalize()
            .expect("workspace command"),
        ))
        .await
        .expect("workspace");
    store
        .execute(&NormalizedCommand::RegisterProject(
            AuthoredRegisterProject {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                expected_workspace_sequence: 1,
                path: "P02".to_owned(),
                title: "Git project".to_owned(),
                repository_root: repository
                    .canonical_path()
                    .to_str()
                    .expect("UTF-8 repository")
                    .to_owned(),
            }
            .normalize()
            .expect("project command"),
        ))
        .await
        .expect("project");
    store
        .register_git_worktree(&workspace_id, &path("P02"), repository.canonical_path())
        .await
        .expect("register main worktree");
    (store, workspace_id)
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
