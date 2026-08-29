use std::{path::Path, time::Duration};

use super::support::*;
use super::*;
use crate::coordination::{
    lifecycle::{PlanningEditTransactionCheckpoint, with_planning_edit_transaction_checkpoint},
    request_workspace::RequestCancellation,
    role::{DependencyEditInput, SequenceEditInput},
};

const EDIT_WATCHDOG: Duration = Duration::from_secs(2);

async fn planning_guard(
    service: &CoordinationService,
    repository: &Path,
    project: &HierarchyPath,
) -> CoordinatorCreateReference {
    let response = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Planning {
                path: project.to_string(),
            }),
            caller_metadata(repository),
        )
        .await
        .expect("planning prompt");
    let value: serde_json::Value = serde_json::from_str(
        &response.content[0]
            .as_text()
            .expect("planning prompt text")
            .text,
    )
    .expect("planning prompt JSON");
    CoordinatorCreateReference {
        session_id: value["session"]["session_id"]
            .as_str()
            .expect("session id")
            .into(),
        project_path: value["session"]["project_path"]
            .as_str()
            .expect("project path")
            .into(),
        generation: value["session"]["generation"]
            .as_u64()
            .expect("session generation"),
        context_digest: value["session"]["context_digest"]
            .as_str()
            .expect("session context")
            .into(),
    }
}

async fn fresh_planning_fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
    CoordinatorCreateReference,
) {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("planning edit liveness fixture");
    let service = provenance_bound_test_service().await;
    let created = create_hierarchy_item(&service, &repository, None, "Planning", 0, None)
        .await
        .expect("project allocation");
    let project = HierarchyPath::parse(&created.path).expect("project path");
    service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: project.to_string(),
                execution_workspace: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("project start");
    let caller = caller_workspace(&repository.canonical_path()).await;
    let workspace = service
        .store
        .workspace_for_identity(caller.provenance_key(), caller.repository_directory())
        .await
        .expect("workspace lookup")
        .expect("workspace runtime")
        .workspace_id()
        .clone();
    let guard = planning_guard(&service, &repository.canonical_path(), &project).await;
    (repository, service, workspace, project, guard)
}

async fn active_planning_fixture() -> (
    SubmitRepository,
    CoordinationService,
    WorkspaceId,
    HierarchyPath,
    CoordinatorCreateReference,
) {
    let mut entries = bootstrap_entries();
    for index in 2..=3 {
        entries.push((
            format!("tasks/P02-I01-S01-C01-T{index:02}-liveness.md"),
            format!(
                "# P02/I01/S01/C01/T{index:02} Liveness\n\n## 01. Objective\n\nExercise edit {index}.\n"
            )
            .into_bytes(),
        ));
    }
    let (repository, service, workspace, project) =
        submit_project_fixture_with_entries(include_bytes!("../../../.pisct/checks.json"), entries)
            .await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    accept_planning_actions(&service, &workspace, &project, &caller).await;
    let guard = planning_guard(&service, &repository.canonical_path(), &project).await;
    (repository, service, workspace, project, guard)
}

fn insert_request(
    path: impl Into<String>,
    guard: &CoordinatorCreateReference,
    generation: u64,
    body: &str,
) -> CoordinatorEditRequest {
    CoordinatorEditRequest {
        path: path.into(),
        planning_session: Some(guard.clone()),
        expected_generation: generation,
        document_operations: vec![DocumentEditInput::Insert {
            parent_section_id: None,
            ordinal: 1,
            heading: "Planning edit liveness".into(),
            body: body.into(),
            section_kind: SectionKindInput::Objective,
        }],
        dependency_operations: Vec::new(),
        sequence_operations: Vec::new(),
        expected_workspace_cursor: None,
    }
}

async fn bounded_edit(
    service: &CoordinationService,
    repository: &Path,
    request: CoordinatorEditRequest,
) -> CoordinatorEditResult {
    tokio::time::timeout(
        EDIT_WATCHDOG,
        service.coordinator_edit(Parameters(request), caller_metadata(repository)),
    )
    .await
    .expect("coordinator_edit exceeded the liveness watchdog")
    .expect("coordinator_edit")
    .0
}

