use super::support::*;
use super::*;
use crate::coordination::role::{CoordinatorEditRequest, DependencyEditInput};

#[tokio::test]
async fn sequence_edit_route_returns_exact_receipt_and_closed_stale_error() {
    verify_sequence_edit_route_returns_exact_receipt_and_closed_stale_error().await;
}

#[tokio::test]
async fn mcp_dependency_and_sequence_edit_batch_is_rejected_without_writes() {
    verify_dependency_and_sequence_edit_batch_is_rejected_without_writes().await;
}

pub(crate) async fn verify_dependency_and_sequence_edit_batch_is_rejected_without_writes() {
    let (repository, service, workspace_id, _) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let cursor = service.store.workspace_cursor(&workspace_id).await.unwrap();
    let (section_id, heading) = sequence_section(&service, &workspace_id).await;
    let specification_section_id = specification_section(&service, &workspace_id).await;
    let mut request = sequence_request(
        0,
        cursor,
        "Must not be declared",
        &section_id,
        &specification_section_id,
        &heading,
        "This document edit must not commit",
    );
    request.dependency_operations = vec![DependencyEditInput::Add {
        depends_on: "P02/I01/S01/C01/T01".into(),
    }];
    let before = mutation_census(&service, &workspace_id).await;

    let error = match service
        .coordinator_edit(
            rmcp::handler::server::wrapper::Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("dependency and sequence edit batch must be rejected"),
    };
    let failure = tool_failure_json(error);
    assert_eq!(failure["code"], "invalid_input");
    assert_eq!(
        failure["message"],
        "dependency operations are inapplicable when sequence operations are present"
    );
    assert_eq!(mutation_census(&service, &workspace_id).await, before);
}

pub(crate) async fn verify_sequence_edit_route_returns_exact_receipt_and_closed_stale_error() {
    let (repository, service, workspace_id, _) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let cursor = service.store.workspace_cursor(&workspace_id).await.unwrap();
    let (section_id, heading) = sequence_section(&service, &workspace_id).await;
    let specification_section_id = specification_section(&service, &workspace_id).await;
    let request = sequence_request(
        0,
        cursor,
        "Declared through MCP",
        &section_id,
        &specification_section_id,
        &heading,
        "Document and sequence edit committed together",
    );
    let receipt = service
        .coordinator_edit(
            rmcp::handler::server::wrapper::Parameters(request),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("sequence edit route")
        .0;
    let value = serde_json::to_value(receipt).unwrap();
    let object = value.as_object().unwrap();
    assert_eq!(
        object.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "allocated_paths",
            "generation",
            "operation",
            "path",
            "sequence_digest",
            "workspace_cursor",
        ])
    );
    assert_eq!(value["operation"], "sequence_edited");
    assert_eq!(value["path"], "P02/I01/S01");
    assert_eq!(value["generation"], 1);
    assert_eq!(value["workspace_cursor"], cursor + 1);
    assert_eq!(
        value["allocated_paths"],
        serde_json::json!(["P02/I01/S01/C02"])
    );
    assert_eq!(
        sequence_section_body(&service, &workspace_id, &section_id).await,
        "Document and sequence edit committed together"
    );

    let before = allocation_count(&service, &workspace_id).await;
    let stale = match service
        .coordinator_edit(
            rmcp::handler::server::wrapper::Parameters(sequence_request(
                1,
                cursor,
                "Must roll back",
                &section_id,
                &specification_section_id,
                &heading,
                "This stale edit must not commit",
            )),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Err(error) => error,
        Ok(_) => panic!("stale cursor must fail"),
    };
    let stale = tool_failure_json(stale);
    assert_eq!(stale["code"], "stale_generation");
    assert_eq!(stale["retryable"], true);
    assert_eq!(stale["requested_cursor"], cursor);
    assert_eq!(stale["current_cursor"], cursor + 1);
    assert_eq!(
        stale["recovery"],
        serde_json::json!({"mode": "inspect", "scope": "P02/I01/S01"})
    );
    assert!(stale.get("expected_generation").is_none());
    assert!(stale.get("observed_generation").is_none());
    assert_eq!(allocation_count(&service, &workspace_id).await, before);
    assert_eq!(
        sequence_section_body(&service, &workspace_id, &section_id).await,
        "Document and sequence edit committed together"
    );
}

fn sequence_request(
    expected_generation: u64,
    expected_workspace_cursor: u64,
    title: &str,
    section_id: &str,
    specification_section_id: &str,
    heading: &str,
    body: &str,
) -> CoordinatorEditRequest {
    serde_json::from_value(serde_json::json!({
        "path": "P02/I01/S01",
        "expected_generation": expected_generation,
        "document_operations": [{
            "operation": "replace",
            "section_id": section_id,
            "heading": heading,
            "body": body,
            "section_kind": "objective"
        }],
        "dependency_operations": [],
        "sequence_operations": [{
            "operation": "declare_cycle",
            "title": title,
            "outcome": "Implement the bounded cycle",
            "repository": "pisct",
            "specification_sections": [{"path":"P02","section_id":specification_section_id}],
            "entry_conditions": ["Reviewed sequence"],
            "exit_evidence": ["Published candidate"],
            "handoff": "Next declaration"
        }],
        "expected_workspace_cursor": expected_workspace_cursor
    }))
    .unwrap()
}

async fn specification_section(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
) -> String {
    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE section.workspace_id = ? AND entity.canonical_path = 'P02'
               AND section.archived = 0
             ORDER BY section.ordinal LIMIT 1",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap()
}

async fn sequence_section(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
) -> (String, String) {
    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT section.section_id, section.heading
             FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE section.workspace_id = ? AND entity.canonical_path = 'P02/I01/S01'
             ORDER BY section.ordinal LIMIT 1",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    (row.get::<String>(0).unwrap(), row.get::<String>(1).unwrap())
}

