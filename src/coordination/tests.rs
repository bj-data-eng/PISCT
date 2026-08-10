use super::transaction_boundary::StoreSql as _;

use turso::{Builder, Value};

use super::check_policy::WorkingDirectory;
use super::{
    bootstrap::{BootstrapPacket, NormalizedBootstrapImport},
    bootstrap_tests::{
        canonical_project, canonical_project_intent, canonical_projects, child_entry,
        project_entry, strict_packet,
    },
    document::NormalizedPublishRevision,
    domain::{
        Body, CanonicalRepositoryRoot, CommandId, ContextDigest, GitObjectId, GitReference,
        NormalizedCommand, RepositoryRelativePath, SectionId, Title, WorkspaceAllocationCursor,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    path::{EntityKind, HierarchyPath, PathError, RevisionPath},
    planning_store::load_revision_by_path,
    schema::{SCHEMA_V5, TABLES},
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{InterruptionPoint, MutationClassification, with_interruption},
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
fn hierarchy_and_revision_paths_order_numerically() {
    let p02 = HierarchyPath::parse("P02").expect("project");
    let i02 = HierarchyPath::parse("P02/I02").expect("initiative two");
    let i10 = HierarchyPath::parse("P02/I10").expect("initiative ten");
    assert!(i02 < i10);
    assert_eq!(i02.parent(), Some(p02.clone()));

    let revision = RevisionPath::parse("P02/I02/V01").expect("revision");
    assert_eq!(revision.to_string(), "P02/I02/V01");
    assert!(RevisionPath::parse("P02/I02/V1").is_err());
}

#[test]
fn authored_values_normalize() {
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
}

#[test]
fn repository_relative_paths_remain_confined_to_root() {
    let root = std::path::Path::new("/workspace/repository");
    let relative = RepositoryRelativePath::normalize("checks/verify").expect("relative path");
    let resolved = WorkingDirectory::Relative { path: relative }
        .resolve(root)
        .expect("confined working directory");

    assert_eq!(resolved, root.join("checks/verify"));
    assert!(resolved.starts_with(root));
    assert!(
        WorkingDirectory::RepositoryRoot
            .resolve(std::path::Path::new("relative/repository"))
            .is_err()
    );

    for escaped in ["/outside", "../outside", "checks/../outside", "./checks"] {
        assert!(RepositoryRelativePath::normalize(escaped).is_err());
        let serialized = serde_json::to_string(escaped).expect("path fixture");
        assert!(serde_json::from_str::<RepositoryRelativePath>(&serialized).is_err());
    }

    #[cfg(unix)]
    {
        let ordinary =
            RepositoryRelativePath::normalize("C:child").expect("ordinary Unix file name");
        let resolved = WorkingDirectory::Relative { path: ordinary }
            .resolve(root)
            .expect("confined Unix working directory");

        assert_eq!(resolved, root.join("C:child"));
        assert!(resolved.starts_with(root));
    }
}

#[cfg(windows)]
#[test]
fn windows_repository_relative_paths_reject_drive_prefixes_and_escape() {
    let root = std::path::Path::new(r"C:\workspace\repository");
    assert!(!root.join(r"C:child").starts_with(root));

    for escaped in [
        r"C:child",
        r"C:",
        r"C:\child",
        r"\\server\share\child",
        r"\\?\C:\child",
        r"\\.\COM42",
        r"\rooted",
    ] {
        assert!(RepositoryRelativePath::normalize(escaped).is_err());
        let serialized = serde_json::to_string(escaped).expect("path fixture");
        assert!(serde_json::from_str::<RepositoryRelativePath>(&serialized).is_err());
    }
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
async fn fresh_database_is_exact_coordination_and_foreign_schema_is_rejected_without_mutation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("fresh coordination store");
    assert_eq!(store.schema_tables().await.expect("schema tables"), TABLES);

    let database = Builder::new_local(":memory:")
        .build()
        .await
        .expect("test database");
    let connection = database.connect().expect("connection");
    connection
        .sql_execute_batch(
            "CREATE TABLE foreign_schema (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO foreign_schema (key, value) VALUES ('identity', 'other');",
        )
        .await
        .expect("foreign schema marker");
    let before = non_system_table_names(&connection).await;
    let error = CoordinationStore::from_database_isolated(database.clone())
        .await
        .expect_err("foreign schema must be rejected");
    assert!(matches!(
        error,
        CoordinationStoreError::UnsupportedSchema { .. }
    ));
    let after = non_system_table_names(&database.connect().expect("readback")).await;
    assert_eq!(after, before);
}

#[tokio::test]
async fn existing_database_rejects_any_schema_definition_drift_without_mutation() {
    for alteration in [
        "DROP TRIGGER coordination_events_no_delete;",
        "DROP TRIGGER coordination_events_no_delete;
         CREATE TRIGGER coordination_events_no_delete
         BEFORE DELETE ON coordination_events
         BEGIN
             SELECT RAISE(ABORT, 'altered');
         END;",
        "DROP INDEX coordination_events_workspace_sequence;",
        "DROP INDEX coordination_events_workspace_sequence;
         CREATE INDEX coordination_events_workspace_sequence
             ON coordination_events (workspace_sequence, workspace_id);",
    ] {
        let database = database_with_schema(SCHEMA_V5).await;
        let connection = database.connect().expect("alter connection");
        connection
            .sql_execute_batch(alteration)
            .await
            .expect("schema alteration");
        assert_schema_rejected_without_mutation(database).await;
    }

    let altered_constraint_schema = SCHEMA_V5.replace(
        "workspace_sequence INTEGER NOT NULL CHECK (workspace_sequence > 0)",
        "workspace_sequence INTEGER NOT NULL",
    );
    let database = database_with_schema(&altered_constraint_schema).await;
    assert_schema_rejected_without_mutation(database).await;
}

#[tokio::test]
async fn two_projects_share_one_repository_without_sharing_project_identity() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    canonical_projects(
        &store,
        "/workspace/shared",
        &["First project", "Second project"],
    )
    .await;

    let snapshot = store.snapshot().await.expect("snapshot");
    let projects = snapshot.workspaces()[0].projects();
    assert_eq!(projects.len(), 2);
    assert_ne!(projects[0].path(), projects[1].path());
    assert_eq!(projects[0].repository_root(), projects[1].repository_root());
}

#[tokio::test]
async fn equivalent_repository_root_spellings_share_store_identity() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");

    for (index, root) in [
        "/workspace/shared",
        "/workspace//shared",
        "/workspace/./shared",
        "/workspace/shared/",
    ]
    .into_iter()
    .enumerate()
    {
        canonical_project(
            &store,
            root,
            "Equivalent repository",
            u64::try_from(index).expect("cursor"),
        )
        .await;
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
async fn stale_canonical_create_rolls_back_event_and_receipt() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    canonical_project(&store, "/workspace/one", "First", 0).await;
    let stale = canonical_project_intent("/workspace/one", "Stale", 0);
    assert!(matches!(
        store.create(stale).await,
        Err(CoordinationStoreError::CreateCursorMismatch { .. })
    ));
    assert_eq!(store.event_count().await.expect("event count"), 1);

    canonical_project(&store, "/workspace/one", "Corrected", 1).await;
    assert_eq!(store.event_count().await.expect("event count"), 2);
}

#[tokio::test]
async fn canonical_create_retry_is_semantic_and_payload_exact() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let intent = canonical_project_intent("/workspace/idempotency", "Project", 0);
    let first = store.create(intent.clone()).await.expect("first command");
    let exact_retry = store.create(intent.clone()).await.expect("exact retry");
    assert_eq!(exact_retry, first);
    assert_eq!(store.event_count().await.expect("event count"), 1);

    let mut conflict = intent;
    conflict.title = Title::normalize("Changed payload").expect("changed title");
    assert!(matches!(
        store.create(conflict).await,
        Err(CoordinationStoreError::CorruptLedger { .. })
    ));

    store
        .create(canonical_project_intent(
            "/workspace/other-idempotency",
            "Project",
            0,
        ))
        .await
        .expect("same semantic request is valid in another workspace");
}

#[tokio::test]
async fn concurrent_exact_retry_appends_one_event() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let intent = canonical_project_intent("/workspace/concurrent", "Project", 0);
    let (left, right) = tokio::join!(store.create(intent.clone()), store.create(intent));
    assert_eq!(left.expect("left"), right.expect("right"));
    assert_eq!(store.event_count().await.expect("event count"), 1);
}

#[tokio::test]
async fn pre_commit_interruption_rolls_back_receipt_and_replays_cleanly() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let intent = canonical_project_intent("/workspace/interrupted-before-commit", "Project", 0);
    let actor_provenance = intent.actor_provenance.clone();
    let actor_repository = intent.actor_repository.clone();
    let request_key = intent.request_key.clone();

    let error = with_interruption(
        MutationClassification::CreateHierarchy,
        InterruptionPoint::BeforeCommit,
        store.create(intent.clone()),
    )
    .await
    .expect_err("pre-commit failpoint must interrupt create");
    assert!(matches!(error, CoordinationStoreError::Backend(_)));
    assert_eq!(store.event_count().await.expect("event count"), 0);
    assert!(
        store
            .create_receipt(&actor_provenance, &actor_repository, &request_key,)
            .await
            .expect("receipt read")
            .is_none()
    );

    let committed = store.create(intent).await.expect("retry commits once");
    assert_eq!(store.event_count().await.expect("event count"), 1);
    let before_replay = projection_bytes(&store).await;
    store.rebuild_projections().await.expect("replay");
    assert_eq!(projection_bytes(&store).await, before_replay);
    assert_eq!(committed.path, "P01");
}

