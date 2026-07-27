use turso::{Builder, Value};

use super::{
    domain::{
        ActionKind, Assignment, AssignmentContext, AssignmentId, AssignmentState,
        AuthoredCreateWorkspace, AuthoredRegisterProject, Body, CanonicalRepositoryRoot, CommandId,
        ContextDigest, DocumentId, EntityId, GitBasisId, GitObjectId, GitReference,
        HierarchyEntity, ModelError, NormalizedCommand, Ordinal, PlanningSnapshotId,
        RepositoryRelativePath, SectionId, Title, WorkspaceId,
    },
    path::{EntityKind, HierarchyPath, PathError, RevisionPath},
    schema::{SCHEMA, TABLES},
    store::{P02Store, P02StoreError},
};

#[test]
fn canonical_task_path_normalizes_and_rejects_alphanumeric_codes() {
    let path = HierarchyPath::parse("P02/I01/S01/C01/T01").expect("canonical task path");
    assert_eq!(path.to_string(), "P02/I01/S01/C01/T01");
    assert_eq!(path.kind(), EntityKind::Task);
    assert!(matches!(
        HierarchyPath::parse("P02/I0A/S01/C01/T01"),
        Err(PathError::NonNumericCode)
    ));
    assert!(matches!(
        HierarchyPath::parse("P02/I001"),
        Err(PathError::NonCanonicalCode)
    ));
    assert!(HierarchyPath::parse("P02/S01").is_err());
}

#[test]
fn hierarchy_and_revision_paths_order_numerically_and_validate_exact_parents() {
    let p02 = HierarchyPath::parse("P02").expect("project");
    let i02 = HierarchyPath::parse("P02/I02").expect("initiative two");
    let i10 = HierarchyPath::parse("P02/I10").expect("initiative ten");
    assert!(i02 < i10);
    assert_eq!(i02.parent(), Some(p02.clone()));

    let project = HierarchyEntity::create(
        EntityId::generate(),
        p02,
        None,
        DocumentId::generate(),
        Title::normalize("Coordination plane").expect("title"),
    )
    .expect("project entity");
    let initiative = HierarchyEntity::create(
        EntityId::generate(),
        i02.clone(),
        Some(&project),
        DocumentId::generate(),
        Title::normalize("Path driven").expect("title"),
    )
    .expect("initiative entity");
    assert_eq!(initiative.path(), &i02);

    let wrong_parent = HierarchyEntity::create(
        EntityId::generate(),
        HierarchyPath::parse("P03/I02").expect("other initiative"),
        Some(&project),
        DocumentId::generate(),
        Title::normalize("Wrong").expect("title"),
    );
    assert!(matches!(
        wrong_parent,
        Err(ModelError::InvalidHierarchyParent { .. })
    ));

    let revision = RevisionPath::parse("P02/I02/V01").expect("revision");
    assert_eq!(revision.to_string(), "P02/I02/V01");
    assert!(RevisionPath::parse("P02/I02/V1").is_err());
}

#[test]
fn authored_values_normalize_and_assignment_transitions_are_closed() {
    assert_eq!(
        Title::normalize("  Domain model  ")
            .expect("normalized title")
            .as_str(),
        "Domain model"
    );
    assert_eq!(
        Body::normalize("one\r\ntwo\r")
            .expect("normalized body")
            .as_str(),
        "one\ntwo\n"
    );
    assert!(CommandId::parse("not-a-uuid").is_err());
    assert!(SectionId::parse(WorkspaceId::generate().to_string()).is_ok());

    let mut assignment = Assignment::create(
        AssignmentId::generate(),
        HierarchyPath::parse("P02/I01/S01/C01/T01").expect("task"),
        1,
        super::domain::CoordinationRole::Worker,
        ActionKind::Implement,
        AssignmentContext::new(
            digest::<ContextDigest>('a'),
            PlanningSnapshotId::generate(),
            GitBasisId::generate(),
        ),
    );
    assignment
        .transition(AssignmentState::CheckedOut)
        .expect("checkout");
    assignment
        .transition(AssignmentState::Completed)
        .expect("completion");
    assert!(matches!(
        assignment.transition(AssignmentState::Blocked),
        Err(ModelError::InvalidTransition { .. })
    ));
}

