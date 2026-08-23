use super::support::*;
use super::*;

#[tokio::test]
async fn parentless_p01_p02_retry_and_changed_intent_are_atomic() {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("canonical parentless create");
    let service = provenance_bound_test_service().await;

    let first = create_hierarchy_item(&service, &repository, None, "First", 0, None)
        .await
        .expect("P01 create");
    assert_eq!(
        serde_json::to_value(&first).expect("P01 result"),
        serde_json::json!({
            "kind": "project",
            "path": "P01",
            "workspace_cursor": 1,
            "actor_workspace": first.actor_workspace,
            "target_workspace": first.actor_workspace,
        })
    );

    let second = create_hierarchy_item(&service, &repository, None, "Second", 1, None)
        .await
        .expect("P02 create");
    assert_eq!(second.kind, CoordinatorCreateKind::Project);
    assert_eq!(second.path, "P02");
    assert_eq!(second.workspace_cursor, 2);
    assert_eq!(second.actor_workspace, first.actor_workspace);
    assert_eq!(second.target_workspace, first.target_workspace);

    let retry = create_hierarchy_item(&service, &repository, None, "First", 0, None)
        .await
        .expect("exact P01 retry after assignment advance");
    assert_eq!(
        serde_json::to_vec(&retry).expect("retry bytes"),
        serde_json::to_vec(&first).expect("original bytes")
    );

    let changed = create_hierarchy_item(&service, &repository, None, "Changed", 0, None)
        .await
        .expect_err("changed stale intent");
    let changed = tool_failure_json(changed);
    assert_eq!(changed["code"], "stale_generation");
    assert_eq!(changed["retryable"], true);
    assert_eq!(changed["expected_generation"], 0);
    assert_eq!(changed["observed_generation"], 2);
    assert_eq!(changed["actor_workspace"], first.actor_workspace.as_str());
    assert_eq!(changed["target_workspace"], first.target_workspace.as_str());

    let connection = service.store.database.connect().expect("state connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_workspace_runtime),
                (SELECT COUNT(*) FROM coordination_events),
                (SELECT COUNT(*) FROM coordination_create_receipts),
                (SELECT COUNT(*) FROM coordination_allocation_history)",
            Vec::<Value>::new(),
        )
        .await
        .expect("creation state query");
    let row = rows
        .next()
        .await
        .expect("creation state row")
        .expect("creation state");
    assert_eq!(
        (0..4)
            .map(|index| row.get::<i64>(index).expect("creation count"))
            .collect::<Vec<_>>(),
        [1, 2, 2, 2]
    );
}

async fn append_role_event_payload(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    command_kind: &str,
    subject: &HierarchyPath,
    payload: serde_json::Value,
) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COALESCE(MAX(sequence), 0) + 1
                 FROM coordination_role_events),
                (SELECT COALESCE(MAX(workspace_sequence), 0) + 1
                 FROM coordination_role_events WHERE workspace_id = ?)",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("next role event sequence query");
    let row = rows
        .next()
        .await
        .expect("next role event sequence row")
        .expect("next role event sequences");
    let sequence = row.get::<i64>(0).expect("next role event sequence");
    let workspace_sequence = row.get::<i64>(1).expect("next workspace role sequence");
    let payload_json = serde_json::to_string(&payload).expect("role payload JSON");
    let command_digest = super::super::super::sha256::digest_hex(payload_json.as_bytes());
    let allocation =
        crate::coordination::lifecycle::current_historical_allocation_authority_for_test(
            &connection,
            workspace_id,
            u64::try_from(sequence).expect("role event sequence domain"),
        )
        .await
        .expect("historical allocation authority");
    connection
        .sql_execute(
            "INSERT INTO coordination_role_events (
                sequence, event_id, workspace_sequence, workspace_id,
                historical_allocation_cursor, historical_allocation_source,
                historical_allocation_event_sequence, command_digest, command_kind,
                subject_path, command_json, payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Integer(sequence),
                Value::Text(uuid::Uuid::now_v7().to_string()),
                Value::Integer(workspace_sequence),
                Value::Text(workspace_id.to_string()),
                Value::Integer(allocation.cursor().as_sql()),
                Value::Text(allocation.source().to_owned()),
                Value::Integer(
                    i64::try_from(allocation.event_sequence())
                        .expect("allocation event sequence domain"),
                ),
                Value::Text(command_digest),
                Value::Text(command_kind.to_owned()),
                Value::Text(subject.to_string()),
                Value::Text(payload_json.clone()),
                Value::Text(payload_json),
            ],
        )
        .await
        .expect("append role event payload");
}

