use crate::coordination::{
    bootstrap::BootstrapPacket,
    document::{
        DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument,
        NormalizedPublishRevision, NormalizedPublishSnapshot, SectionContent, SectionKind,
        SectionPlacement,
    },
    domain::{
        Body, CanonicalRepositoryRoot, CommandId, NormalizedCommand, SectionId, Title, WorkspaceId,
    },
    parent_reauthoring_storage,
    parent_reauthoring_tests::{
        checkout_reauthoring_author, create_with_authorization,
        opening::{command, complete_project, completed_fixture},
        resolve_reauthoring_create_authorization,
    },
    path::{HierarchyPath, RevisionPath},
    role_tests::{PolicyRepository, lifecycle_store_isolated},
    store::CoordinationStore,
    transaction_boundary::{
        InterruptionPoint, MutationClassification, StoreSql as _, with_interruption,
    },
};

#[derive(Debug, PartialEq, Eq)]
struct CandidateRejectionState {
    snapshot: Vec<u8>,
    snapshot_document_revision_rows: Vec<u8>,
    session_projection: Vec<u8>,
    lifecycle_status: Vec<u8>,
    parent_status: Vec<u8>,
    action: Vec<u8>,
    role_projection: Vec<u8>,
    assignment_projection: Vec<u8>,
    issue_projection: Vec<u8>,
    core_cursor: u64,
    allocation_cursor: u64,
    event_count: u64,
}

impl CandidateRejectionState {
    async fn capture(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
        project: &HierarchyPath,
        parent: &HierarchyPath,
    ) -> Self {
        Self {
            snapshot: store.snapshot().await.unwrap().canonical_bytes().unwrap(),
            snapshot_document_revision_rows: snapshot_document_revision_rows(store).await,
            session_projection: parent_reauthoring_storage::projection_bytes_from_database(
                &store.database,
            )
            .await
            .unwrap(),
            lifecycle_status: serde_json::to_vec(
                &store.lifecycle_status(workspace, project).await.unwrap(),
            )
            .unwrap(),
            parent_status: serde_json::to_vec(
                &store.lifecycle_status(workspace, parent).await.unwrap(),
            )
            .unwrap(),
            action: serde_json::to_vec(&store.next_action(workspace, project).await.unwrap())
                .unwrap(),
            role_projection: store.role_projection_bytes().await.unwrap(),
            assignment_projection: store.assignment_projection_bytes().await.unwrap(),
            issue_projection: store.issue_projection_bytes().await.unwrap(),
            core_cursor: store.core_workspace_cursor(workspace).await.unwrap(),
            allocation_cursor: store.workspace_cursor(workspace).await.unwrap(),
            event_count: store.event_count().await.unwrap(),
        }
    }
}

async fn snapshot_document_revision_rows(store: &CoordinationStore) -> Vec<u8> {
    let connection = store.database.connect().unwrap();
    let mut projections = Vec::new();
    for query in [
        "SELECT * FROM coordination_planning_snapshots ORDER BY snapshot_id",
        "SELECT * FROM coordination_snapshot_revisions ORDER BY snapshot_id, entity_path",
        "SELECT * FROM coordination_document_projection ORDER BY document_id",
        "SELECT * FROM coordination_document_sections ORDER BY document_id, parent_section_id, ordinal",
        "SELECT * FROM coordination_document_revisions ORDER BY workspace_id, revision_path",
        "SELECT * FROM coordination_revision_sections ORDER BY revision_id, parent_section_id, ordinal",
        "SELECT * FROM coordination_project_planning_projection ORDER BY workspace_id, project_path",
        "SELECT * FROM coordination_lifecycle_decisions ORDER BY recorded_sequence, decision_id",
        "SELECT * FROM coordination_action_projection ORDER BY action_id",
        "SELECT * FROM coordination_workspace_cursor ORDER BY workspace_id",
        "SELECT * FROM coordination_projection_metadata ORDER BY workspace_id",
        "SELECT * FROM coordination_role_projection_metadata ORDER BY workspace_id",
    ] {
        let mut rows = connection
            .sql_query(query, Vec::<turso::Value>::new())
            .await
            .unwrap();
        let mut projection = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            let mut values = Vec::with_capacity(row.column_count());
            for column in 0..row.column_count() {
                values.push(sql_value_json(row.get_value(column).unwrap()));
            }
            projection.push(values);
        }
        projections.push(projection);
    }
    serde_json::to_vec(&projections).unwrap()
}

