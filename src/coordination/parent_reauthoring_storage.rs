#[cfg(test)]
use serde::Serialize;
use turso::{Connection, Error as TursoError, Value};

use super::{
    domain::{EntityId, EventId, WorkspaceId},
    lifecycle::{
        ActionRecord, LifecycleAdvance, LifecycleError, StoredActionKind, stage_text, to_i64,
    },
    parent_reauthoring::{
        ParentReauthoringOpenCommand, ParentReauthoringOpenResult, ParentReauthoringSession,
        ParentReauthoringSessionId,
    },
    path::{EntityKind, HierarchyPath},
    transaction_boundary::StoreSql as _,
};

pub(super) async fn find_receipt(
    connection: &Connection,
    command: &ParentReauthoringOpenCommand,
) -> Result<Option<ParentReauthoringOpenResult>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT result_json FROM coordination_parent_reauthoring_receipts
             WHERE actor_workspace_id = ? AND actor_incarnation = ? AND request_key = ?
             LIMIT 2",
            vec![
                Value::Text(command.actor_workspace_id().to_string()),
                Value::Text(command.actor_incarnation().to_string()),
                Value::Text(command.request_key().as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let result = serde_json::from_str(&row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring receipt lookup is ambiguous".into(),
        ));
    }
    Ok(Some(result))
}

pub(super) async fn current_generation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    parent_entity_id: &str,
) -> Result<u64, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT generation FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND parent_entity_id = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(parent_entity_id.to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(0);
    };
    let generation = u64::try_from(row.get::<i64>(0)?)
        .map_err(|_| LifecycleError::Corrupt("negative reauthoring generation".into()))?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring generation is ambiguous".into(),
        ));
    }
    Ok(generation)
}

pub(super) async fn active_project_session(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_entity_id: &str,
) -> Result<Option<String>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT session_id FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND project_entity_id = ?
               AND state IN ('authoring', 'candidate_review') LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_entity_id.to_owned()),
            ],
        )
        .await?;
    let result = rows
        .next()
        .await?
        .map(|row| row.get::<String>(0))
        .transpose()?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "project has multiple active parent reauthoring sessions".into(),
        ));
    }
    Ok(result)
}

