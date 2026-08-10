use turso::{Connection, Value};

use super::super::{
    ActionRecord, LifecycleAdvance, LifecycleError, ParentReauthoringOpening,
    ParentReauthoringReturn, ParentReauthoringReviewTransition, PlanningCandidateOrigin,
    PlanningProjectionState, StoredActionKind, StoredAssignmentState, active_action_by_id,
    insert_lifecycle_advance, next_action_generation, parent_reauthoring_replacement_author,
    parent_reauthoring_review_basis_digest, parent_reauthoring_review_return_basis_digest,
    planning_projection_state, planning_review_action, prepare_planning_reconciliation,
    project_stage, read_action, require_fresh_action_id, role_cursor, same_replacement_action,
    scalar_u64, transition_state, upsert_action, validate_parent_reauthoring_candidate,
    validate_parent_reauthoring_reconciliation_matrix, workspace_runtime_by_id,
    write_planning_projection,
};

pub(in crate::coordination::lifecycle) async fn validate_review_returned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &super::super::planning_review_orchestration::PlanningSnapshotReturnedWithReview,
) -> Result<(), LifecycleError> {
    let authority = decision.parent_reauthoring.as_deref().ok_or_else(|| {
        LifecycleError::Corrupt("parent review return has no session binding".into())
    })?;
    let prior = active_action_by_id(connection, workspace_id, &decision.action.action_id).await?;
    let mut expected_action = decision.action.clone();
    expected_action.state = prior.state;
    let planning =
        planning_projection_state(connection, workspace_id, &decision.action.project_path).await?;
    let expected_author = parent_reauthoring_replacement_author(
        connection,
        workspace_id,
        &decision.action.project_path,
        authority,
    )
    .await?;
    if decision.action.workspace_id != *workspace_id
        || decision.action.target_path != decision.action.project_path
        || decision.action.role != CoordinationRole::Reviewer
        || decision.action.action != StoredActionKind::Review
        || decision.action.stage != LifecycleStage::PlanningReview
        || decision.action.state != StoredAssignmentState::Returned
        || prior != expected_action
        || transition_state(
            prior.state,
            crate::coordination::role::SubmissionOutcome::Returned,
        ) != Some(StoredAssignmentState::Returned)
        || planning.accepted.as_ref() != decision.accepted_snapshot.as_ref()
        || planning.candidate.as_ref() != Some(&decision.candidate_snapshot)
        || planning.candidate_origin != Some(PlanningCandidateOrigin::ParentReauthoring)
        || planning.resume_stage != Some(authority.interrupted_stage().get())
        || decision.accepted_snapshot.as_ref().is_none_or(|accepted| {
            accepted.id != *authority.base_snapshot_id()
                || accepted.digest != *authority.base_snapshot_digest()
        })
        || !decision.discarded_action_ids.is_empty()
        || decision
            .replacement_author
            .as_ref()
            .is_none_or(|author| !same_replacement_action(author, &expected_author))
        || decision.lifecycle_resume.from != LifecycleStage::PlanningReview
        || decision.lifecycle_resume.to != LifecycleStage::Reauthoring
        || decision.lifecycle_resume.basis_digest
            != parent_reauthoring_review_return_basis_digest(
                authority,
                &decision.candidate_snapshot,
            )
        || project_stage(connection, workspace_id, &decision.action.project_path).await?
            != Some(LifecycleStage::PlanningReview)
    {
        return Err(LifecycleError::Corrupt(
            "parent review return disagrees with its session candidate".into(),
        ));
    }
    let live = super::super::frozen_parent_reauthoring_authority(connection, &prior)
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("parent reviewer lost session binding".into()))?;
    if live != *authority {
        return Err(LifecycleError::Corrupt(
            "parent review return carries stale session authority".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_review_returned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &super::super::planning_review_orchestration::PlanningSnapshotReturnedWithReview,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_review_returned(connection, workspace_id, decision).await?;
    let authority = decision.parent_reauthoring.as_deref().ok_or_else(|| {
        LifecycleError::Corrupt("validated parent review return lost its binding".into())
    })?;
    let author = decision.replacement_author.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("validated parent review return lost its author".into())
    })?;
    upsert_action(connection, &decision.action, event_sequence).await?;
    super::planning_review::after_assignment_transition()?;
    connection
        .sql_execute(
            "UPDATE coordination_action_projection
             SET invalidated_sequence = ?, last_sequence = ?
             WHERE workspace_id = ? AND action_id = ? AND invalidated_sequence IS NULL",
            vec![
                Value::Integer(super::super::to_i64(event_sequence)?),
                Value::Integer(super::super::to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(decision.action.action_id.clone()),
            ],
        )
        .await?;
    require_fresh_action_id(connection, workspace_id, author).await?;
    upsert_action(connection, author, event_sequence).await?;
    write_planning_projection(
        connection,
        workspace_id,
        &decision.action.project_path,
        &PlanningProjectionState {
            accepted: decision.accepted_snapshot.clone(),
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
        &decision.action.project_path,
        &decision.lifecycle_resume,
        event_sequence,
    )
    .await?;
    let changed = connection
        .sql_execute(
            "UPDATE coordination_parent_reauthoring_projection
             SET state = 'authoring', author_action_id = ?, last_sequence = ?
             WHERE workspace_id = ? AND session_id = ? AND generation = ?
               AND state = 'candidate_review'",
            vec![
                Value::Text(author.action_id.clone()),
                Value::Integer(super::super::to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(authority.session_id().as_str().to_owned()),
                Value::Integer(super::super::to_i64(authority.generation().get())?),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "parent review return did not restore its authoring session".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn validate_review_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &super::super::planning_review_orchestration::PlanningSnapshotAcceptedWithReview,
) -> Result<(), LifecycleError> {
    let reconciliation = decision.parent_reauthoring.as_deref().ok_or_else(|| {
        LifecycleError::Corrupt("parent review acceptance has no reconciliation binding".into())
    })?;
    let authority = reconciliation.authority();
    let planning =
        planning_projection_state(connection, workspace_id, &decision.action.project_path).await?;
    let prior = decision.prior_accepted_snapshot.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("parent review acceptance has no prior accepted snapshot".into())
    })?;
    if decision.interrupted_stage != LifecycleStage::Implementation
        || planning.accepted.as_ref() != Some(prior)
        || planning.candidate.as_ref() != Some(&decision.candidate_snapshot)
        || planning.candidate_origin != Some(PlanningCandidateOrigin::ParentReauthoring)
        || planning.resume_stage != Some(authority.interrupted_stage().get())
        || prior.id != *authority.base_snapshot_id()
        || prior.digest != *authority.base_snapshot_digest()
        || decision.lifecycle_advance.from != LifecycleStage::PlanningReview
        || decision.lifecycle_advance.to != LifecycleStage::Implementation
        || project_stage(connection, workspace_id, &decision.action.project_path).await?
            != Some(LifecycleStage::PlanningReview)
    {
        return Err(LifecycleError::Corrupt(
            "parent review acceptance disagrees with its candidate session".into(),
        ));
    }
    let live = super::super::frozen_parent_reauthoring_authority(connection, &decision.action)
        .await?
        .ok_or_else(|| {
            LifecycleError::Corrupt("parent review acceptance lost session authority".into())
        })?;
    if live != *authority {
        return Err(LifecycleError::Corrupt(
            "parent review acceptance carries stale session authority".into(),
        ));
    }
    let expected = super::super::derive_parent_reauthoring_reconciliation(
        connection,
        prior,
        &decision.candidate_snapshot,
        authority.clone(),
    )
    .await?;
    if expected != *reconciliation {
        return Err(LifecycleError::Corrupt(
            "parent review acceptance carries a non-deterministic scope matrix".into(),
        ));
    }
    let derived = prepare_planning_reconciliation(
        connection,
        workspace_id,
        &decision.action.project_path,
        prior,
        &decision.candidate_snapshot,
    )
    .await?;
    validate_parent_reauthoring_reconciliation_matrix(
        connection,
        workspace_id,
        &decision.action.project_path,
        &derived,
        reconciliation,
    )
    .await?;
    let session_matches = super::super::scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_parent_reauthoring_projection
         WHERE workspace_id = ? AND session_id = ? AND parent_entity_id = ?
           AND parent_path = ? AND generation = ? AND accepted_snapshot_id = ?
           AND accepted_snapshot_digest = ? AND interrupted_stage = ?
           AND state = 'candidate_review'",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(authority.session_id().as_str().to_owned()),
            Value::Text(authority.parent_entity_id().to_string()),
            Value::Text(authority.scope().parent().to_string()),
            Value::Integer(super::super::to_i64(authority.generation().get())?),
            Value::Text(authority.base_snapshot_id().to_string()),
            Value::Text(authority.base_snapshot_digest().as_str().to_owned()),
            Value::Text(super::super::stage_text(authority.interrupted_stage().get()).to_owned()),
        ],
    )
    .await?;
    if session_matches != 1 {
        return Err(LifecycleError::Corrupt(
            "parent review acceptance session projection is stale".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_review_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &super::super::planning_review_orchestration::PlanningSnapshotAcceptedWithReview,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let reconciliation = decision.parent_reauthoring.as_deref().ok_or_else(|| {
        LifecycleError::Corrupt("validated parent acceptance lost reconciliation".into())
    })?;
    let authority = reconciliation.authority();
    let changed = connection
        .sql_execute(
            "UPDATE coordination_parent_reauthoring_projection
             SET state = 'resumed', last_sequence = ?
             WHERE workspace_id = ? AND session_id = ? AND parent_entity_id = ?
               AND generation = ? AND state = 'candidate_review'",
            vec![
                Value::Integer(super::super::to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(authority.session_id().as_str().to_owned()),
                Value::Text(authority.parent_entity_id().to_string()),
                Value::Integer(super::super::to_i64(authority.generation().get())?),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "parent review acceptance did not resume exactly one session".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn validate_persisted_review_accepted(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision: &super::super::planning_review_orchestration::PlanningSnapshotAcceptedWithReview,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let reconciliation = decision.parent_reauthoring.as_deref().ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent acceptance lost reconciliation".into())
    })?;
    let authority = reconciliation.authority();
    let prior = decision.prior_accepted_snapshot.as_ref().ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent acceptance has no base snapshot".into())
    })?;
    if decision.command.outcome != crate::coordination::role::SubmissionOutcome::Accepted
        || decision.action.workspace_id != *workspace_id
        || decision.action.role != CoordinationRole::Reviewer
        || decision.action.action != StoredActionKind::Review
        || decision.action.stage != LifecycleStage::PlanningReview
        || decision.action.state != StoredAssignmentState::Accepted
        || decision.interrupted_stage != LifecycleStage::Implementation
        || prior.id != *authority.base_snapshot_id()
        || prior.digest != *authority.base_snapshot_digest()
        || decision.lifecycle_advance.from != LifecycleStage::PlanningReview
        || decision.lifecycle_advance.to != LifecycleStage::Implementation
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent acceptance envelope is inconsistent".into(),
        ));
    }
    let expected = super::super::derive_parent_reauthoring_reconciliation(
        connection,
        prior,
        &decision.candidate_snapshot,
        authority.clone(),
    )
    .await?;
    if expected != *reconciliation {
        return Err(LifecycleError::Corrupt(
            "persisted parent acceptance scope is inconsistent".into(),
        ));
    }
    let persisted_action = read_action(connection, &decision.action.action_id).await?;
    if persisted_action != decision.action {
        return Err(LifecycleError::Corrupt(
            "persisted parent acceptance review action disagrees".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, project_path, from_stage, to_stage, basis_digest,
                    recorded_sequence
             FROM coordination_lifecycle_decisions WHERE decision_id = ? LIMIT 2",
            vec![Value::Text(decision.lifecycle_advance.decision_id.clone())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent acceptance lifecycle decision is missing".into())
    })?;
    if row.get::<String>(0)? != workspace_id.to_string()
        || row.get::<String>(1)? != decision.action.project_path.to_string()
        || row.get::<String>(2)? != "planning_review"
        || row.get::<String>(3)? != "implementation"
        || row.get::<String>(4)? != decision.lifecycle_advance.basis_digest.as_str()
        || u64::try_from(row.get::<i64>(5)?).ok() != Some(event_sequence)
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent acceptance lifecycle decision disagrees".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn validate_administrative_review_return(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    recovery: &super::super::planning_review_administration::PlanningSnapshotAdministrativeReturn,
) -> Result<(), LifecycleError> {
    let authority = recovery.parent_reauthoring.as_deref().ok_or_else(|| {
        LifecycleError::Corrupt("administrative parent review return has no binding".into())
    })?;
    let prior = active_action_by_id(connection, workspace_id, &recovery.action.action_id).await?;
    let mut expected_action = recovery.action.clone();
    expected_action.state = prior.state;
    let planning =
        planning_projection_state(connection, workspace_id, &recovery.action.project_path).await?;
    if recovery.action.workspace_id != *workspace_id
        || recovery.action.role != CoordinationRole::Reviewer
        || recovery.action.action != StoredActionKind::Review
        || recovery.action.stage != LifecycleStage::PlanningReview
        || recovery.action.state != StoredAssignmentState::Returned
        || prior != expected_action
        || transition_state(
            prior.state,
            crate::coordination::role::SubmissionOutcome::Returned,
        ) != Some(StoredAssignmentState::Returned)
        || planning.accepted.as_ref() != recovery.accepted_snapshot.as_ref()
        || planning.candidate.as_ref() != Some(&recovery.candidate_snapshot)
        || planning.candidate_origin != Some(PlanningCandidateOrigin::ParentReauthoring)
        || planning.resume_stage != Some(authority.interrupted_stage().get())
        || !recovery.discarded_action_ids.is_empty()
        || recovery.replacement_author.is_some()
        || recovery.lifecycle_resume.is_some()
        || project_stage(connection, workspace_id, &recovery.action.project_path).await?
            != Some(LifecycleStage::PlanningReview)
    {
        return Err(LifecycleError::Corrupt(
            "administrative parent review return changed candidate-review state".into(),
        ));
    }
    let live = super::super::frozen_parent_reauthoring_authority(connection, &prior)
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("parent reviewer lost session binding".into()))?;
    if live != *authority {
        return Err(LifecycleError::Corrupt(
            "administrative parent review return carries stale authority".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_administrative_review_return(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    recovery: &super::super::planning_review_administration::PlanningSnapshotAdministrativeReturn,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_administrative_review_return(connection, workspace_id, recovery).await?;
    upsert_action(connection, &recovery.action, event_sequence).await?;
    super::planning_review::after_assignment_transition()
}

pub(in crate::coordination::lifecycle) async fn validate_review_transition(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    derived_actions: &[ActionRecord],
    lifecycle_advance: Option<&LifecycleAdvance>,
    review: &ParentReauthoringReviewTransition,
) -> Result<(), LifecycleError> {
    let prior = active_action_by_id(connection, workspace_id, &action.action_id).await?;
    let mut expected_action = action.clone();
    expected_action.state = prior.state;
    let planning =
        planning_projection_state(connection, workspace_id, &action.project_path).await?;
    if action.workspace_id != *workspace_id
        || action.target_path != *review.authority.scope().parent()
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Accepted
        || prior != expected_action
        || transition_state(
            prior.state,
            crate::coordination::role::SubmissionOutcome::Accepted,
        ) != Some(StoredAssignmentState::Accepted)
        || planning.candidate.as_ref() != Some(&review.candidate_snapshot)
        || planning.candidate_origin != Some(PlanningCandidateOrigin::ParentReauthoring)
        || planning.resume_stage != Some(review.authority.interrupted_stage().get())
        || project_stage(connection, workspace_id, &action.project_path).await?
            != Some(LifecycleStage::Reauthoring)
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring author acceptance has an invalid review binding".into(),
        ));
    }
    validate_parent_reauthoring_candidate(
        connection,
        workspace_id,
        &action.project_path,
        planning.accepted.as_ref(),
        &review.candidate_snapshot,
        &review.authority,
    )
    .await
    .map_err(|error| {
        LifecycleError::Corrupt(format!(
            "parent reauthoring author acceptance has an invalid candidate: {error}"
        ))
    })?;
    let generation = next_action_generation(
        connection,
        workspace_id,
        &action.project_path,
        StoredActionKind::Review,
    )
    .await?;
    let expected_review = planning_review_action(
        workspace_id,
        &action.project_path,
        generation,
        &review.candidate_snapshot,
    );
    if derived_actions.len() != 1 || !same_replacement_action(&derived_actions[0], &expected_review)
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring acceptance created an invalid planning review".into(),
        ));
    }
    let advance = lifecycle_advance.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring acceptance has no lifecycle transition".into())
    })?;
    if advance.from != LifecycleStage::Reauthoring
        || advance.to != LifecycleStage::PlanningReview
        || advance.basis_digest
            != parent_reauthoring_review_basis_digest(&review.authority, &review.candidate_snapshot)
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring acceptance has an invalid lifecycle transition".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_review_transition(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    review: &ParentReauthoringReviewTransition,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let changed = connection
        .sql_execute(
            "UPDATE coordination_parent_reauthoring_projection
             SET state = 'candidate_review', last_sequence = ?
             WHERE workspace_id = ? AND session_id = ? AND parent_entity_id = ?
               AND author_action_id = ? AND generation = ? AND state = 'authoring'",
            vec![
                Value::Integer(super::super::to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(review.authority.session_id().as_str().to_owned()),
                Value::Text(review.authority.parent_entity_id().to_string()),
                Value::Text(action.action_id.clone()),
                Value::Integer(super::super::to_i64(review.authority.generation().get())?),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring session did not enter candidate review".into(),
        ));
    }
    Ok(())
}
use crate::coordination::{
    domain::{ActionKind, CoordinationRole, EventId, LifecycleStage, WorkspaceId},
    parent_reauthoring::{ParentCompletionBasis, ParentReauthoringGenerationCursor},
    parent_reauthoring_storage,
    path::{EntityKind, HierarchyPath},
    transaction_boundary::StoreSql as _,
};

