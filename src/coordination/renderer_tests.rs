use super::transaction_boundary::StoreSql as _;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use turso::Value;

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, NormalizedBootstrapImport},
    bootstrap_tests::canonical_projects,
    document::{
        DocumentEditBatch, DocumentEditOperation, DocumentError, NormalizedEditDocument,
        NormalizedPublishRevision, NormalizedPublishSnapshot,
    },
    domain::{CanonicalRepositoryRoot, CommandId, NormalizedCommand, WorkspaceId},
    drift::DriftError,
    path::{HierarchyPath, RevisionPath},
    read_output::CompactRead as _,
    renderer::{RenderError, candidate_rejects_paths, render_sequence_candidate_markdown},
    role::FrozenSpecificationSectionTarget,
    sequence::StoredSequenceDeclaration,
    store::{CoordinationStore, CoordinationStoreError},
};

const PROJECT_FOLDER: &str = "plans/P02-coordination-plane";

#[test]
fn sequence_renderer_preserves_exact_frozen_section_identity() {
    let revision_path = "P14/V11";
    let first_section_id = "01890f4e-7b6a-7c5d-8e9f-0123456789ab";
    let second_section_id = "01890f4e-7b6a-7c5d-8e9f-0123456789ac";
    for section_id in [first_section_id, second_section_id] {
        assert_eq!(
            uuid::Uuid::parse_str(section_id)
                .expect("UUIDv7 section identity")
                .get_version_num(),
            7
        );
    }
    let declaration = StoredSequenceDeclaration {
        path: "P14/I01/S01/C02".to_owned(),
        title: "Typed bindings".to_owned(),
        outcome: "Preserve frozen target identity".to_owned(),
        repository: "pisct".to_owned(),
        specification_sections: vec![
            FrozenSpecificationSectionTarget::frozen(
                revision_path.to_owned(),
                first_section_id.to_owned(),
            ),
            FrozenSpecificationSectionTarget::frozen(
                revision_path.to_owned(),
                second_section_id.to_owned(),
            ),
        ],
        entry_conditions: vec!["Typed declarations published".to_owned()],
        exit_evidence: vec!["Rendered targets remain exact".to_owned()],
        handoff: "Return the reviewed candidate".to_owned(),
    };

    let markdown = render_sequence_candidate_markdown(
        &path("P14/I01/S01"),
        1,
        &RevisionPath::parse("P14/I01/S01/V01").expect("sequence revision"),
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        &[declaration],
        &[],
    );

    let first_target = format!("{revision_path}#{first_section_id}");
    let second_target = format!("{revision_path}#{second_section_id}");
    assert_eq!(
        markdown.matches(&format!("1. \"{first_target}\"")).count(),
        1
    );
    assert_eq!(
        markdown.matches(&format!("2. \"{second_target}\"")).count(),
        1
    );
    assert_ne!(first_target, second_target);
}

