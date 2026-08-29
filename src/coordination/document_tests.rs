use super::bootstrap_tests::{canonical_projects, import_entry, strict_packet};
use super::command_boundary::{CoordinationCommandBoundary, document_section_receipts};
use super::document::{
    ClosedDocumentReadItem, ClosedDocumentReadLocator, ClosedDocumentReadRequest,
    ClosedDocumentReadSelection, ClosedDocumentReadSource, DocumentDraft, DocumentEditBatch,
    DocumentEditOperation, NormalizedEditDocument, NormalizedPublishRevision,
    NormalizedPublishSnapshot, NormalizedRecordFinding, ResolvedDocumentReadRow, SectionContent,
    SectionKind, SectionPlacement,
};
use super::domain::{
    Body, CanonicalRepositoryRoot, CommandId, ContentDigest, FindingSeverity, NormalizedCommand,
    SectionId, Title, WorkspaceId,
};
use super::path::{HierarchyPath, RevisionPath};
use super::planning_store::{
    PlanningEventPayload, apply_planning_event, load_document, load_revision_by_path,
};
use super::role::{
    CoordinatorEditRequest, CoordinatorEditResult, DocumentEditInput, DocumentSearchArchivedInput,
    DocumentSearchFieldInput, DocumentSourceInput, SectionKindInput,
};
use super::search::{
    ClosedDocumentSearchBasis, ClosedDocumentSearchRequest, DocumentSearchRequest,
    SectionDocumentSelector, SectionReadRequest,
};
use super::store::{CoordinationStore, CoordinationStoreError};
use super::transaction_boundary::{
    MutationClassification, MutationProcedure, StoreSql as _, begin_mutation,
};
use turso::Value;