pub(in crate::coordination::lifecycle) async fn apply_returned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returning: &ParentReauthoringReturn,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &returning.command;
    let action = &returning.action;
    if command.workspace_id() != workspace_id
        || command.parent_path() != &action.target_path
        || command.generation().get() != action.generation
        || action.workspace_id != *workspace_id
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Returned
        || action.assignment_id.as_ref() != Some(&returning.released_assignment_id)
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring return command or action disagrees".into(),
        ));
    }
    let expected_workspace_sequence = role_cursor(connection, workspace_id)
        .await?
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("role cursor overflow".into()))?;
    if workspace_sequence != expected_workspace_sequence {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring return workspace sequence is not contiguous".into(),
        ));
    }
    if project_stage(connection, workspace_id, &action.project_path).await?
        != Some(LifecycleStage::Reauthoring)
        || returning.lifecycle_resume.from != LifecycleStage::Reauthoring
        || returning.lifecycle_resume.to != returning.interrupted_stage.get()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring return restores an invalid stage".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT project_entity_id, parent_entity_id, generation, opened_sequence,
                    interrupted_stage, author_action_id, state
             FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND session_id = ? AND parent_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(returning.session_id.as_str().to_owned()),
                Value::Text(command.parent_path().to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring return session is missing".into())
    })?;
    if row.get::<String>(0)? != returning.project_entity_id.to_string()
        || row.get::<String>(1)? != returning.parent_entity_id.to_string()
        || u64::try_from(row.get::<i64>(2)?).ok() != Some(returning.session_generation.get())
        || u64::try_from(row.get::<i64>(3)?).ok() != Some(returning.opened_sequence.get())
        || super::super::parse_stage(&row.get::<String>(4)?)? != returning.interrupted_stage.get()
        || row.get::<String>(5)? != action.action_id
        || row.get::<String>(6)? != "authoring"
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring return session facts disagree".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT action.state, context.context_digest
             FROM coordination_action_projection action
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = action.assignment_id
             WHERE action.action_id = ? AND action.workspace_id = ? LIMIT 2",
            vec![
                Value::Text(action.action_id.clone()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring return assignment is missing".into())
    })?;
    if !matches!(row.get::<String>(0)?.as_str(), "checked_out" | "blocked")
        || row.get::<String>(1)? != command.context_digest().as_str()
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring return reservation or context disagrees".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT origin.entity_id, origin.canonical_path, origin.creation_sequence,
                    entity.archived
             FROM coordination_parent_reauthoring_entities origin
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = origin.workspace_id
              AND entity.entity_id = origin.entity_id
              AND entity.canonical_path = origin.canonical_path
             WHERE origin.workspace_id = ? AND origin.session_id = ?
             ORDER BY origin.creation_sequence, origin.entity_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(returning.session_id.as_str().to_owned()),
            ],
        )
        .await?;
    let mut observed = Vec::new();
    while let Some(row) = rows.next().await? {
        if row.get::<i64>(3)? != 0 {
            return Err(LifecycleError::Corrupt(
                "parent reauthoring entity was archived before return".into(),
            ));
        }
        observed.push(
            crate::coordination::parent_reauthoring::ParentReauthoringCreatedEntity::new(
                crate::coordination::domain::EntityId::parse(row.get::<String>(0)?)?,
                HierarchyPath::parse(&row.get::<String>(1)?)?,
                crate::coordination::parent_reauthoring::ParentReauthoringSequence::new(
                    u64::try_from(row.get::<i64>(2)?).map_err(|_| {
                        LifecycleError::Corrupt("negative reauthoring entity sequence".into())
                    })?,
                )?,
            ),
        );
    }
    if observed != returning.created_entities {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring return entity order or set disagrees".into(),
        ));
    }
    for entity in &returning.created_entities {
        let changed = connection
            .sql_execute(
                "UPDATE coordination_entity_projection
                 SET archived = 1, last_sequence = ?
                 WHERE workspace_id = ? AND entity_id = ? AND canonical_path = ?
                   AND archived = 0",
                vec![
                    Value::Integer(super::super::to_i64(event_sequence)?),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(entity.entity_id().to_string()),
                    Value::Text(entity.path().to_string()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(LifecycleError::Corrupt(
                "parent reauthoring entity archive transition disagrees".into(),
            ));
        }
    }

    upsert_action(connection, action, event_sequence).await?;
    let changed = connection
        .sql_execute(
            "UPDATE coordination_parent_reauthoring_projection
             SET state = 'returned', last_sequence = ?
             WHERE workspace_id = ? AND session_id = ? AND author_action_id = ?
               AND state = 'authoring'",
            vec![
                Value::Integer(super::super::to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(returning.session_id.as_str().to_owned()),
                Value::Text(action.action_id.clone()),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring session return transition disagrees".into(),
        ));
    }
    insert_lifecycle_advance(
        connection,
        workspace_id,
        &action.project_path,
        &returning.lifecycle_resume,
        event_sequence,
    )
    .await
}

pub(in crate::coordination::lifecycle) async fn validate_persisted_returned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returning: &ParentReauthoringReturn,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &returning.command;
    let action = &returning.action;
    if command.workspace_id() != workspace_id
        || command.parent_path() != &action.target_path
        || command.generation().get() != action.generation
        || action.workspace_id != *workspace_id
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Returned
        || action.assignment_id.as_ref() != Some(&returning.released_assignment_id)
        || returning.lifecycle_resume.from != LifecycleStage::Reauthoring
        || returning.lifecycle_resume.to != returning.interrupted_stage.get()
        || returning.lifecycle_resume.basis_digest
            != super::super::parent_reauthoring_mutation::return_basis_digest(
                command,
                &returning.session_id,
                &returning.created_entities,
            )?
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent reauthoring return is internally inconsistent".into(),
        ));
    }
    let persisted_action = read_action(connection, &action.action_id).await?;
    if persisted_action != *action {
        return Err(LifecycleError::Corrupt(
            "persisted parent reauthoring returned action disagrees".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT project_entity_id, parent_entity_id, generation, opened_sequence,
                    interrupted_stage, author_action_id, state, last_sequence
             FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND session_id = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(returning.session_id.as_str().to_owned()),
            ],
        )
        .await?;
    if let Some(row) = rows.next().await?
        && (row.get::<String>(0)? != returning.project_entity_id.to_string()
            || row.get::<String>(1)? != returning.parent_entity_id.to_string()
            || u64::try_from(row.get::<i64>(2)?).ok() != Some(returning.session_generation.get())
            || u64::try_from(row.get::<i64>(3)?).ok() != Some(returning.opened_sequence.get())
            || super::super::parse_stage(&row.get::<String>(4)?)?
                != returning.interrupted_stage.get()
            || row.get::<String>(5)? != action.action_id
            || row.get::<String>(6)? != "returned"
            || u64::try_from(row.get::<i64>(7)?).ok() != Some(event_sequence)
            || rows.next().await?.is_some())
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent returned session projection disagrees".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT last_sequence, invalidated_sequence
             FROM coordination_action_projection WHERE action_id = ? LIMIT 2",
            vec![Value::Text(action.action_id.clone())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent returned action sequence is missing".into())
    })?;
    if u64::try_from(row.get::<i64>(0)?).ok() != Some(event_sequence)
        || row.get::<Option<i64>>(1)?.is_some()
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent returned action sequence disagrees".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT assignment.state, context.context_digest
             FROM coordination_assignments assignment
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = assignment.assignment_id
             WHERE assignment.assignment_id = ? AND assignment.workspace_id = ?
               AND assignment.target_path = ? AND assignment.generation = ? LIMIT 2",
            vec![
                Value::Text(returning.released_assignment_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(command.parent_path().to_string()),
                Value::Integer(super::super::to_i64(command.generation().get())?),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent return reservation is missing".into())
    })?;
    if row.get::<String>(0)? != "returned"
        || row.get::<String>(1)? != command.context_digest().as_str()
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent return reservation or context disagrees".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT origin.entity_id, origin.canonical_path, origin.creation_sequence,
                    entity.archived, entity.last_sequence
             FROM coordination_parent_reauthoring_entities origin
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = origin.workspace_id
              AND entity.entity_id = origin.entity_id
              AND entity.canonical_path = origin.canonical_path
             WHERE origin.workspace_id = ? AND origin.session_id = ?
             ORDER BY origin.creation_sequence, origin.entity_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(returning.session_id.as_str().to_owned()),
            ],
        )
        .await?;
    let mut observed = Vec::new();
    while let Some(row) = rows.next().await? {
        if row.get::<i64>(3)? != 1 || u64::try_from(row.get::<i64>(4)?).ok() != Some(event_sequence)
        {
            return Err(LifecycleError::Corrupt(
                "persisted parent return entity archive transition disagrees".into(),
            ));
        }
        observed.push(
            crate::coordination::parent_reauthoring::ParentReauthoringCreatedEntity::new(
                crate::coordination::domain::EntityId::parse(row.get::<String>(0)?)?,
                HierarchyPath::parse(&row.get::<String>(1)?)?,
                crate::coordination::parent_reauthoring::ParentReauthoringSequence::new(
                    u64::try_from(row.get::<i64>(2)?).map_err(|_| {
                        LifecycleError::Corrupt("negative reauthoring entity sequence".into())
                    })?,
                )?,
            ),
        );
    }
    if observed != returning.created_entities {
        return Err(LifecycleError::Corrupt(
            "persisted parent return entity order or set disagrees".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT workspace_sequence FROM coordination_parent_reauthoring_receipts
             WHERE workspace_id = ? AND session_id = ? AND parent_entity_id = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(returning.session_id.as_str().to_owned()),
                Value::Text(returning.parent_entity_id.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent return opening receipt is missing".into())
    })?;
    if u64::try_from(row.get::<i64>(0)?).ok() != Some(returning.opened_sequence.get())
        || returning.opened_sequence.get() >= workspace_sequence
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent return opening/return order disagrees".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, project_path, from_stage, to_stage, basis_digest,
                    recorded_sequence
             FROM coordination_lifecycle_decisions WHERE decision_id = ? LIMIT 2",
            vec![Value::Text(returning.lifecycle_resume.decision_id.clone())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("persisted parent return lifecycle decision is missing".into())
    })?;
    if row.get::<String>(0)? != workspace_id.to_string()
        || row.get::<String>(1)? != action.project_path.to_string()
        || row.get::<String>(2)? != "reauthoring"
        || super::super::parse_stage(&row.get::<String>(3)?)? != returning.interrupted_stage.get()
        || row.get::<String>(4)? != returning.lifecycle_resume.basis_digest.as_str()
        || u64::try_from(row.get::<i64>(5)?).ok() != Some(event_sequence)
        || rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent return lifecycle decision disagrees".into(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_opened(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    opening: &ParentReauthoringOpening,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &opening.command;
    let session = &opening.session;
    let project_path = command.scope().project();
    if command.actor_workspace_id() != workspace_id
        || session.workspace_id() != workspace_id
        || session.scope().parent() != command.scope().parent()
        || session.reason() != command.reason()
        || session.opened_sequence().get() != workspace_sequence
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring actor, scope, reason, or sequence disagrees".into(),
        ));
    }
    let expected_workspace_sequence = role_cursor(connection, workspace_id)
        .await?
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("role cursor overflow".into()))?;
    if workspace_sequence != expected_workspace_sequence {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring workspace sequence is not contiguous".into(),
        ));
    }
    let runtime = workspace_runtime_by_id(connection, workspace_id).await?;
    if runtime.incarnation_id() != command.actor_incarnation() {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring actor incarnation disagrees with its workspace".into(),
        ));
    }
    let entity = super::super::parent_reauthoring_mutation::resolve_parent_entity(
        connection,
        workspace_id,
        command,
    )
    .await?;
    let project_entity_id = super::super::parent_reauthoring_mutation::resolve_project_entity(
        connection,
        workspace_id,
        &project_path,
    )
    .await?;
    if entity.archived
        || &entity.id != session.parent_entity_id()
        || &project_entity_id != session.project_entity_id()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring entity identity or archive state disagrees".into(),
        ));
    }
    validate_recorded_completion_basis(
        connection,
        workspace_id,
        command.scope().parent(),
        &project_path,
        session.completion_basis(),
        CompletionProjectionMoment::OpeningPreState,
    )
    .await?;
    let observed_stage = project_stage(connection, workspace_id, &project_path)
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("reopened project is not started".into()))?;
    if session.interrupted_stage().get() != observed_stage
        || (command.scope().parent().kind() == EntityKind::Project
            && observed_stage != LifecycleStage::Complete)
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring interrupted stage drifted".into(),
        ));
    }
    let current_generation = parent_reauthoring_storage::current_generation(
        connection,
        workspace_id,
        entity.id.as_str(),
    )
    .await?;
    if current_generation != command.expected_generation().get()
        || ParentReauthoringGenerationCursor::new(current_generation)?.advance()?
            != session.generation()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring generation is not contiguous".into(),
        ));
    }
    if parent_reauthoring_storage::active_project_session(
        connection,
        workspace_id,
        project_entity_id.as_str(),
    )
    .await?
    .is_some()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring open overlaps an active project session".into(),
        ));
    }
    super::super::parent_reauthoring_mutation::require_no_active_project_assignment(
        connection,
        workspace_id,
        &project_path,
    )
    .await
    .map_err(|_| {
        LifecycleError::Corrupt(
            "parent reauthoring open overlaps a checked-out or blocked action".into(),
        )
    })?;

    let action = &opening.author_action;
    let expected_action_generation = next_action_generation(
        connection,
        workspace_id,
        command.scope().parent(),
        StoredActionKind::Author,
    )
    .await?;
    if action.action_id != session.author_action_id().to_string()
        || action.workspace_id != *workspace_id
        || action.project_path != project_path
        || action.target_path != *command.scope().parent()
        || action.generation != expected_action_generation
        || action.generation != session.author_action_generation().get()
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Pending
        || action.precedence != 1
        || action.assignment_id.is_some()
        || action.planning_snapshot_id.as_ref() != Some(session.completion_basis().snapshot_id())
        || action.planning_snapshot_digest.as_ref()
            != Some(session.completion_basis().snapshot_digest())
        || !action.dependencies.is_empty()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring author action contract drifted".into(),
        ));
    }
    let advance = &opening.lifecycle_advance;
    if advance.from != observed_stage
        || advance.to != LifecycleStage::Reauthoring
        || advance.basis_digest
            != super::super::parent_reauthoring_mutation::opening_basis_digest(command, session)?
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring lifecycle transition drifted".into(),
        ));
    }

    upsert_action(connection, action, event_sequence).await?;
    insert_lifecycle_advance(
        connection,
        workspace_id,
        &project_path,
        advance,
        event_sequence,
    )
    .await?;
    let result_json = serde_json::to_string(&session.result())?;
    parent_reauthoring_storage::insert_opened(
        connection,
        command,
        session,
        event_id,
        event_sequence,
        workspace_sequence,
        &result_json,
    )
    .await?;
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn validate_persisted_opened(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    opening: &ParentReauthoringOpening,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &opening.command;
    let session = &opening.session;
    let project_path = command.scope().project();
    let runtime = workspace_runtime_by_id(connection, workspace_id).await?;
    let entity = super::super::parent_reauthoring_mutation::resolve_parent_entity(
        connection,
        workspace_id,
        command,
    )
    .await?;
    let project_entity_id = super::super::parent_reauthoring_mutation::resolve_project_entity(
        connection,
        workspace_id,
        &project_path,
    )
    .await?;
    validate_recorded_completion_basis(
        connection,
        workspace_id,
        command.scope().parent(),
        &project_path,
        session.completion_basis(),
        CompletionProjectionMoment::PersistedActiveSession,
    )
    .await?;
    let action = &opening.author_action;
    let advance = &opening.lifecycle_advance;
    if command.actor_workspace_id() != workspace_id
        || session.workspace_id() != workspace_id
        || runtime.incarnation_id() != command.actor_incarnation()
        || session.scope().parent() != command.scope().parent()
        || session.reason() != command.reason()
        || session.opened_sequence().get() != workspace_sequence
        || entity.archived
        || &entity.id != session.parent_entity_id()
        || &project_entity_id != session.project_entity_id()
        || (command.scope().parent().kind() == EntityKind::Project
            && session.interrupted_stage().get() != LifecycleStage::Complete)
        || command.expected_generation().advance()? != session.generation()
        || action.action_id != session.author_action_id().to_string()
        || action.workspace_id != *workspace_id
        || action.project_path != project_path
        || action.target_path != *command.scope().parent()
        || action.generation != session.author_action_generation().get()
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Pending
        || action.precedence != 1
        || action.assignment_id.is_some()
        || action.planning_snapshot_id.as_ref() != Some(session.completion_basis().snapshot_id())
        || action.planning_snapshot_digest.as_ref()
            != Some(session.completion_basis().snapshot_digest())
        || !action.dependencies.is_empty()
        || advance.from != session.interrupted_stage().get()
        || advance.to != LifecycleStage::Reauthoring
        || advance.basis_digest
            != super::super::parent_reauthoring_mutation::opening_basis_digest(command, session)?
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent reauthoring opened event is internally inconsistent".into(),
        ));
    }
    parent_reauthoring_storage::validate_persisted_opened(
        connection,
        command,
        session,
        action,
        advance,
        event_id,
        event_sequence,
        workspace_sequence,
    )
    .await
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompletionProjectionMoment {
    // Replay observes the exact projection immediately before the open event.
    OpeningPreState,
    // T02 persists only active `authoring` sessions, so exact-v7 startup may
    // compare their prerequisite evidence with the current projection. Later
    // terminal-session replay must use the frozen event facts at its opening
    // point instead of requiring historical actions to remain current.
    PersistedActiveSession,
}