#[tokio::test]
async fn committed_bootstrap_snapshot_renders_all_markdown_byte_for_byte() {
    let packet = committed_packet();
    assert_eq!(packet.documents().len(), 11);
    let expected_manifest = packet.manifest_bytes().to_vec();
    let expected = packet
        .documents()
        .iter()
        .map(|document| {
            (
                format!("{PROJECT_FOLDER}/{}", document.relative_path()),
                document.canonical_markdown().into_bytes(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let (store, workspace_id) = imported_store(packet).await;

    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P02"))
        .await
        .expect("generated candidate");
    let markdown = candidate
        .files()
        .iter()
        .filter(|file| {
            Path::new(file.path().as_str())
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        })
        .map(|file| (file.path().as_str().to_owned(), file.bytes().to_vec()))
        .collect::<BTreeMap<_, _>>();

    assert_eq!(markdown, expected);
    assert_eq!(manifest_bytes(&candidate), expected_manifest);
    assert_eq!(candidate.project_folder(), PROJECT_FOLDER);
    assert_eq!(candidate.files().len(), 12);
    assert!(candidate.files().windows(2).all(|files| {
        files[0].path().as_str().as_bytes() < files[1].path().as_str().as_bytes()
    }));
    assert!(candidate.files().iter().all(|file| {
        file.path()
            .as_str()
            .starts_with(&format!("{PROJECT_FOLDER}/"))
    }));
    let (temporary_root, project_root) = temporary_project_folder();
    materialize_test_candidate(&candidate, &project_root);
    assert!(
        candidate
            .preview_drift(Some(&project_root))
            .expect("committed generated tree drift")
            .is_clean()
    );
    fs::remove_dir_all(&temporary_root).expect("remove exact temporary root");
}

#[tokio::test]
async fn fresh_stores_and_shuffled_packet_order_produce_identical_candidates_and_manifest() {
    let packet = committed_packet();
    let mut entries = packet.entries();
    entries.reverse();
    let shuffled =
        BootstrapPacket::from_entries("P02-coordination-plane".to_owned(), path("P02"), entries)
            .expect("shuffled packet");
    let (left_store, left_workspace) = imported_store(packet).await;
    let (right_store, right_workspace) = imported_store(shuffled).await;

    let left = left_store
        .render_latest_project_candidate(&left_workspace, &path("P02"))
        .await
        .expect("left candidate");
    let right = right_store
        .render_latest_project_candidate(&right_workspace, &path("P02"))
        .await
        .expect("right candidate");

    assert_eq!(left, right);
    assert_eq!(manifest_bytes(&left), manifest_bytes(&right));
    assert_eq!(left.digest(), right.digest());
    assert_eq!(
        left.files()
            .iter()
            .map(|file| file.path().as_str())
            .collect::<Vec<_>>(),
        right
            .files()
            .iter()
            .map(|file| file.path().as_str())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn archived_sections_are_excluded_and_remaining_headings_stay_human_readable() {
    let (store, workspace_id) = imported_store(committed_packet()).await;
    publish_archived_root(&store, &workspace_id, true).await;

    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P02"))
        .await
        .expect("candidate after archival");
    let directive = candidate
        .files()
        .iter()
        .find(|file| file.path().as_str().ends_with("-directive.md"))
        .expect("directive");
    let directive = std::str::from_utf8(directive.bytes()).expect("Markdown UTF-8");
    assert!(!directive.contains("Authority And Purpose"));
    assert!(directive.contains("## Required Authority Model"));
    assert!(
        !std::str::from_utf8(manifest_bytes(&candidate))
            .expect("manifest UTF-8")
            .contains("Authority And Purpose")
    );
}

#[tokio::test]
async fn resolver_rejects_non_project_incomplete_missing_stale_and_invalid_archived_state() {
    let (non_project_store, non_project_workspace) = imported_store(committed_packet()).await;
    assert!(matches!(
        non_project_store
            .render_latest_project_candidate(&non_project_workspace, &path("P02/I01"))
            .await,
        Err(RenderError::Store(
            CoordinationStoreError::ProjectSnapshotRequired(_)
        ))
    ));

    let (incomplete_store, incomplete_workspace) = imported_store(committed_packet()).await;
    incomplete_store
        .execute_test_sql(
            "DROP TRIGGER coordination_snapshot_revisions_no_delete;
             DELETE FROM coordination_snapshot_revisions
             WHERE entity_path = 'P02/I01/S01/C01/T07';",
        )
        .await
        .expect("remove one selection");
    assert!(matches!(
        incomplete_store
            .render_latest_project_candidate(&incomplete_workspace, &path("P02"))
            .await,
        Err(RenderError::Store(
            CoordinationStoreError::IncompleteSnapshot { .. }
        ))
    ));

    let (missing_store, missing_workspace) = imported_store(committed_packet()).await;
    missing_store
        .execute_test_sql(
            "DROP TRIGGER coordination_document_revisions_no_delete;
             DELETE FROM coordination_document_revisions WHERE revision_path = 'P02/V01';",
        )
        .await
        .expect("remove selected revision");
    assert!(matches!(
        missing_store
            .render_latest_project_candidate(&missing_workspace, &path("P02"))
            .await,
        Err(RenderError::Store(
            CoordinationStoreError::MissingSnapshotRevision(_)
        ))
    ));

    let (stale_store, stale_workspace) = imported_store(committed_packet()).await;
    publish_archived_root(&stale_store, &stale_workspace, false).await;
    assert!(matches!(
        stale_store
            .render_latest_project_candidate(&stale_workspace, &path("P02"))
            .await,
        Err(RenderError::Store(CoordinationStoreError::StaleRevision(_)))
    ));

    let (archived_store, archived_workspace) = imported_store(committed_packet()).await;
    archived_store
        .execute_test_sql(
            "DROP TRIGGER coordination_revision_sections_no_update;
             UPDATE coordination_revision_sections
             SET archived = 1
             WHERE revision_id = (
                 SELECT revision_id FROM coordination_document_revisions
                 WHERE revision_path = 'P02/I01/V01'
             )
             AND section_id = (
                 SELECT parent_section_id FROM coordination_revision_sections
                 WHERE revision_id = (
                     SELECT revision_id FROM coordination_document_revisions
                     WHERE revision_path = 'P02/I01/V01'
                 )
                 AND parent_section_id IS NOT NULL
                 LIMIT 1
             );",
        )
        .await
        .expect("corrupt archived structure");
    assert!(matches!(
        archived_store
            .render_latest_project_candidate(&archived_workspace, &path("P02"))
            .await,
        Err(RenderError::Store(CoordinationStoreError::Document(
            DocumentError::ArchivedParent
        )))
    ));
}

#[tokio::test]
async fn resolver_recomputes_revision_and_snapshot_content_digests() {
    let (revision_digest_store, revision_digest_workspace) =
        imported_store(committed_packet()).await;
    revision_digest_store
        .execute_test_sql(
            "DROP TRIGGER coordination_document_revisions_no_update;
             UPDATE coordination_document_revisions
             SET content_digest =
                 'sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
             WHERE revision_path = 'P02/V01';",
        )
        .await
        .expect("corrupt revision digest");
    assert!(matches!(
        revision_digest_store
            .render_latest_project_candidate(&revision_digest_workspace, &path("P02"))
            .await,
        Err(RenderError::Store(
            CoordinationStoreError::RevisionDigestMismatch { .. }
        ))
    ));

    let (snapshot_digest_store, snapshot_digest_workspace) =
        imported_store(committed_packet()).await;
    snapshot_digest_store
        .execute_test_sql(
            "DROP TRIGGER coordination_planning_snapshots_no_update;
             UPDATE coordination_planning_snapshots
             SET content_digest =
                 'sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';",
        )
        .await
        .expect("corrupt snapshot digest");
    assert!(matches!(
        snapshot_digest_store
            .render_latest_project_candidate(&snapshot_digest_workspace, &path("P02"))
            .await,
        Err(RenderError::Store(
            CoordinationStoreError::SnapshotDigestMismatch { .. }
        ))
    ));
}

#[tokio::test]
async fn renderer_rejects_empty_title_slugs_path_collisions_and_folder_escape() {
    assert!(matches!(
        BootstrapPacket::from_entries(
            "P02-coordination-plane".to_owned(),
            path("P02"),
            minimal_entries("Directive"),
        ),
        Err(BootstrapError::ManifestMismatch(message))
            if message.contains("canonical folder slug")
    ));

    let duplicate = format!("{PROJECT_FOLDER}/manifest.json");
    assert!(matches!(
        candidate_rejects_paths(PROJECT_FOLDER, vec![duplicate.clone(), duplicate]),
        Err(RenderError::PathCollision(_))
    ));
    assert!(matches!(
        candidate_rejects_paths(
            PROJECT_FOLDER,
            vec!["plans/P03-other/manifest.json".to_owned()]
        ),
        Err(RenderError::EscapesProjectFolder(_))
    ));
    assert!(matches!(
        candidate_rejects_paths(
            PROJECT_FOLDER,
            vec![format!("{PROJECT_FOLDER}/../outside.md")]
        ),
        Err(RenderError::InvalidGeneratedPath(_))
    ));
}

#[tokio::test]
async fn manifest_is_typed_path_ordered_and_excludes_private_identity_and_runtime_fields() {
    let (store, workspace_id) = imported_store(committed_packet()).await;
    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P02"))
        .await
        .expect("candidate");
    let manifest_text = std::str::from_utf8(manifest_bytes(&candidate)).expect("manifest UTF-8");
    let manifest = serde_json::from_str::<serde_json::Value>(manifest_text).expect("manifest JSON");

    assert_eq!(
        manifest["schema_version"],
        "pisct:coordination:generated-plans-manifest:v3"
    );
    assert_eq!(manifest["retired_allocations"], serde_json::json!([]));
    assert_eq!(
        manifest["renderer_version"],
        "pisct:coordination:planning-renderer:v2"
    );
    assert_eq!(manifest["project_path"], "P02");
    assert_eq!(manifest["project_folder"], PROJECT_FOLDER);
    assert_eq!(
        manifest["documents"].as_array().expect("documents").len(),
        11
    );
    assert!(
        manifest["documents"][0]["sections"][0]
            .get("section_id")
            .is_some()
    );
    assert!(
        manifest["documents"][0]["sections"][0]
            .get("number")
            .is_none()
    );
    assert!(
        manifest["documents"][0]["sections"][0]
            .get("kind")
            .is_some()
    );
    assert!(
        manifest["documents"][0]["sections"][0]
            .get("heading")
            .is_some()
    );
    assert!(
        manifest["documents"][0]["sections"][0]
            .get("body")
            .is_some()
    );
    assert_no_forbidden_manifest_keys(&manifest);

    let connection = store.database.connect().expect("connection");
    for sql in [
        "SELECT revision_id FROM coordination_document_revisions",
        "SELECT snapshot_id FROM coordination_planning_snapshots",
        "SELECT entity_id FROM coordination_entity_projection",
        "SELECT document_id FROM coordination_document_projection",
    ] {
        let mut rows = connection
            .sql_query(sql, Vec::<Value>::new())
            .await
            .expect("identity query");
        while let Some(row) = rows.next().await.expect("identity row") {
            let identity = row.get::<String>(0).expect("identity text");
            assert!(
                !manifest_text.contains(&identity),
                "manifest leaked internal identity {identity}"
            );
        }
    }
    assert!(!manifest_text.contains(&workspace_id.to_string()));

    let file_paths = manifest["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| file["path"].as_str().expect("file path"))
        .collect::<Vec<_>>();
    assert!(
        file_paths
            .windows(2)
            .all(|paths| paths[0].as_bytes() < paths[1].as_bytes())
    );
}

#[tokio::test]
async fn generated_plan_sections_use_frozen_uuid_metadata_without_numeric_labels() {
    let (store, workspace_id) = imported_store(committed_packet()).await;
    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P02"))
        .await
        .expect("candidate");
    let manifest: serde_json::Value =
        serde_json::from_slice(manifest_bytes(&candidate)).expect("manifest JSON");

    assert_eq!(
        manifest["schema_version"],
        "pisct:coordination:generated-plans-manifest:v3"
    );
    assert_eq!(
        manifest["renderer_version"],
        "pisct:coordination:planning-renderer:v2"
    );
    for document in manifest["documents"].as_array().expect("documents") {
        for section in document["sections"].as_array().expect("sections") {
            assert!(section.get("section_id").is_some());
            assert!(section.get("number").is_none());
        }
    }
    for file in candidate.files().iter().filter(|file| {
        file.path()
            .as_str()
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension == "md")
    }) {
        let markdown = std::str::from_utf8(file.bytes()).expect("generated Markdown UTF-8");
        assert!(
            !markdown.lines().any(|line| {
                line.starts_with("## ")
                    && line
                        .trim_start_matches('#')
                        .trim_start()
                        .split_once('.')
                        .is_some_and(|(prefix, _)| {
                            prefix.chars().all(|value| value.is_ascii_digit())
                        })
            }),
            "generated Markdown retained numeric heading identity in {}",
            file.path().as_str()
        );
    }
}

#[tokio::test]
async fn renderer_emits_exact_v3_with_sorted_retired_allocations() {
    let packet = super::bootstrap_tests::strict_packet(
        "P04",
        vec![super::bootstrap_tests::project_entry("P04")],
        vec![
            ("P01", "archived"),
            ("P02", "planning_rejected"),
            ("P03", "archived"),
        ],
    );
    let (store, workspace_id) = imported_store(packet).await;
    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P04"))
        .await
        .expect("manifest-v3 candidate");
    let manifest =
        serde_json::from_slice::<serde_json::Value>(manifest_bytes(&candidate)).expect("manifest");

    assert_eq!(
        manifest["schema_version"],
        "pisct:coordination:generated-plans-manifest:v3"
    );
    assert_eq!(
        manifest["retired_allocations"],
        serde_json::json!([
            {"path": "P01", "disposition": "archived"},
            {"path": "P02", "disposition": "planning_rejected"},
            {"path": "P03", "disposition": "archived"}
        ])
    );
}

#[tokio::test]
async fn drift_reports_added_removed_changed_and_unexpected_paths_without_mutation() {
    let (store, workspace_id) = imported_store(committed_packet()).await;
    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P02"))
        .await
        .expect("candidate");
    let missing = candidate.preview_drift(None).expect("missing folder drift");
    assert_eq!(missing.added().len(), candidate.files().len());
    assert!(missing.removed().is_empty());
    assert!(missing.changed().is_empty());
    assert!(missing.unexpected().is_empty());
    assert!(missing.added().iter().all(|entry| {
        entry.expected_digest().is_some()
            && entry.observed_digest().is_none()
            && entry.path().starts_with(PROJECT_FOLDER)
    }));

    let (temporary_root, project_root) = temporary_project_folder();
    materialize_test_candidate(&candidate, &project_root);
    assert!(
        candidate
            .preview_drift(Some(&project_root))
            .expect("clean drift")
            .is_clean()
    );

    let removed_expected = candidate
        .files()
        .iter()
        .find(|file| file.path().as_str().contains("/tasks/"))
        .expect("task file");
    let removed_expected_relative = removed_expected
        .path()
        .as_str()
        .strip_prefix(&format!("{PROJECT_FOLDER}/"))
        .expect("relative task");
    fs::remove_file(project_root.join(removed_expected_relative)).expect("remove expected task");
    fs::write(project_root.join("manifest.json"), b"changed manifest").expect("change manifest");
    fs::write(
        project_root.join("tasks/P02-I01-S01-C01-T99-old-task.md"),
        b"old generated file",
    )
    .expect("old canonical file");
    fs::write(project_root.join("notes.txt"), b"unexpected").expect("unexpected file");

    let before = filesystem_fingerprint(&project_root);
    let drift = candidate
        .preview_drift(Some(&project_root))
        .expect("changed drift");
    let after = filesystem_fingerprint(&project_root);
    assert_eq!(after, before);
    assert_eq!(drift.added().len(), 1);
    assert_eq!(drift.removed().len(), 1);
    assert_eq!(drift.changed().len(), 1);
    assert_eq!(drift.unexpected().len(), 1);
    assert!(drift.added()[0].expected_digest().is_some());
    assert!(drift.removed()[0].observed_digest().is_some());
    assert!(drift.changed()[0].expected_digest().is_some());
    assert!(drift.changed()[0].observed_digest().is_some());
    assert!(drift.unexpected()[0].path().ends_with("/notes.txt"));

    let preview = candidate
        .generation_preview(Some(&project_root))
        .expect("concise changed preview");
    assert_eq!(filesystem_fingerprint(&project_root), before);
    let output = preview.compact();
    assert!(output.contains(&format!(
        "A {}\n",
        serde_json::to_string(removed_expected.path().as_str()).expect("path JSON")
    )));
    assert!(output.contains(&format!(
        "M {}\n",
        serde_json::to_string(&format!("{PROJECT_FOLDER}/manifest.json")).expect("path JSON")
    )));
    assert!(output.contains(&format!(
        "D {}\n",
        serde_json::to_string(&format!(
            "{PROJECT_FOLDER}/tasks/P02-I01-S01-C01-T99-old-task.md"
        ))
        .expect("path JSON")
    )));
    let unexpected = serde_json::to_string(&format!("{PROJECT_FOLDER}/notes.txt"))
        .expect("unexpected path JSON");
    assert!(output.contains(&format!("? {unexpected}\n")));
    assert!(!output.contains(&format!("D {unexpected}\n")));

    fs::remove_dir_all(&temporary_root).expect("remove exact temporary root");
}

#[test]
fn generation_preview_leads_with_change_kind_and_exact_basis() {
    let candidate = super::renderer::test_candidate(
        "plans/P02-generated",
        vec![
            ("plans/P02-generated/zeta.md".to_owned(), b"zeta\n".to_vec()),
            (
                "plans/P02-generated/alpha\nquoted.md".to_owned(),
                b"alpha\n".to_vec(),
            ),
        ],
    );

    let preview = candidate
        .generation_preview(None)
        .expect("missing folder preview");
    let output = preview.compact();
    let expected = format!(
        "A \"plans/P02-generated/alpha\\nquoted.md\"\n\
         A \"plans/P02-generated/zeta.md\"\n\
         --basis {} {} {}\n",
        candidate.snapshot_digest().as_str(),
        candidate.digest().as_str(),
        preview.basis().drift_digest,
    );

    assert_eq!(output, expected);
}

#[cfg(unix)]
#[tokio::test]
async fn drift_rejects_symlinks_and_invalid_entries_without_following_or_mutating_them() {
    use std::os::unix::fs::symlink;

    let (store, workspace_id) = imported_store(committed_packet()).await;
    let candidate = store
        .render_latest_project_candidate(&workspace_id, &path("P02"))
        .await
        .expect("candidate");
    let (temporary_root, project_root) = temporary_project_folder();
    materialize_test_candidate(&candidate, &project_root);
    let outside = temporary_root.join("outside");
    fs::write(&outside, b"outside").expect("outside file");
    let link = project_root.join("linked.md");
    symlink(&outside, &link).expect("symlink");
    let before = filesystem_fingerprint(&temporary_root);
    assert!(matches!(
        candidate.preview_drift(Some(&project_root)),
        Err(DriftError::Symlink(path)) if path == link
    ));
    assert_eq!(filesystem_fingerprint(&temporary_root), before);

    fs::remove_file(&link).expect("remove exact symlink");
    let invalid_path = project_root.join("bad\\name");
    fs::write(&invalid_path, b"invalid path").expect("non-UTF8 fixture");
    let before = filesystem_fingerprint(&temporary_root);
    assert!(matches!(
        candidate.preview_drift(Some(&project_root)),
        Err(DriftError::InvalidEntry(path)) if path == invalid_path
    ));
    assert_eq!(filesystem_fingerprint(&temporary_root), before);

    fs::remove_dir_all(&temporary_root).expect("remove exact temporary root");
}

fn committed_packet() -> BootstrapPacket {
    super::bootstrap_tests::committed_p02_packet()
}

async fn imported_store(packet: BootstrapPacket) -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let repository =
        CanonicalRepositoryRoot::normalize("/test/repositories/renderer").expect("repository");
    if packet.project_path() == &path("P01")
        || packet
            .retired_allocations()
            .iter()
            .any(|retired| retired.path() == &path("P01"))
    {
        let workspace_id = store
            .import_test_packet(packet, repository)
            .await
            .expect("fresh P01 bootstrap import");
        return (store, workspace_id);
    }
    let workspace_id =
        canonical_projects(&store, repository.as_str(), &["Reserved renderer project"]).await;
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(
                CommandId::generate(),
                workspace_id.clone(),
                1,
                packet,
                repository,
            ),
        ))
        .await
        .expect("bootstrap import");
    (store, workspace_id)
}

async fn publish_archived_root(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    publish_snapshot: bool,
) {
    let project = path("P02");
    let draft = store
        .read_document(workspace_id, &project, 0, 128, 16 * 1024)
        .await
        .expect("project draft");
    let section_id = draft.sections()[0].section_id().clone();
    let batch = DocumentEditBatch::new(0, vec![DocumentEditOperation::Archive { section_id }])
        .expect("archive batch");
    store
        .execute(&NormalizedCommand::EditDocument(
            NormalizedEditDocument::new(
                CommandId::generate(),
                workspace_id.clone(),
                2,
                project.clone(),
                batch,
            ),
        ))
        .await
        .expect("archive section");
    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace_id.clone(),
                3,
                project.clone(),
                1,
            ),
        ))
        .await
        .expect("publish V02");
    if publish_snapshot {
        let current = store
            .latest_snapshot(workspace_id, &project)
            .await
            .expect("V01 snapshot");
        let revisions = current
            .revisions()
            .iter()
            .map(|(_, revision)| {
                if revision.document() == &project {
                    RevisionPath::parse("P02/V02").expect("V02")
                } else {
                    revision.clone()
                }
            })
            .collect();
        store
            .execute(&NormalizedCommand::PublishSnapshot(
                NormalizedPublishSnapshot::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    4,
                    project,
                    revisions,
                )
                .expect("snapshot command"),
            ))
            .await
            .expect("publish V02 snapshot");
    }
}

