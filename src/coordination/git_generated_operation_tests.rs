use std::{fs, path::Path, time::Duration};

use super::transaction_boundary::StoreSql as _;

use super::{
    domain::{ActionKind, ContextDigest},
    git_operation::{
        GeneratedMutationCleanupDisposition, GeneratedOperationStop, GitOperationError,
    },
    git_store::ReservationRelease,
    git_tests::{TestRepository, checkout_request_with_paths, git_output, path, registered_store},
    renderer::test_candidate,
};

const FIXTURE_WATCHDOG: Duration = Duration::from_secs(5);

#[tokio::test]
async fn generated_plan_operation_reconciles_prepared_and_recorded_boundaries() {
    let repository = generated_repository();
    repository.write(
        "plans/P02-generated/tasks/P02-I01-S01-C01-T99-removed.md",
        "remove me\n",
    );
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
    let preview = candidate
        .generation_preview(Some(&repository.path().join("plans/P02-generated")))
        .expect("displayed preview");
    let prepared = store
        .prepare_generated_operation_against_basis(
            assignment.assignment_id(),
            &candidate,
            preview.basis(),
        )
        .await
        .expect("prepare operation");
    assert_eq!(repository.head(), before, "prepare must not mutate Git");
    assert!(prepared.digest().as_str().starts_with("sha256:"));

    let recorded = store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect("reconcile prepared operation");
    assert_ne!(recorded.commit().as_str(), before);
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
    assert!(
        committed_paths.contains("D\tplans/P02-generated/tasks/P02-I01-S01-C01-T99-removed.md")
    );
    assert_eq!(
        store
            .reconcile_generated_operation(prepared.id())
            .await
            .expect("recorded reconciliation")
            .commit(),
        recorded.commit()
    );
    let retried = store
        .prepare_generated_operation_against_basis(
            assignment.assignment_id(),
            &candidate,
            preview.basis(),
        )
        .await
        .expect("lost prepare response retry");
    assert_eq!(retried.id(), prepared.id());
}

#[tokio::test]
async fn generated_apply_rejects_changed_basis_and_unexpected_drift_before_preparing() {
    for unexpected in [false, true] {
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
        let candidate = generated_candidate("replacement\n");
        let preview = candidate
            .generation_preview(Some(&repository.path().join("plans/P02-generated")))
            .expect("displayed preview");
        if unexpected {
            repository.write("plans/P02-generated/notes.txt", "preserve me\n");
        } else {
            repository.write(
                "plans/P02-generated/P02-generated-directive.md",
                "changed after preview\n",
            );
        }
        let before = repository.head();

        let error = store
            .prepare_generated_operation_against_basis(
                assignment.assignment_id(),
                &candidate,
                preview.basis(),
            )
            .await
            .expect_err("changed or unexpected drift must reject apply");
        assert!(
            matches!(
                error,
                GitOperationError::StaleGenerationBasis
                    | GitOperationError::UnexpectedGeneratedDrift(_)
            ),
            "unexpected rejection: {error}"
        );
        assert_eq!(repository.head(), before);
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .sql_query(
                "SELECT COUNT(*) FROM coordination_git_operations WHERE assignment_id = ?",
                vec![turso::Value::Text(assignment.assignment_id().to_string())],
            )
            .await
            .expect("operation count");
        assert_eq!(
            rows.next()
                .await
                .expect("operation count row")
                .expect("operation count")
                .get::<i64>(0)
                .expect("operation count value"),
            0,
            "rejected apply must not prepare a journal operation"
        );
        if unexpected {
            assert_eq!(
                fs::read_to_string(repository.path().join("plans/P02-generated/notes.txt"))
                    .expect("unexpected file"),
                "preserve me\n"
            );
        }
    }
}