#[tokio::test]
async fn committed_but_unacknowledged_retry_returns_the_durable_receipt() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let intent = canonical_project_intent("/workspace/interrupted-after-commit", "Project", 0);

    let error = with_interruption(
        MutationClassification::CreateHierarchy,
        InterruptionPoint::AfterCommitBeforeAcknowledge,
        store.create(intent.clone()),
    )
    .await
    .expect_err("post-commit failpoint must withhold acknowledgement");
    assert!(matches!(error, CoordinationStoreError::Backend(_)));
    assert_eq!(store.event_count().await.expect("event count"), 1);

    let retry = store
        .create(intent)
        .await
        .expect("exact retry reads receipt");
    assert_eq!(retry.path, "P01");
    assert_eq!(store.event_count().await.expect("event count"), 1);
    let before_replay = projection_bytes(&store).await;
    store.rebuild_projections().await.expect("replay");
    assert_eq!(projection_bytes(&store).await, before_replay);
}

#[tokio::test]
async fn workspace_bootstrap_initializes_issue_cursor_zero_atomically() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let interrupted = canonical_project_intent(
        "/workspace/issue-cursor-interrupted",
        "Interrupted project",
        0,
    );

    with_interruption(
        MutationClassification::CreateHierarchy,
        InterruptionPoint::BeforeCommit,
        store.create(interrupted),
    )
    .await
    .expect_err("workspace bootstrap interruption");

    let connection = store.database.connect().expect("bootstrap readback");
    assert_eq!(
        extension_workspace_counts(&connection, None).await,
        [0, 0, 0, 0, 0, 0, 0],
        "a failed bootstrap must publish no issue metadata or other extension row"
    );
    assert_eq!(
        optional_i64(
            &connection,
            "SELECT COUNT(*) FROM coordination_workspace_projection",
            Vec::new(),
        )
        .await,
        Some(0),
        "a failed bootstrap must publish no workspace projection"
    );

    let workspace_id =
        canonical_project(&store, "/workspace/issue-cursor", "Cursor project", 0).await;
    assert_eq!(
        optional_i64(
            &connection,
            "SELECT issue_cursor FROM coordination_issue_metadata WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await,
        Some(0),
        "workspace bootstrap must atomically seed exactly one zero issue cursor"
    );
}

#[tokio::test]
async fn projection_rebuild_reseeds_zero_issue_cursor_for_every_workspace() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let first = canonical_project(&store, "/workspace/rebuild-first", "First", 0).await;
    let second = canonical_project(&store, "/workspace/rebuild-second", "Second", 0).await;
    let connection = store.database.connect().expect("rebuild fixture");
    insert_issue_fixture(&connection, &first, 7).await;
    connection
        .sql_execute(
            "UPDATE coordination_issue_metadata SET issue_cursor = 9 WHERE workspace_id = ?",
            vec![Value::Text(second.to_string())],
        )
        .await
        .expect("second issue cursor fixture");

    store
        .rebuild_projections()
        .await
        .expect("projection rebuild");

    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, issue_cursor
             FROM coordination_issue_metadata
             ORDER BY workspace_id",
            Vec::<Value>::new(),
        )
        .await
        .expect("rebuilt cursor query");
    let mut cursors = Vec::new();
    while let Some(row) = rows.next().await.expect("rebuilt cursor row") {
        cursors.push((
            row.get::<String>(0).expect("rebuilt workspace"),
            row.get::<i64>(1).expect("rebuilt cursor"),
        ));
    }
    assert_eq!(
        cursors,
        [(first.to_string(), 0), (second.to_string(), 0)]
            .into_iter()
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .collect::<Vec<_>>(),
        "rebuild must derive one zero cursor from every replayed workspace"
    );
    assert_eq!(
        extension_workspace_counts(&connection, Some(&first)).await,
        [0, 0, 0, 1, 0, 0, 0],
        "rebuild must clear projection-only extension state before later event replay"
    );
}

#[tokio::test]
async fn workspace_purge_removes_all_extension_rows_and_receipts() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = canonical_project(&store, "/workspace/purge-v7", "Purge v7", 0).await;
    let connection = store.database.connect().expect("purge fixture");
    insert_extension_fixture(&connection, &workspace_id, 3).await;
    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [1, 1, 1, 1, 1, 1, 1],
        "fixture must populate every v7 extension relation"
    );

    store
        .purge_workspace(&workspace_id)
        .await
        .expect("workspace purge");

    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [0, 0, 0, 0, 0, 0, 0],
        "purge must remove every reauthoring and issue row"
    );
}

#[tokio::test]
async fn purged_workspace_reincarnation_starts_issue_cursor_at_zero() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = "/workspace/reincarnated-v7";
    let old_workspace = canonical_project(&store, repository, "Old project", 0).await;
    let connection = store.database.connect().expect("reincarnation fixture");
    insert_extension_fixture(&connection, &old_workspace, 12).await;

    store
        .purge_workspace(&old_workspace)
        .await
        .expect("old workspace purge");
    let new_workspace = canonical_project(&store, repository, "New project", 0).await;

    assert_ne!(
        new_workspace, old_workspace,
        "reincarnation owns a fresh identity"
    );
    assert_eq!(
        extension_workspace_counts(&connection, Some(&old_workspace)).await,
        [0, 0, 0, 0, 0, 0, 0],
        "the new incarnation must not resolve old sessions, issues, history, or receipts"
    );
    assert_eq!(
        extension_workspace_counts(&connection, Some(&new_workspace)).await,
        [0, 0, 0, 1, 0, 0, 0],
        "the new incarnation must start with only its zero issue cursor"
    );
    assert_eq!(
        optional_i64(
            &connection,
            "SELECT issue_cursor FROM coordination_issue_metadata WHERE workspace_id = ?",
            vec![Value::Text(new_workspace.to_string())],
        )
        .await,
        Some(0)
    );
}

#[tokio::test]
async fn extension_projection_maintenance_rolls_back_as_one_boundary() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = canonical_project(&store, "/workspace/rollback-v7", "Rollback", 0).await;
    let connection = store.database.connect().expect("rollback fixture");
    insert_extension_fixture(&connection, &workspace_id, 4).await;

    with_interruption(
        MutationClassification::LifecyclePurgeWorkspace,
        InterruptionPoint::BeforeCommit,
        store.purge_workspace(&workspace_id),
    )
    .await
    .expect_err("purge interruption");

    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [1, 1, 1, 1, 1, 1, 1],
        "an interrupted purge must retain the complete extension projection"
    );
    assert_eq!(
        optional_i64(
            &connection,
            "SELECT COUNT(*) FROM coordination_workspace_projection WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await,
        Some(1),
        "extension rows and workspace state must roll back together"
    );

    store
        .purge_workspace(&workspace_id)
        .await
        .expect("purge retry");
    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [0, 0, 0, 0, 0, 0, 0]
    );
}

#[tokio::test]
async fn repeated_repository_creation_reuses_one_workspace() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = "/test/repositories/shared";
    let first_workspace = canonical_project(&store, repository, "First project", 0).await;
    let second_workspace = canonical_project(&store, repository, "Second project", 1).await;
    assert_eq!(first_workspace, second_workspace);
    assert_eq!(store.event_count().await.expect("event count"), 2);
    let snapshot = store.snapshot().await.expect("snapshot");
    assert_eq!(snapshot.workspaces().len(), 1);
    assert_eq!(snapshot.workspaces()[0].workspace_id(), &first_workspace);
    let runtime = store
        .workspace_for_repository(repository)
        .await
        .expect("runtime read")
        .expect("runtime binding");
    assert_eq!(runtime.workspace_id(), &first_workspace);
}

#[tokio::test]
async fn projection_rebuild_is_byte_equivalent_without_external_state() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    canonical_projects(
        &store,
        "/workspace/shared",
        &["Reserved project", "Coordination plane"],
    )
    .await;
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
                Err(CoordinationStoreError::CorruptLedger {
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
                Err(CoordinationStoreError::CorruptLedger { sequence: 2, .. })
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
        Err(CoordinationStoreError::CorruptLedger { sequence: 2, .. })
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
        ("kind", Value::Text("bootstrap_imported".to_owned())),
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
                Err(CoordinationStoreError::CorruptLedger { sequence, .. }) if sequence == 2 || field == "sequence" && sequence == 3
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
        Err(CoordinationStoreError::CorruptLedger { sequence: 2, .. })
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
                Err(CoordinationStoreError::CorruptLedger { sequence: 2, .. })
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
        Err(CoordinationStoreError::CorruptLedger { sequence: 2, .. })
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
                Err(CoordinationStoreError::CorruptLedger { sequence: 2, .. })
            ),
            "payload field {field} was admitted during replay"
        );
        assert_eq!(projection_bytes(&store).await, before);
    }
}

