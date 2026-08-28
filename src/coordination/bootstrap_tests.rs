use super::transaction_boundary::StoreSql as _;

use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::Serialize;

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, NormalizedBootstrapImport},
    document::{DocumentDraft, SectionSnapshot},
    domain::{
        AuthoredCreateIntent, CanonicalRepositoryRoot, CommandId, ContentDigest, CreateRequestKey,
        NormalizedCommand, SectionKind, Title, WorkspaceAllocationCursor, WorkspaceDisplayLabel,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    path::{HierarchyPath, RevisionPath},
    planning_store::load_revision_by_path,
    sha256,
    store::CoordinationStore,
};

#[test]
fn older_manifest_versions_are_rejected_without_a_compatibility_path() {
    for version in [1, 2] {
        let mut entries = strict_entries("P01", vec![project_entry("P01")], Vec::new());
        mutate_manifest(&mut entries, |manifest| {
            manifest["schema_version"] = serde_json::json!(format!(
                "pisct:coordination:generated-plans-manifest:v{version}"
            ));
        });

        assert!(
            BootstrapPacket::from_entries("P01-strict-import".into(), path("P01"), entries)
                .is_err(),
            "manifest v{version} must be rejected during read-only packet normalization"
        );
    }
}

#[test]
fn retired_allocations_are_required_sorted_and_closed() {
    let base = strict_entries(
        "P04",
        vec![project_entry("P04")],
        vec![
            ("P01", "archived"),
            ("P02", "planning_rejected"),
            ("P03", "archived"),
        ],
    );

    let mut missing = base.clone();
    mutate_manifest(&mut missing, |manifest| {
        manifest
            .as_object_mut()
            .expect("manifest object")
            .remove("retired_allocations");
    });
    assert!(
        BootstrapPacket::from_entries("P04-strict-import".into(), path("P04"), missing).is_err(),
        "retired_allocations must be present even when empty"
    );

    let mut unsorted = base.clone();
    mutate_manifest(&mut unsorted, |manifest| {
        manifest["retired_allocations"]
            .as_array_mut()
            .expect("retired array")
            .swap(0, 2);
    });
    assert!(
        BootstrapPacket::from_entries("P04-strict-import".into(), path("P04"), unsorted).is_err(),
        "retired allocations must be sorted canonically"
    );

    let mut unknown = base.clone();
    mutate_manifest(&mut unknown, |manifest| {
        manifest["retired_allocations"][0]["reason"] = serde_json::json!("legacy");
    });
    assert!(
        BootstrapPacket::from_entries("P04-strict-import".into(), path("P04"), unknown).is_err(),
        "retired allocation entries must deny unknown fields"
    );

    let mut malformed = base;
    mutate_manifest(&mut malformed, |manifest| {
        manifest["retired_allocations"][0]["disposition"] = serde_json::json!("deleted");
    });
    assert!(
        BootstrapPacket::from_entries("P04-strict-import".into(), path("P04"), malformed).is_err(),
        "retired dispositions form a closed two-value enum"
    );
}

#[tokio::test]
async fn fresh_p04_packet_rejects_unproven_workspace_prefix() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let packet = strict_packet("P04", vec![project_entry("P04")], vec![("P01", "archived")]);
    let (_, command) = initial_import_command(packet, "/test/repositories/fresh-p04");

    let error = store
        .execute(&command)
        .await
        .expect_err("P02 and P03 cannot be synthesized");
    assert!(
        error.to_string().contains("complete allocation prefix"),
        "unexpected gap diagnostic: {error}"
    );
    assert_eq!(store.event_count().await.expect("event count"), 0);
}

#[tokio::test]
async fn retired_p01_through_p03_prove_fresh_p04_continuity() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let packet = strict_packet(
        "P04",
        vec![project_entry("P04")],
        vec![
            ("P01", "archived"),
            ("P02", "planning_rejected"),
            ("P03", "archived"),
        ],
    );
    let workspace_id = store
        .import_test_packet(
            packet,
            CanonicalRepositoryRoot::normalize("/test/repositories/retired-p04")
                .expect("repository"),
        )
        .await
        .expect("retired project prefix");

    assert_eq!(
        allocation_paths(&store, &workspace_id).await,
        [
            ("P01".into(), "archived".into()),
            ("P02".into(), "planning_rejected".into()),
            ("P03".into(), "archived".into()),
            ("P04".into(), "active".into()),
        ]
    );
}

#[tokio::test]
async fn existing_ancestors_are_valid_but_active_collisions_are_rejected() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository =
        CanonicalRepositoryRoot::normalize("/test/repositories/ancestor").expect("repository");
    let workspace_id = store
        .import_test_packet(
            strict_packet(
                "P01",
                vec![
                    project_entry("P01"),
                    child_entry("P01/I01", "Committed Ancestor"),
                ],
                Vec::new(),
            ),
            repository.clone(),
        )
        .await
        .expect("existing immutable ancestor fixture");

    let collision = store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                strict_packet(
                    "P02",
                    vec![project_entry("P02")],
                    vec![("P01/I01", "archived")],
                ),
                repository.clone(),
            ),
        ))
        .await
        .expect_err("retired evidence cannot collide with an active allocation");
    assert!(matches!(
        collision,
        super::store::CoordinationStoreError::DuplicateEntityPath(_)
    ));
    assert_eq!(store.event_count().await.expect("collision events"), 1);

    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                strict_packet(
                    "P02",
                    vec![project_entry("P02")],
                    vec![("P01/I01/S01", "planning_rejected")],
                ),
                repository,
            ),
        ))
        .await
        .expect("retired child may rely on an existing immutable ancestor");
    assert!(
        allocation_paths(&store, &workspace_id)
            .await
            .contains(&("P01/I01/S01".into(), "planning_rejected".into()))
    );
}

