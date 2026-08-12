pub(super) mod bulk_create;
pub(super) mod bulk_update;
pub(super) mod model;
pub(super) mod mutation;
pub(super) mod reader;
pub(super) mod replay;
pub(super) mod search;

use super::{
    bootstrap_tests::{canonical_project, child_entry, project_entry, strict_packet},
    domain::CanonicalRepositoryRoot,
    store::CoordinationStore,
};

pub(super) async fn issue_store(repository: &str) -> CoordinationStore {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("issue store");
    canonical_project(&store, repository, "Issue project", 0).await;
    store
}

pub(super) async fn hierarchy_issue_store(repository: &str) -> CoordinationStore {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("hierarchy issue store");
    store
        .import_test_packet(
            strict_packet(
                "P01",
                vec![
                    project_entry("P01"),
                    child_entry("P01/I01", "Initiative"),
                    child_entry("P01/I01/S01", "Sequence"),
                    child_entry("P01/I01/S01/C01", "Cycle"),
                    child_entry("P01/I01/S01/C01/T01", "Task"),
                ],
                Vec::new(),
            ),
            CanonicalRepositoryRoot::normalize(repository).expect("hierarchy repository"),
        )
        .await
        .expect("hierarchy issue import");
    store
}