fn sql_value_json(value: turso::Value) -> serde_json::Value {
    match value {
        turso::Value::Null => serde_json::Value::Null,
        turso::Value::Integer(value) => value.into(),
        turso::Value::Real(value) => serde_json::Number::from_f64(value)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        turso::Value::Text(value) => value.into(),
        turso::Value::Blob(value) => value.into_iter().map(serde_json::Value::from).collect(),
    }
}

pub(super) async fn edit_and_publish(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &HierarchyPath,
    ordinal: u32,
) -> RevisionPath {
    let cursor = store.core_workspace_cursor(workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::EditDocument(
            NormalizedEditDocument::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                path.clone(),
                DocumentEditBatch::new(
                    0,
                    vec![DocumentEditOperation::Insert {
                        section_id: SectionId::generate(),
                        placement: SectionPlacement::root(ordinal).unwrap(),
                        content: SectionContent::new(
                            Title::normalize("Additive work").unwrap(),
                            Body::normalize("Complete the additive branch.").unwrap(),
                            SectionKind::Objective,
                        ),
                    }],
                )
                .unwrap(),
            ),
        ))
        .await
        .unwrap();
    let cursor = store.core_workspace_cursor(workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                path.clone(),
                1,
            ),
        ))
        .await
        .unwrap();
    let revision = if ordinal == 1 { "V01" } else { "V02" };
    RevisionPath::parse(&format!("{path}/{revision}")).unwrap()
}

pub(super) async fn edit_and_publish_again(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    path: &HierarchyPath,
) -> RevisionPath {
    let cursor = store.core_workspace_cursor(workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::EditDocument(
            NormalizedEditDocument::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                path.clone(),
                DocumentEditBatch::new(
                    1,
                    vec![DocumentEditOperation::Insert {
                        section_id: SectionId::generate(),
                        placement: SectionPlacement::root(3).unwrap(),
                        content: SectionContent::new(
                            Title::normalize("Corrected additive work").unwrap(),
                            Body::normalize("Address the retained review evidence.").unwrap(),
                            SectionKind::Objective,
                        ),
                    }],
                )
                .unwrap(),
            ),
        ))
        .await
        .unwrap();
    let cursor = store.core_workspace_cursor(workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                path.clone(),
                2,
            ),
        ))
        .await
        .unwrap();
    RevisionPath::parse(&format!("{path}/V03")).unwrap()
}

pub(super) async fn add_task(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    repository: &PolicyRepository,
    author: &crate::coordination::lifecycle::ActionRecord,
    context: &crate::coordination::domain::ContextDigest,
    parent: &HierarchyPath,
) -> HierarchyPath {
    let authorization = resolve_reauthoring_create_authorization(
        store, workspace, repository, author, context, parent,
    )
    .await
    .unwrap();
    let result = create_with_authorization(
        store,
        repository,
        parent.clone(),
        "Additive task",
        authorization,
    )
    .await
    .unwrap();
    HierarchyPath::parse(&result.path).unwrap()
}

async fn publish_complete_suffix(parent_text: &str, direct_branches: usize) {
    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse(parent_text).unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        parent_text,
        0,
        "publish complete suffix",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    let (author, context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let mut revisions = Vec::new();
    for _ in 0..direct_branches {
        let mut cursor = parent.clone();
        loop {
            cursor = add_task(&store, &workspace, &repository, &author, &context, &cursor).await;
            revisions.push(edit_and_publish(&store, &workspace, &cursor, 1).await);
            if cursor.kind() == crate::coordination::path::EntityKind::Task {
                break;
            }
        }
    }
    revisions.push(edit_and_publish(&store, &workspace, &parent, 2).await);
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project,
        base_revisions_with(&revisions),
    )
    .unwrap();
    store.publish_planning_snapshot(candidate).await.unwrap();
}