#[tokio::test]
async fn base_catalog_and_storage_contract_survives_v7_extension() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("v7 store");
    let connection = store.database.connect().expect("catalog connection");
    let metadata = text_pairs(
        &connection,
        "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
    )
    .await;
    assert_eq!(metadata.len(), 2, "v7 has exactly two metadata rows");
    assert_eq!(
        metadata[0],
        (
            "schema_contract_digest".to_owned(),
            catalog_digest(&connection).await
        )
    );
    assert_eq!(
        metadata[1],
        (
            "schema_identity".to_owned(),
            "surgeist-agent:coordination:v7".to_owned()
        )
    );
    assert_eq!(store.schema_tables().await.expect("schema tables"), TABLES);

    let catalog = schema_description(&connection).await;
    let names = catalog
        .iter()
        .map(|(object_type, name, table, _)| (object_type.as_str(), name.as_str(), table.as_str()))
        .collect::<Vec<_>>();
    for expected in [
        (
            "index",
            "coordination_allocation_next",
            "coordination_allocation_history",
        ),
        (
            "table",
            "coordination_allocation_history",
            "coordination_allocation_history",
        ),
        (
            "table",
            "coordination_create_receipts",
            "coordination_create_receipts",
        ),
        (
            "table",
            "coordination_import_receipts",
            "coordination_import_receipts",
        ),
        (
            "table",
            "coordination_planning_review_report_findings",
            "coordination_planning_review_report_findings",
        ),
        (
            "table",
            "coordination_workspace_cursor",
            "coordination_workspace_cursor",
        ),
        (
            "trigger",
            "coordination_allocation_history_no_delete",
            "coordination_allocation_history",
        ),
        (
            "trigger",
            "coordination_allocation_history_no_update",
            "coordination_allocation_history",
        ),
        (
            "trigger",
            "coordination_create_receipts_no_delete",
            "coordination_create_receipts",
        ),
        (
            "trigger",
            "coordination_create_receipts_no_update",
            "coordination_create_receipts",
        ),
        (
            "trigger",
            "coordination_import_receipts_no_delete",
            "coordination_import_receipts",
        ),
        (
            "trigger",
            "coordination_import_receipts_no_update",
            "coordination_import_receipts",
        ),
        (
            "index",
            "coordination_planning_review_report_findings_workspace_evidence",
            "coordination_planning_review_report_findings",
        ),
        (
            "index",
            "coordination_planning_review_report_findings_workspace_finding",
            "coordination_planning_review_report_findings",
        ),
        (
            "trigger",
            "coordination_planning_review_report_findings_no_delete",
            "coordination_planning_review_report_findings",
        ),
        (
            "trigger",
            "coordination_planning_review_report_findings_no_update",
            "coordination_planning_review_report_findings",
        ),
    ] {
        assert!(
            names.contains(&expected),
            "missing retained base object {expected:?}"
        );
    }
    let event_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_events")
        .expect("event table catalog entry")
        .3;
    assert!(event_sql.contains("AND allocation_cursor IS NOT NULL"));
    assert!(!event_sql.contains("workspace_created"));
    assert!(!event_sql.contains("project_registered"));
    let entity_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_entity_projection")
        .expect("entity table catalog entry")
        .3;
    assert!(entity_sql.contains("owner_key TEXT NOT NULL"));
    assert!(!entity_sql.contains("owner_key TEXT NOT NULL DEFAULT"));
    let report_association_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_planning_review_report_findings")
        .expect("report association table catalog entry")
        .3;
    for exact_constraint in [
        "PRIMARY KEY (evidence_id, ordinal)",
        "UNIQUE (evidence_id, finding_id)",
        "UNIQUE (finding_id)",
        "CHECK (ordinal BETWEEN 1 AND 64)",
    ] {
        assert!(
            report_association_sql.contains(exact_constraint),
            "report association table is missing {exact_constraint}"
        );
    }
    let mut rows = connection
        .sql_query(
            "SELECT name, type, \"notnull\", pk
             FROM pragma_table_info('coordination_planning_review_report_findings')
             ORDER BY cid",
            Vec::<Value>::new(),
        )
        .await
        .expect("report association columns");
    let mut columns = Vec::new();
    while let Some(row) = rows.next().await.expect("report association column row") {
        columns.push((
            row.get::<String>(0).expect("column name"),
            row.get::<String>(1).expect("column type"),
            row.get::<i64>(2).expect("column nullability"),
            row.get::<i64>(3).expect("column primary-key ordinal"),
        ));
    }
    assert_eq!(
        columns,
        [
            ("workspace_id".to_owned(), "TEXT".to_owned(), 1, 0),
            ("evidence_id".to_owned(), "TEXT".to_owned(), 1, 1),
            ("finding_id".to_owned(), "TEXT".to_owned(), 1, 0),
            ("ordinal".to_owned(), "INTEGER".to_owned(), 1, 1),
        ]
    );
}

#[tokio::test]
async fn exact_v7_catalog_contains_bounded_extension_storage() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("v7 store");
    let connection = store.database.connect().expect("catalog connection");
    let metadata = text_pairs(
        &connection,
        "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
    )
    .await;
    assert_eq!(
        metadata,
        [
            (
                "schema_contract_digest".to_owned(),
                "sha256:7063e729b54fe0b53e255872e944299ecee145b40117b37f7fb1a26dd14d3124"
                    .to_owned(),
            ),
            (
                "schema_identity".to_owned(),
                "surgeist-agent:coordination:v7".to_owned(),
            ),
        ]
    );
    assert_eq!(metadata[0].1, catalog_digest(&connection).await);

    let catalog = schema_description(&connection).await;
    let names = catalog
        .iter()
        .map(|(object_type, name, table, _)| (object_type.as_str(), name.as_str(), table.as_str()))
        .collect::<Vec<_>>();
    for table in [
        "coordination_parent_reauthoring_projection",
        "coordination_parent_reauthoring_entities",
        "coordination_parent_reauthoring_receipts",
        "coordination_issue_metadata",
        "coordination_issues",
        "coordination_issue_history",
        "coordination_issue_receipts",
    ] {
        assert!(
            names.contains(&("table", table, table)),
            "missing exact v7 relation {table}"
        );
    }
    for (object_type, name, table) in [
        (
            "index",
            "coordination_parent_reauthoring_active_project",
            "coordination_parent_reauthoring_projection",
        ),
        (
            "index",
            "coordination_parent_reauthoring_parent_generation",
            "coordination_parent_reauthoring_projection",
        ),
        (
            "index",
            "coordination_parent_reauthoring_entities_session",
            "coordination_parent_reauthoring_entities",
        ),
        ("index", "coordination_issues_scope", "coordination_issues"),
        (
            "index",
            "coordination_issues_state_priority",
            "coordination_issues",
        ),
        (
            "index",
            "coordination_issues_canonical_order",
            "coordination_issues",
        ),
        (
            "index",
            "coordination_issue_history_revisions",
            "coordination_issue_history",
        ),
        (
            "trigger",
            "coordination_parent_reauthoring_receipts_no_update",
            "coordination_parent_reauthoring_receipts",
        ),
        (
            "trigger",
            "coordination_parent_reauthoring_receipts_no_delete",
            "coordination_parent_reauthoring_receipts",
        ),
        (
            "trigger",
            "coordination_issue_history_no_update",
            "coordination_issue_history",
        ),
        (
            "trigger",
            "coordination_issue_history_no_delete",
            "coordination_issue_history",
        ),
        (
            "trigger",
            "coordination_issue_receipts_no_update",
            "coordination_issue_receipts",
        ),
        (
            "trigger",
            "coordination_issue_receipts_no_delete",
            "coordination_issue_receipts",
        ),
    ] {
        assert!(
            names.contains(&(object_type, name, table)),
            "missing exact v7 object {object_type}:{name}:{table}"
        );
    }

    let planning_columns = text_pairs(
        &connection,
        "SELECT name, type
         FROM pragma_table_info('coordination_project_planning_projection')
         WHERE name IN ('candidate_origin', 'resume_stage')
         ORDER BY cid",
    )
    .await;
    assert_eq!(
        planning_columns,
        [
            ("candidate_origin".to_owned(), "TEXT".to_owned()),
            ("resume_stage".to_owned(), "TEXT".to_owned()),
        ]
    );
}