#[tokio::test]
async fn section_insert_receipt_supplies_sequence_binding_identity() {
    let (store, workspace_id) = store_with_project().await;
    let result = CoordinationCommandBoundary::new(store.clone())
        .edit_in_workspace(
            &workspace_id,
            CoordinatorEditRequest {
                path: "P02".into(),
                planning_session: None,
                expected_generation: 0,
                document_operations: vec![
                    insert_input(None, 1, "First", "First body"),
                    insert_input(None, 2, "Second", "Second body"),
                ],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("insert document sections");
    let receipt = document_receipt_json(&result);
    let section_receipts = receipt["section_receipts"]
        .as_array()
        .expect("binding-ready section receipts");
    assert_eq!(section_receipts.len(), 2);

    let draft = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("inserted draft");
    let draft_ids = draft
        .sections()
        .iter()
        .map(|section| section.section_id().to_string())
        .collect::<Vec<_>>();
    for (index, section_receipt) in section_receipts.iter().enumerate() {
        assert_eq!(section_receipt["path"], "P02");
        assert_eq!(section_receipt["generation"], 1);
        assert_eq!(section_receipt["section_id"], draft_ids[index]);
        assert_eq!(
            section_receipt
                .as_object()
                .expect("closed section receipt")
                .len(),
            3
        );
    }
}

#[tokio::test]
async fn document_mutation_receipts_preserve_operation_order_and_retry_identity() {
    let (store, workspace_id) = store_with_project().await;
    let boundary = CoordinationCommandBoundary::new(store.clone());
    boundary
        .edit_in_workspace(
            &workspace_id,
            CoordinatorEditRequest {
                path: "P02".into(),
                planning_session: None,
                expected_generation: 0,
                document_operations: vec![
                    insert_input(None, 1, "Root", "Root body"),
                    insert_input(None, 2, "Child", "Child body"),
                ],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("insert receipt fixture");
    let draft = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("receipt fixture draft");
    let root = draft.sections()[0].section_id().to_string();
    let child = draft.sections()[1].section_id().to_string();

    let result = boundary
        .edit_in_workspace(
            &workspace_id,
            CoordinatorEditRequest {
                path: "P02".into(),
                planning_session: None,
                expected_generation: 1,
                document_operations: vec![
                    DocumentEditInput::Replace {
                        section_id: root.clone(),
                        heading: "Replaced root".into(),
                        body: "Replacement".into(),
                        section_kind: SectionKindInput::Evidence,
                    },
                    DocumentEditInput::Move {
                        section_id: child.clone(),
                        parent_section_id: Some(root.clone()),
                        ordinal: 1,
                    },
                    DocumentEditInput::Archive {
                        section_id: root.clone(),
                    },
                    DocumentEditInput::Restore {
                        section_id: root.clone(),
                        parent_section_id: None,
                        ordinal: 1,
                    },
                ],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("replace, move, archive, and restore");
    let receipt = document_receipt_json(&result);
    let actual = receipt["section_receipts"]
        .as_array()
        .expect("operation receipts")
        .iter()
        .map(|item| {
            (
                item["path"].as_str().expect("receipt path"),
                item["section_id"].as_str().expect("receipt section"),
                item["generation"].as_u64().expect("receipt generation"),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        vec![
            ("P02", root.as_str(), 2),
            ("P02", root.as_str(), 2),
            ("P02", child.as_str(), 2),
            ("P02", root.as_str(), 2),
            ("P02", child.as_str(), 2),
            ("P02", root.as_str(), 2),
            ("P02", child.as_str(), 2),
        ]
    );
    let first_encoding = serde_json::to_vec(&result).expect("first receipt encoding");
    let retry_encoding = serde_json::to_vec(&result).expect("retry receipt encoding");
    assert_eq!(retry_encoding, first_encoding);

    let retry_command = edit_command(
        CommandId::generate(),
        &workspace_id,
        4,
        "P02",
        2,
        vec![DocumentEditOperation::Replace {
            section_id: SectionId::parse(root).expect("root section ID"),
            content: SectionContent::new(
                Title::normalize("Exact retry").expect("retry heading"),
                Body::normalize("Exact retry body").expect("retry body"),
                SectionKind::Evidence,
            ),
        }],
    );
    let connection = store.database.connect().expect("retry basis connection");
    let (_, retry_basis) = load_document(&connection, &workspace_id, &path("P02"))
        .await
        .expect("retry receipt basis");
    let first_receipts = document_section_receipts(&retry_command, &path("P02"), &retry_basis)
        .expect("first section receipts");
    let first = store
        .execute(&retry_command)
        .await
        .expect("first edit attempt");
    let event_count = store.event_count().await.expect("first event count");
    let retry = store
        .execute(&retry_command)
        .await
        .expect("exact edit retry");
    let retry_receipts = document_section_receipts(&retry_command, &path("P02"), &retry_basis)
        .expect("retry section receipts");
    assert_eq!(retry, first);
    assert_eq!(
        serde_json::to_vec(&retry_receipts).expect("retry receipt bytes"),
        serde_json::to_vec(&first_receipts).expect("first receipt bytes")
    );
    assert_eq!(
        store.event_count().await.expect("retry event count"),
        event_count,
        "exact retry wrote another event"
    );
}

#[tokio::test]
async fn indirect_section_receipts_include_nested_archive_restore_changes_in_deterministic_operation_order()
 {
    let (store, workspace_id) = store_with_project().await;
    let root = SectionId::generate();
    let child = SectionId::generate();
    let grandchild = SectionId::generate();
    let sibling = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02",
            0,
            vec![
                insert(root.clone(), None, 1, "Root", "Root body"),
                insert(child.clone(), Some(root.clone()), 1, "Child", "Child body"),
                insert(
                    grandchild.clone(),
                    Some(child.clone()),
                    1,
                    "Grandchild",
                    "Grandchild body",
                ),
                insert(
                    sibling.clone(),
                    Some(root.clone()),
                    2,
                    "Sibling",
                    "Sibling body",
                ),
            ],
        ))
        .await
        .expect("nested receipt fixture");

    let result = CoordinationCommandBoundary::new(store)
        .edit_in_workspace(
            &workspace_id,
            CoordinatorEditRequest {
                path: "P02".into(),
                planning_session: None,
                expected_generation: 1,
                document_operations: vec![
                    DocumentEditInput::Archive {
                        section_id: root.to_string(),
                    },
                    DocumentEditInput::Restore {
                        section_id: root.to_string(),
                        parent_section_id: None,
                        ordinal: 1,
                    },
                ],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("archive and restore nested subtree");

    let mut operation_order = vec![
        root.to_string(),
        child.to_string(),
        grandchild.to_string(),
        sibling.to_string(),
    ];
    operation_order.sort();
    assert_eq!(
        receipt_section_ids(&result),
        [operation_order.clone(), operation_order].concat()
    );
}

#[tokio::test]
async fn indirect_section_receipts_include_old_and_new_sibling_reindexes_for_move() {
    let (store, workspace_id) = store_with_project().await;
    let left = SectionId::generate();
    let moved = SectionId::generate();
    let old_sibling = SectionId::generate();
    let right = SectionId::generate();
    let fixed_new_sibling = SectionId::generate();
    let shifted_new_sibling = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02",
            0,
            vec![
                insert(left.clone(), None, 1, "Left", "Left body"),
                insert(moved.clone(), Some(left.clone()), 1, "Moved", "Moved body"),
                insert(
                    old_sibling.clone(),
                    Some(left.clone()),
                    2,
                    "Old sibling",
                    "Old sibling body",
                ),
                insert(right.clone(), None, 2, "Right", "Right body"),
                insert(
                    fixed_new_sibling.clone(),
                    Some(right.clone()),
                    1,
                    "Fixed new sibling",
                    "Fixed new sibling body",
                ),
                insert(
                    shifted_new_sibling.clone(),
                    Some(right.clone()),
                    2,
                    "Shifted new sibling",
                    "Shifted new sibling body",
                ),
            ],
        ))
        .await
        .expect("sibling reindex receipt fixture");

    let result = CoordinationCommandBoundary::new(store)
        .edit_in_workspace(
            &workspace_id,
            CoordinatorEditRequest {
                path: "P02".into(),
                planning_session: None,
                expected_generation: 1,
                document_operations: vec![DocumentEditInput::Move {
                    section_id: moved.to_string(),
                    parent_section_id: Some(right.to_string()),
                    ordinal: 2,
                }],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await
        .expect("move across sibling groups");

    let mut operation_order = vec![
        old_sibling.to_string(),
        moved.to_string(),
        fixed_new_sibling.to_string(),
        shifted_new_sibling.to_string(),
    ];
    operation_order.sort();
    assert_eq!(receipt_section_ids(&result), operation_order);
}

#[tokio::test]
async fn indirect_section_receipts_failed_batch_writes_nothing() {
    let (store, workspace_id) = store_with_project().await;
    let root = SectionId::generate();
    let child = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02",
            0,
            vec![
                insert(root.clone(), None, 1, "Root", "Root body"),
                insert(child, Some(root.clone()), 1, "Child", "Child body"),
            ],
        ))
        .await
        .expect("failed indirect receipt fixture");
    let event_count = store.event_count().await.expect("fixture event count");

    let failure = CoordinationCommandBoundary::new(store.clone())
        .edit_in_workspace(
            &workspace_id,
            CoordinatorEditRequest {
                path: "P02".into(),
                planning_session: None,
                expected_generation: 1,
                document_operations: vec![
                    DocumentEditInput::Archive {
                        section_id: root.to_string(),
                    },
                    DocumentEditInput::Move {
                        section_id: SectionId::generate().to_string(),
                        parent_section_id: None,
                        ordinal: 1,
                    },
                ],
                dependency_operations: Vec::new(),
                sequence_operations: Vec::new(),
                expected_workspace_cursor: None,
            },
        )
        .await;
    assert!(failure.is_err());
    assert_eq!(
        store.event_count().await.expect("failed batch event count"),
        event_count
    );
    let draft = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("unchanged draft");
    assert_eq!(draft.generation(), Some(1));
    assert!(draft.sections().iter().all(|section| !section.archived()));
}

#[tokio::test]
async fn document_search_and_edit_reject_wrong_workspace_section_source_without_writes() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let packet = strict_packet(
        "P02",
        vec![import_entry("P02", "Coordination Plane")],
        vec![("P01", "archived")],
    );
    let left_workspace = store
        .import_test_packet(
            packet.clone(),
            CanonicalRepositoryRoot::normalize("/workspace/section-source-left")
                .expect("left repository"),
        )
        .await
        .expect("left import");
    let right_workspace = store
        .import_test_packet(
            packet,
            CanonicalRepositoryRoot::normalize("/workspace/section-source-right")
                .expect("right repository"),
        )
        .await
        .expect("right import");
    let left = store
        .read_document(&left_workspace, &path("P02"), 0, 10, 1024)
        .await
        .expect("left document");
    let right = store
        .read_document(&right_workspace, &path("P02"), 0, 10, 1024)
        .await
        .expect("right document");
    let section_id = left.sections()[0].section_id().clone();
    assert_eq!(right.sections()[0].section_id(), &section_id);
    let left_search = store
        .search_document_page(&closed_draft_search(
            left_workspace.clone(),
            "P02",
            "Objective",
            [DocumentSearchFieldInput::Heading],
        ))
        .await
        .expect("left search");
    let right_search = store
        .search_document_page(&closed_draft_search(
            right_workspace.clone(),
            "P02",
            "Objective",
            [DocumentSearchFieldInput::Heading],
        ))
        .await
        .expect("right search");
    assert_eq!(left_search.matches.len(), 1);
    assert_eq!(right_search.matches.len(), 1);
    assert_eq!(left_search.matches[0].locator, section_id.to_string());
    assert_eq!(right_search.matches[0].locator, section_id.to_string());
    assert_ne!(left_search.basis_digest, right_search.basis_digest);
    let mut cross_workspace_continuation = closed_draft_search(
        right_workspace.clone(),
        "P02",
        "Objective",
        [DocumentSearchFieldInput::Heading],
    );
    cross_workspace_continuation.continuation_basis_digest = Some(left_search.basis_digest.clone());
    cross_workspace_continuation.after = Some(left_search.matches[0].position());
    assert!(matches!(
        store
            .search_document_page(&cross_workspace_continuation)
            .await,
        Err(CoordinationStoreError::SearchBasisStale)
    ));

    let wrong_workspace = WorkspaceId::generate();
    let connection = store.database.connect().expect("fixture connection");
    let affected = connection
        .sql_execute(
            "UPDATE coordination_document_sections
             SET workspace_id = ?
             WHERE workspace_id = ? AND section_id = ?",
            vec![
                Value::Text(wrong_workspace.to_string()),
                Value::Text(right_workspace.to_string()),
                Value::Text(section_id.to_string()),
            ],
        )
        .await
        .expect("wrong-workspace source fixture");
    assert_eq!(affected, 1);
    drop(connection);

    let state_before = store
        .planning_state_bytes()
        .await
        .expect("state before rejected edit");
    let events_before = store.event_count().await.expect("event count before edit");
    let right_sequence = store
        .core_workspace_cursor(&right_workspace)
        .await
        .expect("right workspace sequence");
    let edit = edit_command(
        CommandId::generate(),
        &right_workspace,
        right_sequence,
        "P02",
        0,
        vec![DocumentEditOperation::Replace {
            section_id: section_id.clone(),
            content: SectionContent::new(
                Title::normalize("Wrong workspace replacement").expect("heading"),
                Body::normalize("Must not be written").expect("body"),
                SectionKind::Objective,
            ),
        }],
    );
    assert!(matches!(
        store.execute(&edit).await,
        Err(CoordinationStoreError::Document(
            super::document::DocumentError::UnknownSection(_)
        ))
    ));
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("state after rejected edit"),
        state_before
    );
    assert_eq!(
        store.event_count().await.expect("event count after edit"),
        events_before
    );

    let read = SectionReadRequest::new(
        right_workspace.clone(),
        SectionDocumentSelector::Draft(path("P02")),
        section_id.clone(),
        1024,
    )
    .expect("section read request");
    assert!(matches!(
        store.read_section(&read).await,
        Err(CoordinationStoreError::Document(
            super::document::DocumentError::UnknownSection(_)
        ))
    ));
    let search = store
        .search_documents(
            &DocumentSearchRequest::new(right_workspace, path("P02"), "Objective", 20, 128, false)
                .expect("search request"),
        )
        .await
        .expect("wrong-workspace source is invisible");
    assert!(search.matches().is_empty());

    let left_read = SectionReadRequest::new(
        left_workspace,
        SectionDocumentSelector::Draft(path("P02")),
        section_id,
        1024,
    )
    .expect("left section read request");
    assert!(store.read_section(&left_read).await.is_ok());
}

#[tokio::test]
async fn transaction_boundary_document_edit_rejects_same_workspace_cross_lineage_section_collision_atomically()
 {
    let (store, workspace_id) =
        store_with_imported_hierarchy(vec![("P02/I01", "Initiative")]).await;
    let project = store
        .read_document(&workspace_id, &path("P02"), 0, 10, 1024)
        .await
        .expect("project document");
    let project_section = project.sections()[0].section_id().clone();
    let wrong_document = SectionReadRequest::new(
        workspace_id.clone(),
        SectionDocumentSelector::Draft(path("P02/I01")),
        project_section.clone(),
        1024,
    )
    .expect("wrong-document section request");
    assert!(matches!(
        store.read_section(&wrong_document).await,
        Err(CoordinationStoreError::Document(
            super::document::DocumentError::UnknownSection(_)
        ))
    ));
    let before = store
        .planning_state_bytes()
        .await
        .expect("state before collision");
    let event_count = store
        .event_count()
        .await
        .expect("event count before collision");

    let collision = edit_command(
        CommandId::generate(),
        &workspace_id,
        event_count,
        "P02/I01",
        0,
        vec![insert(
            project_section,
            None,
            2,
            "Cross-lineage collision",
            "Must not be inserted",
        )],
    );
    assert!(store.execute(&collision).await.is_err());
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("state after collision"),
        before
    );
    assert_eq!(
        store
            .event_count()
            .await
            .expect("event count after collision"),
        event_count
    );
}

#[tokio::test]
async fn document_edit_rejects_event_document_rebound_to_another_path_atomically() {
    let (store, workspace_id) =
        store_with_imported_hierarchy(vec![("P02/I01", "Initiative")]).await;
    let (project_document_id, _) = load_document(
        &store.database.connect().expect("project source connection"),
        &workspace_id,
        &path("P02"),
    )
    .await
    .expect("project document source");
    let initiative = store
        .read_document(&workspace_id, &path("P02/I01"), 0, 10, 1024)
        .await
        .expect("initiative draft");
    let initiative_section = initiative.sections()[0].section_id().clone();
    let expected_workspace_sequence = store.event_count().await.expect("import event count");
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            expected_workspace_sequence,
            "P02/I01",
            0,
            vec![DocumentEditOperation::Replace {
                section_id: initiative_section,
                content: SectionContent::new(
                    Title::normalize("Edited initiative").expect("heading"),
                    Body::normalize("Exact event source").expect("body"),
                    SectionKind::Evidence,
                ),
            }],
        ))
        .await
        .expect("initiative edit");

    let edit_sequence = store.event_count().await.expect("edit event count");
    let before = store
        .planning_state_bytes()
        .await
        .expect("projection before rebound replay");
    let mut payload = serde_json::from_str::<serde_json::Value>(
        &store
            .event_payload(edit_sequence)
            .await
            .expect("document edit payload"),
    )
    .expect("document edit payload JSON");
    assert_eq!(payload["planning_event"], "document_edited");
    payload["document_id"] = serde_json::json!(project_document_id.to_string());
    store
        .replace_event_payload(
            edit_sequence,
            serde_json::to_string(&payload).expect("rebound event JSON"),
        )
        .await
        .expect("replace event document source");

    assert!(matches!(
        store.rebuild_projections().await,
        Err(CoordinationStoreError::CorruptLedger { sequence, .. })
            if sequence == edit_sequence
    ));
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("projection after rejected rebound replay"),
        before,
        "rejected rebound replay must not partially replace projections"
    );
}

