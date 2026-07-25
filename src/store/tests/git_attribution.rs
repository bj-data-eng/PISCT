use turso::Value;

use crate::model::{
    CheckOutNextTaskRequest, CloseCycleRequest, CreateCycleRequest, EntityKind, EventPayload,
    GitCommitReplacementInput, HolisticReviewVerdict, RecordCycleReviewRequest,
    RecordGitCommitRequest, ReviewCommitsRequest, SetTaskStateRequest, SupersedeGitCommitRequest,
    TaskDefinitionInput, TaskTransition, TimelineRequest,
};

use super::super::{StoreError, TelemetryStore, rebuild_projection_if_needed};

use super::support::{
    HierarchyFixture, create_cycle, create_fixture, create_hierarchy_fixture, digest, set_archived,
};

struct ReviewedCyclePair {
    source_cycle_id: String,
    replacement_cycle_id: String,
    cursor: i64,
    commit_sha: String,
}

async fn complete_cycle_task(
    store: &TelemetryStore,
    workspace: &str,
    cycle_path: &str,
    cursor: i64,
    suffix: &str,
) -> i64 {
    let checkout = store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: format!("checkout-{suffix}"),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                scope: Some(cycle_path.into()),
            }
            .normalize()
            .expect("checkout command"),
        )
        .await
        .expect("checkout");
    store
        .execute(
            &SetTaskStateRequest {
                command_id: format!("complete-{suffix}"),
                workspace_id: workspace.into(),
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
        .expect("complete")
        .workspace_sequence
}

async fn setup_reviewed_cycle_pair(store: &TelemetryStore, workspace: &str) -> ReviewedCyclePair {
    let (_, _, sequence) = create_fixture(store, workspace).await;
    let mut cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    for code in ["C01", "C02"] {
        let cycle_path = format!("{sequence}/{code}");
        cursor = store
            .execute(
                &CreateCycleRequest {
                    command_id: format!("create-{code}"),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: cycle_path.clone(),
                    title: format!("Reviewed {code}"),
                    tasks: vec![TaskDefinitionInput {
                        path: format!("{cycle_path}/T01"),
                        title: "Reviewed task".into(),
                        depends_on: Vec::new(),
                    }],
                }
                .normalize()
                .expect("cycle command"),
            )
            .await
            .expect("cycle")
            .workspace_sequence;
        cursor = complete_cycle_task(store, workspace, &cycle_path, cursor, code).await;
    }
    let commit_sha = "d".repeat(40);
    cursor = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "record-reviewed-source".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                target_path: format!("{sequence}/C01/T01"),
                repository: workspace.into(),
                commit_sha: commit_sha.clone(),
            }
            .normalize()
            .expect("record command"),
        )
        .await
        .expect("record commit")
        .workspace_sequence;
    for code in ["C01", "C02"] {
        cursor = store
            .execute(
                &RecordCycleReviewRequest {
                    command_id: format!("review-{code}"),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    cycle_path: format!("{sequence}/{code}"),
                    verdict: HolisticReviewVerdict::Clean,
                    reviewed_commit_sha: commit_sha.clone(),
                    artifact_uri: format!("reviews/{code}.json"),
                    artifact_digest: digest("e"),
                }
                .normalize()
                .expect("review command"),
            )
            .await
            .expect("review")
            .workspace_sequence;
    }
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("reviewed queue");
    let cycles = &queue.projects[0].initiatives[0].sequences[0].cycles;
    ReviewedCyclePair {
        source_cycle_id: cycles[0].entity_id.clone(),
        replacement_cycle_id: cycles[1].entity_id.clone(),
        cursor,
        commit_sha,
    }
}