#[tokio::test]
async fn legacy_generated_retry_without_persisted_drift_fails_closed_without_mutation() {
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
    let candidate = generated_candidate("replacement\n");
    let preview = candidate
        .generation_preview(Some(&repository.path().join("plans/P02-generated")))
        .expect("displayed preview");
    let prepared = store
        .prepare_generated_operation_against_basis(
            assignment.assignment_id(),
            &candidate,
            preview.basis(),
        )
        .await
        .expect("prepared exact preview");
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT target_json FROM coordination_git_operations WHERE operation_id = ?",
            vec![turso::Value::Text(prepared.id().to_string())],
        )
        .await
        .expect("prepared metadata query");
    let target_json = rows
        .next()
        .await
        .expect("prepared metadata row read")
        .expect("prepared metadata row")
        .get::<String>(0)
        .expect("prepared metadata");
    let mut legacy_metadata =
        serde_json::from_str::<serde_json::Value>(&target_json).expect("prepared metadata JSON");
    assert!(
        legacy_metadata
            .as_object_mut()
            .expect("prepared metadata object")
            .remove("drift")
            .is_some(),
        "fixture must remove persisted ordered drift facts"
    );
    let legacy_json = serde_json::to_string(&legacy_metadata).expect("legacy metadata JSON");
    connection
        .sql_execute(
            "UPDATE coordination_git_operations SET target_json = ? WHERE operation_id = ?",
            vec![
                turso::Value::Text(legacy_json.clone()),
                turso::Value::Text(prepared.id().to_string()),
            ],
        )
        .await
        .expect("write legacy prepared metadata");

    let mut substituted_basis = preview.basis().clone();
    assert!(
        substituted_basis.drift.len() > 1,
        "fixture requires reorderable ordered drift facts"
    );
    substituted_basis.drift.reverse();
    let head_before = repository.head();
    let durable_before = generated_operation_state(&store, prepared.id()).await;

    assert!(matches!(
        store
            .prepare_generated_operation_against_basis(
                assignment.assignment_id(),
                &candidate,
                &substituted_basis,
            )
            .await,
        Err(GitOperationError::StaleGenerationBasis)
    ));
    assert_eq!(repository.head(), head_before, "rejected retry mutated Git");
    assert_eq!(
        generated_operation_state(&store, prepared.id()).await,
        durable_before,
        "rejected retry mutated the prepared operation or journal"
    );
    let mut rows = connection
        .sql_query(
            "SELECT target_json FROM coordination_git_operations WHERE operation_id = ?",
            vec![turso::Value::Text(prepared.id().to_string())],
        )
        .await
        .expect("legacy metadata readback query");
    assert_eq!(
        rows.next()
            .await
            .expect("legacy metadata readback row")
            .expect("legacy metadata readback")
            .get::<String>(0)
            .expect("legacy metadata readback value"),
        legacy_json,
        "rejected retry rewrote legacy metadata"
    );
}

#[tokio::test]
async fn generated_reconciliation_and_commit_recovery_require_exact_persisted_drift_without_mutation()
 {
    for recover_committed_head in [false, true] {
        for remove_drift in [false, true] {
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
            let prepared = store
                .prepare_generated_operation(
                    assignment.assignment_id(),
                    &generated_candidate("exact persisted drift recovery\n"),
                )
                .await
                .expect("prepared operation");
            if recover_committed_head {
                assert!(matches!(
                    store
                        .advance_generated_operation(
                            prepared.id(),
                            GeneratedOperationStop::AfterGitCommitBeforeJournal,
                        )
                        .await,
                    Err(GitOperationError::InterruptedAfterGitCommit)
                ));
            }

            let connection = store.database.connect().expect("metadata connection");
            let mut rows = connection
                .sql_query(
                    "SELECT target_json FROM coordination_git_operations WHERE operation_id = ?",
                    vec![turso::Value::Text(prepared.id().to_string())],
                )
                .await
                .expect("prepared metadata query");
            let target_json = rows
                .next()
                .await
                .expect("prepared metadata row read")
                .expect("prepared metadata row")
                .get::<String>(0)
                .expect("prepared metadata");
            let mut metadata =
                serde_json::from_str::<serde_json::Value>(&target_json).expect("metadata JSON");
            let metadata = metadata.as_object_mut().expect("metadata object");
            if remove_drift {
                assert!(
                    metadata.remove("drift").is_some(),
                    "fixture must remove persisted ordered drift facts"
                );
            } else {
                let drift = metadata
                    .get_mut("drift")
                    .and_then(serde_json::Value::as_array_mut)
                    .expect("persisted ordered drift facts");
                assert!(drift.len() > 1, "fixture requires reorderable drift facts");
                drift.reverse();
            }
            connection
                .sql_execute(
                    "UPDATE coordination_git_operations SET target_json = ? WHERE operation_id = ?",
                    vec![
                        turso::Value::Text(
                            serde_json::to_string(&metadata).expect("altered metadata JSON"),
                        ),
                        turso::Value::Text(prepared.id().to_string()),
                    ],
                )
                .await
                .expect("alter prepared metadata");

            let head_before = repository.head();
            let durable_before = generated_reconciliation_footprint(
                &store,
                prepared.id(),
                assignment.assignment_id(),
            )
            .await;
            assert!(matches!(
                store.reconcile_generated_operation(prepared.id()).await,
                Err(GitOperationError::StaleGenerationBasis)
            ));
            assert_eq!(
                repository.head(),
                head_before,
                "rejected reconciliation changed HEAD"
            );
            assert_eq!(
                generated_reconciliation_footprint(
                    &store,
                    prepared.id(),
                    assignment.assignment_id(),
                )
                .await,
                durable_before,
                "rejected reconciliation changed journal, event, attribution, or result state"
            );
        }
    }
}

