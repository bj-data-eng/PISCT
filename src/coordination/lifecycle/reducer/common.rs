use turso::{Connection, Value};

use super::super::{
    HierarchyPath, LifecycleError, LifecycleStage, WorkspaceId, empty_context_digest, stage_text,
    to_i64,
};
use crate::coordination::transaction_boundary::StoreSql as _;

pub(super) async fn insert_lifecycle_decision(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    decision_id: &str,
    project_path: &HierarchyPath,
    from: Option<LifecycleStage>,
    to: LifecycleStage,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    if let Some(from) = from {
        connection
            .sql_execute(
                "INSERT INTO coordination_lifecycle_decisions (
                    decision_id, workspace_id, project_path, from_stage, to_stage,
                    basis_digest, recorded_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(decision_id.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project_path.to_string()),
                    Value::Text(stage_text(from).to_owned()),
                    Value::Text(stage_text(to).to_owned()),
                    Value::Text(empty_context_digest().as_str().to_owned()),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
    } else {
        connection
            .sql_execute(
                "INSERT INTO coordination_lifecycle_decisions (
                    decision_id, workspace_id, project_path, from_stage, to_stage,
                    basis_digest, recorded_sequence
                 ) VALUES (?, ?, ?, 'directive', ?, ?, ?)",
                vec![
                    Value::Text(decision_id.to_owned()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(project_path.to_string()),
                    Value::Text(stage_text(to).to_owned()),
                    Value::Text(empty_context_digest().as_str().to_owned()),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
    }
    Ok(())
}