fn insert_input(
    parent_section_id: Option<String>,
    ordinal: u32,
    heading: &str,
    body: &str,
) -> DocumentEditInput {
    DocumentEditInput::Insert {
        parent_section_id,
        ordinal,
        heading: heading.into(),
        body: body.into(),
        section_kind: SectionKindInput::Objective,
    }
}

fn document_receipt_json(result: &CoordinatorEditResult) -> serde_json::Value {
    assert!(matches!(result, CoordinatorEditResult::Document(_)));
    serde_json::to_value(result).expect("document receipt JSON")
}

fn receipt_section_ids(result: &CoordinatorEditResult) -> Vec<String> {
    document_receipt_json(result)["section_receipts"]
        .as_array()
        .expect("section receipts")
        .iter()
        .map(|receipt| {
            receipt["section_id"]
                .as_str()
                .expect("receipt section ID")
                .to_owned()
        })
        .collect()
}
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
        Err(CoordinationStoreError::Document(_))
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
async fn moving_section_preserves_identity_and_reorders_active_tree() {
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
        before
            .sections()
            .iter()
            .map(|section| section.section_id())
            .collect::<Vec<_>>(),
        [&objective, &detail, &evidence]
    );
    assert_eq!(before.sections()[1].parent_section_id(), Some(&objective));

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
    assert_eq!(
        after
            .sections()
            .iter()
            .map(|section| section.section_id())
            .collect::<Vec<_>>(),
        [&detail, &objective, &evidence]
    );
    assert_eq!(after.sections()[0].parent_section_id(), None);
    let section = store
        .read_section(
            &SectionReadRequest::new(
                workspace_id,
                SectionDocumentSelector::Draft(path("P02")),
                detail.clone(),
                32,
            )
            .expect("section read request"),
        )
        .await
        .expect("bounded section read");
    assert_eq!(section.section_id(), &detail);
    assert_eq!(section.parent_section_id(), None);
}