#[tokio::test]
async fn generated_apply_revalidates_exact_drift_before_swapping() {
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
    let candidate = generated_candidate("replacement\n");
    let preview = candidate
        .generation_preview(Some(&repository.path().join("plans/P02-generated")))
        .expect("displayed preview");
    let prepared = store
        .prepare_generated_operation_against_basis(
            assignment.assignment_id(),
            &candidate,
            preview.basis(),
        )
        .await
        .expect("prepared exact preview");
    repository.write(
        "plans/P02-generated/P02-generated-directive.md",
        "same path and kind, different bytes\n",
    );
    let before = repository.head();

    assert!(matches!(
        store.reconcile_generated_operation(prepared.id()).await,
        Err(GitOperationError::StaleGenerationBasis)
    ));
    assert_eq!(repository.head(), before);
    assert_eq!(
        fs::read_to_string(
            repository
                .path()
                .join("plans/P02-generated/P02-generated-directive.md")
        )
        .expect("changed generated file"),
        "same path and kind, different bytes\n"
    );
}

#[tokio::test]
async fn oversized_generation_receipt_has_no_store_or_git_effect() {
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
    let candidate = test_candidate(
        "plans/P02-generated",
        (0..9_000)
            .map(|index| {
                (
                    format!(
                        "plans/P02-generated/{index:05}-{}-generated.md",
                        "x".repeat(96)
                    ),
                    b"generated\n".to_vec(),
                )
            })
            .collect(),
    );
    let preview = candidate
        .generation_preview(Some(&repository.path().join("plans/P02-generated")))
        .expect("oversized preview");
    let before_head = repository.head();
    let before_directive = fs::read(
        repository
            .path()
            .join("plans/P02-generated/P02-generated-directive.md"),
    )
    .expect("generated directive");

    let error = super::mcp::preflight_generation_receipt("P02", preview.basis())
        .expect_err("oversized apply receipt");
    let super::mcp::ToolError::Domain(failure) = error else {
        panic!("oversized receipt must be a domain failure");
    };
    assert_eq!(failure.code, "response_too_large");
    assert_eq!(repository.head(), before_head);
    assert_eq!(
        fs::read(
            repository
                .path()
                .join("plans/P02-generated/P02-generated-directive.md")
        )
        .expect("generated directive"),
        before_directive
    );
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_git_operations WHERE assignment_id = ?",
            vec![turso::Value::Text(assignment.assignment_id().to_string())],
        )
        .await
        .expect("operation count");
    assert_eq!(
        rows.next()
            .await
            .expect("operation count row")
            .expect("operation count")
            .get::<i64>(0)
            .expect("operation count value"),
        0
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
async fn restart_recovery_rejects_additional_owned_path_commit_before_checkpoint() {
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
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("persisted restart candidate\n"),
        )
        .await
        .expect("prepared operation");
    let expected_parent = repository.head();

    repository.write(
        "plans/P02-generated/substituted.md",
        "externally substituted owned-path commit\n",
    );
    repository.commit_all("external owned-path substitution");
    repository.write(
        "plans/P02-generated/P02-generated-directive.md",
        "persisted restart candidate\n",
    );
    repository.write("plans/P02-generated/manifest.json", "{\"generated\":true}");
    fs::remove_file(repository.path().join("plans/P02-generated/substituted.md"))
        .expect("remove substituted file from final candidate tree");
    repository.commit_all("chore(plans): generate P02");
    let substituted_head = repository.head();

    let error = store
        .advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue)
        .await
        .expect_err("restart recovery must reject an additional owned-path commit");
    let GitOperationError::AmbiguousGeneratedCommit(ambiguity) = error else {
        panic!("expected typed generated-commit ambiguity, received {error}");
    };

    assert_eq!(ambiguity.expected_parent.as_str(), expected_parent);
    assert_eq!(
        ambiguity
            .observed_head
            .as_ref()
            .expect("observed substituted HEAD")
            .as_str(),
        substituted_head
    );
    assert!(
        ambiguity.reason.contains("commit parents") && ambiguity.reason.contains("expected parent"),
        "unexpected substitution reason: {}",
        ambiguity.reason
    );
    assert_eq!(repository.head(), substituted_head);
    assert_filesystem_recovery_bytes(
        &repository
            .path()
            .join("plans/P02-generated/P02-generated-directive.md"),
        b"persisted restart candidate\n",
        "preserved candidate directive",
    );
    assert_eq!(
        git_output(
            repository.path(),
            &["rev-list", "--count", &format!("{expected_parent}..HEAD")]
        ),
        "2",
        "rejected recovery must preserve both externally supplied commits"
    );

    assert!(matches!(
        store
            .advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue)
            .await,
        Err(GitOperationError::AmbiguousGeneratedCommit(_))
    ));
    assert_eq!(repository.head(), substituted_head);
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
    assert!(
        git_output(
            repository.path(),
            &["status", "--short", "--", "plans/P02-generated"]
        )
        .is_empty(),
        "a rejected commit must restore the owned generated folder"
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("notes.txt")).expect("notes"),
        "unrelated\n"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn successful_post_commit_reset_to_parent_restores_owned_folder_and_unrelated_work() {
    let repository = generated_repository();
    repository.write("staged.txt", "staged\n");
    repository.git(&["add", "--", "staged.txt"]);
    repository.write("notes.txt", "unrelated\n");
    install_named_hook(
        &repository,
        "post-commit",
        "#!/bin/sh\n\
         generated_head=$(git rev-parse HEAD)\n\
         expected_parent=$(git rev-parse 'HEAD^')\n\
         git update-ref HEAD \"$expected_parent\" \"$generated_head\"\n",
    );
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
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("candidate reset by post-commit hook\n"),
        )
        .await
        .expect("prepared operation");
    let expected_parent = repository.head();

    let error = store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect_err("unchanged HEAD must be a bounded Git failure");
    let GitOperationError::GitFailed(diagnostic) = error else {
        panic!("expected bounded Git failure, received {error}");
    };

    assert_eq!(repository.head(), expected_parent);
    assert!(
        diagnostic.contains("without advancing HEAD"),
        "unexpected diagnostic: {diagnostic}"
    );
    assert_filesystem_recovery_bytes(
        &repository
            .path()
            .join("plans/P02-generated/P02-generated-directive.md"),
        b"old\n",
        "an unchanged HEAD must restore the owned generated folder",
    );
    assert!(
        git_output(repository.path(), &["diff", "--cached", "--name-only"])
            .lines()
            .any(|path| path == "staged.txt"),
        "restoration must preserve unrelated caller index entries"
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("notes.txt")).expect("unrelated work"),
        "unrelated\n"
    );
}