async fn action_projection_count(store: &CoordinationStore) -> u64 {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_action_projection",
            Vec::<Value>::new(),
        )
        .await
        .expect("action projection count query");
    u64::try_from(
        rows.next()
            .await
            .expect("action projection count row")
            .expect("action projection count")
            .get::<i64>(0)
            .expect("action projection count value"),
    )
    .expect("nonnegative action projection count")
}

async fn imported_path_and_allocation_counts(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> (u64, u64) {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_entity_projection
                 WHERE workspace_id = ? AND canonical_path = ?),
                (SELECT COUNT(*) FROM coordination_allocation_history
                 WHERE workspace_id = ? AND canonical_path = ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await
        .expect("imported durability query");
    let row = rows
        .next()
        .await
        .expect("imported durability row")
        .expect("imported durability counts");
    (
        u64::try_from(row.get::<i64>(0).expect("entity count")).expect("nonnegative entity count"),
        u64::try_from(row.get::<i64>(1).expect("allocation count"))
            .expect("nonnegative allocation count"),
    )
}

#[tokio::test]
async fn child_kind_contiguous_allocation_and_authorization_errors_are_exact() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let (_assignment, creation) =
        authoring_context_for(&service, &repository, &workspace_id, &project).await;
    let authorization = creation.authorization;
    let cursor = creation.expected_workspace_cursor;

    let missing = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Missing Authorization",
        cursor,
        None,
    )
    .await
    .expect_err("child authorization is required");
    let missing = tool_failure_json(missing);
    assert_eq!(missing["code"], "invalid_input");
    assert_eq!(missing["path"], "P02");
    assert_eq!(missing["actor_workspace"], caller.workspace_key());

    let forbidden = create_hierarchy_item(
        &service,
        &repository,
        None,
        "Forbidden Authorization",
        cursor,
        Some(authorization.clone()),
    )
    .await
    .expect_err("parentless authorization is forbidden");
    let forbidden = tool_failure_json(forbidden);
    assert_eq!(forbidden["code"], "invalid_input");
    assert!(forbidden.get("path").is_none());
    assert_eq!(forbidden["actor_workspace"], caller.workspace_key());

    let malformed = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Malformed Authorization",
        cursor,
        Some(CoordinatorCreateReference {
            session_id: authorization.session_id.clone(),
            project_path: "P2".into(),
            generation: authorization.generation,
            context_digest: authorization.context_digest.clone(),
        }),
    )
    .await
    .expect_err("malformed authorization");
    assert_eq!(tool_failure_json(malformed)["code"], "invalid_input");

    let denied = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Denied Authorization",
        cursor,
        Some(CoordinatorCreateReference {
            session_id: authorization.session_id.clone(),
            project_path: authorization.project_path.clone(),
            generation: authorization.generation,
            context_digest:
                "sha256:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff".into(),
        }),
    )
    .await
    .expect_err("well-formed unauthorized reference");
    assert_eq!(tool_failure_json(denied)["code"], "authorization_denied");

    let stale = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Stale Cursor",
        cursor - 1,
        Some(authorization.clone()),
    )
    .await
    .expect_err("stale target cursor");
    let stale = tool_failure_json(stale);
    assert_eq!(stale["code"], "stale_generation");
    assert_eq!(stale["expected_generation"], cursor - 1);
    assert_eq!(stale["observed_generation"], cursor);
    assert_eq!(stale["actor_workspace"], caller.workspace_key());
    assert_eq!(stale["target_workspace"], caller.workspace_key());

    let unknown_parent = create_hierarchy_item(
        &service,
        &repository,
        Some("P02/I99"),
        "Unknown Parent",
        cursor,
        Some(authorization.clone()),
    )
    .await
    .expect_err("unknown in-scope parent");
    let unknown_parent = tool_failure_json(unknown_parent);
    assert_eq!(unknown_parent["code"], "coordination_rejected");
    assert_eq!(unknown_parent["retryable"], false);
    assert_eq!(unknown_parent["path"], "P02/I99");
    assert_eq!(unknown_parent["actor_workspace"], caller.workspace_key());

    let initiative = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Second Initiative",
        cursor,
        Some(authorization.clone()),
    )
    .await
    .expect("I02 allocation");
    assert_eq!(initiative.kind, CoordinatorCreateKind::Initiative);
    assert_eq!(initiative.path, "P02/I02");

    let next_initiative = create_hierarchy_item(
        &service,
        &repository,
        Some("P02"),
        "Third Initiative",
        cursor + 1,
        Some(authorization.clone()),
    )
    .await
    .expect("I03 allocation");
    assert_eq!(next_initiative.path, "P02/I03");

    let sequence = create_hierarchy_item(
        &service,
        &repository,
        Some("P02/I02"),
        "First Sequence",
        cursor + 2,
        Some(authorization.clone()),
    )
    .await
    .expect("S01 allocation");
    assert_eq!(sequence.kind, CoordinatorCreateKind::Sequence);
    assert_eq!(sequence.path, "P02/I02/S01");

    let ordinary_cycle = create_hierarchy_item(
        &service,
        &repository,
        Some("P02/I02/S01"),
        "First Cycle",
        cursor + 3,
        Some(authorization.clone()),
    )
    .await
    .expect_err("ordinary create cannot allocate a sequence child");
    assert_eq!(tool_failure_json(ordinary_cycle)["code"], "invalid_input");
}

