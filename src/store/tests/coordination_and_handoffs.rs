use turso::{Connection, Value};

use uuid::Uuid;

use crate::model::{
    CoordinationParticipantInput, CoordinationRunsRequest, CreateCoordinationRunRequest,
    CreateProjectRequest, EntityKind, HandoffStatus, HandoffTransition, PublishCandidateRequest,
    SetHandoffStateRequest,
};

use super::super::{StoreError, TelemetryStore};

use super::support::{create_active_coordination_handoff, digest};

#[tokio::test]
async fn shared_workspace_supports_multi_project_coordination() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/shared-coordination";
    let (cursor, owner_id, producer_id) =
        create_shared_coordination_projects(&store, workspace).await;
    let (cursor, handoff_id) =
        create_active_coordination_handoff(&store, workspace, cursor, &owner_id, &producer_id)
            .await;
    publish_and_integrate_candidate(&store, workspace, cursor, handoff_id).await;

    let projection = store
        .coordination_runs(
            &CoordinationRunsRequest {
                workspace_id: Some(workspace.into()),
                format: None,
                owner_project_path: None,
                include_terminal: Some(true),
            }
            .normalize()
            .expect("runs request"),
        )
        .await
        .expect("runs");
    assert_eq!(projection.runs.len(), 1);
    assert_eq!(projection.runs[0].participants[0].role, "owner");
    assert_eq!(
        projection.runs[0].handoffs[0].status,
        HandoffStatus::Integrated
    );
    assert_eq!(projection.runs[0].handoffs[0].candidates.len(), 1);
    assert_eq!(
        projection.runs[0].handoffs[0].candidates[0].project_path,
        producer_id
    );
}

async fn create_shared_coordination_projects(
    store: &TelemetryStore,
    workspace: &str,
) -> (i64, String, String) {
    let project_a = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-project-a".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Project A".into(),
                repository: "/repo-a".into(),
            }
            .normalize()
            .expect("project A command"),
        )
        .await
        .expect("project A");
    let project_b = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-project-b".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project_a.workspace_sequence,
                path: "P02".into(),
                title: "Project B".into(),
                repository: "/repo-b".into(),
            }
            .normalize()
            .expect("project B command"),
        )
        .await
        .expect("project B");
    (
        project_b.workspace_sequence,
        "P01".to_owned(),
        "P02".to_owned(),
    )
}

async fn publish_and_integrate_candidate(
    store: &TelemetryStore,
    workspace: &str,
    expected_workspace_sequence: i64,
    handoff_id: String,
) {
    let candidate = store
        .execute(
            &PublishCandidateRequest {
                command_id: "cmd-candidate".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence,
                handoff_id: handoff_id.clone(),
                repository: "/repo-b".into(),
                commit_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                report_uri: "plans/reviews/R01/H01.md".into(),
                report_digest: digest("c"),
            }
            .normalize()
            .expect("candidate command"),
        )
        .await
        .expect("candidate");
    let accepted = store
        .execute(
            &SetHandoffStateRequest {
                command_id: "cmd-accept".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: candidate.workspace_sequence,
                handoff_id: handoff_id.clone(),
                transition: HandoffTransition::Accept,
                note: None,
            }
            .normalize()
            .expect("accept command"),
        )
        .await
        .expect("accept");
    store
        .execute(
            &SetHandoffStateRequest {
                command_id: "cmd-integrate".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: accepted.workspace_sequence,
                handoff_id,
                transition: HandoffTransition::Integrate,
                note: None,
            }
            .normalize()
            .expect("integrate command"),
        )
        .await
        .expect("integrate");
}

#[tokio::test]
async fn coordination_run_projection_filters_cross_workspace_corruption_at_every_loader() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/projection-workspace";
    let foreign_workspace = "/foreign-projection-workspace";
    let (owner_project_id, foreign_project_id) =
        create_projection_workspace_projects(&store, workspace, foreign_workspace).await;
    let ids = ProjectionCorruptionKeys::new();
    let connection = store.database.connect().expect("connection");
    insert_run_participant_corruption(
        &connection,
        workspace,
        &owner_project_id,
        &foreign_project_id,
        &ids,
    )
    .await;
    insert_handoff_candidate_corruption(
        &connection,
        workspace,
        foreign_workspace,
        &owner_project_id,
        &foreign_project_id,
        &ids,
    )
    .await;

    let scoped = store
        .coordination_runs(
            &CoordinationRunsRequest {
                workspace_id: Some(workspace.into()),
                format: None,
                owner_project_path: None,
                include_terminal: Some(true),
            }
            .normalize()
            .expect("scoped runs request"),
        )
        .await
        .expect("scoped runs");
    assert_eq!(scoped.runs.len(), 1);
    assert_eq!(scoped.runs[0].run_id, ids.run);
    assert_eq!(scoped.runs[0].participants.len(), 1);
    assert_eq!(scoped.runs[0].participants[0].project_path, "P01");
    assert_eq!(scoped.runs[0].handoffs.len(), 1);
    assert_eq!(scoped.runs[0].handoffs[0].handoff_id, ids.handoff);
    assert_eq!(scoped.runs[0].handoffs[0].candidates.len(), 1);
    assert_eq!(
        scoped.runs[0].handoffs[0].candidates[0].candidate_id,
        ids.candidate
    );

    let all_workspaces = store.coordination_runs_all().await.expect("all runs");
    assert_eq!(all_workspaces.len(), 1);
    assert_eq!(all_workspaces[0], scoped.runs[0]);
}