#[tokio::test]
async fn extension_storage_rejects_invalid_domains_and_immutable_row_mutation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("v7 store");
    store
        .execute_test_sql(
            "INSERT INTO coordination_parent_reauthoring_projection (
                workspace_id, project_entity_id, parent_entity_id, session_id,
                parent_path, parent_kind, generation, accepted_snapshot_id,
                accepted_snapshot_digest, interrupted_stage, author_action_id,
                state, opened_sequence, last_sequence
             ) VALUES (
                'workspace-1', 'project-1', 'parent-1', 'session-1',
                'P01/I01/S01/C01', 'cycle', 1, 'snapshot-1', 'sha256:snapshot-1',
                'complete', 'action-1', 'authoring', 1, 1
             );
             INSERT INTO coordination_parent_reauthoring_entities (
                workspace_id, session_id, entity_id, canonical_path, entity_kind,
                creation_sequence
             ) VALUES (
                'workspace-1', 'session-1', 'entity-1',
                'P01/I01/S01/C01/T02', 'task', 2
             );
             INSERT INTO coordination_parent_reauthoring_receipts (
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, parent_entity_id, session_id, event_id, event_sequence,
                workspace_sequence, result_json
             ) VALUES (
                'actor-1', 'actor-incarnation-1', 'reopen-request-1', 'workspace-1',
                'incarnation-1', 'parent-1', 'session-1', 'event-1', 1, 1, '{}'
             );
             INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
             VALUES ('workspace-1', 1);
             INSERT INTO coordination_issues (
                issue_id, workspace_id, entity_id, canonical_path, entity_kind,
                title, detail, priority, state, revision, comment_count,
                created_sequence, updated_sequence
             ) VALUES (
                '00000000-0000-7000-8000-000000000001', 'workspace-1', 'entity-1',
                'P01/I01/S01/C01/T02', 'task', 'Issue title', 'Issue detail',
                'normal', 'open', 1, 0, 2, 2
             );
             INSERT INTO coordination_issue_history (
                issue_id, revision, workspace_id, operation, actor_workspace_id,
                actor_incarnation, event_id, event_sequence, workspace_sequence,
                payload_json, resulting_priority, resulting_state
             ) VALUES (
                '00000000-0000-7000-8000-000000000001', 1, 'workspace-1',
                'created', 'actor-1', 'actor-incarnation-1', 'event-2', 2, 2,
                '{}', 'normal', 'open'
             );
             INSERT INTO coordination_issue_receipts (
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, event_id, issue_id, operation, result_json
             ) VALUES (
                'actor-1', 'actor-incarnation-1', 'issue-request-1', 'workspace-1',
                'incarnation-1', 'event-2',
                '00000000-0000-7000-8000-000000000001', 'create', '{}'
             );",
        )
        .await
        .expect("valid bounded extension rows");

    for invalid in [
        "INSERT INTO coordination_parent_reauthoring_projection
             SELECT workspace_id, project_entity_id, 'parent-invalid-kind', 'session-invalid-kind',
                    'P01/I01/S01/C02', 'task', 1, accepted_snapshot_id,
                    accepted_snapshot_digest, interrupted_stage, 'action-invalid-kind',
                    'resumed', 2, 2
             FROM coordination_parent_reauthoring_projection WHERE session_id = 'session-1';",
        "INSERT INTO coordination_parent_reauthoring_projection
             SELECT workspace_id, project_entity_id, 'parent-zero-generation',
                    'session-zero-generation', 'P01/I01/S01/C05', 'cycle', 0,
                    accepted_snapshot_id, accepted_snapshot_digest, interrupted_stage,
                    'action-zero-generation', 'resumed', 2, 2
             FROM coordination_parent_reauthoring_projection WHERE session_id = 'session-1';",
        "INSERT INTO coordination_parent_reauthoring_projection
             SELECT workspace_id, project_entity_id, 'parent-invalid-state', 'session-invalid-state',
                    'P01/I01/S01/C03', 'cycle', 1, accepted_snapshot_id,
                    accepted_snapshot_digest, interrupted_stage, 'action-invalid-state',
                    'invalid', 2, 2
             FROM coordination_parent_reauthoring_projection WHERE session_id = 'session-1';",
        "INSERT INTO coordination_parent_reauthoring_projection
             SELECT workspace_id, project_entity_id, 'parent-second-active', 'session-second-active',
                    'P01/I01/S01/C04', 'cycle', 1, accepted_snapshot_id,
                    accepted_snapshot_digest, interrupted_stage, 'action-second-active',
                    'candidate_review', 2, 2
             FROM coordination_parent_reauthoring_projection WHERE session_id = 'session-1';",
        "INSERT INTO coordination_parent_reauthoring_entities
             (workspace_id, session_id, entity_id, canonical_path, entity_kind, creation_sequence)
         VALUES ('workspace-1', 'session-1', 'entity-invalid-kind', 'P01/X01', 'unknown', 2);",
        "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
         VALUES ('workspace-negative', -1);",
        "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
         VALUES ('workspace-overflow', 9223372036854775808);",
        "INSERT INTO coordination_issues
             (issue_id, workspace_id, entity_id, canonical_path, entity_kind, title, detail,
              priority, state, revision, comment_count, created_sequence, updated_sequence)
         VALUES ('issue-invalid-kind', 'workspace-1', 'entity-1', 'P01', 'unknown',
                 'Title', 'Detail', 'normal', 'open', 1, 0, 1, 1);",
        "INSERT INTO coordination_issues
             (issue_id, workspace_id, entity_id, canonical_path, entity_kind, title, detail,
              priority, state, revision, comment_count, created_sequence, updated_sequence)
         VALUES ('issue-invalid-priority', 'workspace-1', 'entity-1', 'P01', 'project',
                 'Title', 'Detail', 'urgent', 'open', 1, 0, 1, 1);",
        "INSERT INTO coordination_issues
             (issue_id, workspace_id, entity_id, canonical_path, entity_kind, title, detail,
              priority, state, revision, comment_count, created_sequence, updated_sequence)
         VALUES ('issue-invalid-state', 'workspace-1', 'entity-1', 'P01', 'project',
                 'Title', 'Detail', 'normal', 'invalid', 1, 0, 1, 1);",
        "INSERT INTO coordination_issues
             (issue_id, workspace_id, entity_id, canonical_path, entity_kind, title, detail,
              priority, state, revision, comment_count, created_sequence, updated_sequence)
         VALUES ('issue-zero-revision', 'workspace-1', 'entity-1', 'P01', 'project',
                 'Title', 'Detail', 'normal', 'open', 0, 0, 1, 1);",
        "INSERT INTO coordination_issue_history
             (issue_id, revision, workspace_id, operation, actor_workspace_id,
              actor_incarnation, event_id, event_sequence, workspace_sequence,
              payload_json, resulting_priority, resulting_state)
         VALUES ('issue-invalid-operation', 1, 'workspace-1', 'invalid', 'actor-1',
                 'actor-incarnation-1', 'event-invalid-operation', 1, 1, '{}',
                 'normal', 'open');",
        "INSERT INTO coordination_issue_history
             (issue_id, revision, workspace_id, operation, actor_workspace_id,
              actor_incarnation, event_id, event_sequence, workspace_sequence,
              payload_json, resulting_priority, resulting_state)
         VALUES ('issue-invalid-sequence', 1, 'workspace-1', 'created', 'actor-1',
                 'actor-incarnation-1', 'event-invalid-sequence', 0, 1, '{}',
                 'normal', 'open');",
        "INSERT INTO coordination_issue_history
             SELECT issue_id, revision, workspace_id, operation, actor_workspace_id,
                    actor_incarnation, 'event-duplicate-revision', 3, 3, payload_json,
                    resulting_priority, resulting_state
             FROM coordination_issue_history
             WHERE issue_id = '00000000-0000-7000-8000-000000000001';",
        "INSERT INTO coordination_parent_reauthoring_receipts
             SELECT actor_workspace_id, actor_incarnation, request_key, workspace_id,
                    incarnation, parent_entity_id, session_id, 'event-duplicate-reopen-receipt',
                    3, 3, result_json
             FROM coordination_parent_reauthoring_receipts
             WHERE request_key = 'reopen-request-1';",
        "UPDATE coordination_parent_reauthoring_receipts
         SET result_json = '{\"changed\":true}' WHERE request_key = 'reopen-request-1';",
        "DELETE FROM coordination_parent_reauthoring_receipts
         WHERE request_key = 'reopen-request-1';",
        "UPDATE coordination_issue_history SET payload_json = '{\"changed\":true}'
         WHERE issue_id = '00000000-0000-7000-8000-000000000001';",
        "DELETE FROM coordination_issue_history
         WHERE issue_id = '00000000-0000-7000-8000-000000000001';",
        "UPDATE coordination_issue_receipts SET result_json = '{\"changed\":true}'
         WHERE request_key = 'issue-request-1';",
        "DELETE FROM coordination_issue_receipts WHERE request_key = 'issue-request-1';",
        "INSERT INTO coordination_issue_receipts
             SELECT actor_workspace_id, actor_incarnation, request_key, workspace_id,
                    incarnation, 'event-duplicate-issue-receipt', issue_id, operation,
                    result_json
             FROM coordination_issue_receipts WHERE request_key = 'issue-request-1';",
        "INSERT INTO coordination_issue_receipts
             (actor_workspace_id, actor_incarnation, request_key, workspace_id,
              incarnation, event_id, issue_id, operation, result_json)
         VALUES ('actor-1', 'actor-incarnation-1', 'issue-request-invalid-operation',
                 'workspace-1', 'incarnation-1', 'event-invalid-receipt-operation',
                 '00000000-0000-7000-8000-000000000001', 'invalid', '{}');",
    ] {
        assert!(
            store.execute_test_sql(invalid).await.is_err(),
            "invalid extension storage mutation succeeded: {invalid}"
        );
    }

    store
        .execute_test_sql(
            "INSERT INTO coordination_purge_guard (workspace_id) VALUES ('workspace-1');
             DELETE FROM coordination_parent_reauthoring_receipts
             WHERE request_key = 'reopen-request-1';
             DELETE FROM coordination_issue_history
             WHERE issue_id = '00000000-0000-7000-8000-000000000001';
             DELETE FROM coordination_issue_receipts WHERE request_key = 'issue-request-1';",
        )
        .await
        .expect("workspace purge guard permits immutable extension row deletion");
}