#[tokio::test]
async fn admin_import_creates_every_exact_parent_document_and_replay() {
    let hierarchy = [
        ("P02/I01", "Initiative"),
        ("P02/I01/S01", "Sequence"),
        ("P02/I01/S01/C01", "Cycle"),
        ("P02/I01/S01/C01/T01", "Task"),
    ];
    let (store, workspace_id) = store_with_imported_hierarchy(
        hierarchy
            .iter()
            .map(|(entity, title)| (*entity, *title))
            .collect(),
    )
    .await;
    for (entity_path, _) in hierarchy {
        let document = store
            .read_document(&workspace_id, &path(entity_path), 0, 10, 1024)
            .await
            .expect("owned document");
        assert_eq!(document.sections().len(), 1);
    }
    let invalid_store = CoordinationStore::open_memory_isolated()
        .await
        .expect("invalid store");
    let invalid = invalid_store
        .import_test_packet(
            strict_packet(
                "P02",
                vec![
                    import_entry("P02", "Coordination Plane"),
                    import_entry("P02/I02/S01", "Wrong Parent"),
                ],
                vec![("P01", "archived")],
            ),
            CanonicalRepositoryRoot::normalize("/workspace/invalid-project").expect("repository"),
        )
        .await;
    assert!(matches!(invalid, Err(CoordinationStoreError::Bootstrap(_))));
    assert_eq!(store.event_count().await.expect("event count"), 1);
    assert_eq!(
        invalid_store
            .event_count()
            .await
            .expect("invalid event count"),
        0
    );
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
    assert_eq!(
        store
            .published_revision_for_result(&first)
            .await
            .expect("V01 receipt")
            .to_string(),
        "P02/V01"
    );
    assert_eq!(store.event_count().await.expect("event count"), 4);
    let second = store
        .execute(&publish_revision(
            &workspace_id,
            4,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("V02");
    assert_eq!(
        store
            .published_revision_for_result(&second)
            .await
            .expect("V02 receipt")
            .to_string(),
        "P02/V02"
    );
    store
        .rebuild_projections()
        .await
        .expect("projection replay");
    let delayed_retry = store
        .execute(&first_command)
        .await
        .expect("delayed exact V01 retry");
    assert_eq!(delayed_retry, first);
    assert_eq!(
        store
            .published_revision_for_result(&delayed_retry)
            .await
            .expect("replayed V01 receipt")
            .to_string(),
        "P02/V01"
    );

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
        Err(CoordinationStoreError::StaleRevision(_))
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
async fn immutable_revision_replay_accepts_exact_rows_and_rejects_divergence_atomically() {
    let scenario = two_document_revisions().await;
    let payload = serde_json::from_str::<PlanningEventPayload>(
        &scenario
            .store
            .event_payload(4)
            .await
            .expect("project revision event"),
    )
    .expect("revision event payload");

    let mut connection = scenario.store.database.connect().expect("connection");
    let expected_revision = load_revision_by_path(
        &connection,
        &scenario.workspace_id,
        &RevisionPath::parse("P02/V02").expect("revision path"),
    )
    .await
    .expect("expected immutable revision");
    let exact = begin_mutation(
        &mut connection,
        MutationProcedure::RebuildProjections,
        MutationClassification::RebuildProjections,
    )
    .await
    .expect("exact replay transaction");
    apply_planning_event(&exact, &payload, 4)
        .await
        .expect("exact immutable replay");
    exact.rollback().await.expect("exact replay rollback");

    connection
        .sql_execute_batch("DROP TRIGGER coordination_document_revisions_no_update;")
        .await
        .expect("disable immutable trigger for corruption fixture");
    let changed = connection
        .sql_execute(
            "UPDATE coordination_document_revisions
             SET title = 'divergent retained revision'
             WHERE workspace_id = ? AND revision_path = 'P02/V02'",
            vec![Value::Text(scenario.workspace_id.to_string())],
        )
        .await
        .expect("divergent immutable row");
    assert_eq!(changed, 1);
    drop(connection);

    let before = scenario
        .store
        .planning_state_bytes()
        .await
        .expect("state before divergent replay");
    let mut connection = scenario.store.database.connect().expect("connection");
    let divergent = begin_mutation(
        &mut connection,
        MutationProcedure::RebuildProjections,
        MutationClassification::RebuildProjections,
    )
    .await
    .expect("divergent replay transaction");
    let error = apply_planning_event(&divergent, &payload, 4)
        .await
        .expect_err("divergent retained immutable row must fail");
    assert!(matches!(
        error,
        CoordinationStoreError::CorruptPlanningData(_)
    ));
    divergent
        .rollback()
        .await
        .expect("divergent replay rollback");
    assert_eq!(
        scenario
            .store
            .planning_state_bytes()
            .await
            .expect("state after divergent replay"),
        before,
        "rejected divergent replay must leave every retained row unchanged"
    );

    let connection = scenario.store.database.connect().expect("connection");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_revision_sections_no_update;")
        .await
        .expect("disable immutable section trigger for corruption fixture");
    connection
        .sql_execute(
            "UPDATE coordination_document_revisions SET title = ?
             WHERE workspace_id = ? AND revision_path = 'P02/V02'",
            vec![
                Value::Text(expected_revision.title.as_str().to_owned()),
                Value::Text(scenario.workspace_id.to_string()),
            ],
        )
        .await
        .expect("restore exact immutable revision row");
    let changed = connection
        .sql_execute(
            "UPDATE coordination_revision_sections SET body = 'divergent retained section'
             WHERE revision_id = ? AND section_id = ?",
            vec![
                Value::Text(expected_revision.revision_id.to_string()),
                Value::Text(scenario.project_section.to_string()),
            ],
        )
        .await
        .expect("divergent immutable section row");
    assert_eq!(changed, 1);
    drop(connection);
    let before = scenario
        .store
        .planning_state_bytes()
        .await
        .expect("state before divergent section replay");
    let mut connection = scenario.store.database.connect().expect("connection");
    let divergent_section = begin_mutation(
        &mut connection,
        MutationProcedure::RebuildProjections,
        MutationClassification::RebuildProjections,
    )
    .await
    .expect("divergent section replay transaction");
    assert!(matches!(
        apply_planning_event(&divergent_section, &payload, 4).await,
        Err(CoordinationStoreError::CorruptPlanningData(_))
    ));
    divergent_section
        .rollback()
        .await
        .expect("divergent section replay rollback");
    assert_eq!(
        scenario
            .store
            .planning_state_bytes()
            .await
            .expect("state after divergent section replay"),
        before,
        "rejected divergent section replay must be atomic"
    );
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
            5,
            path("P02"),
            vec![RevisionPath::parse("P02/V02").expect("revision")],
        )
        .expect("snapshot command"),
    );
    assert!(matches!(
        store.execute(&incomplete).await,
        Err(CoordinationStoreError::IncompleteSnapshot { .. })
    ));
    assert_eq!(store.event_count().await.expect("event count"), 5);
    let complete = NormalizedCommand::PublishSnapshot(
        NormalizedPublishSnapshot::new(
            retryable,
            workspace_id.clone(),
            5,
            path("P02"),
            vec![
                RevisionPath::parse("P02/I01/V02").expect("initiative revision"),
                RevisionPath::parse("P02/V02").expect("project revision"),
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
            ("P02".to_owned(), Some("P02/V02".to_owned())),
            ("P02/I01".to_owned(), None),
            ("P02/I01".to_owned(), Some("P02/I01/V02".to_owned())),
        ]
    );
}

#[tokio::test]
async fn immutable_search_and_read_bind_workspace_and_document_lineage() {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let packet = strict_packet(
        "P02",
        vec![
            import_entry("P02", "Coordination Plane"),
            import_entry("P02/I01", "Initiative"),
        ],
        vec![("P01", "archived")],
    );
    let left_workspace = store
        .import_test_packet(
            packet.clone(),
            CanonicalRepositoryRoot::normalize("/workspace/immutable-left")
                .expect("left repository"),
        )
        .await
        .expect("left import");
    let right_workspace = store
        .import_test_packet(
            packet,
            CanonicalRepositoryRoot::normalize("/workspace/immutable-right")
                .expect("right repository"),
        )
        .await
        .expect("right import");

    let left_search = store
        .search_document_page(&closed_revision_search(
            left_workspace.clone(),
            "P02/V01",
            "Objective",
            [DocumentSearchFieldInput::Heading],
        ))
        .await
        .expect("left immutable search");
    let right_search = store
        .search_document_page(&closed_revision_search(
            right_workspace.clone(),
            "P02/V01",
            "Objective",
            [DocumentSearchFieldInput::Heading],
        ))
        .await
        .expect("right immutable search");
    assert_eq!(left_search.matches.len(), 1);
    assert_eq!(right_search.matches.len(), 1);
    assert_ne!(
        left_search.basis_digest, right_search.basis_digest,
        "immutable search basis must bind workspace and stored revision identities"
    );
    let mut cross_workspace = closed_revision_search(
        right_workspace.clone(),
        "P02/V01",
        "Objective",
        [DocumentSearchFieldInput::Heading],
    );
    cross_workspace.continuation_basis_digest = Some(left_search.basis_digest.clone());
    cross_workspace.after = Some(left_search.matches[0].position());
    assert!(matches!(
        store.search_document_page(&cross_workspace).await,
        Err(CoordinationStoreError::InvalidSearchContinuation)
    ));

    let first_page_digest =
        ContentDigest::parse(super::sha256::digest_hex(b"cross-workspace-immutable-read"))
            .expect("first-page digest");
    let immutable_read = |workspace_id: WorkspaceId, locator: &str| ClosedDocumentReadRequest {
        workspace_id,
        selection: ClosedDocumentReadSelection::Sections(vec![ClosedDocumentReadItem {
            source: ClosedDocumentReadSource::Revision {
                revision_path: RevisionPath::parse("P02/V01").expect("revision"),
            },
            locator: ClosedDocumentReadLocator::Section(
                SectionId::parse(locator).expect("section identity"),
            ),
        }]),
        archived: DocumentSearchArchivedInput::Exclude,
        first_page_digest: first_page_digest.clone(),
    };
    let left_read = store
        .read_document_selection(&immutable_read(
            left_workspace,
            &left_search.matches[0].locator,
        ))
        .await
        .expect("left immutable read");
    let right_request = immutable_read(right_workspace.clone(), &right_search.matches[0].locator);
    let right_read = store
        .read_document_selection(&right_request)
        .await
        .expect("right immutable read");
    assert_ne!(
        left_read.read_basis_digest, right_read.read_basis_digest,
        "immutable read basis must bind workspace and stored revision identities"
    );

    let connection = store.database.connect().expect("corruption connection");
    connection
        .sql_execute_batch("DROP TRIGGER coordination_document_revisions_no_update;")
        .await
        .expect("disable revision immutability for corruption fixture");
    connection
        .sql_execute(
            "UPDATE coordination_document_revisions
             SET revision_number = 2
             WHERE workspace_id = ? AND revision_path = 'P02/I01/V01'",
            vec![Value::Text(right_workspace.to_string())],
        )
        .await
        .expect("release child document revision number");
    let changed = connection
        .sql_execute(
            "UPDATE coordination_document_revisions
             SET document_id = (
                 SELECT document.document_id
                 FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity
                   ON entity.workspace_id = document.workspace_id
                  AND entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ?
                   AND entity.canonical_path = 'P02/I01'
             )
             WHERE workspace_id = ? AND revision_path = 'P02/V01'",
            vec![
                Value::Text(right_workspace.to_string()),
                Value::Text(right_workspace.to_string()),
            ],
        )
        .await
        .expect("rebound immutable document source");
    assert_eq!(changed, 1);
    drop(connection);
    let state_before = store
        .planning_state_bytes()
        .await
        .expect("state before rejected immutable reads");
    let events_before = store.event_count().await.expect("event count before reads");

    assert!(matches!(
        store
            .search_document_page(&closed_revision_search(
                right_workspace.clone(),
                "P02/V01",
                "Objective",
                [DocumentSearchFieldInput::Heading],
            ))
            .await,
        Err(CoordinationStoreError::CorruptPlanningData(_))
    ));
    assert!(matches!(
        store.read_document_selection(&right_request).await,
        Err(CoordinationStoreError::CorruptPlanningData(_))
    ));
    assert_eq!(
        store.event_count().await.expect("event count after reads"),
        events_before
    );
    assert_eq!(
        store
            .planning_state_bytes()
            .await
            .expect("state after rejected immutable reads"),
        state_before,
        "rejected immutable lineage reads must be side-effect free"
    );
}

async fn verify_document_search_locators_copy_into_read() {
    let scenario = two_document_revisions().await;
    let request = closed_revision_search(
        scenario.workspace_id.clone(),
        "P02/V02",
        "needle",
        [
            DocumentSearchFieldInput::Heading,
            DocumentSearchFieldInput::Body,
        ],
    );
    let result = scenario
        .store
        .search_document_page(&request)
        .await
        .expect("closed revision search");
    assert_eq!(result.matches.len(), 1);
    let matched = &result.matches[0];
    assert_eq!(matched.source_token, "P02/V02");
    assert_eq!(matched.locator, scenario.project_section.to_string());
    assert!(super::concise_output::SourceToken::parse(&matched.source_token).is_ok());
    assert!(super::concise_output::LocatorToken::parse(&matched.locator).is_ok());
    assert_eq!(
        matched.source,
        DocumentSourceInput::Revision {
            revision_path: "P02/V02".into()
        }
    );
}

async fn verify_document_search_draft_continuation_stales_on_basis_change() {
    let scenario = two_document_revisions().await;
    let first = closed_draft_search(
        scenario.workspace_id.clone(),
        "P02",
        "needle",
        [
            DocumentSearchFieldInput::Heading,
            DocumentSearchFieldInput::Body,
        ],
    );
    let first_result = scenario
        .store
        .search_document_page(&first)
        .await
        .expect("first draft page");
    let after = first_result.matches[0].position();
    let workspace_sequence = scenario
        .store
        .core_workspace_cursor(&scenario.workspace_id)
        .await
        .expect("workspace sequence");
    scenario
        .store
        .execute(&edit_command(
            CommandId::generate(),
            &scenario.workspace_id,
            workspace_sequence,
            "P02",
            1,
            vec![DocumentEditOperation::Replace {
                section_id: scenario.project_section.clone(),
                content: SectionContent::new(
                    Title::normalize("Changed basis").expect("heading"),
                    Body::normalize("still searchable").expect("body"),
                    SectionKind::Objective,
                ),
            }],
        ))
        .await
        .expect("draft basis change");
    let mut continuation = first;
    continuation.continuation_basis_digest = Some(first_result.basis_digest);
    continuation.after = Some(after);
    assert!(matches!(
        scenario.store.search_document_page(&continuation).await,
        Err(CoordinationStoreError::SearchBasisStale)
    ));
}

async fn verify_document_search_orders_complete_union_before_page() {
    let (store, workspace_id) =
        store_with_imported_hierarchy(vec![("P02/I01", "Initiative")]).await;
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            1,
            "P02",
            0,
            vec![insert(
                SectionId::generate(),
                None,
                1,
                "Earlier document",
                "body needle match",
            )],
        ))
        .await
        .expect("body fixture");
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02/I01",
            0,
            vec![insert(
                SectionId::generate(),
                None,
                1,
                "needle",
                "later document",
            )],
        ))
        .await
        .expect("exact heading fixture");
    let result = store
        .search_document_page(&closed_draft_search(
            workspace_id,
            "P02",
            "needle",
            [
                DocumentSearchFieldInput::Heading,
                DocumentSearchFieldInput::Body,
            ],
        ))
        .await
        .expect("ranked complete union");
    assert_eq!(result.matches.len(), 2);
    assert_eq!(result.matches[0].rank, 1);
    assert!(matches!(
        &result.matches[0].source,
        DocumentSourceInput::Draft { path, .. } if path == "P02/I01"
    ));
    assert_eq!(result.matches[1].rank, 4);
}