#[tokio::test]
async fn unchanged_head_spawn_failure_restores_tree_and_returns_bounded_git_failure() {
    let repository = generated_repository();
    repository.write("staged.txt", "staged\n");
    repository.git(&["add", "--", "staged.txt"]);
    repository.write("notes.txt", "unrelated\n");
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
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("candidate rejected before spawn\n"),
        )
        .await
        .expect("prepared operation");
    let expected_parent = repository.head();

    let error = store
        .advance_generated_operation_with_spawn_failure(prepared.id())
        .await
        .expect_err("unchanged HEAD spawn failure must be a bounded Git failure");
    let GitOperationError::GitFailed(diagnostic) = error else {
        panic!("expected bounded Git failure, received {error}");
    };

    assert_eq!(repository.head(), expected_parent);
    assert!(
        diagnostic.contains("injected generated Git spawn failure"),
        "unexpected diagnostic: {diagnostic}"
    );
    assert!(diagnostic.len() < 1024, "diagnostic was not bounded");
    assert_filesystem_recovery_bytes(
        &repository
            .path()
            .join("plans/P02-generated/P02-generated-directive.md"),
        b"old\n",
        "restored generated directive",
    );
    assert!(
        git_output(repository.path(), &["diff", "--cached", "--name-only"])
            .lines()
            .any(|path| path == "staged.txt")
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("notes.txt")).expect("unrelated work"),
        "unrelated\n"
    );
}

#[tokio::test]
async fn incomplete_cleanup_preserves_generated_candidate_and_fail_closes_retry() {
    assert_unproven_generated_cleanup_is_fail_closed(false).await;
}

#[tokio::test]
async fn owner_loss_preserves_generated_candidate_and_fail_closes_retry() {
    assert_unproven_generated_cleanup_is_fail_closed(true).await;
}