#[tokio::test]
async fn retired_packet_ancestor_projects_before_an_active_descendant() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = store
        .import_test_packet(
            strict_packet(
                "P01",
                vec![
                    project_entry("P01"),
                    child_entry("P01/I01/S01", "Active Descendant"),
                ],
                vec![("P01/I01", "archived")],
            ),
            CanonicalRepositoryRoot::normalize("/test/repositories/retired-ancestor")
                .expect("repository"),
        )
        .await
        .expect("retired ancestor and active descendant import");

    let connection = store.database.connect().expect("connection");
    assert_eq!(
        scalar_count(
            &connection,
            "SELECT COUNT(*) FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = 'P01/I01' AND archived = 1",
            &workspace_id,
        )
        .await,
        1
    );
    assert_eq!(
        scalar_count(
            &connection,
            "SELECT COUNT(*) FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = 'P01/I01/S01' AND archived = 0",
            &workspace_id,
        )
        .await,
        1
    );
    store
        .rebuild_projections()
        .await
        .expect("retired ancestor replay");
}

#[tokio::test]
async fn each_nested_parent_requires_its_own_complete_prefix() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let packet = strict_packet(
        "P01",
        vec![
            project_entry("P01"),
            child_entry("P01/I01", "First Initiative"),
            child_entry("P01/I03", "Third Initiative"),
        ],
        Vec::new(),
    );
    let (_, command) = initial_import_command(packet, "/test/repositories/nested-gap");
    let error = store
        .execute(&command)
        .await
        .expect_err("I02 cannot be inferred independently beneath P01");
    assert!(
        error.to_string().contains("complete allocation prefix"),
        "unexpected nested-gap diagnostic: {error}"
    );
}

#[tokio::test]
async fn duplicate_retired_packet_collision_and_missing_ancestor_are_rejected() {
    let duplicate = strict_entries(
        "P03",
        vec![project_entry("P03")],
        vec![("P01", "archived"), ("P01", "archived")],
    );
    assert!(
        BootstrapPacket::from_entries("P03-strict-import".into(), path("P03"), duplicate).is_err(),
        "duplicate retired paths must be rejected"
    );

    let packet_collision =
        strict_entries("P01", vec![project_entry("P01")], vec![("P01", "archived")]);
    assert!(
        BootstrapPacket::from_entries("P01-strict-import".into(), path("P01"), packet_collision,)
            .is_err(),
        "one path cannot be both active and retired"
    );

    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let missing_ancestor = strict_packet(
        "P01",
        vec![
            project_entry("P01"),
            child_entry("P01/I01/S01", "Orphan Sequence"),
        ],
        Vec::new(),
    );
    let (_, command) =
        initial_import_command(missing_ancestor, "/test/repositories/missing-ancestor");
    let error = store
        .execute(&command)
        .await
        .expect_err("every imported path must have represented ancestors");
    assert!(matches!(
        error,
        super::store::CoordinationStoreError::Bootstrap(_)
    ));
    assert_eq!(store.event_count().await.expect("event count"), 0);
}

#[tokio::test]
async fn exact_retry_precedes_later_state_and_changed_packets_are_new_intents() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository =
        CanonicalRepositoryRoot::normalize("/test/repositories/retry").expect("repository");
    let first_packet = strict_packet("P01", vec![project_entry("P01")], Vec::new());
    let (workspace_id, first_command) = initial_import_command(first_packet, repository.as_str());
    let first = store.execute(&first_command).await.expect("first import");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                strict_packet("P02", vec![project_entry("P02")], Vec::new()),
                repository.clone(),
            ),
        ))
        .await
        .expect("later import");

    let retry = store
        .execute(&first_command)
        .await
        .expect("semantic exact retry after later state");
    assert_eq!(retry, first);
    assert_eq!(store.event_count().await.expect("event count"), 2);

    let changed = strict_packet(
        "P01",
        vec![
            project_entry("P01"),
            child_entry("P01/I01", "Changed Intent"),
        ],
        Vec::new(),
    );
    assert!(
        store
            .execute(&NormalizedCommand::BootstrapImport(
                NormalizedBootstrapImport::new(
                    CommandId::generate(),
                    workspace_id,
                    0,
                    changed,
                    repository,
                ),
            ))
            .await
            .is_err(),
        "changed packet bytes must not reuse the first receipt"
    );
}

#[tokio::test]
async fn active_import_advances_once_writes_v01_candidate_without_actions() {
    let (store, workspace_id) = workspace_store().await;
    let before_cursor = allocation_cursor(&store, &workspace_id).await;
    let repository =
        CanonicalRepositoryRoot::normalize("/test/repositories/bootstrap").expect("repository");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                before_cursor,
                strict_packet(
                    "P02",
                    vec![
                        project_entry("P02"),
                        child_entry("P02/I01", "Imported Initiative"),
                    ],
                    Vec::new(),
                ),
                repository,
            ),
        ))
        .await
        .expect("active-workspace import");

    assert_eq!(
        allocation_cursor(&store, &workspace_id).await,
        before_cursor + 1
    );
    let connection = store.database.connect().expect("connection");
    assert_eq!(
        scalar_count(
            &connection,
            "SELECT COUNT(*) FROM coordination_document_revisions
             WHERE workspace_id = ? AND entity_path LIKE 'P02%'",
            &workspace_id,
        )
        .await,
        2
    );
    assert_eq!(
        scalar_count(
            &connection,
            "SELECT COUNT(*) FROM coordination_planning_snapshots
             WHERE workspace_id = ? AND scope_path = 'P02'",
            &workspace_id,
        )
        .await,
        1
    );
    assert_eq!(
        scalar_count(
            &connection,
            "SELECT COUNT(*) FROM coordination_action_projection WHERE workspace_id = ?",
            &workspace_id,
        )
        .await,
        0,
        "T05 owns lifecycle action seeding; import stores only a candidate"
    );
}