async fn close_reviewed_cycle(
    store: &TelemetryStore,
    workspace: &str,
    cycle_path: &str,
    commit_sha: &str,
    cursor: i64,
    suffix: &str,
) -> i64 {
    store
        .execute(
            &CloseCycleRequest {
                command_id: format!("close-{suffix}"),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                cycle_path: cycle_path.into(),
                published_commit_sha: commit_sha.into(),
                publication_attestation_uri: format!("attestations/{suffix}.json"),
                publication_attestation_digest: digest("f"),
            }
            .normalize()
            .expect("close command"),
        )
        .await
        .expect("close cycle")
        .workspace_sequence
}

async fn move_reviewed_attribution(
    store: &TelemetryStore,
    workspace: &str,
    pair: &ReviewedCyclePair,
    cursor: i64,
    suffix: &str,
) -> crate::model::RecordResult {
    store
        .execute(
            &SupersedeGitCommitRequest {
                command_id: format!("move-reviewed-{suffix}"),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                repository: workspace.into(),
                commit_sha: pair.commit_sha.clone(),
                replacement: Some(GitCommitReplacementInput {
                    target_path: "P01/I01/S01/C02/T01".into(),
                    commit_sha: pair.commit_sha.clone(),
                }),
                reason: "Correct the reviewed cycle attribution".into(),
            }
            .normalize()
            .expect("supersession command"),
        )
        .await
        .expect("supersede attribution")
}

async fn rebuild_and_assert_review_validity(
    store: &TelemetryStore,
    workspace: &str,
    expected: [bool; 2],
) {
    let connection = store.database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("invalidate projection cursor");
    drop(connection);
    rebuild_projection_if_needed(&store.database)
        .await
        .expect("rebuild projection");
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("rebuilt queue");
    let cycles = &queue.projects[0].initiatives[0].sequences[0].cycles;
    for (cycle, valid) in cycles.iter().zip(expected) {
        assert_eq!(cycle.holistic_review.as_ref().expect("review").valid, valid);
    }
}

#[tokio::test]
async fn supersession_invalidates_both_open_reviewed_cycles_once_and_replays() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/supersession-open-open";
    let pair = setup_reviewed_cycle_pair(&store, workspace).await;
    let moved = move_reviewed_attribution(&store, workspace, &pair, pair.cursor, "open-open").await;
    let EventPayload::GitCommitSuperseded {
        review_invalidations,
        ..
    } = &moved.event.payload
    else {
        panic!("wrong event payload");
    };
    assert_eq!(
        review_invalidations
            .iter()
            .map(|invalidation| invalidation.cycle_id.as_str())
            .collect::<Vec<_>>(),
        [
            pair.source_cycle_id.as_str(),
            pair.replacement_cycle_id.as_str()
        ]
    );
    rebuild_and_assert_review_validity(&store, workspace, [false, false]).await;
}

#[tokio::test]
async fn supersession_from_closed_to_open_invalidates_only_open_review_and_replays() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/supersession-closed-open";
    let pair = setup_reviewed_cycle_pair(&store, workspace).await;
    let cursor = close_reviewed_cycle(
        &store,
        workspace,
        "P01/I01/S01/C01",
        &pair.commit_sha,
        pair.cursor,
        "source",
    )
    .await;
    let moved = move_reviewed_attribution(&store, workspace, &pair, cursor, "closed-open").await;
    let EventPayload::GitCommitSuperseded {
        review_invalidations,
        ..
    } = &moved.event.payload
    else {
        panic!("wrong event payload");
    };
    assert_eq!(review_invalidations.len(), 1);
    assert_eq!(review_invalidations[0].cycle_id, pair.replacement_cycle_id);
    rebuild_and_assert_review_validity(&store, workspace, [true, false]).await;
}

