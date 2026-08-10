use crate::coordination::{
    lifecycle::{LifecycleError, StoredAssignmentState},
    parent_reauthoring_storage,
    parent_reauthoring_tests::{
        checkout_reauthoring_author, create_with_authorization,
        opening::{command, completed_fixture},
        resolve_reauthoring_create_authorization,
    },
    path::HierarchyPath,
    role::{LifecycleStageInput, SubmissionOutcome},
    role_tests::lifecycle_store_isolated,
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

async fn returned_fixture() -> (
    crate::coordination::store::CoordinationStore,
    crate::coordination::domain::WorkspaceId,
    HierarchyPath,
    crate::coordination::role_tests::PolicyRepository,
    crate::coordination::lifecycle::ActionRecord,
    crate::coordination::domain::ContextDigest,
    String,
) {
    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "return this unpublished extension",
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
    create_with_authorization(
        &store,
        &repository,
        parent,
        "Retired session task",
        authorization,
    )
    .await
    .unwrap();
    (
        store,
        workspace,
        project,
        repository,
        action,
        context,
        session.session_id().as_str().to_owned(),
    )
}

#[tokio::test]
async fn author_return_restores_exact_stage_and_releases_only_session_assignment() {
    let (store, workspace, project, _repository, action, context, session_id) =
        returned_fixture().await;
    let issues_before = store.issue_projection_bytes().await.unwrap();
    let (blocked, _) = store
        .transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Blocked,
        )
        .await
        .expect("block reauthoring author");
    assert_eq!(blocked.state, StoredAssignmentState::Blocked);

    let (returned, _) = store
        .transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
        )
        .await
        .expect("return reauthoring author");

    assert_eq!(returned.state, StoredAssignmentState::Returned);
    assert_eq!(
        store
            .lifecycle_status(&workspace, &project)
            .await
            .unwrap()
            .scope
            .unwrap()
            .lifecycle_stage,
        LifecycleStageInput::Complete
    );
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT session.state, action.state, assignment.state,
                    entity.archived, role.command_kind
             FROM coordination_parent_reauthoring_projection session
             JOIN coordination_action_projection action
               ON action.action_id = session.author_action_id
             JOIN coordination_assignments assignment
               ON assignment.assignment_id = action.assignment_id
             JOIN coordination_parent_reauthoring_entities origin
               ON origin.workspace_id = session.workspace_id
              AND origin.session_id = session.session_id
             JOIN coordination_entity_projection entity
               ON entity.entity_id = origin.entity_id
             JOIN coordination_role_events role
               ON role.workspace_id = session.workspace_id
              AND role.workspace_sequence = session.last_sequence
             WHERE session.workspace_id = ? AND session.session_id = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(session_id),
            ],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), "returned");
    assert_eq!(row.get::<String>(1).unwrap(), "returned");
    assert_eq!(row.get::<String>(2).unwrap(), "returned");
    assert_eq!(row.get::<i64>(3).unwrap(), 1);
    assert_eq!(row.get::<String>(4).unwrap(), "parent_reauthoring_returned");
    assert!(rows.next().await.unwrap().is_none());
    assert_eq!(store.issue_projection_bytes().await.unwrap(), issues_before);
}

#[tokio::test]
async fn return_archives_session_entities_without_reusing_paths_or_codes() {
    let (store, workspace, project, repository, action, context, first_session_id) =
        returned_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let stale_authorization = resolve_reauthoring_create_authorization(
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
    let mut rows = connection
        .sql_query(
            "SELECT origin.entity_id, origin.canonical_path
             FROM coordination_parent_reauthoring_entities origin
             WHERE origin.workspace_id = ? AND origin.session_id = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(first_session_id.clone()),
            ],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    let retired_id = row.get::<String>(0).unwrap();
    let retired_path = row.get::<String>(1).unwrap();
    assert!(rows.next().await.unwrap().is_none());
    drop(connection);

    store
        .transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
        )
        .await
        .unwrap();
    assert!(
        create_with_authorization(
            &store,
            &repository,
            parent.clone(),
            "Retired authority must not execute",
            stale_authorization,
        )
        .await
        .is_err()
    );

    let next = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        1,
        "fresh generation after retirement",
    )
    .await;
    let second = store.open_parent_reauthoring(next).await.unwrap();
    assert_eq!(second.generation().get(), 2);
    assert_ne!(second.session_id().as_str(), first_session_id);
    let second_action = store.next_action(&workspace, &project).await.unwrap();
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT author_action_id FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND session_id = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(second.session_id().as_str().to_owned()),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap(),
        second_action.action_id
    );
    assert!(rows.next().await.unwrap().is_none());
    drop(connection);
    let second_context = crate::coordination::role_tests::checkout_lifecycle_action_with_git(
        &store,
        &repository,
        second_action.clone(),
        101,
    )
    .await;
    assert_ne!(second_action.action_id, action.action_id);
    let authorization = resolve_reauthoring_create_authorization(
        &store,
        &workspace,
        &repository,
        &second_action,
        &second_context,
        &parent,
    )
    .await
    .unwrap();
    let created = create_with_authorization(
        &store,
        &repository,
        parent,
        "Retired session task",
        authorization,
    )
    .await
    .unwrap();
    assert_ne!(created.path, retired_path);

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND archived = 0",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(created.path),
            ],
        )
        .await
        .unwrap();
    let fresh_id = rows
        .next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap();
    assert_ne!(fresh_id, retired_id);
    assert!(rows.next().await.unwrap().is_none());
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, archived FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ?",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(retired_path),
            ],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), retired_id);
    assert_eq!(row.get::<i64>(1).unwrap(), 1);
    assert!(rows.next().await.unwrap().is_none());
}