async fn assert_unproven_generated_cleanup_is_fail_closed(owner_loss: bool) {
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
    let candidate_bytes = if owner_loss {
        b"candidate retained after executor owner loss\n".as_slice()
    } else {
        b"candidate retained after incomplete cleanup\n".as_slice()
    };
    let candidate_text = std::str::from_utf8(candidate_bytes).expect("UTF-8 candidate");
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate(candidate_text),
        )
        .await
        .expect("prepared operation");
    let expected_parent = repository.head();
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
    let (state_before, events_before) = generated_operation_state(&store, prepared.id()).await;
    assert_eq!(state_before, "prepared");

    let error = if owner_loss {
        store
            .advance_generated_operation_with_owner_loss(prepared.id())
            .await
    } else {
        store
            .advance_generated_operation_with_incomplete_cleanup(prepared.id())
            .await
    }
    .expect_err("unproven cleanup must retain generated ambiguity");
    let GitOperationError::AmbiguousGeneratedCommit(ambiguity) = error else {
        panic!("expected typed generated-commit ambiguity, received {error}");
    };

    let expected_cleanup = if owner_loss {
        GeneratedMutationCleanupDisposition::ExecutorOwnerLost
    } else {
        GeneratedMutationCleanupDisposition::IncompleteCleanup
    };
    assert_eq!(ambiguity.cleanup_disposition, Some(expected_cleanup));
    assert_eq!(ambiguity.expected_parent.as_str(), expected_parent);
    assert_eq!(
        ambiguity
            .observed_head
            .as_ref()
            .expect("diagnostic HEAD observation")
            .as_str(),
        expected_parent
    );
    assert!(
        ambiguity.reason.contains(if owner_loss {
            "executor owner lost"
        } else {
            "incomplete cleanup"
        }),
        "unexpected bounded ambiguity reason: {}",
        ambiguity.reason
    );
    assert!(
        ambiguity.reason.len() < 1024,
        "ambiguity reason was not bounded"
    );
    let candidate_path = ambiguity.candidate_path.clone();
    let backup_path = ambiguity.backup_path.clone();
    let reason = ambiguity.reason.clone();
    let observed_head = ambiguity.observed_head.clone();
    assert_eq!(
        candidate_path,
        repository.canonical_path().join("plans/P02-generated")
    );
    assert_eq!(
        backup_path,
        repository
            .canonical_path()
            .join(format!("plans/.surgeist-backup-{}", prepared.id().as_str()))
    );
    assert_filesystem_recovery_bytes(
        &candidate_path.join("P02-generated-directive.md"),
        candidate_bytes,
        "retained generated candidate",
    );
    assert_filesystem_recovery_bytes(
        &backup_path.join("P02-generated-directive.md"),
        b"old\n",
        "retained generated backup",
    );
    assert_eq!(repository.head(), expected_parent);
    drop(ambiguity);

    let retained = tokio::time::timeout(
        FIXTURE_WATCHDOG,
        store.repository_mutation_guard(&repository_directory),
    )
    .await
    .expect("retained-state query exceeded its diagnostic deadline")
    .expect_err("retained fail-closed admission must reject");
    let super::store::RetainedRepositoryMutationDiagnostic::GeneratedCommit {
        cleanup_disposition,
        expected_parent: retained_parent,
        observed_head: retained_head,
        candidate_path: retained_candidate,
        backup_path: retained_backup,
        reason: retained_reason,
    } = retained
    else {
        panic!("generated fail-closed admission retained the wrong evidence")
    };
    assert_eq!(cleanup_disposition, expected_cleanup);
    assert_eq!(retained_parent.as_str(), expected_parent);
    assert_eq!(retained_head, observed_head);
    assert_eq!(retained_candidate, candidate_path);
    assert_eq!(retained_backup, backup_path);
    assert_eq!(retained_reason, reason);

    let repeat = tokio::time::timeout(FIXTURE_WATCHDOG, async {
        if owner_loss {
            store
                .advance_generated_operation_with_owner_loss(prepared.id())
                .await
        } else {
            store
                .advance_generated_operation_with_incomplete_cleanup(prepared.id())
                .await
        }
    })
    .await
    .expect("fail-closed repeat exceeded its diagnostic deadline")
    .expect_err("fail-closed repeat must reject");
    let GitOperationError::AmbiguousGeneratedCommit(repeated) = repeat else {
        panic!("expected retained generated ambiguity, received {repeat}");
    };
    assert_eq!(repeated.cleanup_disposition, Some(expected_cleanup));
    assert_eq!(repeated.expected_parent.as_str(), expected_parent);
    assert_eq!(repeated.observed_head, observed_head);
    assert_eq!(repeated.candidate_path, candidate_path);
    assert_eq!(repeated.backup_path, backup_path);
    assert_eq!(repeated.reason, reason);
    assert_filesystem_recovery_bytes(
        &candidate_path.join("P02-generated-directive.md"),
        candidate_bytes,
        "candidate after fail-closed repeat",
    );
    assert_filesystem_recovery_bytes(
        &backup_path.join("P02-generated-directive.md"),
        b"old\n",
        "backup after fail-closed repeat",
    );
    assert_eq!(repository.head(), expected_parent);
    assert_eq!(
        git_output(
            repository.path(),
            &["rev-list", "--count", &format!("{expected_parent}..HEAD")]
        ),
        "0",
        "fail-closed repeat must not create a commit"
    );
    let (state_after, events_after) = generated_operation_state(&store, prepared.id()).await;
    assert_eq!(state_after, "prepared");
    assert_eq!(
        events_after, events_before,
        "repeat wrote a journal transition"
    );
}

