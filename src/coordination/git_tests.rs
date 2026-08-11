use super::transaction_boundary::StoreSql as _;

use std::{
    fs,
    future::Future,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use uuid::Uuid;

use super::{
    bootstrap_tests::canonical_projects,
    domain::{
        ActionKind, AssignmentId, ContentDigest, ContextDigest, CoordinationRole,
        PlanningSnapshotId, RepositoryRelativePath, WorkspaceId,
    },
    git_adapter::inspect_worktree,
    git_generated_operation_tests::{generated_candidate, generated_repository},
    git_operation::{GeneratedOperationStop, GitOperationError},
    git_publication::{PublicationError, PublicationTarget},
    git_span::{
        AuthorizedWriteSet, GitPathChangeKind, SpanError, capture_basis,
        derive_stable_submission_span_with_probe, derive_submission_span,
    },
    git_store::{GitCheckoutRequest, GitStoreError, ReservationRelease},
    mcp::{CoordinationService, CoordinationServiceConfig},
    path::HierarchyPath,
    role::{
        DashboardInfo, GitCommitView, GitEvidenceAggregation, GitEvidenceRequest,
        GitEvidenceSetView, GitPathChangeView, GitSpanView, RepositoryBasisView,
    },
    store::{
        CoordinationStore, RepositoryMutationAdmissionRegistry,
        RetainedRepositoryMutationDiagnostic,
    },
};

const REPOSITORY_MUTATION_DEADLINE: Duration = Duration::from_secs(5);

#[test]
fn git_evidence_requires_one_aggregation() {
    assert!(
        serde_json::from_value::<GitEvidenceRequest>(serde_json::json!({
            "path": "P02/I01/S01/C01/T01"
        }))
        .is_err(),
        "an omitted aggregation must not select both views"
    );
    for aggregation in ["direct", "recursive"] {
        let _request = serde_json::from_value::<GitEvidenceRequest>(serde_json::json!({
            "path": "P02/I01/S01/C01/T01",
            "aggregation": aggregation
        }))
        .expect("one closed aggregation");
    }
}

#[test]
fn git_evidence_pages_only_between_complete_commits() {
    let basis = RepositoryBasisView {
        repository_root: "/repo/.git".into(),
        worktree_root: "/repo".into(),
        branch: "refs/heads/main".into(),
        base_commit: "1".repeat(40),
        base_tree: "2".repeat(40),
        status_digest: format!("sha256:{}", "3".repeat(64)),
        authorized_write_paths: vec!["src".into()],
    };
    let first_commit_id = "4".repeat(40);
    let second_commit_id = "7".repeat(40);
    let evidence = GitEvidenceSetView {
        aggregation: GitEvidenceAggregation::Direct,
        spans: vec![GitSpanView {
            path: "P02/I01/S01/C01/T01".into(),
            repository_basis: basis,
            head_commit: second_commit_id.clone(),
            commit_ids: vec![first_commit_id.clone(), second_commit_id.clone()],
        }],
        commits: vec![
            GitCommitView {
                commit_id: first_commit_id.clone(),
                tree_id: "5".repeat(40),
                parents: vec!["1".repeat(40)],
                subject: "subject\né".into(),
                changes: vec![
                    GitPathChangeView {
                        kind: GitPathChangeKind::Modified,
                        path: "src/line\nbreak.rs".into(),
                    },
                    GitPathChangeView {
                        kind: GitPathChangeKind::Added,
                        path: "src/unicode-é.rs".into(),
                    },
                ],
            },
            GitCommitView {
                commit_id: second_commit_id.clone(),
                tree_id: "8".repeat(40),
                parents: vec![first_commit_id.clone()],
                subject: "second".into(),
                changes: vec![GitPathChangeView {
                    kind: GitPathChangeKind::Deleted,
                    path: "src/old.rs".into(),
                }],
            },
        ],
    };
    let request = GitEvidenceRequest {
        path: "P02/I01/S01/C01/T01".into(),
        aggregation: GitEvidenceAggregation::Direct,
        limit: Some(1),
        continuation: None,
    };
    let snapshot =
        ContentDigest::parse(format!("sha256:{}", "6".repeat(64))).expect("snapshot digest");

    let span_ids = ["019ff278-4ca7-7883-8adf-bec449a48e1b".into()];
    let first = super::command_boundary::render_git_evidence_page(
        &request, &evidence, &span_ids, &snapshot, 0, 1,
    )
    .expect("first complete commit page");
    assert!(first.contains(&format!(
        "{} \"subject\\n\\u00E9\"\nM \"src/line\\nbreak.rs\"\nA \"src/unicode-\\u00E9.rs\"\n",
        first_commit_id
    )));
    assert_eq!(
        first.matches(&second_commit_id).count(),
        1,
        "the second commit may appear only as the captured span head"
    );
    assert_eq!(first.matches("--next git_evidence ").count(), 1);
    assert!(first.is_ascii(), "rendered evidence is line-safe ASCII");

    let continuation = first
        .lines()
        .find_map(|line| line.strip_prefix("--next git_evidence "))
        .expect("first page continuation");
    let next_request: GitEvidenceRequest =
        serde_json::from_str(continuation).expect("canonical continuation request");
    assert_eq!(
        next_request
            .continuation
            .as_ref()
            .expect("continuation state")
            .next_commit_index,
        1
    );
    let second = super::command_boundary::render_git_evidence_page(
        &next_request,
        &evidence,
        &span_ids,
        &snapshot,
        1,
        1,
    )
    .expect("second complete commit page");
    assert!(second.contains(&format!(
        "{} \"second\"\nD \"src/old.rs\"\n",
        second_commit_id
    )));
    assert!(!second.contains(&first_commit_id));
    assert!(!second.contains("--next git_evidence "));
}

#[tokio::test]
async fn runtime_family_rejects_every_mutation_after_fail_closed_admission() {
    let repository = generated_repository();
    let family = Arc::new(RepositoryMutationAdmissionRegistry::new());
    let store = CoordinationStore::open_memory_in_family(Arc::clone(&family))
        .await
        .expect("direct store in explicit repository-mutation family");
    let service = CoordinationService::from_store(
        store.clone(),
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("service from direct store");
    assert!(Arc::ptr_eq(&family, store.repository_mutation_registry()));
    assert!(Arc::ptr_eq(
        store.repository_mutation_registry(),
        service.repository_mutation_registry()
    ));

    let workspace_id = register_repository(&store, &repository).await;
    let assignment = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
            repository.canonical_path(),
            "T05",
            &["plans/P02-generated"],
            ActionKind::Generate,
        ))
        .await
        .expect("generated assignment checkout");
    let publication_snapshot = digest('9');
    let publication_target = PublicationTarget::Fsck;
    let publication = store
        .prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            publication_snapshot.clone(),
            publication_target.clone(),
        )
        .await
        .expect("prepared sibling publication operation");
    let publication_attestation = publication
        .attest("runtime-family-publication-proof")
        .expect("publication attestation");
    store
        .register_publication_attestation(publication.operation_id(), &publication_attestation)
        .await
        .expect("registered publication attestation");
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("runtime-family retained candidate\n"),
        )
        .await
        .expect("prepared generated operation");
    let repository_directory = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical Git directory")
        .to_str()
        .expect("UTF-8 Git directory")
        .to_owned();
    let _release = family.release_fail_closed_on_drop(repository_directory.clone());
    let head_before = repository.head();
    let generated_before = generated_operation_state(&store, prepared.id()).await;
    let publication_before = publication_operation_state(&store, publication.operation_id()).await;
    let assignment_spans_before = assignment_span_count(&store, assignment.assignment_id()).await;

    let first = store
        .advance_generated_operation_with_incomplete_cleanup(prepared.id())
        .await
        .expect_err("incomplete cleanup must enter fail-closed admission");
    let GitOperationError::AmbiguousGeneratedCommit(first) = first else {
        panic!("expected generated ambiguity from real mutation path, received {first}");
    };
    let candidate_path = first.candidate_path.clone();
    let backup_path = first.backup_path.clone();
    let candidate_file = candidate_path.join("P02-generated-directive.md");
    let backup_file = backup_path.join("P02-generated-directive.md");
    let candidate_bytes = fs::read(&candidate_file).expect("retained candidate bytes");
    let backup_bytes = fs::read(&backup_file).expect("retained backup bytes");

    let retained = tokio::time::timeout(
        REPOSITORY_MUTATION_DEADLINE,
        store.repository_mutation_guard(&repository_directory),
    )
    .await
    .expect("retained admission query exceeded diagnostic deadline")
    .expect_err("family must retain fail-closed evidence");
    assert!(matches!(
        &retained,
        RetainedRepositoryMutationDiagnostic::GeneratedCommit { .. }
    ));

    let sibling = service.store_for_test();
    assert_generated_admission_rejection(
        "generated prepare",
        sibling.prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("rejected sibling prepare\n"),
        ),
        &retained,
    )
    .await;
    assert_generated_admission_rejection(
        "generated advance",
        sibling.advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue),
        &retained,
    )
    .await;
    assert_generated_admission_rejection(
        "generated spawn-failure advance",
        sibling.advance_generated_operation_with_spawn_failure(prepared.id()),
        &retained,
    )
    .await;
    assert_generated_admission_rejection(
        "generated incomplete-cleanup advance",
        sibling.advance_generated_operation_with_incomplete_cleanup(prepared.id()),
        &retained,
    )
    .await;
    assert_generated_admission_rejection(
        "generated owner-loss advance",
        sibling.advance_generated_operation_with_owner_loss(prepared.id()),
        &retained,
    )
    .await;
    assert_generated_admission_rejection(
        "generated reconcile",
        sibling.reconcile_generated_operation(prepared.id()),
        &retained,
    )
    .await;
    assert_generated_admission_rejection(
        "generated cancel",
        sibling.cancel_generated_operation(prepared.id()),
        &retained,
    )
    .await;
    assert_publication_admission_rejection(
        "publication prepare",
        sibling.prepare_publication_operation(
            assignment.assignment_id(),
            &path("P02"),
            publication_snapshot,
            publication_target,
        ),
        &retained,
    )
    .await;
    assert_publication_admission_rejection(
        "publication advance",
        sibling.execute_publication(publication.operation_id(), Some(&publication_attestation)),
        &retained,
    )
    .await;
    assert_publication_admission_rejection(
        "publication reconcile",
        sibling.reconcile_publication_operation(publication.operation_id()),
        &retained,
    )
    .await;

    let sibling_error = tokio::time::timeout(
        REPOSITORY_MUTATION_DEADLINE,
        sibling.submit_git_assignment(assignment.assignment_id(), None),
    )
    .await
    .expect("assignment-recording mutation waited behind fail-closed admission")
    .expect_err("assignment-recording mutation must be rejected");
    let GitStoreError::ExternalOutcomeUnknown(sibling_diagnostic) = sibling_error else {
        panic!("assignment recording mapped retained evidence incorrectly: {sibling_error}");
    };
    assert_eq!(&*sibling_diagnostic, &retained);

    assert_eq!(
        repository.head(),
        head_before,
        "sibling mutation changed HEAD"
    );
    assert_eq!(
        generated_operation_state(&store, prepared.id()).await,
        generated_before,
        "sibling mutation changed generated durable or journal state"
    );
    assert_eq!(
        publication_operation_state(&store, publication.operation_id()).await,
        publication_before,
        "sibling mutation changed publication or attestation state"
    );
    assert_eq!(
        assignment_span_count(&store, assignment.assignment_id()).await,
        assignment_spans_before,
        "sibling mutation recorded an assignment span"
    );
    assert_eq!(
        fs::read(&candidate_file).expect("candidate after sibling rejection"),
        candidate_bytes,
        "sibling mutation changed retained candidate"
    );
    assert_eq!(
        fs::read(&backup_file).expect("backup after sibling rejection"),
        backup_bytes,
        "sibling mutation changed retained backup"
    );
}

