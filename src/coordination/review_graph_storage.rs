use std::collections::BTreeSet;

use turso::{Connection, Value};
use uuid::Uuid;

#[cfg(test)]
use turso::Database;

use super::{
    domain::WorkspaceId,
    review_graph::{
        BoundaryLevel, ReducedReviewGraph, ReviewGraphFact, ReviewGraphModelError,
        ReviewGraphMutation, ReviewGraphReceipt, StoredReviewGraphEvent, invalidation_closure,
        reduce,
    },
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{MutationClassification, MutationProcedure, StoreSql as _},
};

pub(super) async fn persist(
    store: &CoordinationStore,
    mutation: ReviewGraphMutation,
) -> Result<ReviewGraphReceipt, CoordinationStoreError> {
    let _writer = store.writer.lock().await;
    let mut connection = store.database.connect()?;
    let transaction = super::transaction_boundary::begin_mutation(
        &mut connection,
        MutationProcedure::PersistReviewGraph,
        MutationClassification::LifecycleReviewGraphMutation,
    )
    .await?;

    let result = persist_in_transaction(&transaction, &mutation).await;
    match result {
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

pub(super) async fn persist_in_transaction(
    connection: &Connection,
    mutation: &ReviewGraphMutation,
) -> Result<ReviewGraphReceipt, CoordinationStoreError> {
    let command_json = mutation.canonical_json().map_err(invalid_model)?;
    let command_digest = mutation.digest().map_err(invalid_model)?;

    // Receipt lookup intentionally precedes every current-state and projection guard.
    if let Some(receipt) =
        exact_receipt(connection, mutation, &command_json, &command_digest).await?
    {
        validate_read_only(connection).await?;
        return Ok(receipt);
    }

    let mut events = read_events(connection).await?;
    let sequence = events.last().map_or(Ok(1_u64), |event| {
        checked_next(event.sequence, "event sequence")
    })?;
    let workspace_sequence = events
        .iter()
        .rev()
        .find(|event| event.workspace_id == mutation.workspace_id.to_string())
        .map_or(Ok(1_u64), |event| {
            checked_next(event.workspace_sequence, "workspace event sequence")
        })?;
    let event_id = Uuid::now_v7().to_string();
    let fact_json = serde_json::to_string(&mutation.fact)?;
    let result = mutation.result();
    let result_json = serde_json::to_string(&result)?;
    if command_json.len() > 1_048_576
        || fact_json.len() > 1_048_576
        || result_json.len() > 1_048_576
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "review graph command or receipt exceeds 1 MiB".into(),
        });
    }
    events.push(StoredReviewGraphEvent {
        sequence,
        event_id: event_id.clone(),
        workspace_sequence,
        workspace_id: mutation.workspace_id.to_string(),
        request_key: mutation.request_key.clone(),
        command_digest: command_digest.clone(),
        command_json: command_json.clone(),
        kind: mutation.fact.kind().to_owned(),
        subject_path: mutation.fact.subject_path().to_owned(),
        generation: mutation.fact.generation(),
        fact_json: fact_json.clone(),
        fact: mutation.fact.clone(),
    });
    let state = reduce(&events).map_err(invalid_model)?;

    connection
        .sql_execute(
            "INSERT INTO coordination_review_graph_events (
                sequence, event_id, workspace_sequence, workspace_id,
                request_key, command_digest, command_json, kind,
                subject_path, generation, fact_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Integer(to_i64(sequence)?),
                Value::Text(event_id.clone()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(mutation.workspace_id.to_string()),
                Value::Text(mutation.request_key.clone()),
                Value::Text(command_digest.clone()),
                Value::Text(command_json.clone()),
                Value::Text(mutation.fact.kind().to_owned()),
                Value::Text(mutation.fact.subject_path().to_owned()),
                Value::Integer(to_i64(mutation.fact.generation())?),
                Value::Text(fact_json),
            ],
        )
        .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_review_graph_operation_receipts (
                workspace_id, request_key, event_id, event_sequence,
                workspace_sequence, command_digest, command_json, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(mutation.workspace_id.to_string()),
                Value::Text(mutation.request_key.clone()),
                Value::Text(event_id),
                Value::Integer(to_i64(sequence)?),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(command_digest),
                Value::Text(command_json),
                Value::Text(result_json),
            ],
        )
        .await?;
    rewrite_workspace(connection, &mutation.workspace_id, &state).await?;
    validate_projection(connection, &state).await?;
    Ok(result)
}