async fn verify_document_search_empty_literal_result_is_a_useful_success() {
    let (store, workspace_id) = store_with_imported_hierarchy(Vec::new()).await;
    let result = store
        .search_document_page(&closed_draft_search(
            workspace_id,
            "P02",
            "absent literal",
            [
                DocumentSearchFieldInput::Title,
                DocumentSearchFieldInput::Body,
            ],
        ))
        .await
        .expect("empty search is successful");
    assert!(result.matches.is_empty());
}

mod search {
    #[tokio::test]
    async fn document_search_locators_copy_into_read() {
        super::verify_document_search_locators_copy_into_read().await;
    }

    #[tokio::test]
    async fn document_search_draft_continuation_stales_on_basis_change() {
        super::verify_document_search_draft_continuation_stales_on_basis_change().await;
    }

    #[tokio::test]
    async fn document_search_orders_complete_union_before_page() {
        super::verify_document_search_orders_complete_union_before_page().await;
    }

    #[tokio::test]
    async fn document_search_empty_literal_result_is_a_useful_success() {
        super::verify_document_search_empty_literal_result_is_a_useful_success().await;
    }
}

mod read {
    use super::*;

    fn first_page_digest() -> ContentDigest {
        ContentDigest::parse(super::super::sha256::digest_hex(
            b"document-read-test-request",
        ))
        .expect("digest")
    }

    fn section_request(
        workspace_id: WorkspaceId,
        source: ClosedDocumentReadSource,
        locator: &str,
    ) -> ClosedDocumentReadRequest {
        ClosedDocumentReadRequest {
            workspace_id,
            selection: ClosedDocumentReadSelection::Sections(vec![ClosedDocumentReadItem {
                source,
                locator: ClosedDocumentReadLocator::Section(
                    SectionId::parse(locator).expect("section identity"),
                ),
            }]),
            archived: DocumentSearchArchivedInput::Exclude,
            first_page_digest: first_page_digest(),
        }
    }

    #[tokio::test]
    async fn document_read_copied_selectors_reconstruct_exact_bodies() {
        let scenario = two_document_revisions().await;
        let search = scenario
            .store
            .search_document_page(&closed_revision_search(
                scenario.workspace_id.clone(),
                "P02/V02",
                "needle",
                [DocumentSearchFieldInput::Heading],
            ))
            .await
            .expect("copyable revision search");
        let matched = search.matches.first().expect("search match");
        let DocumentSourceInput::Revision { revision_path } = &matched.source else {
            panic!("immutable search source")
        };
        let read = scenario
            .store
            .read_document_selection(&section_request(
                scenario.workspace_id.clone(),
                ClosedDocumentReadSource::Revision {
                    revision_path: RevisionPath::parse(revision_path).expect("revision"),
                },
                &matched.locator,
            ))
            .await
            .expect("copied selector read");
        let ResolvedDocumentReadRow::Section { body, .. } = &read.rows[0] else {
            panic!("section body row")
        };
        assert_eq!(body, "Project body");
    }