#[tokio::test]
async fn supersession_between_closed_cycles_preserves_both_reviews_and_replays() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/supersession-closed-closed";
    let pair = setup_reviewed_cycle_pair(&store, workspace).await;
    let cursor = close_reviewed_cycle(
        &store,
        workspace,
        "P01/I01/S01/C01",
        &pair.commit_sha,
        pair.cursor,
        "source",
    )
    .await;
    let cursor = close_reviewed_cycle(
        &store,
        workspace,
        "P01/I01/S01/C02",
        &pair.commit_sha,
        cursor,
        "replacement",
    )
    .await;
    let moved = move_reviewed_attribution(&store, workspace, &pair, cursor, "closed-closed").await;
    let EventPayload::GitCommitSuperseded {
        review_invalidations,
        ..
    } = &moved.event.payload
    else {
        panic!("wrong event payload");
    };
    assert!(review_invalidations.is_empty());
    rebuild_and_assert_review_validity(&store, workspace, [true, true]).await;
}

#[tokio::test]
async fn archived_target_rejects_commit_attribution_with_exact_diagnostic() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-commit-archived-target";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let archived = set_archived(
        &store,
        workspace,
        fixture.cursor,
        EntityKind::Task,
        &fixture.task_id,
        true,
        "cmd-archive-commit-target",
    )
    .await
    .expect("archive task");

    let error = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-commit-archived-target".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                target_path: fixture.task_id.clone(),
                repository: workspace.into(),
                commit_sha: "3333333333333333333333333333333333333333".into(),
            }
            .normalize()
            .expect("commit command"),
        )
        .await
        .expect_err("commit attribution to archived task");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Task,
            path,
        } if path == fixture.task_id
    ));
}

#[tokio::test]
async fn archived_ancestor_rejects_descendant_commit_attribution_with_exact_diagnostic() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-commit-archived-ancestor";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let archived = set_archived(
        &store,
        workspace,
        fixture.cursor,
        EntityKind::Cycle,
        &fixture.cycle_id,
        true,
        "cmd-archive-commit-ancestor",
    )
    .await
    .expect("archive cycle");

    let error = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-commit-under-archived-ancestor".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: archived.workspace_sequence,
                target_path: fixture.task_id,
                repository: workspace.into(),
                commit_sha: "4444444444444444444444444444444444444444".into(),
            }
            .normalize()
            .expect("commit command"),
        )
        .await
        .expect_err("commit attribution under archived cycle");

    assert!(matches!(
        error,
        StoreError::ArchivedHierarchyEntity {
            entity_kind: EntityKind::Cycle,
            path,
        } if path == fixture.cycle_id
    ));
}

#[tokio::test]
async fn historical_commits_remain_readable_after_their_entity_is_archived() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-read-archived-commits";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let recorded = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-record-before-archive".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: fixture.cursor,
                target_path: fixture.task_id.clone(),
                repository: workspace.into(),
                commit_sha: "5555555555555555555555555555555555555555".into(),
            }
            .normalize()
            .expect("commit command"),
        )
        .await
        .expect("record commit");
    set_archived(
        &store,
        workspace,
        recorded.workspace_sequence,
        EntityKind::Task,
        &fixture.task_id,
        true,
        "cmd-archive-recorded-task",
    )
    .await
    .expect("archive task");

    let review = store
        .review_commits(
            &ReviewCommitsRequest {
                workspace_id: workspace.into(),
                format: None,
                target_path: fixture.task_id,
            }
            .normalize()
            .expect("review request"),
        )
        .await
        .expect("historical review commits");
    assert_eq!(review.recursive_git_commits.len(), 1);
    assert_eq!(
        review.recursive_git_commits[0].commit_sha,
        "5555555555555555555555555555555555555555"
    );
}

