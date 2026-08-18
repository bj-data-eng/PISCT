use turso::{Connection, Value};

use super::{LifecycleError, WorkspaceId, scalar_u64};
use crate::coordination::{
    domain::{ContextDigest, EntityId},
    parent_reauthoring::{
        ParentReauthoringCreatedEntity, ParentReauthoringOpenCommand,
        ParentReauthoringReturnCommand, ParentReauthoringSession, ParentReauthoringSessionId,
    },
    path::{EntityKind, HierarchyPath},
    sha256,
    transaction_boundary::StoreSql as _,
};

pub(in crate::coordination::lifecycle) fn return_basis_digest(
    command: &ParentReauthoringReturnCommand,
    session_id: &ParentReauthoringSessionId,
    entities: &[ParentReauthoringCreatedEntity],
) -> Result<ContextDigest, LifecycleError> {
    ContextDigest::parse(sha256::digest_hex(&serde_json::to_vec(&(
        "surgeist.parent-reauthoring.return.v1",
        command,
        session_id,
        entities,
    ))?))
    .map_err(LifecycleError::Model)
}

pub(in crate::coordination::lifecycle) struct ResolvedEntity {
    pub(in crate::coordination::lifecycle) id: EntityId,
    pub(in crate::coordination::lifecycle) archived: bool,
}

pub(in crate::coordination::lifecycle) async fn resolve_parent_entity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    command: &ParentReauthoringOpenCommand,
) -> Result<ResolvedEntity, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, kind, archived FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(command.scope().parent().to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::UnknownScope(command.scope().parent().clone()))?;
    let id = EntityId::parse(row.get::<String>(0)?)?;
    let kind = parse_entity_kind(&row.get::<String>(1)?)?;
    let archived = row.get::<i64>(2)? != 0;
    if rows.next().await?.is_some() || kind != command.scope().parent().kind() {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring target identity is ambiguous".into(),
        ));
    }
    Ok(ResolvedEntity { id, archived })
}

pub(in crate::coordination::lifecycle) async fn resolve_project_entity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<EntityId, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND kind = 'project'
               AND archived = 0 LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let id = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::UnknownScope(project_path.clone()))?
        .get::<String>(0)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "project identity is ambiguous".into(),
        ));
    }
    EntityId::parse(id).map_err(LifecycleError::Model)
}

pub(in crate::coordination::lifecycle) async fn require_no_active_project_assignment(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_action_projection
         WHERE workspace_id = ? AND project_path = ?
           AND invalidated_sequence IS NULL AND state IN ('checked_out', 'blocked')",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project_path.to_string()),
        ],
    )
    .await?;
    if count != 0 {
        return Err(LifecycleError::ParentReauthoringAssignmentActive(
            project_path.clone(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) fn opening_basis_digest(
    command: &ParentReauthoringOpenCommand,
    session: &ParentReauthoringSession,
) -> Result<ContextDigest, LifecycleError> {
    let material = serde_json::to_vec(&(command, session.completion_basis()))?;
    ContextDigest::parse(sha256::digest_hex(&material)).map_err(LifecycleError::Model)
}

fn parse_entity_kind(value: &str) -> Result<EntityKind, LifecycleError> {
    match value {
        "project" => Ok(EntityKind::Project),
        "initiative" => Ok(EntityKind::Initiative),
        "sequence" => Ok(EntityKind::Sequence),
        "cycle" => Ok(EntityKind::Cycle),
        "task" => Ok(EntityKind::Task),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown entity kind '{value}'"
        ))),
    }
}