async fn assert_generated_admission_rejection<T>(
    operation: &str,
    future: impl Future<Output = Result<T, GitOperationError>>,
    retained: &RetainedRepositoryMutationDiagnostic,
) {
    let error = tokio::time::timeout(REPOSITORY_MUTATION_DEADLINE, future)
        .await
        .unwrap_or_else(|_| panic!("{operation} exceeded its fail-closed diagnostic deadline"));
    let error = match error {
        Ok(_) => panic!("{operation} unexpectedly acquired fail-closed admission"),
        Err(error) => error,
    };
    let GitOperationError::AmbiguousGeneratedCommit(ambiguity) = error else {
        panic!("{operation} mapped retained evidence incorrectly: {error}");
    };
    let RetainedRepositoryMutationDiagnostic::GeneratedCommit {
        cleanup_disposition,
        expected_parent,
        observed_head,
        candidate_path,
        backup_path,
        reason,
    } = retained
    else {
        panic!("generated rejection fixture retained non-generated evidence");
    };
    assert_eq!(ambiguity.cleanup_disposition, Some(*cleanup_disposition));
    assert_eq!(&ambiguity.expected_parent, expected_parent);
    assert_eq!(&ambiguity.observed_head, observed_head);
    assert_eq!(&ambiguity.candidate_path, candidate_path);
    assert_eq!(&ambiguity.backup_path, backup_path);
    assert_eq!(&ambiguity.reason, reason);
}

