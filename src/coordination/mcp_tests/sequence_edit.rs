use super::support::*;
use super::*;
use crate::coordination::role::CoordinatorEditRequest;

#[tokio::test]
async fn sequence_edit_route_returns_exact_receipt_and_closed_stale_error() {
    verify_sequence_edit_route_returns_exact_receipt_and_closed_stale_error().await;
}

pub(crate) async fn verify_sequence_edit_route_returns_exact_receipt_and_closed_stale_error() {
    let (repository, service, workspace_id, _) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
    let cursor = service.store.workspace_cursor(&workspace_id).await.unwrap();
    let (section_id, heading) = sequence_section(&service, &workspace_id).await;
    let request = sequence_request(
        0,
        cursor,
        "Declared through MCP",
        &section_id,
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
    assert_eq!(tool_failure_json(stale)["code"], "stale_generation");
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
            "repository": "surgeist-agent",
            "specification_sections": ["P09-S09.2"],
            "entry_conditions": ["Reviewed sequence"],
            "exit_evidence": ["Published candidate"],
            "handoff": "Next declaration"
        }],
        "expected_workspace_cursor": expected_workspace_cursor
    }))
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