#[tokio::test]
async fn review_report_association_rejects_invalid_links_and_mutation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("v6 store");
    store
        .execute_test_sql(
            "INSERT INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES
                ('finding-1', 'workspace-1', 'planning', 'snapshot-1', NULL, NULL,
                 NULL, 'high', 'first', 'first detail', 'open', 1, NULL),
                ('finding-2', 'workspace-1', 'planning', 'snapshot-1', NULL, NULL,
                 NULL, 'medium', 'second', 'second detail', 'open', 1, NULL),
                ('finding-implementation', 'workspace-1', 'implementation', 'snapshot-1', NULL,
                 NULL, NULL, 'high', 'implementation', 'implementation detail', 'open', 1, NULL),
                ('finding-cross-snapshot', 'workspace-1', 'planning', 'snapshot-2', NULL, NULL,
                 NULL, 'high', 'cross snapshot', 'cross snapshot detail', 'open', 1, NULL),
                ('finding-other', 'workspace-2', 'planning', 'snapshot-2', NULL, NULL,
                 NULL, 'low', 'other', 'other detail', 'open', 1, NULL);
             INSERT INTO coordination_planning_review_evidence (
                evidence_id, workspace_id, snapshot_id, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES
                ('evidence-1', 'workspace-1', 'snapshot-1', 'changes_requested', 1, NULL),
                ('evidence-2', 'workspace-1', 'snapshot-1', 'changes_requested', 1, NULL),
                ('evidence-clean', 'workspace-1', 'snapshot-1', 'clean', 1, NULL),
                ('evidence-other', 'workspace-2', 'snapshot-2', 'changes_requested', 1, NULL);
             INSERT INTO coordination_planning_review_report_findings (
                workspace_id, evidence_id, finding_id, ordinal
             ) VALUES ('workspace-1', 'evidence-1', 'finding-1', 1);",
        )
        .await
        .expect("valid report association");

    for invalid in [
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-clean', 'finding-2', 1);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-2', 'finding-implementation', 1);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-2', 'finding-cross-snapshot', 1);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'missing-evidence', 'finding-2', 2);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-1', 'missing-finding', 2);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-2', 'evidence-1', 'finding-other', 2);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-1', 'finding-2', 0);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-1', 'finding-2', 65);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-1', 'finding-2', 1);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-1', 'finding-1', 2);",
        "INSERT INTO coordination_planning_review_report_findings
             (workspace_id, evidence_id, finding_id, ordinal)
         VALUES ('workspace-1', 'evidence-2', 'finding-1', 1);",
        "UPDATE coordination_planning_review_report_findings
         SET ordinal = 2 WHERE finding_id = 'finding-1';",
        "DELETE FROM coordination_planning_review_report_findings
         WHERE finding_id = 'finding-1';",
    ] {
        assert!(
            store.execute_test_sql(invalid).await.is_err(),
            "invalid report association mutation succeeded: {invalid}"
        );
    }

    store
        .execute_test_sql(
            "INSERT INTO coordination_purge_guard (workspace_id) VALUES ('workspace-1');
             DELETE FROM coordination_planning_review_report_findings
             WHERE finding_id = 'finding-1';",
        )
        .await
        .expect("guarded purge can delete report associations");
}

#[tokio::test]
async fn current_project_projection_freezes_complete_execution_binding() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("current store");
    let connection = store.database.connect().expect("catalog connection");
    let mut rows = connection
        .sql_query(
            "SELECT name
             FROM pragma_table_info('coordination_project_repository_projection')
             ORDER BY cid",
            Vec::<Value>::new(),
        )
        .await
        .expect("project execution-binding columns");
    let mut columns = Vec::new();
    while let Some(row) = rows.next().await.expect("project binding column row") {
        columns.push(row.get::<String>(0).expect("project binding column"));
    }
    assert_eq!(
        columns,
        [
            "project_entity_id",
            "repository_id",
            "execution_workspace_id",
            "execution_incarnation",
            "execution_provenance_key",
        ],
        "the current schema must persist the replayable execution identity as one projection value"
    );
}

#[tokio::test]
async fn canonical_v5_payloads_replay_without_legacy_variants() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = canonical_projects(
        &store,
        "/workspace/project",
        &["Reserved project", "Project"],
    )
    .await;

    let payloads = [
        serde_json::from_str::<serde_json::Value>(
            &store.event_payload(1).await.expect("bootstrap payload"),
        )
        .expect("bootstrap payload JSON"),
        serde_json::from_str::<serde_json::Value>(
            &store.event_payload(2).await.expect("entity payload"),
        )
        .expect("entity payload JSON"),
    ];
    let identities = payloads
        .iter()
        .map(|payload| {
            payload["planning_event"]
                .as_str()
                .expect("canonical planning event identity")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        identities,
        ["canonical_entity_created", "canonical_entity_created"]
    );
    assert!(
        payloads.iter().all(|payload| {
            let rendered = payload.to_string();
            !rendered.contains("workspace_created") && !rendered.contains("project_registered")
        }),
        "canonical v5 payloads must not emit legacy event identities"
    );

    let before = projection_bytes(&store).await;
    store
        .rebuild_projections()
        .await
        .expect("canonical v5 ledger rebuild");
    assert_eq!(projection_bytes(&store).await, before);
    assert_eq!(allocation_cursor(&store, &workspace_id).await, 2);

    for (sequence, legacy_identity) in [(1, "workspace_created"), (2, "project_registered")] {
        let legacy_store = store_with_project().await;
        let before = projection_bytes(&legacy_store).await;
        let mut payload = serde_json::from_str::<serde_json::Value>(
            &legacy_store
                .event_payload(sequence)
                .await
                .expect("canonical event payload"),
        )
        .expect("canonical event payload JSON");
        payload["event"] = serde_json::json!(legacy_identity);
        legacy_store
            .replace_event_payload(
                sequence,
                serde_json::to_string(&payload).expect("legacy payload JSON"),
            )
            .await
            .expect("replace payload identity");
        assert!(
            matches!(
                legacy_store.rebuild_projections().await,
                Err(CoordinationStoreError::CorruptLedger {
                    sequence: observed,
                    ..
                }) if observed == sequence
            ),
            "legacy payload identity {legacy_identity} was admitted during replay"
        );
        assert_eq!(projection_bytes(&legacy_store).await, before);
    }
}