#[tokio::test]
async fn review_commits_roll_up_each_hierarchy_level() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-review";
    let (initiative_id, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let project_id = queue.projects[0].path.clone();
    let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
    let cycle_id = cycle.path.clone();
    let task_id = cycle.tasks[0].path.clone();

    let task_commit = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-task-commit".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                target_path: task_id.clone(),
                repository: workspace.into(),
                commit_sha: "1111111111111111111111111111111111111111".into(),
            }
            .normalize()
            .expect("task commit command"),
        )
        .await
        .expect("task commit");
    store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-cycle-commit".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: task_commit.workspace_sequence,
                target_path: cycle_id.clone(),
                repository: workspace.into(),
                commit_sha: "2222222222222222222222222222222222222222".into(),
            }
            .normalize()
            .expect("cycle commit command"),
        )
        .await
        .expect("cycle commit");

    for (target_path, expected) in [
        (task_id, 1),
        (cycle_id, 2),
        (sequence_id, 2),
        (initiative_id, 2),
        (project_id, 2),
    ] {
        let review = store
            .review_commits(
                &ReviewCommitsRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    target_path,
                }
                .normalize()
                .expect("review request"),
            )
            .await
            .expect("review commits");
        assert_eq!(review.recursive_git_commits.len(), expected);
    }

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let project = &queue.projects[0];
    let initiative = &project.initiatives[0];
    let sequence = &initiative.sequences[0];
    let cycle = &sequence.cycles[0];
    assert!(project.direct_git_commits.is_empty());
    assert!(initiative.direct_git_commits.is_empty());
    assert!(sequence.direct_git_commits.is_empty());
    assert_eq!(cycle.direct_git_commits.len(), 1);
    assert_eq!(cycle.tasks[0].direct_git_commits.len(), 1);
}

#[tokio::test]
async fn task_attribution_then_cycle_attribution_of_same_sha_is_rejected() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-unique-commit";
    let (_, _, sequence_id) = create_fixture(&store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(&store, workspace, &sequence_id, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
    let cycle_internal_id = cycle.entity_id.clone();
    let cycle_id = cycle.path.clone();
    let task_id = cycle.tasks[0].path.clone();
    let shared_sha = "1111111111111111111111111111111111111111";

    let task_commit = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-unique-task-commit".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: queue.as_of_sequence,
                target_path: task_id,
                repository: workspace.into(),
                commit_sha: shared_sha.into(),
            }
            .normalize()
            .expect("task commit command"),
        )
        .await
        .expect("task commit");
    let error = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-duplicate-cycle-commit".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: task_commit.workspace_sequence,
                target_path: cycle_id.clone(),
                repository: workspace.into(),
                commit_sha: shared_sha.into(),
            }
            .normalize()
            .expect("cycle commit command"),
        )
        .await
        .expect_err("duplicate attribution");
    assert!(matches!(
        error,
        StoreError::InvalidHierarchyTransition { path, .. } if path == cycle_id
    ));

    store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-rebased-cycle-commit".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: task_commit.workspace_sequence,
                target_path: cycle_id,
                repository: workspace.into(),
                commit_sha: "2222222222222222222222222222222222222222".into(),
            }
            .normalize()
            .expect("rebased cycle commit command"),
        )
        .await
        .expect("distinct rebased commit");

    let connection = store.database.connect().expect("connection");
    let schema_duplicate = connection
        .execute(
            "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(cycle_internal_id),
                Value::Text(workspace.into()),
                Value::Text("cycle".into()),
                Value::Text(workspace.into()),
                Value::Text(shared_sha.into()),
                Value::Text("schema-probe".into()),
                Value::Integer(task_commit.workspace_sequence + 2),
            ],
        )
        .await;
    assert!(
        schema_duplicate.is_err(),
        "schema must reject duplicate attribution"
    );
}

