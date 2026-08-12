use std::collections::BTreeMap;

use crate::coordination::{
    domain::LifecycleStage,
    issues::NormalizedIssueCreate,
    lifecycle::{LifecycleError, StoredActionKind},
    parent_reauthoring::ParentReauthoringOpenCommand,
    parent_reauthoring_storage,
    path::HierarchyPath,
    role::{
        IssuePriorityInput, SubmissionOutcome,
        issue_contract::{IssueCreateRequest, IssueCreateRowInput},
    },
    role_tests::{PolicyRepository, checkout_lifecycle_action, lifecycle_store},
    transaction_boundary::StoreSql as _,
};

pub(in crate::coordination) async fn complete_project(
    store: &crate::coordination::store::CoordinationStore,
    workspace: &crate::coordination::domain::WorkspaceId,
    project: &HierarchyPath,
    repository: &PolicyRepository,
) {
    for index in 0..16 {
        let action = match store.next_action(workspace, project).await {
            Ok(action) => action,
            Err(LifecycleError::NoEligibleAction(_)) => break,
            Err(error) => panic!("next lifecycle action: {error}"),
        };
        let context = checkout_lifecycle_action(store, repository, action.clone(), index).await;
        store
            .transition_assignment(
                workspace,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .expect("complete lifecycle action");
        if action.action != StoredActionKind::Implement {
            store
                .transition_assignment(
                    workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Accepted,
                )
                .await
                .expect("accept lifecycle action");
        }
    }
    assert_eq!(
        store
            .lifecycle_status(workspace, project)
            .await
            .expect("completed status")
            .scope
            .expect("project scope")
            .lifecycle_stage,
        crate::coordination::role::LifecycleStageInput::Complete
    );
}

pub(super) async fn completed_fixture() -> (
    crate::coordination::store::CoordinationStore,
    crate::coordination::domain::WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let (store, workspace, project, repository) = lifecycle_store().await;
    complete_project(&store, &workspace, &project, &repository).await;
    (store, workspace, project, repository)
}

pub(super) async fn command(
    store: &crate::coordination::store::CoordinationStore,
    workspace: crate::coordination::domain::WorkspaceId,
    repository: &PolicyRepository,
    path: &str,
    expected_generation: u64,
    reason: &str,
) -> ParentReauthoringOpenCommand {
    let repository_identity = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical repository identity");
    let runtime = store
        .workspace_for_repository(&repository_identity.to_string_lossy())
        .await
        .expect("workspace lookup")
        .expect("workspace runtime");
    ParentReauthoringOpenCommand::normalize(
        workspace,
        runtime.incarnation_id().clone(),
        path,
        expected_generation,
        reason,
    )
    .expect("normalized open command")
}

#[tokio::test]
async fn open_commits_session_action_stage_receipt_and_role_sequence_atomically() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        0,
        "add one task",
    )
    .await;
    let allocation_before = store.workspace_cursor(&workspace).await.unwrap();
    let issues_before = store.issue_projection_bytes().await.unwrap();

    let result = store
        .open_parent_reauthoring(open)
        .await
        .expect("open parent session");

    assert_eq!(result.generation().get(), 1);
    assert_eq!(result.parent_path().to_string(), "P02/I01/S01/C01");
    assert_eq!(result.interrupted_stage().get(), LifecycleStage::Complete);
    assert_eq!(
        store.workspace_cursor(&workspace).await.unwrap(),
        allocation_before
    );
    assert_eq!(store.issue_projection_bytes().await.unwrap(), issues_before);
    let bytes = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .expect("reauthoring projection");
    assert!(!bytes.is_empty());
    assert_eq!(
        store
            .lifecycle_status(&workspace, &project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .lifecycle_stage,
        crate::coordination::role::LifecycleStageInput::Reauthoring
    );
}