async fn generated_operation_state(
    store: &super::store::CoordinationStore,
    operation_id: &super::domain::GitOperationId,
) -> (String, i64) {
    let connection = store.database.connect().expect("state connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state,
                    (SELECT COUNT(*) FROM coordination_git_events event
                     WHERE event.operation_id = operation.operation_id)
             FROM coordination_git_operations operation
             WHERE operation.operation_id = ?",
            vec![turso::Value::Text(operation_id.to_string())],
        )
        .await
        .expect("generated durable-state query");
    let row = rows
        .next()
        .await
        .expect("generated state row read")
        .expect("generated state row");
    (
        row.get::<String>(0).expect("generated operation state"),
        row.get::<i64>(1).expect("generated journal event count"),
    )
}

async fn generated_reconciliation_footprint(
    store: &super::store::CoordinationStore,
    operation_id: &super::domain::GitOperationId,
    assignment_id: &super::domain::AssignmentId,
) -> (String, Option<String>, i64, i64) {
    let connection = store.database.connect().expect("footprint connection");
    let mut rows = connection
        .sql_query(
            "SELECT operation.state, operation.resulting_commit,
                    (SELECT COUNT(*) FROM coordination_git_events event
                     WHERE event.operation_id = operation.operation_id),
                    (SELECT COUNT(*) FROM coordination_git_spans span
                     WHERE span.assignment_id = ?)
             FROM coordination_git_operations operation
             WHERE operation.operation_id = ?",
            vec![
                turso::Value::Text(assignment_id.to_string()),
                turso::Value::Text(operation_id.to_string()),
            ],
        )
        .await
        .expect("reconciliation footprint query");
    let row = rows
        .next()
        .await
        .expect("reconciliation footprint row read")
        .expect("reconciliation footprint row");
    (
        row.get::<String>(0).expect("generated operation state"),
        row.get::<Option<String>>(1)
            .expect("generated resulting commit"),
        row.get::<i64>(2).expect("generated journal event count"),
        row.get::<i64>(3).expect("generated attribution count"),
    )
}

#[cfg(unix)]
#[tokio::test]
async fn post_commit_parent_termination_recovers_exact_generated_commit_without_restore() {
    let repository = generated_repository();
    repository.write("staged.txt", "staged\n");
    repository.git(&["add", "--", "staged.txt"]);
    repository.write("notes.txt", "unrelated\n");
    install_named_hook(
        &repository,
        "post-commit",
        "#!/bin/sh\nkill -KILL \"$PPID\"\n",
    );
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
    let candidate = generated_candidate("recovered after terminated Git\n");
    let prepared = store
        .prepare_generated_operation(assignment.assignment_id(), &candidate)
        .await
        .expect("prepared operation");
    let parent = repository.head();

    let reconciled = store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect("recover exact generated commit after Git parent termination");

    assert_ne!(reconciled.commit().as_str(), parent);
    assert_eq!(repository.head(), reconciled.commit().as_str());
    assert_filesystem_recovery_bytes(
        &repository
            .path()
            .join("plans/P02-generated/P02-generated-directive.md"),
        b"recovered after terminated Git\n",
        "the exact committed candidate must remain in the worktree",
    );
    assert!(
        git_output(
            repository.path(),
            &["status", "--short", "--", "plans/P02-generated"]
        )
        .is_empty(),
        "recovery must align the generated path in the caller index"
    );
    assert!(
        git_output(repository.path(), &["diff", "--cached", "--name-only"])
            .lines()
            .any(|path| path == "staged.txt"),
        "recovery must preserve unrelated caller index entries"
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("notes.txt")).expect("unrelated work"),
        "unrelated\n"
    );
    assert_eq!(
        store
            .review_git_evidence(&workspace_id, &path("P02/I01/S01/C01/T05"), false)
            .await
            .expect("generated attribution")
            .commits()
            .len(),
        1,
        "recovery must record exactly one generated commit"
    );
    assert_eq!(
        store
            .reconcile_generated_operation(prepared.id())
            .await
            .expect("idempotent recovery reconciliation")
            .commit(),
        reconciled.commit()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn exact_candidate_with_invalid_assignment_span_preserves_ambiguity_evidence() {
    let repository = generated_repository();
    install_named_hook(
        &repository,
        "post-commit",
        "#!/bin/sh\n\
         printf 'span-invalidating evidence\\n' > unrelated-hook-evidence.txt\n\
         kill -KILL \"$PPID\"\n",
    );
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
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("candidate with invalid span\n"),
        )
        .await
        .expect("prepared operation");
    let expected_parent = repository.head();

    let error = store
        .advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue)
        .await
        .expect_err("an invalid derived assignment span must remain ambiguous");
    let GitOperationError::AmbiguousGeneratedCommit(ambiguity) = error else {
        panic!("expected typed generated-commit ambiguity, received {error}");
    };

    assert_eq!(ambiguity.expected_parent.as_str(), expected_parent);
    assert_eq!(
        ambiguity
            .observed_head
            .as_ref()
            .expect("observed exact candidate")
            .as_str(),
        repository.head()
    );
    assert!(
        ambiguity.reason.contains("unrelated-hook-evidence.txt"),
        "unexpected invalid-span reason: {}",
        ambiguity.reason
    );
    assert_eq!(
        fs::read_to_string(ambiguity.candidate_path.join("P02-generated-directive.md"))
            .expect("preserved candidate"),
        "candidate with invalid span\n"
    );
    assert_eq!(
        fs::read_to_string(ambiguity.backup_path.join("P02-generated-directive.md"))
            .expect("preserved backup"),
        "old\n"
    );
    assert_eq!(
        fs::read_to_string(repository.path().join("unrelated-hook-evidence.txt"))
            .expect("span-invalidating evidence"),
        "span-invalidating evidence\n"
    );
    let head_after_first_attempt = repository.head();
    assert!(matches!(
        store
            .advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue)
            .await,
        Err(GitOperationError::AmbiguousGeneratedCommit(_))
    ));
    assert_eq!(repository.head(), head_after_first_attempt);
    assert!(ambiguity.candidate_path.is_dir());
    assert!(ambiguity.backup_path.is_dir());
}

