use std::collections::BTreeSet;

use turso::{Connection, Value};

use super::super::{
    ActionRecord, AssignmentId, CoordinationRole, HierarchyPath, LifecycleAdvance, LifecycleError,
    LifecycleStage, PlanningProjectionState, PlanningReviewCorrection, SnapshotBasis,
    StoredActionKind, StoredAssignmentState, SubmissionOutcome, WorkspaceId, active_action_by_id,
    candidate_return_discarded_action_ids, candidate_review_basis_digest,
    expected_released_assignments, initial_planning_reconciliation, insert_lifecycle_advance,
    latest_action, planning_acceptance_stage, planning_projection_state,
    prepare_planning_reconciliation, project_stage, require_action_mutation_allowed,
    require_fresh_action_id, require_fresh_unpublished_snapshot_id, require_resolvable_finding,
    same_optional_candidate_return_author, same_replacement_action_set, scalar_u64, to_i64,
    transition_state, upsert_action, write_planning_projection,
};
use crate::coordination::transaction_boundary::StoreSql as _;

#[derive(Clone, Copy)]
struct PlanningReviewReturnRef<'a> {
    action: &'a ActionRecord,
    accepted_snapshot: Option<&'a SnapshotBasis>,
    candidate_snapshot: &'a SnapshotBasis,
    interrupted_stage: LifecycleStage,
    discarded_action_ids: &'a [String],
    replacement_author: Option<&'a ActionRecord>,
    lifecycle_resume: &'a LifecycleAdvance,
}

#[derive(Clone, Copy)]
pub(in crate::coordination::lifecycle) struct PlanningSnapshotReturnRef<'a> {
    pub(in crate::coordination::lifecycle) action: &'a ActionRecord,
    pub(in crate::coordination::lifecycle) accepted_snapshot: Option<&'a SnapshotBasis>,
    pub(in crate::coordination::lifecycle) candidate_snapshot: &'a SnapshotBasis,
    pub(in crate::coordination::lifecycle) interrupted_stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) discarded_action_ids: &'a [String],
    pub(in crate::coordination::lifecycle) replacement_author: Option<&'a ActionRecord>,
    pub(in crate::coordination::lifecycle) lifecycle_resume: &'a LifecycleAdvance,
}

pub(in crate::coordination::lifecycle) async fn apply_planning_snapshot_returned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returned: PlanningSnapshotReturnRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    apply_planning_review_return(
        connection,
        workspace_id,
        PlanningReviewReturnRef {
            action: returned.action,
            accepted_snapshot: returned.accepted_snapshot,
            candidate_snapshot: returned.candidate_snapshot,
            interrupted_stage: returned.interrupted_stage,
            discarded_action_ids: returned.discarded_action_ids,
            replacement_author: returned.replacement_author,
            lifecycle_resume: returned.lifecycle_resume,
        },
        &[],
        event_sequence,
    )
    .await
}

pub(in crate::coordination::lifecycle) async fn apply_planning_snapshot_returned_preserving_findings(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returned: PlanningSnapshotReturnRef<'_>,
    preserved_finding_ids: &[String],
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    apply_planning_review_return(
        connection,
        workspace_id,
        PlanningReviewReturnRef {
            action: returned.action,
            accepted_snapshot: returned.accepted_snapshot,
            candidate_snapshot: returned.candidate_snapshot,
            interrupted_stage: returned.interrupted_stage,
            discarded_action_ids: returned.discarded_action_ids,
            replacement_author: returned.replacement_author,
            lifecycle_resume: returned.lifecycle_resume,
        },
        preserved_finding_ids,
        event_sequence,
    )
    .await
}

pub(in crate::coordination::lifecycle) async fn validate_planning_snapshot_returned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returned: PlanningSnapshotReturnRef<'_>,
) -> Result<(), LifecycleError> {
    validate_planning_review_return(
        connection,
        workspace_id,
        PlanningReviewReturnRef {
            action: returned.action,
            accepted_snapshot: returned.accepted_snapshot,
            candidate_snapshot: returned.candidate_snapshot,
            interrupted_stage: returned.interrupted_stage,
            discarded_action_ids: returned.discarded_action_ids,
            replacement_author: returned.replacement_author,
            lifecycle_resume: returned.lifecycle_resume,
        },
    )
    .await
}

