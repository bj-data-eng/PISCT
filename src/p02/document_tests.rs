use super::document::{
    DocumentDraft, DocumentEditBatch, DocumentEditOperation, NormalizedCreateEntity,
    NormalizedEditDocument, NormalizedPublishRevision, NormalizedPublishSnapshot,
    NormalizedRecordFinding, SectionContent, SectionKind, SectionPlacement,
};
use super::domain::{
    AuthoredCreateWorkspace, AuthoredRegisterProject, Body, CommandId, FindingSeverity,
    NormalizedCommand, SectionId, Title, WorkspaceId,
};
use super::path::{HierarchyPath, RevisionPath};
use super::planning_store::load_revision_by_path;
use super::search::{DocumentSearchRequest, SectionDocumentSelector, SectionReadRequest};
use super::store::{P02Store, P02StoreError};

#[test]
fn failed_multi_operation_edit_preserves_the_complete_draft() {
    let draft = DocumentDraft::empty(Title::normalize("Directive").expect("title"));
    let first = SectionId::generate();
    let missing_parent = SectionId::generate();
    let batch = DocumentEditBatch::new(
        0,
        vec![
            DocumentEditOperation::Insert {
                section_id: first,
                placement: SectionPlacement::root(1).expect("placement"),
                content: SectionContent::new(
                    Title::normalize("Objective").expect("heading"),
                    Body::normalize("Ship the plane.").expect("body"),
                    SectionKind::Objective,
                ),
            },
            DocumentEditOperation::Move {
                section_id: SectionId::generate(),
                placement: SectionPlacement::child(missing_parent, 1).expect("placement"),
            },
        ],
    )
    .expect("batch");

    assert!(draft.edited(&batch, 1).is_err());
    assert_eq!(draft.generation(), 0);
    assert!(draft.sections().is_empty());
}

#[test]
fn archive_restore_replace_and_cycle_rules_validate_the_whole_candidate() {
    let root = SectionId::generate();
    let child = SectionId::generate();
    let draft = DocumentDraft::empty(Title::normalize("Directive").expect("title"))
        .edited(
            &DocumentEditBatch::new(
                0,
                vec![
                    insert(root.clone(), None, 1, "Objective", "Original"),
                    insert(child.clone(), Some(root.clone()), 1, "Detail", "Nested"),
                ],
            )
            .expect("insert batch"),
            1,
        )
        .expect("initial draft");
    let cycle = DocumentEditBatch::new(
        1,
        vec![DocumentEditOperation::Move {
            section_id: root.clone(),
            placement: SectionPlacement::child(child.clone(), 1).expect("placement"),
        }],
    )
    .expect("cycle batch");
    assert!(draft.edited(&cycle, 2).is_err());
    assert_eq!(draft.generation(), 1);

    let archived = draft
        .edited(
            &DocumentEditBatch::new(
                1,
                vec![DocumentEditOperation::Archive {
                    section_id: root.clone(),
                }],
            )
            .expect("archive batch"),
            2,
        )
        .expect("archive subtree");
    assert!(
        archived
            .sections()
            .iter()
            .all(super::document::SectionSnapshot::archived)
    );
    assert!(
        archived
            .edited(
                &DocumentEditBatch::new(
                    2,
                    vec![DocumentEditOperation::Restore {
                        section_id: child.clone(),
                    }],
                )
                .expect("restore child batch"),
                3,
            )
            .is_err()
    );
    let restored = archived
        .edited(
            &DocumentEditBatch::new(
                2,
                vec![
                    DocumentEditOperation::Restore { section_id: root },
                    DocumentEditOperation::Replace {
                        section_id: child.clone(),
                        content: SectionContent::new(
                            Title::normalize("Replaced detail").expect("heading"),
                            Body::normalize("Replacement").expect("body"),
                            SectionKind::Evidence,
                        ),
                    },
                ],
            )
            .expect("restore batch"),
            3,
        )
        .expect("restore and replace");
    let replaced = restored
        .sections()
        .iter()
        .find(|section| section.section_id() == &child)
        .expect("replaced section");
    assert!(!replaced.archived());
    assert_eq!(replaced.heading().as_str(), "Replaced detail");
    assert_eq!(replaced.kind(), SectionKind::Evidence);
}