async fn exact_receipt(
    connection: &Connection,
    mutation: &ReviewGraphMutation,
    command_json: &str,
    command_digest: &str,
) -> Result<Option<ReviewGraphReceipt>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt.event_id, receipt.event_sequence,
                    receipt.workspace_sequence, receipt.command_digest,
                    receipt.command_json, receipt.result_json,
                    event.workspace_id, event.request_key, event.command_digest,
                    event.command_json, event.kind, event.subject_path,
                    event.generation, event.fact_json
             FROM coordination_review_graph_operation_receipts receipt
             LEFT JOIN coordination_review_graph_events event
               ON event.sequence = receipt.event_sequence
              AND event.event_id = receipt.event_id
             WHERE receipt.workspace_id = ? AND receipt.request_key = ?
             LIMIT 1",
            vec![
                Value::Text(mutation.workspace_id.to_string()),
                Value::Text(mutation.request_key.clone()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let stored_command_digest = row.get::<String>(3)?;
    let stored_command_json = row.get::<String>(4)?;
    if stored_command_digest != command_digest || stored_command_json != command_json {
        return Err(CoordinationStoreError::ReviewGraphIdempotencyConflict {
            request_key: mutation.request_key.clone(),
        });
    }
    let event_workspace = row.get::<Option<String>>(6)?.ok_or_else(|| {
        corrupt(
            0,
            "review graph operation receipt references a missing event",
        )
    })?;
    let event_request = row
        .get::<Option<String>>(7)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event request"))?;
    let event_digest = row
        .get::<Option<String>>(8)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event digest"))?;
    let event_command = row
        .get::<Option<String>>(9)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event command"))?;
    let event_kind = row
        .get::<Option<String>>(10)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event kind"))?;
    let event_subject = row
        .get::<Option<String>>(11)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event subject"))?;
    let event_generation = row
        .get::<Option<i64>>(12)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event generation"))?;
    let event_fact = row
        .get::<Option<String>>(13)?
        .ok_or_else(|| corrupt(0, "review graph operation receipt has no event fact"))?;
    let expected_fact = serde_json::to_string(&mutation.fact)?;
    if event_workspace != mutation.workspace_id.to_string()
        || event_request != mutation.request_key
        || event_digest != command_digest
        || event_command != command_json
        || event_kind != mutation.fact.kind()
        || event_subject != mutation.fact.subject_path()
        || from_i64(event_generation, 0)? != mutation.fact.generation()
        || event_fact != expected_fact
    {
        return Err(corrupt(
            0,
            "review graph event and operation receipt diverge",
        ));
    }
    let result_json = row.get::<String>(5)?;
    let receipt = serde_json::from_str::<ReviewGraphReceipt>(&result_json)
        .map_err(|error| corrupt(0, format!("invalid review graph receipt JSON: {error}")))?;
    if receipt != mutation.result() || serde_json::to_string(&receipt)? != result_json {
        return Err(corrupt(
            0,
            "review graph semantic receipt is not byte-exact",
        ));
    }
    Ok(Some(receipt))
}

pub(super) async fn validate_exact_receipt_read_only(
    connection: &Connection,
    mutation: &ReviewGraphMutation,
) -> Result<ReviewGraphReceipt, CoordinationStoreError> {
    let command_json = mutation.canonical_json().map_err(invalid_model)?;
    let command_digest = mutation.digest().map_err(invalid_model)?;
    let receipt = exact_receipt(connection, mutation, &command_json, &command_digest)
        .await?
        .ok_or_else(|| corrupt(0, "review graph authority event has no exact receipt"))?;
    validate_read_only(connection).await?;
    Ok(receipt)
}

pub(super) async fn validate_exact_receipt_bounded(
    connection: &Connection,
    mutation: &ReviewGraphMutation,
) -> Result<ReviewGraphReceipt, CoordinationStoreError> {
    let command_json = mutation.canonical_json().map_err(invalid_model)?;
    let command_digest = mutation.digest().map_err(invalid_model)?;
    exact_receipt(connection, mutation, &command_json, &command_digest)
        .await?
        .ok_or_else(|| corrupt(0, "review graph authority event has no exact receipt"))
}

pub(super) async fn validate_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let events = read_events(connection).await?;
    let state = reduce(&events).map_err(invalid_model)?;
    validate_operation_receipts(connection, &events).await?;
    validate_projection(connection, &state).await
}