#[tokio::test]
async fn owner_scoped_allocation_history_never_reuses_codes() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = CanonicalRepositoryRoot::normalize("/workspace/projects").expect("repository");
    let workspace_id = store
        .import_test_packet(
            strict_packet(
                "P02",
                vec![project_entry("P02"), child_entry("P02/I01", "Initiative")],
                vec![("P01", "archived")],
            ),
            repository.clone(),
        )
        .await
        .expect("first project import");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                strict_packet(
                    "P03",
                    vec![project_entry("P03"), child_entry("P03/I01", "Initiative")],
                    Vec::new(),
                ),
                repository,
            ),
        ))
        .await
        .expect("second project import");

    let connection = store.database.connect().expect("history connection");
    let mut rows = connection
        .sql_query(
            "SELECT history.owner_key, history.owner_entity_id, history.kind,
                    history.numeric_code, history.canonical_path
             FROM coordination_allocation_history history
             WHERE history.workspace_id = ?
               AND history.canonical_path IN ('P02', 'P03', 'P02/I01', 'P03/I01')
             ORDER BY history.canonical_path",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("allocation history query");
    let mut history = Vec::new();
    while let Some(row) = rows.next().await.expect("allocation history row") {
        history.push((
            row.get::<String>(0).expect("owner key"),
            row.get::<Option<String>>(1).expect("owner entity"),
            row.get::<String>(2).expect("kind"),
            row.get::<i64>(3).expect("numeric code"),
            row.get::<String>(4).expect("canonical path"),
        ));
    }
    assert_eq!(history.len(), 4);
    let initiatives = history
        .iter()
        .filter(|(_, _, kind, _, _)| kind == "initiative")
        .collect::<Vec<_>>();
    assert_eq!(initiatives.len(), 2);
    assert_eq!(initiatives[0].3, 1);
    assert_eq!(initiatives[1].3, 1);
    assert_ne!(initiatives[0].0, initiatives[1].0);
    assert_eq!(initiatives[0].1.as_ref(), Some(&initiatives[0].0));
    assert_eq!(initiatives[1].1.as_ref(), Some(&initiatives[1].0));
    assert!(
        history
            .iter()
            .filter(|(_, _, kind, _, _)| kind == "project")
            .all(|(owner, owner_entity, _, _, _)| owner == "workspace" && owner_entity.is_none())
    );

    let duplicate = connection
        .sql_execute(
            "INSERT INTO coordination_allocation_history (
                workspace_id, incarnation, owner_key, owner_entity_id, entity_id,
                kind, numeric_code, canonical_path, disposition, event_id, cursor
             )
             SELECT workspace_id, incarnation, owner_key, owner_entity_id, ?, kind,
                    numeric_code, 'P02/I02', disposition, ?, cursor
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND canonical_path = 'P02/I01'",
            vec![
                Value::Text(super::domain::EntityId::generate().to_string()),
                Value::Text(super::domain::EventId::generate().to_string()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await;
    assert!(
        duplicate.is_err(),
        "an owner cannot reuse an allocated code"
    );
    assert!(
        connection
            .sql_execute(
                "UPDATE coordination_allocation_history
                 SET disposition = 'archived'
                 WHERE workspace_id = ? AND canonical_path = 'P02/I01'",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await
            .is_err(),
        "allocation history is immutable"
    );
}

#[tokio::test]
async fn only_allocation_events_advance_workspace_cursor() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = CanonicalRepositoryRoot::normalize("/workspace/project").expect("repository");
    let workspace_id = canonical_projects(&store, repository.as_str(), &["Reserved project"]).await;
    let bootstrap_cursor = allocation_cursor(&store, &workspace_id).await;

    canonical_project(&store, repository.as_str(), "Project", bootstrap_cursor).await;
    let project_cursor = allocation_cursor(&store, &workspace_id).await;
    assert_eq!(project_cursor, bootstrap_cursor + 1);

    let connection = store.database.connect().expect("cursor connection");
    let mut rows = connection
        .sql_query(
            "SELECT event.allocation_cursor, history.cursor, receipt.result_cursor
             FROM coordination_allocation_history history
             JOIN coordination_events event ON event.event_id = history.event_id
             JOIN coordination_create_receipts receipt ON receipt.event_id = history.event_id
             WHERE history.workspace_id = ?
               AND history.canonical_path IN ('P01', 'P02')
             ORDER BY history.cursor",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("allocation effect query");
    let mut observed = Vec::new();
    while let Some(row) = rows.next().await.expect("allocation effect row") {
        observed.push((
            row.get::<i64>(0).expect("event cursor"),
            row.get::<i64>(1).expect("history cursor"),
            row.get::<i64>(2).expect("receipt cursor"),
        ));
    }
    assert_eq!(observed.len(), 2);
    assert!(
        observed
            .iter()
            .all(|(event, history, receipt)| event == history && history == receipt)
    );
    assert_eq!(
        u64::try_from(observed[1].0).expect("nonnegative cursor"),
        project_cursor
    );

    let packet = BootstrapPacket::from_entries(
        "P03-imported".to_owned(),
        HierarchyPath::parse("P03").expect("import project path"),
        vec![
            (
                "P03-imported-directive.md".to_owned(),
                b"# P03 Imported\n\n## 01. Objective\n\nImported atomically.\n".to_vec(),
            ),
            (
                "initiatives/P03-I01-child.md".to_owned(),
                b"# P03/I01 Child\n\n## 01. Objective\n\nImported with its parent.\n".to_vec(),
            ),
        ],
    )
    .expect("canonical import packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                project_cursor,
                packet,
                repository,
            ),
        ))
        .await
        .expect("bootstrap import");
    let import_cursor = allocation_cursor(&store, &workspace_id).await;
    assert_eq!(import_cursor, project_cursor + 1);
    store
        .rebuild_projections()
        .await
        .expect("valid multi-document import replay");
    assert_eq!(
        allocation_cursor(&store, &workspace_id).await,
        import_cursor
    );
    let mut import_rows = connection
        .sql_query(
            "SELECT receipt.expected_cursor, receipt.result_cursor,
                    event.allocation_cursor, history.cursor
             FROM coordination_import_receipts receipt
             JOIN coordination_events event ON event.event_id = receipt.event_id
             JOIN coordination_allocation_history history
               ON history.event_id = receipt.event_id
             WHERE receipt.workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("import effect query");
    let mut imported_allocations = 0;
    while let Some(import_row) = import_rows.next().await.expect("import effect row") {
        assert_eq!(
            u64::try_from(import_row.get::<i64>(0).expect("expected cursor"))
                .expect("nonnegative expected cursor"),
            project_cursor
        );
        for index in 1..=3 {
            assert_eq!(
                u64::try_from(import_row.get::<i64>(index).expect("import cursor"))
                    .expect("nonnegative import cursor"),
                import_cursor
            );
        }
        imported_allocations += 1;
    }
    assert_eq!(
        imported_allocations, 2,
        "one import cursor can own multiple allocation-history rows"
    );

    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace_id.clone(),
                3,
                HierarchyPath::parse("P02").expect("project path"),
                0,
            ),
        ))
        .await
        .expect("revision");
    assert_eq!(
        allocation_cursor(&store, &workspace_id).await,
        import_cursor,
        "revision publication is not an allocation"
    );

    let revision_cursor = optional_i64(
        &connection,
        "SELECT allocation_cursor
         FROM coordination_events
         WHERE kind = 'revision_published' AND workspace_id = ?
         LIMIT 1",
        vec![Value::Text(workspace_id.to_string())],
    )
    .await;
    assert_eq!(revision_cursor, None);
}

#[tokio::test]
async fn revision_paths_are_scoped_by_workspace() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let mut workspaces = Vec::new();
    for suffix in ["one", "two"] {
        let workspace_id = canonical_projects(
            &store,
            &format!("/workspace/{suffix}"),
            &["Reserved project", "Project"],
        )
        .await;
        store
            .execute(&NormalizedCommand::PublishRevision(
                NormalizedPublishRevision::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    2,
                    HierarchyPath::parse("P02").expect("project path"),
                    0,
                ),
            ))
            .await
            .expect("workspace-scoped V01");
        workspaces.push(workspace_id);
    }

    let revision_path = RevisionPath::parse("P02/V01").expect("revision path");
    let connection = store.database.connect().expect("revision connection");
    for workspace_id in &workspaces {
        let revision = load_revision_by_path(&connection, workspace_id, &revision_path)
            .await
            .expect("workspace-scoped revision");
        assert_eq!(revision.revision_path, revision_path);
    }
    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_document_revisions
             WHERE revision_path = 'P02/V01'",
            Vec::<Value>::new(),
        )
        .await
        .expect("revision count");
    assert_eq!(
        rows.next()
            .await
            .expect("revision count row")
            .expect("revision count")
            .get::<i64>(0)
            .expect("revision count value"),
        2
    );
}

#[tokio::test]
async fn valid_replay_preserves_parent_path_and_uuid() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = CanonicalRepositoryRoot::normalize("/workspace/project").expect("repository");
    let workspace_id = store
        .import_test_packet(
            strict_packet(
                "P02",
                vec![project_entry("P02"), child_entry("P02/I01", "Initiative")],
                vec![("P01", "archived")],
            ),
            repository,
        )
        .await
        .expect("initiative import");

    let connection = store.database.connect().expect("parent connection");
    let parent_id = entity_identity(&connection, &workspace_id, "P02").await;
    let payload = serde_json::from_str::<serde_json::Value>(
        &store.event_payload(1).await.expect("initiative payload"),
    )
    .expect("initiative payload JSON");
    assert_eq!(payload["documents"][1]["parent_path"], "P02");
    assert_eq!(payload["documents"][1]["parent_entity_id"], parent_id);

    store.rebuild_projections().await.expect("valid replay");
    let rebuilt = store.database.connect().expect("rebuilt connection");
    let mut rows = rebuilt
        .sql_query(
            "SELECT parent_entity_id, owner_key
             FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = 'P02/I01'",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("rebuilt parent query");
    let row = rows
        .next()
        .await
        .expect("rebuilt parent row")
        .expect("rebuilt initiative");
    assert_eq!(row.get::<String>(0).expect("parent identity"), parent_id);
    assert_eq!(row.get::<String>(1).expect("owner key"), parent_id);
}

