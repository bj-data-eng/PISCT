use crate::coordination::{
    domain::{CoordinationRole, LifecycleStage},
    lifecycle::{StoredActionKind, StoredAssignmentState},
    parent_reauthoring_tests::{
        checkout_reauthoring_author,
        opening::{command, completed_fixture},
        resolve_reauthoring_create_authorization,
    },
    path::HierarchyPath,
};

#[tokio::test]
async fn reauthoring_action_is_the_only_current_checkout_and_prompt_scope() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let opened = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "extend the cycle",
    )
    .await;
    let result = store.open_parent_reauthoring(opened).await.unwrap();

    for scope in [&project, &parent] {
        let selected = store.next_action(&workspace, scope).await.unwrap();
        assert_eq!(selected.target_path, parent);
        assert_eq!(selected.role, CoordinationRole::Coordinator);
        assert_eq!(selected.action, StoredActionKind::Author);
        assert_eq!(selected.stage, LifecycleStage::Reauthoring);
        assert_eq!(selected.state, StoredAssignmentState::Pending);
        assert_eq!(selected.generation, result.generation().get());
    }

    let (action, context) =
        checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
    let checked_out = store.next_action(&workspace, &parent).await.unwrap();
    assert_eq!(checked_out.action_id, action.action_id);
    assert_eq!(checked_out.state, StoredAssignmentState::CheckedOut);
    let assignment = store
        .assignment_view_for_action(&checked_out)
        .await
        .unwrap();
    assert_eq!(assignment.path, parent.to_string());
    assert_eq!(
        assignment.stage,
        crate::coordination::role::LifecycleStageInput::Reauthoring
    );
    assert_eq!(assignment.context_digest, context.as_str());

    let authorization = resolve_reauthoring_create_authorization(
        &store,
        &workspace,
        &repository,
        &checked_out,
        &context,
        &parent,
    )
    .await
    .expect("checked-out reauthoring author supplies creation context");
    assert_eq!(authorization.parent_path, parent);
    assert_eq!(authorization.frozen.assignment_path, parent);
    assert_eq!(authorization.frozen.stage, LifecycleStage::Reauthoring);
    let frozen_session = authorization
        .frozen
        .parent_reauthoring
        .as_ref()
        .expect("frozen session authority");
    assert_eq!(frozen_session.session_id(), result.session_id());
    assert_eq!(frozen_session.generation(), result.generation());
    assert_eq!(frozen_session.scope().parent(), &parent);
    assert_eq!(
        frozen_session.interrupted_stage(),
        result.interrupted_stage()
    );
    assert_eq!(
        frozen_session.base_snapshot_id(),
        checked_out.planning_snapshot_id.as_ref().unwrap()
    );
    assert_eq!(
        frozen_session.base_snapshot_digest(),
        checked_out.planning_snapshot_digest.as_ref().unwrap()
    );

    let later = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01",
        0,
        "another parent",
    )
    .await;
    assert!(matches!(
        store.open_parent_reauthoring(later).await,
        Err(crate::coordination::lifecycle::LifecycleError::ParentReauthoringAssignmentActive(_))
    ));
    assert_eq!(
        store.next_action(&workspace, &parent).await.unwrap(),
        checked_out
    );
}