#[tokio::test]
async fn fresh_document_and_every_planning_edit_shape_complete_under_watchdog() {
    let (repository, service, _, project, guard) = fresh_planning_fixture().await;
    let result = bounded_edit(
        &service,
        &repository.canonical_path(),
        insert_request(project.to_string(), &guard, 0, "fresh document-only edit"),
    )
    .await;
    assert_eq!(
        serde_json::to_value(result).unwrap()["operation"],
        "coordinator_edit"
    );

    let (repository, service, workspace, project, guard) = active_planning_fixture().await;
    let dependency_only = CoordinatorEditRequest {
        path: "P02/I01/S01/C01/T03".into(),
        planning_session: Some(guard.clone()),
        expected_generation: 1,
        document_operations: Vec::new(),
        dependency_operations: vec![DependencyEditInput::Add {
            depends_on: "P02/I01/S01/C01/T01".into(),
        }],
        sequence_operations: Vec::new(),
        expected_workspace_cursor: None,
    };
    bounded_edit(&service, &repository.canonical_path(), dependency_only).await;

    bounded_edit(
        &service,
        &repository.canonical_path(),
        insert_request(
            "P02/I01/S01/C01/T02",
            &guard,
            0,
            "combined edit generation alignment",
        ),
    )
    .await;
    let mut combined = insert_request(
        "P02/I01/S01/C01/T02",
        &guard,
        1,
        "combined document and dependency edit",
    );
    combined.dependency_operations = vec![DependencyEditInput::Add {
        depends_on: "P02/I01/S01/C01/T01".into(),
    }];
    let DocumentEditInput::Insert { ordinal, .. } = &mut combined.document_operations[0] else {
        unreachable!("combined fixture uses an insert")
    };
    *ordinal = 2;
    bounded_edit(&service, &repository.canonical_path(), combined).await;

    let connection = service.store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.workspace_id = section.workspace_id
              AND document.document_id = section.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
             WHERE section.workspace_id = ? AND entity.canonical_path = 'P02'
               AND section.archived = 0
             ORDER BY section.ordinal LIMIT 1",
            vec![Value::Text(workspace.to_string())],
        )
        .await
        .expect("specification section query");
    let specification_section_id = rows
        .next()
        .await
        .expect("specification section row")
        .expect("specification section")
        .get::<String>(0)
        .expect("section id");
    let cursor = service
        .store
        .workspace_cursor(&workspace)
        .await
        .expect("workspace cursor");
    let sequence = CoordinatorEditRequest {
        path: "P02/I01/S01".into(),
        planning_session: Some(guard),
        expected_generation: 0,
        document_operations: Vec::new(),
        dependency_operations: Vec::new(),
        sequence_operations: vec![
            serde_json::from_value::<SequenceEditInput>(serde_json::json!({
                "operation": "declare_cycle",
                "title": "Liveness declaration",
                "outcome": "Exercise the atomic sequence path",
                "repository": "pisct",
                "specification_sections": [{
                    "path": "P02",
                    "section_id": specification_section_id
                }],
                "entry_conditions": ["Planning session is current"],
                "exit_evidence": ["Bounded edit returned"],
                "handoff": "Continue smoke coverage"
            }))
            .expect("sequence edit input"),
        ],
        expected_workspace_cursor: Some(cursor),
    };
    let result = bounded_edit(&service, &repository.canonical_path(), sequence).await;
    assert_eq!(
        serde_json::to_value(result).unwrap()["operation"],
        "sequence_edited"
    );
    assert_eq!(project.to_string(), "P02");
}