async fn assert_publication_admission_rejection<T>(
    operation: &str,
    future: impl Future<Output = Result<T, PublicationError>>,
    retained: &RetainedRepositoryMutationDiagnostic,
) {
    let error = tokio::time::timeout(REPOSITORY_MUTATION_DEADLINE, future)
        .await
        .unwrap_or_else(|_| panic!("{operation} exceeded its fail-closed diagnostic deadline"));
    let error = match error {
        Ok(_) => panic!("{operation} unexpectedly acquired fail-closed admission"),
        Err(error) => error,
    };
    let PublicationError::ExternalOutcomeUnknown(unknown) = error else {
        panic!("{operation} mapped retained evidence incorrectly: {error}");
    };
    assert_eq!(unknown.retained_diagnostic(), Some(retained));
}

async fn generated_operation_state(
    store: &CoordinationStore,
    operation_id: &super::domain::GitOperationId,
) -> (String, i64) {
    let connection = store.database.connect().expect("event-count connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state,
                    (SELECT COUNT(*) FROM coordination_git_events event
                     WHERE event.operation_id = operation.operation_id)
             FROM coordination_git_operations operation WHERE operation.operation_id = ?",
            vec![turso::Value::Text(operation_id.to_string())],
        )
        .await
        .expect("event-count query");
    let row = rows
        .next()
        .await
        .expect("event-count row read")
        .expect("event-count row");
    (
        row.get::<String>(0).expect("generated operation state"),
        row.get::<i64>(1).expect("generated event count"),
    )
}

