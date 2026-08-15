use std::collections::BTreeMap;

use turso::{Connection, Value};

use super::super::{
    ActionRecord, LifecycleError, StoredAssignmentState, WorkspaceId, active_reservations,
    direct_reseed_action_id, reject_nonterminal_operations, release_git_reservation_in_transaction,
    to_i64, upsert_action,
};
use crate::coordination::{
    domain::EventId,
    git_store::ReservationRelease,
    reopen_contracts::StoredReopenReceipt,
    review_graph::{
        ActionPrerequisitesFact, ReviewGraphFact, ReviewGraphMutation, ReviewInvalidationFact,
        ReviewPrerequisite,
    },
    review_graph_storage,
    role::AssignmentStateInput,
    sha256,
    transaction_boundary::StoreSql as _,
};

pub(in crate::coordination::lifecycle) async fn apply(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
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

    for row in &result.reseeded_actions {
        let original = originals
            .values()
            .find(|original| {
                direct_reseed_action_id(receipt.command(), &original.action_id) == row.action_id
            })
            .ok_or_else(|| {
                LifecycleError::Corrupt(
                    "direct reopen replacement has no original action authority".into(),
                )
            })?;
        let graph_action_count = super::super::scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_action_prerequisite_set_projection
             WHERE workspace_id = ? AND action_path = ?
               AND action_generation = ? AND action_id = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(original.target_path.to_string()),
                Value::Integer(to_i64(original.generation)?),
                Value::Text(original.action_id.clone()),
            ],
        )
        .await?;
        if graph_action_count == 0 {
            continue;
        }
        if graph_action_count != 1 {
            return Err(LifecycleError::Corrupt(
                "direct reopen original review action authority is ambiguous".into(),
            ));
        }
        let mut prerequisites = Vec::with_capacity(row.waits_for.len());
        for prerequisite_receipt_id in &row.waits_for {
            let mut receipts = connection
                .sql_query(
                    "SELECT review_path, review_generation
                     FROM coordination_review_receipt_projection
                     WHERE workspace_id = ? AND receipt_id = ? LIMIT 2",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(prerequisite_receipt_id.clone()),
                    ],
                )
                .await?;
            let prerequisite = receipts.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "direct reopen prerequisite receipt authority is missing".into(),
                )
            })?;
            prerequisites.push(
                ReviewPrerequisite::new(
                    prerequisite.get::<String>(0)?,
                    u64::try_from(prerequisite.get::<i64>(1)?).map_err(|_| {
                        LifecycleError::Corrupt(
                            "direct reopen prerequisite generation is negative".into(),
                        )
                    })?,
                    prerequisite_receipt_id.clone(),
                )
                .map_err(|error| LifecycleError::Corrupt(error.to_string()))?,
            );
            if receipts.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "direct reopen prerequisite receipt authority is ambiguous".into(),
                ));
            }
        }
        let fact = ActionPrerequisitesFact::new(
            row.path.clone(),
            row.action_generation,
            row.action_id.clone(),
            prerequisites,
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        let request_key = format!(
            "role-direct-reopen-prerequisites-{}",
            sha256::digest_hex(format!("{}:{}", receipt.receipt_id(), row.action_id).as_bytes())
                .trim_start_matches("sha256:")
        );
        let mutation = ReviewGraphMutation::new(
            workspace_id.clone(),
            request_key,
            ReviewGraphFact::ActionPrerequisites(fact),
        )
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
        review_graph_storage::persist_in_transaction(connection, &mutation).await?;
    }

    if let Some(changed) = result
        .invalidated_reviews
        .iter()
        .find(|row| row.path == result.path && row.receipt_id.is_some())
    {
        let invalidated_receipts = result
            .invalidated_reviews
            .iter()
            .filter_map(|row| row.receipt_id.clone())
            .collect::<Vec<_>>();
        let invalidation = ReviewInvalidationFact::new(
            sha256::digest_hex(
                format!("direct-reopen-invalidation:{}", receipt.receipt_id()).as_bytes(),
            ),
            result.path.clone(),
            result.from_generation,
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
        let mut replacement: ActionRecord = original.clone();
        replacement.action_id.clone_from(&row.action_id);
        replacement.generation = row.action_generation;
        replacement.state = StoredAssignmentState::Pending;
        replacement.assignment_id = None;
        upsert_action(connection, &replacement, event_sequence).await?;
    }
    Ok(())
}