#[tokio::test]
async fn failed_atomic_edit_writes_no_event_receipt_or_partial_projection() {
    let (store, workspace_id) = store_with_project().await;
    let command_id = CommandId::generate();
    let inserted = SectionId::generate();
    let invalid = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
        command_id.clone(),
        workspace_id.clone(),
        2,
        path("P02"),
        DocumentEditBatch::new(
            0,
            vec![
                insert(inserted.clone(), None, 1, "Objective", "Ship it."),
                DocumentEditOperation::Move {
                    section_id: SectionId::generate(),
                    placement: SectionPlacement::root(1).expect("placement"),
                },
            ],
        )
        .expect("batch"),
    ));
    assert!(matches!(
        store.execute(&invalid).await,
        Err(P02StoreError::Document(_))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 2);
    let read = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("unchanged document");
    assert!(read.sections().is_empty());

    let corrected = edit_command(
        command_id,
        &workspace_id,
        2,
        "P02",
        0,
        vec![insert(inserted, None, 1, "Objective", "Ship it.")],
    );
    store
        .execute(&corrected)
        .await
        .expect("rolled-back command ID is reusable");
    assert_eq!(store.event_count().await.expect("event count"), 3);
}

#[tokio::test]
async fn moving_section_preserves_identity_and_renumbers_active_tree() {
    let (store, workspace_id) = store_with_project().await;
    let objective = SectionId::generate();
    let evidence = SectionId::generate();
    let detail = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02",
            0,
            vec![
                insert(objective.clone(), None, 1, "Objective", "Body"),
                insert(evidence.clone(), None, 2, "Evidence", "Body"),
                insert(
                    detail.clone(),
                    Some(objective.clone()),
                    1,
                    "Detail",
                    "Nested",
                ),
            ],
        ))
        .await
        .expect("initial edit");
    let before = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("before move");
    assert_eq!(
        number_for(&before, &detail),
        "01.01",
        "nested number is derived"
    );

    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            3,
            "P02",
            1,
            vec![DocumentEditOperation::Move {
                section_id: detail.clone(),
                placement: SectionPlacement::root(1).expect("root placement"),
            }],
        ))
        .await
        .expect("move");
    let after = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("after move");
    assert_eq!(number_for(&after, &detail), "01");
    assert_eq!(number_for(&after, &objective), "02");
    assert_eq!(number_for(&after, &evidence), "03");
    let section = store
        .read_section(
            &SectionReadRequest::new(
                workspace_id,
                SectionDocumentSelector::Draft(path("P02")),
                detail,
                32,
            )
            .expect("section read request"),
        )
        .await
        .expect("bounded section read");
    assert_eq!(section.display_number().map(String::as_str), Some("01"));
}

#[tokio::test]
async fn hierarchy_commands_create_every_exact_parent_document_and_replay() {
    let (store, workspace_id) = store_with_project().await;
    for (sequence, entity_path, title) in [
        (2, "P02/I01", "Initiative"),
        (3, "P02/I01/S01", "Sequence"),
        (4, "P02/I01/S01/C01", "Cycle"),
        (5, "P02/I01/S01/C01/T01", "Task"),
    ] {
        store
            .execute(&NormalizedCommand::CreateEntity(
                NormalizedCreateEntity::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    sequence,
                    path(entity_path),
                    Title::normalize(title).expect("title"),
                )
                .expect("entity command"),
            ))
            .await
            .expect("entity");
        let document = store
            .read_document(&workspace_id, &path(entity_path), 0, 10, 1024)
            .await
            .expect("owned document");
        assert!(document.sections().is_empty());
    }
    let invalid = NormalizedCommand::CreateEntity(
        NormalizedCreateEntity::new(
            CommandId::generate(),
            workspace_id.clone(),
            6,
            path("P02/I02/S01"),
            Title::normalize("Wrong parent").expect("title"),
        )
        .expect("normalized exact path"),
    );
    assert!(matches!(
        store.execute(&invalid).await,
        Err(P02StoreError::UnknownEntity(_))
    ));
    assert_eq!(store.event_count().await.expect("event count"), 6);
    let before = store.planning_state_bytes().await.expect("before replay");
    store.rebuild_projections().await.expect("replay");
    let after = store.planning_state_bytes().await.expect("after replay");
    assert_eq!(after, before);
}