#[tokio::test]
async fn second_project_import_preserves_prior_immutable_state() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository =
        CanonicalRepositoryRoot::normalize("/test/repositories/two-imports").expect("repository");
    let workspace_id = store
        .import_test_packet(
            strict_packet("P01", vec![project_entry("P01")], Vec::new()),
            repository.clone(),
        )
        .await
        .expect("first project");
    let before = immutable_project_rows(&store, &workspace_id, "P01").await;

    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                strict_packet("P02", vec![project_entry("P02")], Vec::new()),
                repository,
            ),
        ))
        .await
        .expect("second noncolliding project");

    assert_eq!(
        immutable_project_rows(&store, &workspace_id, "P01").await,
        before
    );
}

#[test]
fn packet_digest_is_stable_under_input_order_and_strict_grammar_rejects_extras() {
    let entries = canonical_entries();
    let normalized_packet = packet(entries.clone()).expect("canonical packet");
    let mut reversed = entries;
    reversed.reverse();
    let reordered = packet(reversed).expect("reordered packet");
    assert_eq!(normalized_packet.digest(), reordered.digest());

    let mut duplicate = canonical_entries();
    duplicate.push(duplicate[0].clone());
    assert!(matches!(
        packet(duplicate),
        Err(BootstrapError::DuplicatePath(_))
    ));

    let mut unknown = canonical_entries();
    unknown.push(("notes.txt".to_owned(), b"{}".to_vec()));
    assert!(matches!(
        packet(unknown),
        Err(BootstrapError::UnknownEntry(_))
    ));

    let mut outside = canonical_entries();
    outside.push(("../outside.md".to_owned(), b"outside".to_vec()));
    assert!(matches!(
        packet(outside),
        Err(BootstrapError::InvalidRelativePath(_))
    ));
}

#[tokio::test]
async fn generated_manifest_mismatch_leaves_bootstrap_store_unchanged() {
    let (store, workspace_id) = workspace_store().await;
    let valid = packet(canonical_entries()).expect("manifest-bearing packet");
    let mut entries = valid.entries();
    mutate_manifest(&mut entries, |manifest| {
        manifest["documents"][0]["generated_digest"] = serde_json::json!(
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
    });

    assert!(matches!(
        packet(entries),
        Err(BootstrapError::ManifestMismatch(_))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 1);
    assert!(
        store
            .latest_snapshot(&workspace_id, &path("P02"))
            .await
            .is_err()
    );
}

#[test]
fn malformed_heading_depth_and_ordinals_are_rejected_before_import() {
    for malformed in [
        "# P02 Coordination Plane\n\n## 02. Objective\n\nGap.\n",
        "# P02 Coordination Plane\n\n### 01.01. Skipped\n\nDepth.\n",
        "# P02 Coordination Plane\n\n## 01 Objective\n\nMissing delimiter.\n",
        "# P02 Coordination Plane\nText before section.\n\n## 01. Objective\n",
    ] {
        let mut entries = canonical_entries();
        entries[0].1 = malformed.as_bytes().to_vec();
        assert!(packet(entries).is_err(), "malformed input was admitted");
    }
}

#[test]
fn bootstrap_markdown_rejects_noncanonical_line_endings_and_padding() {
    let typed = typed_canonical_entries();
    let canonical = String::from_utf8(typed[0].1.clone()).expect("UTF-8 fixture");
    for noncanonical in [
        canonical.replace('\n', "\r\n"),
        canonical.replace('\n', "\r"),
        canonical.replacen("\n\n<!--", "\n<!--", 1),
        canonical.replacen("\n\nBody", "\n\n\nBody", 1),
        format!("{canonical}\n"),
    ] {
        let mut entries = typed.clone();
        entries[0].1 = noncanonical.into_bytes();
        assert!(
            packet(entries).is_err(),
            "noncanonical Markdown was admitted"
        );
    }
}

#[test]
fn missing_manifest_is_reported_for_a_synthetic_folder() {
    let temporary_root =
        std::env::temp_dir().join(format!("pisct-missing-bootstrap-{}", uuid::Uuid::now_v7()));
    let folder = temporary_root.join("P02-coordination-plane");
    fs::create_dir_all(&folder).expect("synthetic bootstrap folder");
    fs::write(
        folder.join("P02-coordination-plane-directive.md"),
        typed_canonical_entries()[0].1.clone(),
    )
    .expect("synthetic project document");
    let result = BootstrapPacket::read(&folder);
    fs::remove_dir_all(&temporary_root).expect("remove synthetic bootstrap folder");
    assert!(matches!(result, Err(BootstrapError::MissingManifest)));
}

#[test]
fn canonical_bootstrap_markdown_reconstructs_accepted_bytes_exactly() {
    let typed = typed_canonical_entries();
    let sources = typed.clone().into_iter().collect::<BTreeMap<_, _>>();
    let packet = packet(typed).expect("canonical packet");
    for document in packet.documents() {
        assert_eq!(
            document.canonical_markdown().as_bytes(),
            sources
                .get(document.relative_path())
                .expect("source document"),
        );
    }
}

#[test]
fn generated_conformance_fixtures_are_exact_v3_packets() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for (relative, project) in [
        (
            "tests/conformance/fixtures/repositories/canonical/plans/P01-imported-fixture",
            "P01",
        ),
        (
            "tests/conformance/fixtures/repositories/publication/plans/P01-strict-import",
            "P01",
        ),
        (
            "tests/conformance/fixtures/repositories/executor/plans/P02-strict-import",
            "P02",
        ),
    ] {
        let packet = BootstrapPacket::read(&root.join(relative)).expect("exact v3 fixture packet");
        assert_eq!(packet.project_path(), &path(project));
        let manifest: serde_json::Value =
            serde_json::from_slice(packet.manifest_bytes()).expect("fixture manifest JSON");
        assert_eq!(
            manifest["schema_version"],
            "pisct:coordination:generated-plans-manifest:v3"
        );
        assert_eq!(
            manifest["renderer_version"],
            "pisct:coordination:planning-renderer:v2"
        );
    }
}

#[tokio::test]
async fn bootstrap_import_is_atomic_and_produces_complete_v01_snapshot() {
    let (store, workspace_id) = workspace_store().await;
    let packet = packet(canonical_entries()).expect("packet");
    let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_test(
        CommandId::generate(),
        workspace_id.clone(),
        1,
        packet,
    ));
    let first = store.execute(&command).await.expect("bootstrap import");
    let retry = store.execute(&command).await.expect("exact retry");
    assert_eq!(retry, first);
    assert_eq!(store.event_count().await.expect("event count"), 2);

    let snapshot = store
        .latest_snapshot(&workspace_id, &path("P02"))
        .await
        .expect("bootstrap snapshot");
    assert_eq!(snapshot.revisions().len(), 5);
    assert!(snapshot.revisions().iter().all(|(entity, revision)| {
        revision == &RevisionPath::parse(&format!("{entity}/V01")).expect("V01")
    }));
    let task = store
        .read_revision(
            &workspace_id,
            &RevisionPath::parse("P02/I01/S01/C01/T01/V01").expect("task V01"),
            0,
            10,
            1024,
        )
        .await
        .expect("imported task");
    assert_eq!(task.sections().len(), 1);
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT repository.canonical_root
             FROM coordination_entity_projection project
             JOIN coordination_project_repository_projection link
               ON link.project_entity_id = project.entity_id
             JOIN coordination_repository_projection repository
               ON repository.repository_id = link.repository_id
             WHERE project.workspace_id = ? AND project.canonical_path = 'P02'",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("repository binding query");
    assert_eq!(
        rows.next()
            .await
            .expect("repository row")
            .expect("repository binding")
            .get::<String>(0)
            .expect("repository root"),
        format!("/test/repositories/{}", workspace_id.as_str())
    );
}