pub(super) async fn insert_opened(
    connection: &Connection,
    command: &ParentReauthoringOpenCommand,
    session: &ParentReauthoringSession,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
    result_json: &str,
) -> Result<(), LifecycleError> {
    let changed = connection
        .sql_execute(
            "INSERT INTO coordination_parent_reauthoring_projection (
                workspace_id, project_entity_id, parent_entity_id, session_id,
                parent_path, parent_kind, generation, accepted_snapshot_id,
                accepted_snapshot_digest, interrupted_stage, author_action_id,
                state, opened_sequence, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'authoring', ?, ?)
             ON CONFLICT (workspace_id, parent_entity_id) DO UPDATE SET
                project_entity_id = excluded.project_entity_id,
                session_id = excluded.session_id,
                parent_path = excluded.parent_path,
                parent_kind = excluded.parent_kind,
                generation = excluded.generation,
                accepted_snapshot_id = excluded.accepted_snapshot_id,
                accepted_snapshot_digest = excluded.accepted_snapshot_digest,
                interrupted_stage = excluded.interrupted_stage,
                author_action_id = excluded.author_action_id,
                state = excluded.state,
                opened_sequence = excluded.opened_sequence,
                last_sequence = excluded.last_sequence
             WHERE coordination_parent_reauthoring_projection.state IN ('returned', 'resumed')
               AND excluded.generation = coordination_parent_reauthoring_projection.generation + 1",
            vec![
                Value::Text(session.workspace_id().to_string()),
                Value::Text(session.project_entity_id().to_string()),
                Value::Text(session.parent_entity_id().to_string()),
                Value::Text(session.session_id().as_str().to_owned()),
                Value::Text(session.scope().parent().to_string()),
                Value::Text(kind_text(session.scope().parent().kind()).to_owned()),
                Value::Integer(to_i64(session.generation().get())?),
                Value::Text(session.completion_basis().snapshot_id().to_string()),
                Value::Text(
                    session
                        .completion_basis()
                        .snapshot_digest()
                        .as_str()
                        .to_owned(),
                ),
                Value::Text(stage_text(session.interrupted_stage().get()).to_owned()),
                Value::Text(session.author_action_id().to_string()),
                Value::Integer(to_i64(session.opened_sequence().get())?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    if changed != 1 {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring projection did not advance exactly once".into(),
        ));
    }
    connection
        .sql_execute(
            "INSERT INTO coordination_parent_reauthoring_receipts (
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, parent_entity_id, session_id, event_id, event_sequence,
                workspace_sequence, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(command.actor_workspace_id().to_string()),
                Value::Text(command.actor_incarnation().to_string()),
                Value::Text(command.request_key().as_str().to_owned()),
                Value::Text(session.workspace_id().to_string()),
                Value::Text(command.actor_incarnation().to_string()),
                Value::Text(session.parent_entity_id().to_string()),
                Value::Text(session.session_id().as_str().to_owned()),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(event_sequence)?),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(result_json.to_owned()),
            ],
        )
        .await?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "startup compares one complete immutable open envelope"
)]
pub(super) async fn validate_persisted_opened(
    connection: &Connection,
    command: &ParentReauthoringOpenCommand,
    session: &ParentReauthoringSession,
    action: &ActionRecord,
    advance: &LifecycleAdvance,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT project_entity_id, parent_entity_id, session_id, parent_path,
                    parent_kind, generation, accepted_snapshot_id,
                    accepted_snapshot_digest, interrupted_stage, author_action_id,
                    state, opened_sequence, last_sequence
             FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND parent_entity_id = ? LIMIT 2",
            vec![
                Value::Text(session.workspace_id().to_string()),
                Value::Text(session.parent_entity_id().to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring projection is missing".into())
    })?;
    let persisted_session_id = row.get::<String>(2)?;
    let persisted_generation = u64::try_from(row.get::<i64>(5)?).ok();
    let projection_matches = if persisted_session_id == session.session_id().as_str() {
        row.get::<String>(0)? == session.project_entity_id().to_string()
            && row.get::<String>(1)? == session.parent_entity_id().to_string()
            && row.get::<String>(3)? == session.scope().parent().to_string()
            && row.get::<String>(4)? == kind_text(session.scope().parent().kind())
            && persisted_generation == Some(session.generation().get())
            && row.get::<String>(6)? == session.completion_basis().snapshot_id().to_string()
            && row.get::<String>(7)? == session.completion_basis().snapshot_digest().as_str()
            && row.get::<String>(8)? == stage_text(session.interrupted_stage().get())
            && matches!(
                row.get::<String>(10)?.as_str(),
                "authoring" | "candidate_review" | "resumed" | "returned"
            )
            && u64::try_from(row.get::<i64>(11)?).ok() == Some(workspace_sequence)
            && u64::try_from(row.get::<i64>(12)?)
                .ok()
                .is_some_and(|last| last >= event_sequence)
    } else {
        persisted_generation.is_some_and(|generation| generation > session.generation().get())
    } && rows.next().await?.is_none();
    if !projection_matches {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring projection disagrees with its opened event".into(),
        ));
    }

    let expected_result = session.result();
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, incarnation, parent_entity_id, session_id, event_id,
                    event_sequence, workspace_sequence, result_json
             FROM coordination_parent_reauthoring_receipts
             WHERE actor_workspace_id = ? AND actor_incarnation = ? AND request_key = ?
             LIMIT 2",
            vec![
                Value::Text(command.actor_workspace_id().to_string()),
                Value::Text(command.actor_incarnation().to_string()),
                Value::Text(command.request_key().as_str().to_owned()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("parent reauthoring receipt is missing".into()))?;
    let receipt_matches = row.get::<String>(0)? == session.workspace_id().to_string()
        && row.get::<String>(1)? == command.actor_incarnation().to_string()
        && row.get::<String>(2)? == session.parent_entity_id().to_string()
        && row.get::<String>(3)? == session.session_id().as_str()
        && row.get::<String>(4)? == event_id.to_string()
        && u64::try_from(row.get::<i64>(5)?).ok() == Some(event_sequence)
        && u64::try_from(row.get::<i64>(6)?).ok() == Some(workspace_sequence)
        && serde_json::from_str::<ParentReauthoringOpenResult>(&row.get::<String>(7)?)?
            == expected_result
        && rows.next().await?.is_none();
    if !receipt_matches {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring receipt disagrees with its opened event".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, project_path, target_path, generation, role,
                    action_kind, lifecycle_stage, state, precedence, assignment_id,
                    planning_snapshot_id, planning_snapshot_digest, invalidated_sequence,
                    last_sequence
             FROM coordination_action_projection WHERE action_id = ? LIMIT 2",
            vec![Value::Text(action.action_id.clone())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring author action is missing".into())
    })?;
    let persisted_state = row.get::<String>(7)?;
    let persisted_assignment = row.get::<Option<String>>(9)?;
    let persisted_invalidation = row.get::<Option<i64>>(12)?;
    let persisted_last_sequence = u64::try_from(row.get::<i64>(13)?).ok();
    let mutable_action_matches = match persisted_state.as_str() {
        "pending" => {
            persisted_assignment.is_none() && persisted_last_sequence == Some(event_sequence)
        }
        "checked_out" | "blocked" | "completed" | "accepted" => {
            persisted_assignment.is_some()
                && persisted_last_sequence.is_some_and(|sequence| sequence >= event_sequence)
        }
        "returned" => {
            persisted_assignment.is_some()
                && persisted_last_sequence.is_some_and(|sequence| sequence > event_sequence)
        }
        _ => false,
    };
    let historically_reconciled =
        if persisted_state == "returned" && persisted_invalidation.is_some() {
            let mut accepted = connection
                .sql_query(
                    "SELECT COUNT(*)
                 FROM coordination_role_events event,
                      json_each(event.payload_json, '$.decision.invalidated_action_ids') invalidated
                 WHERE event.command_kind = 'planning_snapshot_accepted_with_review'
                   AND json_extract(
                       event.payload_json,
                       '$.decision.parent_reauthoring.authority.session_id'
                   ) = ?
                   AND invalidated.value = ?",
                    vec![
                        Value::Text(session.session_id().as_str().to_owned()),
                        Value::Text(action.action_id.clone()),
                    ],
                )
                .await?;
            accepted
                .next()
                .await?
                .is_some_and(|row| row.get::<i64>(0).ok() == Some(1))
        } else {
            false
        };
    let action_matches = row.get::<String>(0)? == action.workspace_id.to_string()
        && row.get::<String>(1)? == action.project_path.to_string()
        && row.get::<String>(2)? == action.target_path.to_string()
        && u64::try_from(row.get::<i64>(3)?).ok() == Some(action.generation)
        && row.get::<String>(4)? == role_text(action.role)
        && row.get::<String>(5)? == action_text(action.action)
        && row.get::<String>(6)? == stage_text(action.stage)
        && u32::try_from(row.get::<i64>(8)?).ok() == Some(action.precedence)
        && row.get::<Option<String>>(10)?
            == action
                .planning_snapshot_id
                .as_ref()
                .map(ToString::to_string)
        && row.get::<Option<String>>(11)?
            == action
                .planning_snapshot_digest
                .as_ref()
                .map(|digest| digest.as_str().to_owned())
        && (persisted_invalidation.is_none() || historically_reconciled)
        && mutable_action_matches
        && rows.next().await?.is_none();
    if !action_matches {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring author action disagrees with its opened event".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, project_path, from_stage, to_stage, basis_digest,
                    recorded_sequence
             FROM coordination_lifecycle_decisions WHERE decision_id = ? LIMIT 2",
            vec![Value::Text(advance.decision_id.clone())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring lifecycle transition is missing".into())
    })?;
    let lifecycle_matches = row.get::<String>(0)? == session.workspace_id().to_string()
        && row.get::<String>(1)? == session.scope().project().to_string()
        && row.get::<String>(2)? == stage_text(advance.from)
        && row.get::<String>(3)? == stage_text(advance.to)
        && row.get::<String>(4)? == advance.basis_digest.as_str()
        && u64::try_from(row.get::<i64>(5)?).ok() == Some(event_sequence)
        && rows.next().await?.is_none();
    if !lifecycle_matches {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring lifecycle transition disagrees with its opened event".into(),
        ));
    }
    Ok(())
}