#[tokio::test]
async fn rollback_code_and_cursor_exhaustion_have_no_effect() {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("creation failure atomicity");
    let service = provenance_bound_test_service().await;
    let first = create_hierarchy_item(&service, &repository, None, "First", 0, None)
        .await
        .expect("P01 create");
    let before = service
        .store
        .snapshot()
        .await
        .expect("projection before failure")
        .canonical_bytes()
        .expect("projection bytes");
    let events_before = service.store.event_count().await.expect("event count");

    service
        .store
        .execute_test_sql(
            "CREATE TRIGGER fail_create_receipt
             BEFORE INSERT ON coordination_create_receipts
             BEGIN
                 SELECT RAISE(ABORT, 'forced create receipt failure');
             END;",
        )
        .await
        .expect("failure trigger");
    let rollback = create_hierarchy_item(&service, &repository, None, "Second", 1, None)
        .await
        .expect_err("forced receipt rollback");
    assert_eq!(tool_failure_json(rollback)["code"], "backend_error");
    assert_eq!(
        service
            .store
            .event_count()
            .await
            .expect("events after failure"),
        events_before
    );
    assert_eq!(
        service
            .store
            .snapshot()
            .await
            .expect("projection after failure")
            .canonical_bytes()
            .expect("projection bytes"),
        before
    );
    service
        .store
        .execute_test_sql("DROP TRIGGER fail_create_receipt;")
        .await
        .expect("drop failure trigger");
    let second = create_hierarchy_item(&service, &repository, None, "Second", 1, None)
        .await
        .expect("retry after rollback");
    assert_eq!(second.path, "P02");

    service
        .store
        .execute_test_sql(
            "DROP TRIGGER coordination_allocation_history_no_update;
             UPDATE coordination_allocation_history
             SET numeric_code = 4294967295,
                 canonical_path = 'P4294967295'
             WHERE canonical_path = 'P02';",
        )
        .await
        .expect("seed code exhaustion");
    let code_projection_before = service
        .store
        .snapshot()
        .await
        .expect("projection before code exhaustion")
        .canonical_bytes()
        .expect("projection bytes before code exhaustion");
    let code_events_before = service.store.event_count().await.expect("event count");
    let code_status_before = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("public status before code exhaustion")
        .content[0]
        .as_text()
        .expect("public status text before code exhaustion")
        .text
        .clone();
    assert!(code_status_before.contains("allocation_cursor=2"));
    let code_exhausted = create_hierarchy_item(&service, &repository, None, "Exhausted", 2, None)
        .await
        .expect_err("project code exhaustion");
    let code_exhausted = tool_failure_json(code_exhausted);
    assert_eq!(
        code_exhausted
            .as_object()
            .expect("code exhaustion object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "actor_workspace",
            "code",
            "expected_generation",
            "message",
            "observed_generation",
            "retryable",
            "target_workspace",
        ])
    );
    assert_eq!(code_exhausted["code"], "code_exhausted");
    assert_eq!(code_exhausted["retryable"], false);
    assert!(
        code_exhausted["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(code_exhausted.get("path").is_none());
    assert_eq!(code_exhausted["expected_generation"], 2);
    assert_eq!(code_exhausted["observed_generation"], 2);
    assert_eq!(
        code_exhausted["actor_workspace"],
        first.actor_workspace.as_str()
    );
    assert_eq!(
        code_exhausted["target_workspace"],
        first.target_workspace.as_str()
    );
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        code_events_before,
        "code exhaustion appended an event"
    );
    assert_eq!(
        service
            .store
            .snapshot()
            .await
            .expect("projection after code exhaustion")
            .canonical_bytes()
            .expect("projection bytes after code exhaustion"),
        code_projection_before,
        "code exhaustion changed the projection"
    );
    let code_status_after = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("public status after code exhaustion")
        .content[0]
        .as_text()
        .expect("public status text after code exhaustion")
        .text
        .clone();
    assert_eq!(
        code_status_after, code_status_before,
        "code exhaustion changed public state or cursor"
    );

    service
        .store
        .execute_test_sql(&format!(
            "UPDATE coordination_workspace_cursor
             SET cursor = {}
             WHERE cursor = 2;",
            WorkspaceAllocationCursor::MAX
        ))
        .await
        .expect("seed cursor exhaustion");
    let cursor_projection_before = service
        .store
        .snapshot()
        .await
        .expect("projection before cursor exhaustion")
        .canonical_bytes()
        .expect("projection bytes before cursor exhaustion");
    let cursor_events_before = service.store.event_count().await.expect("event count");
    let cursor_status_before = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("public status before cursor exhaustion")
        .content[0]
        .as_text()
        .expect("public status text before cursor exhaustion")
        .text
        .clone();
    assert!(cursor_status_before.contains(&format!(
        "allocation_cursor={}",
        WorkspaceAllocationCursor::MAX
    )));
    let cursor_exhausted = create_hierarchy_item(
        &service,
        &repository,
        None,
        "Cursor Exhausted",
        WorkspaceAllocationCursor::MAX,
        None,
    )
    .await
    .expect_err("cursor exhaustion");
    let cursor_exhausted = tool_failure_json(cursor_exhausted);
    assert_eq!(
        cursor_exhausted
            .as_object()
            .expect("cursor exhaustion object")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "actor_workspace",
            "code",
            "expected_generation",
            "message",
            "observed_generation",
            "retryable",
            "target_workspace",
        ])
    );
    assert_eq!(cursor_exhausted["code"], "cursor_exhausted");
    assert_eq!(cursor_exhausted["retryable"], false);
    assert!(
        cursor_exhausted["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(cursor_exhausted.get("path").is_none());
    assert_eq!(
        cursor_exhausted["expected_generation"],
        WorkspaceAllocationCursor::MAX
    );
    assert_eq!(
        cursor_exhausted["observed_generation"],
        WorkspaceAllocationCursor::MAX
    );
    assert_eq!(
        cursor_exhausted["actor_workspace"],
        first.actor_workspace.as_str()
    );
    assert_eq!(
        cursor_exhausted["target_workspace"],
        first.target_workspace.as_str()
    );
    assert_eq!(
        service.store.event_count().await.expect("event count"),
        cursor_events_before,
        "cursor exhaustion appended an event"
    );
    assert_eq!(
        service
            .store
            .snapshot()
            .await
            .expect("projection after cursor exhaustion")
            .canonical_bytes()
            .expect("projection bytes after cursor exhaustion"),
        cursor_projection_before,
        "cursor exhaustion changed the projection"
    );
    let cursor_status_after = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("public status after cursor exhaustion")
        .content[0]
        .as_text()
        .expect("public status text after cursor exhaustion")
        .text
        .clone();
    assert_eq!(
        cursor_status_after, cursor_status_before,
        "cursor exhaustion changed public state or cursor"
    );
}

#[tokio::test]
async fn request_bounds_and_start_existing_only_are_enforced() {
    assert!(
        serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
            "operation": "allocate",
            "parent": null,
            "title": "Bounded",
            "expected_workspace_cursor": 9_223_372_036_854_775_807_u64,
            "authorization": null
        }))
        .is_ok()
    );
    assert!(
        serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
            "operation": "allocate",
            "parent": null,
            "title": "Unbounded",
            "expected_workspace_cursor": 9_223_372_036_854_775_808_u64,
            "authorization": null
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
            "operation": "allocate",
            "parent": null,
            "title": "Missing Cursor",
            "authorization": null
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<CoordinatorCreateRequest>(serde_json::json!({
            "operation": "allocate",
            "parent": null,
            "title": "Unknown Field",
            "expected_workspace_cursor": 0,
            "authorization": null,
            "path": "P99"
        }))
        .is_err()
    );

    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("start existing only");
    let service = provenance_bound_test_service().await;
    let stale_workspace = create_hierarchy_item(
        &service,
        &repository,
        None,
        "Cannot Skip Bootstrap",
        1,
        None,
    )
    .await
    .expect_err("missing workspace requires bootstrap cursor zero");
    let stale_workspace = tool_failure_json(stale_workspace);
    assert_eq!(stale_workspace["code"], "stale_workspace");
    assert_eq!(stale_workspace["retryable"], true);
    assert!(stale_workspace.get("expected_generation").is_none());
    assert!(stale_workspace.get("observed_generation").is_none());
    assert!(stale_workspace.get("actor_workspace").is_some());
    assert!(stale_workspace.get("target_workspace").is_none());
    let before = service
        .store
        .event_count()
        .await
        .expect("events before start");
    let missing = match service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: "P01".into(),
                execution_workspace: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
    {
        Ok(_) => panic!("start must not create a project"),
        Err(error) => error,
    };
    assert_eq!(missing.into_failure().code, "authorization_denied");
    assert_eq!(
        service
            .store
            .event_count()
            .await
            .expect("events after start"),
        before
    );

    create_hierarchy_item(&service, &repository, None, "Existing Project", 0, None)
        .await
        .expect("create existing project");
    let started = service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: "P01".into(),
                execution_workspace: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("start existing project")
        .0;
    assert_eq!(started.path, "P01");
    assert_eq!(started.operation, "coordinator_start");
}

