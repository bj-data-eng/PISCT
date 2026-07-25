use crate::model::{
    AddTaskRequest, CheckInTaskRequest, CheckOutNextTaskRequest, CloseCycleRequest,
    CreateCycleRequest, CycleReviewInvalidationDefinition, EventKind, EventPayload,
    HolisticReviewVerdict, PublishSpecRevisionRequest, RebaseCycleRequest,
    RecordCycleReviewRequest, RecordGitCommitRequest, ReopenTaskRequest, SetEntityArchivedRequest,
    SetTaskStateRequest, TaskDefinitionInput, TaskStatus, TaskTransition, UpdateEntityRequest,
    WorkQueueRequest,
};
use turso::Value;
use uuid::Uuid;

use super::super::{StoreError, TelemetryStore};
use super::support::{create_fixture, digest};

const WORKSPACE: &str = "/lifecycle";
const CYCLE: &str = "P01/I01/S01/C01";

async fn cursor(store: &TelemetryStore) -> i64 {
    store
        .work_queue_for_workspace(WORKSPACE)
        .await
        .expect("queue")
        .as_of_sequence
}

async fn create_branching_cycle(store: &TelemetryStore) {
    let (_, _, sequence) = create_fixture(store, WORKSPACE).await;
    store
        .execute(
            &CreateCycleRequest {
                command_id: "cmd-cycle".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(store).await,
                path: format!("{sequence}/C01"),
                title: "Lifecycle".into(),
                tasks: vec![
                    TaskDefinitionInput {
                        path: format!("{CYCLE}/T01"),
                        title: "Foundation".into(),
                        depends_on: Vec::new(),
                    },
                    TaskDefinitionInput {
                        path: format!("{CYCLE}/T02"),
                        title: "First branch".into(),
                        depends_on: vec![format!("{CYCLE}/T01")],
                    },
                    TaskDefinitionInput {
                        path: format!("{CYCLE}/T03"),
                        title: "Second branch".into(),
                        depends_on: vec![format!("{CYCLE}/T01")],
                    },
                    TaskDefinitionInput {
                        path: format!("{CYCLE}/T04"),
                        title: "Transitive branch".into(),
                        depends_on: vec![format!("{CYCLE}/T02")],
                    },
                ],
            }
            .normalize()
            .expect("cycle command"),
        )
        .await
        .expect("cycle");
}

async fn complete_next(store: &TelemetryStore, command_suffix: &str) {
    let checkout = store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: format!("cmd-checkout-{command_suffix}"),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(store).await,
                scope: Some(CYCLE.into()),
            }
            .normalize()
            .expect("checkout command"),
        )
        .await
        .expect("checkout");
    store
        .execute(
            &SetTaskStateRequest {
                command_id: format!("cmd-complete-{command_suffix}"),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: checkout.workspace_sequence,
                task_path: checkout.event.subject,
                transition: TaskTransition::Complete,
                note: None,
            }
            .normalize()
            .expect("complete command"),
        )
        .await
        .expect("complete");
}

async fn complete_cycle(store: &TelemetryStore) {
    for suffix in ["one", "two", "three", "four"] {
        complete_next(store, suffix).await;
    }
}

async fn record_review(
    store: &TelemetryStore,
    command_id: &str,
    verdict: HolisticReviewVerdict,
    reviewed_commit_sha: &str,
) -> i64 {
    store
        .execute(
            &RecordCycleReviewRequest {
                command_id: command_id.into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(store).await,
                cycle_path: CYCLE.into(),
                verdict,
                reviewed_commit_sha: reviewed_commit_sha.into(),
                artifact_uri: "reviews/cycle.json".into(),
                artifact_digest: digest("b"),
            }
            .normalize()
            .expect("review command"),
        )
        .await
        .expect("review")
        .workspace_sequence
}

async fn record_clean_review(store: &TelemetryStore, command_id: &str) -> i64 {
    record_review(
        store,
        command_id,
        HolisticReviewVerdict::Clean,
        &"a".repeat(40),
    )
    .await
}

type TaskShape = (String, String, Vec<String>);