#[tokio::test]
async fn bootstrap_import_reuses_one_repository_for_multiple_projects() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository =
        CanonicalRepositoryRoot::normalize("/test/repositories/multiple").expect("repository");
    let (workspace_id, first) = initial_import_command(
        packet_for("P01").expect("first packet"),
        repository.as_str(),
    );
    store.execute(&first).await.expect("first project");

    let second = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::new(
        CommandId::generate(),
        workspace_id.clone(),
        1,
        packet_for("P02").expect("second packet"),
        repository,
    ));
    store
        .execute(&second)
        .await
        .expect("second project sharing repository");

    let snapshot = store.snapshot().await.expect("workspace snapshot");
    let projects = snapshot.workspaces()[0].projects();
    assert_eq!(projects.len(), 2);
    assert_eq!(projects[0].repository_root(), projects[1].repository_root());
}

#[tokio::test]
async fn bootstrap_state_read_includes_imported_content() {
    let (store, workspace_id) = workspace_store().await;
    let packet = packet(canonical_entries()).expect("packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::for_test(CommandId::generate(), workspace_id, 1, packet),
        ))
        .await
        .expect("bootstrap import");
    let before = store.planning_state_bytes().await.expect("before state");
    assert!(!before.is_empty());
}

#[tokio::test]
async fn bootstrap_replay_uses_stored_content_and_is_byte_equivalent() {
    let (store, workspace_id) = workspace_store().await;
    let packet = packet(canonical_entries()).expect("packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::for_test(CommandId::generate(), workspace_id, 1, packet),
        ))
        .await
        .expect("bootstrap import");
    let before = store.planning_state_bytes().await.expect("before state");
    store.rebuild_projections().await.expect("replay");
    let after = store.planning_state_bytes().await.expect("after state");
    assert_eq!(after, before);
}