#[tokio::test]
async fn imported_candidate_start_seeds_only_review_and_replays_stably() {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.write_project_entries(
        "P01-strict-import",
        super::super::super::bootstrap_tests::strict_entries(
            "P01",
            vec![super::super::super::bootstrap_tests::project_entry("P01")],
            Vec::new(),
        ),
    );
    repository.commit_all("strict import candidate");
    let service = provenance_bound_test_service().await;
    let caller = caller_workspace(&repository.canonical_path()).await;

    service
        .admin_import(
            Parameters(AdminImportRequest {
                project_folder: "plans/P01-strict-import".into(),
                expected_workspace_cursor: 0,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("strict candidate import");
    assert_eq!(
        action_projection_count(&service.store).await,
        0,
        "admin_import must not create lifecycle actions"
    );

    let start = service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: "P01".into(),
                execution_workspace: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("start imported candidate")
        .0;
    let workspace_id = service
        .store
        .workspace_for_provenance(caller.provenance_key())
        .await
        .expect("workspace lookup")
        .expect("imported workspace")
        .workspace_id()
        .clone();
    let project = HierarchyPath::parse("P01").expect("project");
    let before = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("initial imported review");
    let projection_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before restart");

    let replay = service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: "P01".into(),
                execution_workspace: None,
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("replayed imported start")
        .0;
    assert_eq!(replay.workspace_cursor, start.workspace_cursor);
    assert_eq!(
        action_projection_count(&service.store).await,
        1,
        "replayed start must not duplicate the initial action"
    );
    service
        .store
        .rebuild_projections()
        .await
        .expect("restart imported lifecycle");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after restart"),
        projection_before
    );
    assert_eq!(
        service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("initial review after restart"),
        before
    );
    assert_eq!(before.role, CoordinationRole::Reviewer);
    assert_eq!(before.action, StoredActionKind::Review);
    assert_eq!(before.stage, LifecycleStage::PlanningReview);
}

#[tokio::test]
async fn rejected_imported_planning_preserves_paths_and_allocation_history() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let review = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("initial imported planning review");
    assert_eq!(review.role, CoordinationRole::Reviewer);
    assert_eq!(review.action, StoredActionKind::Review);
    assert_eq!(review.stage, LifecycleStage::PlanningReview);

    let task = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("imported task");
    let durable_before =
        imported_path_and_allocation_counts(&service.store, &workspace_id, &task).await;
    assert_eq!(durable_before, (1, 1));
    let assignment = service
        .checkout_action(review, &caller)
        .await
        .expect("imported planning review checkout");
    submit_outcome(&service, &assignment, SubmissionOutcome::Returned)
        .await
        .expect("reject imported planning");

    let status = service
        .store
        .lifecycle_status(&workspace_id, &project)
        .await
        .expect("status after planning rejection");
    assert_eq!(
        status
            .scope
            .expect("scoped status after planning rejection")
            .lifecycle_stage,
        LifecycleStageInput::AuthoredPlanning
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        (None, None, None)
    );
    let replacement = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("replacement planning author");
    assert_eq!(replacement.role, CoordinationRole::Coordinator);
    assert_eq!(replacement.action, StoredActionKind::Review);
    assert_eq!(replacement.stage, LifecycleStage::AuthoredPlanning);
    assert!(
        !active_action_exists(
            &service.store,
            &workspace_id,
            "P02/I01/S01/C01/T01",
            "implement",
        )
        .await
    );
    assert_eq!(
        imported_path_and_allocation_counts(&service.store, &workspace_id, &task).await,
        durable_before
    );

    let before_rebuild = service
        .store
        .role_projection_bytes()
        .await
        .expect("rejected planning projection");
    service
        .store
        .rebuild_projections()
        .await
        .expect("rebuild rejected planning");
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("rebuilt rejected planning projection"),
        before_rebuild
    );
    assert_eq!(
        service
            .store
            .next_action(&workspace_id, &project)
            .await
            .expect("replacement author after restart"),
        replacement
    );
    assert_eq!(
        imported_path_and_allocation_counts(&service.store, &workspace_id, &task).await,
        durable_before
    );
    let assignment = service
        .checkout_action(replacement, &caller)
        .await
        .expect("replacement author checkout after restart");
    let response = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Assignment {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("replacement author prompt after restart");
    assert!(response.structured_content.is_none());
    let assignment_path = HierarchyPath::parse(&assignment.path).expect("assignment path");
    let snapshot = service
        .store
        .coordinator_prompt_snapshot(
            caller.provenance_key(),
            caller.repository_directory(),
            caller.observation().worktree_root(),
            &workspace_id,
            &assignment_path,
        )
        .await
        .expect("replacement author prompt snapshot");
    assert!(
        snapshot.creation_authorization.is_some(),
        "resumed planning author must retain creation authority"
    );
}

#[tokio::test]
async fn coordinator_prompt_wraps_creation_context_and_status_cursor() {
    let (repository, service, workspace_id, project) =
        submit_project_fixture(include_bytes!("../../../.pisct/checks.json")).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let action =
        return_imported_candidate_for_authoring(&service, &workspace_id, &project, &caller).await;
    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("coordinator checkout");

    let response = service
        .coordinator_prompt(
            Parameters(CoordinatorPromptRequest::Assignment {
                path: assignment.path.clone(),
                generation: assignment.generation,
                context_digest: assignment.context_digest.clone(),
            }),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("coordinator prompt");
    assert!(response.structured_content.is_none());
    let snapshot = service
        .store
        .coordinator_prompt_snapshot(
            caller.provenance_key(),
            caller.repository_directory(),
            caller.observation().worktree_root(),
            &workspace_id,
            &project,
        )
        .await
        .expect("coordinator prompt snapshot");
    let creation = snapshot
        .creation_authorization
        .expect("eligible coordinator creation context");
    assert_eq!(
        creation.frozen.target.provenance_key.as_str(),
        caller.workspace_key()
    );

    let expected_cursor = {
        let connection = service.store.database.connect().expect("cursor connection");
        let mut rows = connection
            .sql_query(
                "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .expect("cursor query");
        u64::try_from(
            rows.next()
                .await
                .expect("cursor row")
                .expect("active cursor")
                .get::<i64>(0)
                .expect("cursor value"),
        )
        .expect("nonnegative cursor")
    };
    assert_eq!(creation.expected_cursor.get(), expected_cursor);

    let status = service
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("parentless status")
        .content[0]
        .as_text()
        .expect("status text")
        .text
        .clone();
    assert!(status.contains(&format!("allocation_cursor={expected_cursor}")));
    assert!(status.contains(caller.workspace_key()));
    assert!(!status.contains("workspace_id"));
    assert!(!status.contains("incarnation"));

    let unmapped = provenance_bound_test_service().await;
    let unmapped_json = unmapped
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("unmapped parentless status")
        .content[0]
        .as_text()
        .expect("unmapped status text")
        .text
        .clone();
    assert!(unmapped_json.contains("registered=false allocation_cursor=-"));
    assert!(unmapped_json.contains(caller.workspace_key()));
    let unmapped_compact = unmapped
        .coordinator_status(
            Parameters(status_workspace_request()),
            caller_metadata(&repository.canonical_path()),
        )
        .await
        .expect("compact unmapped status")
        .content[0]
        .as_text()
        .expect("compact status text")
        .text
        .clone();
    assert!(unmapped_compact.contains("registered=false allocation_cursor=-"));
    assert!(unmapped_compact.contains(caller.workspace_key()));
    assert_eq!(
        unmapped.store.event_count().await.expect("unmapped events"),
        0
    );
}

#[tokio::test]
async fn unpublished_project_author_action_compiles_before_first_revision() {
    let repository = SubmitRepository::new();
    repository.write_policy(include_bytes!("../../../.pisct/checks.json"));
    repository.commit_all("accepted policy");
    let repository_path = repository.canonical_path();
    let service = CoordinationService::open_memory_isolated(CoordinationServiceConfig {
        dashboard: DashboardInfo {
            dashboard_url: "http://127.0.0.1:1/dashboard".into(),
            binding: "127.0.0.1:1".into(),
            local_only: true,
        },
    })
    .await
    .expect("service");
    let created =
        create_hierarchy_item(&service, &repository, None, "Unpublished project", 0, None)
            .await
            .expect("project creation");
    assert_eq!(created.path, "P01");
    service
        .coordinator_start(
            Parameters(CoordinatorStartRequest {
                path: "P01".into(),
                execution_workspace: None,
            }),
            caller_metadata(&repository_path),
        )
        .await
        .expect("project start");
    let caller = caller_workspace(&repository_path).await;
    let project = HierarchyPath::parse("P01").expect("project");
    let workspace_id = service
        .resolve_workspace(&caller, &project)
        .await
        .expect("workspace");
    let action = service
        .store
        .next_action(&workspace_id, &project)
        .await
        .expect("author action");

    let assignment = service
        .checkout_action(action, &caller)
        .await
        .expect("unpublished author checkout");

    assert_eq!(assignment.path, "P01");
    assert_eq!(assignment.stage, LifecycleStageInput::AuthoredPlanning);
    assert_eq!(assignment.role, CoordinationRole::Coordinator.into());
}

#[tokio::test]
async fn project_start_replay_rejects_a_foreign_candidate_basis() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (_repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let foreign_snapshot_id = super::super::super::domain::PlanningSnapshotId::generate();
    let foreign_digest = super::super::super::sha256::digest_hex(b"foreign project snapshot");
    let connection = service.store.database.connect().expect("connection");
    connection
        .sql_execute(
            "INSERT INTO coordination_planning_snapshots (
                snapshot_id, workspace_id, scope_path, content_digest, published_sequence
             ) VALUES (?, ?, 'P99', ?, 99999)",
            vec![
                Value::Text(foreign_snapshot_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(foreign_digest.clone()),
            ],
        )
        .await
        .expect("foreign project snapshot");
    let assignments_before = service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignments before foreign start replay");
    let basis_before = planning_basis(&service.store, &workspace_id, &project).await;
    tamper_role_event_payload(&service.store, "project_started", |payload| {
        payload["candidate_snapshot"] = serde_json::json!({
            "id": foreign_snapshot_id.to_string(),
            "digest": foreign_digest,
        });
        payload["actions"][0]["planning_snapshot_id"] =
            serde_json::json!(foreign_snapshot_id.to_string());
        payload["actions"][0]["planning_snapshot_digest"] =
            payload["candidate_snapshot"]["digest"].clone();
    })
    .await;

    let replay_error = service
        .store
        .rebuild_projections()
        .await
        .expect_err("foreign project candidate must fail start replay");
    assert!(
        replay_error.to_string().contains("unknown snapshot basis"),
        "unexpected foreign candidate error: {replay_error}"
    );
    assert_eq!(
        service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments after foreign start replay"),
        assignments_before
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before
    );
}

#[tokio::test]
async fn authored_planning_rejects_a_distinct_nested_candidate() {
    let policy = required_git_policy(&["later-holistic-check"], &["reviewer"], &["cycle_unit"]);
    let (repository, service, workspace_id, project) =
        submit_project_fixture_with_entries(&policy, bootstrap_entries()).await;
    let caller = caller_workspace(&repository.canonical_path()).await;
    let initial_basis = planning_basis(&service.store, &workspace_id, &project).await;
    let initial_snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("initial snapshot");
    let initial_revisions = initial_snapshot
        .revisions()
        .iter()
        .map(|(_, revision)| revision.to_string())
        .collect::<Vec<_>>();

    let retry = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: "legacy-test-only".into(),
                    generation: 1,
                    context_digest: format!("sha256:{}", "0".repeat(64)),
                    repository_basis_digest: format!("sha256:{}", "0".repeat(64)),
                    revisions: initial_revisions,
                },
            },
            &caller,
        )
        .await
        .expect_err("an active candidate rejects even an identical proposal")
        .into_failure();
    assert!(retry.message.contains("planning candidate under review"));
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        initial_basis
    );

    let replacement_revisions = prepare_revised_document_snapshot(
        &service,
        &caller,
        &workspace_id,
        &project,
        "P02/I01/S01/C01/T01",
        "A distinct candidate cannot replace authored planning.",
    )
    .await;
    let core_before = service
        .store
        .core_workspace_cursor(&workspace_id)
        .await
        .expect("core cursor before nested candidate");
    let role_before = service
        .store
        .role_projection_bytes()
        .await
        .expect("role projection before nested candidate");
    let nested = service
        .publish(
            CoordinatorPublishRequest {
                command: CoordinatorPublishOperation::PlanningSnapshot {
                    path: project.to_string(),
                    session_id: "legacy-test-only".into(),
                    generation: 1,
                    context_digest: format!("sha256:{}", "0".repeat(64)),
                    repository_basis_digest: format!("sha256:{}", "0".repeat(64)),
                    revisions: replacement_revisions.clone(),
                },
            },
            &caller,
        )
        .await
        .expect_err("distinct authored candidate must be rejected");
    assert!(
        nested
            .into_failure()
            .message
            .contains("already has a planning candidate")
    );
    assert_eq!(
        service
            .store
            .core_workspace_cursor(&workspace_id)
            .await
            .expect("core cursor after nested candidate"),
        core_before
    );
    assert_eq!(
        service
            .store
            .role_projection_bytes()
            .await
            .expect("role projection after nested candidate"),
        role_before
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        initial_basis
    );

    let cursor = service
        .store
        .core_workspace_cursor(&workspace_id)
        .await
        .expect("nested replay snapshot cursor");
    service
        .store
        .execute(&NormalizedCommand::PublishSnapshot(
            NormalizedPublishSnapshot::new(
                CommandId::generate(),
                workspace_id.clone(),
                cursor,
                project.clone(),
                replacement_revisions
                    .iter()
                    .map(|revision| RevisionPath::parse(revision).expect("revision path"))
                    .collect(),
            )
            .expect("nested replay snapshot command"),
        ))
        .await
        .expect("stored nested replay snapshot");
    let nested_snapshot = service
        .store
        .latest_snapshot(&workspace_id, &project)
        .await
        .expect("stored nested replay snapshot");
    append_role_event_payload(
        &service.store,
        &workspace_id,
        "planning_snapshot_proposed",
        &project,
        serde_json::json!({
            "event": "planning_snapshot_proposed",
            "project_path": project.to_string(),
            "accepted_snapshot": null,
            "candidate_snapshot": {
                "id": nested_snapshot.snapshot_id().to_string(),
                "digest": nested_snapshot.digest().as_str(),
            },
            "interrupted_stage": "planning_draft",
            "planning_review": null,
            "lifecycle_advance": null,
        }),
    )
    .await;
    let assignments_before_replay = service
        .store
        .assignment_projection_bytes()
        .await
        .expect("assignments before nested replay");
    let basis_before_replay = planning_basis(&service.store, &workspace_id, &project).await;
    let replay_error = service
        .store
        .rebuild_projections()
        .await
        .expect_err("nested authored candidate must fail replay");
    assert!(
        replay_error
            .to_string()
            .contains("planning candidate proposal is nested"),
        "unexpected nested replay error: {replay_error}"
    );
    assert_eq!(
        service
            .store
            .assignment_projection_bytes()
            .await
            .expect("assignments after nested replay"),
        assignments_before_replay
    );
    assert_eq!(
        planning_basis(&service.store, &workspace_id, &project).await,
        basis_before_replay
    );
}