struct ProjectionCorruptionKeys {
    run: String,
    foreign_owner_run: String,
    handoff: String,
    foreign_handoff: String,
    candidate: String,
    foreign_candidate: String,
}

impl ProjectionCorruptionKeys {
    fn new() -> Self {
        Self {
            run: Uuid::now_v7().to_string(),
            foreign_owner_run: Uuid::now_v7().to_string(),
            handoff: Uuid::now_v7().to_string(),
            foreign_handoff: Uuid::now_v7().to_string(),
            candidate: Uuid::now_v7().to_string(),
            foreign_candidate: Uuid::now_v7().to_string(),
        }
    }
}

async fn create_projection_workspace_projects(
    store: &TelemetryStore,
    workspace: &str,
    foreign_workspace: &str,
) -> (String, String) {
    let owner = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-projection-owner".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Projection owner".into(),
                repository: "/projection-owner".into(),
            }
            .normalize()
            .expect("owner command"),
        )
        .await
        .expect("owner project");
    let foreign = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-projection-foreign".into(),
                workspace_id: foreign_workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Foreign projection project".into(),
                repository: "/projection-foreign".into(),
            }
            .normalize()
            .expect("foreign command"),
        )
        .await
        .expect("foreign project");
    (owner.event.subject_id, foreign.event.subject_id)
}

async fn insert_run_participant_corruption(
    connection: &Connection,
    workspace: &str,
    owner_project_id: &str,
    foreign_project_id: &str,
    ids: &ProjectionCorruptionKeys,
) {
    connection
        .execute(
            "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, 'R01', 1, 'Valid run', 'test', 'active', NULL, 10)",
            vec![
                Value::Text(ids.run.clone()),
                Value::Text(workspace.into()),
                Value::Text(owner_project_id.into()),
            ],
        )
        .await
        .expect("valid run projection");
    connection
        .execute(
            "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, 'R01', 1, 'Foreign-owner run', 'test', 'active', NULL, 11)",
            vec![
                Value::Text(ids.foreign_owner_run.clone()),
                Value::Text(workspace.into()),
                Value::Text(foreign_project_id.into()),
            ],
        )
        .await
        .expect("cross-workspace owner corruption");
    for (project_id, ordinal, role) in [
        (owner_project_id, 1_i64, "owner"),
        (foreign_project_id, 2_i64, "foreign"),
    ] {
        connection
            .execute(
                "INSERT INTO coordination_run_participants (run_id, project_id, ordinal, role) VALUES (?, ?, ?, ?)",
                vec![
                    Value::Text(ids.run.clone()),
                    Value::Text(project_id.into()),
                    Value::Integer(ordinal),
                    Value::Text(role.into()),
                ],
            )
            .await
            .expect("participant projection");
    }
}

async fn insert_handoff_candidate_corruption(
    connection: &Connection,
    workspace: &str,
    foreign_workspace: &str,
    owner_project_id: &str,
    foreign_project_id: &str,
    ids: &ProjectionCorruptionKeys,
) {
    connection
        .execute(
            "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, 'H01', 1, 'Valid handoff', 'issued', NULL, NULL, 12)",
            vec![
                Value::Text(ids.handoff.clone()),
                Value::Text(workspace.into()),
                Value::Text(ids.run.clone()),
                Value::Text(owner_project_id.into()),
                Value::Text(owner_project_id.into()),
            ],
        )
        .await
        .expect("valid handoff projection");
    connection
        .execute(
            "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, 'H02', 2, 'Foreign handoff', 'issued', NULL, NULL, 13)",
            vec![
                Value::Text(ids.foreign_handoff.clone()),
                Value::Text(foreign_workspace.into()),
                Value::Text(ids.run.clone()),
                Value::Text(foreign_project_id.into()),
                Value::Text(foreign_project_id.into()),
            ],
        )
        .await
        .expect("cross-workspace handoff corruption");
    connection
        .execute(
            "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, '/projection-owner', ?, 'valid-report', ?, 14)",
            vec![
                Value::Text(ids.candidate.clone()),
                Value::Text(workspace.into()),
                Value::Text(ids.handoff.clone()),
                Value::Text(owner_project_id.into()),
                Value::Text("a".repeat(40)),
                Value::Text(digest("a")),
            ],
        )
        .await
        .expect("valid candidate projection");
    connection
        .execute(
            "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, '/projection-foreign', ?, 'foreign-report', ?, 15)",
            vec![
                Value::Text(ids.foreign_candidate.clone()),
                Value::Text(foreign_workspace.into()),
                Value::Text(ids.handoff.clone()),
                Value::Text(foreign_project_id.into()),
                Value::Text("b".repeat(40)),
                Value::Text(digest("b")),
            ],
        )
        .await
        .expect("cross-workspace candidate corruption");
}