#[tokio::test]
async fn bootstrap_replay_rejects_derived_tampering_before_projection_mutation() {
    for tamper in [
        "document_body",
        "document_path",
        "repository_root",
        "section_tree",
        "revision_digest",
        "revision_path",
        "snapshot_digest",
        "snapshot_selection",
    ] {
        let (store, workspace_id) = workspace_store().await;
        let packet = packet(canonical_entries()).expect("packet");
        store
            .execute(&NormalizedCommand::BootstrapImport(
                NormalizedBootstrapImport::for_test(CommandId::generate(), workspace_id, 1, packet),
            ))
            .await
            .expect("bootstrap import");
        let before = store.planning_state_bytes().await.expect("before state");
        let mut payload = serde_json::from_str::<serde_json::Value>(
            &store.event_payload(2).await.expect("bootstrap payload"),
        )
        .expect("payload JSON");
        let packet_digest = payload["packet"]["packet_digest"].clone();
        match tamper {
            "document_body" => {
                payload["documents"][0]["draft"]["sections"][0]["body"] =
                    serde_json::json!("Tampered derived body");
            }
            "document_path" => {
                payload["documents"][0]["path"] = serde_json::json!("P02/I99");
            }
            "repository_root" => {
                payload["repository_root"] = serde_json::json!("/test/other-repository");
            }
            "section_tree" => {
                payload["documents"][0]["draft"]["sections"][0]["parent_section_id"] =
                    payload["documents"][0]["draft"]["sections"][0]["section_id"].clone();
            }
            "revision_digest" => {
                payload["documents"][0]["revision"]["content_digest"] = serde_json::json!(
                    "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                );
            }
            "revision_path" => {
                payload["documents"][0]["revision"]["revision_path"] = serde_json::json!("P02/V02");
            }
            "snapshot_digest" => {
                payload["snapshot"]["content_digest"] = serde_json::json!(
                    "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                );
            }
            "snapshot_selection" => {
                payload["snapshot"]["revisions"]
                    .as_array_mut()
                    .expect("snapshot selection")
                    .pop();
            }
            _ => unreachable!("bounded tamper cases"),
        }
        assert_eq!(payload["packet"]["packet_digest"], packet_digest);
        store
            .replace_event_payload(
                2,
                serde_json::to_string(&payload).expect("tampered payload JSON"),
            )
            .await
            .expect("replace payload");

        assert!(
            matches!(
                store.rebuild_projections().await,
                Err(super::store::CoordinationStoreError::CorruptLedger { sequence: 2, .. })
            ),
            "{tamper} was admitted during replay"
        );
        assert_eq!(
            store.planning_state_bytes().await.expect("after state"),
            before,
            "{tamper} changed projections before replay validation"
        );
    }
}

#[tokio::test]
async fn bootstrap_replay_reparses_packet_markdown_before_projection_mutation() {
    let (store, workspace_id) = workspace_store().await;
    let packet = packet(canonical_entries()).expect("packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::for_test(CommandId::generate(), workspace_id, 1, packet),
        ))
        .await
        .expect("bootstrap import");
    let before = store.planning_state_bytes().await.expect("before state");
    let mut payload = serde_json::from_str::<serde_json::Value>(
        &store.event_payload(2).await.expect("bootstrap payload"),
    )
    .expect("payload JSON");
    let mut command = serde_json::from_str::<serde_json::Value>(
        &store.event_command(2).await.expect("bootstrap command"),
    )
    .expect("command JSON");
    for packet in [&mut payload["packet"], &mut command["packet"]] {
        packet["documents"][0]["sections"][0]["body"] =
            serde_json::json!("Packet field diverging from its canonical Markdown");
    }
    store
        .replace_event_payload(
            2,
            serde_json::to_string(&payload).expect("tampered payload JSON"),
        )
        .await
        .expect("replace payload");
    store
        .replace_event_field(
            2,
            "command_json",
            turso::Value::Text(serde_json::to_string(&command).expect("tampered command JSON")),
        )
        .await
        .expect("replace command");

    assert!(matches!(
        store.rebuild_projections().await,
        Err(super::store::CoordinationStoreError::CorruptLedger { sequence: 2, .. })
    ));
    assert_eq!(
        store.planning_state_bytes().await.expect("after state"),
        before
    );
}

#[tokio::test]
async fn identical_bootstrap_packets_have_content_stable_revision_and_snapshot_digests() {
    let (left_store, left_workspace) = workspace_store().await;
    let (right_store, right_workspace) = workspace_store().await;
    let left_packet = packet(canonical_entries()).expect("left packet");
    let right_packet = packet(canonical_entries()).expect("right packet");
    assert_eq!(left_packet.digest(), right_packet.digest());
    left_store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::for_test(
                CommandId::generate(),
                left_workspace.clone(),
                1,
                left_packet,
            ),
        ))
        .await
        .expect("left import");
    right_store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::for_test(
                CommandId::generate(),
                right_workspace.clone(),
                1,
                right_packet,
            ),
        ))
        .await
        .expect("right import");

    let revision_path = RevisionPath::parse("P02/V01").expect("project V01");
    let left_connection = left_store.database.connect().expect("left connection");
    let right_connection = right_store.database.connect().expect("right connection");
    let left_revision = load_revision_by_path(&left_connection, &left_workspace, &revision_path)
        .await
        .expect("left revision");
    let right_revision = load_revision_by_path(&right_connection, &right_workspace, &revision_path)
        .await
        .expect("right revision");
    assert_ne!(left_revision.revision_id, right_revision.revision_id);
    assert_eq!(left_revision.content_digest, right_revision.content_digest);

    let left_snapshot = left_store
        .latest_snapshot(&left_workspace, &path("P02"))
        .await
        .expect("left snapshot");
    let right_snapshot = right_store
        .latest_snapshot(&right_workspace, &path("P02"))
        .await
        .expect("right snapshot");
    assert_ne!(left_snapshot.snapshot_id(), right_snapshot.snapshot_id());
    assert_eq!(left_snapshot.digest(), right_snapshot.digest());
}