#[cfg(unix)]
#[tokio::test]
async fn unexpected_head_after_commit_error_preserves_candidate_and_backup() {
    let repository = generated_repository();
    install_named_hook(
        &repository,
        "post-commit",
        "#!/bin/sh\n\
         generated_head=$(git rev-parse HEAD)\n\
         candidate_tree=$(git rev-parse 'HEAD^{tree}')\n\
         expected_parent=$(git rev-parse 'HEAD^')\n\
         unexpected=$(printf 'unexpected generated head\\n' | git commit-tree \"$candidate_tree\" -p \"$expected_parent\")\n\
         git update-ref HEAD \"$unexpected\" \"$generated_head\"\n\
         kill -KILL \"$PPID\"\n",
    );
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
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("candidate evidence\n"),
        )
        .await
        .expect("prepared operation");
    let expected_parent = repository.head();

    let error = store
        .reconcile_generated_operation(prepared.id())
        .await
        .expect_err("unexpected changed HEAD must remain ambiguous");
    let GitOperationError::AmbiguousGeneratedCommit(ambiguity) = error else {
        panic!("expected typed generated-commit ambiguity, received {error}");
    };
    let Some(observed_head) = ambiguity.observed_head else {
        panic!("changed HEAD ambiguity must report the observed commit");
    };

    assert_eq!(ambiguity.expected_parent.as_str(), expected_parent);
    assert_eq!(observed_head.as_str(), repository.head());
    assert!(
        ambiguity.reason.contains("commit message"),
        "unexpected reason: {}",
        ambiguity.reason
    );
    assert_eq!(
        fs::read_to_string(ambiguity.candidate_path.join("P02-generated-directive.md"))
            .expect("preserved candidate"),
        "candidate evidence\n"
    );
    assert_eq!(
        fs::read_to_string(ambiguity.backup_path.join("P02-generated-directive.md"))
            .expect("preserved backup"),
        "old\n"
    );
    let head_after_first_attempt = repository.head();

    assert!(matches!(
        store.reconcile_generated_operation(prepared.id()).await,
        Err(GitOperationError::AmbiguousGeneratedCommit(_))
    ));
    assert_eq!(repository.head(), head_after_first_attempt);
    assert_eq!(
        git_output(
            repository.path(),
            &["rev-list", "--count", &format!("{expected_parent}..HEAD")]
        ),
        "1",
        "fail-closed retry must not create another commit"
    );
    assert!(
        ambiguity.candidate_path.is_dir(),
        "retry removed candidate evidence"
    );
    assert!(
        ambiguity.backup_path.is_dir(),
        "retry removed backup evidence"
    );
}