pub(super) async fn reduced_state(
    connection: &Connection,
) -> Result<ReducedReviewGraph, CoordinationStoreError> {
    let events = read_events(connection).await?;
    reduce(&events).map_err(invalid_model)
}

pub(super) async fn derive_invalidation_receipts(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    changed_path: &str,
    changed_generation: u64,
) -> Result<Vec<String>, CoordinationStoreError> {
    let events = read_events(connection).await?;
    let state = reduce(&events).map_err(invalid_model)?;
    invalidation_closure(
        &state,
        &workspace_id.to_string(),
        changed_path,
        changed_generation,
    )
    .map_err(invalid_model)
}

async fn validate_operation_receipts(
    connection: &Connection,
    events: &[StoredReviewGraphEvent],
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, request_key, event_id, event_sequence,
                    workspace_sequence, command_digest, command_json, result_json
             FROM coordination_review_graph_operation_receipts
             ORDER BY event_sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut receipt_count = 0_usize;
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(3)?, 0)?;
        let event = events
            .iter()
            .find(|event| event.sequence == sequence)
            .ok_or_else(|| corrupt(sequence, "review graph receipt has no authority event"))?;
        let command_json = row.get::<String>(6)?;
        let mutation =
            serde_json::from_str::<ReviewGraphMutation>(&command_json).map_err(|error| {
                corrupt(
                    sequence,
                    format!("invalid review graph command JSON: {error}"),
                )
            })?;
        mutation.fact.validate().map_err(invalid_model)?;
        let canonical_command_json = mutation.canonical_json().map_err(invalid_model)?;
        let expected_digest = mutation.digest().map_err(invalid_model)?;
        let result_json = row.get::<String>(7)?;
        let result = serde_json::from_str::<ReviewGraphReceipt>(&result_json).map_err(|error| {
            corrupt(
                sequence,
                format!("invalid review graph result JSON: {error}"),
            )
        })?;
        if row.get::<String>(0)? != event.workspace_id
            || row.get::<String>(1)? != event.request_key
            || row.get::<String>(2)? != event.event_id
            || from_i64(row.get::<i64>(4)?, sequence)? != event.workspace_sequence
            || row.get::<String>(5)? != event.command_digest
            || command_json != canonical_command_json
            || command_json != event.command_json
            || event.command_digest != expected_digest
            || mutation.workspace_id.to_string() != event.workspace_id
            || mutation.request_key != event.request_key
            || mutation.fact != event.fact
            || result != mutation.result()
            || serde_json::to_string(&result)? != result_json
        {
            return Err(corrupt(
                sequence,
                "review graph event, command, and receipt differ",
            ));
        }
        receipt_count += 1;
    }
    if receipt_count != events.len() {
        return Err(corrupt(
            0,
            "review graph authority event is missing its operation receipt",
        ));
    }
    Ok(())
}

pub(super) async fn rebuild_all(connection: &Connection) -> Result<(), CoordinationStoreError> {
    let events = read_events(connection).await?;
    let state = reduce(&events).map_err(invalid_model)?;
    validate_operation_receipts(connection, &events).await?;
    let workspaces = events
        .iter()
        .map(|event| event.workspace_id.clone())
        .collect::<BTreeSet<_>>();
    for workspace in workspaces {
        let workspace_id = WorkspaceId::parse(workspace)
            .map_err(|error| corrupt(0, format!("invalid review graph workspace: {error}")))?;
        rewrite_workspace(connection, &workspace_id, &state).await?;
    }
    validate_projection(connection, &state).await
}

#[cfg(test)]
pub(super) async fn clear_for_rebuild(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute_batch(
            "DELETE FROM coordination_cycle_materialization_projection;
             DELETE FROM coordination_review_invalidation_projection;
             DELETE FROM coordination_review_receipt_projection;
             DELETE FROM coordination_boundary_review_basis_projection;
             DELETE FROM coordination_action_prerequisite_projection;
             DELETE FROM coordination_action_prerequisite_set_projection;",
        )
        .await?;
    Ok(())
}

pub(super) async fn purge_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), CoordinationStoreError> {
    for table in [
        "coordination_cycle_materialization_projection",
        "coordination_review_invalidation_projection",
        "coordination_review_receipt_projection",
        "coordination_boundary_review_basis_projection",
        "coordination_action_prerequisite_projection",
        "coordination_action_prerequisite_set_projection",
        "coordination_review_graph_operation_receipts",
        "coordination_review_graph_events",
    ] {
        connection
            .sql_execute(
                &format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace_id.to_string())],
            )
            .await?;
    }
    Ok(())
}