async fn capture_task_shapes_and_record_git(store: &TelemetryStore) -> (Vec<TaskShape>, i64) {
    let queue = store
        .work_queue_for_workspace(WORKSPACE)
        .await
        .expect("queue");
    let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
    let original = tasks
        .iter()
        .map(|task| {
            (
                task.path.clone(),
                task.entity_id.clone(),
                task.depends_on.clone(),
            )
        })
        .collect();
    let git = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-git".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(store).await,
                target_path: format!("{CYCLE}/T01"),
                repository: WORKSPACE.into(),
                commit_sha: "1".repeat(40),
            }
            .normalize()
            .expect("Git command"),
        )
        .await
        .expect("Git record");
    (original, git.workspace_sequence)
}

#[tokio::test]
async fn reopen_persists_transitive_set_and_preserves_dependencies_and_git() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    let (original_tasks, git_sequence) = capture_task_shapes_and_record_git(&store).await;
    complete_cycle(&store).await;
    let review_sequence = record_clean_review(&store, "cmd-review").await;

    let reopened = store
        .execute(
            &ReopenTaskRequest {
                command_id: "cmd-reopen".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review_sequence,
                task_path: format!("{CYCLE}/T01"),
                reason: "Holistic review found missing lifecycle coverage".into(),
            }
            .normalize()
            .expect("reopen command"),
        )
        .await
        .expect("reopen");

    assert_eq!(reopened.event.kind, EventKind::TaskReopened);
    let EventPayload::TaskReopened {
        task_id,
        previous,
        dependent_task_ids,
        reason,
        review_invalidations,
    } = &reopened.event.payload
    else {
        panic!("unexpected reopen payload");
    };
    assert_eq!(*previous, TaskStatus::Completed);
    assert_eq!(reason, "Holistic review found missing lifecycle coverage");
    assert_eq!(review_invalidations.len(), 1);
    assert_eq!(review_invalidations[0].review_sequence, review_sequence);

    let queue = store
        .work_queue_for_workspace(WORKSPACE)
        .await
        .expect("reopened queue");
    let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
    assert!(cycle.holistic_review.as_ref().is_some_and(|review| {
        !review.valid && review.invalidated_sequence == Some(reopened.workspace_sequence)
    }));
    assert_eq!(
        cycle
            .tasks
            .iter()
            .map(|task| task.status)
            .collect::<Vec<_>>(),
        vec![TaskStatus::Pending; 4]
    );
    assert_eq!(
        cycle
            .tasks
            .iter()
            .map(|task| (
                task.path.clone(),
                task.entity_id.clone(),
                task.depends_on.clone()
            ))
            .collect::<Vec<_>>(),
        original_tasks
    );
    assert_eq!(
        cycle.tasks[0].direct_git_commits[0].recorded_sequence,
        git_sequence
    );
    assert_eq!(task_id, &cycle.tasks[0].entity_id);
    assert_eq!(
        dependent_task_ids,
        &cycle.tasks[1..]
            .iter()
            .map(|task| task.entity_id.clone())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn reopen_rejects_active_transitive_dependent_atomically() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    complete_next(&store, "foundation").await;
    let checkout = store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: "cmd-checkout-dependent".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(&store).await,
                scope: Some(CYCLE.into()),
            }
            .normalize()
            .expect("checkout command"),
        )
        .await
        .expect("dependent checkout");

    let error = store
        .execute(
            &ReopenTaskRequest {
                command_id: "cmd-reopen-conflict".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: checkout.workspace_sequence,
                task_path: format!("{CYCLE}/T01"),
                reason: "Needs correction".into(),
            }
            .normalize()
            .expect("reopen command"),
        )
        .await
        .expect_err("active dependent rejects reopen");
    assert!(matches!(
        error,
        StoreError::InvalidHierarchyDependency { path, reason, .. }
            if path == format!("{CYCLE}/T01")
                && reason.contains(&format!("{CYCLE}/T02"))
    ));
    assert_eq!(cursor(&store).await, checkout.workspace_sequence);
}