#[test]
fn normalized_values_reject_unchecked_serde_construction() {
    assert!(serde_json::from_str::<WorkspaceId>("\"not-a-uuid\"").is_err());
    assert!(serde_json::from_str::<ContextDigest>("\"sha256:short\"").is_err());
    assert!(serde_json::from_str::<Title>("\"  not canonical  \"").is_err());
    assert!(serde_json::from_str::<Body>("\"carriage\\rreturn\"").is_err());
    assert!(serde_json::from_str::<CanonicalRepositoryRoot>("\"relative/repository\"").is_err());
    assert!(serde_json::from_str::<RepositoryRelativePath>("\"../outside\"").is_err());
    assert!(serde_json::from_str::<GitReference>("\"refs/heads/bad name\"").is_err());
    assert!(serde_json::from_str::<GitObjectId>(r#"{"Sha1":"short"}"#).is_err());
    assert!(serde_json::from_str::<Ordinal>("0").is_err());
}

#[test]
fn repository_roots_have_one_lexical_canonical_form() {
    let expected = CanonicalRepositoryRoot::normalize("/workspace/shared").expect("root");
    for equivalent in [
        "/workspace//shared",
        "/workspace/./shared",
        "/workspace/shared/",
    ] {
        assert_eq!(
            CanonicalRepositoryRoot::normalize(equivalent).expect("equivalent root"),
            expected
        );
    }
    assert!(CanonicalRepositoryRoot::normalize("/workspace/../shared").is_err());
    assert!(CanonicalRepositoryRoot::normalize("workspace/shared").is_err());
}

#[tokio::test]
async fn fresh_database_is_exact_p02_and_non_p02_is_rejected_without_mutation() {
    let store = P02Store::open_memory().await.expect("fresh P02 store");
    assert_eq!(store.schema_tables().await.expect("schema tables"), TABLES);

    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("test database");
    let connection = database.connect().expect("connection");
    connection
        .execute_batch(
            "CREATE TABLE telemetry_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO telemetry_meta (key, value) VALUES ('schema_version', '9');",
        )
        .await
        .expect("P01 marker");
    let before = non_system_table_names(&connection).await;
    let error = P02Store::from_database(database.clone())
        .await
        .expect_err("P01 must be rejected");
    assert!(matches!(error, P02StoreError::UnsupportedSchema { .. }));
    let after = non_system_table_names(&database.connect().expect("readback")).await;
    assert_eq!(after, before);
}

#[tokio::test]
async fn existing_database_rejects_any_schema_definition_drift_without_mutation() {
    for alteration in [
        "DROP TRIGGER p02_events_no_delete;",
        "DROP TRIGGER p02_events_no_delete;
         CREATE TRIGGER p02_events_no_delete
         BEFORE DELETE ON p02_events
         BEGIN
             SELECT RAISE(ABORT, 'altered');
         END;",
        "DROP INDEX p02_events_workspace_sequence;",
        "DROP INDEX p02_events_workspace_sequence;
         CREATE INDEX p02_events_workspace_sequence
             ON p02_events (workspace_sequence, workspace_id);",
    ] {
        let database = database_with_schema(SCHEMA).await;
        let connection = database.connect().expect("alter connection");
        connection
            .execute_batch(alteration)
            .await
            .expect("schema alteration");
        assert_schema_rejected_without_mutation(database).await;
    }

    let altered_constraint_schema = SCHEMA.replace(
        "workspace_sequence INTEGER NOT NULL CHECK (workspace_sequence > 0)",
        "workspace_sequence INTEGER NOT NULL",
    );
    let database = database_with_schema(&altered_constraint_schema).await;
    assert_schema_rejected_without_mutation(database).await;
}

#[tokio::test]
async fn two_projects_share_one_repository_without_sharing_project_identity() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&create_workspace(&workspace_id, &CommandId::generate()))
        .await
        .expect("workspace");
    store
        .execute(&register_project(
            &workspace_id,
            &CommandId::generate(),
            1,
            "P01",
            "First project",
            "/workspace/shared",
        ))
        .await
        .expect("first project");
    store
        .execute(&register_project(
            &workspace_id,
            &CommandId::generate(),
            2,
            "P02",
            "Second project",
            "/workspace/shared",
        ))
        .await
        .expect("second project");

    let snapshot = store.snapshot().await.expect("snapshot");
    let projects = snapshot.workspaces()[0].projects();
    assert_eq!(projects.len(), 2);
    assert_ne!(projects[0].path(), projects[1].path());
    assert_eq!(projects[0].repository_root(), projects[1].repository_root());
}

