use super::{create, issue_store, mutate};

#[tokio::test]
async fn issue_rebuild_purge_and_corrupt_replay_are_fail_closed() {
    let repository = "/workspace/issue-replay";
    let store = issue_store(repository).await;
    let created = mutate(&store, repository, create("P01", 0)).await;
    let before = store.issue_projection_bytes().await.expect("issue bytes");
    store.rebuild_projections().await.expect("issue replay");
    assert_eq!(store.issue_projection_bytes().await.unwrap(), before);

    store.corrupt_latest_issue_event_for_test().await.unwrap();
    let corrupt_before = store.issue_projection_bytes().await.unwrap();
    assert!(store.rebuild_projections().await.is_err());
    assert_eq!(
        store.issue_projection_bytes().await.unwrap(),
        corrupt_before
    );
    assert!(!created.issue_id.is_empty());
}

#[tokio::test]
async fn zero_cursor_first_create_succeeds_after_fresh_rebuild_purge_and_reincarnation() {
    let repository = "/workspace/issue-zero";
    let store = issue_store(repository).await;
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .unwrap()
        .unwrap();
    store.rebuild_projections().await.unwrap();
    let created = mutate(&store, repository, create("P01", 0)).await;
    assert_eq!(created.issue_cursor, 1);

    store.purge_workspace(runtime.workspace_id()).await.unwrap();
    crate::coordination::bootstrap_tests::canonical_project(
        &store,
        repository,
        "Reincarnated issue project",
        0,
    )
    .await;
    let reincarnated = mutate(&store, repository, create("P01", 0)).await;
    assert_eq!(reincarnated.issue_cursor, 1);
    assert_ne!(reincarnated.issue_id, created.issue_id);
}
