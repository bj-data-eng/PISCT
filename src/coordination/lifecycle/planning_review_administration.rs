use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::*;
use crate::coordination::role::{OperationResult, SubmissionOutcome};

const COMMAND_KIND: &str = "planning_snapshot_administratively_returned";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination::lifecycle) struct PlanningSnapshotAdministrativeReturn {
    pub(in crate::coordination::lifecycle) reason: String,
    pub(in crate::coordination::lifecycle) action: ActionRecord,
    pub(in crate::coordination::lifecycle) accepted_snapshot: Option<SnapshotBasis>,
    pub(in crate::coordination::lifecycle) candidate_snapshot: SnapshotBasis,
    pub(in crate::coordination::lifecycle) interrupted_stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) discarded_action_ids: Vec<String>,
    pub(in crate::coordination::lifecycle) replacement_author: Option<ActionRecord>,
    pub(in crate::coordination::lifecycle) lifecycle_resume: Option<LifecycleAdvance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::coordination::lifecycle) parent_reauthoring:
        Option<Box<FrozenParentReauthoringAuthority>>,
}

fn returned_ref(
    recovery: &PlanningSnapshotAdministrativeReturn,
) -> Option<reducer::findings_reviews::PlanningSnapshotReturnRef<'_>> {
    Some(reducer::findings_reviews::PlanningSnapshotReturnRef {
        action: &recovery.action,
        accepted_snapshot: recovery.accepted_snapshot.as_ref(),
        candidate_snapshot: &recovery.candidate_snapshot,
        interrupted_stage: recovery.interrupted_stage,
        discarded_action_ids: &recovery.discarded_action_ids,
        replacement_author: recovery.replacement_author.as_ref(),
        lifecycle_resume: recovery.lifecycle_resume.as_ref()?,
    })
}

pub(in crate::coordination::lifecycle) async fn apply_administrative_return(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    recovery: &PlanningSnapshotAdministrativeReturn,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    if recovery.parent_reauthoring.is_some() {
        reducer::parent_reauthoring::apply_administrative_review_return(
            connection,
            workspace_id,
            recovery,
            event_sequence,
        )
        .await
    } else {
        reducer::findings_reviews::apply_planning_snapshot_returned(
            connection,
            workspace_id,
            returned_ref(recovery).ok_or_else(|| {
                LifecycleError::Corrupt("administrative return has no lifecycle resume".into())
            })?,
            event_sequence,
        )
        .await
    }
}

async fn require_active_reservation(
    connection: &Connection,
    assignment_id: &AssignmentId,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_git_worktrees
             WHERE active_assignment_id = ? LIMIT 1",
            vec![Value::Text(assignment_id.to_string())],
        )
        .await?;
    if rows.next().await?.is_none() {
        return Err(LifecycleError::Git(GitStoreError::AssignmentNotReserved));
    }
    Ok(())
}

