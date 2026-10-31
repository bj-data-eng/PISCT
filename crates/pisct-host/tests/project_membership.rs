use pisct_db::{Database, FactKey, FactTuple, InputFact, ReadDatabase, RelationName};
use pisct_host::{Application, ErrorKind, ProjectName, Registry, RegistryRevision};
use pisct_ledger::WorkspaceName;
use serde_json::json;

fn workspace(value: &str) -> WorkspaceName {
    WorkspaceName::new(value).unwrap()
}
fn project(value: &str) -> Option<ProjectName> {
    Some(ProjectName::new(value).unwrap())
}

#[test]
fn project_names_validate_construction_and_deserialization() {
    for value in ["project", "crate-group_1", &"a".repeat(64)] {
        let name = ProjectName::new(value).unwrap();
        assert_eq!(name.as_str(), value);
        assert_eq!(name.to_string(), value);
        assert_eq!(serde_json::to_value(&name).unwrap(), json!(value));
        assert_eq!(
            serde_json::from_value::<ProjectName>(json!(value)).unwrap(),
            name
        );
    }
    for value in ["", "UPPER", "two words", "a/b", "é", &"a".repeat(65)] {
        assert!(ProjectName::new(value).is_err(), "{value:?}");
        assert!(serde_json::from_value::<ProjectName>(json!(value)).is_err());
    }
}

#[tokio::test]
async fn grouping_persists_without_changing_workspace_facts_or_guards() {
    let temporary = tempfile::tempdir().unwrap();
    let registry = Registry::new(temporary.path().join("registry.db")).unwrap();
    let app = Application::new(registry.clone());
    let alpha = workspace("alpha");
    let initial = app
        .create_workspace(alpha.clone(), None, None)
        .await
        .unwrap();
    let initial = app
        .create_workspace(workspace("beta"), None, initial.revision())
        .await
        .unwrap();
    let path = initial.workspace(&alpha).unwrap().database().to_owned();
    let before = ReadDatabase::open(&path)
        .await
        .unwrap()
        .snapshot()
        .await
        .unwrap();
    let assigned = app
        .set_workspace_project(&alpha, project("first"), initial.revision().unwrap())
        .await
        .unwrap();
    assert_eq!(assigned.revision().unwrap().get(), 3);
    assert_eq!(
        assigned
            .workspace(&alpha)
            .unwrap()
            .project()
            .unwrap()
            .as_str(),
        "first"
    );
    assert_eq!(
        assigned.workspace(&workspace("beta")).unwrap(),
        initial.workspace(&workspace("beta")).unwrap()
    );
    let same = app
        .set_workspace_project(&alpha, project("first"), assigned.revision().unwrap())
        .await
        .unwrap();
    assert_eq!(same, assigned);
    let stale = app
        .set_workspace_project(&alpha, project("first"), initial.revision().unwrap())
        .await
        .unwrap_err();
    assert_eq!(stale.kind(), ErrorKind::Stale);
    let moved = app
        .set_workspace_project(&alpha, project("second"), assigned.revision().unwrap())
        .await
        .unwrap();
    assert_eq!(moved.revision().unwrap().get(), 4);
    assert_eq!(
        Application::new(registry).list_workspaces().await.unwrap(),
        moved
    );
    let cleared = app
        .set_workspace_project(&alpha, None, moved.revision().unwrap())
        .await
        .unwrap();
    assert_eq!(cleared.revision().unwrap().get(), 5);
    assert!(cleared.workspace(&alpha).unwrap().project().is_none());
    assert_eq!(cleared.workspace(&alpha).unwrap().database(), path);
    assert_eq!(
        app.set_workspace_project(&alpha, None, cleared.revision().unwrap())
            .await
            .unwrap(),
        cleared
    );
    let after = ReadDatabase::open(&path)
        .await
        .unwrap()
        .snapshot()
        .await
        .unwrap();
    assert_eq!(before.revision(), after.revision());
    assert_eq!(before.input_facts(), after.input_facts());
    let view = app.read_workspace(&alpha).await.unwrap();
    view.shutdown().await.unwrap();
    let encoded = serde_json::to_value(&cleared).unwrap();
    assert!(encoded["workspaces"][0].get("project").is_none());
}

