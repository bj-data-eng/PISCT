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
    issues::NormalizedIssueMutation,
    role::{
        CoordinatorIssueCommandInput, CoordinatorIssueRequest, IssuePriorityInput, IssueStateInput,
    },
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

pub(super) async fn mutate(
    store: &CoordinationStore,
    repository: &str,
    command: CoordinatorIssueCommandInput,
) -> super::role::IssueMutationResult {
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .expect("workspace lookup")
        .expect("issue workspace");
    let normalized = NormalizedIssueMutation::try_from(CoordinatorIssueRequest { command })
        .expect("normalized issue mutation");
    store
        .mutate_issue(&runtime, normalized)
        .await
        .map(Into::into)
        .expect("issue mutation")
}

pub(super) fn create(path: &str, cursor: u64) -> CoordinatorIssueCommandInput {
    CoordinatorIssueCommandInput::Create {
        path: path.to_owned(),
        expected_issue_cursor: cursor,
        title: "Durable issue".into(),
        detail: "Persist every atomic effect".into(),
        priority: IssuePriorityInput::High,
    }
}

pub(super) fn edit(
    path: &str,
    issue_id: &str,
    cursor: u64,
    revision: u64,
) -> CoordinatorIssueCommandInput {
    CoordinatorIssueCommandInput::Edit {
        path: path.to_owned(),
        issue_id: issue_id.to_owned(),
        expected_issue_cursor: cursor,
        expected_revision: revision,
        title: "Durable issue, edited".into(),
        detail: "Persist the replacement atomically".into(),
        priority: IssuePriorityInput::Critical,
    }
}

pub(super) fn comment(
    path: &str,
    issue_id: &str,
    cursor: u64,
    revision: u64,
) -> CoordinatorIssueCommandInput {
    CoordinatorIssueCommandInput::Comment {
        path: path.to_owned(),
        issue_id: issue_id.to_owned(),
        expected_issue_cursor: cursor,
        expected_revision: revision,
        body: "The durable comment".into(),
    }
}

pub(super) fn transition(
    path: &str,
    issue_id: &str,
    cursor: u64,
    revision: u64,
    state: IssueStateInput,
) -> CoordinatorIssueCommandInput {
    CoordinatorIssueCommandInput::Transition {
        path: path.to_owned(),
        issue_id: issue_id.to_owned(),
        expected_issue_cursor: cursor,
        expected_revision: revision,
        state,
        reason: "State evidence changed".into(),
    }
}