#[derive(Clone, Copy)]
pub(in crate::coordination::lifecycle) struct PlanningSnapshotAcceptanceRef<'a> {
    pub(in crate::coordination::lifecycle) action: &'a ActionRecord,
    pub(in crate::coordination::lifecycle) prior_accepted_snapshot: Option<&'a SnapshotBasis>,
    pub(in crate::coordination::lifecycle) candidate_snapshot: &'a SnapshotBasis,
    pub(in crate::coordination::lifecycle) interrupted_stage: LifecycleStage,
    pub(in crate::coordination::lifecycle) invalidated_action_ids: &'a [String],
    pub(in crate::coordination::lifecycle) preserved_action_ids: &'a [String],
    pub(in crate::coordination::lifecycle) released_assignment_ids: &'a [AssignmentId],
    pub(in crate::coordination::lifecycle) invalidated_planning_finding_ids: &'a [String],
    pub(in crate::coordination::lifecycle) invalidated_planning_review_evidence_ids: &'a [String],
    pub(in crate::coordination::lifecycle) replacement_actions: &'a [ActionRecord],
    pub(in crate::coordination::lifecycle) lifecycle_advance: &'a LifecycleAdvance,
}

pub(in crate::coordination::lifecycle) async fn apply_planning_snapshot_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    accepted: PlanningSnapshotAcceptanceRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_planning_snapshot_accepted(
        connection,
        workspace_id,
        PlanningSnapshotAcceptanceRef {
            action: accepted.action,
            prior_accepted_snapshot: accepted.prior_accepted_snapshot,
            candidate_snapshot: accepted.candidate_snapshot,
            interrupted_stage: accepted.interrupted_stage,
            invalidated_action_ids: accepted.invalidated_action_ids,
            preserved_action_ids: accepted.preserved_action_ids,
            released_assignment_ids: accepted.released_assignment_ids,
            invalidated_planning_finding_ids: accepted.invalidated_planning_finding_ids,
            invalidated_planning_review_evidence_ids: accepted
                .invalidated_planning_review_evidence_ids,
            replacement_actions: accepted.replacement_actions,
            lifecycle_advance: accepted.lifecycle_advance,
        },
    )
    .await?;
    upsert_action(connection, accepted.action, event_sequence).await?;
    super::planning_review::after_assignment_transition()?;
    invalidate_actions(
        connection,
        workspace_id,
        accepted.invalidated_action_ids,
        &[],
        event_sequence,
    )
    .await?;
    for replacement in accepted.replacement_actions {
        upsert_action(connection, replacement, event_sequence).await?;
    }
    invalidate_planning_evidence(
        connection,
        workspace_id,
        accepted.invalidated_planning_finding_ids,
        accepted.invalidated_planning_review_evidence_ids,
        event_sequence,
    )
    .await?;
    write_planning_projection(
        connection,
        workspace_id,
        &accepted.action.project_path,
        &PlanningProjectionState {
            accepted: Some(accepted.candidate_snapshot.clone()),
            candidate: None,
            interrupted_stage: None,
            candidate_origin: None,
            resume_stage: None,
        },
        event_sequence,
    )
    .await?;
    insert_lifecycle_advance(
        connection,
        workspace_id,
        &accepted.action.project_path,
        accepted.lifecycle_advance,
        event_sequence,
    )
    .await
}

