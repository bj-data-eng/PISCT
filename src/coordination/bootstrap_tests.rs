use std::{collections::BTreeMap, fs, path::PathBuf};

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, NormalizedBootstrapImport},
    domain::{AuthoredCreateWorkspace, CommandId, NormalizedCommand, WorkspaceId},
    path::{HierarchyPath, RevisionPath},
    planning_store::load_revision_by_path,
    store::CoordinationStore,
};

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
    let mut entries = canonical_entries();
    entries.push(("manifest.json".to_owned(), b"{}".to_vec()));
    let packet = packet(entries).expect("manifest-bearing packet");
    let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_test(
        CommandId::generate(),
        workspace_id,
        1,
        packet,
    ));

    assert!(matches!(
        store.execute(&command).await,
        Err(super::store::CoordinationStoreError::Bootstrap(
            BootstrapError::GeneratedTreeMismatch(_)
        ))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 1);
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
    let canonical = String::from_utf8(canonical_entries()[0].1.clone()).expect("UTF-8 fixture");
    for noncanonical in [
        canonical.replace('\n', "\r\n"),
        canonical.replace('\n', "\r"),
        canonical.replacen("\n\n##", "\n##", 1),
        canonical.replacen("\n\nBody", "\n\n\nBody", 1),
        format!("{canonical}\n"),
    ] {
        let mut entries = canonical_entries();
        entries[0].1 = noncanonical.into_bytes();
        assert!(
            packet(entries).is_err(),
            "noncanonical Markdown was admitted"
        );
    }
}

#[test]
fn committed_coordination_markdown_remains_accepted() {
    committed_p02_packet();
}

#[test]
fn coordination_core_correction_packet_is_canonical() {
    BootstrapPacket::read(std::path::Path::new(
        "plans/P03-coordination-core-correction",
    ))
    .expect("coordination core correction packet");
}

#[test]
fn canonical_bootstrap_markdown_reconstructs_accepted_bytes_exactly() {
    let sources = canonical_entries().into_iter().collect::<BTreeMap<_, _>>();
    let packet = packet(canonical_entries()).expect("canonical packet");
    for document in packet.documents() {
        assert_eq!(
            document.canonical_markdown().as_bytes(),
            sources
                .get(document.relative_path())
                .expect("source document"),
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
        .query(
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
        "/test/surgeist-repository"
    );
}

#[tokio::test]
async fn bootstrap_import_reuses_one_repository_for_multiple_projects() {
    let (store, workspace_id) = workspace_store().await;
    let first = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_test(
        CommandId::generate(),
        workspace_id.clone(),
        1,
        packet_for("P02").expect("first packet"),
    ));
    store.execute(&first).await.expect("first project");

    let second = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_test(
        CommandId::generate(),
        workspace_id.clone(),
        2,
        packet_for("P03").expect("second packet"),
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
    let (store, workspace_id) = workspace_store().await;
    let mut entries = canonical_entries();
    entries.retain(|(path, _)| !path.starts_with("sequences/"));
    assert!(matches!(
        packet(entries),
        Err(BootstrapError::MissingAncestor(_))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 1);

    let valid = packet(canonical_entries()).expect("valid packet");
    let wrong_workspace = WorkspaceId::generate();
    let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_test(
        CommandId::generate(),
        wrong_workspace,
        0,
        valid,
    ));
    assert!(store.execute(&command).await.is_err());
    assert_eq!(store.event_count().await.expect("event count"), 1);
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

fn packet(entries: Vec<(String, Vec<u8>)>) -> Result<BootstrapPacket, BootstrapError> {
    BootstrapPacket::from_entries("P02-coordination-plane".to_owned(), path("P02"), entries)
}

pub(super) fn committed_p02_packet() -> BootstrapPacket {
    macro_rules! entry {
        ($path:literal) => {
            (
                $path.to_owned(),
                include_bytes!(concat!("../../plans/P02-coordination-plane/", $path)).to_vec(),
            )
        };
    }

    BootstrapPacket::from_entries(
        "P02-coordination-plane".to_owned(),
        path("P02"),
        vec![
            entry!("P02-coordination-plane-directive.md"),
            entry!("cycles/P02-I01-S01-C01-coordination-plane-replacement.md"),
            entry!("initiatives/P02-I01-path-driven-coordination-plane.md"),
            entry!("manifest.json"),
            entry!("sequences/P02-I01-S01-coordination-plane-replacement.md"),
            entry!("tasks/P02-I01-S01-C01-T01-domain-and-schema.md"),
            entry!("tasks/P02-I01-S01-C01-T02-document-authority.md"),
            entry!("tasks/P02-I01-S01-C01-T03-deterministic-rendering.md"),
            entry!("tasks/P02-I01-S01-C01-T04-role-operations.md"),
            entry!("tasks/P02-I01-S01-C01-T05-git-intelligence.md"),
            entry!("tasks/P02-I01-S01-C01-T06-dashboard.md"),
            entry!("tasks/P02-I01-S01-C01-T07-self-hosting-closure.md"),
        ],
    )
    .expect("committed P02 packet")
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

fn path(value: &str) -> HierarchyPath {
    HierarchyPath::parse(value).expect("canonical path")
}

async fn workspace_store() -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace::for_test(
                &CommandId::generate(),
                &workspace_id,
                "Bootstrap workspace",
            )
            .normalize()
            .expect("workspace command"),
        ))
        .await
        .expect("workspace");
    (store, workspace_id)
}

#[cfg(unix)]
fn temporary_project_folder() -> (PathBuf, PathBuf) {
    let temporary_root =
        std::env::temp_dir().join(format!("surgeist-agent-t02-{}", uuid::Uuid::now_v7()));
    let project = temporary_root.join("P02-coordination-plane");
    (temporary_root, project)
}