    #[test]
    fn document_read_utf8_chunks_are_contiguous_and_bijective() {
        let source = super::super::concise_output::SourceToken::parse("P02/V02").expect("source");
        let locator = super::super::concise_output::LocatorToken::parse(
            "00000000-0000-7000-8000-000000000002",
        )
        .expect("section identity");
        let body = "aé😀z";
        let first =
            super::super::concise_output::BodyFrame::new(&source, &locator, "Heading", body, 0, 3)
                .expect("first UTF-8 chunk");
        let second = super::super::concise_output::BodyFrame::new(
            &source,
            &locator,
            "Heading",
            body,
            3,
            body.len(),
        )
        .expect("second UTF-8 chunk");
        assert!(first.as_str().contains(" 0..3/8 "));
        assert!(second.as_str().contains(" 3..8/8 "));
        assert!(
            super::super::concise_output::BodyFrame::new(
                &source,
                &locator,
                "Heading",
                body,
                2,
                body.len(),
            )
            .is_err()
        );
        assert_eq!(body[0..3].to_owned() + &body[3..], body);
    }

    #[test]
    fn document_read_frame_ignores_delimiter_looking_body() {
        let source = super::super::concise_output::SourceToken::parse("P02/V02").expect("source");
        let locator = super::super::concise_output::LocatorToken::parse(
            "00000000-0000-7000-8000-000000000002",
        )
        .expect("section identity");
        let body = "line\n@@ P99/V99 0..4/4 \"fake\"\ntrailing\n";
        let frame = super::super::concise_output::BodyFrame::new(
            &source,
            &locator,
            "Heading",
            body,
            0,
            body.len(),
        )
        .expect("counted frame");
        let header_end = frame.as_str().find('\n').expect("header LF");
        let body_start = header_end + 1;
        assert_eq!(&frame.as_str()[body_start..body_start + body.len()], body);
        assert_eq!(&frame.as_str()[body_start + body.len()..], "\n");

        let empty =
            super::super::concise_output::BodyFrame::new(&source, &locator, "Heading", "", 0, 0)
                .expect("empty complete body frame");
        assert_eq!(
            empty.as_str(),
            "@@ P02/V02 00000000-0000-7000-8000-000000000002 0..0/0 \"Heading\"\n\n"
        );
    }

    #[tokio::test]
    async fn document_read_mutable_guard_stales_while_revision_stays_stable() {
        let scenario = two_document_revisions().await;
        let draft_search = scenario
            .store
            .search_document_page(&closed_draft_search(
                scenario.workspace_id.clone(),
                "P02",
                "needle",
                [DocumentSearchFieldInput::Heading],
            ))
            .await
            .expect("draft search");
        let draft_match = draft_search.matches.first().expect("draft match");
        let DocumentSourceInput::Draft {
            path: draft_path,
            generation,
            basis_digest,
        } = &draft_match.source
        else {
            panic!("draft source")
        };
        let draft_request = section_request(
            scenario.workspace_id.clone(),
            ClosedDocumentReadSource::Draft {
                path: path(draft_path),
                generation: *generation,
                basis_digest: ContentDigest::parse(basis_digest.clone()).expect("basis"),
            },
            &draft_match.locator,
        );
        let revision_request = section_request(
            scenario.workspace_id.clone(),
            ClosedDocumentReadSource::Revision {
                revision_path: RevisionPath::parse("P02/V02").expect("revision"),
            },
            &scenario.project_section.to_string(),
        );
        let event_count = scenario.store.event_count().await.expect("event count");
        assert!(
            scenario
                .store
                .read_document_selection(&draft_request)
                .await
                .is_ok()
        );
        let immutable_before = scenario
            .store
            .read_document_selection(&revision_request)
            .await
            .expect("immutable before");
        assert_eq!(
            scenario
                .store
                .event_count()
                .await
                .expect("read event count"),
            event_count,
            "document reads write no event"
        );
        scenario
            .store
            .execute(&edit_command(
                CommandId::generate(),
                &scenario.workspace_id,
                event_count,
                "P02",
                1,
                vec![DocumentEditOperation::Replace {
                    section_id: scenario.project_section,
                    content: SectionContent::new(
                        Title::normalize("Changed").expect("heading"),
                        Body::normalize("Changed body").expect("body"),
                        SectionKind::Objective,
                    ),
                }],
            ))
            .await
            .expect("mutable change");
        assert!(matches!(
            scenario.store.read_document_selection(&draft_request).await,
            Err(CoordinationStoreError::DocumentReadBasisStale)
        ));
        assert_eq!(
            scenario
                .store
                .read_document_selection(&revision_request)
                .await
                .expect("immutable after"),
            immutable_before
        );
    }
}