pub(in crate::coordination::lifecycle) async fn validate_planning_snapshot_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    accepted: PlanningSnapshotAcceptanceRef<'_>,
) -> Result<(), LifecycleError> {
    let session = super::super::read_current_planning_session(
        connection,
        workspace_id,
        &accepted.action.project_path,
    )
    .await?;
    if let Some(session) = session {
        if session.state != super::super::PlanningSessionStateInput::CandidateReview
            || session.candidate_snapshot.as_ref() != Some(accepted.candidate_snapshot)
        {
            return Err(LifecycleError::StaleContext);
        }
        super::super::require_planning_candidate_within_reopen_authority(
            connection,
            workspace_id,
            &accepted.action.project_path,
            &session,
            accepted.candidate_snapshot,
        )
        .await?;
    } else if accepted.prior_accepted_snapshot.is_some() {
        return Err(LifecycleError::StaleContext);
    }
    validate_planning_review_action(
        connection,
        workspace_id,
        accepted.action,
        accepted.prior_accepted_snapshot,
        accepted.candidate_snapshot,
        accepted.interrupted_stage,
        StoredAssignmentState::Accepted,
    )
    .await?;
    validate_planning_reconciliation(
        connection,
        workspace_id,
        &accepted.action.project_path,
        accepted.prior_accepted_snapshot,
        accepted.candidate_snapshot,
        accepted.invalidated_action_ids,
        accepted.preserved_action_ids,
        accepted.released_assignment_ids,
        accepted.invalidated_planning_finding_ids,
        accepted.invalidated_planning_review_evidence_ids,
        accepted.replacement_actions,
    )
    .await?;
    let expected_stage = planning_acceptance_stage(
        connection,
        workspace_id,
        &accepted.action.project_path,
        accepted.invalidated_action_ids,
        accepted.replacement_actions,
    )
    .await?;
    if accepted.lifecycle_advance.from != LifecycleStage::PlanningReview
        || accepted.lifecycle_advance.to != expected_stage
        || accepted.lifecycle_advance.basis_digest
            != candidate_review_basis_digest(
                accepted.prior_accepted_snapshot,
                accepted.candidate_snapshot,
                "accepted",
            )
    {
        return Err(LifecycleError::Corrupt(
            "accepted planning candidate has an invalid resume contract".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) struct AcceptedReopenRef<'a> {
    pub(in crate::coordination::lifecycle) accepted_action_id: &'a String,
    pub(in crate::coordination::lifecycle) invalidated_action_ids: &'a [String],
    pub(in crate::coordination::lifecycle) released_assignment_ids: &'a [AssignmentId],
    pub(in crate::coordination::lifecycle) replacement_actions: &'a [ActionRecord],
    pub(in crate::coordination::lifecycle) lifecycle_rewind: Option<&'a LifecycleAdvance>,
}

pub(in crate::coordination::lifecycle) async fn apply_accepted_reopened(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    reopened: AcceptedReopenRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let accepted =
        active_action_by_id(connection, workspace_id, reopened.accepted_action_id).await?;
    require_action_mutation_allowed(connection, &accepted).await?;
    if !reopened
        .invalidated_action_ids
        .contains(reopened.accepted_action_id)
        || reopened.replacement_actions.is_empty()
    {
        return Err(LifecycleError::Corrupt(
            "accepted correction does not supersede and replace its review closure".into(),
        ));
    }
    for assignment_id in reopened.released_assignment_ids {
        let mut rows = connection
            .sql_query(
                "SELECT action_id FROM coordination_action_projection
                 WHERE workspace_id = ? AND assignment_id = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(assignment_id.to_string()),
                ],
            )
            .await?;
        let action_id = rows
            .next()
            .await?
            .ok_or_else(|| {
                LifecycleError::Corrupt("released correction assignment has no action".into())
            })?
            .get::<String>(0)?;
        if !reopened.invalidated_action_ids.contains(&action_id) {
            return Err(LifecycleError::Corrupt(
                "released correction assignment is outside its invalidation closure".into(),
            ));
        }
    }
    invalidate_actions(
        connection,
        workspace_id,
        reopened.invalidated_action_ids,
        &[],
        event_sequence,
    )
    .await?;
    for replacement in reopened.replacement_actions {
        if replacement.state != StoredAssignmentState::Pending
            || replacement.assignment_id.is_some()
            || replacement.stage == LifecycleStage::TaskReview
        {
            return Err(LifecycleError::Corrupt(
                "accepted correction replacement is invalid".into(),
            ));
        }
        upsert_action(connection, replacement, event_sequence).await?;
    }
    if let Some(rewind) = reopened.lifecycle_rewind {
        if rewind.to != LifecycleStage::Implementation {
            return Err(LifecycleError::Corrupt(
                "accepted correction does not rewind to implementation".into(),
            ));
        }
        let project_path = reopened
            .replacement_actions
            .first()
            .map(|action| &action.project_path)
            .ok_or_else(|| {
                LifecycleError::Corrupt("accepted correction has no replacement project".into())
            })?;
        insert_lifecycle_advance(
            connection,
            workspace_id,
            project_path,
            rewind,
            event_sequence,
        )
        .await?;
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_finding_resolved(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    finding_id: &str,
    path: &HierarchyPath,
    planning_review_correction: Option<&PlanningReviewCorrection>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let action = match planning_review_correction {
        Some(correction) => {
            Some(active_action_by_id(connection, workspace_id, &correction.action.action_id).await?)
        }
        None if super::super::read_current_planning_session(connection, workspace_id, path)
            .await?
            .is_some_and(|session| {
                session.state == super::super::PlanningSessionStateInput::Drafting
            }) =>
        {
            None
        }
        None => Some(latest_action(connection, workspace_id, path).await?),
    };
    if let Some(action) = action.as_ref() {
        require_action_mutation_allowed(connection, action).await?;
    }
    require_resolvable_finding(connection, workspace_id, path, finding_id).await?;
    let changed = connection
        .sql_execute(
            "UPDATE coordination_findings SET disposition = 'resolved'
             WHERE workspace_id = ? AND finding_id = ? AND disposition = 'open'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(finding_id.to_owned()),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "finding resolution changed an unexpected row count".into(),
        ));
    }
    if let Some(correction) = planning_review_correction {
        apply_planning_review_return(
            connection,
            workspace_id,
            PlanningReviewReturnRef {
                action: &correction.action,
                accepted_snapshot: correction.accepted_snapshot.as_ref(),
                candidate_snapshot: &correction.candidate_snapshot,
                interrupted_stage: correction.interrupted_stage,
                discarded_action_ids: &correction.discarded_action_ids,
                replacement_author: correction.replacement_author.as_ref(),
                lifecycle_resume: &correction.lifecycle_resume,
            },
            &[],
            event_sequence,
        )
        .await?;
    }
    Ok(())
}

async fn apply_planning_review_return(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    correction: PlanningReviewReturnRef<'_>,
    preserved_finding_ids: &[String],
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_planning_review_return(connection, workspace_id, correction).await?;
    upsert_action(connection, correction.action, event_sequence).await?;
    super::planning_review::after_assignment_transition()?;
    let mut closed_action_ids = correction.discarded_action_ids.to_vec();
    closed_action_ids.push(correction.action.action_id.clone());
    invalidate_actions(
        connection,
        workspace_id,
        &closed_action_ids,
        preserved_finding_ids,
        event_sequence,
    )
    .await?;
    if let Some(author) = correction.replacement_author {
        require_fresh_action_id(connection, workspace_id, author).await?;
        require_fresh_unpublished_snapshot_id(connection, workspace_id, author).await?;
        upsert_action(connection, author, event_sequence).await?;
    }
    write_planning_projection(
        connection,
        workspace_id,
        &correction.action.project_path,
        &PlanningProjectionState {
            accepted: correction.accepted_snapshot.cloned(),
            candidate: None,
            interrupted_stage: None,
            candidate_origin: None,
            resume_stage: None,
        },
        event_sequence,
    )
    .await?;
    insert_lifecycle_advance(
        connection,
        workspace_id,
        &correction.action.project_path,
        correction.lifecycle_resume,
        event_sequence,
    )
    .await
}

async fn validate_planning_review_return(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    correction: PlanningReviewReturnRef<'_>,
) -> Result<(), LifecycleError> {
    validate_planning_review_action(
        connection,
        workspace_id,
        correction.action,
        correction.accepted_snapshot,
        correction.candidate_snapshot,
        correction.interrupted_stage,
        StoredAssignmentState::Returned,
    )
    .await?;
    let expected_discarded = candidate_return_discarded_action_ids(
        connection,
        workspace_id,
        &correction.action.project_path,
        correction.accepted_snapshot,
        correction.candidate_snapshot,
    )
    .await?;
    if correction.discarded_action_ids != expected_discarded {
        return Err(LifecycleError::Corrupt(
            "returned planning candidate discard set is invalid".into(),
        ));
    }
    if correction.lifecycle_resume.from != LifecycleStage::PlanningReview
        || correction.lifecycle_resume.to != correction.interrupted_stage
        || correction.lifecycle_resume.basis_digest
            != candidate_review_basis_digest(
                correction.accepted_snapshot,
                correction.candidate_snapshot,
                "returned",
            )
    {
        return Err(LifecycleError::Corrupt(
            "returned planning candidate has an invalid resume contract".into(),
        ));
    }
    let expected_author = None;
    if !same_optional_candidate_return_author(
        correction.replacement_author,
        expected_author.as_ref(),
    ) {
        return Err(LifecycleError::Corrupt(
            "returned planning candidate has an invalid author replacement".into(),
        ));
    }
    Ok(())
}

async fn validate_planning_review_action(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    accepted_snapshot: Option<&SnapshotBasis>,
    candidate_snapshot: &SnapshotBasis,
    interrupted_stage: LifecycleStage,
    expected_state: StoredAssignmentState,
) -> Result<(), LifecycleError> {
    let current = planning_projection_state(connection, workspace_id, &action.project_path).await?;
    let prior = active_action_by_id(connection, workspace_id, &action.action_id).await?;
    let outcome = match expected_state {
        StoredAssignmentState::Returned => SubmissionOutcome::Returned,
        StoredAssignmentState::Accepted => SubmissionOutcome::Accepted,
        _ => {
            return Err(LifecycleError::Corrupt(
                "planning candidate review has an invalid replay outcome".into(),
            ));
        }
    };
    let mut expected_action = action.clone();
    expected_action.state = prior.state;
    if current.accepted.as_ref() != accepted_snapshot
        || current.candidate.as_ref() != Some(candidate_snapshot)
        || current.interrupted_stage != Some(interrupted_stage)
        || project_stage(connection, workspace_id, &action.project_path).await?
            != Some(LifecycleStage::PlanningReview)
        || action.workspace_id != *workspace_id
        || action.target_path != action.project_path
        || action.role != CoordinationRole::Reviewer
        || action.action != StoredActionKind::Review
        || action.stage != LifecycleStage::PlanningReview
        || action.state != expected_state
        || action.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
        || action.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
        || prior != expected_action
        || (if prior.state == StoredAssignmentState::CheckedOut
            && outcome == SubmissionOutcome::Accepted
        {
            Some(StoredAssignmentState::Accepted)
        } else if prior.state == StoredAssignmentState::Pending
            && outcome == SubmissionOutcome::Returned
        {
            Some(StoredAssignmentState::Returned)
        } else {
            transition_state(prior.state, outcome)
        }) != Some(expected_state)
    {
        return Err(LifecycleError::Corrupt(
            "planning candidate review does not match its frozen basis".into(),
        ));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "replay validates one complete failure-atomic planning promotion"
)]
async fn validate_planning_reconciliation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    prior_accepted_snapshot: Option<&SnapshotBasis>,
    candidate_snapshot: &SnapshotBasis,
    invalidated_action_ids: &[String],
    preserved_action_ids: &[String],
    released_assignment_ids: &[AssignmentId],
    invalidated_planning_finding_ids: &[String],
    invalidated_planning_review_evidence_ids: &[String],
    replacement_actions: &[ActionRecord],
) -> Result<(), LifecycleError> {
    let expected = match prior_accepted_snapshot {
        Some(prior_snapshot) => {
            prepare_planning_reconciliation(
                connection,
                workspace_id,
                project_path,
                prior_snapshot,
                candidate_snapshot,
            )
            .await?
        }
        None => {
            initial_planning_reconciliation(
                connection,
                workspace_id,
                project_path,
                candidate_snapshot,
            )
            .await?
        }
    };
    let expected_released =
        expected_released_assignments(connection, workspace_id, &expected.invalidated_action_ids)
            .await?;
    if invalidated_action_ids != expected.invalidated_action_ids
        || preserved_action_ids != expected.preserved_action_ids
        || released_assignment_ids != expected_released
        || invalidated_planning_finding_ids != expected.invalidated_planning_finding_ids
        || invalidated_planning_review_evidence_ids
            != expected.invalidated_planning_review_evidence_ids
        || !same_replacement_action_set(replacement_actions, &expected.replacement_actions)
    {
        return Err(LifecycleError::Corrupt(
            "planning promotion does not match its derived reconciliation".into(),
        ));
    }
    let invalidated = invalidated_action_ids
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    let preserved = preserved_action_ids
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if invalidated.len() != invalidated_action_ids.len()
        || preserved.len() != preserved_action_ids.len()
        || !invalidated.is_disjoint(&preserved)
    {
        return Err(LifecycleError::Corrupt(
            "planning reconciliation action sets overlap or contain duplicates".into(),
        ));
    }
    for action_id in invalidated.iter().chain(&preserved) {
        let action = active_action_by_id(connection, workspace_id, action_id).await?;
        if action.project_path != *project_path
            || matches!(
                action.stage,
                LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
            )
        {
            return Err(LifecycleError::Corrupt(
                "planning reconciliation action is outside its project".into(),
            ));
        }
    }
    for replacement in replacement_actions {
        if replacement.workspace_id != *workspace_id
            || replacement.project_path != *project_path
            || replacement.state != StoredAssignmentState::Pending
            || replacement.assignment_id.is_some()
            || replacement.planning_snapshot_id.as_ref() != Some(&candidate_snapshot.id)
            || replacement.planning_snapshot_digest.as_ref() != Some(&candidate_snapshot.digest)
            || matches!(
                replacement.stage,
                LifecycleStage::AuthoredPlanning | LifecycleStage::PlanningReview
            )
        {
            return Err(LifecycleError::Corrupt(
                "planning reconciliation replacement contract is invalid".into(),
            ));
        }
        require_fresh_action_id(connection, workspace_id, replacement).await?;
    }
    for assignment_id in released_assignment_ids {
        let mut rows = connection
            .sql_query(
                "SELECT action_id FROM coordination_action_projection
                 WHERE workspace_id = ? AND assignment_id = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(assignment_id.to_string()),
                ],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| LifecycleError::Corrupt("released assignment has no action".into()))?;
        if !invalidated.contains(&row.get::<String>(0)?) {
            return Err(LifecycleError::Corrupt(
                "released assignment does not belong to an invalidated action".into(),
            ));
        }
    }
    validate_planning_evidence_ids(
        connection,
        workspace_id,
        "coordination_findings",
        "finding_id",
        invalidated_planning_finding_ids,
    )
    .await?;
    validate_planning_evidence_ids(
        connection,
        workspace_id,
        "coordination_planning_review_evidence",
        "evidence_id",
        invalidated_planning_review_evidence_ids,
    )
    .await?;
    Ok(())
}

