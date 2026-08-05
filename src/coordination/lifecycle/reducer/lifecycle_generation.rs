use turso::Connection;

use super::{
    super::{HierarchyPath, LifecycleError, LifecycleStage, WorkspaceId},
    common::insert_lifecycle_decision,
};

pub(in crate::coordination::lifecycle) struct LifecycleTransitionRef<'a> {
    pub(in crate::coordination::lifecycle) decision_id: &'a str,
    pub(in crate::coordination::lifecycle) project_path: &'a HierarchyPath,
    pub(in crate::coordination::lifecycle) from: LifecycleStage,
    pub(in crate::coordination::lifecycle) to: LifecycleStage,
}

pub(in crate::coordination::lifecycle) async fn apply_lifecycle_transitioned(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    transition: LifecycleTransitionRef<'_>,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    insert_lifecycle_decision(
        connection,
        workspace_id,
        transition.decision_id,
        transition.project_path,
        Some(transition.from),
        transition.to,
        event_sequence,
    )
    .await
}