async fn registry_fixture(value: serde_json::Value) -> (tempfile::TempDir, Registry) {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("registry.db");
    let db = Database::open(&path).await.unwrap();
    let mut batch = db.prepare().await.unwrap().write_batch();
    batch
        .assert_fact(InputFact::new(
            FactKey::new(
                RelationName::new("pisct.registry.v2.directory").unwrap(),
                FactTuple::new(serde_json::to_vec(&value).unwrap()),
            ),
            None,
        ))
        .unwrap();
    db.apply(&batch).await.unwrap();
    (temporary, Registry::new(path).unwrap())
}

#[tokio::test]
async fn legacy_registry_reads_without_rewriting_and_grouping_does_not_open_missing_database() {
    let unused_storage = tempfile::tempdir().unwrap();
    let missing = unused_storage.path().join("unavailable/state.db");
    let (_temporary, registry) = registry_fixture(json!({
        "revision": 1,
        "workspaces": [{"name":"alpha", "database":missing}]
    }))
    .await;
    let before = std::fs::read(registry.path()).unwrap();
    let initial = registry.list().await.unwrap();
    assert!(initial.workspaces()[0].project().is_none());
    assert_eq!(std::fs::read(registry.path()).unwrap(), before);
    let changed = registry
        .set_project(
            &workspace("alpha"),
            project("group"),
            initial.revision().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        changed.workspaces()[0].database(),
        initial.workspaces()[0].database()
    );
    let unknown = registry
        .set_project(
            &workspace("absent"),
            project("group"),
            changed.revision().unwrap(),
        )
        .await
        .unwrap_err();
    assert_eq!(unknown.kind(), ErrorKind::Unavailable);
    assert_eq!(registry.list().await.unwrap(), changed);
    assert!(!unused_storage.path().join("unavailable").exists());
}

#[tokio::test]
async fn malformed_project_and_unknown_registry_fields_remain_rejected_without_modification() {
    let unused_storage = tempfile::tempdir().unwrap();
    let missing = unused_storage.path().join("unused/state.db");
    for entry in [
        json!({"name":"alpha", "database":missing, "project":"invalid/name"}),
        json!({"name":"alpha", "database":missing, "project":"group", "extra":true}),
    ] {
        let (_temporary, registry) =
            registry_fixture(json!({"revision":1,"workspaces":[entry]})).await;
        let before = std::fs::read(registry.path()).unwrap();
        assert_eq!(
            registry.list().await.unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert_eq!(std::fs::read(registry.path()).unwrap(), before);
    }
}

#[tokio::test]
async fn competing_group_updates_publish_only_one_change_for_the_guard() {
    let temporary = tempfile::tempdir().unwrap();
    let registry = Registry::new(temporary.path().join("registry.db")).unwrap();
    let app = Application::new(registry.clone());
    let name = workspace("alpha");
    app.create_workspace(name.clone(), None, None)
        .await
        .unwrap();
    let revision = RegistryRevision::new(1).unwrap();
    let (left, right) = tokio::join!(
        registry.set_project(&name, project("left"), revision),
        registry.set_project(&name, project("right"), revision)
    );
    assert_ne!(
        left.is_ok(),
        right.is_ok(),
        "exactly one update must commit: {left:?}, {right:?}"
    );
    let (winner, loser) = if let Ok(value) = left {
        (value, right.unwrap_err())
    } else {
        (right.unwrap(), left.unwrap_err())
    };
    assert!(matches!(
        loser.kind(),
        ErrorKind::Stale | ErrorKind::Contention
    ));
    assert_eq!(winner.revision().unwrap().get(), 2);
    assert_eq!(registry.list().await.unwrap(), winner);
}