async fn read_events(
    connection: &Connection,
) -> Result<Vec<StoredReviewGraphEvent>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_sequence, workspace_id,
                    request_key, command_digest, command_json, kind,
                    subject_path, generation, fact_json
             FROM coordination_review_graph_events ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        let command_json = row.get::<String>(6)?;
        let fact_json = row.get::<String>(10)?;
        let fact = serde_json::from_str::<ReviewGraphFact>(&fact_json).map_err(|error| {
            corrupt(sequence, format!("invalid review graph fact JSON: {error}"))
        })?;
        let event = StoredReviewGraphEvent {
            sequence,
            event_id: row.get::<String>(1)?,
            workspace_sequence: from_i64(row.get::<i64>(2)?, sequence)?,
            workspace_id: row.get::<String>(3)?,
            request_key: row.get::<String>(4)?,
            command_digest: row.get::<String>(5)?,
            command_json,
            kind: row.get::<String>(7)?,
            subject_path: row.get::<String>(8)?,
            generation: from_i64(row.get::<i64>(9)?, sequence)?,
            fact_json,
            fact,
        };
        validate_event_command(&event)?;
        events.push(event);
    }
    Ok(events)
}

fn validate_event_command(event: &StoredReviewGraphEvent) -> Result<(), CoordinationStoreError> {
    let mutation =
        serde_json::from_str::<ReviewGraphMutation>(&event.command_json).map_err(|error| {
            corrupt(
                event.sequence,
                format!("invalid review graph event command JSON: {error}"),
            )
        })?;
    mutation.fact.validate().map_err(|error| {
        corrupt(
            event.sequence,
            format!("invalid review graph event command: {error}"),
        )
    })?;
    let canonical_json = mutation.canonical_json().map_err(|error| {
        corrupt(
            event.sequence,
            format!("invalid review graph event command: {error}"),
        )
    })?;
    let canonical_digest = mutation.digest().map_err(|error| {
        corrupt(
            event.sequence,
            format!("invalid review graph event command digest: {error}"),
        )
    })?;
    if event.command_json != canonical_json
        || event.command_digest != canonical_digest
        || mutation.workspace_id.to_string() != event.workspace_id
        || mutation.request_key != event.request_key
        || mutation.fact != event.fact
    {
        return Err(corrupt(
            event.sequence,
            "review graph event command bytes, digest, and fact differ",
        ));
    }
    Ok(())
}

