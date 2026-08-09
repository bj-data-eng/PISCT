use turso::{Connection, Error as TursoError, Value};

use super::{domain::WorkspaceId, transaction_boundary::StoreSql as _};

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