impl CompletionProjectionMoment {
    const fn description(self) -> &'static str {
        match self {
            Self::OpeningPreState => "opening pre-state",
            Self::PersistedActiveSession => "active-session current projection",
        }
    }
}

async fn validate_recorded_completion_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    parent_path: &HierarchyPath,
    project_path: &HierarchyPath,
    basis: &ParentCompletionBasis,
    projection_moment: CompletionProjectionMoment,
) -> Result<(), LifecycleError> {
    if basis.workspace_id() != workspace_id || basis.parent_path() != parent_path {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring completion basis scope disagrees".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, scope_path, content_digest
             FROM coordination_planning_snapshots WHERE snapshot_id = ? LIMIT 2",
            vec![Value::Text(basis.snapshot_id().to_string())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("recorded parent completion snapshot is missing".into())
    })?;
    let snapshot_matches = row.get::<String>(0)? == workspace_id.to_string()
        && row.get::<String>(1)? == project_path.to_string()
        && row.get::<String>(2)? == basis.snapshot_digest().as_str()
        && rows.next().await?.is_none();
    if !snapshot_matches {
        return Err(LifecycleError::Corrupt(
            "recorded parent completion snapshot identity disagrees".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT entity_path FROM coordination_snapshot_revisions
             WHERE snapshot_id = ? ORDER BY entity_path",
            vec![Value::Text(basis.snapshot_id().to_string())],
        )
        .await?;
    let mut members = Vec::new();
    while let Some(row) = rows.next().await? {
        members.push(HierarchyPath::parse(&row.get::<String>(0)?)?);
    }
    if !members.contains(parent_path) {
        return Err(LifecycleError::Corrupt(
            "recorded parent is absent from its completion snapshot".into(),
        ));
    }
    let tasks = members
        .iter()
        .filter(|member| member.kind() == EntityKind::Task && member.is_descendant_of(parent_path))
        .cloned()
        .collect::<Vec<_>>();
    let cycles = members
        .iter()
        .filter(|member| {
            member.kind() == EntityKind::Cycle
                && (*member == parent_path || member.is_descendant_of(parent_path))
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut expected_members = tasks.clone();
    if matches!(
        parent_path.kind(),
        EntityKind::Initiative | EntityKind::Sequence | EntityKind::Cycle
    ) {
        expected_members.extend(cycles.clone());
    }
    expected_members.sort();
    expected_members.dedup();
    if tasks.is_empty()
        || (matches!(parent_path.kind(), EntityKind::Sequence | EntityKind::Cycle)
            && !cycles.iter().any(|cycle| {
                tasks
                    .iter()
                    .any(|task| task.parent().as_ref() == Some(cycle))
            }))
        || expected_members != basis.required_member_paths()
    {
        return Err(LifecycleError::Corrupt(
            "recorded parent completion members disagree".into(),
        ));
    }

    let mut expected_actions = Vec::new();
    match parent_path.kind() {
        EntityKind::Project => {
            expected_actions.push((
                parent_path.clone(),
                StoredActionKind::Publish,
                LifecycleStage::AuthorizedPublication,
            ));
        }
        EntityKind::Initiative | EntityKind::Sequence | EntityKind::Cycle => {
            for task in tasks {
                expected_actions.push((
                    task.clone(),
                    StoredActionKind::Implement,
                    LifecycleStage::Implementation,
                ));
                expected_actions.push((task, StoredActionKind::Review, LifecycleStage::TaskReview));
            }
            for cycle in cycles {
                expected_actions.push((
                    cycle,
                    StoredActionKind::Review,
                    LifecycleStage::HolisticCycleReview,
                ));
            }
            if parent_path.kind() == EntityKind::Initiative {
                expected_actions.push((
                    parent_path.clone(),
                    StoredActionKind::Review,
                    LifecycleStage::InitiativeSprawlReview,
                ));
                expected_actions.push((
                    parent_path.clone(),
                    StoredActionKind::Verify,
                    LifecycleStage::SemverClassification,
                ));
            }
        }
        EntityKind::Task => {
            return Err(LifecycleError::Corrupt(
                "task cannot have a parent reauthoring completion basis".into(),
            ));
        }
    }
    for evidence in basis.required_actions() {
        if !evidence.accepted() || !evidence.noninvalidated() {
            return Err(LifecycleError::Corrupt(
                "recorded parent completion action was not frozen as accepted and noninvalidated"
                    .into(),
            ));
        }
        let observed = (
            evidence.target_path().clone(),
            stored_action_kind(evidence.action_kind()),
            evidence.lifecycle_stage(),
        );
        let Some(index) = expected_actions
            .iter()
            .position(|expected| expected == &observed)
        else {
            return Err(LifecycleError::Corrupt(
                "recorded parent completion action identity disagrees".into(),
            ));
        };
        expected_actions.remove(index);

        let mut rows = connection
            .sql_query(
                "SELECT workspace_id, target_path, generation, action_kind,
                        lifecycle_stage, state, planning_snapshot_id,
                        planning_snapshot_digest, invalidated_sequence
                 FROM coordination_action_projection WHERE action_id = ? LIMIT 2",
                vec![Value::Text(evidence.action_id().to_owned())],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::Corrupt("recorded parent completion action is missing".into())
        })?;
        let snapshot_id = row.get::<Option<String>>(6)?;
        let snapshot_digest = row.get::<Option<String>>(7)?;
        let state = row.get::<String>(5)?;
        let invalidated_sequence = row.get::<Option<i64>>(8)?;
        if row.get::<String>(0)? != workspace_id.to_string()
            || row.get::<String>(1)? != evidence.target_path().to_string()
            || u64::try_from(row.get::<i64>(2)?).ok() != Some(evidence.generation())
            || action_kind(&row.get::<String>(3)?)? != stored_action_kind(evidence.action_kind())
            || lifecycle_stage(&row.get::<String>(4)?)? != evidence.lifecycle_stage()
            || snapshot_id.as_deref()
                != evidence
                    .planning_snapshot_id()
                    .map(ToString::to_string)
                    .as_deref()
            || snapshot_digest.as_deref()
                != evidence
                    .planning_snapshot_digest()
                    .map(|digest| digest.as_str().to_owned())
                    .as_deref()
            || rows.next().await?.is_some()
        {
            return Err(LifecycleError::Corrupt(format!(
                "recorded parent completion action disagrees with the {}",
                projection_moment.description()
            )));
        }

        let current = state == "accepted" && invalidated_sequence.is_none();
        let historically_reconciled = if projection_moment
            == CompletionProjectionMoment::PersistedActiveSession
            && state == "returned"
            && invalidated_sequence.is_some()
        {
            scalar_u64(
                connection,
                "SELECT COUNT(*)
                 FROM coordination_role_events event,
                      json_each(event.payload_json, '$.decision.invalidated_action_ids') invalidated
                 WHERE event.workspace_id = ?
                   AND event.command_kind = 'planning_snapshot_accepted_with_review'
                   AND json_extract(
                       event.payload_json,
                       '$.decision.parent_reauthoring.authority.scope'
                   ) = ?
                   AND json_extract(
                       event.payload_json,
                       '$.decision.parent_reauthoring.authority.base_snapshot_id'
                   ) = ?
                   AND invalidated.value = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(parent_path.to_string()),
                    Value::Text(basis.snapshot_id().to_string()),
                    Value::Text(evidence.action_id().to_owned()),
                ],
            )
            .await?
                == 1
        } else {
            false
        };
        if !current && !historically_reconciled {
            return Err(LifecycleError::Corrupt(format!(
                "recorded parent completion action disagrees with the {}",
                projection_moment.description()
            )));
        }

        if !current {
            continue;
        }
        let mut rows = connection
            .sql_query(
                "SELECT MAX(generation) FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = ?
                   AND lifecycle_stage = ? AND invalidated_sequence IS NULL",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(evidence.target_path().to_string()),
                    Value::Text(action_kind_text(evidence.action_kind()).to_owned()),
                    Value::Text(super::super::stage_text(evidence.lifecycle_stage()).to_owned()),
                ],
            )
            .await?;
        let highest_generation = rows
            .next()
            .await?
            .ok_or_else(|| {
                LifecycleError::Corrupt("completion action query returned no row".into())
            })?
            .get::<Option<i64>>(0)?
            .and_then(|generation| u64::try_from(generation).ok());
        if highest_generation != Some(evidence.generation()) || rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(format!(
                "recorded parent completion action is not highest-generation in the {}",
                projection_moment.description()
            )));
        }
    }
    if !expected_actions.is_empty() {
        return Err(LifecycleError::Corrupt(
            "recorded parent completion action set is incomplete".into(),
        ));
    }
    Ok(())
}