pub(super) fn base_revisions_with(replacements: &[RevisionPath]) -> Vec<RevisionPath> {
    let mut revisions = [
        "P02/V01",
        "P02/I01/V01",
        "P02/I01/S01/V01",
        "P02/I01/S01/C01/V01",
        "P02/I01/S01/C01/T01/V01",
    ]
    .into_iter()
    .map(|path| RevisionPath::parse(path).unwrap())
    .collect::<Vec<_>>();
    for replacement in replacements {
        revisions.retain(|revision| revision.document() != replacement.document());
        revisions.push(replacement.clone());
    }
    revisions
}

pub(super) async fn completed_fixture_with_sibling_cycle() -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let (store, workspace, project, repository) = sibling_cycle_fixture().await;
    complete_project(&store, &workspace, &project, &repository).await;
    (store, workspace, project, repository)
}

pub(super) async fn sibling_cycle_fixture() -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
) {
    let (_fixture_store, _fixture_workspace, _fixture_project, repository) =
        completed_fixture().await;
    let store = CoordinationStore::open_memory_isolated().await.unwrap();
    let canonical_repository = repository.path().join(".git").canonicalize().unwrap();
    let canonical_repository =
        CanonicalRepositoryRoot::normalize(canonical_repository.to_string_lossy()).unwrap();
    let entries = [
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
            "cycles/P02-I01-S01-C01-replacement.md",
            "P02/I01/S01/C01",
            "Replacement",
        ),
        (
            "tasks/P02-I01-S01-C01-T01-role-operations.md",
            "P02/I01/S01/C01/T01",
            "Role Operations",
        ),
        (
            "cycles/P02-I01-S01-C02-sibling.md",
            "P02/I01/S01/C02",
            "Sibling",
        ),
        (
            "tasks/P02-I01-S01-C02-T01-sibling.md",
            "P02/I01/S01/C02/T01",
            "Sibling",
        ),
    ]
    .into_iter()
    .map(|(relative, path, title)| {
        (
            relative.to_owned(),
            format!("# {path} {title}\n\n## 01. Objective\n\nComplete {path}.\n").into_bytes(),
        )
    })
    .collect();
    let packet = BootstrapPacket::from_entries(
        "P02-coordination-plane".into(),
        HierarchyPath::parse("P02").unwrap(),
        entries,
    )
    .unwrap();
    let workspace = store
        .import_test_packet(packet, canonical_repository)
        .await
        .unwrap();
    let project = HierarchyPath::parse("P02").unwrap();
    store
        .start_project_lifecycle(&workspace, &project)
        .await
        .unwrap();
    (store, workspace, project, repository)
}

async fn sequence_dependency_candidate(
    forbidden_existing_target: bool,
) -> Result<(), crate::coordination::lifecycle::LifecycleError> {
    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "add dependency-bearing cycle",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    let (author, context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let cycle = add_task(&store, &workspace, &repository, &author, &context, &parent).await;
    let task = add_task(&store, &workspace, &repository, &author, &context, &cycle).await;
    let cycle_revision = edit_and_publish(&store, &workspace, &cycle, 1).await;
    let task_revision = edit_and_publish(&store, &workspace, &task, 1).await;
    let old_task = HierarchyPath::parse("P02/I01/S01/C01/T01").unwrap();
    let dependency = if forbidden_existing_target {
        format!("{task} -> {old_task}")
    } else {
        format!("{old_task} -> {task}")
    };
    let cursor = store.core_workspace_cursor(&workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::EditDocument(
            NormalizedEditDocument::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                parent.clone(),
                DocumentEditBatch::new(
                    0,
                    vec![DocumentEditOperation::Insert {
                        section_id: SectionId::generate(),
                        placement: SectionPlacement::root(2).unwrap(),
                        content: SectionContent::new(
                            Title::normalize("Dependencies").unwrap(),
                            Body::normalize(dependency).unwrap(),
                            SectionKind::Dependency,
                        ),
                    }],
                )
                .unwrap(),
            ),
        ))
        .await
        .unwrap();
    let cursor = store.core_workspace_cursor(&workspace).await.unwrap();
    store
        .execute(&NormalizedCommand::PublishRevision(
            NormalizedPublishRevision::new(
                CommandId::generate(),
                workspace.clone(),
                cursor,
                parent.clone(),
                1,
            ),
        ))
        .await
        .unwrap();
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project,
        base_revisions_with(&[
            RevisionPath::parse("P02/I01/S01/V02").unwrap(),
            cycle_revision,
            task_revision,
        ]),
    )
    .unwrap();
    store.publish_planning_snapshot(candidate).await.map(|_| ())
}

