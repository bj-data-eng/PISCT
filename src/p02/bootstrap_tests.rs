use std::{fs, path::PathBuf};

use super::{
    bootstrap::{BootstrapError, BootstrapPacket, NormalizedBootstrapImport},
    domain::{AuthoredCreateWorkspace, CommandId, NormalizedCommand, WorkspaceId},
    path::{HierarchyPath, RevisionPath},
    store::P02Store,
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
    unknown.push(("manifest.json".to_owned(), b"{}".to_vec()));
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

#[tokio::test]
async fn bootstrap_import_is_atomic_and_produces_complete_v01_snapshot() {
    let (store, workspace_id) = workspace_store().await;
    let packet = packet(canonical_entries()).expect("packet");
    let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::new(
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
}

#[tokio::test]
async fn bootstrap_state_read_includes_imported_content() {
    let (store, workspace_id) = workspace_store().await;
    let packet = packet(canonical_entries()).expect("packet");
    store
        .execute(&NormalizedCommand::BootstrapImport(
            NormalizedBootstrapImport::new(CommandId::generate(), workspace_id, 1, packet),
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
            NormalizedBootstrapImport::new(CommandId::generate(), workspace_id, 1, packet),
        ))
        .await
        .expect("bootstrap import");
    let before = store.planning_state_bytes().await.expect("before state");
    store.rebuild_projections().await.expect("replay");
    let after = store.planning_state_bytes().await.expect("after state");
    assert_eq!(after, before);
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
    let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::new(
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

async fn workspace_store() -> (P02Store, WorkspaceId) {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                title: "Bootstrap workspace".to_owned(),
                expected_workspace_sequence: 0,
            }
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
