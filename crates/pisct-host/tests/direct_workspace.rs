use std::fs;

use pisct_core::WorkspaceName;
use pisct_host::{Application, ErrorKind, Registry};
use tempfile::TempDir;

fn fixture() -> (TempDir, Application) {
    let directory = TempDir::new().unwrap();
    let application =
        Application::new(Registry::new(directory.path().join("registry.db")).unwrap());
    (directory, application)
}

fn name(value: &str) -> WorkspaceName {
    WorkspaceName::new(value).unwrap()
}

#[tokio::test]
async fn missing_registry_is_an_empty_noncreating_read() {
    let (directory, application) = fixture();
    let listed = application.list_workspaces().await.unwrap();
    assert!(listed.workspaces().is_empty());
    assert!(listed.revision().is_none());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn creation_binds_workspace_and_unregistration_preserves_the_database() {
    let (_directory, application) = fixture();
    let first = application
        .create_workspace(name("alpha"), None, None)
        .await
        .unwrap();
    assert_eq!(first.revision().unwrap().get(), 1);
    let database = first
        .workspace(&name("alpha"))
        .unwrap()
        .database()
        .to_path_buf();
    assert!(database.is_file());
    let read = application.read_workspace(&name("alpha")).await.unwrap();
    assert_eq!(read.workspace(), &name("alpha"));
    read.shutdown().await.unwrap();
    let second = application
        .create_workspace(name("beta"), None, first.revision())
        .await
        .unwrap();
    assert_eq!(second.workspaces().len(), 2);
    let stale = application
        .unregister_workspace(&name("alpha"), first.revision().unwrap())
        .await
        .unwrap_err();
    assert_eq!(stale.kind(), ErrorKind::Stale);
    let removed = application
        .unregister_workspace(&name("alpha"), second.revision().unwrap())
        .await
        .unwrap();
    assert_eq!(removed.workspaces().len(), 1);
    assert!(database.is_file());
    let registered = application
        .register_workspace(name("alpha"), database, removed.revision())
        .await
        .unwrap();
    assert_eq!(registered.workspaces().len(), 2);
}

#[tokio::test]
async fn initialized_unregistered_database_is_recovered_without_reinitializing_history() {
    let (_directory, application) = fixture();
    let first = application
        .create_workspace(name("alpha"), None, None)
        .await
        .unwrap();
    let path = first
        .workspace(&name("alpha"))
        .unwrap()
        .database()
        .to_path_buf();
    let removed = application
        .unregister_workspace(&name("alpha"), first.revision().unwrap())
        .await
        .unwrap();
    let before = pisct_db::ReadDatabase::open(&path)
        .await
        .unwrap()
        .snapshot()
        .await
        .unwrap()
        .revision();
    let recovered = application
        .create_workspace(name("alpha"), Some(path.clone()), removed.revision())
        .await
        .unwrap();
    let after = pisct_db::ReadDatabase::open(&path)
        .await
        .unwrap()
        .snapshot()
        .await
        .unwrap()
        .revision();
    assert_eq!(before, after);
    assert_eq!(
        recovered.workspace(&name("alpha")).unwrap().database(),
        path
    );
}

#[tokio::test]
async fn mismatched_binding_and_missing_registered_database_never_create_replacements() {
    let (directory, application) = fixture();
    let first = application
        .create_workspace(name("alpha"), None, None)
        .await
        .unwrap();
    let path = first
        .workspace(&name("alpha"))
        .unwrap()
        .database()
        .to_path_buf();
    let error = application
        .register_workspace(name("beta"), path.clone(), first.revision())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    let parent = path.parent().unwrap();
    let relocated_directory = directory.path().join("offline-alpha");
    fs::rename(parent, &relocated_directory).unwrap();
    assert!(application.read_workspace(&name("alpha")).await.is_err());
    assert!(!path.exists());
    assert_eq!(
        application
            .list_workspaces()
            .await
            .unwrap()
            .workspaces()
            .len(),
        1
    );
    let updated = application
        .relocate_workspace(
            name("alpha"),
            relocated_directory.join("state.db"),
            first.revision().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(updated.workspaces().len(), 1);
    application
        .read_workspace(&name("alpha"))
        .await
        .unwrap()
        .shutdown()
        .await
        .unwrap();
}