#[tokio::test]
async fn review_append_close_and_terminal_guards_are_atomic() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    complete_cycle(&store).await;
    let first_review = record_clean_review(&store, "cmd-review-first").await;
    let replacement_review = record_clean_review(&store, "cmd-review-replacement").await;
    assert!(replacement_review > first_review);

    let added = store
        .execute(
            &AddTaskRequest {
                command_id: "cmd-add-after-complete".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: replacement_review,
                path: format!("{CYCLE}/T05"),
                title: "Review follow-up".into(),
                depends_on: vec![format!("{CYCLE}/T04")],
            }
            .normalize()
            .expect("add command"),
        )
        .await
        .expect("append after complete");
    let EventPayload::TaskAdded {
        review_invalidations,
        ..
    } = &added.event.payload
    else {
        panic!("unexpected add payload");
    };
    assert_eq!(review_invalidations[0].review_sequence, replacement_review);
    complete_next(&store, "follow-up").await;
    let final_review = record_clean_review(&store, "cmd-review-final").await;

    let closed = store
        .execute(
            &CloseCycleRequest {
                command_id: "cmd-close".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: final_review,
                cycle_path: CYCLE.into(),
                published_commit_sha: "a".repeat(40),
                publication_attestation_uri: "attestations/remote-main.json".into(),
                publication_attestation_digest: digest("c"),
            }
            .normalize()
            .expect("close command"),
        )
        .await
        .expect("close");
    let cycle = &store
        .work_queue_for_workspace(WORKSPACE)
        .await
        .expect("closed queue")
        .projects[0]
        .initiatives[0]
        .sequences[0]
        .cycles[0];
    assert_eq!(cycle.phase.as_str(), "closed");
    let closure = cycle.closure.as_ref().expect("closure");
    assert_eq!(closure.review_sequence, final_review);
    assert_eq!(closure.closed_sequence, closed.workspace_sequence);
    assert_eq!(
        closure.publication_attestation_uri,
        "attestations/remote-main.json"
    );

    let error = store
        .execute(
            &AddTaskRequest {
                command_id: "cmd-add-after-close".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: closed.workspace_sequence,
                path: format!("{CYCLE}/T06"),
                title: "Too late".into(),
                depends_on: Vec::new(),
            }
            .normalize()
            .expect("add command"),
        )
        .await
        .expect_err("closed add");
    assert!(matches!(
        error,
        StoreError::InvalidHierarchyTransition { path, .. } if path == CYCLE
    ));
}

#[tokio::test]
async fn close_rejects_incomplete_archived_task() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    let archived = store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-archive-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(&store).await,
                path: format!("{CYCLE}/T04"),
                archived: true,
                reason: "Defer transitive work".into(),
            }
            .normalize()
            .expect("archive command"),
        )
        .await
        .expect("archive");
    for suffix in ["active-one", "active-two", "active-three"] {
        complete_next(&store, suffix).await;
    }
    let review = record_clean_review(&store, "cmd-review-active").await;
    assert!(review > archived.workspace_sequence);
    let error = store
        .execute(
            &CloseCycleRequest {
                command_id: "cmd-close-incomplete-archived".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                cycle_path: CYCLE.into(),
                published_commit_sha: "a".repeat(40),
                publication_attestation_uri: "attestations/remote-main.json".into(),
                publication_attestation_digest: digest("d"),
            }
            .normalize()
            .expect("close command"),
        )
        .await
        .expect_err("archived incomplete task");
    assert!(matches!(
        error,
        StoreError::InvalidHierarchyTransition { path, .. } if path == CYCLE
    ));
    store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-restore-incomplete-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                path: format!("{CYCLE}/T04"),
                archived: false,
                reason: "Finish deferred work".into(),
            }
            .normalize()
            .expect("restore command"),
        )
        .await
        .expect("restore");
    complete_next(&store, "archived-finish").await;
    store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-archive-completed-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(&store).await,
                path: format!("{CYCLE}/T04"),
                archived: true,
                reason: "Retain completed archived history".into(),
            }
            .normalize()
            .expect("archive command"),
        )
        .await
        .expect("archive completed task");
    let final_review = record_clean_review(&store, "cmd-review-with-archived-complete").await;
    close_cycle(
        &store,
        "cmd-close-with-archived-complete",
        final_review,
        "a",
    )
    .await
    .expect("close with completed archived task");
}

