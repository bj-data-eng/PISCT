use crate::coordination::{
    lifecycle::{LifecycleError, StoredAssignmentState},
    parent_reauthoring_storage,
    parent_reauthoring_tests::{
        checkout_reauthoring_author, create_with_authorization,
        opening::{command, complete_project, completed_fixture},
        resolve_reauthoring_create_authorization,
    },
    path::HierarchyPath,
    role::SubmissionOutcome,
    role_tests::{lifecycle_store, lifecycle_store_isolated},
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

async fn created_entity_provenance(
    database: &turso::Database,
) -> Vec<(String, String, String, String, String, i64)> {
    let connection = database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, session_id, entity_id, canonical_path,
                    entity_kind, creation_sequence
             FROM coordination_parent_reauthoring_entities
             ORDER BY workspace_id, creation_sequence, entity_id",
            Vec::<turso::Value>::new(),
        )
        .await
        .unwrap();
    let mut provenance = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        provenance.push((
            row.get::<String>(0).unwrap(),
            row.get::<String>(1).unwrap(),
            row.get::<String>(2).unwrap(),
            row.get::<String>(3).unwrap(),
            row.get::<String>(4).unwrap(),
            row.get::<i64>(5).unwrap(),
        ));
    }
    provenance
}

#[tokio::test]
async fn reauthoring_create_allows_exact_parent_and_same_session_descendants() {
    for (parent, expected_paths) in [
        (
            "P02",
            vec![
                "P02/I02",
                "P02/I02/S01",
                "P02/I02/S01/C01",
                "P02/I02/S01/C01/T01",
            ],
        ),
        (
            "P02/I01",
            vec!["P02/I01/S02", "P02/I01/S02/C01", "P02/I01/S02/C01/T01"],
        ),
        (
            "P02/I01/S01",
            vec!["P02/I01/S01/C02", "P02/I01/S01/C02/T01"],
        ),
        ("P02/I01/S01/C01", vec!["P02/I01/S01/C01/T02"]),
    ] {
        let (store, workspace, project, repository) = completed_fixture().await;
        let parent = HierarchyPath::parse(parent).unwrap();
        let open = command(
            &store,
            workspace.clone(),
            &repository,
            &parent.to_string(),
            0,
            "add a complete branch",
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        let (action, context) =
            checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
        let mut current_parent = parent;
        for (index, expected_path) in expected_paths.into_iter().enumerate() {
            let authorization = resolve_reauthoring_create_authorization(
                &store,
                &workspace,
                &repository,
                &action,
                &context,
                &current_parent,
            )
            .await
            .expect("exact or same-session parent authorization");
            let result = create_with_authorization(
                &store,
                &repository,
                current_parent,
                &format!("Session entity {index}"),
                authorization,
            )
            .await
            .unwrap();
            assert_eq!(result.path, expected_path);
            current_parent = HierarchyPath::parse(expected_path).unwrap();
        }

        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT canonical_path FROM coordination_parent_reauthoring_entities
                 WHERE workspace_id = ? ORDER BY creation_sequence, entity_id",
                vec![turso::Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        let mut persisted = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            persisted.push(row.get::<String>(0).unwrap());
        }
        assert!(!persisted.is_empty());
        store.rebuild_projections().await.unwrap();
        let connection = store.database.connect().unwrap();
        let mut rebuilt = connection
            .sql_query(
                "SELECT canonical_path FROM coordination_parent_reauthoring_entities
                 WHERE workspace_id = ? ORDER BY creation_sequence, entity_id",
                vec![turso::Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        let mut rebuilt_paths = Vec::new();
        while let Some(row) = rebuilt.next().await.unwrap() {
            rebuilt_paths.push(row.get::<String>(0).unwrap());
        }
        assert_eq!(rebuilt_paths, persisted);
    }
}

#[tokio::test]
async fn reauthoring_create_rejects_preexisting_descendant_sibling_ancestor_and_task_parent() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let reopened = HierarchyPath::parse("P02/I01/S01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &reopened.to_string(),
        0,
        "extend one sequence",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    let (action, context) =
        checkout_reauthoring_author(&store, &workspace, &project, &repository).await;

    for forbidden in ["P02/I01/S01/C01", "P02/I01/S01/C01/T01", "P02/I01", "P02"] {
        let forbidden = HierarchyPath::parse(forbidden).unwrap();
        assert!(matches!(
            resolve_reauthoring_create_authorization(
                &store,
                &workspace,
                &repository,
                &action,
                &context,
                &forbidden,
            )
            .await,
            Err(LifecycleError::AuthorizationDenied(_))
        ));
    }
}

#[tokio::test]
async fn created_entities_persist_session_provenance_across_retry_restart_and_rebuild() {
    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "one task",
    )
    .await;
    let session = store.open_parent_reauthoring(open).await.unwrap();
    let (action, context) =
        checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
    let authorization = resolve_reauthoring_create_authorization(
        &store,
        &workspace,
        &repository,
        &action,
        &context,
        &parent,
    )
    .await
    .unwrap();
    let issues_before = store.issue_projection_bytes().await.unwrap();
    let first = create_with_authorization(
        &store,
        &repository,
        parent.clone(),
        "Session task",
        authorization.clone(),
    )
    .await
    .unwrap();
    let retry =
        create_with_authorization(&store, &repository, parent, "Session task", authorization)
            .await
            .unwrap();
    assert_eq!(retry, first);
    assert_eq!(store.issue_projection_bytes().await.unwrap(), issues_before);

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT session_id, canonical_path, entity_kind
             FROM coordination_parent_reauthoring_entities WHERE workspace_id = ?",
            vec![turso::Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), session.session_id().as_str());
    assert_eq!(row.get::<String>(1).unwrap(), first.path);
    assert_eq!(row.get::<String>(2).unwrap(), "task");
    assert!(rows.next().await.unwrap().is_none());
    let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    store.rebuild_projections().await.unwrap();
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        before
    );
    assert_eq!(store.issue_projection_bytes().await.unwrap(), issues_before);

    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-creation-restart-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (persistent, workspace, project, persistent_repository) =
        lifecycle_store_isolated(&database_path).await;
    complete_project(&persistent, &workspace, &project, &persistent_repository).await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &persistent,
        workspace.clone(),
        &persistent_repository,
        &parent.to_string(),
        0,
        "durable task",
    )
    .await;
    persistent.open_parent_reauthoring(open).await.unwrap();
    let (action, context) =
        checkout_reauthoring_author(&persistent, &workspace, &project, &persistent_repository)
            .await;
    let authorization = resolve_reauthoring_create_authorization(
        &persistent,
        &workspace,
        &persistent_repository,
        &action,
        &context,
        &parent,
    )
    .await
    .unwrap();
    create_with_authorization(
        &persistent,
        &persistent_repository,
        parent,
        "Durable session task",
        authorization,
    )
    .await
    .unwrap();
    let persisted =
        parent_reauthoring_storage::projection_bytes_from_database(&persistent.database)
            .await
            .unwrap();
    drop(persistent);
    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("session-created entity restart");
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        persisted
    );
    reopened.rebuild_projections().await.unwrap();
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        persisted
    );
    let connection = reopened.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_parent_reauthoring_entities SET session_id = ?",
            vec![turso::Value::Text(uuid::Uuid::now_v7().to_string())],
        )
        .await
        .unwrap();
    let corrupt = parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
        .await
        .unwrap();
    drop(connection);
    drop(reopened);
    let error = CoordinationStore::open_isolated(&database_path)
        .await
        .expect_err("cross-session creation provenance must fail startup");
    assert!(error.to_string().contains("reauthoring"), "{error}");
    let direct = turso::Builder::new_local(&database_path.to_string_lossy())
        .build()
        .await
        .unwrap();
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&direct)
            .await
            .unwrap(),
        corrupt
    );
    drop(persistent_repository);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn blocked_reauthoring_creation_provenance_survives_restart_and_rebuild() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-blocked-creation-restart-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (store, workspace, project, repository) = lifecycle_store_isolated(&database_path).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "durable blocked task",
    )
    .await;
    let session = store.open_parent_reauthoring(open).await.unwrap();
    let (action, context) =
        checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
    let authorization = resolve_reauthoring_create_authorization(
        &store,
        &workspace,
        &repository,
        &action,
        &context,
        &parent,
    )
    .await
    .unwrap();
    let created = create_with_authorization(
        &store,
        &repository,
        parent.clone(),
        "Blocked session task",
        authorization,
    )
    .await
    .unwrap();
    let (blocked, _) = store
        .transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Blocked,
        )
        .await
        .unwrap();
    assert_eq!(blocked.state, StoredAssignmentState::Blocked);
    assert!(matches!(
        resolve_reauthoring_create_authorization(
            &store,
            &workspace,
            &repository,
            &action,
            &context,
            &parent,
        )
        .await,
        Err(LifecycleError::AuthorizationDenied(_))
    ));

    let expected_provenance = created_entity_provenance(&store.database).await;
    assert_eq!(expected_provenance.len(), 1);
    assert_eq!(expected_provenance[0].0, workspace.to_string());
    assert_eq!(expected_provenance[0].1, session.session_id().as_str());
    assert!(!expected_provenance[0].2.is_empty());
    assert_eq!(expected_provenance[0].3, created.path);
    assert_eq!(expected_provenance[0].4, "task");
    let expected_projection =
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();

    drop(store);
    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("blocked author provenance must pass file-backed startup");
    assert_eq!(
        created_entity_provenance(&reopened.database).await,
        expected_provenance
    );
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        expected_projection
    );
    reopened
        .rebuild_projections()
        .await
        .expect("blocked author provenance must pass full rebuild");
    assert_eq!(
        created_entity_provenance(&reopened.database).await,
        expected_provenance
    );
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        expected_projection
    );

    drop(reopened);
    drop(repository);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn inactive_author_states_reject_creation_provenance_without_mutation() {
    for state in ["pending", "completed", "accepted", "returned"] {
        let root = std::env::temp_dir().join(format!(
            "surgeist-parent-invalid-creation-author-{state}-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let database_path = root.join("coordination.db");
        let (store, workspace, project, repository) =
            lifecycle_store_isolated(&database_path).await;
        complete_project(&store, &workspace, &project, &repository).await;
        let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
        let open = command(
            &store,
            workspace.clone(),
            &repository,
            &parent.to_string(),
            0,
            state,
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        let (action, context) =
            checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
        let authorization = resolve_reauthoring_create_authorization(
            &store,
            &workspace,
            &repository,
            &action,
            &context,
            &parent,
        )
        .await
        .unwrap();
        create_with_authorization(
            &store,
            &repository,
            parent,
            "Invalid author state provenance",
            authorization,
        )
        .await
        .unwrap();
        let connection = store.database.connect().unwrap();
        connection
            .sql_execute(
                "UPDATE coordination_action_projection SET state = ? WHERE action_id = ?",
                vec![
                    turso::Value::Text(state.to_owned()),
                    turso::Value::Text(action.action_id),
                ],
            )
            .await
            .unwrap();
        drop(connection);
        let before_projection =
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap();
        let before_provenance = created_entity_provenance(&store.database).await;

        let error = store
            .rebuild_projections()
            .await
            .expect_err("inactive author state must fail full rebuild");
        assert!(
            error.to_string().contains("reauthoring"),
            "{state}: {error}"
        );
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap(),
            before_projection,
            "{state} rebuild failure mutated parent reauthoring projection"
        );
        assert_eq!(
            created_entity_provenance(&store.database).await,
            before_provenance,
            "{state} rebuild failure mutated creation provenance"
        );

        drop(store);
        let error = CoordinationStore::open_isolated(&database_path)
            .await
            .expect_err("inactive author state must fail file-backed startup");
        assert!(
            error.to_string().contains("reauthoring"),
            "{state}: {error}"
        );
        let direct = turso::Builder::new_local(&database_path.to_string_lossy())
            .build()
            .await
            .unwrap();
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&direct)
                .await
                .unwrap(),
            before_projection,
            "{state} startup failure mutated parent reauthoring projection"
        );
        assert_eq!(
            created_entity_provenance(&direct).await,
            before_provenance,
            "{state} startup failure mutated creation provenance"
        );

        drop(direct);
        drop(repository);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn reauthoring_create_interruption_never_splits_entity_and_session_projection() {
    let (store, workspace, project, repository) = lifecycle_store().await;
    complete_project(&store, &workspace, &project, &repository).await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "one task",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    let (action, context) =
        checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
    let authorization = resolve_reauthoring_create_authorization(
        &store,
        &workspace,
        &repository,
        &action,
        &context,
        &parent,
    )
    .await
    .unwrap();
    let connection = store.database.connect().unwrap();
    let mut before = Vec::new();
    for table in [
        "coordination_parent_reauthoring_entities",
        "coordination_create_receipts",
    ] {
        let mut rows = connection
            .sql_query(
                &format!("SELECT COUNT(*) FROM {table}"),
                Vec::<turso::Value>::new(),
            )
            .await
            .unwrap();
        before.push(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap());
    }
    let attempt = with_interruption(
        MutationClassification::CreateHierarchy,
        InterruptionPoint::BeforeCommit,
        create_with_authorization(
            &store,
            &repository,
            parent,
            "Interrupted task",
            authorization,
        ),
    )
    .await;
    assert!(attempt.is_err());
    let connection = store.database.connect().unwrap();
    for (index, table) in [
        "coordination_parent_reauthoring_entities",
        "coordination_create_receipts",
    ]
    .into_iter()
    .enumerate()
    {
        let mut rows = connection
            .sql_query(
                &format!("SELECT COUNT(*) FROM {table}"),
                Vec::<turso::Value>::new(),
            )
            .await
            .unwrap();
        assert_eq!(
            rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
            before[index]
        );
    }
}

#[tokio::test]
async fn reauthoring_creation_replay_rejects_cross_session_workspace_path_kind_and_sequence_drift()
{
    for corruption in ["session", "workspace", "path", "kind", "sequence", "entity"] {
        let (store, workspace, project, repository) = completed_fixture().await;
        let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
        let open = command(
            &store,
            workspace.clone(),
            &repository,
            &parent.to_string(),
            0,
            corruption,
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        let (action, context) =
            checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
        let authorization = resolve_reauthoring_create_authorization(
            &store,
            &workspace,
            &repository,
            &action,
            &context,
            &parent,
        )
        .await
        .unwrap();
        create_with_authorization(
            &store,
            &repository,
            parent,
            "Corruption target",
            authorization,
        )
        .await
        .unwrap();
        let connection = store.database.connect().unwrap();
        let (column, value) = match corruption {
            "session" => (
                "session_id",
                turso::Value::Text(uuid::Uuid::now_v7().to_string()),
            ),
            "workspace" => (
                "workspace_id",
                turso::Value::Text(uuid::Uuid::now_v7().to_string()),
            ),
            "path" => (
                "canonical_path",
                turso::Value::Text("P02/I01/S01/C01/T99".into()),
            ),
            "kind" => ("entity_kind", turso::Value::Text("cycle".into())),
            "sequence" => ("creation_sequence", turso::Value::Integer(9_999)),
            "entity" => (
                "entity_id",
                turso::Value::Text(uuid::Uuid::now_v7().to_string()),
            ),
            _ => unreachable!(),
        };
        connection
            .sql_execute(
                format!("UPDATE coordination_parent_reauthoring_entities SET {column} = ?"),
                vec![value],
            )
            .await
            .unwrap();
        let corrupted = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();
        let error = store
            .rebuild_projections()
            .await
            .expect_err("corrupt session entity provenance must fail closed");
        assert!(
            error.to_string().contains("reauthoring"),
            "unexpected {corruption} error: {error}"
        );
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap(),
            corrupted,
            "{corruption} failure mutated projection state"
        );
    }
}
