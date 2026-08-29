use super::transaction_boundary::StoreSql as _;

use std::fs;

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
    schema::{CORE_SCHEMA, CanonicalSchemaContract, TABLES},
    store::{CoordinationStore, CoordinationStoreError},
    transaction_boundary::{InterruptionPoint, MutationClassification, with_interruption},
    workflow::active_workflow,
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

    for escaped in [
        "/outside",
        "../outside",
        "checks/../outside",
        "./checks",
        "checks/./verify",
        "checks//verify",
        "checks///verify",
        "checks/verify/",
        "checks\\verify",
        r"checks\\verify",
        r"checks\verify\",
        "checks/\0verify",
        "checks/\nverify",
        "checks/\u{007f}verify",
    ] {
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
        let database = database_with_schema(CORE_SCHEMA).await;
        let connection = database.connect().expect("alter connection");
        connection
            .sql_execute_batch(alteration)
            .await
            .expect("schema alteration");
        assert_schema_rejected_without_mutation(database).await;
    }

    let altered_constraint_schema = CORE_SCHEMA.replace(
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
        [0; 9],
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
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [1, 0, 0, 0, 0, 0, 0, 0, 0],
        "workspace bootstrap must seed only the final v8 issue cursor relation"
    );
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
    let first_repository = "/workspace/rebuild-first";
    let second_repository = "/workspace/rebuild-second";
    let first = canonical_project(&store, first_repository, "First", 0).await;
    let second = canonical_project(&store, second_repository, "Second", 0).await;
    let connection = store.database.connect().expect("rebuild fixture");
    insert_issue_fixture(&store, first_repository).await;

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
        [(first.to_string(), 1), (second.to_string(), 0)]
            .into_iter()
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .collect::<Vec<_>>(),
        "rebuild must seed every workspace and replay authoritative issue cursors"
    );
    assert_eq!(
        extension_workspace_counts(&connection, Some(&first)).await,
        [1, 1, 1, 1, 0, 1, 0, 2, 1],
        "rebuild must restore every final v8 issue relation from authoritative event replay"
    );
    assert_eq!(
        extension_workspace_counts(&connection, Some(&second)).await,
        [1, 0, 0, 0, 0, 0, 0, 0, 0],
        "rebuild must retain only a zero cursor for a workspace without issue events"
    );
}

#[tokio::test]
async fn workspace_purge_removes_all_extension_rows_and_receipts() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = "/workspace/purge-v8";
    let workspace_id = canonical_project(&store, repository, "Purge v8", 0).await;
    let connection = store.database.connect().expect("purge fixture");
    insert_extension_fixture(&store, &connection, repository, &workspace_id).await;
    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [1, 1, 1, 1, 0, 1, 0, 2, 1],
        "fixture must represent every final v8 extension relation"
    );

    store
        .purge_workspace(&workspace_id)
        .await
        .expect("workspace purge");

    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [0; 9],
        "purge must remove every issue row"
    );
}