#[tokio::test]
async fn equivalent_repository_root_spellings_share_store_identity() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&create_workspace(&workspace_id, &CommandId::generate()))
        .await
        .expect("workspace");

    for (index, root) in [
        "/workspace/shared",
        "/workspace//shared",
        "/workspace/./shared",
        "/workspace/shared/",
    ]
    .into_iter()
    .enumerate()
    {
        store
            .execute(&register_project(
                &workspace_id,
                &CommandId::generate(),
                index as u64 + 1,
                &format!("P{:02}", index + 1),
                "Equivalent repository",
                root,
            ))
            .await
            .expect("equivalent repository project");
    }

    let snapshot = store.snapshot().await.expect("snapshot");
    let projects = snapshot.workspaces()[0].projects();
    assert_eq!(projects.len(), 4);
    assert!(
        projects
            .iter()
            .all(|project| project.repository_root() == projects[0].repository_root())
    );
}

#[tokio::test]
async fn failed_projection_write_rolls_back_event_and_command_receipt() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&create_workspace(&workspace_id, &CommandId::generate()))
        .await
        .expect("workspace");
    store
        .execute(&register_project(
            &workspace_id,
            &CommandId::generate(),
            1,
            "P01",
            "First",
            "/workspace/one",
        ))
        .await
        .expect("first project");
    let retryable_command_id = CommandId::generate();
    let duplicate = register_project(
        &workspace_id,
        &retryable_command_id,
        2,
        "P01",
        "Duplicate",
        "/workspace/two",
    );
    assert!(matches!(
        store.execute(&duplicate).await,
        Err(P02StoreError::DuplicateEntityPath(_))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 2);

    store
        .execute(&register_project(
            &workspace_id,
            &retryable_command_id,
            2,
            "P02",
            "Corrected",
            "/workspace/two",
        ))
        .await
        .expect("rolled-back command identity can be corrected");
    assert_eq!(store.event_count().await.expect("event count"), 3);
}

#[tokio::test]
async fn command_idempotency_is_workspace_scoped_and_payload_exact() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    let command_id = CommandId::generate();
    let command = create_workspace(&workspace_id, &command_id);
    let first = store.execute(&command).await.expect("first command");
    let exact_retry = store.execute(&command).await.expect("exact retry");
    assert_eq!(exact_retry, first);
    assert_eq!(store.event_count().await.expect("event count"), 1);

    let conflict = NormalizedCommand::CreateWorkspace(
        AuthoredCreateWorkspace {
            command_id: command_id.to_string(),
            workspace_id: workspace_id.to_string(),
            title: "Changed payload".to_owned(),
            expected_workspace_sequence: 0,
        }
        .normalize()
        .expect("conflicting normalized command"),
    );
    assert!(matches!(
        store.execute(&conflict).await,
        Err(P02StoreError::IdempotencyConflict { .. })
    ));

    let other_workspace = WorkspaceId::generate();
    store
        .execute(&create_workspace(&other_workspace, &command_id))
        .await
        .expect("same command identity is valid in another workspace");
}

#[tokio::test]
async fn concurrent_exact_retry_appends_one_event() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    let command = create_workspace(&workspace_id, &CommandId::generate());
    let (left, right) = tokio::join!(store.execute(&command), store.execute(&command));
    assert_eq!(left.expect("left"), right.expect("right"));
    assert_eq!(store.event_count().await.expect("event count"), 1);
}

#[tokio::test]
async fn projection_rebuild_is_byte_equivalent_without_external_state() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&create_workspace(&workspace_id, &CommandId::generate()))
        .await
        .expect("workspace");
    store
        .execute(&register_project(
            &workspace_id,
            &CommandId::generate(),
            1,
            "P02",
            "Coordination plane",
            "/workspace/shared",
        ))
        .await
        .expect("project");
    let before = store
        .snapshot()
        .await
        .expect("before snapshot")
        .canonical_bytes()
        .expect("canonical bytes");
    store.rebuild_projections().await.expect("rebuild");
    let after = store
        .snapshot()
        .await
        .expect("after snapshot")
        .canonical_bytes()
        .expect("canonical bytes");
    assert_eq!(after, before);
}