#[tokio::test]
async fn cancellation_releases_planning_and_transaction_guards_without_partial_state() {
    let (repository, service, workspace, project, guard) = fresh_planning_fixture().await;
    let repository_path = repository.canonical_path();
    let first = insert_request(project.to_string(), &guard, 0, "planning lock cancellation");
    let before = service
        .store
        .planning_state_bytes()
        .await
        .expect("planning state before lock cancellation");
    let events_before = service.store.event_count().await.expect("event count");
    let planning_lock = service.store.planning_transition_guard().await;
    let (cancellation, trigger) = RequestCancellation::controlled();
    let cancelled_service = service.clone();
    let cancelled_metadata =
        caller_metadata(&repository_path).with_request_cancellation(cancellation);
    let cancelled_request = first.clone();
    let waiting = tokio::spawn(async move {
        cancelled_service
            .coordinator_edit(Parameters(cancelled_request), cancelled_metadata)
            .await
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    trigger.cancel();
    let cancelled = tokio::time::timeout(EDIT_WATCHDOG, waiting)
        .await
        .expect("planning-lock cancellation watchdog")
        .expect("planning-lock cancellation join");
    let failure = match cancelled {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("planning-lock wait must cancel"),
    };
    assert_eq!(failure.code, "request_cancelled");
    assert!(failure.retryable);
    drop(planning_lock);
    assert_eq!(
        service
            .store
            .planning_state_bytes()
            .await
            .expect("planning state after lock cancellation"),
        before
    );
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        events_before
    );
    bounded_edit(&service, &repository_path, first).await;

    let second = insert_request(project.to_string(), &guard, 1, "transaction cancellation");
    let before = service
        .store
        .planning_state_bytes()
        .await
        .expect("planning state before transaction cancellation");
    let events_before = service.store.event_count().await.expect("event count");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before transaction cancellation");
    let checkpoint = PlanningEditTransactionCheckpoint::new();
    let task_checkpoint = checkpoint.clone();
    let (cancellation, trigger) = RequestCancellation::controlled();
    let cancelled_service = service.clone();
    let cancelled_metadata =
        caller_metadata(&repository_path).with_request_cancellation(cancellation);
    let cancelled_request = second.clone();
    let active_transaction = tokio::spawn(async move {
        with_planning_edit_transaction_checkpoint(task_checkpoint, async move {
            cancelled_service
                .coordinator_edit(Parameters(cancelled_request), cancelled_metadata)
                .await
        })
        .await
    });
    tokio::time::timeout(EDIT_WATCHDOG, checkpoint.reached())
        .await
        .expect("transaction-start checkpoint");
    trigger.cancel();
    let cancelled = tokio::time::timeout(EDIT_WATCHDOG, active_transaction)
        .await
        .expect("active-transaction cancellation watchdog")
        .expect("active-transaction cancellation join");
    let failure = match cancelled {
        Err(error) => error.into_failure(),
        Ok(_) => panic!("active transaction must cancel"),
    };
    assert_eq!(failure.code, "request_cancelled");
    assert!(failure.retryable);
    assert_eq!(
        service
            .store
            .planning_state_bytes()
            .await
            .expect("planning state after transaction cancellation"),
        before
    );
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        events_before
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after transaction cancellation"),
        role_before
    );
    bounded_edit(&service, &repository_path, second).await;
    assert!(service.store.workspace_cursor(&workspace).await.is_ok());
}

#[tokio::test]
async fn planning_then_writer_lock_order_survives_an_adversarial_writer_hold() {
    let (repository, service, _, project, guard) = fresh_planning_fixture().await;
    let writer = service.store.writer.lock().await;
    let repository_path = repository.canonical_path();
    let request = insert_request(project.to_string(), &guard, 0, "adversarial lock order");
    let edit_service = service.clone();
    let checkpoint = PlanningTransitionCheckpoint::new();
    let task_checkpoint = checkpoint.clone();
    let edit = tokio::spawn(async move {
        with_planning_transition_checkpoint(task_checkpoint, async move {
            edit_service
                .coordinator_edit(Parameters(request), caller_metadata(&repository_path))
                .await
        })
        .await
    });

    tokio::time::timeout(EDIT_WATCHDOG, checkpoint.reached())
        .await
        .expect("planning-transition checkpoint");
    assert!(
        tokio::time::timeout(
            Duration::from_millis(50),
            service.store.planning_transition_guard(),
        )
        .await
        .is_err(),
        "coordinator_edit did not establish planning-before-writer lock order"
    );
    checkpoint.resume();
    drop(writer);
    tokio::time::timeout(EDIT_WATCHDOG, edit)
        .await
        .expect("adversarial lock-order watchdog")
        .expect("adversarial lock-order join")
        .expect("adversarial lock-order edit");
}