#[tokio::test]
async fn revisions_are_store_allocated_immutable_and_digest_repeatable() {
    let (store, workspace_id) = store_with_project().await;
    let section_id = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02",
            0,
            vec![insert(
                section_id.clone(),
                None,
                1,
                "Objective",
                "Stable content",
            )],
        ))
        .await
        .expect("edit");
    let first_command = publish_revision(&workspace_id, 3, "P02", 1, CommandId::generate());
    let first = store.execute(&first_command).await.expect("V01");
    let retry = store.execute(&first_command).await.expect("exact retry");
    assert_eq!(retry, first);
    assert_eq!(store.event_count().await.expect("event count"), 4);
    store
        .execute(&publish_revision(
            &workspace_id,
            4,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("V02");

    let connection = store.database.connect().expect("connection");
    let v01 = load_revision_by_path(
        &connection,
        &workspace_id,
        &RevisionPath::parse("P02/V01").expect("V01"),
    )
    .await
    .expect("V01 read");
    let v02 = load_revision_by_path(
        &connection,
        &workspace_id,
        &RevisionPath::parse("P02/V02").expect("V02"),
    )
    .await
    .expect("V02 read");
    assert_ne!(v01.revision_id, v02.revision_id);
    assert_eq!(v01.content_digest, v02.content_digest);
    assert_eq!(v01.sections, v02.sections);
    assert_revision_section_read(&store, &workspace_id, section_id).await;

    let retryable = CommandId::generate();
    let stale = NormalizedCommand::PublishSnapshot(
        NormalizedPublishSnapshot::new(
            retryable.clone(),
            workspace_id.clone(),
            5,
            path("P02"),
            vec![RevisionPath::parse("P02/V01").expect("V01")],
        )
        .expect("stale selection"),
    );
    assert!(matches!(
        store.execute(&stale).await,
        Err(P02StoreError::StaleRevision(_))
    ));
    store
        .execute(&NormalizedCommand::PublishSnapshot(
            NormalizedPublishSnapshot::new(
                retryable,
                workspace_id.clone(),
                5,
                path("P02"),
                vec![RevisionPath::parse("P02/V02").expect("V02")],
            )
            .expect("current selection"),
        ))
        .await
        .expect("current snapshot");
    let snapshot = store
        .latest_snapshot(&workspace_id, &path("P02"))
        .await
        .expect("snapshot");
    assert_eq!(snapshot.revisions()[0].1.to_string(), "P02/V02");
}

#[tokio::test]
async fn snapshots_require_current_complete_scope() {
    let scenario = two_document_revisions().await;
    let store = scenario.store;
    let workspace_id = scenario.workspace_id;
    let retryable = CommandId::generate();
    let incomplete = NormalizedCommand::PublishSnapshot(
        NormalizedPublishSnapshot::new(
            retryable.clone(),
            workspace_id.clone(),
            7,
            path("P02"),
            vec![RevisionPath::parse("P02/V01").expect("revision")],
        )
        .expect("snapshot command"),
    );
    assert!(matches!(
        store.execute(&incomplete).await,
        Err(P02StoreError::IncompleteSnapshot { .. })
    ));
    assert_eq!(store.event_count().await.expect("event count"), 7);
    let complete = NormalizedCommand::PublishSnapshot(
        NormalizedPublishSnapshot::new(
            retryable,
            workspace_id.clone(),
            7,
            path("P02"),
            vec![
                RevisionPath::parse("P02/I01/V01").expect("initiative revision"),
                RevisionPath::parse("P02/V01").expect("project revision"),
            ],
        )
        .expect("complete snapshot"),
    );
    store
        .execute(&complete)
        .await
        .expect("complete snapshot reuses rolled-back command ID");
    let snapshot = store
        .latest_snapshot(&workspace_id, &path("P02"))
        .await
        .expect("snapshot read");
    assert_eq!(snapshot.revisions().len(), 2);
    assert_eq!(snapshot.revisions()[0].0, path("P02"));
    assert_eq!(snapshot.revisions()[1].0, path("P02/I01"));
}

#[tokio::test]
async fn search_is_canonical_and_bounded_across_drafts_and_revisions() {
    let scenario = two_document_revisions().await;
    let search = scenario
        .store
        .search_documents(
            &DocumentSearchRequest::new(scenario.workspace_id, path("P02"), "needle", 10, 16, true)
                .expect("search request"),
        )
        .await
        .expect("search");
    let keys = search
        .matches()
        .iter()
        .map(|matched| {
            (
                matched.entity_path().to_string(),
                matched.revision_path().map(ToString::to_string),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        vec![
            ("P02".to_owned(), None),
            ("P02".to_owned(), Some("P02/V01".to_owned())),
            ("P02/I01".to_owned(), None),
            ("P02/I01".to_owned(), Some("P02/I01/V01".to_owned())),
        ]
    );
}

#[tokio::test]
async fn search_orders_the_complete_union_before_truncating_independent_of_insertion_order() {
    let left = bounded_search_page(&[3, 1, 2]).await;
    let right = bounded_search_page(&[2, 3, 1]).await;
    let expected = vec![
        ("P02".to_owned(), None),
        ("P02".to_owned(), Some("P02/V01".to_owned())),
        ("P02/I01".to_owned(), None),
        ("P02/I01".to_owned(), Some("P02/I01/V01".to_owned())),
    ];
    assert_eq!(left.0, expected);
    assert_eq!(right.0, expected);
    assert_eq!(left, right);
    assert!(left.1);
}

#[tokio::test]
async fn new_revision_invalidates_only_findings_dependent_on_prior_document() {
    let scenario = two_document_revisions().await;
    let store = scenario.store;
    let workspace_id = scenario.workspace_id;
    let project_section = scenario.project_section;
    let initiative_section = scenario.initiative_section;
    store
        .execute(&NormalizedCommand::PublishSnapshot(
            NormalizedPublishSnapshot::new(
                CommandId::generate(),
                workspace_id.clone(),
                7,
                path("P02"),
                vec![
                    RevisionPath::parse("P02/V01").expect("project revision"),
                    RevisionPath::parse("P02/I01/V01").expect("initiative revision"),
                ],
            )
            .expect("snapshot"),
        ))
        .await
        .expect("snapshot");
    let snapshot = store
        .latest_snapshot(&workspace_id, &path("P02"))
        .await
        .expect("snapshot read");
    let retryable_finding = CommandId::generate();
    let mismatched = NormalizedCommand::RecordFinding(NormalizedRecordFinding::new(
        retryable_finding.clone(),
        workspace_id.clone(),
        8,
        snapshot.snapshot_id().clone(),
        RevisionPath::parse("P02/V01").expect("revision"),
        SectionId::generate(),
        FindingSeverity::Medium,
        Title::normalize("Mismatched").expect("summary"),
        Body::normalize("Detail").expect("detail"),
    ));
    assert!(matches!(
        store.execute(&mismatched).await,
        Err(P02StoreError::FindingTargetMismatch)
    ));
    for (sequence, revision, section) in [
        (8, "P02/V01", project_section.clone()),
        (9, "P02/I01/V01", initiative_section.clone()),
    ] {
        record_finding(
            &store,
            &workspace_id,
            snapshot.snapshot_id(),
            if sequence == 8 {
                retryable_finding.clone()
            } else {
                CommandId::generate()
            },
            sequence,
            revision,
            section,
        )
        .await;
    }
    let project_finding = store
        .latest_finding_for_section(&workspace_id, &project_section)
        .await
        .expect("project finding");
    let initiative_finding = store
        .latest_finding_for_section(&workspace_id, &initiative_section)
        .await
        .expect("initiative finding");
    store
        .execute(&publish_revision(
            &workspace_id,
            10,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("project V02");

    assert!(
        !store
            .read_finding(project_finding.finding_id())
            .await
            .expect("project read")
            .current()
    );
    assert!(
        store
            .read_finding(initiative_finding.finding_id())
            .await
            .expect("initiative read")
            .current()
    );
}

async fn assert_revision_section_read(
    store: &P02Store,
    workspace_id: &WorkspaceId,
    section_id: SectionId,
) {
    let request = SectionReadRequest::new(
        workspace_id.clone(),
        SectionDocumentSelector::Revision(RevisionPath::parse("P02/V01").expect("V01")),
        section_id,
        32,
    )
    .expect("revision section request");
    assert!(store.read_section(&request).await.is_ok());
}

async fn record_finding(
    store: &P02Store,
    workspace_id: &WorkspaceId,
    snapshot_id: &super::domain::PlanningSnapshotId,
    command_id: CommandId,
    sequence: u64,
    revision: &str,
    section: SectionId,
) {
    store
        .execute(&NormalizedCommand::RecordFinding(
            NormalizedRecordFinding::new(
                command_id,
                workspace_id.clone(),
                sequence,
                snapshot_id.clone(),
                RevisionPath::parse(revision).expect("revision"),
                section,
                FindingSeverity::Medium,
                Title::normalize(format!("Finding for {revision}")).expect("summary"),
                Body::normalize("Detail").expect("detail"),
            ),
        ))
        .await
        .expect("finding");
}

struct TwoDocumentScenario {
    store: P02Store,
    workspace_id: WorkspaceId,
    project_section: SectionId,
    initiative_section: SectionId,
}

async fn two_document_revisions() -> TwoDocumentScenario {
    let (store, workspace_id) = store_with_project().await;
    store
        .execute(&NormalizedCommand::CreateEntity(
            NormalizedCreateEntity::new(
                CommandId::generate(),
                workspace_id.clone(),
                2,
                path("P02/I01"),
                Title::normalize("Initiative").expect("title"),
            )
            .expect("initiative"),
        ))
        .await
        .expect("initiative");
    let project_section = SectionId::generate();
    let initiative_section = SectionId::generate();
    for (sequence, entity, section, heading, body) in [
        (
            3,
            "P02",
            project_section.clone(),
            "Needle project",
            "Project body",
        ),
        (
            4,
            "P02/I01",
            initiative_section.clone(),
            "Initiative objective",
            "Needle initiative body",
        ),
    ] {
        store
            .execute(&edit_command(
                CommandId::generate(),
                &workspace_id,
                sequence,
                entity,
                0,
                vec![insert(section, None, 1, heading, body)],
            ))
            .await
            .expect("document edit");
    }
    for (sequence, entity) in [(5, "P02"), (6, "P02/I01")] {
        store
            .execute(&publish_revision(
                &workspace_id,
                sequence,
                entity,
                1,
                CommandId::generate(),
            ))
            .await
            .expect("document revision");
    }
    TwoDocumentScenario {
        store,
        workspace_id,
        project_section,
        initiative_section,
    }
}

async fn bounded_search_page(insertion_order: &[u32]) -> (Vec<(String, Option<String>)>, bool) {
    let (store, workspace_id) = store_with_project().await;
    let mut sequence = 2;
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            sequence,
            "P02",
            0,
            vec![insert(
                SectionId::generate(),
                None,
                1,
                "Needle project",
                "Project body",
            )],
        ))
        .await
        .expect("project edit");
    sequence += 1;
    store
        .execute(&publish_revision(
            &workspace_id,
            sequence,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("project revision");
    sequence += 1;

    for code in insertion_order {
        let entity = format!("P02/I{code:02}");
        store
            .execute(&NormalizedCommand::CreateEntity(
                NormalizedCreateEntity::new(
                    CommandId::generate(),
                    workspace_id.clone(),
                    sequence,
                    path(&entity),
                    Title::normalize(format!("Initiative {code:02}")).expect("initiative title"),
                )
                .expect("initiative command"),
            ))
            .await
            .expect("initiative");
        sequence += 1;
        store
            .execute(&edit_command(
                CommandId::generate(),
                &workspace_id,
                sequence,
                &entity,
                0,
                vec![insert(
                    SectionId::generate(),
                    None,
                    1,
                    &format!("Needle initiative {code:02}"),
                    "Initiative body",
                )],
            ))
            .await
            .expect("initiative edit");
        sequence += 1;
        store
            .execute(&publish_revision(
                &workspace_id,
                sequence,
                &entity,
                1,
                CommandId::generate(),
            ))
            .await
            .expect("initiative revision");
        sequence += 1;
    }

    bounded_search_result(&store, workspace_id).await
}

async fn bounded_search_result(
    store: &P02Store,
    workspace_id: WorkspaceId,
) -> (Vec<(String, Option<String>)>, bool) {
    let result = store
        .search_documents(
            &DocumentSearchRequest::new(workspace_id, path("P02"), "needle", 4, 32, true)
                .expect("bounded search"),
        )
        .await
        .expect("search result");
    let keys = result
        .matches()
        .iter()
        .map(|matched| {
            (
                matched.entity_path().to_string(),
                matched.revision_path().map(ToString::to_string),
            )
        })
        .collect();
    let serialized = serde_json::to_value(&result).expect("serialized search result");
    (
        keys,
        serialized["truncated"].as_bool().expect("truncated flag"),
    )
}

fn path(value: &str) -> HierarchyPath {
    HierarchyPath::parse(value).expect("canonical path")
}

fn insert(
    section_id: SectionId,
    parent_id: Option<SectionId>,
    ordinal: u32,
    heading: &str,
    body: &str,
) -> DocumentEditOperation {
    DocumentEditOperation::Insert {
        section_id,
        placement: SectionPlacement::new(parent_id, ordinal).expect("placement"),
        content: SectionContent::new(
            Title::normalize(heading).expect("heading"),
            Body::normalize(body).expect("body"),
            SectionKind::Objective,
        ),
    }
}

fn edit_command(
    command_id: CommandId,
    workspace_id: &WorkspaceId,
    expected_workspace_sequence: u64,
    entity_path: &str,
    expected_generation: u64,
    operations: Vec<DocumentEditOperation>,
) -> NormalizedCommand {
    NormalizedCommand::EditDocument(NormalizedEditDocument::new(
        command_id,
        workspace_id.clone(),
        expected_workspace_sequence,
        path(entity_path),
        DocumentEditBatch::new(expected_generation, operations).expect("batch"),
    ))
}

fn publish_revision(
    workspace_id: &WorkspaceId,
    expected_workspace_sequence: u64,
    entity_path: &str,
    expected_generation: u64,
    command_id: CommandId,
) -> NormalizedCommand {
    NormalizedCommand::PublishRevision(NormalizedPublishRevision::new(
        command_id,
        workspace_id.clone(),
        expected_workspace_sequence,
        path(entity_path),
        expected_generation,
    ))
}

fn number_for<'a>(read: &'a super::document::DocumentRead, section_id: &SectionId) -> &'a str {
    read.sections()
        .iter()
        .find(|section| section.section_id() == section_id)
        .and_then(|section| section.display_number())
        .map(String::as_str)
        .expect("display number")
}

async fn store_with_project() -> (P02Store, WorkspaceId) {
    let store = P02Store::open_memory().await.expect("store");
    let workspace_id = WorkspaceId::generate();
    store
        .execute(&NormalizedCommand::CreateWorkspace(
            AuthoredCreateWorkspace {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                title: "Workspace".to_owned(),
                expected_workspace_sequence: 0,
            }
            .normalize()
            .expect("workspace command"),
        ))
        .await
        .expect("workspace");
    store
        .execute(&NormalizedCommand::RegisterProject(
            AuthoredRegisterProject {
                command_id: CommandId::generate().to_string(),
                workspace_id: workspace_id.to_string(),
                expected_workspace_sequence: 1,
                path: "P02".to_owned(),
                title: "Coordination plane".to_owned(),
                repository_root: "/workspace/project".to_owned(),
            }
            .normalize()
            .expect("project command"),
        ))
        .await
        .expect("project");
    (store, workspace_id)
}