async fn rewrite_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    state: &ReducedReviewGraph,
) -> Result<(), CoordinationStoreError> {
    let workspace = workspace_id.to_string();
    for table in [
        "coordination_cycle_materialization_projection",
        "coordination_review_invalidation_projection",
        "coordination_review_receipt_projection",
        "coordination_boundary_review_basis_projection",
        "coordination_action_prerequisite_projection",
        "coordination_action_prerequisite_set_projection",
    ] {
        connection
            .sql_execute(
                &format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace.clone())],
            )
            .await?;
    }

    for action in state
        .actions
        .values()
        .filter(|row| row.workspace_id == workspace)
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_action_prerequisite_set_projection (
                    workspace_id, action_path, action_generation, action_id,
                    prerequisites_json, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(action.path.clone()),
                    Value::Integer(to_i64(action.action_generation)?),
                    Value::Text(action.action_id.clone()),
                    Value::Text(serde_json::to_string(&action.prerequisites)?),
                    Value::Integer(to_i64(action.last_event_sequence)?),
                ],
            )
            .await?;
        for prerequisite in &action.prerequisites {
            connection
                .sql_execute(
                    "INSERT INTO coordination_action_prerequisite_projection (
                        workspace_id, action_path, action_generation, action_id,
                        prerequisite_path, prerequisite_generation,
                        prerequisite_receipt_id, last_event_sequence
                     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(workspace.clone()),
                        Value::Text(action.path.clone()),
                        Value::Integer(to_i64(action.action_generation)?),
                        Value::Text(action.action_id.clone()),
                        Value::Text(prerequisite.path.clone()),
                        Value::Integer(to_i64(prerequisite.generation)?),
                        Value::Text(prerequisite.receipt_id.clone()),
                        Value::Integer(to_i64(action.last_event_sequence)?),
                    ],
                )
                .await?;
        }
    }
    for basis in state
        .bases
        .values()
        .filter(|row| row.workspace_id == workspace)
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_boundary_review_basis_projection (
                    workspace_id, review_path, review_generation, action_id,
                    review_level, basis_digest, git_evidence_digest,
                    prerequisites_json, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(basis.basis.path.clone()),
                    Value::Integer(to_i64(basis.basis.generation)?),
                    Value::Text(basis.action_id.clone()),
                    Value::Text(level_text(basis.basis.level).to_owned()),
                    Value::Text(basis.basis.basis_digest.clone()),
                    Value::Text(basis.basis.git_evidence_digest.clone()),
                    Value::Text(serde_json::to_string(&basis.basis.prerequisites)?),
                    Value::Integer(to_i64(basis.last_event_sequence)?),
                ],
            )
            .await?;
    }
    for receipt in state
        .receipts
        .values()
        .filter(|row| row.workspace_id == workspace)
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_review_receipt_projection (
                    workspace_id, receipt_id, review_path, review_generation,
                    action_id, disposition, evidence_id, finding_ids_json,
                    basis_digest, result_json, current, invalidation_id,
                    last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(receipt.fact.receipt_id.clone()),
                    Value::Text(receipt.fact.basis.path.clone()),
                    Value::Integer(to_i64(receipt.fact.basis.generation)?),
                    Value::Text(receipt.action_id.clone()),
                    Value::Text(receipt.fact.disposition.as_str().to_owned()),
                    Value::Text(receipt.fact.evidence_id.clone()),
                    Value::Text(serde_json::to_string(&receipt.fact.finding_ids)?),
                    Value::Text(receipt.fact.basis.basis_digest.clone()),
                    Value::Text(receipt.result_json.clone()),
                    Value::Integer(i64::from(receipt.current)),
                    receipt
                        .invalidation_id
                        .clone()
                        .map_or(Value::Null, Value::Text),
                    Value::Integer(to_i64(receipt.last_event_sequence)?),
                ],
            )
            .await?;
    }
    for invalidation in state
        .invalidations
        .values()
        .filter(|row| row.workspace_id == workspace)
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_review_invalidation_projection (
                    workspace_id, invalidation_id, changed_path,
                    changed_generation, changed_action_id,
                    invalidated_receipt_id, reason_digest, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(invalidation.invalidation_id.clone()),
                    Value::Text(invalidation.changed_path.clone()),
                    Value::Integer(to_i64(invalidation.changed_generation)?),
                    Value::Text(invalidation.changed_action_id.clone()),
                    Value::Text(invalidation.invalidated_receipt_id.clone()),
                    Value::Text(invalidation.reason_digest.clone()),
                    Value::Integer(to_i64(invalidation.last_event_sequence)?),
                ],
            )
            .await?;
    }
    for materialization in state
        .materializations
        .values()
        .filter(|row| row.workspace_id == workspace)
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_cycle_materialization_projection (
                    workspace_id, receipt_id, cycle_path, cycle_generation,
                    sequence_path, sequence_generation, sequence_digest,
                    predecessor_publications_json, availability_digest,
                    workspace_cursor, result_json, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(materialization.fact.receipt_id.clone()),
                    Value::Text(materialization.fact.path.clone()),
                    Value::Integer(to_i64(materialization.fact.generation)?),
                    Value::Text(materialization.fact.sequence_path.clone()),
                    Value::Integer(to_i64(materialization.fact.sequence_generation)?),
                    Value::Text(materialization.fact.sequence_digest.clone()),
                    Value::Text(serde_json::to_string(
                        &materialization.fact.predecessor_publications,
                    )?),
                    Value::Text(materialization.fact.availability_digest.clone()),
                    Value::Integer(to_i64(materialization.fact.workspace_cursor)?),
                    Value::Text(materialization.result_json.clone()),
                    Value::Integer(to_i64(materialization.last_event_sequence)?),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn validate_projection(
    connection: &Connection,
    state: &ReducedReviewGraph,
) -> Result<(), CoordinationStoreError> {
    validate_prerequisite_rows(connection, state).await?;
    let expected = projection_bytes_from_state(state)?;
    let actual = projection_bytes_connection(connection, None).await?;
    if expected != actual {
        return Err(corrupt(
            0,
            format!(
                "review graph authority and projection differ: expected={}, observed={}",
                String::from_utf8_lossy(&expected),
                String::from_utf8_lossy(&actual)
            ),
        ));
    }
    Ok(())
}

async fn validate_prerequisite_rows(
    connection: &Connection,
    state: &ReducedReviewGraph,
) -> Result<(), CoordinationStoreError> {
    let mut expected = Vec::new();
    for action in state.actions.values() {
        for prerequisite in &action.prerequisites {
            expected.push((
                action.workspace_id.clone(),
                action.path.clone(),
                action.action_generation,
                action.action_id.clone(),
                prerequisite.path.clone(),
                prerequisite.generation,
                prerequisite.receipt_id.clone(),
                action.last_event_sequence,
            ));
        }
    }
    expected.sort();
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, action_path, action_generation, action_id,
                    prerequisite_path, prerequisite_generation,
                    prerequisite_receipt_id, last_event_sequence
             FROM coordination_action_prerequisite_projection
             ORDER BY workspace_id, action_path, action_generation, action_id,
                      prerequisite_path",
            Vec::<Value>::new(),
        )
        .await?;
    let mut actual = Vec::new();
    while let Some(row) = rows.next().await? {
        actual.push((
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            from_i64(row.get::<i64>(2)?, 0)?,
            row.get::<String>(3)?,
            row.get::<String>(4)?,
            from_i64(row.get::<i64>(5)?, 0)?,
            row.get::<String>(6)?,
            from_i64(row.get::<i64>(7)?, 0)?,
        ));
    }
    if expected != actual {
        return Err(corrupt(
            0,
            "review graph prerequisite authority and projection differ",
        ));
    }
    Ok(())
}