#[tokio::test]
async fn open_retry_is_byte_equal_and_changed_or_stale_intent_has_no_effect() {
    let (store, workspace, _project, repository) = completed_fixture().await;
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        0,
        "add one task",
    )
    .await;
    let first = store.open_parent_reauthoring(open.clone()).await.unwrap();
    let after_first = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    let repository_identity = repository
        .path()
        .join(".git")
        .canonicalize()
        .expect("canonical repository identity");
    let runtime = store
        .workspace_for_repository(&repository_identity.to_string_lossy())
        .await
        .unwrap()
        .unwrap();
    let issue = NormalizedIssueCreate::try_from(IssueCreateRequest {
        expected_issue_cursor: 0,
        rows: vec![IssueCreateRowInput {
            path: "P02/I01/S01/C01".into(),
            title: "Later progress".into(),
            body: "The original open receipt remains authoritative.".into(),
            priority: IssuePriorityInput::Low,
            labels: Vec::new(),
            attributes: BTreeMap::new(),
            references: Vec::new(),
        }],
    })
    .unwrap();
    store.create_issues(&runtime, issue).await.unwrap();
    assert_eq!(store.open_parent_reauthoring(open).await.unwrap(), first);
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        after_first
    );

    let changed = command(
        &store,
        workspace,
        &repository,
        "P02/I01/S01/C01",
        0,
        "different task",
    )
    .await;
    assert!(matches!(
        store.open_parent_reauthoring(changed).await,
        Err(LifecycleError::StaleGeneration {
            expected: 1,
            observed: 0
        })
    ));
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        after_first
    );
}

#[tokio::test]
async fn open_rejects_active_session_and_checked_out_or_blocked_project_action() {
    let (store, workspace, _project, repository) = completed_fixture().await;
    let first = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        0,
        "first",
    )
    .await;
    store.open_parent_reauthoring(first).await.unwrap();
    let active = command(
        &store,
        workspace,
        &repository,
        "P02/I01/S01/C01",
        1,
        "second",
    )
    .await;
    assert!(matches!(
        store.open_parent_reauthoring(active).await,
        Err(LifecycleError::ParentReauthoringActive(_))
    ));

    for state in ["checked_out", "blocked"] {
        let (store, workspace, _project, repository) = completed_fixture().await;
        let connection = store.database.connect().unwrap();
        connection
            .sql_execute(
                "UPDATE coordination_action_projection SET state = ?
                 WHERE workspace_id = ? AND action_kind = 'publish'",
                vec![
                    turso::Value::Text(state.to_owned()),
                    turso::Value::Text(workspace.to_string()),
                ],
            )
            .await
            .unwrap();
        let open = command(&store, workspace, &repository, "P02/I01/S01/C01", 0, state).await;
        assert!(matches!(
            store.open_parent_reauthoring(open).await,
            Err(LifecycleError::ParentReauthoringAssignmentActive(_))
        ));
        assert!(
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn child_completion_can_pause_a_later_sibling_stage_without_rewriting_it() {
    let (store, workspace, project, repository) = lifecycle_store().await;
    for index in 0..4 {
        let action = store.next_action(&workspace, &project).await.unwrap();
        let context = checkout_lifecycle_action(&store, &repository, action.clone(), index).await;
        store
            .transition_assignment(
                &workspace,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Completed,
            )
            .await
            .unwrap();
        if action.action != StoredActionKind::Implement {
            store
                .transition_assignment(
                    &workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Accepted,
                )
                .await
                .unwrap();
        }
    }
    let paused = store.next_action(&workspace, &project).await.unwrap();
    assert_eq!(paused.stage, LifecycleStage::InitiativeSprawlReview);
    let paused_persistence = persisted_action_state(&store, &paused.action_id).await;
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        0,
        "extend completed child",
    )
    .await;
    let result = store.open_parent_reauthoring(open).await.unwrap();
    assert_eq!(
        result.interrupted_stage().get(),
        LifecycleStage::InitiativeSprawlReview
    );
    assert_eq!(
        persisted_action_state(&store, &paused.action_id).await,
        paused_persistence
    );
}

async fn persisted_action_state(
    store: &crate::coordination::store::CoordinationStore,
    action_id: &str,
) -> (String, i64) {
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT state, last_sequence FROM coordination_action_projection
             WHERE action_id = ?",
            vec![turso::Value::Text(action_id.to_owned())],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    let persisted = (row.get::<String>(0).unwrap(), row.get::<i64>(1).unwrap());
    assert!(rows.next().await.unwrap().is_none());
    persisted
}