async fn invalidate_actions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action_ids: &[String],
    preserved_finding_ids: &[String],
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    for action_id in action_ids {
        let changed = connection
            .sql_execute(
                "UPDATE coordination_action_projection
                 SET invalidated_sequence = ?, state = 'returned', last_sequence = ?
                 WHERE workspace_id = ? AND action_id = ? AND invalidated_sequence IS NULL",
                vec![
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(action_id.clone()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(LifecycleError::Corrupt(
                "planning reconciliation invalidated a missing action".into(),
            ));
        }
    }
    connection
        .sql_execute(
            "UPDATE coordination_findings SET invalidated_sequence = ?
             WHERE workspace_id = ? AND assignment_id IN (
                SELECT assignment_id FROM coordination_action_projection
                WHERE action_id IN (
                    SELECT value FROM json_each(?)
                )
             ) AND finding_id NOT IN (
                SELECT value FROM json_each(?)
             ) AND invalidated_sequence IS NULL",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(serde_json::to_string(action_ids)?),
                Value::Text(serde_json::to_string(preserved_finding_ids)?),
            ],
        )
        .await?;
    Ok(())
}

async fn validate_planning_evidence_ids(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    table: &str,
    id_column: &str,
    ids: &[String],
) -> Result<(), LifecycleError> {
    if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err(LifecycleError::Corrupt(
            "planning promotion evidence invalidations contain duplicates".into(),
        ));
    }
    for id in ids {
        let count = scalar_u64(
            connection,
            &format!(
                "SELECT COUNT(*) FROM {table}
                 WHERE workspace_id = ? AND {id_column} = ? AND invalidated_sequence IS NULL"
            ),
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(id.clone()),
            ],
        )
        .await?;
        if count != 1 {
            return Err(LifecycleError::Corrupt(
                "planning promotion references missing or stale evidence".into(),
            ));
        }
    }
    Ok(())
}

async fn invalidate_planning_evidence(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    finding_ids: &[String],
    review_evidence_ids: &[String],
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    for (table, id_column, ids) in [
        ("coordination_findings", "finding_id", finding_ids),
        (
            "coordination_planning_review_evidence",
            "evidence_id",
            review_evidence_ids,
        ),
    ] {
        for id in ids {
            let changed = connection
                .sql_execute(
                    &format!(
                        "UPDATE {table} SET invalidated_sequence = ?
                         WHERE workspace_id = ? AND {id_column} = ?
                           AND invalidated_sequence IS NULL"
                    ),
                    vec![
                        Value::Integer(to_i64(event_sequence)?),
                        Value::Text(workspace_id.to_string()),
                        Value::Text(id.clone()),
                    ],
                )
                .await?;
            if changed != 1 {
                return Err(LifecycleError::Corrupt(
                    "planning promotion failed to invalidate selected evidence".into(),
                ));
            }
        }
    }
    Ok(())
}