#[test]
fn checked_paths_cover_full_u32_code_domain() {
    for path in [
        "P4294967295",
        "P4294967295/I4294967295",
        "P4294967295/I4294967295/S4294967295",
        "P4294967295/I4294967295/S4294967295/C4294967295",
        "P4294967295/I4294967295/S4294967295/C4294967295/T4294967295",
    ] {
        assert_eq!(
            HierarchyPath::parse(path)
                .expect("maximum code is valid")
                .to_string(),
            path
        );
    }
    for path in [
        "P4294967296",
        "P01/I4294967296",
        "P01/I01/S4294967296",
        "P01/I01/S01/C4294967296",
        "P01/I01/S01/C01/T4294967296",
    ] {
        assert_eq!(
            HierarchyPath::parse(path)
                .expect_err("code above u32 is invalid")
                .to_string(),
            "hierarchy path code exceeds the unsigned 32-bit range"
        );
    }

    assert!(WorkspaceAllocationCursor::new(WorkspaceAllocationCursor::MAX).is_ok());
    assert!(WorkspaceAllocationCursor::new(WorkspaceAllocationCursor::MAX + 1).is_err());
    assert!(
        WorkspaceAllocationCursor::new(WorkspaceAllocationCursor::MAX)
            .expect("maximum cursor")
            .checked_next()
            .is_err()
    );
    assert!(WorkspaceAllocationCursor::from_sql(-1).is_err());
}

#[tokio::test]
async fn runtime_sql_uses_exact_catalog_without_workspace_key() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = "/test/repositories/runtime";
    let workspace_id = canonical_project(&store, repository, "Runtime project", 0).await;

    let provenance = WorkspaceProvenanceKey::for_repository(
        &CanonicalRepositoryRoot::normalize(repository).expect("canonical repository"),
    );
    let by_key = store
        .workspace_for_key(provenance.as_str())
        .await
        .expect("provenance runtime query")
        .expect("workspace by provenance");
    let by_repository = store
        .workspace_for_repository(repository)
        .await
        .expect("repository runtime query")
        .expect("workspace by repository");
    assert_eq!(by_key.workspace_id(), &workspace_id);
    assert_eq!(by_repository.workspace_id(), &workspace_id);
    assert_eq!(by_key.workspace_key(), provenance.as_str());
    assert_eq!(by_repository.workspace_key(), provenance.as_str());

    let connection = store
        .database
        .connect()
        .expect("runtime catalog connection");
    let mut rows = connection
        .sql_query(
            "SELECT name
             FROM pragma_table_info('coordination_workspace_runtime')
             ORDER BY cid",
            Vec::<Value>::new(),
        )
        .await
        .expect("runtime column query");
    let mut columns = Vec::new();
    while let Some(row) = rows.next().await.expect("runtime column row") {
        columns.push(row.get::<String>(0).expect("runtime column"));
    }
    assert_eq!(
        columns,
        [
            "workspace_id",
            "provenance_key",
            "incarnation",
            "canonical_repository",
            "display_label"
        ]
    );
}

#[tokio::test]
async fn purge_removes_v5_allocation_state_before_workspace_recreation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository =
        CanonicalRepositoryRoot::normalize("/workspace/allocated").expect("repository");
    let workspace_id = canonical_projects(
        &store,
        repository.as_str(),
        &["Reserved project", "Allocated project"],
    )
    .await;
    let old_incarnation = store
        .workspace_for_repository(repository.as_str())
        .await
        .expect("runtime read")
        .expect("runtime")
        .incarnation()
        .to_owned();
    let packet = BootstrapPacket::from_entries(
        "P03-imported".to_owned(),
        HierarchyPath::parse("P03").expect("import project path"),
        vec![(
            "P03-imported-directive.md".to_owned(),
            b"# P03 Imported\n\n## 01. Objective\n\nImported atomically.\n".to_vec(),
        )],
    )
    .expect("canonical import packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                2,
                packet,
                repository.clone(),
            ),
        ))
        .await
        .expect("bootstrap import");

    let other_workspace_id = canonical_projects(
        &store,
        "/workspace/other",
        &["Reserved other project", "Other project"],
    )
    .await;
    let other_incarnation = store
        .workspace_for_repository("/workspace/other")
        .await
        .expect("other runtime read")
        .expect("other runtime")
        .incarnation()
        .to_owned();

    let connection = store.database.connect().expect("receipt connection");
    for (
        actor_workspace_id,
        actor_incarnation,
        request_key,
        target_workspace_id,
        target_incarnation,
    ) in [
        (
            workspace_id.to_string(),
            old_incarnation.clone(),
            "purged-workspace-is-actor",
            other_workspace_id.to_string(),
            other_incarnation.clone(),
        ),
        (
            other_workspace_id.to_string(),
            other_incarnation.clone(),
            "purged-workspace-is-target",
            workspace_id.to_string(),
            old_incarnation.clone(),
        ),
    ] {
        connection
            .sql_execute(
                "INSERT INTO coordination_create_receipts (
                    actor_workspace_id, actor_incarnation, request_key,
                    target_workspace_id, target_incarnation, intent_digest,
                    intent_json, event_id, kind, canonical_path, result_cursor,
                    result_json, authorization_json
                 ) VALUES (?, ?, ?, ?, ?, ?, '{}', ?, 'project', 'P99', 1, '{}', NULL)",
                vec![
                    Value::Text(actor_workspace_id),
                    Value::Text(actor_incarnation),
                    Value::Text(request_key.to_owned()),
                    Value::Text(target_workspace_id),
                    Value::Text(target_incarnation),
                    Value::Text(format!("intent-{request_key}")),
                    Value::Text(WorkspaceId::generate().to_string()),
                ],
            )
            .await
            .expect("cross-workspace create receipt fixture");
    }

    assert_eq!(
        v5_workspace_state_counts(&connection, &workspace_id, &old_incarnation).await,
        [1, 3, 1, 3, 3],
        "fixture must cover cursor, allocation, import, actor receipt, and target receipt state"
    );

    store
        .purge_workspace(&workspace_id)
        .await
        .expect("guarded whole-workspace purge");
    let purged_state =
        v5_workspace_state_counts(&connection, &workspace_id, &old_incarnation).await;

    let recreation = store
        .create(canonical_project_intent(
            repository.as_str(),
            "Replacement project",
            0,
        ))
        .await;
    let replacement = store
        .workspace_for_repository(repository.as_str())
        .await
        .expect("replacement runtime read")
        .expect("replacement runtime");
    let replacement_workspace_id = replacement.workspace_id().clone();
    let replacement_incarnation = replacement.incarnation().to_owned();

    assert!(
        purged_state == [0, 0, 0, 0, 0] && recreation.is_ok(),
        "purge left old v5 state {purged_state:?}; replacement recreation returned {recreation:?}"
    );
    assert_eq!(
        v5_workspace_state_counts(&connection, &workspace_id, &old_incarnation).await,
        [0, 0, 0, 0, 0],
        "replacement must not expose old-incarnation state"
    );
    assert_eq!(
        v5_workspace_state_counts(
            &connection,
            &replacement_workspace_id,
            &replacement_incarnation
        )
        .await,
        [1, 1, 0, 1, 1],
        "replacement canonical create must start with one allocated project and receipt"
    );
    assert_eq!(
        optional_i64(
            &connection,
            "SELECT COUNT(*) FROM coordination_create_receipts
             WHERE actor_workspace_id = ? AND target_workspace_id = ?",
            vec![
                Value::Text(other_workspace_id.to_string()),
                Value::Text(other_workspace_id.to_string()),
            ],
        )
        .await,
        Some(2),
        "purge must preserve unrelated create receipts"
    );
}

#[tokio::test]
async fn ledger_and_published_records_reject_mutation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    canonical_project(&store, "/workspace/immutable", "Immutable project", 0).await;
    assert!(
        store
            .execute_test_sql(
                "UPDATE coordination_events SET kind = 'workspace_created' WHERE sequence = 1;"
            )
            .await
            .is_err()
    );
    assert_eq!(store.event_count().await.expect("event count"), 1);

    store
        .execute_test_sql(
            "INSERT INTO coordination_document_revisions (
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
                "UPDATE coordination_document_revisions
             SET title = 'changed'
             WHERE revision_path = 'P02/V01';",
            )
            .await
            .is_err()
    );
}