fn projection_bytes_from_state(
    state: &ReducedReviewGraph,
) -> Result<Vec<u8>, CoordinationStoreError> {
    let mut projected = state.clone();
    for receipt in projected.receipts.values_mut() {
        // Authored boundary finding bodies remain append-only ledger authority.
        // The projection deliberately carries only their immutable identities;
        // replay validates the complete facts before comparing this reduced view.
        receipt.fact.findings.clear();
    }
    let value = serde_json::to_value(projected)?;
    serde_json::to_vec(&value).map_err(CoordinationStoreError::Serialize)
}

#[cfg(test)]
pub(super) async fn projection_bytes(
    database: &Database,
) -> Result<Vec<u8>, CoordinationStoreError> {
    projection_bytes_connection(&database.connect()?, None).await
}

#[cfg(test)]
pub(super) async fn workspace_projection_bytes(
    database: &Database,
    workspace_id: &WorkspaceId,
) -> Result<Vec<u8>, CoordinationStoreError> {
    projection_bytes_connection(&database.connect()?, Some(workspace_id)).await
}

async fn projection_bytes_connection(
    connection: &Connection,
    workspace: Option<&WorkspaceId>,
) -> Result<Vec<u8>, CoordinationStoreError> {
    let workspace_text = workspace.map(ToString::to_string);
    let actions = read_json_rows(
        connection,
        "SELECT workspace_id, action_path, action_generation, action_id,
                prerequisites_json, last_event_sequence
         FROM coordination_action_prerequisite_set_projection
         ORDER BY workspace_id, action_path, action_generation, action_id",
        workspace_text.as_deref(),
        |row| {
            Ok(serde_json::json!({
                "workspace_id": row.get::<String>(0)?,
                "path": row.get::<String>(1)?,
                "action_generation": row.get::<i64>(2)?,
                "action_id": row.get::<String>(3)?,
                "prerequisites": serde_json::from_str::<serde_json::Value>(&row.get::<String>(4)?)?,
                "last_event_sequence": row.get::<i64>(5)?,
            }))
        },
    )
    .await?;
    let bases = read_json_rows(
        connection,
        "SELECT workspace_id, review_path, review_generation, action_id,
                review_level, basis_digest, git_evidence_digest,
                prerequisites_json, last_event_sequence
         FROM coordination_boundary_review_basis_projection
         ORDER BY workspace_id, review_path, review_generation, action_id",
        workspace_text.as_deref(),
        |row| {
            Ok(serde_json::json!({
                "workspace_id": row.get::<String>(0)?,
                "action_id": row.get::<String>(3)?,
                "basis": {
                    "level": row.get::<String>(4)?,
                    "path": row.get::<String>(1)?,
                    "generation": row.get::<i64>(2)?,
                    "prerequisites": serde_json::from_str::<serde_json::Value>(&row.get::<String>(7)?)?,
                    "git_evidence_digest": row.get::<String>(6)?,
                    "basis_digest": row.get::<String>(5)?,
                },
                "last_event_sequence": row.get::<i64>(8)?,
            }))
        },
    )
    .await?;
    let receipts = read_json_rows(
        connection,
        "SELECT receipt.workspace_id, receipt.receipt_id, receipt.review_path,
                receipt.review_generation, receipt.action_id, receipt.disposition,
                receipt.evidence_id, receipt.finding_ids_json,
                basis.basis_digest, basis.review_level, basis.git_evidence_digest,
                basis.prerequisites_json, receipt.result_json, receipt.current,
                receipt.invalidation_id, receipt.last_event_sequence
         FROM coordination_review_receipt_projection receipt
         JOIN coordination_boundary_review_basis_projection basis
           ON basis.workspace_id = receipt.workspace_id
          AND basis.review_path = receipt.review_path
          AND basis.review_generation = receipt.review_generation
          AND basis.action_id = receipt.action_id
         ORDER BY receipt.workspace_id, receipt.receipt_id",
        workspace_text.as_deref(),
        |row| {
            Ok(serde_json::json!({
                "workspace_id": row.get::<String>(0)?,
                "action_id": row.get::<String>(4)?,
                "fact": {
                    "action_id": row.get::<String>(4)?,
                    "basis": {
                        "level": row.get::<String>(9)?,
                        "path": row.get::<String>(2)?,
                        "generation": row.get::<i64>(3)?,
                        "prerequisites": serde_json::from_str::<serde_json::Value>(&row.get::<String>(11)?)?,
                        "git_evidence_digest": row.get::<String>(10)?,
                        "basis_digest": row.get::<String>(8)?,
                    },
                    "disposition": row.get::<String>(5)?,
                    "receipt_id": row.get::<String>(1)?,
                    "evidence_id": row.get::<String>(6)?,
                    "finding_ids": serde_json::from_str::<serde_json::Value>(&row.get::<String>(7)?)?,
                },
                "result_json": row.get::<String>(12)?,
                "current": row.get::<i64>(13)? != 0,
                "invalidation_id": row.get::<Option<String>>(14)?,
                "last_event_sequence": row.get::<i64>(15)?,
            }))
        },
    )
    .await?;
    let invalidations = read_json_rows(
        connection,
        "SELECT workspace_id, invalidation_id, changed_path,
                changed_generation, changed_action_id, invalidated_receipt_id,
                reason_digest, last_event_sequence
         FROM coordination_review_invalidation_projection
         ORDER BY workspace_id, invalidation_id, invalidated_receipt_id",
        workspace_text.as_deref(),
        |row| {
            Ok(serde_json::json!({
                "workspace_id": row.get::<String>(0)?,
                "invalidation_id": row.get::<String>(1)?,
                "changed_path": row.get::<String>(2)?,
                "changed_generation": row.get::<i64>(3)?,
                "changed_action_id": row.get::<String>(4)?,
                "invalidated_receipt_id": row.get::<String>(5)?,
                "reason_digest": row.get::<String>(6)?,
                "last_event_sequence": row.get::<i64>(7)?,
            }))
        },
    )
    .await?;
    let materializations = read_json_rows(
        connection,
        "SELECT workspace_id, receipt_id, cycle_path, cycle_generation,
                sequence_path, sequence_generation, sequence_digest,
                predecessor_publications_json, availability_digest,
                workspace_cursor, result_json, last_event_sequence
         FROM coordination_cycle_materialization_projection
         ORDER BY workspace_id, receipt_id",
        workspace_text.as_deref(),
        |row| {
            Ok(serde_json::json!({
                "workspace_id": row.get::<String>(0)?,
                "fact": {
                    "receipt_id": row.get::<String>(1)?,
                    "path": row.get::<String>(2)?,
                    "generation": row.get::<i64>(3)?,
                    "sequence_path": row.get::<String>(4)?,
                    "sequence_generation": row.get::<i64>(5)?,
                    "sequence_digest": row.get::<String>(6)?,
                    "predecessor_publications": serde_json::from_str::<serde_json::Value>(&row.get::<String>(7)?)?,
                    "availability_digest": row.get::<String>(8)?,
                    "workspace_cursor": row.get::<i64>(9)?,
                },
                "result_json": row.get::<String>(10)?,
                "last_event_sequence": row.get::<i64>(11)?,
            }))
        },
    )
    .await?;
    let projection = serde_json::json!({
        "actions": keyed(actions, |row| format!(
            "{}\0{}\0{:020}\0{}",
            row["workspace_id"].as_str().unwrap_or_default(),
            row["path"].as_str().unwrap_or_default(),
            row["action_generation"].as_i64().unwrap_or_default(),
            row["action_id"].as_str().unwrap_or_default(),
        )),
        "bases": keyed(bases, |row| format!(
            "{}\0{}\0{:020}\0{}",
            row["workspace_id"].as_str().unwrap_or_default(),
            row["basis"]["path"].as_str().unwrap_or_default(),
            row["basis"]["generation"].as_i64().unwrap_or_default(),
            row["action_id"].as_str().unwrap_or_default(),
        )),
        "receipts": keyed(receipts, |row| format!(
            "{}\0{}",
            row["workspace_id"].as_str().unwrap_or_default(),
            row["fact"]["receipt_id"].as_str().unwrap_or_default(),
        )),
        "invalidations": keyed(invalidations, |row| format!(
            "{}\0{}\0{}",
            row["workspace_id"].as_str().unwrap_or_default(),
            row["invalidation_id"].as_str().unwrap_or_default(),
            row["invalidated_receipt_id"].as_str().unwrap_or_default(),
        )),
        "materializations": keyed(materializations, |row| format!(
            "{}\0{}",
            row["workspace_id"].as_str().unwrap_or_default(),
            row["fact"]["receipt_id"].as_str().unwrap_or_default(),
        )),
    });
    serde_json::to_vec(&projection).map_err(CoordinationStoreError::Serialize)
}