#[tokio::test]
async fn candidate_requires_direct_child_and_task_complete_session_branches() {
    {
        let (store, workspace, project, repository) = completed_fixture().await;
        let parent = HierarchyPath::parse("P02/I01/S01").unwrap();
        let open = command(
            &store,
            workspace.clone(),
            &repository,
            &parent.to_string(),
            0,
            "reject an incomplete cycle branch",
        )
        .await;
        store.open_parent_reauthoring(open).await.unwrap();
        let (author, context) =
            checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
        let cycle = add_task(&store, &workspace, &repository, &author, &context, &parent).await;
        let cycle_revision = edit_and_publish(&store, &workspace, &cycle, 1).await;
        let parent_revision = edit_and_publish(&store, &workspace, &parent, 2).await;
        let incomplete = NormalizedPublishSnapshot::new(
            CommandId::generate(),
            workspace.clone(),
            store.core_workspace_cursor(&workspace).await.unwrap(),
            project.clone(),
            base_revisions_with(&[parent_revision, cycle_revision]),
        )
        .unwrap();
        let before = CandidateRejectionState::capture(&store, &workspace, &project, &parent).await;

        assert!(matches!(
            store.publish_planning_snapshot(incomplete).await,
            Err(
                crate::coordination::lifecycle::LifecycleError::InvalidParentReauthoringCandidate(
                    _
                )
            )
        ));
        assert_eq!(
            CandidateRejectionState::capture(&store, &workspace, &project, &parent).await,
            before,
            "an incomplete session-created cycle branch must have no effect"
        );
    }

    let (store, workspace, project, repository) = completed_fixture().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "add one task",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    let (author, context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let before_invalid = store.event_count().await.unwrap();
    let invalid = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        base_revisions_with(&[]),
    )
    .unwrap();
    assert!(matches!(
        store.publish_planning_snapshot(invalid).await,
        Err(crate::coordination::lifecycle::LifecycleError::InvalidParentReauthoringCandidate(_))
    ));
    assert_eq!(store.event_count().await.unwrap(), before_invalid);
    let task = add_task(&store, &workspace, &repository, &author, &context, &parent).await;
    let task_revision = edit_and_publish(&store, &workspace, &task, 1).await;
    let parent_revision = edit_and_publish(&store, &workspace, &parent, 2).await;
    let cursor = store.core_workspace_cursor(&workspace).await.unwrap();
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        cursor,
        project,
        base_revisions_with(&[parent_revision, task_revision]),
    )
    .unwrap();

    let issues_before = store.issue_projection_bytes().await.unwrap();
    let result = store.publish_planning_snapshot(candidate).await;
    assert!(
        result.is_ok(),
        "complete cycle suffix candidate must publish: {result:?}"
    );
    assert_eq!(store.issue_projection_bytes().await.unwrap(), issues_before);
    let status = store.lifecycle_status(&workspace, &parent).await.unwrap();
    let scope = status.scope.unwrap();
    assert_eq!(
        scope.lifecycle_stage,
        crate::coordination::role::LifecycleStageInput::Reauthoring
    );
    assert!(scope.planning.candidate.is_some());
    let still_author = store.next_action(&workspace, &parent).await.unwrap();
    assert_eq!(still_author.action_id, author.action_id);
    assert_eq!(
        still_author.stage,
        crate::coordination::domain::LifecycleStage::Reauthoring
    );

    publish_complete_suffix("P02", 1).await;
    publish_complete_suffix("P02/I01", 1).await;
    publish_complete_suffix("P02/I01/S01", 1).await;
    publish_complete_suffix("P02/I01/S01/C01", 2).await;
}