#[tokio::test]
async fn reopen_rejects_blocked_transitive_dependent_atomically() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    complete_next(&store, "foundation-blocked").await;
    let checkout = store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: "cmd-checkout-blocked-dependent".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(&store).await,
                scope: Some(CYCLE.into()),
            }
            .normalize()
            .expect("checkout command"),
        )
        .await
        .expect("dependent checkout");
    let blocked = store
        .execute(
            &SetTaskStateRequest {
                command_id: "cmd-block-dependent".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: checkout.workspace_sequence,
                task_path: format!("{CYCLE}/T02"),
                transition: TaskTransition::Block,
                note: Some("Still owned by a worker".into()),
            }
            .normalize()
            .expect("block command"),
        )
        .await
        .expect("block dependent");

    let error = store
        .execute(
            &ReopenTaskRequest {
                command_id: "cmd-reopen-blocked-conflict".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: blocked.workspace_sequence,
                task_path: format!("{CYCLE}/T01"),
                reason: "Needs correction".into(),
            }
            .normalize()
            .expect("reopen command"),
        )
        .await
        .expect_err("blocked dependent rejects reopen");
    assert!(matches!(
        error,
        StoreError::InvalidHierarchyDependency { reason, .. }
            if reason.contains(&format!("{CYCLE}/T02"))
    ));
    assert_eq!(cursor(&store).await, blocked.workspace_sequence);
}

#[tokio::test]
async fn review_requires_nonempty_active_complete_roster() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    let mut current = cursor(&store).await;
    for ordinal in 1..=4 {
        current = store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: format!("cmd-archive-{ordinal}"),
                    workspace_id: WORKSPACE.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: current,
                    path: format!("{CYCLE}/T{ordinal:02}"),
                    archived: true,
                    reason: "Remove from active roster".into(),
                }
                .normalize()
                .expect("archive command"),
            )
            .await
            .expect("archive")
            .workspace_sequence;
    }
    let error = store
        .execute(
            &RecordCycleReviewRequest {
                command_id: "cmd-empty-review".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: current,
                cycle_path: CYCLE.into(),
                verdict: HolisticReviewVerdict::Clean,
                reviewed_commit_sha: "a".repeat(40),
                artifact_uri: "reviews/empty.json".into(),
                artifact_digest: digest("e"),
            }
            .normalize()
            .expect("review command"),
        )
        .await
        .expect_err("empty active review");
    assert!(matches!(
        error,
        StoreError::InvalidHierarchyTransition { path, .. } if path == CYCLE
    ));
}

#[test]
fn lifecycle_requests_validate_reason_sha_and_attestation() {
    let reopen = ReopenTaskRequest {
        command_id: "cmd-reopen-empty".into(),
        workspace_id: WORKSPACE.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: 1,
        task_path: format!("{CYCLE}/T01"),
        reason: " \t".into(),
    };
    assert!(reopen.normalize().is_err());
    let trimmed = ReopenTaskRequest {
        command_id: "cmd-reopen-trimmed".into(),
        workspace_id: WORKSPACE.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: 1,
        task_path: format!("{CYCLE}/T01"),
        reason: "  correction evidence  ".into(),
    }
    .normalize()
    .expect("trimmed reason");
    assert!(matches!(
        trimmed,
        crate::model::Command::ReopenTask { reason, .. }
            if reason == "correction evidence"
    ));

    let review = RecordCycleReviewRequest {
        command_id: "cmd-review-short-sha".into(),
        workspace_id: WORKSPACE.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: 1,
        cycle_path: CYCLE.into(),
        verdict: HolisticReviewVerdict::Clean,
        reviewed_commit_sha: "abc".into(),
        artifact_uri: "review.json".into(),
        artifact_digest: digest("a"),
    };
    assert!(review.normalize().is_err());

    let close = CloseCycleRequest {
        command_id: "cmd-close-bad-attestation".into(),
        workspace_id: WORKSPACE.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: 1,
        cycle_path: CYCLE.into(),
        published_commit_sha: "a".repeat(40),
        publication_attestation_uri: " ".into(),
        publication_attestation_digest: "SHA256:BAD".into(),
    };
    assert!(close.normalize().is_err());
}

#[tokio::test]
async fn closure_requires_clean_current_review_and_exact_published_sha() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    complete_cycle(&store).await;
    let not_clean = record_review(
        &store,
        "cmd-review-not-clean",
        HolisticReviewVerdict::NotClean,
        &"a".repeat(40),
    )
    .await;
    let not_clean_error = close_cycle(&store, "cmd-close-not-clean", not_clean, "a")
        .await
        .expect_err("not-clean review");
    assert!(matches!(
        not_clean_error,
        StoreError::InvalidHierarchyTransition { path, .. } if path == CYCLE
    ));

    let clean = record_clean_review(&store, "cmd-review-clean").await;
    let sha_error = close_cycle(&store, "cmd-close-wrong-sha", clean, "b")
        .await
        .expect_err("different published SHA");
    assert!(matches!(
        sha_error,
        StoreError::InvalidHierarchyTransition { path, reason }
            if path == CYCLE
                && reason.contains(&"b".repeat(40))
                && reason.contains(&"a".repeat(40))
    ));
    assert_eq!(cursor(&store).await, clean);
}