#[tokio::test]
async fn malformed_packet_and_missing_ancestor_leave_store_unchanged() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let orphan_packet = strict_packet(
        "P01",
        vec![
            project_entry("P01"),
            child_entry("P01/I01/S01", "Missing Initiative"),
        ],
        Vec::new(),
    );
    let (workspace_id, missing_ancestor) =
        initial_import_command(orphan_packet, "/test/repositories/malformed");
    assert!(matches!(
        store.execute(&missing_ancestor).await,
        Err(super::store::CoordinationStoreError::Bootstrap(
            BootstrapError::AllocationContinuity(_)
        ))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 0);

    let valid = packet(canonical_entries()).expect("valid packet");
    let wrong_workspace = WorkspaceId::generate();
    let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_test(
        CommandId::generate(),
        wrong_workspace,
        0,
        valid,
    ));
    assert!(store.execute(&command).await.is_err());
    assert_eq!(store.event_count().await.expect("event count"), 0);
    assert!(
        store
            .latest_snapshot(&workspace_id, &path("P02"))
            .await
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn filesystem_packet_reader_rejects_symlinks() {
    use std::os::unix::fs::symlink;

    let (temporary_root, root) = temporary_project_folder();
    fs::create_dir_all(&root).expect("temporary project folder");
    fs::write(
        root.join("P02-coordination-plane-directive.md"),
        canonical_entries()[0].1.clone(),
    )
    .expect("directive");
    symlink(
        root.join("P02-coordination-plane-directive.md"),
        root.join("linked.md"),
    )
    .expect("symlink");
    let result = BootstrapPacket::read(&root);
    fs::remove_dir_all(&temporary_root).expect("remove temporary project folder");
    assert!(matches!(result, Err(BootstrapError::Symlink(_))));
}

#[derive(Serialize)]
struct TestManifest {
    schema_version: &'static str,
    renderer_version: &'static str,
    project_path: HierarchyPath,
    project_folder: String,
    snapshot_content_digest: ContentDigest,
    retired_allocations: Vec<TestRetiredAllocation>,
    documents: Vec<TestManifestDocument>,
    files: Vec<TestManifestFile>,
}

#[derive(Serialize)]
struct TestRetiredAllocation {
    path: HierarchyPath,
    disposition: String,
}

#[derive(Serialize)]
struct TestManifestDocument {
    path: HierarchyPath,
    revision_path: RevisionPath,
    revision_content_digest: ContentDigest,
    generated_path: String,
    generated_digest: ContentDigest,
    sections: Vec<TestManifestSection>,
}

#[derive(Serialize)]
struct TestManifestSection {
    section_id: String,
    kind: SectionKind,
    heading: String,
    body: String,
}

#[derive(Serialize)]
struct TestManifestFile {
    path: String,
    digest: ContentDigest,
}

pub(super) fn strict_packet(
    project: &str,
    documents: Vec<(String, Vec<u8>)>,
    retired: Vec<(&str, &str)>,
) -> BootstrapPacket {
    BootstrapPacket::from_entries(
        format!("{project}-strict-import"),
        path(project),
        strict_entries(project, documents, retired),
    )
    .expect("strict manifest-v3 packet")
}

pub(super) fn strict_entries(
    project: &str,
    documents: Vec<(String, Vec<u8>)>,
    retired: Vec<(&str, &str)>,
) -> Vec<(String, Vec<u8>)> {
    let folder = format!("{project}-strict-import");
    let packet = BootstrapPacket::from_entries(folder.clone(), path(project), documents.clone())
        .expect("test documents");
    let manifest = test_manifest(&packet, retired);
    let mut entries = packet
        .documents()
        .iter()
        .map(|document| {
            (
                document.relative_path().to_owned(),
                document.canonical_markdown().into_bytes(),
            )
        })
        .collect::<Vec<_>>();
    entries.push((
        "manifest.json".into(),
        serde_json::to_vec(&manifest).expect("test manifest JSON"),
    ));
    entries
}

fn test_manifest(packet: &BootstrapPacket, retired: Vec<(&str, &str)>) -> TestManifest {
    let project_folder = format!("plans/{}", packet.project_folder_name());
    let mut documents = Vec::new();
    let mut selections = Vec::new();
    for source in packet.documents() {
        let mut snapshots = Vec::new();
        for section in source.sections() {
            let parent_id = section
                .parent_index()
                .and_then(|index| snapshots.get(index))
                .map(|snapshot: &SectionSnapshot| snapshot.section_id().clone());
            snapshots.push(SectionSnapshot::new(
                section.section_id().clone(),
                section.placement(parent_id).expect("section placement"),
                section.content(),
                false,
                0,
            ));
        }
        let draft =
            DocumentDraft::from_parts(source.title().clone(), 0, snapshots).expect("test draft");
        let revision_content_digest = draft.content_digest().expect("document digest");
        let revision_path =
            RevisionPath::parse(&format!("{}/V01", source.entity_path())).expect("V01 path");
        let generated_path = format!("{project_folder}/{}", source.relative_path());
        let generated_digest =
            ContentDigest::parse(sha256::digest_hex(source.canonical_markdown().as_bytes()))
                .expect("generated digest");
        let sections = draft
            .ordered_sections()
            .expect("ordered sections")
            .into_iter()
            .map(|section| TestManifestSection {
                section_id: section.section_id().to_string(),
                kind: section.kind(),
                heading: section.heading().as_str().to_owned(),
                body: section.body().as_str().to_owned(),
            })
            .collect();
        selections.push((
            source.entity_path().clone(),
            revision_path.clone(),
            revision_content_digest.clone(),
        ));
        documents.push(TestManifestDocument {
            path: source.entity_path().clone(),
            revision_path,
            revision_content_digest,
            generated_path,
            generated_digest,
            sections,
        });
    }
    documents.sort_by(|left, right| {
        left.generated_path
            .as_bytes()
            .cmp(right.generated_path.as_bytes())
    });
    let files = documents
        .iter()
        .map(|document| TestManifestFile {
            path: document.generated_path.clone(),
            digest: document.generated_digest.clone(),
        })
        .collect();
    let retired_allocations = retired
        .into_iter()
        .map(|(retired_path, disposition)| TestRetiredAllocation {
            path: path(retired_path),
            disposition: disposition.to_owned(),
        })
        .collect();
    TestManifest {
        schema_version: "pisct:coordination:generated-plans-manifest:v3",
        renderer_version: "pisct:coordination:planning-renderer:v2",
        project_path: packet.project_path().clone(),
        project_folder,
        snapshot_content_digest: test_snapshot_digest(packet.project_path(), &mut selections),
        retired_allocations,
        documents,
        files,
    }
}

fn test_snapshot_digest(
    scope: &HierarchyPath,
    selections: &mut [(HierarchyPath, RevisionPath, ContentDigest)],
) -> ContentDigest {
    selections
        .sort_by(|left, right| (&left.0, &left.1, &left.2).cmp(&(&right.0, &right.1, &right.2)));
    let mut framed = Vec::new();
    append_test_digest_part(&mut framed, b"pisct:coordination:planning-snapshot:v1");
    append_test_digest_part(&mut framed, scope.to_string().as_bytes());
    framed.extend_from_slice(
        &u64::try_from(selections.len())
            .expect("selection count")
            .to_be_bytes(),
    );
    for (entity_path, revision_path, content_digest) in selections {
        append_test_digest_part(&mut framed, entity_path.to_string().as_bytes());
        append_test_digest_part(&mut framed, revision_path.to_string().as_bytes());
        append_test_digest_part(&mut framed, content_digest.as_str().as_bytes());
    }
    ContentDigest::parse(sha256::digest_hex(&framed)).expect("snapshot digest")
}

fn append_test_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(
        &u64::try_from(value.len())
            .expect("digest part length")
            .to_be_bytes(),
    );
    output.extend_from_slice(value);
}

fn mutate_manifest(entries: &mut [(String, Vec<u8>)], mutate: impl FnOnce(&mut serde_json::Value)) {
    let (_, bytes) = entries
        .iter_mut()
        .find(|(relative, _)| relative == "manifest.json")
        .expect("manifest entry");
    let mut manifest = serde_json::from_slice(bytes).expect("manifest JSON");
    mutate(&mut manifest);
    *bytes = serde_json::to_vec(&manifest).expect("mutated manifest JSON");
}

pub(super) fn project_entry(project: &str) -> (String, Vec<u8>) {
    (
        format!("{project}-strict-import-directive.md"),
        format!("# {project} Strict Import\n\n## 01. Objective\n\nImport {project}.\n")
            .into_bytes(),
    )
}

