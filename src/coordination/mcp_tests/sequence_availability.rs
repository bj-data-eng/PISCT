use std::fs;

use turso::Value;

use super::support::*;
use crate::coordination::{path::HierarchyPath, transaction_boundary::StoreSql as _};
use crate::{CoordinationService, ToolName};

#[tokio::test]
async fn sequence_availability_read_is_deterministic_and_has_no_public_affordance_or_write() {
    verify_sequence_availability_read_is_deterministic_and_has_no_public_affordance_or_write()
        .await;
}

pub(crate) async fn verify_sequence_availability_read_is_deterministic_and_has_no_public_affordance_or_write()
 {
    let (repository, service, workspace_id, _project) =
        submit_project_fixture(include_bytes!("../../../.surgeist/checks.json")).await;
    let sequence = HierarchyPath::parse("P02/I01/S01").unwrap();
    let before = read_census(&service, &workspace_id).await;
    let repository_path = repository.canonical_path();
    let before_files = directory_entries(&repository_path);

    let (left, right) = tokio::join!(
        service
            .store
            .sequence_availability(&workspace_id, &sequence),
        service
            .store
            .sequence_availability(&workspace_id, &sequence),
    );
    assert_eq!(left.unwrap(), right.unwrap());
    assert_eq!(read_census(&service, &workspace_id).await, before);
    assert_eq!(directory_entries(&repository_path), before_files);

    let next = CoordinationService::describe_tool(ToolName::CoordinatorNext)
        .expect("coordinator_next descriptor");
    let descriptor = serde_json::to_string(&next).unwrap();
    assert!(!descriptor.contains("available_cycles"));
    assert!(!descriptor.contains("materialize_cycle"));
    assert!(!descriptor.contains("sequence_availability"));
}

async fn read_census(
    service: &CoordinationService,
    workspace_id: &crate::coordination::domain::WorkspaceId,
) -> Vec<i64> {
    let connection = service.store.database.connect().unwrap();
    let mut values = Vec::new();
    for table in [
        "coordination_role_events",
        "coordination_entity_projection",
        "coordination_document_sections",
        "coordination_action_projection",
        "coordination_assignments",
        "coordination_git_operations",
        "coordination_sequence_events",
        "coordination_sequence_receipts",
    ] {
        let mut rows = connection
            .sql_query(
                &format!("SELECT COUNT(*) FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .unwrap();
        values.push(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap());
    }
    values
}

fn directory_entries(path: &std::path::Path) -> Vec<String> {
    let mut entries = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    entries.sort();
    entries
}