async fn close_cycle(
    store: &TelemetryStore,
    command_id: &str,
    expected_workspace_sequence: i64,
    sha_digit: &str,
) -> Result<crate::model::RecordResult, StoreError> {
    store
        .execute(
            &CloseCycleRequest {
                command_id: command_id.into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence,
                cycle_path: CYCLE.into(),
                published_commit_sha: sha_digit.repeat(40),
                publication_attestation_uri: "attestations/remote-main.json".into(),
                publication_attestation_digest: digest("f"),
            }
            .normalize()
            .expect("close command"),
        )
        .await
}

async fn close_fixture(store: &TelemetryStore) -> i64 {
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-revision-two".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(store).await,
                revision_path: "P01/I01/V02".into(),
                artifact_uri: "plans/specs/I01-v2.md".into(),
                artifact_digest: digest("2"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("revision");
    assert_eq!(cursor(store).await, revision.workspace_sequence);
    complete_cycle(store).await;
    let review = record_clean_review(store, "cmd-review-close").await;
    close_cycle(store, "cmd-close-terminal", review, "a")
        .await
        .expect("close")
        .workspace_sequence
}

async fn archive_and_restore_closed_cycle(
    store: &TelemetryStore,
    expected_workspace_sequence: i64,
) -> i64 {
    let archived = store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-archive-closed-cycle".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence,
                path: CYCLE.into(),
                archived: true,
                reason: "Hide published cycle".into(),
            }
            .normalize()
            .expect("archive command"),
        )
        .await
        .expect("archive closed cycle");
    let archived_queue = store
        .work_queue(
            &WorkQueueRequest {
                workspace_id: WORKSPACE.into(),
                scope: Some(CYCLE.into()),
                include_archived: Some(true),
                format: None,
            }
            .normalize()
            .expect("queue request"),
        )
        .await
        .expect("archived queue");
    assert_eq!(
        archived_queue.projects[0].initiatives[0].sequences[0].cycles[0]
            .phase
            .as_str(),
        "archived"
    );
    store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-restore-closed-cycle".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                path: CYCLE.into(),
                archived: false,
                reason: "Inspect published cycle".into(),
            }
            .normalize()
            .expect("restore command"),
        )
        .await
        .expect("restore closed cycle")
        .workspace_sequence
}

#[tokio::test]
async fn closed_cycle_allows_only_auditable_administration() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    let closed_sequence = close_fixture(&store).await;

    let updated = store
        .execute(
            &UpdateEntityRequest {
                command_id: "cmd-update-closed-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: closed_sequence,
                path: format!("{CYCLE}/T01"),
                new_path: None,
                title: Some("Corrected title".into()),
            }
            .normalize()
            .expect("update command"),
        )
        .await
        .expect("closed administration");
    let restored_sequence =
        archive_and_restore_closed_cycle(&store, updated.workspace_sequence).await;
    let restored_queue = store
        .work_queue_for_workspace(WORKSPACE)
        .await
        .expect("restored queue");
    let restored_cycle = &restored_queue.projects[0].initiatives[0].sequences[0].cycles[0];
    assert_eq!(restored_cycle.phase.as_str(), "closed");
    assert!(
        restored_cycle
            .holistic_review
            .as_ref()
            .is_some_and(|review| review.valid)
    );
    assert_closed_mutators_reject(&store, restored_sequence).await;
}

async fn assert_closed_mutators_reject(store: &TelemetryStore, expected_cursor: i64) {
    let commands = closed_task_commands(expected_cursor)
        .into_iter()
        .chain(closed_cycle_commands(expected_cursor));
    for command in commands {
        assert!(matches!(
            store.execute(&command).await,
            Err(StoreError::InvalidHierarchyTransition { path, .. }) if path == CYCLE
        ));
    }
    let checkout = CheckOutNextTaskRequest {
        command_id: "cmd-checkout-closed".into(),
        workspace_id: WORKSPACE.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: expected_cursor,
        scope: Some(CYCLE.into()),
    }
    .normalize()
    .expect("checkout command");
    assert!(matches!(
        store.execute(&checkout).await,
        Err(StoreError::NoReadyTask)
    ));
    assert_eq!(cursor(store).await, expected_cursor);
}

