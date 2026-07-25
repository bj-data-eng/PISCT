use turso::{Connection, Value};

use crate::model::{NormalizedPurgeWorkspaceRequest, WorkspacePurgeResult};

use super::{StoreError, workspace_parameter, workspace_sequence_on};

const PURGE_COUNT_SQL: &str = "
SELECT
    (SELECT COUNT(*) FROM coordination_events WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_task_dependency_closure
        WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
    (SELECT COUNT(*) FROM coordination_task_dependencies
        WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
    (SELECT COUNT(*) FROM coordination_run_participants
        WHERE run_id IN (SELECT run_id FROM coordination_runs WHERE workspace_id = ?)),
    (SELECT COUNT(*) FROM coordination_candidates WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_handoffs WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_runs WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_git_commits WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_tasks WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_cycles WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_sequences WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_spec_revisions WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_initiatives WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_projects WHERE workspace_id = ?)";

#[derive(Debug)]
struct PurgeCounts {
    events: i64,
    projection_rows: i64,
}

pub(super) async fn validate_purge_target(
    connection: &Connection,
    request: &NormalizedPurgeWorkspaceRequest,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT event_id FROM coordination_events WHERE workspace_id = ? ORDER BY sequence LIMIT 1",
            workspace_parameter(request.workspace_id()),
        )
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Err(StoreError::UnknownWorkspace(
            request.workspace_id().to_owned(),
        ));
    };
    let actual_incarnation = row.get::<String>(0).map_err(StoreError::Backend)?;
    drop(rows);
    if actual_incarnation != request.workspace_incarnation() {
        return Err(StoreError::WorkspaceIncarnationMismatch {
            workspace_id: request.workspace_id().to_owned(),
            expected: request.workspace_incarnation().to_owned(),
            actual: actual_incarnation,
        });
    }
    let actual_sequence = workspace_sequence_on(connection, request.workspace_id()).await?;
    if actual_sequence != request.expected_workspace_sequence() {
        return Err(StoreError::StaleWorkspace {
            workspace_id: request.workspace_id().to_owned(),
            expected: request.expected_workspace_sequence(),
            actual: actual_sequence,
        });
    }
    Ok(())
}

pub(super) async fn count_purge_partition(
    connection: &Connection,
    request: &NormalizedPurgeWorkspaceRequest,
) -> Result<WorkspacePurgeResult, StoreError> {
    let mut rows = connection
        .query(
            PURGE_COUNT_SQL,
            (0..14)
                .map(|_| Value::Text(request.workspace_id().to_owned()))
                .collect::<Vec<_>>(),
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("purge count query returned no row".into()))?;
    let events = row.get::<i64>(0).map_err(StoreError::Backend)?;
    let mut projection_rows = 0_i64;
    for index in 1..14 {
        let count = row.get::<i64>(index).map_err(StoreError::Backend)?;
        projection_rows = projection_rows.checked_add(count).ok_or_else(|| {
            StoreError::CorruptProjection("purge projection count overflowed i64".into())
        })?;
    }
    PurgeCounts {
        events,
        projection_rows,
    }
    .into_result(request)
}

impl PurgeCounts {
    fn into_result(
        self,
        request: &NormalizedPurgeWorkspaceRequest,
    ) -> Result<WorkspacePurgeResult, StoreError> {
        WorkspacePurgeResult::from_database_counts(
            request.workspace_id().to_owned(),
            request.workspace_incarnation().to_owned(),
            request.expected_workspace_sequence(),
            self.events,
            self.projection_rows,
        )
        .map_err(|reason| StoreError::CorruptProjection(reason.into()))
    }
}

pub(super) async fn delete_purge_relationships(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_task_dependency_closure
             WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_task_dependencies
             WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_run_participants
             WHERE run_id IN (SELECT run_id FROM coordination_runs WHERE workspace_id = ?)",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

pub(super) async fn delete_purge_coordination(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_candidates WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_handoffs WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_runs WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_git_commits WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

pub(super) async fn delete_purge_hierarchy(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_tasks WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_cycles WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_sequences WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_spec_revisions WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_initiatives WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_projects WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

pub(super) async fn delete_purge_events_and_sync_marker(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_events WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "UPDATE coordination_projection_meta
             SET last_sequence = (SELECT COALESCE(MAX(sequence), 0) FROM coordination_events)
             WHERE singleton = 1",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}
