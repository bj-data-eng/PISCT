use std::{path::Path, process::Command};

use uuid::Uuid;

use crate::model::{
    CloseCycleRequest, EventPayload, HolisticReviewVerdict, RecordCycleReviewRequest,
};
use crate::{
    ApplyRepositoryHistoryImportRequest, AuthoredRepositoryHistoryImport, CreateInitiativeRequest,
    CreateProjectRequest, EventKind, HistoryCycleInput, HistoryGitCommitInput,
    HistoryInitiativeInput, HistoryProjectInput, HistorySequenceInput, HistorySpecRevisionInput,
    HistoryTaskInput, ImmutableImportAction, ImportAction, ImportedTaskState,
    PreviewRepositoryHistoryImportRequest, ReviewCommitsRequest, StoreError, TelemetryStore,
};

#[test]
fn format_two_history_import_manifest_is_not_deserializable() {
    let authored = serde_json::json!({
        "format_version": 2,
        "projects": [],
        "git_commits": []
    });

    assert!(
        serde_json::from_value::<AuthoredRepositoryHistoryImport>(authored).is_err(),
        "manifest format 2 must be rejected during deserialization"
    );
}

#[test]
fn authored_history_import_structs_reject_unknown_fields() {
    let (repository, commit_sha) = temporary_repository();
    let authored = manifest(&repository, &commit_sha);
    let authored_value = serde_json::to_value(&authored).expect("serialize authored manifest");
    let mut cases = vec![{
        let mut value = authored_value.clone();
        value["unknown_manifest_field"] = serde_json::json!(true);
        value
    }];
    for pointer in [
        "/projects/0",
        "/projects/0/initiatives/0",
        "/projects/0/initiatives/0/spec_revisions/0",
        "/projects/0/initiatives/0/sequences/0",
        "/projects/0/initiatives/0/sequences/0/cycles/0",
        "/projects/0/initiatives/0/sequences/0/cycles/0/tasks/0",
        "/git_commits/0",
    ] {
        let mut value = authored_value.clone();
        value.pointer_mut(pointer).expect("authored object exists")["unknown_nested_field"] =
            serde_json::json!(true);
        cases.push(value);
    }
    for value in cases {
        assert!(
            serde_json::from_value::<AuthoredRepositoryHistoryImport>(value).is_err(),
            "unknown authored fields must be rejected"
        );
    }

    let mut preview = serde_json::json!({
        "workspace_id": "/unknown-preview-field",
        "manifest": authored.clone(),
    });
    preview["unknown_preview_field"] = serde_json::json!(true);
    assert!(
        serde_json::from_value::<PreviewRepositoryHistoryImportRequest>(preview).is_err(),
        "unknown preview fields must be rejected"
    );

    let mut apply = serde_json::json!({
        "command_id": "unknown-apply-field",
        "workspace_id": "/unknown-apply-field",
        "actor_workspace_id": null,
        "expected_workspace_sequence": 0,
        "preview_digest": format!("sha256:{}", "0".repeat(64)),
        "manifest": authored,
    });
    apply["unknown_apply_field"] = serde_json::json!(true);
    assert!(
        serde_json::from_value::<ApplyRepositoryHistoryImportRequest>(apply).is_err(),
        "unknown apply fields must be rejected"
    );
    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[test]
fn authored_git_source_metadata_is_not_deserializable() {
    let authored = serde_json::json!({
        "action": "create",
        "target_path": "P01/I01/S01/C01/T01",
        "repository": "/repository",
        "commit_sha": "a".repeat(40),
        "source": {
            "author_time_ms": 1,
            "committer_time_ms": 2
        }
    });

    assert!(
        serde_json::from_value::<HistoryGitCommitInput>(authored).is_err(),
        "authored Git source metadata must be rejected"
    );
}

#[test]
fn specification_revision_update_is_not_deserializable() {
    let revision = serde_json::json!({
        "action": "update",
        "revision_path": "P01/I01/V01",
        "artifact_uri": "plans/specs/I01.md",
        "artifact_digest": format!("sha256:{}", "a".repeat(64))
    });
    assert!(
        serde_json::from_value::<HistorySpecRevisionInput>(revision).is_err(),
        "immutable specification revision updates must be rejected"
    );
}

#[test]
fn git_attribution_update_is_not_deserializable() {
    let git_commit = serde_json::json!({
        "action": "update",
        "target_path": "P01/I01/S01/C01/T01",
        "repository": "/repository",
        "commit_sha": "a".repeat(40)
    });
    assert!(
        serde_json::from_value::<HistoryGitCommitInput>(git_commit).is_err(),
        "immutable Git attribution updates must be rejected"
    );
}

#[tokio::test]
async fn history_import_startup_rejects_schema_six_without_migration() {
    let root = std::env::temp_dir().join(format!("surgeist-schema-six-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).expect("create schema test root");
    let database_path = root.join("telemetry.db");
    let database = turso::Builder::new_local(database_path.to_string_lossy().as_ref())
        .build()
        .await
        .expect("open raw database");
    let connection = database.connect().expect("connection");
    connection
        .execute_batch(
            "CREATE TABLE telemetry_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO telemetry_meta (key, value) VALUES ('schema_version', '6');",
        )
        .await
        .expect("create schema six marker");
    drop(connection);
    drop(database);

    let error = TelemetryStore::open(&database_path)
        .await
        .expect_err("schema six must be rejected");
    assert!(matches!(
        error,
        StoreError::UnsupportedSchema {
            ref found,
            expected: "9"
        } if found == "6"
    ));

    std::fs::remove_dir_all(root).expect("remove schema test root");
}

fn run_git(repository: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(arguments)
        .env("GIT_AUTHOR_NAME", "Surgeist Test")
        .env("GIT_AUTHOR_EMAIL", "surgeist@example.invalid")
        .env("GIT_COMMITTER_NAME", "Surgeist Test")
        .env("GIT_COMMITTER_EMAIL", "surgeist@example.invalid")
        .output()
        .expect("run Git");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("Git output is UTF-8")
        .trim()
        .to_owned()
}

fn temporary_repository() -> (std::path::PathBuf, String) {
    let repository =
        std::env::temp_dir().join(format!("surgeist-history-import-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&repository).expect("create repository");
    run_git(&repository, &["init", "--quiet"]);
    std::fs::write(repository.join("evidence.txt"), "historical evidence\n")
        .expect("write evidence");
    run_git(&repository, &["add", "evidence.txt"]);
    run_git(
        &repository,
        &[
            "commit",
            "--quiet",
            "-m",
            "feat(agent): historical evidence",
        ],
    );
    let commit = run_git(&repository, &["rev-parse", "HEAD"]);
    (repository, commit)
}

fn temporary_repository_with_distinct_git_dates() -> (std::path::PathBuf, String) {
    let repository =
        std::env::temp_dir().join(format!("surgeist-history-dates-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&repository).expect("create repository");
    run_git(&repository, &["init", "--quiet"]);
    let output = Command::new("git")
        .arg("-C")
        .arg(&repository)
        .args([
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "chore(agent): timestamp evidence",
        ])
        .env("GIT_AUTHOR_NAME", "Surgeist Test")
        .env("GIT_AUTHOR_EMAIL", "surgeist@example.invalid")
        .env("GIT_AUTHOR_DATE", "2001-09-09T01:46:40Z")
        .env("GIT_COMMITTER_NAME", "Surgeist Test")
        .env("GIT_COMMITTER_EMAIL", "surgeist@example.invalid")
        .env("GIT_COMMITTER_DATE", "2001-09-09T01:48:20Z")
        .output()
        .expect("create dated commit");
    assert!(
        output.status.success(),
        "dated commit failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let commit = run_git(&repository, &["rev-parse", "HEAD"]);
    (repository, commit)
}

fn temporary_repository_with_commits(count: usize) -> (std::path::PathBuf, Vec<String>) {
    let repository =
        std::env::temp_dir().join(format!("surgeist-history-batch-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&repository).expect("create repository");
    run_git(&repository, &["init", "--quiet"]);
    for index in 0..count {
        run_git(
            &repository,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                &format!("chore(agent): historical commit {index}"),
            ],
        );
    }
    let commits = run_git(&repository, &["rev-list", "--reverse", "HEAD"])
        .lines()
        .map(str::to_owned)
        .collect();
    (repository, commits)
}

fn manifest(repository: &Path, commit_sha: &str) -> AuthoredRepositoryHistoryImport {
    AuthoredRepositoryHistoryImport {
        format_version: 3,
        projects: vec![HistoryProjectInput {
            action: ImportAction::Match,
            current_path: Some("P01".into()),
            path: "P01".into(),
            title: "Repository history".into(),
            repository: repository.to_string_lossy().into_owned(),
            archived: false,
            spec_revisions: Vec::new(),
            initiatives: vec![HistoryInitiativeInput {
                action: ImportAction::Create,
                current_path: None,
                path: "P01/I01".into(),
                title: "Imported work".into(),
                archived: false,
                spec_revisions: vec![HistorySpecRevisionInput {
                    action: ImmutableImportAction::Create,
                    revision_path: "P01/I01/V01".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: format!("sha256:{}", "a".repeat(64)),
                }],
                sequences: vec![HistorySequenceInput {
                    action: ImportAction::Create,
                    current_path: None,
                    path: "P01/I01/S01".into(),
                    title: "Import sequence".into(),
                    spec_revision_path: "P01/I01/V01".into(),
                    archived: false,
                    cycles: vec![HistoryCycleInput {
                        action: ImportAction::Create,
                        current_path: None,
                        path: "P01/I01/S01/C01".into(),
                        title: "Historical cycle".into(),
                        spec_revision_path: "P01/I01/V01".into(),
                        archived: false,
                        tasks: vec![HistoryTaskInput {
                            action: ImportAction::Create,
                            current_path: None,
                            path: "P01/I01/S01/C01/T01".into(),
                            title: "Historical task".into(),
                            state: ImportedTaskState::Completed,
                            archived: false,
                            depends_on: Vec::new(),
                        }],
                    }],
                }],
            }],
        }],
        git_commits: vec![HistoryGitCommitInput {
            action: ImmutableImportAction::Create,
            target_path: "P01/I01/S01/C01/T01".into(),
            repository: repository.to_string_lossy().into_owned(),
            commit_sha: commit_sha.into(),
        }],
    }
}

fn matching_manifest(repository: &Path, commit_sha: &str) -> AuthoredRepositoryHistoryImport {
    matching_version(manifest(repository, commit_sha))
}

fn matching_version(
    mut authored: AuthoredRepositoryHistoryImport,
) -> AuthoredRepositoryHistoryImport {
    for project in &mut authored.projects {
        project.action = ImportAction::Match;
        project.current_path = Some(project.path.clone());
        for revision in &mut project.spec_revisions {
            revision.action = ImmutableImportAction::Match;
        }
        for initiative in &mut project.initiatives {
            initiative.action = ImportAction::Match;
            initiative.current_path = Some(initiative.path.clone());
            for revision in &mut initiative.spec_revisions {
                revision.action = ImmutableImportAction::Match;
            }
            for sequence in &mut initiative.sequences {
                sequence.action = ImportAction::Match;
                sequence.current_path = Some(sequence.path.clone());
                for cycle in &mut sequence.cycles {
                    cycle.action = ImportAction::Match;
                    cycle.current_path = Some(cycle.path.clone());
                    for task in &mut cycle.tasks {
                        task.action = ImportAction::Match;
                        task.current_path = Some(task.path.clone());
                    }
                }
            }
        }
    }
    for commit in &mut authored.git_commits {
        commit.action = ImmutableImportAction::Match;
    }
    authored
}

fn two_cycle_manifest(repository: &Path, commit_sha: &str) -> AuthoredRepositoryHistoryImport {
    let mut authored = manifest(repository, commit_sha);
    let first = &mut authored.projects[0].initiatives[0].sequences[0].cycles[0];
    first.tasks.push(HistoryTaskInput {
        action: ImportAction::Create,
        current_path: None,
        path: "P01/I01/S01/C01/T02".into(),
        title: "Historical dependent".into(),
        state: ImportedTaskState::Completed,
        archived: false,
        depends_on: vec!["P01/I01/S01/C01/T01".into()],
    });
    let mut second = first.clone();
    second.path = "P01/I01/S01/C02".into();
    second.title = "Second historical cycle".into();
    for task in &mut second.tasks {
        task.path = task.path.replace("/C01/", "/C02/");
        task.depends_on = task
            .depends_on
            .iter()
            .map(|path| path.replace("/C01/", "/C02/"))
            .collect();
    }
    authored.projects[0].initiatives[0].sequences[0]
        .cycles
        .push(second);
    authored
}

async fn record_import_review(
    store: &TelemetryStore,
    workspace: &str,
    cycle_path: &str,
    cursor: i64,
    suffix: &str,
) -> i64 {
    store
        .execute(
            &RecordCycleReviewRequest {
                command_id: format!("review-import-{suffix}"),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                cycle_path: cycle_path.into(),
                verdict: HolisticReviewVerdict::Clean,
                reviewed_commit_sha: "f".repeat(40),
                artifact_uri: format!("reviews/{suffix}.json"),
                artifact_digest: format!("sha256:{}", "b".repeat(64)),
            }
            .normalize()
            .expect("review command"),
        )
        .await
        .expect("record review")
        .workspace_sequence
}

async fn close_import_cycle(
    store: &TelemetryStore,
    workspace: &str,
    cycle_path: &str,
    cursor: i64,
    suffix: &str,
) -> i64 {
    store
        .execute(
            &CloseCycleRequest {
                command_id: format!("close-import-{suffix}"),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                cycle_path: cycle_path.into(),
                published_commit_sha: "f".repeat(40),
                publication_attestation_uri: format!("attestations/{suffix}.json"),
                publication_attestation_digest: format!("sha256:{}", "c".repeat(64)),
            }
            .normalize()
            .expect("close command"),
        )
        .await
        .expect("close cycle")
        .workspace_sequence
}

async fn seed_imported_history(
    store: &TelemetryStore,
    workspace: &str,
    repository: &Path,
    commit_sha: &str,
    two_cycles: bool,
) -> AuthoredRepositoryHistoryImport {
    store
        .execute(
            &CreateProjectRequest {
                command_id: format!("register-{workspace}"),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let authored = if two_cycles {
        two_cycle_manifest(repository, commit_sha)
    } else {
        manifest(repository, commit_sha)
    };
    apply_manifest(store, workspace, "seed-imported-history", authored.clone()).await;
    matching_version(authored)
}

async fn assert_closed_import_rejected(
    store: &TelemetryStore,
    workspace: &str,
    manifest: AuthoredRepositoryHistoryImport,
    expected_location: &str,
) {
    let before = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue before rejection");
    let event_count = store.recent_events(100).await.expect("events").len();
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: manifest.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(!preview.applicable, "closed subtree preview was applicable");
    assert!(preview.issues.iter().any(|issue| {
        issue.code == crate::ImportIssueCode::ActionConflict
            && issue.location == expected_location
            && issue.message.contains("closed")
    }));
    let error = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "reject-closed-import".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: before.as_of_sequence,
                preview_digest: format!("sha256:{}", "0".repeat(64)),
                manifest,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect_err("closed subtree apply");
    assert!(matches!(
        error,
        StoreError::RepositoryHistoryImportRejected(issues)
            if issues.iter().any(|issue| issue.message.contains("closed"))
    ));
    assert_eq!(
        store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue after rejection"),
        before
    );
    assert_eq!(
        store.recent_events(100).await.expect("events").len(),
        event_count
    );
}

async fn close_seeded_cycle(store: &TelemetryStore, workspace: &str) -> i64 {
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("seeded queue");
    let cycle_path = queue.projects[0].initiatives[0].sequences[0].cycles[0]
        .path
        .clone();
    let reviewed = record_import_review(
        store,
        workspace,
        &cycle_path,
        queue.as_of_sequence,
        "closed",
    )
    .await;
    close_import_cycle(store, workspace, &cycle_path, reviewed, "closed").await
}

#[tokio::test]
async fn closed_history_import_reuses_exact_subtree_without_effects() {
    let (repository, commits) = temporary_repository_with_commits(2);
    let workspace = "/history-import-closed-reuse";
    let store = TelemetryStore::open_memory().await.expect("store");
    let matching = seed_imported_history(&store, workspace, &repository, &commits[0], true).await;
    close_seeded_cycle(&store, workspace).await;

    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: matching.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    assert_eq!(preview.effects.entities_created, 0);
    assert_eq!(preview.effects.entities_updated, 0);
    assert_eq!(preview.effects.git_commits_created, 0);
    let applied = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-closed-exact-reuse".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: preview.based_on_workspace_sequence,
                preview_digest: preview.preview_digest.expect("digest"),
                manifest: matching,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect("apply exact reuse");
    let EventPayload::RepositoryHistoryImported {
        review_invalidations,
        ..
    } = &applied.event.payload
    else {
        panic!("wrong import event");
    };
    assert!(review_invalidations.is_empty());
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue after exact reuse");
    let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
    assert!(cycle.closure.is_some());
    assert!(cycle.holistic_review.as_ref().expect("review").valid);

    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn closed_history_import_rejects_task_creation_in_preview_and_apply() {
    let (repository, commits) = temporary_repository_with_commits(2);
    let workspace = "/history-import-closed-task-create";
    let store = TelemetryStore::open_memory().await.expect("store");
    let mut authored =
        seed_imported_history(&store, workspace, &repository, &commits[0], true).await;
    close_seeded_cycle(&store, workspace).await;
    authored.projects[0].initiatives[0].sequences[0].cycles[0]
        .tasks
        .push(HistoryTaskInput {
            action: ImportAction::Create,
            current_path: None,
            path: "P01/I01/S01/C01/T03".into(),
            title: "Late historical task".into(),
            state: ImportedTaskState::Completed,
            archived: false,
            depends_on: Vec::new(),
        });

    assert_closed_import_rejected(
        &store,
        workspace,
        authored,
        "projects[0].initiatives[0].sequences[0].cycles[0].tasks[2]",
    )
    .await;
    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn closed_history_import_rejects_cycle_and_task_updates() {
    let (repository, commits) = temporary_repository_with_commits(2);
    for (workspace, location, mutate_cycle) in [
        (
            "/history-import-closed-cycle-update",
            "projects[0].initiatives[0].sequences[0].cycles[0]",
            true,
        ),
        (
            "/history-import-closed-task-update",
            "projects[0].initiatives[0].sequences[0].cycles[0].tasks[0]",
            false,
        ),
    ] {
        let store = TelemetryStore::open_memory().await.expect("store");
        let mut authored =
            seed_imported_history(&store, workspace, &repository, &commits[0], true).await;
        close_seeded_cycle(&store, workspace).await;
        let cycle = &mut authored.projects[0].initiatives[0].sequences[0].cycles[0];
        if mutate_cycle {
            cycle.action = ImportAction::Update;
            cycle.title = "Changed closed cycle".into();
        } else {
            cycle.tasks[0].action = ImportAction::Update;
            cycle.tasks[0].title = "Changed closed task".into();
        }
        assert_closed_import_rejected(&store, workspace, authored, location).await;
    }
    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn closed_history_import_rejects_dependency_and_attribution_changes() {
    let (repository, commits) = temporary_repository_with_commits(2);
    for (workspace, location, change_dependency) in [
        (
            "/history-import-closed-dependency",
            "projects[0].initiatives[0].sequences[0].cycles[0].tasks[1]",
            true,
        ),
        (
            "/history-import-closed-attribution",
            "git_commits[1]",
            false,
        ),
    ] {
        let store = TelemetryStore::open_memory().await.expect("store");
        let mut authored =
            seed_imported_history(&store, workspace, &repository, &commits[0], true).await;
        close_seeded_cycle(&store, workspace).await;
        if change_dependency {
            let task = &mut authored.projects[0].initiatives[0].sequences[0].cycles[0].tasks[1];
            task.action = ImportAction::Update;
            task.depends_on.clear();
        } else {
            authored.git_commits.push(HistoryGitCommitInput {
                action: ImmutableImportAction::Create,
                target_path: "P01/I01/S01/C01/T01".into(),
                repository: repository.to_string_lossy().into_owned(),
                commit_sha: commits[1].clone(),
            });
        }
        assert_closed_import_rejected(&store, workspace, authored, location).await;
    }
    std::fs::remove_dir_all(repository).expect("remove repository");
}

async fn reset_projection_cursor(database_path: &Path) {
    let database = turso::Builder::new_local(database_path.to_string_lossy().as_ref())
        .experimental_multiprocess_wal(true)
        .build()
        .await
        .expect("open raw database");
    let connection = database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("invalidate projection");
}

#[tokio::test]
async fn history_import_invalidates_multiple_open_reviews_once_and_replays() {
    let (repository, commits) = temporary_repository_with_commits(2);
    let root = std::env::temp_dir().join(format!("surgeist-import-reviews-{}", Uuid::now_v7()));
    let database_path = root.join("telemetry.db");
    let workspace = "/history-import-multiple-reviews";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    let mut authored =
        seed_imported_history(&store, workspace, &repository, &commits[0], true).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("seeded queue");
    let cycles = &queue.projects[0].initiatives[0].sequences[0].cycles;
    let expected_cycle_ids = [cycles[0].entity_id.clone(), cycles[1].entity_id.clone()];
    let mut cursor = queue.as_of_sequence;
    for (index, cycle) in cycles.iter().enumerate() {
        cursor = record_import_review(
            &store,
            workspace,
            &cycle.path,
            cursor,
            &format!("multi-{index}"),
        )
        .await;
    }
    for cycle in &mut authored.projects[0].initiatives[0].sequences[0].cycles {
        cycle.tasks[0].action = ImportAction::Update;
        cycle.tasks[0].title.push_str(" revised");
    }
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    let applied = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-multiple-review-invalidations".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                preview_digest: preview.preview_digest.expect("digest"),
                manifest: authored,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect("apply");
    let EventPayload::RepositoryHistoryImported {
        review_invalidations,
        ..
    } = &applied.event.payload
    else {
        panic!("wrong import event");
    };
    assert_eq!(
        review_invalidations
            .iter()
            .map(|invalidation| invalidation.cycle_id.as_str())
            .collect::<Vec<_>>(),
        expected_cycle_ids
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    let expected = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("invalidated queue");
    for cycle in &expected.projects[0].initiatives[0].sequences[0].cycles {
        let review = cycle.holistic_review.as_ref().expect("review");
        assert!(!review.valid);
        assert_eq!(
            review.invalidated_sequence,
            Some(applied.workspace_sequence)
        );
    }
    drop(store);
    reset_projection_cursor(&database_path).await;
    let reopened = TelemetryStore::open(&database_path)
        .await
        .expect("reopen store");
    assert_eq!(
        reopened
            .work_queue_for_workspace(workspace)
            .await
            .expect("replayed queue"),
        expected
    );
    drop(reopened);
    std::fs::remove_dir_all(repository).expect("remove repository");
    std::fs::remove_dir_all(root).expect("remove database root");
}

#[tokio::test]
async fn history_import_apply_rechecks_closure_after_preview() {
    let (repository, commits) = temporary_repository_with_commits(2);
    let workspace = "/history-import-close-after-preview";
    let store = TelemetryStore::open_memory().await.expect("store");
    let mut authored =
        seed_imported_history(&store, workspace, &repository, &commits[0], false).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("seeded queue");
    let cycle_path = queue.projects[0].initiatives[0].sequences[0].cycles[0]
        .path
        .clone();
    let reviewed = record_import_review(
        &store,
        workspace,
        &cycle_path,
        queue.as_of_sequence,
        "before-close",
    )
    .await;
    authored.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0].action =
        ImportAction::Update;
    authored.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0]
        .title
        .push_str(" revised");
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    let closed =
        close_import_cycle(&store, workspace, &cycle_path, reviewed, "after-preview").await;
    let before = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("closed queue");
    let error = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-after-cycle-close".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: closed,
                preview_digest: preview.preview_digest.expect("digest"),
                manifest: authored,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect_err("apply after close");
    assert!(matches!(
        error,
        StoreError::RepositoryHistoryImportRejected(issues)
            if issues.iter().any(|issue| issue.message.contains("closed"))
    ));
    assert_eq!(
        store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue after rejection"),
        before
    );
    std::fs::remove_dir_all(repository).expect("remove repository");
}

async fn apply_manifest(
    store: &TelemetryStore,
    workspace: &str,
    command_id: &str,
    manifest: AuthoredRepositoryHistoryImport,
) {
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: manifest.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: command_id.into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: preview.based_on_workspace_sequence,
                preview_digest: preview.preview_digest.expect("preview digest"),
                manifest,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect("apply manifest");
}

#[tokio::test]
async fn git_attribution_conflict_reports_only_canonical_paths() {
    let (repository, commit_sha) = temporary_repository();
    let workspace = "/history-import-path-error";
    let store = TelemetryStore::open_memory().await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-path-error-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    apply_manifest(
        &store,
        workspace,
        "apply-path-error-history",
        manifest(&repository, &commit_sha),
    )
    .await;

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
    let task = &cycle.tasks[0];
    let hidden_ids = [cycle.entity_id.clone(), task.entity_id.clone()];
    let mut conflicting = matching_manifest(&repository, &commit_sha);
    conflicting.git_commits[0]
        .target_path
        .clone_from(&cycle.path);
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: conflicting,
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(!preview.applicable);
    let issue = preview
        .issues
        .iter()
        .find(|issue| issue.code == crate::ImportIssueCode::DuplicateGitAttribution)
        .expect("Git attribution issue");
    assert!(issue.message.contains(&task.path));
    assert!(issue.message.contains(&cycle.path));
    assert!(
        hidden_ids
            .iter()
            .all(|entity_id| !issue.message.contains(entity_id)),
        "import issue leaked an internal hierarchy ID"
    );

    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn parent_path_update_resolves_nested_current_paths_and_replays() {
    let (repository, commit_sha) = temporary_repository();
    let root =
        std::env::temp_dir().join(format!("surgeist-history-parent-update-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).expect("create test root");
    let database_path = root.join("telemetry.db");
    let workspace = "/history-import-parent-update";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-parent-update-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    apply_manifest(
        &store,
        workspace,
        "apply-initial-parent-update-history",
        manifest(&repository, &commit_sha),
    )
    .await;

    let mut updated = manifest(&repository, &commit_sha);
    let project = &mut updated.projects[0];
    let initiative = &mut project.initiatives[0];
    initiative.action = ImportAction::Update;
    initiative.current_path = Some("P01/I01".into());
    initiative.path = "P01/I02".into();
    initiative.title = "Imported work renamed".into();
    initiative.spec_revisions[0].action = ImmutableImportAction::Match;
    initiative.spec_revisions[0].revision_path = "P01/I02/V01".into();
    let sequence = &mut initiative.sequences[0];
    sequence.action = ImportAction::Match;
    sequence.current_path = Some("P01/I01/S01".into());
    sequence.path = "P01/I02/S01".into();
    sequence.spec_revision_path = "P01/I02/V01".into();
    let cycle = &mut sequence.cycles[0];
    cycle.action = ImportAction::Match;
    cycle.current_path = Some("P01/I01/S01/C01".into());
    cycle.path = "P01/I02/S01/C01".into();
    cycle.spec_revision_path = "P01/I02/V01".into();
    let task = &mut cycle.tasks[0];
    task.action = ImportAction::Update;
    task.current_path = Some("P01/I01/S01/C01/T01".into());
    task.path = "P01/I02/S01/C01/T01".into();
    task.title = "Historical task retitled".into();
    updated.git_commits[0].action = ImmutableImportAction::Match;
    updated.git_commits[0].target_path = "P01/I02/S01/C01/T01".into();

    apply_manifest(&store, workspace, "apply-parent-update-history", updated).await;
    let expected = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("updated queue");
    let initiative = &expected.projects[0].initiatives[0];
    assert_eq!(initiative.path, "P01/I02");
    assert_eq!(initiative.title, "Imported work renamed");
    let sequence = &initiative.sequences[0];
    assert_eq!(sequence.path, "P01/I02/S01");
    let cycle = &sequence.cycles[0];
    assert_eq!(cycle.path, "P01/I02/S01/C01");
    assert_eq!(cycle.tasks[0].path, "P01/I02/S01/C01/T01");
    assert_eq!(cycle.tasks[0].title, "Historical task retitled");
    drop(store);
    std::fs::remove_dir_all(&repository).expect("remove source Git repository");

    let database = turso::Builder::new_local(database_path.to_string_lossy().as_ref())
        .experimental_multiprocess_wal(true)
        .build()
        .await
        .expect("open raw database");
    let connection = database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("invalidate projection");
    drop(connection);
    drop(database);

    let reopened = TelemetryStore::open(&database_path)
        .await
        .expect("reopen store");
    let replayed = reopened
        .work_queue_for_workspace(workspace)
        .await
        .expect("replayed queue");
    assert_eq!(replayed, expected);
    drop(reopened);
    std::fs::remove_dir_all(root).expect("remove test root");
}

#[tokio::test]
async fn preview_and_apply_import_one_truthful_event() {
    let (repository, commit_sha) = temporary_repository();
    let workspace = "/history-import-workspace";
    let store = TelemetryStore::open_memory().await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "register-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let authored = manifest(&repository, &commit_sha);
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    assert_eq!(
        preview.based_on_workspace_sequence,
        project.workspace_sequence
    );
    assert!(preview.plan.is_some());

    let apply_request = ApplyRepositoryHistoryImportRequest {
        command_id: "apply-history".into(),
        workspace_id: workspace.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: preview.based_on_workspace_sequence,
        preview_digest: preview.preview_digest.expect("digest"),
        manifest: authored,
    };
    let applied = store
        .execute(&apply_request.clone().normalize().expect("apply request"))
        .await
        .expect("apply");
    assert_eq!(applied.event.kind, EventKind::RepositoryHistoryImported);
    let retried = store
        .execute(&apply_request.normalize().expect("retry request"))
        .await
        .expect("retry");
    assert_eq!(retried.event.event_id, applied.event.event_id);
    assert_eq!(retried.workspace_sequence, applied.workspace_sequence);

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let task = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];
    assert_eq!(task.direct_git_commits.len(), 1);
    assert_eq!(task.direct_git_commits[0].commit_sha, commit_sha);
    assert_eq!(task.status, crate::TaskStatus::Completed);
    let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
    assert!(cycle.direct_git_commits.is_empty());

    let review = store
        .review_commits(
            &ReviewCommitsRequest {
                workspace_id: workspace.into(),
                format: None,
                target_path: cycle.path.clone(),
            }
            .normalize()
            .expect("review request"),
        )
        .await
        .expect("review");
    assert_eq!(review.recursive_git_commits.len(), 1);

    let events = store.recent_events(20).await.expect("events");
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| !matches!(
        event.kind,
        EventKind::TaskCheckedOut
            | EventKind::TaskCheckedIn
            | EventKind::TaskBlocked
            | EventKind::TaskCompleted
    )));

    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn preview_derives_distinct_git_author_and_committer_times_in_milliseconds() {
    let (repository, commit_sha) = temporary_repository_with_distinct_git_dates();
    let workspace = "/history-import-git-dates";
    let store = TelemetryStore::open_memory().await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-git-dates-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");

    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: manifest(&repository, &commit_sha),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    let plan = serde_json::to_value(preview.plan.expect("plan")).expect("serialize plan");
    let git_operation = plan["operations"]
        .as_array()
        .expect("operations")
        .iter()
        .find(|operation| operation["type"] == "git_commit")
        .expect("Git operation");
    assert_eq!(
        git_operation["git_author_time_ms"],
        serde_json::json!(1_000_000_000_000_i64)
    );
    assert_eq!(
        git_operation["git_committer_time_ms"],
        serde_json::json!(1_000_000_100_000_i64)
    );

    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn identical_history_import_retry_does_not_consult_git() {
    let (repository, commit_sha) = temporary_repository_with_distinct_git_dates();
    let workspace = "/history-import-retry-without-git";
    let store = TelemetryStore::open_memory().await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "register-retry-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let authored = manifest(&repository, &commit_sha);
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    let apply_request = ApplyRepositoryHistoryImportRequest {
        command_id: "apply-retry-history".into(),
        workspace_id: workspace.into(),
        actor_workspace_id: None,
        expected_workspace_sequence: project.workspace_sequence,
        preview_digest: preview.preview_digest.expect("digest"),
        manifest: authored,
    };
    let applied = store
        .execute(&apply_request.clone().normalize().expect("apply request"))
        .await
        .expect("apply");

    std::fs::remove_dir_all(&repository).expect("remove source repository");
    let advanced = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "advance-after-history-import".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: applied.workspace_sequence,
                path: "P01/I99".into(),
                title: "Later work".into(),
            }
            .normalize()
            .expect("advance cursor command"),
        )
        .await
        .expect("advance cursor");
    assert!(advanced.workspace_sequence > applied.workspace_sequence);

    let retried = store
        .execute(&apply_request.clone().normalize().expect("retry request"))
        .await
        .expect("identical retry");
    assert_eq!(retried.event, applied.event);
    assert_eq!(retried.workspace_sequence, applied.workspace_sequence);

    let mut differing = apply_request;
    differing.preview_digest = format!("sha256:{}", "0".repeat(64));
    let conflict = store
        .execute(&differing.normalize().expect("differing request"))
        .await
        .expect_err("same command ID with differing payload");
    assert!(matches!(conflict, StoreError::IdempotencyConflict { .. }));

    let crate::model::EventPayload::RepositoryHistoryImported { import, .. } =
        &retried.event.payload
    else {
        panic!("retry returned the wrong event payload");
    };
    let persisted = serde_json::to_value(import).expect("serialize persisted import");
    let git_operation = persisted["operations"]
        .as_array()
        .expect("operations")
        .iter()
        .find(|operation| operation["type"] == "git_commit")
        .expect("persisted Git operation");
    assert_eq!(
        git_operation["attribution"]["git_author_time_ms"],
        serde_json::json!(1_000_000_000_000_i64)
    );
    assert_eq!(
        git_operation["attribution"]["git_committer_time_ms"],
        serde_json::json!(1_000_000_100_000_i64)
    );
}

#[tokio::test]
async fn project_repository_update_rejects_preserved_git_attributions() {
    let (repository, commit_sha) = temporary_repository();
    let (replacement_repository, _) = temporary_repository();
    let workspace = "/history-import-repository-attribution";
    let store = TelemetryStore::open_memory().await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-attributed-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    apply_manifest(
        &store,
        workspace,
        "apply-attributed-history",
        manifest(&repository, &commit_sha),
    )
    .await;

    let mut update = matching_manifest(&repository, &commit_sha);
    update.projects[0].action = ImportAction::Update;
    update.projects[0].repository = replacement_repository.to_string_lossy().into_owned();
    update.git_commits.clear();
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: update.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(!preview.applicable);
    assert!(preview.issues.iter().any(|issue| {
        issue.code == crate::ImportIssueCode::RepositoryMismatch
            && issue.location == "projects[0].repository"
    }));

    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    let rejected = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-orphaning-repository-update".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                preview_digest: format!("sha256:{}", "0".repeat(64)),
                manifest: update,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect_err("orphaning repository update");
    assert!(matches!(
        rejected,
        StoreError::RepositoryHistoryImportRejected(issues)
            if issues.iter().any(|issue| issue.code == crate::ImportIssueCode::RepositoryMismatch)
    ));
    assert_eq!(store.recent_events(10).await.expect("events").len(), 2);

    std::fs::remove_dir_all(repository).expect("remove repository");
    std::fs::remove_dir_all(replacement_repository).expect("remove replacement repository");
}

#[tokio::test]
async fn unattributed_project_repository_update_replays() {
    let root = std::env::temp_dir().join(format!("surgeist-repository-update-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).expect("create test root");
    let database_path = root.join("telemetry.db");
    let (repository, _) = temporary_repository();
    let (replacement_repository, _) = temporary_repository();
    let workspace = "/history-import-repository-update";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-unattributed-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let update = AuthoredRepositoryHistoryImport {
        format_version: 3,
        projects: vec![HistoryProjectInput {
            action: ImportAction::Update,
            current_path: Some("P01".into()),
            path: "P01".into(),
            title: "Repository history".into(),
            repository: replacement_repository.to_string_lossy().into_owned(),
            archived: false,
            spec_revisions: Vec::new(),
            initiatives: Vec::new(),
        }],
        git_commits: Vec::new(),
    };
    apply_manifest(
        &store,
        workspace,
        "apply-unattributed-repository-update",
        update,
    )
    .await;
    let expected = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("updated queue");
    assert_eq!(
        expected.projects[0].repository,
        replacement_repository.to_string_lossy()
    );
    drop(store);

    let database = turso::Builder::new_local(database_path.to_string_lossy().as_ref())
        .experimental_multiprocess_wal(true)
        .build()
        .await
        .expect("open raw database");
    let connection = database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("invalidate projection");
    drop(connection);
    drop(database);

    let reopened = TelemetryStore::open(&database_path)
        .await
        .expect("reopen store");
    assert_eq!(
        reopened
            .work_queue_for_workspace(workspace)
            .await
            .expect("replayed queue"),
        expected
    );
    drop(reopened);
    std::fs::remove_dir_all(repository).expect("remove repository");
    std::fs::remove_dir_all(replacement_repository).expect("remove replacement repository");
    std::fs::remove_dir_all(root).expect("remove test root");
}

#[tokio::test]
async fn end_to_end_import_handles_164_commits_in_one_apply() {
    let (repository, commits) = temporary_repository_with_commits(164);
    assert_eq!(commits.len(), 164);
    let workspace = "/history-import-batch";
    let store = TelemetryStore::open_memory().await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "register-batch-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let mut authored = manifest(&repository, &commits[0]);
    authored.git_commits = commits
        .iter()
        .map(|commit_sha| HistoryGitCommitInput {
            action: ImmutableImportAction::Create,
            target_path: "P01/I01/S01/C01/T01".into(),
            repository: repository.to_string_lossy().into_owned(),
            commit_sha: commit_sha.clone(),
        })
        .collect();
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);
    assert_eq!(preview.effects.git_commits_created, 164);

    store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-batch-history".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                preview_digest: preview.preview_digest.expect("digest"),
                manifest: authored,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect("apply");
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    assert_eq!(
        queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0]
            .direct_git_commits
            .len(),
        164
    );

    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn apply_rejects_digest_and_cursor_changes_without_import_writes() {
    let (repository, commit_sha) = temporary_repository();
    let workspace = "/history-import-rejection";
    let store = TelemetryStore::open_memory().await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "register-rejection-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let authored = manifest(&repository, &commit_sha);
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(preview.applicable, "issues: {:?}", preview.issues);

    let mismatch = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-wrong-digest".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                preview_digest: format!("sha256:{}", "0".repeat(64)),
                manifest: authored.clone(),
            }
            .normalize()
            .expect("mismatch command"),
        )
        .await;
    assert!(matches!(
        mismatch,
        Err(StoreError::PreviewDigestMismatch { .. })
    ));
    assert_eq!(store.recent_events(10).await.expect("events").len(), 1);

    let concurrent = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "concurrent-change".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                path: "P01/I99".into(),
                title: "Concurrent work".into(),
            }
            .normalize()
            .expect("concurrent command"),
        )
        .await
        .expect("concurrent change");
    let stale = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-stale-preview".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: preview.based_on_workspace_sequence,
                preview_digest: preview.preview_digest.expect("digest"),
                manifest: authored,
            }
            .normalize()
            .expect("stale command"),
        )
        .await;
    assert!(matches!(stale, Err(StoreError::StaleWorkspace { .. })));
    assert_eq!(
        store.recent_events(10).await.expect("events").len(),
        usize::try_from(concurrent.workspace_sequence).expect("sequence")
    );

    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn import_event_replay_does_not_consult_git() {
    let (repository, commit_sha) = temporary_repository();
    let root = std::env::temp_dir().join(format!("surgeist-history-replay-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).expect("create replay root");
    let database_path = root.join("telemetry.db");
    let workspace = "/history-import-replay";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "register-replay-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let authored = manifest(&repository, &commit_sha);
    let preview_request = PreviewRepositoryHistoryImportRequest {
        workspace_id: workspace.into(),
        format: None,
        manifest: authored.clone(),
    };
    let preview = store
        .preview_repository_history_import(
            &preview_request
                .clone()
                .normalize()
                .expect("preview request"),
        )
        .await
        .expect("preview");
    let first_digest = preview.preview_digest.clone();
    let first_plan = preview.plan.clone();
    drop(store);
    let store = TelemetryStore::open(&database_path)
        .await
        .expect("restart store");
    let restarted_preview = store
        .preview_repository_history_import(
            &preview_request
                .normalize()
                .expect("restart preview request"),
        )
        .await
        .expect("restart preview");
    assert_eq!(restarted_preview.preview_digest, first_digest);
    assert_eq!(restarted_preview.plan, first_plan);
    store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-replay-history".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                preview_digest: restarted_preview.preview_digest.expect("digest"),
                manifest: authored,
            }
            .normalize()
            .expect("apply request"),
        )
        .await
        .expect("apply");
    let expected = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("expected queue");
    drop(store);
    std::fs::remove_dir_all(&repository).expect("remove source Git repository");

    let database = turso::Builder::new_local(database_path.to_string_lossy().as_ref())
        .experimental_multiprocess_wal(true)
        .build()
        .await
        .expect("open raw database");
    let connection = database.connect().expect("connection");
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
            Vec::<turso::Value>::new(),
        )
        .await
        .expect("invalidate projection");
    drop(connection);
    drop(database);

    let reopened = TelemetryStore::open(&database_path)
        .await
        .expect("reopen store");
    let replayed = reopened
        .work_queue_for_workspace(workspace)
        .await
        .expect("replayed queue");
    assert_eq!(replayed, expected);
    drop(reopened);
    std::fs::remove_dir_all(root).expect("remove replay root");
}

#[tokio::test]
async fn projection_failure_rolls_back_the_import_event_and_every_prior_write() {
    let (repository, commit_sha) = temporary_repository();
    let root = std::env::temp_dir().join(format!("surgeist-history-atomic-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&root).expect("create atomic root");
    let database_path = root.join("telemetry.db");
    let workspace = "/history-import-atomic";
    let store = TelemetryStore::open(&database_path).await.expect("store");
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "register-atomic-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let authored = manifest(&repository, &commit_sha);
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored.clone(),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");

    let database = turso::Builder::new_local(database_path.to_string_lossy().as_ref())
        .experimental_multiprocess_wal(true)
        .build()
        .await
        .expect("open raw database");
    let connection = database.connect().expect("connection");
    connection
        .execute_batch(
            "CREATE TRIGGER fail_import_task BEFORE INSERT ON coordination_tasks
             BEGIN SELECT RAISE(ABORT, 'injected import projection failure'); END;",
        )
        .await
        .expect("install failure trigger");
    drop(connection);
    drop(database);

    let result = store
        .execute(
            &ApplyRepositoryHistoryImportRequest {
                command_id: "apply-atomic-history".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                preview_digest: preview.preview_digest.expect("digest"),
                manifest: authored,
            }
            .normalize()
            .expect("apply request"),
        )
        .await;
    assert!(matches!(result, Err(StoreError::Backend(_))));
    assert_eq!(store.recent_events(10).await.expect("events").len(), 1);
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue after rollback");
    assert!(queue.projects[0].initiatives.is_empty());

    drop(store);
    std::fs::remove_dir_all(repository).expect("remove repository");
    std::fs::remove_dir_all(root).expect("remove atomic root");
}

#[tokio::test]
async fn preview_collects_independent_issues_in_stable_order() {
    let store = TelemetryStore::open_memory().await.expect("store");
    for (workspace, code, repository) in [
        ("/issue-workspace", "P01", "/issue-repository"),
        ("/foreign-workspace", "P02", "/foreign-repository"),
    ] {
        store
            .execute(
                &CreateProjectRequest {
                    command_id: format!("register-{code}"),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: code.into(),
                    title: code.into(),
                    repository: repository.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project");
    }
    let manifest = AuthoredRepositoryHistoryImport {
        format_version: 99,
        projects: vec![
            HistoryProjectInput {
                action: ImportAction::Match,
                current_path: Some("P02".into()),
                path: "P02".into(),
                title: "P02".into(),
                repository: "/foreign-repository".into(),
                archived: false,
                spec_revisions: Vec::new(),
                initiatives: Vec::new(),
            },
            HistoryProjectInput {
                action: ImportAction::Create,
                current_path: None,
                path: String::new(),
                title: String::new(),
                repository: String::new(),
                archived: false,
                spec_revisions: Vec::new(),
                initiatives: Vec::new(),
            },
        ],
        git_commits: Vec::new(),
    };
    let request = PreviewRepositoryHistoryImportRequest {
        workspace_id: "/issue-workspace".into(),
        format: None,
        manifest,
    };
    let first = store
        .preview_repository_history_import(&request.clone().normalize().expect("request"))
        .await
        .expect("first preview");
    let second = store
        .preview_repository_history_import(&request.normalize().expect("request"))
        .await
        .expect("second preview");
    assert!(!first.applicable);
    assert_eq!(first.issues, second.issues);
    assert!(
        first
            .issues
            .windows(2)
            .all(|pair| (pair[0].code, &pair[0].location) <= (pair[1].code, &pair[1].location))
    );
    for expected in [
        crate::ImportIssueCode::InvalidFormatVersion,
        crate::ImportIssueCode::InvalidField,
        crate::ImportIssueCode::CrossWorkspaceEntity,
    ] {
        assert!(first.issues.iter().any(|issue| issue.code == expected));
    }
}

#[tokio::test]
async fn preview_distinguishes_a_non_commit_git_object() {
    let (repository, _commit_sha) = temporary_repository();
    let blob_sha = run_git(&repository, &["rev-parse", "HEAD:evidence.txt"]);
    let workspace = "/history-import-non-commit";
    let store = TelemetryStore::open_memory().await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-non-commit-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: manifest(&repository, &blob_sha),
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(!preview.applicable);
    assert!(
        preview
            .issues
            .iter()
            .any(|issue| issue.code == crate::ImportIssueCode::NonCommitGitObject)
    );
    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn preview_rejects_dependencies_across_cycle_paths() {
    let (repository, commit_sha) = temporary_repository();
    let workspace = "/history-import-cross-cycle-dependency";
    let store = TelemetryStore::open_memory().await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-cross-cycle-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let mut authored = manifest(&repository, &commit_sha);
    let cycles = &mut authored.projects[0].initiatives[0].sequences[0].cycles;
    cycles[0].tasks[0].depends_on = vec!["P01/I01/S01/C02/T01".into()];
    cycles.insert(
        0,
        HistoryCycleInput {
            action: ImportAction::Create,
            current_path: None,
            path: "P01/I01/S01/C02".into(),
            title: "Second cycle".into(),
            spec_revision_path: "P01/I01/V01".into(),
            archived: false,
            tasks: vec![HistoryTaskInput {
                action: ImportAction::Create,
                current_path: None,
                path: "P01/I01/S01/C02/T01".into(),
                title: "Other-cycle task".into(),
                state: ImportedTaskState::Completed,
                archived: false,
                depends_on: Vec::new(),
            }],
        },
    );

    let preview = store
        .preview_repository_history_import(
            &PreviewRepositoryHistoryImportRequest {
                workspace_id: workspace.into(),
                format: None,
                manifest: authored,
            }
            .normalize()
            .expect("preview request"),
        )
        .await
        .expect("preview");
    assert!(!preview.applicable);
    assert!(
        preview
            .issues
            .iter()
            .any(|issue| issue.code == crate::ImportIssueCode::InvalidDependency)
    );
    std::fs::remove_dir_all(repository).expect("remove repository");
}

#[tokio::test]
async fn import_atomically_reverses_a_dependency_without_a_transient_cycle() {
    let (repository, commit_sha) = temporary_repository();
    let workspace = "/history-import-dependency-reversal";
    let store = TelemetryStore::open_memory().await.expect("store");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "register-dependency-reversal-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Repository history".into(),
                repository: repository.to_string_lossy().into_owned(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");

    let mut initial = manifest(&repository, &commit_sha);
    let tasks = &mut initial.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
    tasks[0].depends_on = vec!["P01/I01/S01/C01/T02".into()];
    tasks.push(HistoryTaskInput {
        action: ImportAction::Create,
        current_path: None,
        path: "P01/I01/S01/C01/T02".into(),
        title: "Historical prerequisite".into(),
        state: ImportedTaskState::Completed,
        archived: false,
        depends_on: Vec::new(),
    });
    apply_manifest(
        &store,
        workspace,
        "apply-initial-dependency-direction",
        initial.clone(),
    )
    .await;

    let mut reversed = initial;
    let initiative = &mut reversed.projects[0].initiatives[0];
    initiative.action = ImportAction::Match;
    initiative.current_path = Some(initiative.path.clone());
    initiative.spec_revisions[0].action = ImmutableImportAction::Match;
    let sequence = &mut initiative.sequences[0];
    sequence.action = ImportAction::Match;
    sequence.current_path = Some(sequence.path.clone());
    let cycle = &mut sequence.cycles[0];
    cycle.action = ImportAction::Match;
    cycle.current_path = Some(cycle.path.clone());
    for task in &mut cycle.tasks {
        task.action = ImportAction::Update;
        task.current_path = Some(task.path.clone());
    }
    cycle.tasks[0].depends_on.clear();
    cycle.tasks[1].depends_on = vec!["P01/I01/S01/C01/T01".into()];
    reversed.git_commits[0].action = ImmutableImportAction::Match;
    apply_manifest(&store, workspace, "reverse-dependency-direction", reversed).await;

    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
    assert!(tasks[0].depends_on.is_empty());
    assert_eq!(tasks[1].depends_on, ["P01/I01/S01/C01/T01"]);
    std::fs::remove_dir_all(repository).expect("remove repository");
}
