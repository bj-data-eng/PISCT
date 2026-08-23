use std::collections::BTreeMap;

use turso::{Connection, Value};

use super::super::{
    ActionRecord, LifecycleError, LifecycleStage, StoredAssignmentState, WorkspaceId,
    active_reservations, direct_reseed_action_id, project_stage, reject_nonterminal_operations,
    release_git_reservation_in_transaction, to_i64, upsert_action, workflow_destination,
};
use crate::coordination::{
    domain::EventId,
    git_store::ReservationRelease,
    path::HierarchyPath,
    reopen_contracts::StoredReopenReceipt,
    review_graph::{ReviewGraphFact, ReviewGraphMutation, ReviewInvalidationFact},
    review_graph_storage,
    role::AssignmentStateInput,
    sha256,
    transaction_boundary::StoreSql as _,
    workflow::{TransitionTrigger, WorkflowTransitionPredicate},
};

pub(in crate::coordination::lifecycle) async fn apply(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    replacement_actions: &[ActionRecord],
    event_id: &EventId,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let result = receipt.result();
    let mut originals = BTreeMap::new();
    for row in &result.invalidated_reviews {
        let action = super::super::read_action(connection, &row.action_id).await?;
        if action.workspace_id != *workspace_id
            || action.target_path.to_string() != row.path
            || action.generation != row.action_generation
            || AssignmentStateInput::from(action.state) != row.prior_state
        {
            return Err(LifecycleError::Corrupt(
                "direct reopen action authority differs from its receipt".into(),
            ));
        }
        originals.insert(action.action_id.clone(), action);
    }
    let original_refs = originals.values().collect::<Vec<_>>();
    reject_nonterminal_operations(connection, &original_refs).await?;
    for assignment in active_reservations(connection, &original_refs).await? {
        release_git_reservation_in_transaction(
            connection,
            &assignment,
            ReservationRelease::PlanningRevision,
        )
        .await?;
    }

    let changed = result
        .invalidated_reviews
        .iter()
        .find(|row| row.path == result.path && row.receipt_id.is_some())
        .or_else(|| {
            if receipt.command().path().kind() == crate::coordination::path::EntityKind::Sequence {
                result.invalidated_reviews.iter().find(|row| {
                    HierarchyPath::parse(&row.path).is_ok_and(|path| {
                        path.kind() == crate::coordination::path::EntityKind::Initiative
                            && row.receipt_id.is_some()
                    })
                })
            } else {
                None
            }
        });
    if let Some(changed) = changed {
        let invalidated_receipts = result
            .invalidated_reviews
            .iter()
            .filter_map(|row| row.receipt_id.clone())
            .collect::<Vec<_>>();
        let invalidation = ReviewInvalidationFact::new(
            sha256::digest_hex(
                format!("direct-reopen-invalidation:{}", receipt.receipt_id()).as_bytes(),
            ),
            changed.path.clone(),
            changed.action_generation,
            changed.action_id.clone(),
            invalidated_receipts,
            sha256::digest_hex(
                format!(
                    "direct-reopen-reason:{}",
                    receipt.command().command_digest()
                )
                .as_bytes(),
            ),
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        let mutation = ReviewGraphMutation::new(
            workspace_id.clone(),
            format!("role-direct-reopen-invalidation-{event_id}"),
            ReviewGraphFact::ReviewInvalidated(invalidation),
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        review_graph_storage::persist_in_transaction(connection, &mutation).await?;
    }

    for original in originals.values() {
        let changed = connection
            .sql_execute(
                "UPDATE coordination_action_projection
                 SET invalidated_sequence = ?, state = 'returned', last_sequence = ?
                 WHERE workspace_id = ? AND action_id = ?
                   AND invalidated_sequence IS NULL",
                vec![
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(original.action_id.clone()),
                ],
            )
            .await?;
        if changed != 1 {
            return Err(LifecycleError::Corrupt(
                "direct reopen invalidated a missing or stale action".into(),
            ));
        }
    }

    if replacement_actions.len() != originals.len() {
        return Err(LifecycleError::Corrupt(
            "direct reopen replacement action census differs from its closure".into(),
        ));
    }
    for original in originals.values() {
        let expected_id = direct_reseed_action_id(receipt.command(), &original.action_id);
        let row = result
            .reseeded_actions
            .iter()
            .find(|row| row.action_id == expected_id)
            .ok_or_else(|| {
                LifecycleError::Corrupt(
                    "direct reopen receipt omits its deterministic replacement action".into(),
                )
            })?;
        let replacement = replacement_actions
            .iter()
            .find(|replacement| replacement.action_id == row.action_id)
            .ok_or_else(|| {
                LifecycleError::Corrupt(
                    "direct reopen replacement action ledger authority is missing".into(),
                )
            })?;
        let mut expected: ActionRecord = original.clone();
        expected.action_id.clone_from(&row.action_id);
        expected.generation = row.action_generation;
        expected.state = StoredAssignmentState::Pending;
        expected.assignment_id = None;
        if replacement != &expected {
            return Err(LifecycleError::Corrupt(
                "direct reopen replacement action differs from its original authority".into(),
            ));
        }
        upsert_action(connection, replacement, event_sequence).await?;
    }
    let project_path = HierarchyPath::parse(&result.project_path)?;
    if project_stage(connection, workspace_id, &project_path).await?
        != Some(LifecycleStage::Complete)
    {
        return Err(LifecycleError::Corrupt(
            "direct reopen did not begin from a completed project".into(),
        ));
    }
    let destination = workflow_destination(
        Some(LifecycleStage::Complete),
        TransitionTrigger::DirectReopen,
        WorkflowTransitionPredicate::DirectReopenValidated,
    )?
    .ok_or_else(|| LifecycleError::Corrupt("direct reopen cannot remain complete".into()))?;
    super::lifecycle_generation::apply_lifecycle_transitioned(
        connection,
        workspace_id,
        super::lifecycle_generation::LifecycleTransitionRef {
            decision_id: event_id.as_str(),
            project_path: &project_path,
            from: LifecycleStage::Complete,
            to: destination,
        },
        event_sequence,
    )
    .await?;
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn close_after_publication(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let changed = connection
        .sql_execute(
            "UPDATE coordination_direct_reopen_currentness_projection
             SET selected_document_currentness = 'closed', last_event_sequence = ?
             WHERE workspace_id = ? AND project_path = ?
               AND selected_document_currentness = 'current'",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    if changed > 1 {
        return Err(LifecycleError::Corrupt(
            "publication closed more than one direct reconciliation".into(),
        ));
    }
    Ok(())
}
