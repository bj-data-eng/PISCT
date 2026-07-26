use turso::{Builder, Value};

use super::{
    domain::{
        ActionKind, Assignment, AssignmentContext, AssignmentId, AssignmentState,
        AuthoredCreateWorkspace, AuthoredRegisterProject, Body, CommandId, ContextDigest,
        DocumentId, EntityId, GitBasisId, HierarchyEntity, ModelError, NormalizedCommand,
        PlanningSnapshotId, SectionId, Title, WorkspaceId,
    },
    path::{EntityKind, HierarchyPath, PathError, RevisionPath},
    schema::TABLES,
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