fn minimal_entries(project_title: &str) -> Vec<(String, Vec<u8>)> {
    [
        ("P02-coordination-plane-directive.md", "P02", project_title),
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

fn manifest_bytes(candidate: &super::renderer::GeneratedProjectCandidate) -> &[u8] {
    candidate
        .files()
        .iter()
        .find(|file| file.path().as_str().ends_with("/manifest.json"))
        .expect("manifest file")
        .bytes()
}

fn assert_no_forbidden_manifest_keys(value: &serde_json::Value) {
    const FORBIDDEN: &[&str] = &[
        "workspace_id",
        "entity_id",
        "document_id",
        "revision_id",
        "snapshot_id",
        "cursor",
        "actor",
        "worker",
        "runtime_state",
        "generation",
        "last_sequence",
        "archived",
    ];
    match value {
        serde_json::Value::Object(object) => {
            for (key, child) in object {
                assert!(!FORBIDDEN.contains(&key.as_str()), "forbidden key {key}");
                assert_no_forbidden_manifest_keys(child);
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                assert_no_forbidden_manifest_keys(child);
            }
        }
        _ => {}
    }
}

fn materialize_test_candidate(
    candidate: &super::renderer::GeneratedProjectCandidate,
    project_root: &Path,
) {
    fs::create_dir_all(project_root).expect("project root");
    let prefix = format!("{}/", candidate.project_folder());
    for file in candidate.files() {
        let relative = file
            .path()
            .as_str()
            .strip_prefix(&prefix)
            .expect("candidate-relative path");
        let target = project_root.join(relative);
        fs::create_dir_all(target.parent().expect("file parent")).expect("file parent directory");
        fs::write(target, file.bytes()).expect("candidate fixture file");
    }
}

fn filesystem_fingerprint(root: &Path) -> Vec<(String, String, bool, Vec<u8>)> {
    fn visit(root: &Path, path: &Path, output: &mut Vec<(String, String, bool, Vec<u8>)>) {
        let metadata = fs::symlink_metadata(path).expect("fingerprint metadata");
        let relative = path
            .strip_prefix(root)
            .expect("fingerprint relative")
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let readonly = metadata.permissions().readonly();
        if metadata.file_type().is_symlink() {
            output.push((
                relative,
                "symlink".to_owned(),
                readonly,
                fs::read_link(path)
                    .expect("fingerprint link")
                    .as_os_str()
                    .as_encoded_bytes()
                    .to_vec(),
            ));
        } else if metadata.is_dir() {
            output.push((relative, "directory".to_owned(), readonly, Vec::new()));
            let mut children = fs::read_dir(path)
                .expect("fingerprint directory")
                .map(|entry| entry.expect("fingerprint entry").path())
                .collect::<Vec<_>>();
            children.sort();
            for child in children {
                visit(root, &child, output);
            }
        } else {
            output.push((
                relative,
                "file".to_owned(),
                readonly,
                fs::read(path).expect("fingerprint file"),
            ));
        }
    }

    let mut output = Vec::new();
    visit(root, root, &mut output);
    output
}

fn temporary_project_folder() -> (PathBuf, PathBuf) {
    let temporary_root = std::env::temp_dir().join(format!("pisct-t03-{}", uuid::Uuid::now_v7()));
    let project = temporary_root.join("P02-coordination-plane");
    (temporary_root, project)
}

fn path(value: &str) -> HierarchyPath {
    HierarchyPath::parse(value).expect("canonical path")
}