pub(super) fn child_entry(entity: &str, title: &str) -> (String, Vec<u8>) {
    let path = path(entity);
    let directory = match path.kind() {
        super::path::EntityKind::Project => unreachable!("project helper is separate"),
        super::path::EntityKind::Initiative => "initiatives",
        super::path::EntityKind::Sequence => "sequences",
        super::path::EntityKind::Cycle => "cycles",
        super::path::EntityKind::Task => "tasks",
    };
    let file_path = entity.replace('/', "-");
    let slug = super::bootstrap::slugify(title);
    (
        format!("{directory}/{file_path}-{slug}.md"),
        format!("# {entity} {title}\n\n## 01. Objective\n\nImport {entity}.\n").into_bytes(),
    )
}

pub(super) fn import_entry(entity: &str, title: &str) -> (String, Vec<u8>) {
    if entity.starts_with('P') && !entity.contains('/') {
        project_entry(entity)
    } else {
        child_entry(entity, title)
    }
}

async fn allocation_cursor(store: &CoordinationStore, workspace_id: &WorkspaceId) -> u64 {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("cursor query");
    u64::try_from(
        rows.next()
            .await
            .expect("cursor row")
            .expect("cursor exists")
            .get::<i64>(0)
            .expect("cursor value"),
    )
    .expect("nonnegative cursor")
}

async fn allocation_paths(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
) -> Vec<(String, String)> {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT canonical_path, disposition
             FROM coordination_allocation_history
             WHERE workspace_id = ?
             ORDER BY canonical_path",
            vec![turso::Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("allocation query");
    let mut allocations = Vec::new();
    while let Some(row) = rows.next().await.expect("allocation row") {
        allocations.push((
            row.get::<String>(0).expect("allocation path"),
            row.get::<String>(1).expect("allocation disposition"),
        ));
    }
    allocations
}

async fn scalar_count(
    connection: &turso::Connection,
    sql: &str,
    workspace_id: &WorkspaceId,
) -> u64 {
    let mut rows = connection
        .sql_query(sql, vec![turso::Value::Text(workspace_id.to_string())])
        .await
        .expect("count query");
    u64::try_from(
        rows.next()
            .await
            .expect("count row")
            .expect("count exists")
            .get::<i64>(0)
            .expect("count value"),
    )
    .expect("nonnegative count")
}

async fn immutable_project_rows(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    project: &str,
) -> Vec<(String, String, String)> {
    let connection = store.database.connect().expect("connection");
    let mut rows = connection
        .sql_query(
            "SELECT entity.entity_id, revision.revision_id, revision.content_digest
             FROM coordination_entity_projection entity
             JOIN coordination_document_projection document
               ON document.entity_id = entity.entity_id
              AND document.workspace_id = entity.workspace_id
             JOIN coordination_document_revisions revision
               ON revision.document_id = document.document_id
              AND revision.workspace_id = document.workspace_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = ?
             ORDER BY revision.revision_number",
            vec![
                turso::Value::Text(workspace_id.to_string()),
                turso::Value::Text(project.to_owned()),
            ],
        )
        .await
        .expect("immutable project query");
    let mut values = Vec::new();
    while let Some(row) = rows.next().await.expect("immutable project row") {
        values.push((
            row.get::<String>(0).expect("entity id"),
            row.get::<String>(1).expect("revision id"),
            row.get::<String>(2).expect("revision digest"),
        ));
    }
    values
}

fn packet(entries: Vec<(String, Vec<u8>)>) -> Result<BootstrapPacket, BootstrapError> {
    BootstrapPacket::from_entries("P02-coordination-plane".to_owned(), path("P02"), entries)
}

pub(super) fn committed_p02_packet() -> BootstrapPacket {
    let synthesized = BootstrapPacket::from_entries(
        "P02-coordination-plane".to_owned(),
        path("P02"),
        [
            (
                "P02-coordination-plane-directive.md",
                "P02",
                "Coordination Plane",
            ),
            (
                "initiatives/P02-I01-path-driven-coordination-plane.md",
                "P02/I01",
                "Path Driven Coordination Plane",
            ),
            (
                "sequences/P02-I01-S01-coordination-plane-replacement.md",
                "P02/I01/S01",
                "Coordination Plane Replacement",
            ),
            (
                "cycles/P02-I01-S01-C01-coordination-plane-replacement.md",
                "P02/I01/S01/C01",
                "Coordination Plane Replacement",
            ),
            (
                "tasks/P02-I01-S01-C01-T01-domain-and-schema.md",
                "P02/I01/S01/C01/T01",
                "Domain And Schema",
            ),
            (
                "tasks/P02-I01-S01-C01-T02-document-authority.md",
                "P02/I01/S01/C01/T02",
                "Document Authority",
            ),
            (
                "tasks/P02-I01-S01-C01-T03-deterministic-rendering.md",
                "P02/I01/S01/C01/T03",
                "Deterministic Rendering",
            ),
            (
                "tasks/P02-I01-S01-C01-T04-role-operations.md",
                "P02/I01/S01/C01/T04",
                "Role Operations",
            ),
            (
                "tasks/P02-I01-S01-C01-T05-git-intelligence.md",
                "P02/I01/S01/C01/T05",
                "Git Intelligence",
            ),
            (
                "tasks/P02-I01-S01-C01-T06-dashboard.md",
                "P02/I01/S01/C01/T06",
                "Dashboard",
            ),
            (
                "tasks/P02-I01-S01-C01-T07-self-hosting-closure.md",
                "P02/I01/S01/C01/T07",
                "Self Hosting Closure",
            ),
        ]
        .into_iter()
        .map(|(relative, entity, title)| {
            let markdown = match entity {
                "P02" => format!(
                    "# {entity} {title}\n\n## 01. Authority And Purpose\n\nFirst section.\n\n## 02. Required Authority Model\n\nSecond section.\n"
                ),
                "P02/I01" => format!(
                    "# {entity} {title}\n\n## 01. Initiative Purpose\n\nParent section.\n\n### 01.01. Initiative Detail\n\nChild section.\n"
                ),
                _ => format!(
                    "# {entity} {title}\n\n## 01. Objective\n\nBody for {entity}.\n"
                ),
            };
            (
                relative.to_owned(),
                markdown.into_bytes(),
            )
        })
        .collect(),
    )
    .expect("synthetic P02 packet");
    BootstrapPacket::from_entries(
        "P02-coordination-plane".to_owned(),
        path("P02"),
        synthesized.entries(),
    )
    .expect("strict P02 packet")
}

fn packet_for(project: &str) -> Result<BootstrapPacket, BootstrapError> {
    let entries = canonical_entries()
        .into_iter()
        .map(|(relative, bytes)| {
            (
                relative.replace("P02", project),
                String::from_utf8(bytes)
                    .expect("canonical fixture is UTF-8")
                    .replace("P02", project)
                    .into_bytes(),
            )
        })
        .collect();
    BootstrapPacket::from_entries(
        format!("{project}-coordination-plane"),
        path(project),
        entries,
    )
}

fn canonical_entries() -> Vec<(String, Vec<u8>)> {
    [
        (
            "P02-coordination-plane-directive.md",
            "P02",
            "Coordination Plane",
        ),
        (
            "initiatives/P02-I01-path-driven.md",
            "P02/I01",
            "Path Driven",
        ),
        (
            "sequences/P02-I01-S01-replacement.md",
            "P02/I01/S01",
            "Replacement",
        ),
        (
            "cycles/P02-I01-S01-C01-plane.md",
            "P02/I01/S01/C01",
            "Plane",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-document-authority.md",
            "P02/I01/S01/C01/T01",
            "Document Authority",
        ),
    ]
    .into_iter()
    .map(|(relative, entity, title)| {
        (
            relative.to_owned(),
            format!("# {entity} {title}\n\n## 01. Objective\n\nBody for {entity}.\n").into_bytes(),
        )
    })
    .collect()
}

fn typed_canonical_entries() -> Vec<(String, Vec<u8>)> {
    packet(canonical_entries())
        .expect("manifest-less test source normalization")
        .documents()
        .iter()
        .map(|document| {
            (
                document.relative_path().to_owned(),
                document.canonical_markdown().into_bytes(),
            )
        })
        .collect()
}

fn path(value: &str) -> HierarchyPath {
    HierarchyPath::parse(value).expect("canonical path")
}

async fn workspace_store() -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = canonical_projects(
        &store,
        "/test/repositories/bootstrap",
        &["Bootstrap project"],
    )
    .await;
    (store, workspace_id)
}