const fn role_text(role: super::domain::CoordinationRole) -> &'static str {
    match role {
        super::domain::CoordinationRole::Coordinator => "coordinator",
        super::domain::CoordinationRole::Worker => "worker",
        super::domain::CoordinationRole::Reviewer => "reviewer",
    }
}

const fn action_text(action: StoredActionKind) -> &'static str {
    match action {
        StoredActionKind::Author => "author",
        StoredActionKind::Implement => "implement",
        StoredActionKind::Review => "review",
        StoredActionKind::Verify => "verify",
        StoredActionKind::Generate => "generate",
        StoredActionKind::Publish => "publish",
        StoredActionKind::Complete => "complete",
    }
}

const fn kind_text(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "project",
        EntityKind::Initiative => "initiative",
        EntityKind::Sequence => "sequence",
        EntityKind::Cycle => "cycle",
        EntityKind::Task => "task",
    }
}

pub(super) async fn insert_created_entity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    session_id: &ParentReauthoringSessionId,
    entity_id: &EntityId,
    path: &HierarchyPath,
    creation_sequence: u64,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_parent_reauthoring_entities (
                workspace_id, session_id, entity_id, canonical_path,
                entity_kind, creation_sequence
             ) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(session_id.as_str().to_owned()),
                Value::Text(entity_id.to_string()),
                Value::Text(path.to_string()),
                Value::Text(kind_text(path.kind()).to_owned()),
                Value::Integer(to_i64(creation_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn projection_bytes(connection: &Connection) -> Result<Vec<u8>, LifecycleError> {
    let projection = rows_json(
        connection,
        "SELECT workspace_id, project_entity_id, parent_entity_id, session_id,
                parent_path, parent_kind, generation, accepted_snapshot_id,
                accepted_snapshot_digest, interrupted_stage, author_action_id, state,
                opened_sequence, last_sequence
         FROM coordination_parent_reauthoring_projection
         ORDER BY workspace_id, parent_path",
        14,
    )
    .await?;
    let receipts = rows_json(
        connection,
        "SELECT actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, parent_entity_id, session_id, event_id, event_sequence,
                workspace_sequence, result_json
         FROM coordination_parent_reauthoring_receipts
         ORDER BY actor_workspace_id, actor_incarnation, request_key",
        11,
    )
    .await?;
    let actions = rows_json(
        connection,
        "SELECT action.action_id, action.workspace_id, action.project_path,
                action.target_path, action.generation, action.role, action.action_kind,
                action.lifecycle_stage, action.state, action.precedence,
                action.assignment_id, action.planning_snapshot_id,
                action.planning_snapshot_digest, action.invalidated_sequence,
                action.last_sequence
         FROM coordination_action_projection action
         JOIN coordination_parent_reauthoring_projection session
           ON session.workspace_id = action.workspace_id
          AND session.author_action_id = action.action_id
         ORDER BY action.workspace_id, action.action_id",
        15,
    )
    .await?;
    let lifecycle = rows_json(
        connection,
        "SELECT decision.decision_id, decision.workspace_id, decision.project_path,
                decision.from_stage, decision.to_stage, decision.basis_digest,
                decision.recorded_sequence
         FROM coordination_lifecycle_decisions decision
         JOIN coordination_parent_reauthoring_receipts receipt
           ON receipt.workspace_id = decision.workspace_id
          AND receipt.event_sequence = decision.recorded_sequence
         WHERE decision.to_stage = 'reauthoring'
         ORDER BY decision.workspace_id, decision.recorded_sequence",
        7,
    )
    .await?;
    if projection.is_empty() && receipts.is_empty() && actions.is_empty() && lifecycle.is_empty() {
        return Ok(Vec::new());
    }
    serialize(&serde_json::json!({
        "projection": projection,
        "receipts": receipts,
        "actions": actions,
        "lifecycle": lifecycle,
    }))
}

#[cfg(test)]
pub(super) async fn projection_bytes_from_database(
    database: &turso::Database,
) -> Result<Vec<u8>, LifecycleError> {
    let connection = database.connect()?;
    projection_bytes(&connection).await
}

#[cfg(test)]
async fn rows_json(
    connection: &Connection,
    query: &str,
    width: usize,
) -> Result<Vec<Vec<serde_json::Value>>, LifecycleError> {
    let mut rows = connection.sql_query(query, Vec::<Value>::new()).await?;
    let mut output = Vec::new();
    while let Some(row) = rows.next().await? {
        let mut values = Vec::with_capacity(width);
        for column in 0..width {
            values.push(sql_value_json(row.get_value(column)?));
        }
        output.push(values);
    }
    Ok(output)
}

#[cfg(test)]
fn sql_value_json(value: Value) -> serde_json::Value {
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Integer(value) => value.into(),
        Value::Real(value) => serde_json::Number::from_f64(value)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        Value::Text(value) => value.into(),
        Value::Blob(value) => value.into_iter().map(serde_json::Value::from).collect(),
    }
}

#[cfg(test)]
fn serialize(value: &impl Serialize) -> Result<Vec<u8>, LifecycleError> {
    serde_json::to_vec(value).map_err(LifecycleError::Serialize)
}

#[cfg(test)]
pub(super) async fn clear_for_rebuild(connection: &Connection) -> Result<(), TursoError> {
    connection
        .sql_execute_batch(
            "DELETE FROM coordination_parent_reauthoring_entities;
             DELETE FROM coordination_parent_reauthoring_receipts;
             DELETE FROM coordination_parent_reauthoring_projection;",
        )
        .await
}

pub(super) async fn purge_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), TursoError> {
    let workspace = Value::Text(workspace_id.to_string());
    for table in [
        "coordination_parent_reauthoring_entities",
        "coordination_parent_reauthoring_receipts",
        "coordination_parent_reauthoring_projection",
    ] {
        connection
            .sql_execute(
                format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![workspace.clone()],
            )
            .await?;
    }
    Ok(())
}