#[tokio::test]
async fn git_commit_supersession_replaces_moves_and_retires_current_attribution() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-correct-attribution";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let wrong_sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let corrected_sha = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    let recorded = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-record-wrong-sha".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: fixture.cursor,
                target_path: fixture.task_id.clone(),
                repository: workspace.into(),
                commit_sha: wrong_sha.into(),
            }
            .normalize()
            .expect("record command"),
        )
        .await
        .expect("record wrong attribution");
    let corrected_request = SupersedeGitCommitRequest {
        command_id: "cmd-correct-sha".into(),
        workspace_id: workspace.into(),
        actor_workspace_id: Some("/coordinator-crate".into()),
        expected_workspace_sequence: recorded.workspace_sequence,
        repository: workspace.into(),
        commit_sha: wrong_sha.into(),
        replacement: Some(GitCommitReplacementInput {
            target_path: fixture.task_id.clone(),
            commit_sha: corrected_sha.into(),
        }),
        reason: "The agent reported the pre-commit object ID".into(),
    };
    let corrected = store
        .execute(
            &corrected_request
                .clone()
                .normalize()
                .expect("correction command"),
        )
        .await
        .expect("correct attribution");
    assert!(matches!(
        &corrected.event.payload,
        EventPayload::GitCommitSuperseded {
            previous,
            replacement: Some(replacement),
            reason,
            ..
        } if previous.entity_kind == EntityKind::Task
            && previous.commit.commit_sha == wrong_sha
            && replacement.entity_kind == EntityKind::Task
            && replacement.commit.commit_sha == corrected_sha
            && reason == "The agent reported the pre-commit object ID"
    ));

    let replayed = store
        .execute(
            &corrected_request
                .normalize()
                .expect("replayed correction command"),
        )
        .await
        .expect("replay correction");
    assert_eq!(replayed.event.event_id, corrected.event.event_id);
    assert_eq!(replayed.workspace_sequence, corrected.workspace_sequence);

    assert_corrected_task_attribution(&store, workspace, &fixture.task_id, corrected_sha).await;

    let moved_sequence = move_git_attribution_and_rebuild(
        &store,
        workspace,
        &fixture,
        corrected_sha,
        corrected.workspace_sequence,
    )
    .await;
    retire_git_attribution(
        &store,
        workspace,
        fixture.cycle_id,
        corrected_sha,
        moved_sequence,
    )
    .await;
}

async fn assert_corrected_task_attribution(
    store: &TelemetryStore,
    workspace: &str,
    task_id: &str,
    corrected_sha: &str,
) {
    let task_review = store
        .review_commits(
            &ReviewCommitsRequest {
                workspace_id: workspace.into(),
                format: None,
                target_path: task_id.into(),
            }
            .normalize()
            .expect("task review request"),
        )
        .await
        .expect("task review");
    assert_eq!(task_review.recursive_git_commits.len(), 1);
    assert_eq!(
        task_review.recursive_git_commits[0].commit_sha,
        corrected_sha
    );
    assert_eq!(
        task_review.recursive_git_commits[0].recorded_by_workspace_id,
        "/coordinator-crate"
    );
}

async fn move_git_attribution_and_rebuild(
    store: &TelemetryStore,
    workspace: &str,
    fixture: &HierarchyFixture,
    corrected_sha: &str,
    expected_workspace_sequence: i64,
) -> i64 {
    let moved = store
        .execute(
            &SupersedeGitCommitRequest {
                command_id: "cmd-move-corrected-sha".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence,
                repository: workspace.into(),
                commit_sha: corrected_sha.into(),
                replacement: Some(GitCommitReplacementInput {
                    target_path: fixture.cycle_id.clone(),
                    commit_sha: corrected_sha.into(),
                }),
                reason: "The commit belongs to the cycle integration span".into(),
            }
            .normalize()
            .expect("move command"),
        )
        .await
        .expect("move attribution");
    let connection = store.database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<Value>::new(),
        )
        .await
        .expect("invalidate projection cursor");
    drop(connection);
    rebuild_projection_if_needed(&store.database)
        .await
        .expect("rebuild projection");
    let task_review = store
        .review_commits(
            &ReviewCommitsRequest {
                workspace_id: workspace.into(),
                format: None,
                target_path: fixture.task_id.clone(),
            }
            .normalize()
            .expect("task review request"),
        )
        .await
        .expect("task review");
    assert!(task_review.recursive_git_commits.is_empty());
    let cycle_review = store
        .review_commits(
            &ReviewCommitsRequest {
                workspace_id: workspace.into(),
                format: None,
                target_path: fixture.cycle_id.clone(),
            }
            .normalize()
            .expect("cycle review request"),
        )
        .await
        .expect("cycle review");
    assert_eq!(cycle_review.recursive_git_commits.len(), 1);
    assert_eq!(
        cycle_review.recursive_git_commits[0].commit_sha,
        corrected_sha
    );
    assert_eq!(
        cycle_review.recursive_git_commits[0].attributed_entity_kind,
        EntityKind::Cycle
    );
    moved.workspace_sequence
}

