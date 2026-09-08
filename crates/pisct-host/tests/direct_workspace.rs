use std::{fs, path::Path};

use pisct_host::{Application, ErrorKind, Registry};
use pisct_ledger::WorkspaceName;
use pisct_ledger::{
    Column, ColumnKey, ColumnLabel, ColumnType, Command, CommandResult, CreateLedger,
    LedgerDefinition, LedgerQuery, LedgerSchema, LedgerTitle, Query, QueryResult, WorkspaceView,
};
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

fn workspace(read: &pisct_host::WorkspaceRead, name: &WorkspaceName) -> WorkspaceView {
    let QueryResult::Workspace(view) = read.query_ledger(Query::Workspace(name.clone())).unwrap()
    else {
        panic!("workspace query result")
    };
    view
}

fn create_ledger(view: &WorkspaceView) -> Command {
    Command::CreateLedger(CreateLedger::new(
        view.guard().clone(),
        LedgerDefinition::new(
            LedgerTitle::new("Independent history").unwrap(),
            LedgerSchema::new(vec![Column::new(
                ColumnKey::new("title").unwrap(),
                ColumnLabel::new("Title").unwrap(),
                ColumnType::Text,
                true,
            )])
            .unwrap(),
        ),
    ))
}

async fn stored_fact(path: &Path, relation: &str, bytes: impl AsRef<[u8]>) {
    use pisct_db::{Database, FactKey, FactTuple, InputFact, RelationName};

    let database = Database::open(path).await.unwrap();
    let mut batch = database.prepare().await.unwrap().write_batch();
    batch
        .assert_fact(InputFact::new(
            FactKey::new(
                RelationName::new(relation).unwrap(),
                FactTuple::new(bytes.as_ref()),
            ),
            None,
        ))
        .unwrap();
    database.apply(&batch).await.unwrap();
}