async fn publication_operation_state(
    store: &CoordinationStore,
    operation_id: &super::domain::GitOperationId,
) -> (String, String, i64) {
    let connection = store
        .database
        .connect()
        .expect("publication-state connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state, attestation.state,
                    (SELECT COUNT(*) FROM coordination_git_events event
                     WHERE event.operation_id = operation.operation_id)
             FROM coordination_git_operations operation
             JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
             WHERE operation.operation_id = ?",
            vec![turso::Value::Text(operation_id.to_string())],
        )
        .await
        .expect("publication-state query");
    let row = rows
        .next()
        .await
        .expect("publication-state row read")
        .expect("publication-state row");
    (
        row.get::<String>(0).expect("publication operation state"),
        row.get::<String>(1).expect("publication attestation state"),
        row.get::<i64>(2).expect("publication event count"),
    )
}

async fn assignment_span_count(store: &CoordinationStore, assignment_id: &AssignmentId) -> i64 {
    let connection = store
        .database
        .connect()
        .expect("assignment-span connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_git_spans WHERE assignment_id = ?",
            vec![turso::Value::Text(assignment_id.to_string())],
        )
        .await
        .expect("assignment-span query");
    rows.next()
        .await
        .expect("assignment-span row read")
        .expect("assignment-span row")
        .get::<i64>(0)
        .expect("assignment-span count")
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
    assert_eq!(span.commits()[0].subject(), "result");
    assert_eq!(
        span.commits()[0]
            .changes()
            .iter()
            .map(|change| (change.kind(), change.path().as_str()))
            .collect::<Vec<_>>(),
        vec![(GitPathChangeKind::Modified, "owned.txt")]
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
async fn reservation_is_atomic_per_worktree_and_distinct_worktrees_remain_concurrent() {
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
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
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

pub(super) async fn registered_store(
    repository: &TestRepository,
) -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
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

pub(super) fn checkout_request_with_paths(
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

pub(super) fn path(value: &str) -> HierarchyPath {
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

pub(super) struct TestRepository {
    root: PathBuf,
    linked: Vec<PathBuf>,
}

impl TestRepository {
    pub(super) fn new() -> Self {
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

    pub(super) fn with_base() -> Self {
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

    pub(super) fn path(&self) -> &Path {
        &self.root
    }

    pub(super) fn canonical_path(&self) -> PathBuf {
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

    pub(super) fn add_bare_remote(&mut self, name: &str) -> PathBuf {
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

    pub(super) fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, contents).expect("write fixture");
    }

    pub(super) fn commit_all(&self, message: &str) -> String {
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

    pub(super) fn head(&self) -> String {
        git_output(&self.root, &["rev-parse", "HEAD"])
    }

    pub(super) fn git(&self, arguments: &[&str]) {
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

pub(super) fn git_output(root: &Path, arguments: &[&str]) -> String {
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

pub(super) fn ref_exists(repository: &Path, reference: &str) -> bool {
    Command::new("git")
        .args(["show-ref", "--verify", "--quiet", reference])
        .current_dir(repository)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("check Git ref")
        .success()
}