async fn read_json_rows<F>(
    connection: &Connection,
    sql: &str,
    workspace: Option<&str>,
    mut map: F,
) -> Result<Vec<serde_json::Value>, CoordinationStoreError>
where
    F: FnMut(&turso::Row) -> Result<serde_json::Value, CoordinationStoreError>,
{
    let mut rows = connection.sql_query(sql, Vec::<Value>::new()).await?;
    let mut values = Vec::new();
    while let Some(row) = rows.next().await? {
        let value = map(&row)?;
        if workspace.is_none_or(|expected| value["workspace_id"] == expected) {
            values.push(value);
        }
    }
    Ok(values)
}

fn keyed<F>(rows: Vec<serde_json::Value>, key: F) -> serde_json::Map<String, serde_json::Value>
where
    F: Fn(&serde_json::Value) -> String,
{
    rows.into_iter().map(|row| (key(&row), row)).collect()
}

#[cfg(test)]
pub(super) async fn workspace_row_count(
    database: &Database,
    workspace_id: &WorkspaceId,
) -> Result<u64, CoordinationStoreError> {
    let connection = database.connect()?;
    let mut total = 0_u64;
    for table in [
        "coordination_review_graph_events",
        "coordination_review_graph_operation_receipts",
        "coordination_action_prerequisite_set_projection",
        "coordination_action_prerequisite_projection",
        "coordination_boundary_review_basis_projection",
        "coordination_review_receipt_projection",
        "coordination_review_invalidation_projection",
        "coordination_cycle_materialization_projection",
    ] {
        let mut rows = connection
            .sql_query(
                format!("SELECT COUNT(*) FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace_id.to_string())],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| corrupt(0, "review graph count query returned no row"))?;
        total = total
            .checked_add(from_i64(row.get::<i64>(0)?, 0)?)
            .ok_or_else(|| corrupt(0, "review graph row count overflow"))?;
    }
    Ok(total)
}

fn level_text(level: BoundaryLevel) -> &'static str {
    match level {
        BoundaryLevel::Task => "task",
        BoundaryLevel::Cycle => "cycle",
        BoundaryLevel::Initiative => "initiative",
        BoundaryLevel::Project => "project",
    }
}

fn checked_next(value: u64, field: &str) -> Result<u64, CoordinationStoreError> {
    value
        .checked_add(1)
        .filter(|next| *next <= i64::MAX as u64)
        .ok_or_else(|| corrupt(0, format!("review graph {field} overflow")))
}

fn to_i64(value: u64) -> Result<i64, CoordinationStoreError> {
    i64::try_from(value).map_err(|_| corrupt(0, "review graph value exceeds i64::MAX"))
}

fn from_i64(value: i64, sequence: u64) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value).map_err(|_| corrupt(sequence, "review graph value is negative"))
}

fn invalid_model(error: ReviewGraphModelError) -> CoordinationStoreError {
    corrupt(0, error.to_string())
}

fn corrupt(sequence: u64, reason: impl Into<String>) -> CoordinationStoreError {
    CoordinationStoreError::CorruptLedger {
        sequence,
        reason: reason.into(),
    }
}