#[tokio::test]
async fn missing_registry_is_an_empty_noncreating_read() {
    let (directory, application) = fixture();
    let listed = application.list_workspaces().await.unwrap();
    assert!(listed.workspaces().is_empty());
    assert!(listed.revision().is_none());
    assert!(application.read_workspace(&name("absent")).await.is_err());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn ledger_commands_preserve_workspace_isolation_snapshots_and_persistence() {
    let (_directory, application) = fixture();
    let first = application
        .create_workspace(name("alpha"), None, None)
        .await
        .unwrap();
    application
        .create_workspace(name("beta"), None, first.revision())
        .await
        .unwrap();
    let before = application.read_workspace(&name("alpha")).await.unwrap();
    let alpha = workspace(&before, &name("alpha"));
    assert!(alpha.ledgers().is_empty());
    let command = create_ledger(&alpha);
    let mismatch = application
        .command_ledger(&name("beta"), command.clone())
        .await
        .unwrap_err();
    assert_eq!(mismatch.kind(), ErrorKind::InvalidInput);
    let CommandResult::LedgerCreated { ledger, .. } = application
        .command_ledger(&name("alpha"), command.clone())
        .await
        .unwrap()
    else {
        panic!("ledger creation result")
    };
    assert!(
        workspace(&before, &name("alpha")).ledgers().is_empty(),
        "captured read remains coherent"
    );
    before.shutdown().await.unwrap();
    let stale = application
        .command_ledger(&name("alpha"), command)
        .await
        .unwrap_err();
    assert_eq!(stale.kind(), ErrorKind::Stale);
    let reopened = Application::new(Registry::new(application.registry().path()).unwrap());
    let alpha = reopened.read_workspace(&name("alpha")).await.unwrap();
    assert_eq!(
        workspace(&alpha, &name("alpha")).ledgers(),
        std::slice::from_ref(&ledger)
    );
    let QueryResult::Ledger(view) = alpha
        .query_ledger(Query::Ledger(LedgerQuery::new(ledger.path().clone(), None)))
        .unwrap()
    else {
        panic!("ledger query result")
    };
    assert_eq!(view.definition().title().as_str(), "Independent history");
    alpha.shutdown().await.unwrap();
    let beta = reopened.read_workspace(&name("beta")).await.unwrap();
    assert!(workspace(&beta, &name("beta")).ledgers().is_empty());
    beta.shutdown().await.unwrap();
}

#[tokio::test]
async fn old_registry_reads_and_creation_attempts_preserve_database_bytes() {
    let (directory, application) = fixture();
    stored_fact(
        application.registry().path(),
        "pisct.registry.v1.directory",
        br#"{"revision":1,"workspaces":[]}"#,
    )
    .await;
    let before = fs::read(application.registry().path()).unwrap();
    let error = application.list_workspaces().await.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert_eq!(fs::read(application.registry().path()).unwrap(), before);
    let target = directory.path().join("fresh/state.db");
    let error = application
        .create_workspace(name("alpha"), Some(target.clone()), None)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert!(!target.exists());
    assert!(!target.parent().unwrap().exists());
    assert_eq!(fs::read(application.registry().path()).unwrap(), before);
}

#[tokio::test]
async fn old_workspace_reads_registration_and_creation_preserve_database_bytes() {
    let (directory, application) = fixture();
    let path = directory.path().join("archived.db");
    stored_fact(&path, "pisct.workspace.v1.name", b"alpha").await;
    stored_fact(
        application.registry().path(),
        "pisct.registry.v2.directory",
        serde_json::to_vec(&serde_json::json!({
            "revision": 1,
            "workspaces": [{"name": "alpha", "database": path}]
        }))
        .unwrap(),
    )
    .await;
    let workspace_before = fs::read(&path).unwrap();
    let registry_before = fs::read(application.registry().path()).unwrap();
    assert_eq!(
        application
            .read_workspace(&name("alpha"))
            .await
            .err()
            .unwrap()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(fs::read(&path).unwrap(), workspace_before);
    assert_eq!(
        application
            .create_workspace(
                name("alpha"),
                Some(path.clone()),
                Some(pisct_host::RegistryRevision::new(1).unwrap())
            )
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(fs::read(&path).unwrap(), workspace_before);
    let fresh_registry =
        Application::new(Registry::new(directory.path().join("new-registry.db")).unwrap());
    assert_eq!(
        fresh_registry
            .register_workspace(name("alpha"), path.clone(), None)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        fresh_registry
            .create_workspace(name("alpha"), Some(path.clone()), None)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert!(!fresh_registry.registry().path().exists());
    assert_eq!(fs::read(&path).unwrap(), workspace_before);
    assert_eq!(
        fs::read(application.registry().path()).unwrap(),
        registry_before
    );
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

#[tokio::test]
async fn current_binding_does_not_adopt_an_old_ledger_namespace() {
    let (directory, application) = fixture();
    let path = directory.path().join("mixed.db");
    stored_fact(&path, "pisct.workspace.v2.name", b"alpha").await;
    stored_fact(
        &path,
        "pisct.ledger.v1.storage_contract",
        b"archived contract",
    )
    .await;
    let before = fs::read(&path).unwrap();
    let error = application
        .create_workspace(name("alpha"), Some(path.clone()), None)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Ledger);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!application.registry().path().exists());
}

#[tokio::test]
async fn current_binding_without_ledger_state_can_finish_initialization() {
    let (directory, application) = fixture();
    let path = directory.path().join("partial.db");
    stored_fact(&path, "pisct.workspace.v2.name", b"alpha").await;
    let registered = application
        .create_workspace(name("alpha"), Some(path.clone()), None)
        .await
        .unwrap();
    assert_eq!(
        registered.workspace(&name("alpha")).unwrap().database(),
        fs::canonicalize(path).unwrap()
    );
    let read = application.read_workspace(&name("alpha")).await.unwrap();
    assert!(workspace(&read, &name("alpha")).ledgers().is_empty());
    read.shutdown().await.unwrap();
}