async fn sequence_section_body(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
    section_id: &str,
) -> String {
    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT body FROM coordination_document_sections
             WHERE workspace_id = ? AND section_id = ?",
            vec![
                turso::Value::Text(workspace_id.to_string()),
                turso::Value::Text(section_id.to_owned()),
            ],
        )
        .await
        .unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap()
}

async fn allocation_count(service: &CoordinationService, workspace_id: &WorkspaceId) -> u64 {
    let connection = service.store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_allocation_history WHERE workspace_id = ?",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .unwrap();
    u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
}

#[derive(Debug, PartialEq, Eq)]
struct MutationCensus {
    document_generation: u64,
    document_last_sequence: u64,
    document_body: String,
    role_events: u64,
    role_projection_last_sequence: u64,
    action_dependencies: u64,
    allocation_rows: u64,
    allocation_tombstones: u64,
    workspace_cursor: u64,
    sequence_events: u64,
    sequence_declarations: u64,
    sequence_edges: u64,
    sequence_tombstones: u64,
}

async fn mutation_census(
    service: &CoordinationService,
    workspace_id: &WorkspaceId,
) -> MutationCensus {
    let connection = service.store.database.connect().unwrap();
    let sequence = "P02/I01/S01";
    let (sequence_declarations, sequence_edges, sequence_tombstones) =
        latest_sequence_counts(&connection, workspace_id, sequence).await;
    MutationCensus {
        document_generation: scalar_with_path(
            &connection,
            "SELECT document.generation FROM coordination_document_projection document
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE document.workspace_id = ? AND entity.canonical_path = ?",
            workspace_id,
            sequence,
        )
        .await,
        document_last_sequence: scalar_with_path(
            &connection,
            "SELECT document.last_sequence FROM coordination_document_projection document
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE document.workspace_id = ? AND entity.canonical_path = ?",
            workspace_id,
            sequence,
        )
        .await,
        document_body: string_with_path(
            &connection,
            "SELECT section.body FROM coordination_document_sections section
             JOIN coordination_document_projection document
               ON document.document_id = section.document_id
             JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
             WHERE section.workspace_id = ? AND entity.canonical_path = ?
             ORDER BY section.ordinal LIMIT 1",
            workspace_id,
            sequence,
        )
        .await,
        role_events: scalar(
            &connection,
            "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
            workspace_id,
        )
        .await,
        role_projection_last_sequence: scalar(
            &connection,
            "SELECT COALESCE((SELECT last_event_sequence
                              FROM coordination_role_projection_metadata
                              WHERE workspace_id = ?), 0)",
            workspace_id,
        )
        .await,
        action_dependencies: scalar(
            &connection,
            "SELECT COUNT(*) FROM coordination_action_dependencies dependency
             JOIN coordination_action_projection action ON action.action_id = dependency.action_id
             WHERE action.workspace_id = ?",
            workspace_id,
        )
        .await,
        allocation_rows: scalar(
            &connection,
            "SELECT COUNT(*) FROM coordination_allocation_history WHERE workspace_id = ?",
            workspace_id,
        )
        .await,
        allocation_tombstones: scalar(
            &connection,
            "SELECT COUNT(*) FROM coordination_allocation_history
             WHERE workspace_id = ? AND disposition <> 'active'",
            workspace_id,
        )
        .await,
        workspace_cursor: scalar(
            &connection,
            "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
            workspace_id,
        )
        .await,
        sequence_events: scalar_with_path(
            &connection,
            "SELECT COUNT(*) FROM coordination_role_events
             WHERE workspace_id = ? AND subject_path = ? AND command_kind = 'sequence_edited'",
            workspace_id,
            sequence,
        )
        .await,
        sequence_declarations,
        sequence_edges,
        sequence_tombstones,
    }
}

async fn latest_sequence_counts(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    sequence: &str,
) -> (u64, u64, u64) {
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE workspace_id = ? AND subject_path = ? AND command_kind = 'sequence_edited'
             ORDER BY sequence DESC LIMIT 1",
            vec![
                turso::Value::Text(workspace_id.to_string()),
                turso::Value::Text(sequence.to_owned()),
            ],
        )
        .await
        .unwrap();
    let Some(row) = rows.next().await.unwrap() else {
        return (0, 0, 0);
    };
    let payload =
        serde_json::from_str::<serde_json::Value>(&row.get::<String>(0).unwrap()).unwrap();
    let count = |field: &str| {
        u64::try_from(
            payload["edit"][field]
                .as_array()
                .expect("sequence event list")
                .len(),
        )
        .unwrap()
    };
    (
        count("declarations"),
        count("edges"),
        count("tombstoned_paths"),
    )
}

async fn scalar(connection: &turso::Connection, sql: &str, workspace_id: &WorkspaceId) -> u64 {
    let mut rows = connection
        .sql_query(sql, vec![turso::Value::Text(workspace_id.to_string())])
        .await
        .unwrap();
    u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
}

async fn scalar_with_path(
    connection: &turso::Connection,
    sql: &str,
    workspace_id: &WorkspaceId,
    path: &str,
) -> u64 {
    let mut rows = connection
        .sql_query(
            sql,
            vec![
                turso::Value::Text(workspace_id.to_string()),
                turso::Value::Text(path.to_owned()),
            ],
        )
        .await
        .unwrap();
    u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
}

async fn string_with_path(
    connection: &turso::Connection,
    sql: &str,
    workspace_id: &WorkspaceId,
    path: &str,
) -> String {
    let mut rows = connection
        .sql_query(
            sql,
            vec![
                turso::Value::Text(workspace_id.to_string()),
                turso::Value::Text(path.to_owned()),
            ],
        )
        .await
        .unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap()
}