#[tokio::test]
async fn replay_maps_malformed_normalized_payload_values_to_corrupt_ledger() {
    for (sequence, field, malformed) in [
        (1, "workspace_id", serde_json::json!("not-a-uuid")),
        (1, "title", serde_json::json!("  not canonical  ")),
        (2, "entity_id", serde_json::json!("not-a-uuid")),
        (2, "document_id", serde_json::json!("not-a-uuid")),
        (2, "path", serde_json::json!("P1")),
        (2, "repository_id", serde_json::json!("not-a-uuid")),
        (2, "repository_root", serde_json::json!("../outside")),
    ] {
        let store = store_with_project().await;
        let before = projection_bytes(&store).await;
        let mut payload = serde_json::from_str::<serde_json::Value>(
            &store.event_payload(sequence).await.expect("event payload"),
        )
        .expect("payload JSON");
        payload[field] = malformed;
        store
            .replace_event_payload(
                sequence,
                serde_json::to_string(&payload).expect("corrupt payload JSON"),
            )
            .await
            .expect("replace payload");
        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(P02StoreError::CorruptLedger {
                    sequence: observed,
                    ..
                }) if observed == sequence
            ),
            "field {field} was admitted during replay"
        );
        assert_eq!(projection_bytes(&store).await, before);
    }
}

#[tokio::test]
async fn replay_maps_malformed_normalized_command_values_to_corrupt_ledger() {
    for (field, malformed) in [
        ("command_id", serde_json::json!("not-a-uuid")),
        ("workspace_id", serde_json::json!("not-a-uuid")),
        ("path", serde_json::json!("P1")),
        ("title", serde_json::json!("  not canonical  ")),
        ("repository_root", serde_json::json!("../outside")),
    ] {
        let store = store_with_project().await;
        let before = projection_bytes(&store).await;
        let mut command = serde_json::from_str::<serde_json::Value>(
            &store.event_command(2).await.expect("project command"),
        )
        .expect("valid project command");
        command[field] = malformed;
        store
            .replace_event_field(
                2,
                "command_json",
                Value::Text(serde_json::to_string(&command).expect("command JSON")),
            )
            .await
            .expect("replace command field");
        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(P02StoreError::CorruptLedger { sequence: 2, .. })
            ),
            "command field {field} was admitted during replay"
        );
        assert_eq!(projection_bytes(&store).await, before);
    }
}

#[tokio::test]
async fn replay_rejects_valid_payload_from_another_event_without_changing_projection() {
    let store = store_with_project().await;
    let before = projection_bytes(&store).await;
    let mut replacement = serde_json::from_str::<serde_json::Value>(
        &store.event_payload(1).await.expect("workspace payload"),
    )
    .expect("valid workspace-created payload");
    replacement["workspace_id"] = serde_json::json!(WorkspaceId::generate().to_string());
    store
        .replace_event_payload(
            2,
            serde_json::to_string(&replacement).expect("replacement payload JSON"),
        )
        .await
        .expect("replace project payload");

    assert!(matches!(
        store.rebuild_projections().await,
        Err(P02StoreError::CorruptLedger { sequence: 2, .. })
    ));
    assert_eq!(projection_bytes(&store).await, before);
}

#[tokio::test]
async fn replay_validates_every_event_envelope_relation_before_changing_projection() {
    for (field, value) in [
        ("event_id", Value::Text("not-a-uuid".to_owned())),
        ("workspace_id", Value::Text("not-a-uuid".to_owned())),
        (
            "workspace_id",
            Value::Text(WorkspaceId::generate().to_string()),
        ),
        ("command_id", Value::Text("not-a-uuid".to_owned())),
        ("command_id", Value::Text(CommandId::generate().to_string())),
        ("kind", Value::Text("workspace_created".to_owned())),
        ("subject_path", Value::Text("P1".to_owned())),
        ("subject_path", Value::Text("P03".to_owned())),
        ("subject_path", Value::Null),
        ("workspace_sequence", Value::Integer(3)),
        ("sequence", Value::Integer(3)),
    ] {
        let store = store_with_project().await;
        let before = projection_bytes(&store).await;
        store
            .replace_event_field(2, field, value)
            .await
            .expect("replace envelope field");
        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(P02StoreError::CorruptLedger { sequence, .. }) if sequence == 2 || field == "sequence" && sequence == 3
            ),
            "field {field} was admitted during replay"
        );
        assert_eq!(
            projection_bytes(&store).await,
            before,
            "field {field} changed projection before replay validation completed"
        );
    }

    let store = store_with_project().await;
    let before = projection_bytes(&store).await;
    let other_event_command = store.event_command(1).await.expect("workspace command");
    store
        .replace_event_field(2, "command_json", Value::Text(other_event_command))
        .await
        .expect("replace command");
    assert!(matches!(
        store.rebuild_projections().await,
        Err(P02StoreError::CorruptLedger { sequence: 2, .. })
    ));
    assert_eq!(projection_bytes(&store).await, before);
}