pub(super) fn initial_import_command(
    packet: BootstrapPacket,
    repository: &str,
) -> (WorkspaceId, NormalizedCommand) {
    let canonical_repository =
        CanonicalRepositoryRoot::normalize(repository).expect("canonical import repository");
    let title = Title::normalize("Test workspace").expect("workspace title");
    let command = NormalizedBootstrapImport::for_caller(
        CommandId::generate(),
        WorkspaceAllocationCursor::ZERO,
        packet,
        title.clone(),
        WorkspaceDisplayLabel::for_repository(title.as_str(), &canonical_repository)
            .expect("workspace display label"),
        WorkspaceProvenanceKey::for_repository(&canonical_repository),
        canonical_repository,
    );
    let workspace_id = command.workspace_id().clone();
    (workspace_id, NormalizedCommand::BootstrapImport(command))
}

pub(super) async fn canonical_projects(
    store: &CoordinationStore,
    repository: &str,
    titles: &[&str],
) -> WorkspaceId {
    let mut workspace_id = None;
    for (index, title) in titles.iter().enumerate() {
        workspace_id = Some(
            canonical_project(
                store,
                repository,
                title,
                u64::try_from(index).expect("project cursor"),
            )
            .await,
        );
    }
    workspace_id.expect("at least one canonical project")
}

pub(super) async fn canonical_project(
    store: &CoordinationStore,
    repository: &str,
    title: &str,
    expected_cursor: u64,
) -> WorkspaceId {
    let intent = canonical_project_intent(repository, title, expected_cursor);
    let canonical_repository = intent.actor_repository.clone();
    store
        .create(intent)
        .await
        .expect("canonical project creation");
    store
        .workspace_for_repository(canonical_repository.as_str())
        .await
        .expect("workspace lookup")
        .expect("created workspace")
        .workspace_id()
        .clone()
}

pub(super) fn canonical_project_intent(
    repository: &str,
    authored_title: &str,
    expected_cursor: u64,
) -> AuthoredCreateIntent {
    let canonical_repository =
        CanonicalRepositoryRoot::normalize(repository).expect("canonical test repository");
    let provenance_key = WorkspaceProvenanceKey::for_repository(&canonical_repository);
    let workspace_title = Title::normalize("Test workspace").expect("workspace title");
    let display_label =
        WorkspaceDisplayLabel::for_repository(workspace_title.as_str(), &canonical_repository)
            .expect("workspace display label");
    let title = Title::normalize(authored_title).expect("project title");
    let expected_cursor =
        WorkspaceAllocationCursor::new(expected_cursor).expect("bounded project cursor");
    let request_key =
        CreateRequestKey::derive(&canonical_repository, None, &title, expected_cursor, None)
            .expect("canonical create request key");
    AuthoredCreateIntent {
        request_key,
        parent: None,
        title,
        expected_cursor,
        actor_provenance: provenance_key,
        actor_repository: canonical_repository,
        workspace_title,
        display_label,
        authorization: None,
    }
}

#[cfg(unix)]
fn temporary_project_folder() -> (PathBuf, PathBuf) {
    let temporary_root = std::env::temp_dir().join(format!("pisct-t02-{}", uuid::Uuid::now_v7()));
    let project = temporary_root.join("P02-coordination-plane");
    (temporary_root, project)
}