#[tokio::test]
async fn reauthoring_submit_rejects_completed_and_accepted_without_a_candidate() {
    for outcome in [SubmissionOutcome::Completed, SubmissionOutcome::Accepted] {
        let (store, workspace, project, repository) = completed_fixture().await;
        let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
        let open = command(
            &store,
            workspace.clone(),
            &repository,
            &parent.to_string(),
            0,
            "candidate is still missing",
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        let (action, context) =
            checkout_reauthoring_author(&store, &workspace, &project, &repository).await;
        let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT COUNT(*) FROM coordination_role_events",
                Vec::<turso::Value>::new(),
            )
            .await
            .unwrap();
        let events_before = rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap();
        drop(connection);

        assert!(matches!(
            store
                .transition_assignment(
                    &workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    outcome,
                )
                .await,
            Err(LifecycleError::InvalidParentReauthoringCandidate(_))
        ));
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap(),
            before
        );
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT COUNT(*) FROM coordination_role_events",
                Vec::<turso::Value>::new(),
            )
            .await
            .unwrap();
        assert_eq!(
            rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
            events_before
        );
    }
}

#[tokio::test]
async fn return_rejects_pending_completed_candidate_review_and_foreign_actions() {
    for state in [
        "pending",
        "completed",
        "accepted",
        "candidate_review",
        "wrong_stage",
    ] {
        let (store, workspace, _project, _repository, action, context, _session_id) =
            returned_fixture().await;
        let connection = store.database.connect().unwrap();
        match state {
            "candidate_review" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_parent_reauthoring_projection
                         SET state = 'candidate_review'",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .unwrap();
            }
            "wrong_stage" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_action_projection SET lifecycle_stage = 'implementation'
                         WHERE action_id = ?",
                        vec![turso::Value::Text(action.action_id.clone())],
                    )
                    .await
                    .unwrap();
            }
            state => {
                connection
                    .sql_execute(
                        "UPDATE coordination_action_projection SET state = ? WHERE action_id = ?",
                        vec![
                            turso::Value::Text(state.to_owned()),
                            turso::Value::Text(action.action_id.clone()),
                        ],
                    )
                    .await
                    .unwrap();
            }
        }
        drop(connection);
        let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();
        assert!(
            store
                .transition_assignment(
                    &workspace,
                    &action.target_path,
                    action.generation,
                    &context,
                    SubmissionOutcome::Returned,
                )
                .await
                .is_err(),
            "{state} return must reject"
        );
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&store.database)
                .await
                .unwrap(),
            before,
            "{state} return changed parent session state"
        );
    }

    let (store, workspace, _project, _repository, action, context, _session_id) =
        returned_fixture().await;
    let foreign = crate::coordination::domain::WorkspaceId::generate();
    let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    assert!(
        store
            .transition_assignment(
                &foreign,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Returned,
            )
            .await
            .is_err()
    );
    assert_ne!(foreign, workspace);
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        before
    );
}

#[tokio::test]
async fn returned_parent_can_open_next_generation_with_immutable_prior_history() {
    let (store, workspace, _project, repository, action, context, first_session_id) =
        returned_fixture().await;
    store
        .transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
        )
        .await
        .unwrap();

    let next = command(
        &store,
        workspace.clone(),
        &repository,
        "P02/I01/S01/C01",
        1,
        "open a fresh generation",
    )
    .await;
    let second = store.open_parent_reauthoring(next).await.unwrap();
    assert_eq!(second.generation().get(), 2);
    assert_ne!(second.session_id().as_str(), first_session_id);

    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(DISTINCT session_id)
             FROM coordination_parent_reauthoring_receipts
             WHERE workspace_id = ?",
            vec![turso::Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        2
    );
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_parent_reauthoring_entities origin
             JOIN coordination_entity_projection entity ON entity.entity_id = origin.entity_id
             WHERE origin.workspace_id = ? AND origin.session_id = ? AND entity.archived = 1",
            vec![
                turso::Value::Text(workspace.to_string()),
                turso::Value::Text(first_session_id),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );
    drop(rows);
    drop(connection);
    let expected = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    store
        .rebuild_projections()
        .await
        .expect("later generation rebuild");
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        expected
    );
}

