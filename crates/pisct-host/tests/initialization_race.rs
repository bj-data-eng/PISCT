use std::fs;

use pisct_host::{Application, ErrorKind, Registry};
use pisct_ledger::WorkspaceName;

#[tokio::test]
async fn an_unbound_creator_in_progress_returns_contention_without_mutation() {
    let directory = tempfile::tempdir().unwrap();
    let application =
        Application::new(Registry::new(directory.path().join("registry.db")).unwrap());
    let path = directory.path().join("initializing.db");
    // Pause the first creator at the durable state between database startup
    // and its workspace-binding commit, without relying on process timing.
    drop(pisct_db::Database::open(&path).await.unwrap());
    let before = fs::read(&path).unwrap();
    let snapshot = pisct_db::ReadDatabase::open(&path)
        .await
        .unwrap()
        .snapshot()
        .await
        .unwrap();
    assert_eq!(snapshot.revision().get(), 0);
    assert!(snapshot.input_facts().is_empty());

    let error = application
        .create_workspace(
            WorkspaceName::new("alpha").unwrap(),
            Some(path.clone()),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Contention);
    assert_eq!(fs::read(&path).unwrap(), before);
    let after = pisct_db::ReadDatabase::open(&path)
        .await
        .unwrap()
        .snapshot()
        .await
        .unwrap();
    assert_eq!(after.revision(), snapshot.revision());
    assert_eq!(after.input_facts(), snapshot.input_facts());
    assert!(!application.registry().path().exists());
}