async fn retire_git_attribution(
    store: &TelemetryStore,
    workspace: &str,
    cycle_id: String,
    corrected_sha: &str,
    expected_workspace_sequence: i64,
) {
    let retired = store
        .execute(
            &SupersedeGitCommitRequest {
                command_id: "cmd-retire-corrected-sha".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence,
                repository: workspace.into(),
                commit_sha: corrected_sha.into(),
                replacement: None,
                reason: "The commit is outside the reviewed cycle range".into(),
            }
            .normalize()
            .expect("retire command"),
        )
        .await
        .expect("retire attribution");
    let cycle_review = store
        .review_commits(
            &ReviewCommitsRequest {
                workspace_id: workspace.into(),
                format: None,
                target_path: cycle_id,
            }
            .normalize()
            .expect("cycle review request"),
        )
        .await
        .expect("cycle review");
    assert!(cycle_review.recursive_git_commits.is_empty());
    let timeline = store
        .timeline(
            &TimelineRequest {
                workspace_id: workspace.into(),
                format: None,
                subject_path: None,
                limit: Some(100),
            }
            .normalize()
            .expect("timeline request"),
        )
        .await
        .expect("timeline");
    let corrections = timeline
        .iter()
        .filter(|event| matches!(&event.payload, EventPayload::GitCommitSuperseded { .. }))
        .count();
    assert_eq!(corrections, 3);
    assert_eq!(
        retired.workspace_sequence,
        timeline.last().expect("last event").sequence
    );
}

#[tokio::test]
async fn git_commit_supersession_rejects_missing_and_noop_attributions() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/repo-reject-correction";
    let fixture = create_hierarchy_fixture(&store, workspace).await;
    let sha = "cccccccccccccccccccccccccccccccccccccccc";

    let missing = store
        .execute(
            &SupersedeGitCommitRequest {
                command_id: "cmd-correct-missing-sha".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: fixture.cursor,
                repository: workspace.into(),
                commit_sha: sha.into(),
                replacement: None,
                reason: "Remove bad attribution".into(),
            }
            .normalize()
            .expect("missing correction command"),
        )
        .await
        .expect_err("missing attribution");
    assert!(
        matches!(missing, StoreError::InvalidTransition(message) if message.contains("no current attribution"))
    );

    let recorded = store
        .execute(
            &RecordGitCommitRequest {
                command_id: "cmd-record-before-noop".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: fixture.cursor,
                target_path: fixture.task_id.clone(),
                repository: workspace.into(),
                commit_sha: sha.into(),
            }
            .normalize()
            .expect("record command"),
        )
        .await
        .expect("record attribution");
    let noop = store
        .execute(
            &SupersedeGitCommitRequest {
                command_id: "cmd-noop-correction".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: recorded.workspace_sequence,
                repository: workspace.into(),
                commit_sha: sha.into(),
                replacement: Some(GitCommitReplacementInput {
                    target_path: fixture.task_id,
                    commit_sha: sha.into(),
                }),
                reason: "No actual change".into(),
            }
            .normalize()
            .expect("no-op correction command"),
        )
        .await
        .expect_err("no-op attribution correction");
    assert!(matches!(
        noop,
        StoreError::InvalidHierarchyTransition { path, reason }
            if path == "P01/I01/S01/C01/T01" && reason.contains("must change")
    ));
}