async fn assert_preexisting_document_and_revision_mutations_rejected(
    store: &CoordinationStore,
    workspace: &WorkspaceId,
    project: &HierarchyPath,
    parent: &HierarchyPath,
    forbidden: &HierarchyPath,
) {
    let before = CandidateRejectionState::capture(store, workspace, project, parent).await;
    let edit = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(workspace).await.unwrap(),
        forbidden.clone(),
        DocumentEditBatch::new(
            0,
            vec![DocumentEditOperation::Insert {
                section_id: SectionId::generate(),
                placement: SectionPlacement::root(2).unwrap(),
                content: SectionContent::new(
                    Title::normalize("Forbidden rewrite").unwrap(),
                    Body::normalize("Do not mutate an out-of-scope accepted document.").unwrap(),
                    SectionKind::Objective,
                ),
            }],
        )
        .unwrap(),
    ));
    assert!(matches!(
        store.execute(&edit).await,
        Err(crate::coordination::store::CoordinationStoreError::ReauthoringDocumentDenied(path))
            if path == *forbidden
    ));
    assert_eq!(
        CandidateRejectionState::capture(store, workspace, project, parent).await,
        before,
        "an out-of-scope document edit must have no effect for {forbidden}"
    );

    let publish = NormalizedCommand::PublishRevision(NormalizedPublishRevision::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(workspace).await.unwrap(),
        forbidden.clone(),
        0,
    ));
    assert!(matches!(
        store.execute(&publish).await,
        Err(crate::coordination::store::CoordinationStoreError::ReauthoringDocumentDenied(path))
            if path == *forbidden
    ));
    assert_eq!(
        CandidateRejectionState::capture(store, workspace, project, parent).await,
        before,
        "an out-of-scope revision publication must have no effect for {forbidden}"
    );
}

#[tokio::test]
async fn candidate_rejects_preexisting_descendant_sibling_ancestor_and_dependency_mutation() {
    let (store, workspace, project, repository) = completed_fixture_with_sibling_cycle().await;
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "keep existing descendants immutable",
    )
    .await;
    store.open_parent_reauthoring(open).await.unwrap();
    let (_author, _context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    for forbidden in [
        HierarchyPath::parse("P02/I01/S01/C01/T01").unwrap(),
        HierarchyPath::parse("P02/I01/S01").unwrap(),
        HierarchyPath::parse("P02/I01/S01/C02").unwrap(),
    ] {
        assert_preexisting_document_and_revision_mutations_rejected(
            &store, &workspace, &project, &parent, &forbidden,
        )
        .await;
    }

    assert!(matches!(
        sequence_dependency_candidate(true).await,
        Err(crate::coordination::lifecycle::LifecycleError::InvalidParentReauthoringCandidate(_))
    ));
    sequence_dependency_candidate(false).await.unwrap();
}

pub(super) async fn published_cycle_candidate() -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    NormalizedPublishSnapshot,
    String,
) {
    let (store, workspace, project, repository) = completed_fixture().await;
    let prepared = prepare_cycle_candidate_in(store, workspace, project, repository).await;
    prepared
        .0
        .publish_planning_snapshot(prepared.4.clone())
        .await
        .unwrap();
    prepared
}

pub(super) async fn prepare_cycle_candidate_in(
    store: CoordinationStore,
    workspace: WorkspaceId,
    project: HierarchyPath,
    repository: PolicyRepository,
) -> (
    CoordinationStore,
    WorkspaceId,
    HierarchyPath,
    PolicyRepository,
    NormalizedPublishSnapshot,
    String,
) {
    let parent = HierarchyPath::parse("P02/I01/S01/C01").unwrap();
    let open = command(
        &store,
        workspace.clone(),
        &repository,
        &parent.to_string(),
        0,
        "persist candidate binding",
    )
    .await;
    let session = store.open_parent_reauthoring(open).await.unwrap();
    let (author, context) =
        checkout_reauthoring_author(&store, &workspace, &parent, &repository).await;
    let task = add_task(&store, &workspace, &repository, &author, &context, &parent).await;
    let task_revision = edit_and_publish(&store, &workspace, &task, 1).await;
    let parent_revision = edit_and_publish(&store, &workspace, &parent, 2).await;
    let candidate = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        base_revisions_with(&[parent_revision, task_revision]),
    )
    .unwrap();
    (
        store,
        workspace,
        project,
        repository,
        candidate,
        session.session_id().as_str().to_owned(),
    )
}

