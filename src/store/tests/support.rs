use crate::model::{
    CheckOutNextTaskRequest, CoordinationParticipantInput, CoordinationRunTransition,
    CreateCoordinationRunRequest, CreateCycleRequest, CreateInitiativeRequest,
    CreateProjectRequest, CreateSequenceRequest, EntityKind, IssueHandoffRequest,
    PublishSpecRevisionRequest, RecordResult, SetCoordinationRunStateRequest,
    SetEntityArchivedRequest, TaskDefinitionInput,
};

use super::super::{StoreError, TelemetryStore};

pub(super) fn digest(hex_digit: &str) -> String {
    format!("sha256:{}", hex_digit.repeat(64))
}

pub(super) async fn create_fixture(
    store: &TelemetryStore,
    workspace: &str,
) -> (String, String, String) {
    let project = store
        .execute(
            &CreateProjectRequest {
                command_id: "cmd-project".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: 0,
                path: "P01".into(),
                title: "Agent telemetry".into(),
                repository: workspace.into(),
            }
            .normalize()
            .expect("project command"),
        )
        .await
        .expect("project");
    let initiative = store
        .execute(
            &CreateInitiativeRequest {
                command_id: "cmd-initiative".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: project.workspace_sequence,
                path: "P01/I01".into(),
                title: "Telemetry".into(),
            }
            .normalize()
            .expect("initiative command"),
        )
        .await
        .expect("initiative");
    let revision = store
        .execute(
            &PublishSpecRevisionRequest {
                command_id: "cmd-revision".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: initiative.workspace_sequence,
                revision_path: "P01/I01/V01".into(),
                artifact_uri: "plans/specs/I01.md".into(),
                artifact_digest: digest("a"),
            }
            .normalize()
            .expect("revision command"),
        )
        .await
        .expect("revision");
    store
        .execute(
            &CreateSequenceRequest {
                command_id: "cmd-sequence".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: revision.workspace_sequence,
                path: "P01/I01/S01".into(),
                spec_revision_path: "P01/I01/V01".into(),
                title: "First sequence".into(),
            }
            .normalize()
            .expect("sequence command"),
        )
        .await
        .expect("sequence");
    ("P01/I01".into(), "P01/I01/V01".into(), "P01/I01/S01".into())
}

pub(super) async fn create_cycle(
    store: &TelemetryStore,
    workspace: &str,
    sequence_id: &str,
    cursor: i64,
) {
    store
        .execute(
            &CreateCycleRequest {
                command_id: "cmd-cycle".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                path: format!("{sequence_id}/C01"),
                title: "First cycle".into(),
                tasks: vec![
                    TaskDefinitionInput {
                        path: format!("{sequence_id}/C01/T01"),
                        title: "Model".into(),
                        depends_on: Vec::new(),
                    },
                    TaskDefinitionInput {
                        path: format!("{sequence_id}/C01/T02"),
                        title: "Expose".into(),
                        depends_on: vec![format!("{sequence_id}/C01/T01")],
                    },
                ],
            }
            .normalize()
            .expect("cycle command"),
        )
        .await
        .expect("cycle");
}

#[derive(Debug)]
pub(super) struct HierarchyFixture {
    pub(super) project_id: String,
    pub(super) initiative_id: String,
    pub(super) sequence_id: String,
    pub(super) cycle_id: String,
    pub(super) task_id: String,
    pub(super) cursor: i64,
}

pub(super) async fn create_hierarchy_fixture(
    store: &TelemetryStore,
    workspace: &str,
) -> HierarchyFixture {
    let (initiative_id, _, sequence_id) = create_fixture(store, workspace).await;
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    create_cycle(store, workspace, &sequence_id, cursor).await;
    let queue = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue");
    let project = &queue.projects[0];
    let cycle = &project.initiatives[0].sequences[0].cycles[0];
    HierarchyFixture {
        project_id: project.path.clone(),
        initiative_id,
        sequence_id,
        cycle_id: cycle.path.clone(),
        task_id: cycle.tasks[0].path.clone(),
        cursor: queue.as_of_sequence,
    }
}

pub(super) async fn set_archived(
    store: &TelemetryStore,
    workspace: &str,
    cursor: i64,
    _entity_kind: EntityKind,
    entity_id: &str,
    archived: bool,
    command_id: &str,
) -> Result<RecordResult, StoreError> {
    store
        .execute(
            &SetEntityArchivedRequest {
                command_id: command_id.into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: cursor,
                path: entity_id.into(),
                archived,
                reason: if archived {
                    "Pause hierarchy work".into()
                } else {
                    "Restore hierarchy work".into()
                },
            }
            .normalize()
            .expect("archive command"),
        )
        .await
}

pub(super) async fn checkout_task(
    store: &TelemetryStore,
    workspace: &str,
    actor_workspace_id: &str,
    command_id: &str,
) -> RecordResult {
    let cursor = store
        .work_queue_for_workspace(workspace)
        .await
        .expect("queue")
        .as_of_sequence;
    store
        .execute(
            &CheckOutNextTaskRequest {
                command_id: command_id.into(),
                workspace_id: workspace.into(),
                actor_workspace_id: Some(actor_workspace_id.into()),
                expected_workspace_sequence: cursor,
                scope: None,
            }
            .normalize()
            .expect("check-in command"),
        )
        .await
        .expect("check in")
}

pub(super) async fn create_active_coordination_handoff(
    store: &TelemetryStore,
    workspace: &str,
    expected_workspace_sequence: i64,
    owner_id: &str,
    producer_id: &str,
) -> (i64, String) {
    let run = store
        .execute(
            &CreateCoordinationRunRequest {
                command_id: "cmd-run".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence,
                owner_project_path: owner_id.into(),
                code: "R01".into(),
                ordinal: 1,
                title: "Joint optimization".into(),
                kind: "intercrate_optimization".into(),
                participants: vec![
                    CoordinationParticipantInput {
                        project_path: producer_id.into(),
                        ordinal: 2,
                        role: "producer".into(),
                    },
                    CoordinationParticipantInput {
                        project_path: owner_id.into(),
                        ordinal: 1,
                        role: "owner".into(),
                    },
                ],
            }
            .normalize()
            .expect("run command"),
        )
        .await
        .expect("run");
    let run_id = run.event.subject.clone();
    let active = store
        .execute(
            &SetCoordinationRunStateRequest {
                command_id: "cmd-run-active".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: run.workspace_sequence,
                run_id: run_id.clone(),
                transition: CoordinationRunTransition::Activate,
                note: None,
            }
            .normalize()
            .expect("activate command"),
        )
        .await
        .expect("activate");
    let handoff = store
        .execute(
            &IssueHandoffRequest {
                command_id: "cmd-handoff".into(),
                workspace_id: workspace.into(),
                actor_workspace_id: None,
                expected_workspace_sequence: active.workspace_sequence,
                run_id,
                issuer_project_path: owner_id.into(),
                recipient_project_path: producer_id.into(),
                code: "H01".into(),
                ordinal: 1,
                objective: "Publish the optimized crate candidate".into(),
            }
            .normalize()
            .expect("handoff command"),
        )
        .await
        .expect("handoff");
    (handoff.workspace_sequence, handoff.event.subject)
}