#[tokio::test]
async fn search_treats_sql_metacharacters_as_literal_text() {
    let (store, workspace_id) = store_with_imported_hierarchy(Vec::new()).await;
    let percent = SectionId::generate();
    let underscore = SectionId::generate();
    let backslash = SectionId::generate();
    let mixed = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            1,
            "P02",
            0,
            vec![
                insert(
                    percent.clone(),
                    None,
                    1,
                    "Percent 100% ready",
                    "Percent body",
                ),
                insert(
                    underscore.clone(),
                    None,
                    2,
                    "Underscore marker",
                    "value_with_separator",
                ),
                insert(
                    backslash.clone(),
                    None,
                    3,
                    r"Backslash C:\work",
                    "Backslash body",
                ),
                insert(
                    mixed.clone(),
                    None,
                    4,
                    "Mixed marker",
                    r"Ship 50%_\DoNe safely",
                ),
                insert(
                    SectionId::generate(),
                    None,
                    5,
                    "Ordinary decoy",
                    "No search punctuation here",
                ),
            ],
        ))
        .await
        .expect("document edit");
    store
        .execute(&publish_revision(
            &workspace_id,
            2,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("document revision");

    for (query, expected_sections) in [
        ("%", vec![&percent, &mixed]),
        ("_", vec![&underscore, &mixed]),
        (r"\", vec![&backslash, &mixed]),
        (r"50%_\done", vec![&mixed]),
    ] {
        let result = store
            .search_documents(
                &DocumentSearchRequest::new(
                    workspace_id.clone(),
                    path("P02"),
                    query,
                    20,
                    128,
                    true,
                )
                .expect("search request"),
            )
            .await
            .expect("literal search");
        assert_eq!(
            result.matches().len(),
            expected_sections.len() * 2,
            "query {query:?}"
        );
        assert!(
            result
                .matches()
                .iter()
                .all(|matched| expected_sections.contains(&matched.section_id())),
            "query {query:?} returned an unrelated section: {:?}",
            result.matches()
        );
        let normalized_query = query.to_ascii_lowercase();
        assert!(
            result.matches().iter().all(|matched| matched
                .excerpt()
                .to_ascii_lowercase()
                .contains(&normalized_query)),
            "query {query:?} selected an excerpt without the literal: {:?}",
            result.matches()
        );
    }
}

#[tokio::test]
async fn search_ascii_case_and_non_ascii_exactness_match_selection_and_excerpt() {
    let (store, workspace_id) = store_with_imported_hierarchy(Vec::new()).await;
    let ascii_heading = SectionId::generate();
    let upper_non_ascii = SectionId::generate();
    let lower_non_ascii = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            1,
            "P02",
            0,
            vec![
                insert(
                    ascii_heading.clone(),
                    None,
                    1,
                    "MiXeD Heading",
                    "Ordinary body",
                ),
                insert(
                    upper_non_ascii.clone(),
                    None,
                    2,
                    "Unicode exact source",
                    "prefix AsCiI needle É suffix",
                ),
                insert(
                    lower_non_ascii.clone(),
                    None,
                    3,
                    "Unicode fold decoy",
                    "prefix AsCiI needle é suffix",
                ),
            ],
        ))
        .await
        .expect("document edit");
    store
        .execute(&publish_revision(
            &workspace_id,
            2,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("document revision");

    for (query, expected_section, expected_excerpt) in [
        ("mixed heading", &ascii_heading, "MiXeD Heading"),
        (
            "ascii NEEDLE É",
            &upper_non_ascii,
            "prefix AsCiI needle É suffix",
        ),
        (
            "ascii needle é",
            &lower_non_ascii,
            "prefix AsCiI needle é suffix",
        ),
    ] {
        let result = store
            .search_documents(
                &DocumentSearchRequest::new(
                    workspace_id.clone(),
                    path("P02"),
                    query,
                    20,
                    128,
                    true,
                )
                .expect("search request"),
            )
            .await
            .expect("case-sensitive search");
        assert_eq!(result.matches().len(), 2, "query {query:?}");
        assert!(
            result
                .matches()
                .iter()
                .all(|matched| matched.section_id() == expected_section),
            "query {query:?} returned the wrong case variant: {:?}",
            result.matches()
        );
        assert!(
            result
                .matches()
                .iter()
                .all(|matched| matched.excerpt() == expected_excerpt),
            "query {query:?} selected the wrong excerpt source: {:?}",
            result.matches()
        );
    }
}

#[tokio::test]
async fn bounded_search_sorts_three_digit_paths_before_pagination() {
    let insertion_order = [101_u32, 98, 100, 99];
    let (store, workspace_id) =
        store_with_contiguous_imported_initiatives(101, &insertion_order).await;
    for (sequence, code) in insertion_order.into_iter().enumerate() {
        let entity = format!("P02/I{code:02}");
        store
            .execute(&edit_command(
                CommandId::generate(),
                &workspace_id,
                u64::try_from(sequence + 1).expect("small fixture sequence"),
                &entity,
                0,
                vec![insert(
                    SectionId::generate(),
                    None,
                    1,
                    &format!("Needle initiative {code}"),
                    "Body",
                )],
            ))
            .await
            .expect("initiative edit");
    }

    let result = store
        .search_documents(
            &DocumentSearchRequest::new(workspace_id, path("P02"), "needle", 2, 32, false)
                .expect("bounded search"),
        )
        .await
        .expect("search result");
    let paths = result
        .matches()
        .iter()
        .map(|matched| matched.entity_path().to_string())
        .collect::<Vec<_>>();
    assert_eq!(paths, ["P02/I98", "P02/I99"]);
    assert!(result.truncated());
}

#[tokio::test]
async fn search_candidate_count_and_identity_bytes_fail_before_materialization() {
    let (count_store, count_workspace_id) = store_with_imported_hierarchy(Vec::new()).await;
    insert_draft_search_candidates(&count_store, &count_workspace_id, 4_097).await;
    let count_error = count_store
        .search_documents(
            &DocumentSearchRequest::new(count_workspace_id, path("P02"), "needle", 1, 32, false)
                .expect("count-bounded search"),
        )
        .await
        .expect_err("first candidate beyond the count budget must fail");
    assert!(matches!(
        count_error,
        CoordinationStoreError::SearchCandidateLimitExceeded
    ));

    let (identity_store, identity_workspace_id) = store_with_imported_hierarchy(Vec::new()).await;
    insert_long_identity_revision_candidates(&identity_store, &identity_workspace_id, 4_096).await;
    let identity_error = identity_store
        .search_documents(
            &DocumentSearchRequest::new(identity_workspace_id, path("P02"), "needle", 1, 32, true)
                .expect("identity-bounded search"),
        )
        .await
        .expect_err("first identity byte beyond the budget must fail");
    assert!(matches!(
        identity_error,
        CoordinationStoreError::SearchCandidateByteLimitExceeded
    ));
}

#[tokio::test]
async fn search_payload_budget_excludes_first_omitted_candidate() {
    let (store, workspace_id) =
        store_with_imported_hierarchy(vec![("P02/I01", "Initiative")]).await;
    let included = SectionId::generate();
    let omitted = SectionId::generate();
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            1,
            "P02",
            0,
            vec![insert(
                included.clone(),
                None,
                1,
                "Included candidate",
                "Small needle body",
            )],
        ))
        .await
        .expect("included fixture edit");
    let oversized_body = format!("needle{}", "x".repeat(1024 * 1024 - "needle".len()));
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            2,
            "P02/I01",
            0,
            vec![insert(
                omitted.clone(),
                None,
                1,
                "Omitted candidate",
                &oversized_body,
            )],
        ))
        .await
        .expect("omitted fixture edit");
    store
        .database
        .connect()
        .expect("fixture connection")
        .sql_execute(
            "UPDATE coordination_document_sections
             SET heading = char(1)
             WHERE workspace_id = ? AND section_id = ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(omitted.to_string()),
            ],
        )
        .await
        .expect("poison omitted text materialization");

    let result = store
        .search_documents(
            &DocumentSearchRequest::new(workspace_id, path("P02"), "needle", 1, 32, false)
                .expect("payload-bounded search"),
        )
        .await
        .expect("omitted payload does not reject the requested page");

    assert_eq!(result.matches().len(), 1);
    assert_eq!(result.matches()[0].section_id(), &included);
    assert!(result.truncated());
}