#[tokio::test]
async fn return_interruption_lost_ack_restart_and_rebuild_are_deterministic() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-return-restart-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (store, workspace, project, repository) = lifecycle_store_isolated(&database_path).await;
    super::opening::complete_project(&store, &workspace, &project, &repository).await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "durable return",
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
        "Durable returned task",
        authorization,
    )
    .await
    .unwrap();
    let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    let before_commit = with_interruption(
        MutationClassification::LifecycleParentReauthoringReturned,
        InterruptionPoint::BeforeCommit,
        store.transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
        ),
    )
    .await;
    assert!(before_commit.is_err());
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap(),
        before
    );

    let lost_ack = with_interruption(
        MutationClassification::LifecycleParentReauthoringReturned,
        InterruptionPoint::AfterCommitBeforeAcknowledge,
        store.transition_assignment(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
            SubmissionOutcome::Returned,
        ),
    )
    .await;
    assert!(lost_ack.is_err());
    let retry = store
        .retry_parent_reauthoring_return(
            &workspace,
            &action.target_path,
            action.generation,
            &context,
        )
        .await
        .unwrap()
        .expect("exact return retry");
    assert_eq!(retry.0.state, StoredAssignmentState::Returned);
    let expected = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
        .await
        .unwrap();
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_role_events
             WHERE command_kind = 'parent_reauthoring_returned'",
            Vec::<turso::Value>::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );
    drop(connection);
    drop(store);

    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .expect("returned session restart");
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        expected
    );
    reopened
        .rebuild_projections()
        .await
        .expect("returned rebuild");
    assert_eq!(
        parent_reauthoring_storage::projection_bytes_from_database(&reopened.database)
            .await
            .unwrap(),
        expected
    );
    drop(reopened);
    drop(repository);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn return_replay_rejects_stage_action_entity_session_and_receipt_corruption() {
    for corruption in ["session", "action", "entity", "stage", "entity_set"] {
        let root = std::env::temp_dir().join(format!(
            "surgeist-parent-return-corrupt-{corruption}-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let database_path = root.join("coordination.db");
        let (store, workspace, project, repository) =
            lifecycle_store_isolated(&database_path).await;
        super::opening::complete_project(&store, &workspace, &project, &repository).await;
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
            "Corrupt returned task",
            authorization,
        )
        .await
        .unwrap();
        store
            .transition_assignment(
                &workspace,
                &action.target_path,
                action.generation,
                &context,
                SubmissionOutcome::Returned,
            )
            .await
            .unwrap();
        let connection = store.database.connect().unwrap();
        match corruption {
            "session" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_parent_reauthoring_projection
                         SET last_sequence = opened_sequence",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .unwrap();
            }
            "action" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_action_projection SET state = 'completed'
                         WHERE lifecycle_stage = 'reauthoring'",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .unwrap();
            }
            "entity" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_entity_projection SET archived = 0
                         WHERE entity_id IN (
                           SELECT entity_id FROM coordination_parent_reauthoring_entities
                         )",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .unwrap();
            }
            "stage" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_lifecycle_decisions SET to_stage = 'implementation'
                         WHERE from_stage = 'reauthoring'",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .unwrap();
            }
            "entity_set" => {
                let mut rows = connection
                    .sql_query(
                        "SELECT sequence, payload_json FROM coordination_role_events
                         WHERE command_kind = 'parent_reauthoring_returned'",
                        Vec::<turso::Value>::new(),
                    )
                    .await
                    .unwrap();
                let row = rows.next().await.unwrap().unwrap();
                let sequence = row.get::<i64>(0).unwrap();
                let mut payload =
                    serde_json::from_str::<serde_json::Value>(&row.get::<String>(1).unwrap())
                        .unwrap();
                payload["returning"]["created_entities"] = serde_json::json!([]);
                connection
                    .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update;")
                    .await
                    .unwrap();
                connection
                    .sql_execute(
                        "UPDATE coordination_role_events SET payload_json = ? WHERE sequence = ?",
                        vec![
                            turso::Value::Text(serde_json::to_string(&payload).unwrap()),
                            turso::Value::Integer(sequence),
                        ],
                    )
                    .await
                    .unwrap();
                connection
                    .sql_execute_batch(
                        "CREATE TRIGGER coordination_role_events_no_update
                         BEFORE UPDATE ON coordination_role_events
                         BEGIN
                             SELECT RAISE(ABORT, 'coordination role events are append-only');
                         END;",
                    )
                    .await
                    .unwrap();
            }
            _ => unreachable!(),
        }
        let before = parent_reauthoring_storage::projection_bytes_from_database(&store.database)
            .await
            .unwrap();
        drop(connection);
        drop(store);
        let error = CoordinationStore::open_isolated(&database_path)
            .await
            .expect_err("returned corruption must fail startup");
        assert!(
            error.to_string().contains("reauthoring"),
            "{corruption}: {error}"
        );
        let direct = turso::Builder::new_local(&database_path.to_string_lossy())
            .build()
            .await
            .unwrap();
        assert_eq!(
            parent_reauthoring_storage::projection_bytes_from_database(&direct)
                .await
                .unwrap(),
            before,
            "{corruption} startup failure mutated projections"
        );
        drop(direct);
        drop(repository);
        let _ = std::fs::remove_dir_all(root);
    }
}