#[tokio::test]
async fn generated_journal_rebuilds_byte_identical_without_git_or_filesystem() {
    let repository = generated_repository();
    let (store, workspace_id) = registered_store(&repository).await;
    let cancelled = store
        .checkout_git_assignment(checkout_request_with_paths(
            &workspace_id,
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
            &workspace_id,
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

    let before = store
        .git_projection_snapshot()
        .await
        .expect("before snapshot")
        .canonical_bytes()
        .expect("before bytes");
    let connection = store.database.connect().expect("connection");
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

#[cfg(unix)]
#[tokio::test]
async fn blocked_generated_git_allows_unrelated_writer() {
    let repository = generated_repository();
    let ready = repository.path().join(".git/hooks/generated-ready");
    let release = repository.path().join(".git/hooks/generated-release");
    install_hook(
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
            &["plans/P02-generated"],
            ActionKind::Generate,
        ))
        .await
        .expect("generated checkout");
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("blocked\n"),
        )
        .await
        .expect("prepared operation");

    let reconcile_store = store.clone();
    let operation_id = prepared.id().clone();
    let mut reconcile = tokio::spawn(async move {
        reconcile_store
            .reconcile_generated_operation(&operation_id)
            .await
    });
    wait_for_path(&ready, "generated pre-commit hook readiness").await;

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

    fs::write(&release, b"release\n").expect("release generated Git hook");
    let reconcile_result = tokio::time::timeout(FIXTURE_WATCHDOG, &mut reconcile)
        .await
        .expect("generated reconciliation exceeded its diagnostic watchdog")
        .expect("generated reconciliation task panicked");
    let writer_result = match writer_completed_while_blocked {
        Ok(result) => result,
        Err(_) => tokio::time::timeout(FIXTURE_WATCHDOG, &mut writer)
            .await
            .expect("unrelated writer remained blocked after Git release"),
    };

    reconcile_result.expect("generated reconciliation");
    writer_result
        .expect("unrelated writer task panicked")
        .expect("unrelated writer");
    assert!(
        writer_released_during_git,
        "unrelated coordination writer did not complete while the generated Git hook was observably blocked"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn generated_git_failure_preserves_bounded_diagnostics() {
    let repository = generated_repository();
    let payload = repository
        .path()
        .join(".git/hooks/generated-diagnostic-payload");
    fs::write(&payload, vec![b'x'; 70 * 1024]).expect("diagnostic payload");
    install_hook(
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
            &["plans/P02-generated"],
            ActionKind::Generate,
        ))
        .await
        .expect("generated checkout");
    let prepared = store
        .prepare_generated_operation(
            assignment.assignment_id(),
            &generated_candidate("rejected with diagnostics\n"),
        )
        .await
        .expect("prepared operation");

    let error = store
        .advance_generated_operation(prepared.id(), GeneratedOperationStop::Continue)
        .await
        .expect_err("hook must reject the generated commit");
    let GitOperationError::GitFailed(diagnostic) = error else {
        panic!("expected bounded Git failure, received {error}");
    };

    assert!(diagnostic.contains("stdout-start"));
    assert!(diagnostic.contains("stderr-start"));
    assert!(diagnostic.contains("stdout complete"));
    assert!(diagnostic.contains("stderr truncated"));
    assert!(!diagnostic.contains("stdout-tail"));
    assert!(!diagnostic.contains("stderr-tail"));
    assert!(
        diagnostic.len() <= (2 * 64 * 1024) + 1024,
        "diagnostic exceeded two bounded streams plus fixed metadata: {} bytes",
        diagnostic.len()
    );
}

#[cfg(unix)]
fn install_hook(repository: &TestRepository, script: &str) {
    install_named_hook(repository, "pre-commit", script);
}

#[cfg(unix)]
fn install_named_hook(repository: &TestRepository, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;

    let hook = repository.path().join(".git/hooks").join(name);
    fs::write(&hook, script).expect("write generated-operation hook");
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

pub(super) fn generated_repository() -> TestRepository {
    let repository = TestRepository::new();
    repository.write("plans/P02-generated/P02-generated-directive.md", "old\n");
    repository.write("plans/P02-generated/manifest.json", "{}");
    repository.commit_all("base generated plans");
    repository
}

pub(super) fn generated_candidate(contents: &str) -> super::renderer::GeneratedProjectCandidate {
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

fn assert_filesystem_recovery_bytes(path: &Path, expected: &[u8], context: &str) {
    let actual = fs::read(path)
        .unwrap_or_else(|error| panic!("{context}: failed to read '{}': {error}", path.display()));
    assert_eq!(actual, expected, "{context}");
}