async fn non_system_table_names(connection: &turso::Connection) -> Vec<String> {
    let mut rows = connection
        .sql_query(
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
        .sql_execute_batch(schema)
        .await
        .expect("test schema");
    database
}

async fn assert_schema_rejected_without_mutation(database: turso::Database) {
    let before = schema_description(&database.connect().expect("before connection")).await;
    let error = CoordinationStore::from_database_isolated(database.clone())
        .await
        .expect_err("altered coordination schema must be rejected");
    assert!(matches!(
        error,
        CoordinationStoreError::UnsupportedSchema { .. }
    ));
    let after = schema_description(&database.connect().expect("after connection")).await;
    assert_eq!(after, before);
}

async fn schema_description(
    connection: &turso::Connection,
) -> Vec<(String, String, String, String)> {
    let mut rows = connection
        .sql_query(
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

async fn store_with_project() -> CoordinationStore {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    canonical_projects(
        &store,
        "/workspace/shared",
        &["Reserved project", "Coordination plane"],
    )
    .await;
    store
}

async fn projection_bytes(store: &CoordinationStore) -> Vec<u8> {
    store
        .snapshot()
        .await
        .expect("projection snapshot")
        .canonical_bytes()
        .expect("canonical projection bytes")
}

async fn text_pairs(connection: &turso::Connection, sql: &str) -> Vec<(String, String)> {
    let mut rows = connection
        .sql_query(sql, Vec::<Value>::new())
        .await
        .expect("text-pair query");
    let mut pairs = Vec::new();
    while let Some(row) = rows.next().await.expect("text-pair row") {
        pairs.push((
            row.get::<String>(0).expect("text-pair key"),
            row.get::<String>(1).expect("text-pair value"),
        ));
    }
    pairs
}

#[derive(serde::Serialize)]
struct TestSchemaObject {
    object_type: String,
    name: String,
    table: String,
    sql: String,
}

async fn catalog_digest(connection: &turso::Connection) -> String {
    let contract = schema_description(connection)
        .await
        .into_iter()
        .map(|(object_type, name, table, sql)| TestSchemaObject {
            object_type,
            name,
            table,
            sql,
        })
        .collect::<Vec<_>>();
    super::sha256::digest_hex(
        &serde_json::to_vec(&contract).expect("canonical catalog serialization"),
    )
}

async fn allocation_cursor(store: &CoordinationStore, workspace_id: &WorkspaceId) -> u64 {
    let connection = store.database.connect().expect("cursor connection");
    let mut rows = connection
        .sql_query(
            "SELECT cursor FROM coordination_workspace_cursor
             WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("allocation cursor query");
    u64::try_from(
        rows.next()
            .await
            .expect("allocation cursor row")
            .expect("workspace allocation cursor")
            .get::<i64>(0)
            .expect("allocation cursor value"),
    )
    .expect("nonnegative allocation cursor")
}

async fn v5_workspace_state_counts(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    incarnation: &str,
) -> [i64; 5] {
    let mut rows = connection
        .sql_query(
            "SELECT
                (SELECT COUNT(*) FROM coordination_workspace_cursor
                 WHERE workspace_id = ? AND incarnation = ?),
                (SELECT COUNT(*) FROM coordination_allocation_history
                 WHERE workspace_id = ? AND incarnation = ?),
                (SELECT COUNT(*) FROM coordination_import_receipts
                 WHERE workspace_id = ? AND incarnation = ?),
                (SELECT COUNT(*) FROM coordination_create_receipts
                 WHERE actor_workspace_id = ? AND actor_incarnation = ?),
                (SELECT COUNT(*) FROM coordination_create_receipts
                 WHERE target_workspace_id = ? AND target_incarnation = ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
            ],
        )
        .await
        .expect("v5 workspace state query");
    let row = rows
        .next()
        .await
        .expect("v5 workspace state row")
        .expect("v5 workspace state");
    [
        row.get::<i64>(0).expect("cursor count"),
        row.get::<i64>(1).expect("allocation count"),
        row.get::<i64>(2).expect("import receipt count"),
        row.get::<i64>(3).expect("actor receipt count"),
        row.get::<i64>(4).expect("target receipt count"),
    ]
}

async fn optional_i64(
    connection: &turso::Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Option<i64> {
    let mut rows = connection
        .sql_query(sql, parameters)
        .await
        .expect("optional integer query");
    rows.next()
        .await
        .expect("optional integer row")
        .and_then(|row| row.get::<Option<i64>>(0).expect("optional integer value"))
}

async fn insert_extension_fixture(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    issue_cursor: i64,
) {
    let workspace = workspace_id.to_string();
    let incarnation = format!("incarnation-{workspace}");
    let parent_entity = entity_identity(connection, workspace_id, "P01").await;
    connection
        .sql_execute(
            "INSERT INTO coordination_parent_reauthoring_projection (
                workspace_id, project_entity_id, parent_entity_id, session_id,
                parent_path, parent_kind, generation, accepted_snapshot_id,
                accepted_snapshot_digest, interrupted_stage, author_action_id,
                state, opened_sequence, last_sequence
             ) VALUES (?, ?, ?, ?, 'P01', 'project', 1, ?, ?, 'complete', ?,
                       'returned', 1, 1)",
            vec![
                Value::Text(workspace.clone()),
                Value::Text(parent_entity.clone()),
                Value::Text(parent_entity.clone()),
                Value::Text(format!("session-{workspace}")),
                Value::Text(format!("snapshot-{workspace}")),
                Value::Text(format!("sha256:{:0>64}", "1")),
                Value::Text(format!("action-{workspace}")),
            ],
        )
        .await
        .expect("reauthoring projection fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_parent_reauthoring_entities (
                workspace_id, session_id, entity_id, canonical_path,
                entity_kind, creation_sequence
             ) VALUES (?, ?, ?, 'P01/I99', 'initiative', 1)",
            vec![
                Value::Text(workspace.clone()),
                Value::Text(format!("session-{workspace}")),
                Value::Text(format!("entity-{workspace}")),
            ],
        )
        .await
        .expect("reauthoring entity fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_parent_reauthoring_receipts (
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, parent_entity_id, session_id, event_id,
                event_sequence, workspace_sequence, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, 1, '{}')",
            vec![
                Value::Text(workspace.clone()),
                Value::Text(incarnation.clone()),
                Value::Text(format!("reopen-{workspace}")),
                Value::Text(workspace.clone()),
                Value::Text(incarnation.clone()),
                Value::Text(parent_entity.clone()),
                Value::Text(format!("session-{workspace}")),
                Value::Text(format!("reopen-event-{workspace}")),
            ],
        )
        .await
        .expect("reauthoring receipt fixture");
    insert_issue_fixture(connection, workspace_id, issue_cursor).await;
}

async fn insert_issue_fixture(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    issue_cursor: i64,
) {
    let workspace = workspace_id.to_string();
    let incarnation = format!("incarnation-{workspace}");
    let parent_entity = entity_identity(connection, workspace_id, "P01").await;
    connection
        .sql_execute(
            "UPDATE coordination_issue_metadata SET issue_cursor = ? WHERE workspace_id = ?",
            vec![Value::Integer(issue_cursor), Value::Text(workspace.clone())],
        )
        .await
        .expect("issue metadata fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_issues (
                issue_id, workspace_id, entity_id, canonical_path, entity_kind,
                title, detail, priority, state, revision, comment_count,
                created_sequence, updated_sequence
             ) VALUES (?, ?, ?, 'P01', 'project', 'Issue', 'Detail', 'normal',
                       'open', 1, 0, 1, 1)",
            vec![
                Value::Text(format!("issue-{workspace}")),
                Value::Text(workspace.clone()),
                Value::Text(parent_entity),
            ],
        )
        .await
        .expect("current issue fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_issue_history (
                issue_id, revision, workspace_id, operation, actor_workspace_id,
                actor_incarnation, event_id, event_sequence, workspace_sequence,
                payload_json, resulting_priority, resulting_state
             ) VALUES (?, 1, ?, 'created', ?, ?, ?, 1, 1, '{}', 'normal', 'open')",
            vec![
                Value::Text(format!("issue-{workspace}")),
                Value::Text(workspace.clone()),
                Value::Text(workspace.clone()),
                Value::Text(incarnation.clone()),
                Value::Text(format!("issue-history-event-{workspace}")),
            ],
        )
        .await
        .expect("issue history fixture");
    connection
        .sql_execute(
            "INSERT INTO coordination_issue_receipts (
                actor_workspace_id, actor_incarnation, request_key, workspace_id,
                incarnation, event_id, issue_id, operation, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, 'create', '{}')",
            vec![
                Value::Text(workspace.clone()),
                Value::Text(incarnation.clone()),
                Value::Text(format!("issue-request-{workspace}")),
                Value::Text(workspace.clone()),
                Value::Text(incarnation),
                Value::Text(format!("issue-receipt-event-{workspace}")),
                Value::Text(format!("issue-{workspace}")),
            ],
        )
        .await
        .expect("issue receipt fixture");
}

async fn extension_workspace_counts(
    connection: &turso::Connection,
    workspace_id: Option<&WorkspaceId>,
) -> [i64; 7] {
    let workspace = workspace_id.map(ToString::to_string);
    let mut counts = [0; 7];
    for (index, table) in [
        "coordination_parent_reauthoring_projection",
        "coordination_parent_reauthoring_entities",
        "coordination_parent_reauthoring_receipts",
        "coordination_issue_metadata",
        "coordination_issues",
        "coordination_issue_history",
        "coordination_issue_receipts",
    ]
    .into_iter()
    .enumerate()
    {
        let (sql, parameters) = match &workspace {
            Some(workspace) => (
                format!("SELECT COUNT(*) FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace.clone())],
            ),
            None => (format!("SELECT COUNT(*) FROM {table}"), Vec::new()),
        };
        counts[index] = optional_i64(connection, &sql, parameters)
            .await
            .expect("extension count");
    }
    counts
}

async fn entity_identity(
    connection: &turso::Connection,
    workspace_id: &WorkspaceId,
    path: &str,
) -> String {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_owned()),
            ],
        )
        .await
        .expect("entity identity query");
    rows.next()
        .await
        .expect("entity identity row")
        .expect("entity identity")
        .get::<String>(0)
        .expect("entity identity value")
}