#[tokio::test]
async fn purged_workspace_reincarnation_starts_issue_cursor_at_zero() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository = "/workspace/reincarnated-v8";
    let old_workspace = canonical_project(&store, repository, "Old project", 0).await;
    let connection = store.database.connect().expect("reincarnation fixture");
    insert_extension_fixture(&store, &connection, repository, &old_workspace).await;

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
        [0; 9],
        "the new incarnation must not resolve old issues, history, or receipts"
    );
    assert_eq!(
        extension_workspace_counts(&connection, Some(&new_workspace)).await,
        [1, 0, 0, 0, 0, 0, 0, 0, 0],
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
    let repository = "/workspace/rollback-v8";
    let workspace_id = canonical_project(&store, repository, "Rollback", 0).await;
    let connection = store.database.connect().expect("rollback fixture");
    insert_extension_fixture(&store, &connection, repository, &workspace_id).await;

    with_interruption(
        MutationClassification::LifecyclePurgeWorkspace,
        InterruptionPoint::BeforeCommit,
        store.purge_workspace(&workspace_id),
    )
    .await
    .expect_err("purge interruption");

    assert_eq!(
        extension_workspace_counts(&connection, Some(&workspace_id)).await,
        [1, 1, 1, 1, 0, 1, 0, 2, 1],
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
        [0; 9]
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
async fn schema_base_catalog_sequence_and_review_graph_contract_are_exact_v12() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("exact-v12 store");
    let connection = store.database.connect().expect("catalog connection");
    let metadata = text_pairs(
        &connection,
        "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
    )
    .await;
    assert_eq!(metadata.len(), 3, "exact v12 has three metadata rows");
    let digest = catalog_digest(&connection).await;
    assert_eq!(
        digest, "sha256:cd5142e2b09673d176c0ca32e5635f52496616e5a5a2c92edc0025239fe537da",
        "compiled exact-v12 catalog digest drifted"
    );
    assert_eq!(metadata[0], ("schema_contract_digest".to_owned(), digest));
    assert_eq!(
        metadata[1],
        (
            "schema_identity".to_owned(),
            "pisct:coordination:v12".to_owned()
        )
    );
    assert_eq!(
        metadata[2],
        (
            "workflow_contract_digest".to_owned(),
            active_workflow()
                .expect("production workflow")
                .contract_digest()
                .expect("workflow digest")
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
            "coordination_allocation_event_cursor",
            "coordination_allocation_history",
        ),
        (
            "index",
            "coordination_allocation_next",
            "coordination_allocation_history",
        ),
        (
            "index",
            "coordination_document_revisions_publication_evidence",
            "coordination_document_revisions",
        ),
        (
            "index",
            "coordination_git_events_publication_evidence",
            "coordination_git_events",
        ),
        (
            "index",
            "coordination_git_operations_publication_evidence",
            "coordination_git_operations",
        ),
        (
            "index",
            "coordination_sequence_declaration_projection_exact",
            "coordination_sequence_declaration_projection",
        ),
        (
            "index",
            "coordination_snapshot_revisions_publication_evidence",
            "coordination_snapshot_revisions",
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
            "coordination_sequence_events",
            "coordination_sequence_events",
        ),
        (
            "table",
            "coordination_sequence_projection",
            "coordination_sequence_projection",
        ),
        (
            "table",
            "coordination_sequence_receipts",
            "coordination_sequence_receipts",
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
        (
            "trigger",
            "coordination_sequence_events_no_update",
            "coordination_sequence_events",
        ),
        (
            "trigger",
            "coordination_sequence_receipts_no_update",
            "coordination_sequence_receipts",
        ),
        (
            "trigger",
            "coordination_review_graph_events_no_update",
            "coordination_review_graph_events",
        ),
        (
            "trigger",
            "coordination_review_graph_operation_receipts_no_update",
            "coordination_review_graph_operation_receipts",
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
    let role_event_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_role_events")
        .expect("role event table catalog entry")
        .3;
    assert!(role_event_sql.contains("historical_allocation_source"));
    assert!(role_event_sql.contains("historical_allocation_event_sequence"));
    let entity_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_entity_projection")
        .expect("entity table catalog entry")
        .3;
    assert!(entity_sql.contains("owner_key TEXT NOT NULL"));
    assert!(!entity_sql.contains("owner_key TEXT NOT NULL DEFAULT"));
    let section_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_document_sections")
        .expect("mutable section table catalog entry")
        .3;
    assert!(section_sql.contains("PRIMARY KEY (workspace_id, section_id)"));
    assert!(!section_sql.contains("section_id TEXT PRIMARY KEY"));
    let section_parent_insert_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_section_parent_document")
        .expect("mutable section insert-parent trigger")
        .3;
    assert!(section_parent_insert_sql.contains("parent.workspace_id = NEW.workspace_id"));
    assert!(section_parent_insert_sql.contains("parent.document_id = NEW.document_id"));
    let section_parent_update_sql = &catalog
        .iter()
        .find(|(_, name, _, _)| name == "coordination_section_parent_document_update")
        .expect("mutable section update-parent trigger")
        .3;
    assert!(
        section_parent_update_sql
            .contains("BEFORE UPDATE OF workspace_id, document_id, parent_section_id")
    );
    assert!(section_parent_update_sql.contains("parent.workspace_id = NEW.workspace_id"));
    assert!(section_parent_update_sql.contains("parent.document_id = NEW.document_id"));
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
async fn canonical_v12_catalog_excludes_obsolete_parent_session_authority() {
    let contract = CanonicalSchemaContract::compiled()
        .await
        .expect("compiled exact-v12 catalog");
    let catalog = serde_json::to_string(contract.objects()).expect("catalog JSON");
    assert!(
        !catalog.contains("parent_reauthoring") && !catalog.contains("reauthoring"),
        "the greenfield C06 catalog must not admit obsolete P08 parent-session state"
    );
}

#[test]
fn compiled_source_limits_parent_session_facts_to_closed_detector() {
    let coordination = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/coordination");
    let allowed = coordination.join("historical_parent_session.rs");
    let mut pending = vec![coordination];
    let mut offenders = Vec::new();

    while let Some(path) = pending.pop() {
        for entry in fs::read_dir(&path).expect("read coordination source directory") {
            let entry = entry.expect("read coordination source entry");
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().and_then(std::ffi::OsStr::to_str) != Some("rs")
                || path == allowed
                || path.components().any(|component| {
                    component
                        .as_os_str()
                        .to_str()
                        .is_some_and(|component| component.contains("tests"))
                })
            {
                continue;
            }

            let source = fs::read_to_string(&path).expect("read coordination Rust source");
            if source.contains("parent_reauthoring") || source.contains("ParentReauthoring") {
                offenders.push(
                    path.strip_prefix(env!("CARGO_MANIFEST_DIR"))
                        .expect("repository-relative source path")
                        .display()
                        .to_string(),
                );
            }
        }
    }

    offenders.sort();
    assert!(
        offenders.is_empty(),
        "obsolete executable P08 parent-session authority remains compiled in: {}",
        offenders.join(", ")
    );
}

#[tokio::test]
async fn guidance_schema_contract_evidence_is_compiled() {
    let contract = CanonicalSchemaContract::compiled()
        .await
        .expect("compiled schema contract");
    let metadata = contract
        .metadata()
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(
        metadata.keys().map(String::as_str).collect::<Vec<_>>(),
        ["schema_contract_digest", "schema_identity"]
    );
    println!(
        "PISCT_GUIDANCE_SCHEMA_CONTRACT={}",
        serde_json::to_string(&metadata).expect("schema contract evidence JSON")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn guidance_schema_claim_mismatches_are_rejected() {
    let metadata = CanonicalSchemaContract::compiled()
        .await
        .expect("compiled schema contract")
        .metadata()
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
    let schema_identity = &metadata["schema_identity"];
    let schema_digest = &metadata["schema_contract_digest"];
    let stale_identity = if schema_identity == "pisct:coordination:v0" {
        "pisct:coordination:v1"
    } else {
        "pisct:coordination:v0"
    };
    let zero_digest = format!("sha256:{}", "0".repeat(64));
    let one_digest = format!("sha256:{}", "1".repeat(64));
    let stale_digest = if schema_digest == &zero_digest {
        &one_digest
    } else {
        &zero_digest
    };
    let compiled_evidence = format!(
        "PISCT_GUIDANCE_SCHEMA_CONTRACT={}",
        serde_json::to_string(&metadata).expect("schema contract evidence JSON")
    );

    for (documented_identity, documented_digest) in [
        (stale_identity, schema_digest.as_str()),
        (schema_identity.as_str(), stale_digest.as_str()),
    ] {
        let fixture = serde_json::json!({
            "fixture.md": format!(
                "The schema contract is {documented_identity} with digest {documented_digest}.\n"
            )
        });
        let output = std::process::Command::new(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("checks/guidance-validation"),
        )
        .arg("--schema-claim-fixture")
        .env("schema_contract_evidence", &compiled_evidence)
        .env(
            "schema_claim_fixture",
            serde_json::to_string(&fixture).expect("schema claim fixture JSON"),
        )
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("guidance schema claim validator");

        assert!(!output.status.success(), "stale schema claim was accepted");
        let error = String::from_utf8(output.stderr).expect("validator stderr is UTF-8");
        assert_eq!(
            error.trim(),
            format!(
                "schema contract claim mismatch in fixture.md: compiled identity/digest are \
                 {schema_identity}/{schema_digest}, documented identity/digest are \
                 ['{documented_identity}']/['{documented_digest}']"
            )
        );
    }
}

#[tokio::test]
async fn schema_exact_c02_catalog_contains_bounded_issue_storage() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("C02 store");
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
                catalog_digest(&connection).await,
            ),
            (
                "schema_identity".to_owned(),
                "pisct:coordination:v12".to_owned(),
            ),
            (
                "workflow_contract_digest".to_owned(),
                active_workflow()
                    .expect("production workflow")
                    .contract_digest()
                    .expect("workflow digest"),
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
        "coordination_direct_reopen_receipt_projection",
        "coordination_direct_reopen_document_projection",
        "coordination_direct_reopen_review_projection",
        "coordination_direct_reopen_action_projection",
        "coordination_direct_reopen_action_prerequisite_projection",
        "coordination_direct_reopen_currentness_projection",
        "coordination_issue_metadata",
        "coordination_issue_events",
        "coordination_issue_current",
        "coordination_issue_activity",
        "coordination_issue_labels",
        "coordination_issue_attribute_values",
        "coordination_issue_references",
        "coordination_issue_search_projection",
        "coordination_issue_receipts",
    ] {
        assert!(
            names.contains(&("table", table, table)),
            "missing exact C02 relation {table}"
        );
    }
    for (object_type, name, table) in [
        (
            "index",
            "coordination_issue_events_workspace_sequence",
            "coordination_issue_events",
        ),
        (
            "index",
            "coordination_issue_current_scope",
            "coordination_issue_current",
        ),
        (
            "index",
            "coordination_issue_current_updated",
            "coordination_issue_current",
        ),
        (
            "index",
            "coordination_issue_activity_revisions",
            "coordination_issue_activity",
        ),
        (
            "index",
            "coordination_issue_labels_search",
            "coordination_issue_labels",
        ),
        (
            "index",
            "coordination_issue_attribute_values_search",
            "coordination_issue_attribute_values",
        ),
        (
            "index",
            "coordination_issue_search_projection_workspace",
            "coordination_issue_search_projection",
        ),
        (
            "trigger",
            "coordination_issue_events_no_update",
            "coordination_issue_events",
        ),
        (
            "trigger",
            "coordination_issue_events_no_delete",
            "coordination_issue_events",
        ),
        (
            "trigger",
            "coordination_issue_activity_no_update",
            "coordination_issue_activity",
        ),
        (
            "trigger",
            "coordination_issue_activity_no_delete",
            "coordination_issue_activity",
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
            "missing exact C02 object {object_type}:{name}:{table}"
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
async fn schema_fresh_workspace_starts_zero_issue_cursor_without_issue_state() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("C02 store");
    let workspace_id = canonical_project(
        &store,
        "/workspace/c02-zero-issue-cursor",
        "Fresh issue workspace",
        0,
    )
    .await;
    let connection = store.database.connect().expect("issue cursor connection");
    let mut rows = connection
        .sql_query(
            "SELECT issue_cursor,
                    (SELECT COUNT(*) FROM coordination_issue_events),
                    (SELECT COUNT(*) FROM coordination_issue_current),
                    (SELECT COUNT(*) FROM coordination_issue_activity),
                    (SELECT COUNT(*) FROM coordination_issue_search_projection),
                    (SELECT COUNT(*) FROM coordination_issue_receipts)
             FROM coordination_issue_metadata
             WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("fresh issue state query");
    let row = rows
        .next()
        .await
        .expect("fresh issue state row")
        .expect("workspace issue metadata");
    assert_eq!(
        (0..6)
            .map(|column| row.get::<i64>(column).expect("fresh issue value"))
            .collect::<Vec<_>>(),
        [0, 0, 0, 0, 0, 0]
    );
    assert!(
        rows.next()
            .await
            .expect("single issue cursor row")
            .is_none()
    );
}

#[tokio::test]
async fn issue_catalog_rejects_invalid_domains_and_authoritative_row_mutation() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("C02 store");
    store
        .execute_test_sql(
            r#"INSERT INTO coordination_workspace_projection (workspace_id, title)
               VALUES ('workspace-1', 'Workspace');
               INSERT INTO coordination_entity_projection (
                   entity_id, workspace_id, kind, parent_entity_id, owner_key,
                   canonical_path, numeric_code, title, archived, last_sequence
               ) VALUES (
                   'entity-1', 'workspace-1', 'project', NULL, 'workspace',
                   'P01', 1, 'Project', 0, 1
               );
               INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
               VALUES ('workspace-1', 1);
               INSERT INTO coordination_issue_events (
                   event_id, activity_id, workspace_id, workspace_incarnation, issue_id,
                   canonical_path, revision, issue_cursor, role_event_sequence,
                   role_workspace_sequence, actor_workspace_id, actor_incarnation,
                   batch_ordinal, action_ordinal, action_kind, event_json
               ) VALUES (
                   '00000000-0000-7000-8000-000000000001',
                   '00000000-0000-7000-8000-000000000002',
                   'workspace-1', 'incarnation-1',
                   '00000000-0000-7000-8000-000000000003', 'P01',
                   1, 1, 1, 1, 'actor-1', 'actor-incarnation-1',
                   0, 0, 'create', '{}'
               );
               INSERT INTO coordination_issue_activity (
                   activity_id, event_id, issue_id, revision, workspace_id, canonical_path,
                   action_kind, actor_workspace_id, actor_incarnation, role_event_sequence,
                   role_workspace_sequence, payload_json
               ) VALUES (
                   '00000000-0000-7000-8000-000000000002',
                   '00000000-0000-7000-8000-000000000001',
                   '00000000-0000-7000-8000-000000000003', 1,
                   'workspace-1', 'P01', 'create',
                   'actor-1', 'actor-incarnation-1', 1, 1, '{}'
               );
               INSERT INTO coordination_issue_receipts (
                   receipt_id, actor_workspace_id, actor_incarnation, request_key,
                   workspace_id, incarnation, operation, expected_issue_cursor,
                   result_issue_cursor, request_json, result_json
               ) VALUES (
                   '00000000-0000-7000-8000-000000000004',
                   'actor-1', 'actor-incarnation-1', 'request-1',
                   'workspace-1', 'incarnation-1', 'create',
                   0, 1, '{}', '{}'
               );"#,
        )
        .await
        .expect("valid issue ledger rows");

    for invalid in [
        "INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor) VALUES ('negative', -1);",
        "UPDATE coordination_issue_events SET event_json = '{\"changed\":true}';",
        "DELETE FROM coordination_issue_events;",
        "UPDATE coordination_issue_activity SET payload_json = '{\"changed\":true}';",
        "DELETE FROM coordination_issue_activity;",
        "UPDATE coordination_issue_receipts SET result_json = '{\"changed\":true}';",
        "DELETE FROM coordination_issue_receipts;",
        "INSERT INTO coordination_issue_receipts (receipt_id, actor_workspace_id, actor_incarnation, request_key, workspace_id, incarnation, operation, expected_issue_cursor, result_issue_cursor, request_json, result_json) VALUES ('00000000-0000-7000-8000-000000000005', 'actor-1', 'actor-incarnation-1', 'bad-operation', 'workspace-1', 'incarnation-1', 'invalid', 0, 1, '{}', '{}');",
    ] {
        assert!(
            store.execute_test_sql(invalid).await.is_err(),
            "invalid issue catalog mutation succeeded: {invalid}"
        );
    }

    store
        .execute_test_sql(
            "INSERT INTO coordination_purge_guard (workspace_id) VALUES ('workspace-1');
             DELETE FROM coordination_issue_activity;
             DELETE FROM coordination_issue_events;
             DELETE FROM coordination_issue_receipts;",
        )
        .await
        .expect("workspace purge guard permits authoritative issue row deletion");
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
async fn mutable_section_identity_is_workspace_scoped_and_lineage_unique() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("exact-v12 store");
    let connection = store.database.connect().expect("section connection");
    connection
        .sql_execute_batch(
            "INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000001', 'workspace-a',
                 'document-a', NULL, 1, 'A', 'A', 'purpose', 0, 1
             );
             INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000001', 'workspace-b',
                 'document-b', NULL, 1, 'B', 'B', 'purpose', 0, 1
             );",
        )
        .await
        .expect("equal section UUIDs in distinct workspaces");

    let collision = connection
        .sql_execute_batch(
            "INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000001', 'workspace-a',
                 'document-c', NULL, 1, 'C', 'C', 'purpose', 0, 1
             );",
        )
        .await;
    assert!(
        collision.is_err(),
        "one workspace must not reuse a section UUID across document lineages"
    );

    let mut rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_document_sections
             WHERE section_id = '018f0000-0000-7000-8000-000000000001'",
            Vec::<Value>::new(),
        )
        .await
        .expect("workspace-scoped section count");
    assert_eq!(
        rows.next()
            .await
            .expect("section count row")
            .expect("section count")
            .get::<i64>(0)
            .expect("section count value"),
        2
    );
}

#[tokio::test]
async fn mutable_section_parent_insert_and_update_require_workspace_and_document() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("exact-v12 store");
    let connection = store.database.connect().expect("section connection");
    connection
        .sql_execute_batch(
            "INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000001', 'workspace-a',
                 'document-a', NULL, 1, 'A', 'A', 'purpose', 0, 1
             );
             INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000001', 'workspace-b',
                 'document-b', NULL, 1, 'B', 'B', 'purpose', 0, 1
             );
             INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000002', 'workspace-a',
                 'document-a', '018f0000-0000-7000-8000-000000000001', 2,
                 'Child', 'Child', 'scope', 0, 1
             );",
        )
        .await
        .expect("same-source parent insertion");

    let cross_workspace_insert = connection
        .sql_execute_batch(
            "INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             ) VALUES (
                 '018f0000-0000-7000-8000-000000000003', 'workspace-b',
                 'document-a', '018f0000-0000-7000-8000-000000000001', 3,
                 'Wrong source', 'Wrong source', 'scope', 0, 1
             );",
        )
        .await;
    assert!(
        cross_workspace_insert.is_err(),
        "insert parent lookup must not cross workspace authority"
    );

    let cross_workspace_update = connection
        .sql_execute_batch(
            "UPDATE coordination_document_sections
             SET workspace_id = 'workspace-b'
             WHERE workspace_id = 'workspace-a'
               AND section_id = '018f0000-0000-7000-8000-000000000002';",
        )
        .await;
    assert!(
        cross_workspace_update.is_err(),
        "update parent lookup must not cross workspace authority"
    );

    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, document_id
             FROM coordination_document_sections
             WHERE section_id = '018f0000-0000-7000-8000-000000000002'",
            Vec::<Value>::new(),
        )
        .await
        .expect("retained child source");
    let row = rows
        .next()
        .await
        .expect("retained child row")
        .expect("retained child");
    assert_eq!(
        row.get::<String>(0).expect("child workspace"),
        "workspace-a"
    );
    assert_eq!(row.get::<String>(1).expect("child document"), "document-a");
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
    store: &CoordinationStore,
    _connection: &turso::Connection,
    repository: &str,
    _workspace_id: &WorkspaceId,
) {
    insert_issue_fixture(store, repository).await;
}

async fn insert_issue_fixture(store: &CoordinationStore, repository: &str) {
    let created = super::issue_tests::bulk_create::create(
        store,
        repository,
        super::role::issue_contract::IssueCreateRequest {
            expected_issue_cursor: 0,
            rows: vec![super::issue_tests::bulk_update::create_row(0)],
        },
    )
    .await
    .expect("final issue fixture");
    assert_eq!(created.issue_cursor, 1, "routed v8 issue fixture cursor");
}

async fn extension_workspace_counts(
    connection: &turso::Connection,
    workspace_id: Option<&WorkspaceId>,
) -> [i64; 9] {
    let workspace = workspace_id.map(ToString::to_string);
    let mut counts = [0; 9];
    for (index, table) in [
        "coordination_issue_metadata",
        "coordination_issue_events",
        "coordination_issue_current",
        "coordination_issue_activity",
        "coordination_issue_labels",
        "coordination_issue_attribute_values",
        "coordination_issue_references",
        "coordination_issue_search_projection",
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
