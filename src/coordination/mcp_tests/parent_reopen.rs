use super::support::*;
use super::*;

use crate::coordination::{
    parent_reauthoring_tests::{checkout_reauthoring_author, opening::complete_project},
    role::{
        CoordinatorReopenRequest, ParentReopenOperationView,
        control_contract::CoordinatorSubmitRequest,
    },
    role_tests::{PolicyRepository, lifecycle_store},
};

async fn completed_reopen_service() -> (
    PolicyRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
) {
    let (store, workspace, project, repository) = lifecycle_store().await;
    complete_project(&store, &workspace, &project, &repository).await;
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("reopen service");
    (repository, service, workspace, project)
}

fn request(path: &str, expected_generation: u64, reason: &str) -> CoordinatorReopenRequest {
    CoordinatorReopenRequest {
        path: path.into(),
        expected_generation,
        reason: reason.into(),
    }
}

fn reopen_error(
    result: Result<rmcp::Json<crate::coordination::role::CoordinatorReopenResult>, ToolError>,
) -> ToolError {
    match result {
        Err(error) => error,
        Ok(_) => panic!("reopen unexpectedly succeeded"),
    }
}

#[tokio::test]
async fn coordinator_reopen_routes_closed_request_and_result_with_exact_retry() {
    let (repository, service, workspace, _project) = completed_reopen_service().await;
    let metadata = caller_metadata(&repository.path().canonicalize().unwrap());
    let allocation_before = service.store.workspace_cursor(&workspace).await.unwrap();
    let authored = request("P02/I01/S01/C01", 0, "  add one task  ");

    let first = service
        .coordinator_reopen(Parameters(authored.clone()), metadata.clone())
        .await
        .expect("public reopen")
        .0;
    assert_eq!(first.path, "P02/I01/S01/C01");
    assert_eq!(first.project_path, "P02");
    assert_eq!(first.generation, 1);
    assert_eq!(first.workspace_cursor, allocation_before);
    assert_eq!(first.operation, ParentReopenOperationView::ParentReopened);

    let reopened_path = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let (action, _context) =
        checkout_reauthoring_author(&service.store, &workspace, &reopened_path, &repository).await;
    assert_eq!(
        action.stage,
        crate::coordination::domain::LifecycleStage::Reauthoring
    );
    let retry = service
        .coordinator_reopen(Parameters(authored), metadata)
        .await
        .expect("exact retry after progress")
        .0;
    assert_eq!(retry, first);
    assert_eq!(
        service.store.workspace_cursor(&workspace).await.unwrap(),
        allocation_before
    );
}

#[tokio::test]
async fn closed_return_preserves_parent_reauthoring_resume_and_exact_rebuild_retry() {
    let (repository, service, workspace, _project) = completed_reopen_service().await;
    let repository_root = repository.path().canonicalize().unwrap();
    service
        .coordinator_reopen(
            Parameters(request("P02/I01/S01/C01", 0, "return this parent")),
            caller_metadata(&repository_root),
        )
        .await
        .expect("reopen parent");
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let (action, context) =
        checkout_reauthoring_author(&service.store, &workspace, &parent, &repository).await;
    let authored: CoordinatorSubmitRequest = serde_json::from_value(serde_json::json!({
        "path": parent.to_string(),
        "generation": action.generation,
        "context_digest": context.as_str(),
        "outcome": {
            "disposition": "returned_assignment",
            "summary": "cannot safely reauthor"
        }
    }))
    .expect("parent return request");
    let caller = caller_workspace(&repository_root).await;
    let first = service
        .submit_closed(authored.clone(), &caller)
        .await
        .expect("closed parent return");
    let connection = service.store.database.connect().unwrap();
    let mut state = connection
        .sql_query(
            "SELECT state FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND parent_path = ? LIMIT 2",
            vec![
                Value::Text(workspace.to_string()),
                Value::Text(parent.to_string()),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        state
            .next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap(),
        "returned"
    );
    assert!(state.next().await.unwrap().is_none());
    drop(state);
    drop(connection);
    service.store.rebuild_projections().await.expect("rebuild");
    let retry = service
        .submit_closed(authored, &caller)
        .await
        .expect("exact parent return retry after rebuild");
    assert_eq!(
        serde_json::to_vec(&retry).unwrap(),
        serde_json::to_vec(&first).unwrap()
    );
}

#[tokio::test]
async fn coordinator_reopen_rejects_task_incomplete_archived_foreign_stale_and_active() {
    let (store, workspace, project, repository) = lifecycle_store().await;
    let service = CoordinationService::from_store(
        store,
        CoordinationServiceConfig {
            dashboard: DashboardInfo {
                dashboard_url: "http://127.0.0.1:1/dashboard".into(),
                binding: "127.0.0.1:1".into(),
                local_only: true,
            },
        },
    )
    .expect("reopen service");
    let metadata = caller_metadata(&repository.path().canonicalize().unwrap());

    let task = reopen_error(
        service
            .coordinator_reopen(
                Parameters(request("P02/I01/S01/C01/T01", 0, "invalid leaf")),
                metadata.clone(),
            )
            .await,
    );
    assert_eq!(tool_failure_json(task)["code"], "invalid_input");

    let incomplete = reopen_error(
        service
            .coordinator_reopen(
                Parameters(request("P02/I01/S01/C01", 0, "too early")),
                metadata.clone(),
            )
            .await,
    );
    let incomplete = tool_failure_json(incomplete);
    assert_eq!(incomplete["code"], "coordination_rejected", "{incomplete}");

    complete_project(&service.store, &workspace, &project, &repository).await;
    let connection = service.store.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_entity_projection SET archived = 1
             WHERE workspace_id = ? AND canonical_path = 'P02/I01/S01/C01'",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let archived = reopen_error(
        service
            .coordinator_reopen(
                Parameters(request("P02/I01/S01/C01", 0, "archived")),
                metadata.clone(),
            )
            .await,
    );
    assert_eq!(tool_failure_json(archived)["code"], "coordination_rejected");
    connection
        .sql_execute(
            "UPDATE coordination_entity_projection SET archived = 0
             WHERE workspace_id = ? AND canonical_path = 'P02/I01/S01/C01'",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();

    let foreign = SubmitRepository::new();
    foreign.write_policy(include_bytes!("../../../.surgeist/checks.json"));
    foreign.commit_all("foreign reopen caller");
    let foreign_failure = reopen_error(
        service
            .coordinator_reopen(
                Parameters(request("P99", 0, "foreign")),
                caller_metadata(&foreign.canonical_path()),
            )
            .await,
    );
    assert_eq!(
        tool_failure_json(foreign_failure)["code"],
        "stale_workspace"
    );

    service
        .coordinator_reopen(
            Parameters(request("P02/I01/S01/C01", 0, "valid")),
            metadata.clone(),
        )
        .await
        .expect("valid reopen");
    let stale = reopen_error(
        service
            .coordinator_reopen(
                Parameters(request("P02/I01/S01/C01", 0, "changed")),
                metadata.clone(),
            )
            .await,
    );
    let stale = tool_failure_json(stale);
    assert_eq!(stale["code"], "stale_generation");
    assert_eq!(stale["expected_generation"], 1);
    assert_eq!(stale["observed_generation"], 0);

    let active = reopen_error(
        service
            .coordinator_reopen(
                Parameters(request("P02/I01/S01/C01", 1, "another")),
                metadata,
            )
            .await,
    );
    let active = tool_failure_json(active);
    assert_eq!(active["code"], "coordination_rejected");
    assert_eq!(active["retryable"], true);
}