fn closed_task_commands(expected_cursor: i64) -> Vec<crate::model::Command> {
    vec![
        ReopenTaskRequest {
            command_id: "cmd-reopen-closed".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            task_path: format!("{CYCLE}/T01"),
            reason: "Too late".into(),
        }
        .normalize()
        .expect("reopen command"),
        RebaseCycleRequest {
            command_id: "cmd-rebase-closed".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            cycle_path: CYCLE.into(),
            spec_revision_path: "P01/I01/V02".into(),
            reason: "Too late".into(),
        }
        .normalize()
        .expect("rebase command"),
        SetTaskStateRequest {
            command_id: "cmd-complete-closed".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            task_path: format!("{CYCLE}/T01"),
            transition: TaskTransition::Complete,
            note: None,
        }
        .normalize()
        .expect("state command"),
        CheckInTaskRequest {
            command_id: "cmd-checkin-closed".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            task_path: format!("{CYCLE}/T01"),
            note: None,
        }
        .normalize()
        .expect("checkin command"),
    ]
}

fn closed_cycle_commands(expected_cursor: i64) -> Vec<crate::model::Command> {
    vec![
        RecordGitCommitRequest {
            command_id: "cmd-git-closed".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            target_path: format!("{CYCLE}/T01"),
            repository: WORKSPACE.into(),
            commit_sha: "9".repeat(40),
        }
        .normalize()
        .expect("Git command"),
        AddTaskRequest {
            command_id: "cmd-add-closed-matrix".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            path: format!("{CYCLE}/T05"),
            title: "Too late".into(),
            depends_on: Vec::new(),
        }
        .normalize()
        .expect("add command"),
        RecordCycleReviewRequest {
            command_id: "cmd-review-closed".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            cycle_path: CYCLE.into(),
            verdict: HolisticReviewVerdict::Clean,
            reviewed_commit_sha: "a".repeat(40),
            artifact_uri: "reviews/closed.json".into(),
            artifact_digest: digest("8"),
        }
        .normalize()
        .expect("review command"),
        CloseCycleRequest {
            command_id: "cmd-close-again".into(),
            workspace_id: WORKSPACE.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: expected_cursor,
            cycle_path: CYCLE.into(),
            published_commit_sha: "a".repeat(40),
            publication_attestation_uri: "attestations/again.json".into(),
            publication_attestation_digest: digest("7"),
        }
        .normalize()
        .expect("close command"),
    ]
}

#[tokio::test]
async fn reviewed_open_cycle_rebase_and_update_persist_exact_invalidation_sequence() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    complete_cycle(&store).await;
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-publish-rebase-target".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor(&store).await,
                revision_path: "P01/I01/V02".into(),
                artifact_uri: "plans/specs/I01-v2.md".into(),
                artifact_digest: digest("2"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("revision");
    let review = record_clean_review(&store, "cmd-review-before-rebase").await;
    let rebased = store
        .execute(
            &RebaseCycleRequest {
                command_id: "cmd-rebase-reviewed".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                cycle_path: CYCLE.into(),
                spec_revision_path: "P01/I01/V02".into(),
                reason: "Review requires the corrected specification".into(),
            }
            .normalize()
            .expect("rebase command"),
        )
        .await
        .expect("rebase");
    assert_exact_invalidation(&rebased.event.payload, review);

    let review = record_clean_review(&store, "cmd-review-before-update").await;
    let updated = store
        .execute(
            &UpdateEntityRequest {
                command_id: "cmd-update-reviewed-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                path: format!("{CYCLE}/T01"),
                new_path: None,
                title: Some("Foundation corrected".into()),
            }
            .normalize()
            .expect("update command"),
        )
        .await
        .expect("update");
    assert_exact_invalidation(&updated.event.payload, review);
    assert!(revision.workspace_sequence < rebased.workspace_sequence);
    assert_eq!(
        store
            .recent_events(100)
            .await
            .expect("events")
            .iter()
            .filter(|event| event.kind == EventKind::CycleReviewRecorded)
            .count(),
        2
    );
}

