use turso::Connection;

use super::{
    super::{
        ActionRecord, HierarchyPath, LifecycleAdvance, LifecycleError, LifecycleStage,
        PlanningProjectionState, ProjectExecutionBinding, SnapshotBasis, WorkspaceId,
        apply_project_execution_binding, insert_lifecycle_advance, upsert_action,
        validate_planning_proposal, validate_project_start, write_planning_projection,
    },
    common::insert_lifecycle_decision,
};

pub(in crate::coordination::lifecycle) struct ProjectStartRef<'a> {
    pub(in crate::coordination::lifecycle) decision_id: &'a str,
    pub(in crate::coordination::lifecycle) project_path: &'a HierarchyPath,
    pub(in crate::coordination::lifecycle) execution: &'a ProjectExecutionBinding,
    pub(in crate::coordination::lifecycle) stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) candidate_snapshot: Option<&'a SnapshotBasis>,
    pub(in crate::coordination::lifecycle) actions: &'a [ActionRecord],
}

pub(in crate::coordination::lifecycle) async fn apply_project_started(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: ProjectStartRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_project_start(
        connection,
        workspace_id,
        event.project_path,
        event.stage,
        event.candidate_snapshot,
        event.actions,
    )
    .await?;
    apply_project_execution_binding(
        connection,
        workspace_id,
        event.project_path,
        event.execution,
    )
    .await?;
    insert_lifecycle_decision(
        connection,
        workspace_id,
        event.decision_id,
        event.project_path,
        None,
        event.stage,
        event_sequence,
    )
    .await?;
    write_planning_projection(
        connection,
        workspace_id,
        event.project_path,
        &PlanningProjectionState {
            accepted: None,
            candidate: event.candidate_snapshot.cloned(),
            interrupted_stage: event
                .candidate_snapshot
                .map(|_| LifecycleStage::AuthoredPlanning),
            candidate_origin: event
                .candidate_snapshot
                .map(|_| super::super::PlanningCandidateOrigin::Initial),
            resume_stage: None,
        },
        event_sequence,
    )
    .await?;
    for action in event.actions {
        upsert_action(connection, action, event_sequence).await?;
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) struct PlanningSnapshotProposalRef<'a> {
    pub(in crate::coordination::lifecycle) project_path: &'a HierarchyPath,
    pub(in crate::coordination::lifecycle) accepted_snapshot: Option<&'a SnapshotBasis>,
    pub(in crate::coordination::lifecycle) candidate_snapshot: &'a SnapshotBasis,
    pub(in crate::coordination::lifecycle) interrupted_stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) planning_review: Option<&'a ActionRecord>,
    pub(in crate::coordination::lifecycle) lifecycle_advance: Option<&'a LifecycleAdvance>,
    pub(in crate::coordination::lifecycle) parent_reauthoring:
        Option<&'a super::super::FrozenParentReauthoringAuthority>,
}

pub(in crate::coordination::lifecycle) async fn apply_planning_snapshot_proposed(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    proposal: PlanningSnapshotProposalRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_planning_proposal(
        connection,
        workspace_id,
        proposal.project_path,
        proposal.accepted_snapshot,
        proposal.candidate_snapshot,
        proposal.interrupted_stage,
        proposal.planning_review,
        proposal.lifecycle_advance,
        proposal.parent_reauthoring,
    )
    .await?;
    write_planning_projection(
        connection,
        workspace_id,
        proposal.project_path,
        &PlanningProjectionState {
            accepted: proposal.accepted_snapshot.cloned(),
            candidate: Some(proposal.candidate_snapshot.clone()),
            interrupted_stage: Some(match proposal.interrupted_stage {
                LifecycleStage::Reauthoring => LifecycleStage::Implementation,
                stage => stage,
            }),
            candidate_origin: Some(match proposal.interrupted_stage {
                LifecycleStage::AuthoredPlanning => super::super::PlanningCandidateOrigin::Initial,
                LifecycleStage::Implementation => {
                    super::super::PlanningCandidateOrigin::ActiveReplan
                }
                LifecycleStage::Reauthoring => {
                    super::super::PlanningCandidateOrigin::ParentReauthoring
                }
                _ => unreachable!("validated planning proposal stage"),
            }),
            resume_stage: proposal
                .parent_reauthoring
                .map(|authority| authority.interrupted_stage().get())
                .or_else(|| {
                    (proposal.interrupted_stage == LifecycleStage::Implementation)
                        .then_some(LifecycleStage::Implementation)
                }),
        },
        event_sequence,
    )
    .await?;
    if let Some(planning_review) = proposal.planning_review {
        upsert_action(connection, planning_review, event_sequence).await?;
    }
    if let Some(advance) = proposal.lifecycle_advance {
        insert_lifecycle_advance(
            connection,
            workspace_id,
            proposal.project_path,
            advance,
            event_sequence,
        )
        .await?;
    }
    Ok(())
}