#[tokio::test]
async fn search_payload_bytes_fail_before_text_materialization() {
    let (store, workspace_id) = store_with_imported_hierarchy(Vec::new()).await;
    let oversized_body = format!("needle{}", "x".repeat(1024 * 1024 - "needle".len()));
    store
        .execute(&edit_command(
            CommandId::generate(),
            &workspace_id,
            1,
            "P02",
            0,
            vec![insert(
                SectionId::generate(),
                None,
                1,
                "Payload candidate",
                &oversized_body,
            )],
        ))
        .await
        .expect("oversized fixture edit");
    store
        .database
        .connect()
        .expect("fixture connection")
        .sql_execute(
            "UPDATE coordination_document_sections
             SET heading = char(1)
             WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await
        .expect("poison payload text materialization");

    let error = store
        .search_documents(
            &DocumentSearchRequest::new(workspace_id, path("P02"), "needle", 1, 32, false)
                .expect("payload-bounded search"),
        )
        .await
        .expect_err("first payload byte beyond the budget must fail");
    assert!(matches!(
        error,
        CoordinationStoreError::SearchPayloadByteLimitExceeded
    ));
}

#[tokio::test]
async fn search_orders_the_complete_union_before_truncating_independent_of_insertion_order() {
    let left = bounded_search_page(&[100, 99]).await;
    let right = bounded_search_page(&[99, 100]).await;
    let expected = vec![
        ("P02".to_owned(), None),
        ("P02".to_owned(), Some("P02/V02".to_owned())),
        ("P02/I99".to_owned(), None),
        ("P02/I99".to_owned(), Some("P02/I99/V02".to_owned())),
    ];
    assert_eq!(left.0, expected);
    assert_eq!(right.0, expected);
    assert_eq!(left, right);
    assert!(left.1);
}

#[tokio::test]
async fn unpublished_revision_preserves_findings_on_the_accepted_snapshot() {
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
                5,
                path("P02"),
                vec![
                    RevisionPath::parse("P02/V02").expect("project revision"),
                    RevisionPath::parse("P02/I01/V02").expect("initiative revision"),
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
        6,
        snapshot.snapshot_id().clone(),
        RevisionPath::parse("P02/V02").expect("revision"),
        SectionId::generate(),
        FindingSeverity::Medium,
        Title::normalize("Mismatched").expect("summary"),
        Body::normalize("Detail").expect("detail"),
    ));
    assert!(matches!(
        store.execute(&mismatched).await,
        Err(CoordinationStoreError::FindingTargetMismatch)
    ));
    for (sequence, revision, section) in [
        (6, "P02/V02", project_section.clone()),
        (7, "P02/I01/V02", initiative_section.clone()),
    ] {
        record_finding(
            &store,
            &workspace_id,
            snapshot.snapshot_id(),
            if sequence == 6 {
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
            8,
            "P02",
            1,
            CommandId::generate(),
        ))
        .await
        .expect("project V03");

    assert!(
        store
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
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    section_id: SectionId,
) {
    let request = SectionReadRequest::new(
        workspace_id.clone(),
        SectionDocumentSelector::Revision(RevisionPath::parse("P02/V02").expect("V02")),
        section_id,
        32,
    )
    .expect("revision section request");
    assert!(store.read_section(&request).await.is_ok());
}

async fn record_finding(
    store: &CoordinationStore,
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
    store: CoordinationStore,
    workspace_id: WorkspaceId,
    project_section: SectionId,
    initiative_section: SectionId,
}

async fn two_document_revisions() -> TwoDocumentScenario {
    let (store, workspace_id) =
        store_with_imported_hierarchy(vec![("P02/I01", "Initiative")]).await;
    let project_section = SectionId::generate();
    let initiative_section = SectionId::generate();
    for (sequence, entity, section, heading, body) in [
        (
            1,
            "P02",
            project_section.clone(),
            "Needle project",
            "Project body",
        ),
        (
            2,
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
                vec![insert(section, None, 2, heading, body)],
            ))
            .await
            .expect("document edit");
    }
    for (sequence, entity) in [(3, "P02"), (4, "P02/I01")] {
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
    let (store, workspace_id) =
        store_with_contiguous_imported_initiatives(100, insertion_order).await;
    let mut sequence = 1;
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
                2,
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
            .execute(&edit_command(
                CommandId::generate(),
                &workspace_id,
                sequence,
                &entity,
                0,
                vec![insert(
                    SectionId::generate(),
                    None,
                    2,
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
    store: &CoordinationStore,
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

async fn insert_draft_search_candidates(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    count: i64,
) {
    let connection = store.database.connect().expect("fixture connection");
    connection
        .sql_execute(
            "WITH digits(n) AS (
                 VALUES (0), (1), (2), (3), (4), (5), (6), (7),
                        (8), (9), (10), (11), (12), (13), (14), (15)
             ),
             numbers(n) AS (
                 SELECT (((a.n * 16 + b.n) * 16 + c.n) * 16 + d.n) + 1
                 FROM digits a
                 CROSS JOIN digits b
                 CROSS JOIN digits c
                 CROSS JOIN digits d
             )
             INSERT INTO coordination_document_sections (
                 section_id, workspace_id, document_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived, last_sequence
             )
             SELECT printf('00000000-0000-7000-8000-%012x', numbers.n),
                    ?, document.document_id, NULL, numbers.n,
                    char(1), 'needle', 'objective', 0, 0
             FROM numbers
             CROSS JOIN coordination_document_projection document
             JOIN coordination_entity_projection entity
               ON entity.entity_id = document.entity_id
             WHERE entity.workspace_id = ?
               AND entity.canonical_path = 'P02'
               AND numbers.n <= ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Integer(count),
            ],
        )
        .await
        .expect("candidate-count fixture");
}

async fn insert_long_identity_revision_candidates(
    store: &CoordinationStore,
    workspace_id: &WorkspaceId,
    count: i64,
) {
    let connection = store.database.connect().expect("fixture connection");
    let parameters = || vec![Value::Text(workspace_id.to_string()), Value::Integer(count)];
    connection
        .sql_execute(
            "WITH digits(n) AS (
                 VALUES (0), (1), (2), (3), (4), (5), (6), (7),
                        (8), (9), (10), (11), (12), (13), (14), (15)
             ),
             numbers(n) AS (
                 SELECT (((a.n * 16 + b.n) * 16 + c.n) * 16 + d.n) + 1
                 FROM digits a
                 CROSS JOIN digits b
                 CROSS JOIN digits c
                 CROSS JOIN digits d
             )
             INSERT INTO coordination_document_revisions (
                 revision_id, workspace_id, document_id, revision_number,
                 revision_path, entity_path, title, content_digest, published_sequence
             )
             SELECT printf('00000000-0000-7000-8000-%012x', numbers.n),
                    ?, '00000000-0000-7000-8000-ffffffffffff', numbers.n,
                    'P02/I4294967295/S4294967295/C4294967295/T4294967295/V'
                        || printf('%02d', numbers.n),
                    'P02/I4294967295/S4294967295/C4294967295/T4294967295',
                    'Identity candidate', 'fixture', numbers.n
             FROM numbers
             WHERE numbers.n <= ?",
            parameters(),
        )
        .await
        .expect("revision identity fixture");
    connection
        .sql_execute(
            "WITH digits(n) AS (
                 VALUES (0), (1), (2), (3), (4), (5), (6), (7),
                        (8), (9), (10), (11), (12), (13), (14), (15)
             ),
             numbers(n) AS (
                 SELECT (((a.n * 16 + b.n) * 16 + c.n) * 16 + d.n) + 1
                 FROM digits a
                 CROSS JOIN digits b
                 CROSS JOIN digits c
                 CROSS JOIN digits d
             )
             INSERT INTO coordination_revision_sections (
                 revision_id, section_id, parent_section_id, ordinal,
                 heading, body, section_kind, archived
             )
             SELECT printf('00000000-0000-7000-8000-%012x', numbers.n),
                    printf('00000000-0000-7000-9000-%012x', numbers.n),
                    NULL, 1, char(1), 'needle', 'objective', 0
             FROM numbers
             WHERE numbers.n <= ?",
            vec![Value::Integer(count)],
        )
        .await
        .expect("revision-section identity fixture");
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

fn closed_draft_search<const N: usize>(
    workspace_id: WorkspaceId,
    scope: &str,
    query: &str,
    fields: [DocumentSearchFieldInput; N],
) -> ClosedDocumentSearchRequest {
    let scope = path(scope);
    ClosedDocumentSearchRequest {
        workspace_id,
        basis: ClosedDocumentSearchBasis::Drafts {
            scope: scope.clone(),
        },
        scope,
        query: query.into(),
        fields: fields.into_iter().collect(),
        section_kinds: None,
        archived: DocumentSearchArchivedInput::Exclude,
        continuation_basis_digest: None,
        after: None,
    }
}

fn closed_revision_search<const N: usize>(
    workspace_id: WorkspaceId,
    revision: &str,
    query: &str,
    fields: [DocumentSearchFieldInput; N],
) -> ClosedDocumentSearchRequest {
    let revision = RevisionPath::parse(revision).expect("revision path");
    ClosedDocumentSearchRequest {
        workspace_id,
        basis: ClosedDocumentSearchBasis::ExplicitRevisions {
            revision_paths: vec![revision.clone()],
        },
        scope: revision.document().clone(),
        query: query.into(),
        fields: fields.into_iter().collect(),
        section_kinds: None,
        archived: DocumentSearchArchivedInput::Exclude,
        continuation_basis_digest: None,
        after: None,
    }
}

async fn store_with_project() -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let workspace_id = canonical_projects(
        &store,
        "/workspace/project",
        &["Reserved project", "Coordination plane"],
    )
    .await;
    (store, workspace_id)
}

async fn store_with_imported_hierarchy(
    children: Vec<(&str, &str)>,
) -> (CoordinationStore, WorkspaceId) {
    let store = CoordinationStore::open_memory_isolated()
        .await
        .expect("store");
    let mut entries = vec![import_entry("P02", "Coordination Plane")];
    entries.extend(
        children
            .into_iter()
            .map(|(path, title)| import_entry(path, title)),
    );
    let workspace_id = store
        .import_test_packet(
            strict_packet("P02", entries, vec![("P01", "archived")]),
            CanonicalRepositoryRoot::normalize("/workspace/imported-project").expect("repository"),
        )
        .await
        .expect("historical hierarchy import");
    (store, workspace_id)
}

async fn store_with_contiguous_imported_initiatives(
    max_code: u32,
    leading_codes: &[u32],
) -> (CoordinationStore, WorkspaceId) {
    let mut codes = Vec::with_capacity(usize::try_from(max_code).expect("fixture code bound"));
    for code in leading_codes {
        assert!(
            (1..=max_code).contains(code) && !codes.contains(code),
            "leading initiative codes must be unique members of the imported prefix"
        );
        codes.push(*code);
    }
    codes.extend((1..=max_code).filter(|code| !leading_codes.contains(code)));
    let initiatives = codes
        .into_iter()
        .map(|code| (format!("P02/I{code:02}"), format!("Initiative {code:02}")))
        .collect::<Vec<_>>();
    store_with_imported_hierarchy(
        initiatives
            .iter()
            .map(|(path, title)| (path.as_str(), title.as_str()))
            .collect(),
    )
    .await
}