#[tokio::test]
async fn replay_rejects_each_valid_command_and_payload_mismatch_before_mutation() {
    for (field, value) in [
        (
            "command_id",
            serde_json::json!(CommandId::generate().to_string()),
        ),
        (
            "workspace_id",
            serde_json::json!(WorkspaceId::generate().to_string()),
        ),
        ("expected_workspace_sequence", serde_json::json!(0)),
        ("path", serde_json::json!("P03")),
        ("title", serde_json::json!("Changed project")),
        ("repository_root", serde_json::json!("/workspace/changed")),
    ] {
        let store = store_with_project().await;
        let before = projection_bytes(&store).await;
        let mut command = serde_json::from_str::<serde_json::Value>(
            &store.event_command(2).await.expect("project command"),
        )
        .expect("valid project command");
        command[field] = value;
        store
            .replace_event_field(
                2,
                "command_json",
                Value::Text(serde_json::to_string(&command).expect("command JSON")),
            )
            .await
            .expect("replace command field");
        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(P02StoreError::CorruptLedger { sequence: 2, .. })
            ),
            "command field {field} was admitted during replay"
        );
        assert_eq!(projection_bytes(&store).await, before);
    }

    let store = store_with_project().await;
    let before = projection_bytes(&store).await;
    let mut command = serde_json::from_str::<serde_json::Value>(
        &store.event_command(2).await.expect("project command"),
    )
    .expect("valid project command");
    command["command"] = serde_json::json!("create_workspace");
    command
        .as_object_mut()
        .expect("command object")
        .remove("path");
    command
        .as_object_mut()
        .expect("command object")
        .remove("repository_root");
    store
        .replace_event_field(
            2,
            "command_json",
            Value::Text(serde_json::to_string(&command).expect("command JSON")),
        )
        .await
        .expect("replace command kind");
    assert!(matches!(
        store.rebuild_projections().await,
        Err(P02StoreError::CorruptLedger { sequence: 2, .. })
    ));
    assert_eq!(projection_bytes(&store).await, before);

    for (field, value) in [
        (
            "workspace_id",
            serde_json::json!(WorkspaceId::generate().to_string()),
        ),
        ("path", serde_json::json!("P03")),
        ("title", serde_json::json!("Changed project")),
        ("repository_root", serde_json::json!("/workspace/changed")),
    ] {
        let store = store_with_project().await;
        let before = projection_bytes(&store).await;
        let mut payload = serde_json::from_str::<serde_json::Value>(
            &store.event_payload(2).await.expect("project payload"),
        )
        .expect("valid project payload");
        payload[field] = value;
        store
            .replace_event_payload(2, serde_json::to_string(&payload).expect("payload JSON"))
            .await
            .expect("replace payload field");
        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(P02StoreError::CorruptLedger { sequence: 2, .. })
            ),
            "payload field {field} was admitted during replay"
        );
        assert_eq!(projection_bytes(&store).await, before);
    }
}

#[tokio::test]
async fn ledger_and_published_records_reject_mutation() {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&create_workspace(&workspace_id, &CommandId::generate()))
        .await
        .expect("workspace");
    assert!(
        store
            .execute_test_sql(
                "UPDATE p02_events SET kind = 'workspace_created' WHERE sequence = 1;"
            )
            .await
            .is_err()
    );
    assert_eq!(store.event_count().await.expect("event count"), 1);

    store
        .execute_test_sql(
            "INSERT INTO p02_document_revisions (
                revision_id, workspace_id, document_id, revision_number, revision_path,
                entity_path, title, content_digest, published_sequence
             ) VALUES (
                '018f0000-0000-7000-8000-000000000001',
                '018f0000-0000-7000-8000-000000000002',
                '018f0000-0000-7000-8000-000000000003',
                1, 'P02/V01', 'P02', 'P02', 'sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 1
             );",
        )
        .await
        .expect("revision fixture");
    assert!(
        store
            .execute_test_sql(
                "UPDATE p02_document_revisions
             SET title = 'changed'
             WHERE revision_path = 'P02/V01';",
            )
            .await
            .is_err()
    );
}

