use crate::coordination::{
    parent_reauthoring::ParentReauthoringOpenCommand,
    path::HierarchyPath,
    read_output::CompactRead as _,
    role::{LifecycleStageInput, ParentReopenStateInput},
    role_tests::lifecycle_store,
};

use super::opening::{command, complete_project};

#[tokio::test]
async fn scoped_status_reports_null_incomplete_eligible_and_active_reopen_states() {
    let (store, workspace, project, repository) = lifecycle_store().await;
    let task = HierarchyPath::parse("P02/I01/S01/C01/T01").unwrap();
    let cycle = HierarchyPath::parse("P02/I01/S01/C01").unwrap();

    let task_status = store.lifecycle_status(&workspace, &task).await.unwrap();
    assert_eq!(task_status.scope.unwrap().reopen, None);

    let incomplete = store.lifecycle_status(&workspace, &cycle).await.unwrap();
    let incomplete = incomplete.scope.unwrap().reopen.unwrap();
    assert_eq!(incomplete.state, ParentReopenStateInput::Incomplete);
    assert_eq!(incomplete.generation, 0);
    assert_eq!(incomplete.interrupted_stage, None);
    assert_eq!(incomplete.opened_sequence, None);

    complete_project(&store, &workspace, &project, &repository).await;
    let eligible_status = store.lifecycle_status(&workspace, &cycle).await.unwrap();
    let eligible = eligible_status
        .scope
        .as_ref()
        .unwrap()
        .reopen
        .as_ref()
        .unwrap();
    assert_eq!(eligible.state, ParentReopenStateInput::Eligible);
    assert_eq!(eligible.generation, 0);
    assert_eq!(eligible.interrupted_stage, None);
    assert_eq!(eligible.opened_sequence, None);
    assert!(
        eligible_status
            .compact()
            .contains("reopen=eligible generation=0")
    );

    let open: ParentReauthoringOpenCommand = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        0,
        "extend cycle",
    )
    .await;
    let result = store.open_parent_reauthoring(open).await.unwrap();
    let active_status = store.lifecycle_status(&workspace, &cycle).await.unwrap();
    let active_json = serde_json::to_value(&active_status).unwrap();
    let active = active_status
        .scope
        .as_ref()
        .unwrap()
        .reopen
        .as_ref()
        .unwrap();
    assert_eq!(active.state, ParentReopenStateInput::Reauthoring);
    assert_eq!(active.generation, 1);
    assert_eq!(
        active.interrupted_stage,
        Some(LifecycleStageInput::Complete)
    );
    assert_eq!(active.opened_sequence, Some(result.opened_sequence().get()));
    assert!(
        active_status
            .compact()
            .contains("reopen=reauthoring generation=1")
    );
    assert!(active_json.pointer("/scope/reopen/session_id").is_none());
}

#[test]
fn reopen_request_normalizes_reason_and_rejects_non_storage_safe_generation() {
    let workspace = crate::coordination::domain::WorkspaceId::generate();
    let incarnation = crate::coordination::domain::WorkspaceIncarnationId::generate();
    let normalized = ParentReauthoringOpenCommand::normalize(
        workspace.clone(),
        incarnation.clone(),
        "P01/I01",
        0,
        "  extend initiative  ",
    )
    .unwrap();
    assert_eq!(normalized.reason().as_str(), "extend initiative");
    assert!(
        ParentReauthoringOpenCommand::normalize(
            workspace,
            incarnation,
            "P01/I01",
            i64::MAX as u64 + 1,
            "extend initiative",
        )
        .is_err()
    );
}