#[tokio::test]
async fn reviewed_open_cycle_archive_restore_and_git_persist_exact_invalidation_sequence() {
    let store = TelemetryStore::open_memory().await.expect("store");
    create_branching_cycle(&store).await;
    complete_cycle(&store).await;
    let review = record_clean_review(&store, "cmd-review-before-archive").await;
    let archived = store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-archive-reviewed-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                path: format!("{CYCLE}/T04"),
                archived: true,
                reason: "Narrow active review scope".into(),
            }
            .normalize()
            .expect("archive command"),
        )
        .await
        .expect("archive");
    assert_exact_invalidation(&archived.event.payload, review);

    let review = record_clean_review(&store, "cmd-review-before-restore").await;
    let restored = store
        .execute(
            &SetEntityArchivedRequest {
                command_id: "cmd-restore-reviewed-task".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                path: format!("{CYCLE}/T04"),
                archived: false,
                reason: "Restore active review scope".into(),
            }
            .normalize()
            .expect("restore command"),
        )
        .await
        .expect("restore");
    assert_exact_invalidation(&restored.event.payload, review);

    let review = record_clean_review(&store, "cmd-review-before-git").await;
    let git = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-git-reviewed".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                target_path: format!("{CYCLE}/T01"),
                repository: WORKSPACE.into(),
                commit_sha: "3".repeat(40),
            }
            .normalize()
            .expect("Git command"),
        )
        .await
        .expect("Git record");
    assert_exact_invalidation(&git.event.payload, review);
    assert_eq!(
        store
            .recent_events(100)
            .await
            .expect("events")
            .iter()
            .filter(|event| event.kind == EventKind::CycleReviewRecorded)
            .count(),
        3
    );
}

fn assert_exact_invalidation(payload: &EventPayload, review_sequence: i64) {
    let (EventPayload::CycleRebased {
        review_invalidations: invalidations,
        ..
    }
    | EventPayload::EntityUpdated {
        review_invalidations: invalidations,
        ..
    }
    | EventPayload::EntityArchiveChanged {
        review_invalidations: invalidations,
        ..
    }
    | EventPayload::GitCommitRecorded {
        review_invalidations: invalidations,
        ..
    }) = payload
    else {
        panic!("unexpected invalidation payload");
    };
    assert_eq!(invalidations.len(), 1);
    assert_eq!(
        invalidations,
        &[CycleReviewInvalidationDefinition {
            cycle_id: invalidations[0].cycle_id.clone(),
            review_sequence,
        }]
    );
}

#[tokio::test]
async fn projection_rebuild_replays_reopen_review_and_closure_exactly() {
    let root = std::env::temp_dir().join(format!("surgeist-lifecycle-{}", Uuid::now_v7()));
    let database_path = root.join("telemetry.db");
    let store = TelemetryStore::open(&database_path).await.expect("store");
    create_branching_cycle(&store).await;
    complete_cycle(&store).await;
    let review = record_clean_review(&store, "cmd-review-before-reopen-replay").await;
    store
        .execute(
            &ReopenTaskRequest {
                command_id: "cmd-reopen-replay".into(),
                workspace_id: WORKSPACE.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: review,
                task_path: format!("{CYCLE}/T01"),
                reason: "Exercise replay lifecycle".into(),
            }
            .normalize()
            .expect("reopen command"),
        )
        .await
        .expect("reopen");
    for suffix in ["replay-one", "replay-two", "replay-three", "replay-four"] {
        complete_next(&store, suffix).await;
    }
    let review = record_clean_review(&store, "cmd-review-before-close-replay").await;
    close_cycle(&store, "cmd-close-replay", review, "a")
        .await
        .expect("close");
    let expected = store
        .work_queue_for_workspace(WORKSPACE)
        .await
        .expect("expected queue");
    let connection = store.database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("invalidate projection cursor");
    drop(connection);
    drop(store);

    let rebuilt = TelemetryStore::open(&database_path)
        .await
        .expect("rebuilt store");
    assert_eq!(
        rebuilt
            .work_queue_for_workspace(WORKSPACE)
            .await
            .expect("rebuilt queue"),
        expected
    );
    drop(rebuilt);
    std::fs::remove_dir_all(root).expect("remove replay fixture");
}