impl CoordinationStore {
    pub(in crate::coordination) async fn administratively_return_planning_review(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
        reason: String,
    ) -> Result<OperationResult, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::TransitionPlanningSnapshotReview,
            MutationClassification::LifecyclePlanningSnapshotReturned,
        )
        .await?;
        let attempt = async {
            let mut action =
                action_for_request(&transaction, workspace_id, path, generation, context_digest)
                    .await?;
            validate_assignment_identity(&transaction, &action, generation, context_digest).await?;
            require_action_mutation_allowed(&transaction, &action).await?;
            if action.stage != LifecycleStage::PlanningReview
                || action.role != CoordinationRole::Reviewer
                || action.action != StoredActionKind::Review
            {
                return Err(LifecycleError::InvalidPlanningReview(
                    "administrative planning-review recovery targets a non-planning review".into(),
                ));
            }
            let from: AssignmentStateInput = action.state.into();
            action.state = transition_state(action.state, SubmissionOutcome::Returned).ok_or(
                LifecycleError::InvalidTransition {
                    from,
                    to: SubmissionOutcome::Returned,
                },
            )?;
            let assignment_id = action.assignment_id.clone().ok_or_else(|| {
                LifecycleError::Corrupt(
                    "administrative planning-review return has no assignment".into(),
                )
            })?;
            require_active_reservation(&transaction, &assignment_id).await?;
            let project_path = action.project_path.clone();
            let planning_state =
                planning_projection_state(&transaction, workspace_id, &project_path).await?;
            if planning_state.candidate_origin == Some(PlanningCandidateOrigin::ParentReauthoring) {
                return Err(LifecycleError::Corrupt(
                    "obsolete P08 parent-session planning review cannot be returned".into(),
                ));
            }
            let candidate_snapshot = planning_state.candidate.clone().ok_or_else(|| {
                LifecycleError::Corrupt("planning review has no candidate snapshot".into())
            })?;
            let interrupted_stage = planning_state.interrupted_stage.ok_or_else(|| {
                LifecycleError::Corrupt("planning candidate has no interrupted stage".into())
            })?;
            if action.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
                || action.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
            {
                return Err(LifecycleError::StaleContext);
            }
            let parent_reauthoring = if planning_state.candidate_origin
                == Some(PlanningCandidateOrigin::ParentReauthoring)
            {
                Some(
                    frozen_parent_reauthoring_authority(&transaction, &action)
                        .await?
                        .ok_or_else(|| {
                            LifecycleError::Corrupt(
                                "administrative parent review return has no session binding".into(),
                            )
                        })?,
                )
            } else {
                None
            };
            let discarded_action_ids = if parent_reauthoring.is_some() {
                Vec::new()
            } else {
                candidate_return_discarded_action_ids(
                    &transaction,
                    workspace_id,
                    &project_path,
                    planning_state.accepted.as_ref(),
                    &candidate_snapshot,
                )
                .await?
            };
            let replacement_author = if parent_reauthoring.is_some() {
                None
            } else {
                candidate_return_replacement_author(
                    &transaction,
                    workspace_id,
                    &project_path,
                    interrupted_stage,
                )
                .await?
            };
            let lifecycle_resume = parent_reauthoring.is_none().then(|| LifecycleAdvance {
                decision_id: super::super::domain::LifecycleDecisionId::generate().to_string(),
                from: LifecycleStage::PlanningReview,
                to: interrupted_stage,
                basis_digest: candidate_review_basis_digest(
                    planning_state.accepted.as_ref(),
                    &candidate_snapshot,
                    "returned",
                ),
            });
            let recovery = PlanningSnapshotAdministrativeReturn {
                reason,
                action,
                accepted_snapshot: planning_state.accepted,
                candidate_snapshot,
                interrupted_stage,
                discarded_action_ids,
                replacement_author,
                lifecycle_resume,
                parent_reauthoring: parent_reauthoring.map(Box::new),
            };
            if recovery.parent_reauthoring.is_some() {
                reducer::parent_reauthoring::validate_administrative_review_return(
                    &transaction,
                    workspace_id,
                    &recovery,
                )
                .await?;
            } else {
                reducer::findings_reviews::validate_planning_snapshot_returned(
                    &transaction,
                    workspace_id,
                    returned_ref(&recovery).ok_or_else(|| {
                        LifecycleError::Corrupt(
                            "administrative return has no lifecycle resume".into(),
                        )
                    })?,
                )
                .await?;
            }
            release_git_reservation_in_transaction(
                &transaction,
                &assignment_id,
                ReservationRelease::CheckIn,
            )
            .await?;
            let payload = RoleEventPayload::PlanningSnapshotAdministrativelyReturned {
                recovery: Box::new(recovery),
            };
            append_role_event_in_transaction(
                &transaction,
                workspace_id,
                COMMAND_KIND,
                path,
                &payload,
                &payload,
            )
            .await?;
            Ok(OperationResult {
                path: path.to_string(),
                operation: "planning_review_administratively_returned".into(),
                workspace_cursor: workspace_allocation_cursor(&transaction, workspace_id)
                    .await?
                    .get(),
                context_digest: Some(context_digest.as_str().to_owned()),
                detail: "planning review administratively returned".into(),
                review_report: None,
                publication_preparation: None,
            })
        }
        .await;
        match attempt {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }
}