fn create_workspace(workspace_id: &WorkspaceId, command_id: &CommandId) -> NormalizedCommand {
    NormalizedCommand::CreateWorkspace(
        AuthoredCreateWorkspace {
            command_id: command_id.to_string(),
            workspace_id: workspace_id.to_string(),
            title: "Test workspace".to_owned(),
            expected_workspace_sequence: 0,
        }
        .normalize()
        .expect("workspace command"),
    )
}

fn register_project(
    workspace_id: &WorkspaceId,
    command_id: &CommandId,
    expected_workspace_sequence: u64,
    path: &str,
    title: &str,
    repository_root: &str,
) -> NormalizedCommand {
    NormalizedCommand::RegisterProject(
        AuthoredRegisterProject {
            command_id: command_id.to_string(),
            workspace_id: workspace_id.to_string(),
            expected_workspace_sequence,
            path: path.to_owned(),
            title: title.to_owned(),
            repository_root: repository_root.to_owned(),
        }
        .normalize()
        .expect("project command"),
    )
}

fn digest<T>(hex: char) -> T
where
    T: DigestTestValue,
{
    T::parse_test(format!("sha256:{}", hex.to_string().repeat(64)))
}

trait DigestTestValue {
    fn parse_test(value: String) -> Self;
}

impl DigestTestValue for ContextDigest {
    fn parse_test(value: String) -> Self {
        Self::parse(value).expect("digest")
    }
}

async fn non_system_table_names(connection: &turso::Connection) -> Vec<String> {
    let mut rows = connection
        .query(
            "SELECT name
             FROM sqlite_schema
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
             ORDER BY name",
            Vec::<Value>::new(),
        )
        .await
        .expect("table query");
    let mut tables = Vec::new();
    while let Some(row) = rows.next().await.expect("table row") {
        tables.push(row.get::<String>(0).expect("table name"));
    }
    tables
}

async fn database_with_schema(schema: &str) -> turso::Database {
    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("test database");
    database
        .connect()
        .expect("schema connection")
        .execute_batch(schema)
        .await
        .expect("test schema");
    database
}

async fn assert_schema_rejected_without_mutation(database: turso::Database) {
    let before = schema_description(&database.connect().expect("before connection")).await;
    let error = P02Store::from_database(database.clone())
        .await
        .expect_err("altered P02 schema must be rejected");
    assert!(matches!(error, P02StoreError::UnsupportedSchema { .. }));
    let after = schema_description(&database.connect().expect("after connection")).await;
    assert_eq!(after, before);
}

async fn schema_description(
    connection: &turso::Connection,
) -> Vec<(String, String, String, String)> {
    let mut rows = connection
        .query(
            "SELECT type, name, tbl_name, COALESCE(sql, '')
             FROM sqlite_schema
             WHERE name NOT LIKE 'sqlite_%'
             ORDER BY type, name, tbl_name, sql",
            Vec::<Value>::new(),
        )
        .await
        .expect("schema query");
    let mut description = Vec::new();
    while let Some(row) = rows.next().await.expect("schema row") {
        description.push((
            row.get::<String>(0).expect("schema type"),
            row.get::<String>(1).expect("schema name"),
            row.get::<String>(2).expect("schema table"),
            row.get::<String>(3).expect("schema SQL"),
        ));
    }
    description
}

async fn store_with_project() -> P02Store {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&create_workspace(&workspace_id, &CommandId::generate()))
        .await
        .expect("workspace");
    store
        .execute(&register_project(
            &workspace_id,
            &CommandId::generate(),
            1,
            "P02",
            "Coordination plane",
            "/workspace/shared",
        ))
        .await
        .expect("project");
    store
}

async fn projection_bytes(store: &P02Store) -> Vec<u8> {
    store
        .snapshot()
        .await
        .expect("projection snapshot")
        .canonical_bytes()
        .expect("canonical projection bytes")
}