#[tokio::test]
async fn coordination_run_rejects_participant_from_another_workspace() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let owner_workspace = "/owner-workspace";
    let owner = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-owner-project".into(),
                workspace_id: owner_workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Owner".into(),
                repository: "/owner-repository".into(),
            }
            .normalize()
            .expect("owner project command"),
        )
        .await
        .expect("owner project");
    store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-foreign-project".into(),
                workspace_id: "/foreign-workspace".into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P02".into(),
                title: "Foreign".into(),
                repository: "/foreign-repository".into(),
            }
            .normalize()
            .expect("foreign project command"),
        )
        .await
        .expect("foreign project");

    let error = store
        .execute(
            &CreateCoordinationRunRequest {
                command_id: "cmd-cross-workspace-run".into(),
                workspace_id: owner_workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: owner.workspace_sequence,
                owner_project_path: "P01".into(),
                code: "R01".into(),
                ordinal: 1,
                title: "Invalid cross-workspace run".into(),
                kind: "intercrate".into(),
                participants: vec![
                    CoordinationParticipantInput {
                        project_path: "P01".into(),
                        ordinal: 1,
                        role: "owner".into(),
                    },
                    CoordinationParticipantInput {
                        project_path: "P02".into(),
                        ordinal: 2,
                        role: "foreign".into(),
                    },
                ],
            }
            .normalize()
            .expect("run command"),
        )
        .await
        .expect_err("foreign participant must be rejected");

    assert!(matches!(
        error,
        StoreError::EntityPathNotFound {
            entity_kind: EntityKind::Project,
            path,
        } if path == "P02"
    ));
    assert!(
        store
            .coordination_runs(
                &CoordinationRunsRequest {
                    workspace_id: Some(owner_workspace.into()),
                    format: None,
                    owner_project_path: None,
                    include_terminal: Some(true),
                }
                .normalize()
                .expect("runs request"),
            )
            .await
            .expect("runs")
            .runs
            .is_empty()
    );
}

#[tokio::test]
async fn same_repository_can_be_registered_once_per_workspace() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let repository = "/shared-repository";
    for (workspace, command_id) in [
        ("/workspace-a", "cmd-project-workspace-a"),
        ("/workspace-b", "cmd-project-workspace-b"),
    ] {
        store
            .execute(
                &CreateProjectRequest {
                    command_id: command_id.into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Independent registration".into(),
                    repository: repository.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("repository registration in distinct workspace");
    }

    for workspace in ["/workspace-a", "/workspace-b"] {
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        assert_eq!(queue.projects.len(), 1);
        assert_eq!(queue.projects[0].repository, repository);
    }
}

#[tokio::test]
async fn duplicate_repository_is_rejected_within_one_workspace_by_validation_and_schema() {
    let store = TelemetryStore::open_memory().await.expect("store");
    let workspace = "/one-workspace";
    let repository = "/one-repository";
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-first-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "First".into(),
                repository: repository.into(),
            }
            .normalize()
            .expect("first project command"),
        )
        .await
        .expect("first project");

    let duplicate = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-duplicate-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                path: "P02".into(),
                title: "Duplicate".into(),
                repository: repository.into(),
            }
            .normalize()
            .expect("duplicate project command"),
        )
        .await
        .expect_err("duplicate repository in one workspace must be rejected");
    assert!(matches!(duplicate, StoreError::DuplicateRepository(value) if value == repository));

    let connection = store.database.connect().expect("connection");
    let schema_duplicate = connection
        .execute(
            "INSERT INTO coordination_projects (entity_id, workspace_id, code, ordinal, title, repository, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
            vec![
                Value::Text(Uuid::now_v7().to_string()),
                Value::Text(workspace.into()),
                Value::Text("P03".into()),
                Value::Integer(3),
                Value::Text("Schema duplicate".into()),
                Value::Text(repository.into()),
                Value::Integer(project.workspace_sequence + 1),
            ],
        )
        .await;
    assert!(
        schema_duplicate.is_err(),
        "schema must reject duplicate repository registration within one workspace"
    );
}
