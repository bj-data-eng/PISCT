use turso::{Connection, Value};

use super::super::{
    ActionRecord, FrozenAssignmentContext, FrozenCoordinatorAuthority, LifecycleAdvance,
    LifecycleError, LifecycleStage, StoredActionKind, StoredAssignmentState,
    StoredRepositoryAuthority, WorkspaceId, active_action_by_id,
    current_implementation_dependency_graph, insert_lifecycle_advance,
    require_action_mutation_allowed, to_i64, upsert_action, validate_dependency_graph,
    validate_static_assignment_authority,
};
use crate::coordination::transaction_boundary::StoreSql as _;

pub(in crate::coordination::lifecycle) struct AssignmentCheckoutRef<'a> {
    pub(in crate::coordination::lifecycle) action: &'a ActionRecord,
    pub(in crate::coordination::lifecycle) context: &'a FrozenAssignmentContext,
    pub(in crate::coordination::lifecycle) authority: &'a FrozenCoordinatorAuthority,
}

pub(in crate::coordination::lifecycle) async fn apply_assignment_checked_out(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    checkout: AssignmentCheckoutRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_static_assignment_authority(checkout.action, checkout.context, checkout.authority)?;
    upsert_action(connection, checkout.action, event_sequence).await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_role_assignment_context (
                assignment_id, workspace_id, target_path, generation, context_digest,
                policy_blob_id, policy_digest, snapshot_digest, planning_context_digest,
                prompt_json, repository_basis_json, created_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(checkout.context.assignment_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(checkout.action.target_path.to_string()),
                Value::Integer(to_i64(checkout.action.generation)?),
                Value::Text(checkout.context.context_digest.as_str().to_owned()),
                Value::Text(checkout.context.policy_blob_id.clone()),
                Value::Text(checkout.context.policy_digest.as_str().to_owned()),
                Value::Text(checkout.context.snapshot_digest.as_str().to_owned()),
                Value::Text(checkout.context.planning_context_digest.as_str().to_owned()),
                Value::Text(checkout.context.prompt_json.clone()),
                Value::Text(serde_json::to_string(&StoredRepositoryAuthority {
                    repository_basis: checkout.context.repository_basis.clone(),
                    authority: checkout.authority.clone(),
                })?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

pub(in crate::coordination::lifecycle) struct AssignmentTransitionRef<'a> {
    pub(in crate::coordination::lifecycle) action: &'a ActionRecord,
    pub(in crate::coordination::lifecycle) derived_actions: &'a [ActionRecord],
    pub(in crate::coordination::lifecycle) invalidated_action_ids: &'a [String],
    pub(in crate::coordination::lifecycle) lifecycle_advance: Option<&'a LifecycleAdvance>,
}

pub(in crate::coordination::lifecycle) async fn apply_assignment_transitioned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    transition: AssignmentTransitionRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    upsert_action(connection, transition.action, event_sequence).await?;
    for id in transition.invalidated_action_ids {
        connection
            .sql_execute(
                "UPDATE coordination_action_projection
                 SET invalidated_sequence = ?, state = 'returned', last_sequence = ?
                 WHERE action_id = ?",
                vec![
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Text(id.clone()),
                ],
            )
            .await?;
    }
    for derived in transition.derived_actions {
        upsert_action(connection, derived, event_sequence).await?;
    }
    if let Some(advance) = transition.lifecycle_advance {
        insert_lifecycle_advance(
            connection,
            workspace_id,
            &transition.action.project_path,
            advance,
            event_sequence,
        )
        .await?;
    }
    if transition.action.stage == LifecycleStage::AuthorizedPublication
        && transition.action.action == StoredActionKind::Publish
        && transition.action.state == StoredAssignmentState::Accepted
    {
        super::direct_reopen::close_after_publication(
            connection,
            workspace_id,
            &transition.action.project_path,
            event_sequence,
        )
        .await?;
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn apply_returned_retried(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    returned_action_id: &str,
    new_action: &ActionRecord,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let returned = active_action_by_id(connection, workspace_id, returned_action_id).await?;
    validate_returned_retry(&returned, returned_action_id, new_action)?;
    connection
        .sql_execute(
            "UPDATE coordination_action_projection
             SET invalidated_sequence = ?, last_sequence = ?
             WHERE action_id = ? AND invalidated_sequence IS NULL",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(returned_action_id.to_owned()),
            ],
        )
        .await?;
    upsert_action(connection, new_action, event_sequence).await
}

pub(in crate::coordination::lifecycle) async fn apply_dependencies_edited(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    action: &ActionRecord,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let current = active_action_by_id(connection, workspace_id, &action.action_id).await?;
    require_action_mutation_allowed(connection, &current).await?;
    if current.workspace_id != action.workspace_id
        || current.project_path != action.project_path
        || current.target_path != action.target_path
        || current.generation != action.generation
        || current.role != action.role
        || current.action != action.action
        || current.stage != action.stage
        || current.state != action.state
        || current.precedence != action.precedence
        || current.assignment_id != action.assignment_id
        || current.planning_snapshot_id != action.planning_snapshot_id
        || current.planning_snapshot_digest != action.planning_snapshot_digest
    {
        return Err(LifecycleError::Corrupt(
            "dependency event changed non-dependency action state".into(),
        ));
    }
    let mut graph =
        current_implementation_dependency_graph(connection, workspace_id, &action.project_path)
            .await?;
    graph.insert(
        action.target_path.clone(),
        action.dependencies.iter().cloned().collect(),
    );
    validate_dependency_graph(&graph).map_err(LifecycleError::Corrupt)?;
    upsert_action(connection, action, event_sequence).await
}

fn validate_returned_retry(
    returned: &ActionRecord,
    returned_action_id: &str,
    retry: &ActionRecord,
) -> Result<(), LifecycleError> {
    let expected_generation = returned
        .generation
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("assignment generation overflow".into()))?;
    if returned.action_id != returned_action_id
        || returned.state != StoredAssignmentState::Returned
        || retry.action_id == returned.action_id
        || retry.workspace_id != returned.workspace_id
        || retry.project_path != returned.project_path
        || retry.target_path != returned.target_path
        || retry.generation != expected_generation
        || retry.role != returned.role
        || retry.action != returned.action
        || retry.stage != returned.stage
        || retry.state != StoredAssignmentState::Pending
        || retry.precedence != returned.precedence
        || retry.assignment_id.is_some()
        || retry.planning_snapshot_id != returned.planning_snapshot_id
        || retry.planning_snapshot_digest != returned.planning_snapshot_digest
        || retry.dependencies != returned.dependencies
    {
        return Err(LifecycleError::Corrupt(
            "returned retry does not preserve the prior assignment contract".into(),
        ));
    }
    Ok(())
}