#[tokio::test]
async fn candidate_records_parent_origin_resume_stage_and_session_binding() {
    let (store, workspace, _project, _repository, _candidate, session_id) =
        published_cycle_candidate().await;
    let connection = store.database.connect().unwrap();
    let mut rows = connection
        .sql_query(
            "SELECT candidate_origin, resume_stage FROM coordination_project_planning_projection
             WHERE workspace_id = ?",
            vec![turso::Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<String>(0).unwrap(), "parent_reauthoring");
    assert_eq!(row.get::<String>(1).unwrap(), "complete");
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'planning_snapshot_proposed'
             ORDER BY sequence DESC LIMIT 1",
            vec![turso::Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    let payload = rows
        .next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(
        payload["parent_reauthoring"]["session_id"],
        serde_json::Value::String(session_id)
    );
    assert_eq!(
        payload["parent_reauthoring"]["interrupted_stage"],
        "complete"
    );
}

#[tokio::test]
async fn candidate_publication_is_atomic_retryable_restartable_and_rebuildable() {
    let root = std::env::temp_dir().join(format!(
        "surgeist-parent-candidate-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let database_path = root.join("coordination.db");
    let (store, workspace, project, repository) = lifecycle_store_isolated(&database_path).await;
    complete_project(&store, &workspace, &project, &repository).await;
    let (store, workspace, project, repository, candidate, _session_id) =
        prepare_cycle_candidate_in(store, workspace, project, repository).await;
    let before_publication = store.role_projection_bytes().await.unwrap();
    let event_count = store.event_count().await.unwrap();
    assert!(
        with_interruption(
            MutationClassification::LifecyclePlanningSnapshotProposed,
            InterruptionPoint::BeforeCommit,
            store.publish_planning_snapshot(candidate.clone()),
        )
        .await
        .is_err()
    );
    assert_eq!(store.event_count().await.unwrap(), event_count);
    assert_eq!(
        store.role_projection_bytes().await.unwrap(),
        before_publication
    );
    store
        .publish_planning_snapshot(candidate.clone())
        .await
        .unwrap();
    let before = store.role_projection_bytes().await.unwrap();
    let event_count = store.event_count().await.unwrap();
    store.publish_planning_snapshot(candidate).await.unwrap();
    assert_eq!(store.event_count().await.unwrap(), event_count);
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);
    let changed_retry = NormalizedPublishSnapshot::new(
        CommandId::generate(),
        workspace.clone(),
        store.core_workspace_cursor(&workspace).await.unwrap(),
        project.clone(),
        base_revisions_with(&[
            RevisionPath::parse("P02/I01/S01/C01/V02").unwrap(),
            RevisionPath::parse("P02/I01/S01/C01/T02/V01").unwrap(),
        ]),
    )
    .unwrap();
    assert!(matches!(
        store.publish_planning_snapshot(changed_retry).await,
        Err(crate::coordination::lifecycle::LifecycleError::PlanningCandidateActive(_))
    ));
    assert_eq!(store.event_count().await.unwrap(), event_count);
    assert_eq!(store.role_projection_bytes().await.unwrap(), before);

    drop(store);
    let reopened = CoordinationStore::open_isolated(&database_path)
        .await
        .unwrap();
    assert_eq!(reopened.role_projection_bytes().await.unwrap(), before);
    reopened.rebuild_projections().await.unwrap();
    assert_eq!(reopened.role_projection_bytes().await.unwrap(), before);
    let status = reopened
        .lifecycle_status(&workspace, &project)
        .await
        .unwrap();
    assert!(status.scope.unwrap().planning.candidate.is_some());

    let connection = reopened.database.connect().unwrap();
    connection
        .sql_execute(
            "UPDATE coordination_project_planning_projection
             SET candidate_origin = 'active_replan' WHERE workspace_id = ?",
            vec![turso::Value::Text(workspace.to_string())],
        )
        .await
        .unwrap();
    drop(connection);
    drop(reopened);
    let error = CoordinationStore::open_isolated(&database_path)
        .await
        .expect_err("candidate-origin corruption must fail startup");
    assert!(
        matches!(
            error,
            crate::coordination::store::CoordinationStoreError::DatabaseFamily(_)
                | crate::coordination::store::CoordinationStoreError::CorruptLedger { .. }
        ),
        "unexpected corruption error: {error:?}"
    );
    drop(repository);
    std::fs::remove_dir_all(root).unwrap();
}
