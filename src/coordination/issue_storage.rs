use turso::{Connection, Error as TursoError, Value};

use super::{domain::WorkspaceId, transaction_boundary::StoreSql as _};

pub(super) async fn initialize_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), TursoError> {
    #[cfg(test)]
    {
        let mut tables = connection
            .sql_query(
                "SELECT 1 FROM sqlite_schema
                 WHERE type = 'table' AND name = 'coordination_issue_metadata'
                 LIMIT 1",
                Vec::<Value>::new(),
            )
            .await?;
        if tables.next().await?.is_none() {
            return Ok(());
        }
    }
    connection
        .sql_execute(
            "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
             VALUES (?, 0)",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn clear_for_rebuild(connection: &Connection) -> Result<(), TursoError> {
    connection
        .sql_execute_batch(
            "DELETE FROM coordination_issue_history;
             DELETE FROM coordination_issue_receipts;
             DELETE FROM coordination_issues;
             DELETE FROM coordination_issue_metadata;",
        )
        .await
}

#[cfg(test)]
pub(super) async fn seed_rebuilt_workspaces(connection: &Connection) -> Result<(), TursoError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
             SELECT workspace_id, 0
             FROM coordination_workspace_projection",
            Vec::<Value>::new(),
        )
        .await?;
    Ok(())
}

pub(super) async fn purge_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), TursoError> {
    let workspace = Value::Text(workspace_id.to_string());
    for table in [
        "coordination_issue_history",
        "coordination_issue_receipts",
        "coordination_issues",
        "coordination_issue_metadata",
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