const fn stored_action_kind(value: ActionKind) -> StoredActionKind {
    match value {
        ActionKind::Author => StoredActionKind::Author,
        ActionKind::Implement => StoredActionKind::Implement,
        ActionKind::Review => StoredActionKind::Review,
        ActionKind::Verify => StoredActionKind::Verify,
        ActionKind::Generate => StoredActionKind::Generate,
        ActionKind::Publish => StoredActionKind::Publish,
    }
}

const fn action_kind_text(value: ActionKind) -> &'static str {
    match value {
        ActionKind::Author => "author",
        ActionKind::Implement => "implement",
        ActionKind::Review => "review",
        ActionKind::Verify => "verify",
        ActionKind::Generate => "generate",
        ActionKind::Publish => "publish",
    }
}

fn action_kind(value: &str) -> Result<StoredActionKind, LifecycleError> {
    match value {
        "author" => Ok(StoredActionKind::Author),
        "implement" => Ok(StoredActionKind::Implement),
        "review" => Ok(StoredActionKind::Review),
        "verify" => Ok(StoredActionKind::Verify),
        "generate" => Ok(StoredActionKind::Generate),
        "publish" => Ok(StoredActionKind::Publish),
        "complete" => Ok(StoredActionKind::Complete),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown recorded completion action kind '{value}'"
        ))),
    }
}

fn lifecycle_stage(value: &str) -> Result<LifecycleStage, LifecycleError> {
    super::super::parse_stage(value)
}
