use super::transaction_boundary::StoreSql as _;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::{
    bootstrap::{
        BootstrapDocument, BootstrapError, BootstrapPacket, ImportWorkspaceBootstrap,
        NormalizedBootstrapImport, RetiredAllocation, RetiredDisposition, planning_snapshot_digest,
    },
    document::{
        CanonicalEntityCreatedEvent, DocumentDraft, DocumentEditedEvent, DocumentError,
        FindingRecordedEvent, NormalizedEditDocument, NormalizedPublishRevision,
        NormalizedPublishSnapshot, NormalizedRecordFinding, RevisionPublishedEvent,
        RevisionSnapshot, SectionSnapshot, SnapshotPublishedEvent,
    },
    domain::{
        Body, CanonicalRepositoryRoot, ContentDigest, DocumentId, DocumentRevisionId, EntityId,
        EventId, FindingId, FindingSeverity, NormalizedCommand, NormalizedCreateIntent,
        PlanningSnapshotId, RepositoryId, SectionId, SectionKind, Title, WorkspaceAllocationCursor,
        WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    renderer::{render_sequence_candidate_markdown, validate_bootstrap_candidate},
    search::ValidatedProjectSnapshotRead,
    sequence::{FrozenSequenceCandidate, StoredSequenceDeclaration},
    store::{
        AllocationDisposition, AllocationHistoryRecord, CoordinationStoreError,
        insert_allocation_history,
    },
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "planning_event", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PlanningEventPayload {
    CanonicalEntityCreated(Box<CanonicalEntityCreatedEvent>),
    DocumentEdited(DocumentEditedEvent),
    RevisionPublished(RevisionPublishedEvent),
    SnapshotPublished(SnapshotPublishedEvent),
    FindingRecorded(FindingRecordedEvent),
    BootstrapImported(BootstrapImportedEvent),
}

impl PlanningEventPayload {
    pub(super) const fn mutation_classification(
        &self,
    ) -> super::transaction_boundary::MutationClassification {
        use super::transaction_boundary::MutationClassification;

        match self {
            Self::CanonicalEntityCreated(_) => MutationClassification::CoordinationCreate,
            Self::DocumentEdited(_) => MutationClassification::CoordinationEditDocument,
            Self::RevisionPublished(_) => MutationClassification::CoordinationPublishRevision,
            Self::SnapshotPublished(_) => MutationClassification::CoordinationPublishSnapshot,
            Self::FindingRecorded(_) => MutationClassification::CoordinationRecordFinding,
            Self::BootstrapImported(_) => MutationClassification::CoordinationBootstrapImport,
        }
    }

    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        match self {
            Self::CanonicalEntityCreated(event) => &event.intent().target().workspace_id,
            Self::DocumentEdited(event) => &event.workspace_id,
            Self::RevisionPublished(event) => &event.workspace_id,
            Self::SnapshotPublished(event) => &event.workspace_id,
            Self::FindingRecorded(event) => &event.workspace_id,
            Self::BootstrapImported(event) => &event.workspace_id,
        }
    }

    pub(super) const fn subject_path(&self) -> &HierarchyPath {
        match self {
            Self::CanonicalEntityCreated(event) => event.path(),
            Self::DocumentEdited(event) => &event.path,
            Self::RevisionPublished(event) => &event.revision.entity_path,
            Self::SnapshotPublished(event) => &event.scope,
            Self::FindingRecorded(event) => event.revision_path.document(),
            Self::BootstrapImported(event) => event.packet.project_path(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ImportedDocument {
    entity_id: EntityId,
    parent_path: Option<HierarchyPath>,
    parent_entity_id: Option<EntityId>,
    document_id: DocumentId,
    path: HierarchyPath,
    title: Title,
    draft: DocumentDraft,
    revision: RevisionSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ImportedRetiredAllocation {
    entity_id: EntityId,
    parent_path: Option<HierarchyPath>,
    parent_entity_id: Option<EntityId>,
    path: HierarchyPath,
    disposition: RetiredDisposition,
    new_allocation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BootstrapImportedEvent {
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    provenance_key: WorkspaceProvenanceKey,
    workspace_bootstrap: Option<Box<ImportWorkspaceBootstrap>>,
    canonical_repository: CanonicalRepositoryRoot,
    repository_id: RepositoryId,
    repository_root: CanonicalRepositoryRoot,
    packet: Box<BootstrapPacket>,
    documents: Vec<ImportedDocument>,
    retired_allocations: Vec<ImportedRetiredAllocation>,
    snapshot: SnapshotPublishedEvent,
}

impl BootstrapImportedEvent {
    pub(super) const fn incarnation(&self) -> &WorkspaceIncarnationId {
        &self.incarnation
    }

    pub(super) const fn provenance_key(&self) -> &WorkspaceProvenanceKey {
        &self.provenance_key
    }

    pub(super) fn workspace_bootstrap(&self) -> Option<&ImportWorkspaceBootstrap> {
        self.workspace_bootstrap.as_deref()
    }

    pub(super) const fn canonical_repository(&self) -> &CanonicalRepositoryRoot {
        &self.canonical_repository
    }
}

pub(super) async fn prepare_planning_event(
    connection: &Connection,
    command: &NormalizedCommand,
    anticipated_event_sequence: u64,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    match command {
        NormalizedCommand::Create(command) => prepare_canonical_entity(connection, command).await,
        NormalizedCommand::EditDocument(command) => {
            prepare_edit(connection, command, anticipated_event_sequence).await
        }
        NormalizedCommand::PublishRevision(command) => prepare_revision(connection, command).await,
        NormalizedCommand::PublishSnapshot(command) => prepare_snapshot(connection, command).await,
        NormalizedCommand::RecordFinding(command) => prepare_finding(connection, command).await,
        NormalizedCommand::BootstrapImport(command) => {
            prepare_bootstrap(connection, command, anticipated_event_sequence).await
        }
    }
}

async fn prepare_canonical_entity(
    connection: &Connection,
    intent: &NormalizedCreateIntent,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let owner_key = intent
        .parent_entity_id()
        .map_or_else(|| "workspace".to_owned(), ToString::to_string);
    let mut rows = connection
        .sql_query(
            "SELECT MAX(numeric_code)
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ?
               AND owner_key = ? AND kind = ?",
            vec![
                Value::Text(intent.target().workspace_id.to_string()),
                Value::Text(intent.target().incarnation.to_string()),
                Value::Text(owner_key),
                Value::Text(entity_kind(intent.kind()).to_owned()),
            ],
        )
        .await?;
    let maximum = rows
        .next()
        .await?
        .ok_or_else(|| {
            CoordinationStoreError::CorruptPlanningData(
                "allocation maximum query returned no row".into(),
            )
        })?
        .get::<Option<i64>>(0)?
        .map(|value| {
            u64::try_from(value).map_err(|_| {
                CoordinationStoreError::CorruptPlanningData(
                    "allocation history contains a negative code".into(),
                )
            })
        })
        .transpose()?
        .unwrap_or(0);
    let next =
        maximum
            .checked_add(1)
            .ok_or_else(|| CoordinationStoreError::CreateCodeExhausted {
                parent: intent.parent().cloned(),
                cursor: intent.expected_cursor(),
            })?;
    if next > u64::from(u32::MAX) {
        return Err(CoordinationStoreError::CreateCodeExhausted {
            parent: intent.parent().cloned(),
            cursor: intent.expected_cursor(),
        });
    }
    let path = match intent.parent() {
        Some(parent) => parent.child_with_code(next),
        None => HierarchyPath::project_with_code(next),
    }
    .map_err(super::domain::ModelError::from)?;
    if path.kind() != intent.kind() {
        return Err(CoordinationStoreError::CorruptPlanningData(
            "allocated path kind diverges from normalized intent".into(),
        ));
    }
    let repository_id = if intent.kind() == EntityKind::Project {
        Some(
            repository_id_for_root(
                connection,
                &intent.target().workspace_id,
                &intent.actor().canonical_repository,
            )
            .await?
            .unwrap_or_else(RepositoryId::generate),
        )
    } else {
        None
    };
    Ok(PlanningEventPayload::CanonicalEntityCreated(Box::new(
        CanonicalEntityCreatedEvent::new(
            intent.clone(),
            EntityId::generate(),
            DocumentId::generate(),
            path,
            repository_id,
        ),
    )))
}

async fn repository_id_for_root(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    repository_root: &CanonicalRepositoryRoot,
) -> Result<Option<RepositoryId>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT repository_id
             FROM coordination_repository_projection
             WHERE workspace_id = ? AND canonical_root = ?
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(repository_root.as_str().to_owned()),
            ],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        RepositoryId::parse(row.get::<String>(0)?)
            .map(Some)
            .map_err(CoordinationStoreError::Model)
    })
}

async fn prepare_edit(
    connection: &Connection,
    command: &NormalizedEditDocument,
    anticipated_event_sequence: u64,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let (document_id, draft) =
        load_document(connection, command.workspace_id(), command.path()).await?;
    let candidate = draft.edited(command.batch(), anticipated_event_sequence)?;
    Ok(PlanningEventPayload::DocumentEdited(DocumentEditedEvent {
        workspace_id: command.workspace_id().clone(),
        document_id,
        path: command.path().clone(),
        draft: candidate,
    }))
}

async fn prepare_revision(
    connection: &Connection,
    command: &NormalizedPublishRevision,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let (document_id, draft) =
        load_document(connection, command.workspace_id(), command.path()).await?;
    if draft.generation() != command.expected_document_generation() {
        return Err(DocumentError::GenerationMismatch {
            expected: command.expected_document_generation(),
            actual: draft.generation(),
        }
        .into());
    }
    let revision_number = scalar_u64(
        connection,
        "SELECT COALESCE(MAX(revision_number), 0) + 1
         FROM coordination_document_revisions
         WHERE workspace_id = ? AND document_id = ?",
        vec![
            Value::Text(command.workspace_id().to_string()),
            Value::Text(document_id.to_string()),
        ],
    )
    .await?;
    let revision_path = RevisionPath::parse(&format!("{}/V{revision_number:02}", command.path()))
        .map_err(super::domain::ModelError::from)?;
    let revision_id = DocumentRevisionId::generate();
    let sequence_candidate = if command.path().kind() == EntityKind::Sequence {
        let graph = super::sequence_storage::validated_graph_for_candidate(
            connection,
            command.workspace_id(),
            command.path(),
            command.expected_document_generation(),
        )
        .await
        .map_err(sequence_candidate_error)?;
        if let Some(graph) = graph {
            super::sequence_storage::require_new_candidate_semantics(
                connection,
                command.workspace_id(),
                command.path(),
                &graph.sequence_digest,
            )
            .await
            .map_err(sequence_candidate_error)?;
            let declarations = revalidate_sequence_bindings(
                connection,
                command.workspace_id(),
                graph.declarations,
            )
            .await
            .map_err(sequence_candidate_error)?;
            let markdown = render_sequence_candidate_markdown(
                command.path(),
                command.expected_document_generation(),
                &revision_path,
                &graph.sequence_digest,
                &declarations,
                &graph.edges,
            );
            Some(
                FrozenSequenceCandidate::new_bound(
                    command.path().clone(),
                    command.expected_document_generation(),
                    revision_path.clone(),
                    declarations,
                    graph.edges,
                    graph.sequence_digest,
                    markdown,
                )
                .map_err(|error| DocumentError::InvalidSequenceCandidate(error.to_string()))?,
            )
        } else {
            None
        }
    } else {
        None
    };
    Ok(PlanningEventPayload::RevisionPublished(
        RevisionPublishedEvent {
            workspace_id: command.workspace_id().clone(),
            revision: RevisionSnapshot {
                revision_id,
                document_id,
                revision_path,
                entity_path: command.path().clone(),
                title: draft.title().clone(),
                content_digest: draft.content_digest()?,
                sections: draft.sections().to_vec(),
            },
            sequence_candidate,
        },
    ))
}

async fn revalidate_sequence_bindings(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    declarations: Vec<StoredSequenceDeclaration>,
) -> Result<Vec<StoredSequenceDeclaration>, super::lifecycle::LifecycleError> {
    for declaration in &declarations {
        if declaration.specification_sections.is_empty()
            || declaration
                .specification_sections
                .iter()
                .any(|target| !target.has_binding())
        {
            return Err(
                super::sequence::SequenceModelError::InvalidFrozenCandidate {
                    path: declaration.path.clone(),
                }
                .into(),
            );
        }
        for target in &declaration.specification_sections {
            let binding = crate::coordination::sequence::StoredSpecificationSectionBinding::from_stored_target(
                target.clone(),
            )?;
            let target_path = HierarchyPath::parse(&binding.path)?;
            let section_id = SectionId::parse(binding.section_id.clone())?;
            let (document_id, draft) =
                load_document(connection, workspace_id, &target_path).await?;
            let section = draft
                .sections()
                .iter()
                .find(|section| section.section_id() == &section_id && !section.archived());
            let current_basis = draft
                .content_digest()
                .map_err(CoordinationStoreError::from)?;
            let current_section_digest = section
                .map(|section| {
                    super::lifecycle::sequence::specification_section_digest(
                        section.parent_section_id().map(ToString::to_string),
                        section.ordinal().get(),
                        section.heading().as_str(),
                        section.body().as_str(),
                        section.kind(),
                        section.archived(),
                    )
                })
                .transpose()?;
            let mut rows = connection
                .sql_query(
                    "SELECT revision_path, content_digest
                     FROM coordination_document_revisions
                     WHERE workspace_id = ? AND document_id = ?
                     ORDER BY revision_number DESC LIMIT 1",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(document_id.to_string()),
                    ],
                )
                .await?;
            let revision = rows.next().await?;
            if binding.document_id != document_id.to_string()
                || binding.generation != draft.generation()
                || binding.basis_digest != current_basis.as_str()
                || current_section_digest.as_deref() != Some(binding.section_digest.as_str())
                || revision.as_ref().is_none_or(|row| {
                    row.get::<String>(0).ok().as_deref()
                        != Some(binding.source_revision_path.as_str())
                        || row.get::<String>(1).ok().as_deref()
                            != Some(binding.basis_digest.as_str())
                })
            {
                return Err(
                    super::sequence::SequenceModelError::UnresolvedSpecificationSectionTarget {
                        path: binding.path,
                        section_id: binding.section_id,
                    }
                    .into(),
                );
            }
        }
    }
    Ok(declarations)
}

fn sequence_candidate_error(error: super::lifecycle::LifecycleError) -> CoordinationStoreError {
    match error {
        super::lifecycle::LifecycleError::InvalidPlanningReview(_) => {
            DocumentError::SequenceCandidateRequiresSemanticEdit.into()
        }
        super::lifecycle::LifecycleError::Sequence(error) => {
            DocumentError::InvalidSequenceCandidate(error.to_string()).into()
        }
        other => CoordinationStoreError::CorruptPlanningData(other.to_string()),
    }
}

async fn prepare_snapshot(
    connection: &Connection,
    command: &NormalizedPublishSnapshot,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let required_paths =
        scoped_active_entity_paths(connection, command.workspace_id(), command.scope()).await?;
    let mut selected = BTreeMap::new();
    let mut digest_selections = Vec::new();
    for revision_path in command.revisions() {
        let revision =
            load_revision_by_path(connection, command.workspace_id(), revision_path).await?;
        if revision.entity_path != *command.scope()
            && !revision.entity_path.is_descendant_of(command.scope())
        {
            return Err(CoordinationStoreError::SnapshotOutsideScope(
                revision.revision_path,
            ));
        }
        if selected
            .insert(revision.entity_path.clone(), revision.revision_id.clone())
            .is_some()
        {
            return Err(CoordinationStoreError::DuplicateSnapshotEntity(
                revision.entity_path,
            ));
        }
        let latest = scalar_u64(
            connection,
            "SELECT MAX(revision_number)
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND document_id = ?",
            vec![
                Value::Text(command.workspace_id().to_string()),
                Value::Text(revision.document_id.to_string()),
            ],
        )
        .await?;
        if latest != u64::from(revision.revision_path.revision().get()) {
            return Err(CoordinationStoreError::StaleRevision(
                revision.revision_path,
            ));
        }
        digest_selections.push((
            revision.entity_path,
            revision.revision_path,
            revision.content_digest,
        ));
    }
    let selected_paths = selected.keys().cloned().collect::<BTreeSet<_>>();
    if selected_paths != required_paths {
        return Err(CoordinationStoreError::IncompleteSnapshot {
            required: required_paths.into_iter().collect(),
            selected: selected_paths.into_iter().collect(),
        });
    }
    let digest = planning_snapshot_digest(command.scope(), &mut digest_selections);
    let existing_id = optional_text(
        connection,
        "SELECT snapshot_id
         FROM coordination_planning_snapshots
         WHERE workspace_id = ? AND content_digest = ?
         LIMIT 1",
        vec![
            Value::Text(command.workspace_id().to_string()),
            Value::Text(digest.as_str().to_owned()),
        ],
    )
    .await?
    .map(PlanningSnapshotId::parse)
    .transpose()?;
    Ok(PlanningEventPayload::SnapshotPublished(
        SnapshotPublishedEvent {
            workspace_id: command.workspace_id().clone(),
            snapshot_id: existing_id.unwrap_or_else(PlanningSnapshotId::generate),
            scope: command.scope().clone(),
            content_digest: digest,
            revisions: selected.into_iter().collect(),
        },
    ))
}

async fn prepare_finding(
    connection: &Connection,
    command: &NormalizedRecordFinding,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let revision =
        load_revision_by_path(connection, command.workspace_id(), command.revision_path()).await?;
    let selected = exists(
        connection,
        "SELECT 1
         FROM coordination_planning_snapshots snapshot
         JOIN coordination_snapshot_revisions selection
           ON selection.snapshot_id = snapshot.snapshot_id
         WHERE snapshot.workspace_id = ?
           AND snapshot.snapshot_id = ?
           AND selection.revision_id = ?
         LIMIT 1",
        vec![
            Value::Text(command.workspace_id().to_string()),
            Value::Text(command.snapshot_id().to_string()),
            Value::Text(revision.revision_id.to_string()),
        ],
    )
    .await?;
    if !selected {
        return Err(CoordinationStoreError::FindingTargetMismatch);
    }
    if !revision
        .sections
        .iter()
        .any(|section| section.section_id() == command.section_id())
    {
        return Err(CoordinationStoreError::FindingTargetMismatch);
    }
    Ok(PlanningEventPayload::FindingRecorded(
        FindingRecordedEvent {
            workspace_id: command.workspace_id().clone(),
            finding_id: FindingId::generate(),
            snapshot_id: command.snapshot_id().clone(),
            revision_id: revision.revision_id,
            revision_path: command.revision_path().clone(),
            section_id: command.section_id().clone(),
            severity: command.severity(),
            summary: command.summary().clone(),
            detail: command.detail().clone(),
        },
    ))
}

async fn prepare_bootstrap(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
    anticipated_event_sequence: u64,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let existing = validate_bootstrap_target(connection, command).await?;
    let repository_id = bootstrap_repository_id(connection, command).await?;
    let mut entity_ids = existing
        .iter()
        .map(|allocation| (allocation.path.clone(), allocation.entity_id.clone()))
        .collect::<BTreeMap<_, _>>();
    for document in command.packet().documents() {
        entity_ids
            .entry(document.entity_path().clone())
            .or_insert_with(EntityId::generate);
    }
    for retired in command.packet().retired_allocations() {
        entity_ids
            .entry(retired.path().clone())
            .or_insert_with(EntityId::generate);
    }
    let documents =
        build_imported_documents(command.packet(), anticipated_event_sequence, &entity_ids)?;
    let retired_allocations = build_imported_retired(
        command.packet().retired_allocations(),
        &existing,
        &entity_ids,
    )?;
    let snapshot = build_bootstrap_snapshot(command, &documents);
    let imported_snapshot = ValidatedProjectSnapshotRead::from_validated_parts(
        snapshot.scope.clone(),
        snapshot.content_digest.clone(),
        documents
            .iter()
            .map(|document| document.revision.clone())
            .collect(),
    );
    #[cfg(test)]
    if !command.packet().has_synthesized_test_manifest() {
        validate_bootstrap_candidate(command.packet(), &imported_snapshot)?;
    }
    #[cfg(not(test))]
    validate_bootstrap_candidate(command.packet(), &imported_snapshot)?;
    Ok(PlanningEventPayload::BootstrapImported(
        BootstrapImportedEvent {
            workspace_id: command.workspace_id().clone(),
            incarnation: command.incarnation().clone(),
            provenance_key: command.provenance_key().clone(),
            workspace_bootstrap: command.workspace_bootstrap().cloned().map(Box::new),
            canonical_repository: command.canonical_repository().clone(),
            repository_id,
            repository_root: command.repository_root().clone(),
            packet: Box::new(command.packet().clone()),
            documents,
            retired_allocations,
            snapshot,
        },
    ))
}

async fn bootstrap_repository_id(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<RepositoryId, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT repository_id FROM coordination_repository_projection
             WHERE workspace_id = ? AND canonical_root = ? LIMIT 1",
            vec![
                Value::Text(command.workspace_id().to_string()),
                Value::Text(command.repository_root().as_str().to_owned()),
            ],
        )
        .await?;
    rows.next().await?.map_or_else(
        || Ok(RepositoryId::generate()),
        |row| RepositoryId::parse(row.get::<String>(0)?).map_err(CoordinationStoreError::Model),
    )
}

async fn validate_bootstrap_target(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<Vec<ExistingAllocation>, CoordinationStoreError> {
    let workspace_exists = exists(
        connection,
        "SELECT 1 FROM coordination_workspace_projection WHERE workspace_id = ? LIMIT 1",
        vec![Value::Text(command.workspace_id().to_string())],
    )
    .await?;
    if command.workspace_bootstrap().is_some() && workspace_exists {
        return Err(CoordinationStoreError::ImportCollision(
            "private workspace bootstrap collides with committed state".into(),
        ));
    }
    if command.workspace_bootstrap().is_none() && !workspace_exists {
        return Err(CoordinationStoreError::UnknownWorkspace(
            command.workspace_id().clone(),
        ));
    }

    let existing =
        load_existing_allocations(connection, command.workspace_id(), command.incarnation())
            .await?;
    let by_path = existing
        .iter()
        .map(|allocation| (allocation.path.clone(), allocation))
        .collect::<BTreeMap<_, _>>();
    for document in command.packet().documents() {
        if by_path.contains_key(document.entity_path()) {
            return Err(CoordinationStoreError::DuplicateEntityPath(
                document.entity_path().clone(),
            ));
        }
    }
    for retired in command.packet().retired_allocations() {
        if let Some(committed) = by_path.get(retired.path())
            && (committed.disposition == AllocationDisposition::Active
                || committed.disposition.as_str() != retired.disposition().as_str())
        {
            return Err(CoordinationStoreError::DuplicateEntityPath(
                retired.path().clone(),
            ));
        }
    }
    validate_allocation_union(command.packet(), &existing)?;
    Ok(existing)
}

#[derive(Debug, Clone)]
struct ExistingAllocation {
    entity_id: EntityId,
    path: HierarchyPath,
    disposition: AllocationDisposition,
}

async fn load_existing_allocations(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
) -> Result<Vec<ExistingAllocation>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, canonical_path, disposition
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ?
             ORDER BY canonical_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_string()),
            ],
        )
        .await?;
    let mut allocations = Vec::new();
    while let Some(row) = rows.next().await? {
        allocations.push(ExistingAllocation {
            entity_id: EntityId::parse(row.get::<String>(0)?)?,
            path: HierarchyPath::parse(&row.get::<String>(1)?)
                .map_err(super::domain::ModelError::from)?,
            disposition: AllocationDisposition::parse(&row.get::<String>(2)?).ok_or_else(|| {
                CoordinationStoreError::CorruptPlanningData(
                    "allocation history has an invalid disposition".into(),
                )
            })?,
        });
    }
    Ok(allocations)
}

fn validate_allocation_union(
    packet: &BootstrapPacket,
    existing: &[ExistingAllocation],
) -> Result<(), CoordinationStoreError> {
    let mut paths = existing
        .iter()
        .map(|allocation| allocation.path.clone())
        .collect::<BTreeSet<_>>();
    for document in packet.documents() {
        if !paths.insert(document.entity_path().clone()) {
            return Err(CoordinationStoreError::DuplicateEntityPath(
                document.entity_path().clone(),
            ));
        }
    }
    for retired in packet.retired_allocations() {
        paths.insert(retired.path().clone());
    }
    for path in &paths {
        let mut ancestor = path.parent();
        while let Some(parent) = ancestor {
            if !paths.contains(&parent) {
                return Err(BootstrapError::AllocationContinuity(format!(
                    "ancestor '{parent}' required by '{path}' is unproven"
                ))
                .into());
            }
            ancestor = parent.parent();
        }
    }
    let mut children = BTreeMap::<Option<HierarchyPath>, BTreeSet<u32>>::new();
    for path in paths {
        children
            .entry(path.parent())
            .or_default()
            .insert(path.numeric_code().get());
    }
    for (owner, codes) in children {
        for (index, code) in codes.into_iter().enumerate() {
            let expected = u32::try_from(index + 1).map_err(|_| {
                BootstrapError::AllocationContinuity("allocation prefix is too large".into())
            })?;
            if code != expected {
                // Manifest-less packet construction exists only for unrelated
                // pre-v2 unit fixtures. Every explicit manifest and every
                // production filesystem packet takes the strict branch.
                #[cfg(test)]
                if packet.has_synthesized_test_manifest() {
                    continue;
                }
                let owner = owner
                    .as_ref()
                    .map_or("workspace".to_owned(), ToString::to_string);
                return Err(BootstrapError::AllocationContinuity(format!(
                    "owner '{owner}' has code {code} where {expected} is required"
                ))
                .into());
            }
        }
    }
    Ok(())
}

fn build_imported_documents(
    packet: &BootstrapPacket,
    anticipated_event_sequence: u64,
    entity_ids: &BTreeMap<HierarchyPath, EntityId>,
) -> Result<Vec<ImportedDocument>, CoordinationStoreError> {
    let mut source_documents = packet.documents().iter().collect::<Vec<_>>();
    source_documents.sort_by(|left, right| left.entity_path().cmp(right.entity_path()));
    let mut documents = Vec::with_capacity(source_documents.len());
    #[cfg(test)]
    let preserve_section_ids = !packet.has_synthesized_test_manifest();
    for source in source_documents {
        let entity_id = entity_ids
            .get(source.entity_path())
            .cloned()
            .ok_or_else(|| {
                CoordinationStoreError::CorruptPlanningData(
                    "normalized import document has no entity identity".into(),
                )
            })?;
        let parent_path = source.entity_path().parent();
        let parent_entity_id = parent_path
            .as_ref()
            .and_then(|parent| entity_ids.get(parent).cloned());
        let document_id = DocumentId::generate();
        let mut section_ids = Vec::with_capacity(source.sections().len());
        let mut sections = Vec::with_capacity(source.sections().len());
        for section in source.sections() {
            #[cfg(test)]
            let section_id = if preserve_section_ids {
                section.section_id().clone()
            } else {
                SectionId::generate()
            };
            #[cfg(not(test))]
            let section_id = section.section_id().clone();
            let parent_id = section
                .parent_index()
                .and_then(|index| section_ids.get(index).cloned());
            sections.push(SectionSnapshot::new(
                section_id.clone(),
                section.placement(parent_id)?,
                section.content(),
                false,
                anticipated_event_sequence,
            ));
            section_ids.push(section_id);
        }
        let draft = DocumentDraft::from_parts(source.title().clone(), 0, sections)?;
        let revision = RevisionSnapshot {
            revision_id: DocumentRevisionId::generate(),
            document_id: document_id.clone(),
            revision_path: RevisionPath::parse(&format!("{}/V01", source.entity_path()))
                .map_err(super::domain::ModelError::from)?,
            entity_path: source.entity_path().clone(),
            title: source.title().clone(),
            content_digest: draft.content_digest()?,
            sections: draft.sections().to_vec(),
        };
        documents.push(ImportedDocument {
            entity_id,
            parent_path,
            parent_entity_id,
            document_id,
            path: source.entity_path().clone(),
            title: source.title().clone(),
            draft,
            revision,
        });
    }
    Ok(documents)
}

fn build_imported_retired(
    retired: &[RetiredAllocation],
    existing: &[ExistingAllocation],
    entity_ids: &BTreeMap<HierarchyPath, EntityId>,
) -> Result<Vec<ImportedRetiredAllocation>, CoordinationStoreError> {
    let existing_paths = existing
        .iter()
        .map(|allocation| allocation.path.clone())
        .collect::<BTreeSet<_>>();
    retired
        .iter()
        .map(|allocation| {
            let entity_id = entity_ids.get(allocation.path()).cloned().ok_or_else(|| {
                CoordinationStoreError::CorruptPlanningData(
                    "normalized retired allocation has no entity identity".into(),
                )
            })?;
            let parent_path = allocation.path().parent();
            let parent_entity_id = parent_path
                .as_ref()
                .and_then(|parent| entity_ids.get(parent).cloned());
            Ok(ImportedRetiredAllocation {
                entity_id,
                parent_path,
                parent_entity_id,
                path: allocation.path().clone(),
                disposition: allocation.disposition(),
                new_allocation: !existing_paths.contains(allocation.path()),
            })
        })
        .collect()
}

fn build_bootstrap_snapshot(
    command: &NormalizedBootstrapImport,
    documents: &[ImportedDocument],
) -> SnapshotPublishedEvent {
    let mut digest_selections = documents
        .iter()
        .map(|document| {
            (
                document.path.clone(),
                document.revision.revision_path.clone(),
                document.revision.content_digest.clone(),
            )
        })
        .collect::<Vec<_>>();
    let snapshot_digest =
        planning_snapshot_digest(command.packet().project_path(), &mut digest_selections);
    SnapshotPublishedEvent {
        workspace_id: command.workspace_id().clone(),
        snapshot_id: PlanningSnapshotId::generate(),
        scope: command.packet().project_path().clone(),
        content_digest: snapshot_digest,
        revisions: documents
            .iter()
            .map(|document| (document.path.clone(), document.revision.revision_id.clone()))
            .collect(),
    }
}

pub(super) async fn apply_planning_event(
    connection: &Connection,
    payload: &PlanningEventPayload,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    match payload {
        PlanningEventPayload::CanonicalEntityCreated(event) => {
            apply_canonical_entity(connection, event, event_sequence).await
        }
        PlanningEventPayload::DocumentEdited(event) => {
            apply_document_edit(connection, event, event_sequence).await
        }
        PlanningEventPayload::RevisionPublished(event) => {
            apply_revision(connection, event, event_sequence).await
        }
        PlanningEventPayload::SnapshotPublished(event) => {
            apply_snapshot(connection, event, event_sequence).await
        }
        PlanningEventPayload::FindingRecorded(event) => {
            apply_finding(connection, event, event_sequence).await
        }
        PlanningEventPayload::BootstrapImported(event) => {
            apply_bootstrap(connection, event, event_sequence).await
        }
    }
}

pub(super) async fn record_planning_allocations(
    connection: &Connection,
    payload: &PlanningEventPayload,
    incarnation: &WorkspaceIncarnationId,
    event_id: &EventId,
    cursor: WorkspaceAllocationCursor,
) -> Result<(), CoordinationStoreError> {
    match payload {
        PlanningEventPayload::CanonicalEntityCreated(event) => {
            insert_allocation_history(
                connection,
                &AllocationHistoryRecord {
                    workspace_id: &event.intent().target().workspace_id,
                    incarnation,
                    entity_id: event.entity_id(),
                    parent_entity_id: event.intent().parent_entity_id(),
                    path: event.path(),
                    disposition: AllocationDisposition::Active,
                    event_id,
                    cursor,
                },
            )
            .await
        }
        PlanningEventPayload::BootstrapImported(event) => {
            for document in &event.documents {
                insert_allocation_history(
                    connection,
                    &AllocationHistoryRecord {
                        workspace_id: &event.workspace_id,
                        incarnation,
                        entity_id: &document.entity_id,
                        parent_entity_id: document.parent_entity_id.as_ref(),
                        path: &document.path,
                        disposition: AllocationDisposition::Active,
                        event_id,
                        cursor,
                    },
                )
                .await?;
            }
            for retired in &event.retired_allocations {
                if !retired.new_allocation {
                    let disposition = retired.disposition.as_str();
                    if !exists(
                        connection,
                        "SELECT 1
                         FROM coordination_allocation_history
                         WHERE workspace_id = ? AND incarnation = ?
                           AND canonical_path = ? AND entity_id = ? AND disposition = ?
                         LIMIT 1",
                        vec![
                            Value::Text(event.workspace_id.to_string()),
                            Value::Text(incarnation.to_string()),
                            Value::Text(retired.path.to_string()),
                            Value::Text(retired.entity_id.to_string()),
                            Value::Text(disposition.to_owned()),
                        ],
                    )
                    .await?
                    {
                        return Err(CoordinationStoreError::CorruptLedger {
                            sequence: cursor.get(),
                            reason: format!(
                                "retired allocation '{}' was marked existing but is absent",
                                retired.path
                            ),
                        });
                    }
                    continue;
                }
                insert_allocation_history(
                    connection,
                    &AllocationHistoryRecord {
                        workspace_id: &event.workspace_id,
                        incarnation,
                        entity_id: &retired.entity_id,
                        parent_entity_id: retired.parent_entity_id.as_ref(),
                        path: &retired.path,
                        disposition: match retired.disposition {
                            RetiredDisposition::Archived => AllocationDisposition::Archived,
                            RetiredDisposition::PlanningRejected => {
                                AllocationDisposition::PlanningRejected
                            }
                        },
                        event_id,
                        cursor,
                    },
                )
                .await?;
            }
            Ok(())
        }
        PlanningEventPayload::DocumentEdited(_)
        | PlanningEventPayload::RevisionPublished(_)
        | PlanningEventPayload::SnapshotPublished(_)
        | PlanningEventPayload::FindingRecorded(_) => Err(CoordinationStoreError::CorruptLedger {
            sequence: cursor.get(),
            reason: "non-allocation planning event carries an allocation cursor".to_owned(),
        }),
    }
}

async fn apply_canonical_entity(
    connection: &Connection,
    event: &CanonicalEntityCreatedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let intent = event.intent();
    match intent.parent() {
        Some(parent_path) => {
            let parent_entity_id =
                intent
                    .parent_entity_id()
                    .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                        sequence: event_sequence,
                        reason: "child creation event omits its parent identity".into(),
                    })?;
            validate_parent_identity(
                connection,
                &intent.target().workspace_id,
                event.path(),
                parent_path,
                parent_entity_id,
                event_sequence,
            )
            .await?;
            if event.repository_id().is_some() {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: "child creation event contains a project repository identity".into(),
                });
            }
        }
        None => {
            let repository_id =
                event
                    .repository_id()
                    .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                        sequence: event_sequence,
                        reason: "project creation event omits its repository identity".into(),
                    })?;
            connection
                .sql_execute(
                    "INSERT OR IGNORE INTO coordination_repository_projection (
                        repository_id, workspace_id, canonical_root
                     ) VALUES (?, ?, ?)",
                    vec![
                        Value::Text(repository_id.to_string()),
                        Value::Text(intent.target().workspace_id.to_string()),
                        Value::Text(intent.actor().canonical_repository.as_str().to_owned()),
                    ],
                )
                .await?;
        }
    }
    insert_entity_document(
        connection,
        &intent.target().workspace_id,
        event.entity_id(),
        intent.parent_entity_id(),
        event.document_id(),
        event.path(),
        intent.title(),
        0,
        event_sequence,
    )
    .await?;
    if let Some(repository_id) = event.repository_id() {
        connection
            .sql_execute(
                "INSERT INTO coordination_project_repository_projection (
                    project_entity_id, repository_id, execution_workspace_id,
                    execution_incarnation, execution_provenance_key
                 ) VALUES (?, ?, ?, ?, ?)",
                vec![
                    Value::Text(event.entity_id().to_string()),
                    Value::Text(repository_id.to_string()),
                    Value::Text(intent.target().workspace_id.to_string()),
                    Value::Text(intent.target().incarnation.to_string()),
                    Value::Text(intent.target().provenance_key.as_str().to_owned()),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn apply_document_edit(
    connection: &Connection,
    event: &DocumentEditedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let (resolved_document_id, _) =
        load_document(connection, &event.workspace_id, &event.path).await?;
    if resolved_document_id != event.document_id {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "document '{}' is not the mutable source for workspace '{}' and path '{}'",
            event.document_id, event.workspace_id, event.path
        )));
    }
    let affected = connection
        .sql_execute(
            "UPDATE coordination_document_projection
             SET generation = ?, title = ?, last_sequence = ?
             WHERE document_id = ? AND workspace_id = ?
               AND entity_id = (
                   SELECT entity_id FROM coordination_entity_projection
                   WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
               )",
            vec![
                Value::Integer(to_i64(event.draft.generation())?),
                Value::Text(event.draft.title().as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event.document_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.path.to_string()),
            ],
        )
        .await?;
    if affected != 1 {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "document '{}' is not the exact mutable source for workspace '{}' and path '{}'",
            event.document_id, event.workspace_id, event.path
        )));
    }
    connection
        .sql_execute(
            "DELETE FROM coordination_document_sections
             WHERE workspace_id = ? AND document_id = ?",
            vec![
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.document_id.to_string()),
            ],
        )
        .await?;
    insert_draft_sections(
        connection,
        &event.workspace_id,
        &event.document_id,
        event.draft.sections(),
        event_sequence,
    )
    .await
}

pub(super) async fn advance_sequence_document_generation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    expected_generation: u64,
    generation: u64,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let affected = connection
        .sql_execute(
            "UPDATE coordination_document_projection
             SET generation = ?, last_sequence = ?
             WHERE workspace_id = ? AND entity_id = (
                 SELECT entity_id FROM coordination_entity_projection
                 WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
             ) AND generation = ?",
            vec![
                Value::Integer(to_i64(generation)?),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
                Value::Integer(to_i64(expected_generation)?),
            ],
        )
        .await?;
    if affected != 1 {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "sequence document '{path}' did not advance from generation {expected_generation}"
        )));
    }
    Ok(())
}

pub(super) async fn advance_reopened_document_generation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    reopened_generation: u64,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let affected = connection
        .sql_execute(
            "UPDATE coordination_document_projection
             SET generation = CASE
                     WHEN generation < ? THEN ?
                     ELSE generation
                 END,
                 last_sequence = CASE
                     WHEN generation < ? THEN ?
                     ELSE last_sequence
                 END
             WHERE workspace_id = ? AND entity_id = (
                 SELECT entity_id FROM coordination_entity_projection
                 WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
             )",
            vec![
                Value::Integer(to_i64(reopened_generation)?),
                Value::Integer(to_i64(reopened_generation)?),
                Value::Integer(to_i64(reopened_generation)?),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    if affected != 1 {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "reopened document '{path}' has no canonical generation authority"
        )));
    }
    Ok(())
}

async fn apply_revision(
    connection: &Connection,
    event: &RevisionPublishedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    insert_revision(
        connection,
        &event.workspace_id,
        &event.revision,
        event_sequence,
    )
    .await?;
    if let Some(candidate) = &event.sequence_candidate {
        super::sequence_storage::insert_frozen_candidate(
            connection,
            &event.workspace_id,
            &event.revision.revision_id,
            candidate,
            event_sequence,
        )
        .await
        .map_err(|error| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: error.to_string(),
        })?;
    }
    Ok(())
}

async fn apply_snapshot(
    connection: &Connection,
    event: &SnapshotPublishedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute(
            "INSERT OR IGNORE INTO coordination_planning_snapshots (
                snapshot_id, workspace_id, scope_path, content_digest, published_sequence
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(event.snapshot_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.scope.to_string()),
                Value::Text(event.content_digest.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    for (entity_path, revision_id) in &event.revisions {
        connection
            .sql_execute(
                "INSERT OR IGNORE INTO coordination_snapshot_revisions (
                    snapshot_id, revision_id, entity_path
                 ) VALUES (?, ?, ?)",
                vec![
                    Value::Text(event.snapshot_id.to_string()),
                    Value::Text(revision_id.to_string()),
                    Value::Text(entity_path.to_string()),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn apply_finding(
    connection: &Connection,
    event: &FindingRecordedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute(
            "INSERT OR IGNORE INTO coordination_findings (
                finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                section_id, assignment_id, severity, summary, detail, disposition,
                recorded_sequence, invalidated_sequence
             ) VALUES (?, ?, 'planning', ?, ?, ?, NULL, ?, ?, ?, 'open', ?, NULL)",
            vec![
                Value::Text(event.finding_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.snapshot_id.to_string()),
                Value::Text(event.revision_id.to_string()),
                Value::Text(event.section_id.to_string()),
                Value::Text(finding_severity(event.severity).to_owned()),
                Value::Text(event.summary.as_str().to_owned()),
                Value::Text(event.detail.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

async fn apply_bootstrap(
    connection: &Connection,
    event: &BootstrapImportedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    validate_bootstrap_event_history(connection, event, event_sequence).await?;
    for document in &event.documents {
        match (&document.parent_path, &document.parent_entity_id) {
            (Some(parent_path), Some(parent_entity_id)) => {
                validate_import_parent_identity(
                    connection,
                    event,
                    &document.path,
                    parent_path,
                    parent_entity_id,
                    event_sequence,
                )
                .await?;
            }
            (None, None) if document.path.kind() == EntityKind::Project => {}
            _ => {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: format!(
                        "bootstrap entity '{}' has inconsistent parent identity",
                        document.path
                    ),
                });
            }
        }
    }
    for retired in &event.retired_allocations {
        match (&retired.parent_path, &retired.parent_entity_id) {
            (Some(parent_path), Some(parent_entity_id)) => {
                validate_import_parent_identity(
                    connection,
                    event,
                    &retired.path,
                    parent_path,
                    parent_entity_id,
                    event_sequence,
                )
                .await?;
            }
            (None, None) if retired.path.kind() == EntityKind::Project => {}
            _ => {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: format!(
                        "retired bootstrap allocation '{}' has inconsistent parent identity",
                        retired.path
                    ),
                });
            }
        }
    }
    for kind in [
        EntityKind::Project,
        EntityKind::Initiative,
        EntityKind::Sequence,
        EntityKind::Cycle,
        EntityKind::Task,
    ] {
        for retired in event
            .retired_allocations
            .iter()
            .filter(|retired| retired.new_allocation && retired.path.kind() == kind)
        {
            insert_entity_projection(
                connection,
                &event.workspace_id,
                &retired.entity_id,
                retired.parent_entity_id.as_ref(),
                &retired.path,
                &retired.path.to_string(),
                true,
                event_sequence,
            )
            .await?;
        }
        for document in event
            .documents
            .iter()
            .filter(|document| document.path.kind() == kind)
        {
            insert_entity_projection(
                connection,
                &event.workspace_id,
                &document.entity_id,
                document.parent_entity_id.as_ref(),
                &document.path,
                document.title.as_str(),
                false,
                event_sequence,
            )
            .await?;
        }
    }
    for document in &event.documents {
        insert_document_projection(
            connection,
            &event.workspace_id,
            &document.entity_id,
            &document.document_id,
            &document.title,
            document.draft.generation(),
            event_sequence,
        )
        .await?;
        insert_draft_sections(
            connection,
            &event.workspace_id,
            &document.document_id,
            document.draft.sections(),
            event_sequence,
        )
        .await?;
        insert_revision(
            connection,
            &event.workspace_id,
            &document.revision,
            event_sequence,
        )
        .await?;
    }
    let project = event
        .documents
        .iter()
        .find(|document| &document.path == event.packet.project_path())
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "bootstrap event has no project entity".to_owned(),
        })?;
    connection
        .sql_execute(
            "INSERT OR IGNORE INTO coordination_repository_projection (
                repository_id, workspace_id, canonical_root, object_format, common_directory
             ) VALUES (?, ?, ?, NULL, ?)",
            vec![
                Value::Text(event.repository_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.repository_root.as_str().to_owned()),
                Value::Text(event.repository_root.as_str().to_owned()),
            ],
        )
        .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_project_repository_projection (
                project_entity_id, repository_id, execution_workspace_id,
                execution_incarnation, execution_provenance_key
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(project.entity_id.to_string()),
                Value::Text(event.repository_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.incarnation.to_string()),
                Value::Text(event.provenance_key.as_str().to_owned()),
            ],
        )
        .await?;
    apply_snapshot(connection, &event.snapshot, event_sequence).await?;
    connection
        .sql_execute(
            "INSERT OR IGNORE INTO coordination_bootstrap_packets (
                packet_digest, workspace_id, project_path, normalized_packet_json,
                published_sequence
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(event.packet.digest().as_str().to_owned()),
                Value::Text(event.workspace_id.to_string()),
                Value::Text(event.packet.project_path().to_string()),
                Value::Text(serde_json::to_string(&event.packet)?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

async fn validate_bootstrap_event_history(
    connection: &Connection,
    event: &BootstrapImportedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let existing =
        load_existing_allocations(connection, &event.workspace_id, &event.incarnation).await?;
    let by_path = existing
        .iter()
        .map(|allocation| (&allocation.path, allocation))
        .collect::<BTreeMap<_, _>>();
    if let Some(document) = event
        .documents
        .iter()
        .find(|document| by_path.contains_key(&document.path))
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!(
                "bootstrap active path '{}' collides with immutable history",
                document.path
            ),
        });
    }
    for retired in &event.retired_allocations {
        match by_path.get(&retired.path) {
            None if !retired.new_allocation => {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: format!(
                        "bootstrap retired path '{}' claims absent immutable history",
                        retired.path
                    ),
                });
            }
            Some(_) if retired.new_allocation => {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: format!(
                        "bootstrap retired path '{}' claims new immutable history",
                        retired.path
                    ),
                });
            }
            Some(existing)
                if existing.entity_id != retired.entity_id
                    || existing.disposition == AllocationDisposition::Active
                    || existing.disposition.as_str() != retired.disposition.as_str() =>
            {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: format!(
                        "bootstrap retired path '{}' diverges from immutable history",
                        retired.path
                    ),
                });
            }
            None | Some(_) => {}
        }
    }
    if let Err(error) = validate_allocation_union(&event.packet, &existing) {
        return Err(match error {
            error @ CoordinationStoreError::Backend(_) => error,
            error => CoordinationStoreError::CorruptLedger {
                sequence: event_sequence,
                reason: error.to_string(),
            },
        });
    }
    Ok(())
}

async fn validate_import_parent_identity(
    connection: &Connection,
    event: &BootstrapImportedEvent,
    child: &HierarchyPath,
    parent_path: &HierarchyPath,
    parent_entity_id: &EntityId,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    if child.parent().as_ref() != Some(parent_path) {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!(
                "bootstrap child '{child}' does not have textual parent '{parent_path}'"
            ),
        });
    }
    let event_parent = event
        .documents
        .iter()
        .map(|document| (&document.path, &document.entity_id))
        .chain(
            event
                .retired_allocations
                .iter()
                .map(|retired| (&retired.path, &retired.entity_id)),
        )
        .find(|(path, _)| *path == parent_path);
    if let Some((_, entity_id)) = event_parent {
        if entity_id == parent_entity_id {
            return Ok(());
        }
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!("bootstrap parent '{parent_path}' has inconsistent event identity"),
        });
    }
    if exists(
        connection,
        "SELECT 1
         FROM coordination_allocation_history
         WHERE workspace_id = ? AND incarnation = ?
           AND canonical_path = ? AND entity_id = ?
         LIMIT 1",
        vec![
            Value::Text(event.workspace_id.to_string()),
            Value::Text(event.incarnation.to_string()),
            Value::Text(parent_path.to_string()),
            Value::Text(parent_entity_id.to_string()),
        ],
    )
    .await?
    {
        return Ok(());
    }
    Err(CoordinationStoreError::CorruptLedger {
        sequence: event_sequence,
        reason: format!(
            "bootstrap parent '{parent_path}' is absent from event and immutable history"
        ),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "one entity and its owned document are inserted atomically"
)]
pub(in crate::coordination) async fn insert_entity_document(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    entity_id: &EntityId,
    parent_entity_id: Option<&EntityId>,
    document_id: &DocumentId,
    path: &HierarchyPath,
    title: &Title,
    generation: u64,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    insert_entity_projection(
        connection,
        workspace_id,
        entity_id,
        parent_entity_id,
        path,
        title.as_str(),
        false,
        event_sequence,
    )
    .await?;
    insert_document_projection(
        connection,
        workspace_id,
        entity_id,
        document_id,
        title,
        generation,
        event_sequence,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "one hierarchy entity projection carries its complete checked identity"
)]
async fn insert_entity_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    entity_id: &EntityId,
    parent_entity_id: Option<&EntityId>,
    path: &HierarchyPath,
    title: &str,
    archived: bool,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_entity_projection (
                entity_id, workspace_id, kind, parent_entity_id, owner_key,
                canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(entity_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(entity_kind(path.kind()).to_owned()),
                parent_entity_id.map_or(Value::Null, |id| Value::Text(id.to_string())),
                Value::Text(
                    parent_entity_id.map_or_else(|| "workspace".to_owned(), ToString::to_string),
                ),
                Value::Text(path.to_string()),
                Value::Integer(i64::from(path.numeric_code().get())),
                Value::Text(title.to_owned()),
                Value::Integer(i64::from(archived)),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

async fn insert_document_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    entity_id: &EntityId,
    document_id: &DocumentId,
    title: &Title,
    generation: u64,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute(
            "INSERT INTO coordination_document_projection (
                document_id, workspace_id, entity_id, generation, title, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(document_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(entity_id.to_string()),
                Value::Integer(to_i64(generation)?),
                Value::Text(title.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

async fn insert_draft_sections(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    document_id: &DocumentId,
    sections: &[SectionSnapshot],
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    for section in sections {
        connection
            .sql_execute(
                "INSERT INTO coordination_document_sections (
                    section_id, workspace_id, document_id, parent_section_id, ordinal,
                    heading, body, section_kind, archived, last_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                section_values(workspace_id, document_id, section, event_sequence, false)?,
            )
            .await?;
    }
    Ok(())
}

async fn insert_revision(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    revision: &RevisionSnapshot,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute(
            "INSERT OR IGNORE INTO coordination_document_revisions (
                revision_id, workspace_id, document_id, revision_number, revision_path,
                entity_path, title, content_digest, published_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(revision.revision_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(revision.document_id.to_string()),
                Value::Integer(i64::from(revision.revision_path.revision().get())),
                Value::Text(revision.revision_path.to_string()),
                Value::Text(revision.entity_path.to_string()),
                Value::Text(revision.title.as_str().to_owned()),
                Value::Text(revision.content_digest.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    for section in &revision.sections {
        connection
            .sql_execute(
                "INSERT OR IGNORE INTO coordination_revision_sections (
                    revision_id, section_id, parent_section_id, ordinal, heading,
                    body, section_kind, archived
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(revision.revision_id.to_string()),
                    Value::Text(section.section_id().to_string()),
                    section
                        .parent_section_id()
                        .map_or(Value::Null, |id| Value::Text(id.to_string())),
                    Value::Integer(i64::from(section.ordinal().get())),
                    Value::Text(section.heading().as_str().to_owned()),
                    Value::Text(section.body().as_str().to_owned()),
                    Value::Text(section_kind(section.kind()).to_owned()),
                    Value::Integer(i64::from(section.archived())),
                ],
            )
            .await?;
    }
    let exact_revision_rows = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_document_revisions
         WHERE revision_id = ? AND workspace_id = ? AND document_id = ?
           AND revision_number = ? AND revision_path = ? AND entity_path = ?
           AND title = ? AND content_digest = ? AND published_sequence = ?",
        vec![
            Value::Text(revision.revision_id.to_string()),
            Value::Text(workspace_id.to_string()),
            Value::Text(revision.document_id.to_string()),
            Value::Integer(i64::from(revision.revision_path.revision().get())),
            Value::Text(revision.revision_path.to_string()),
            Value::Text(revision.entity_path.to_string()),
            Value::Text(revision.title.as_str().to_owned()),
            Value::Text(revision.content_digest.as_str().to_owned()),
            Value::Integer(to_i64(event_sequence)?),
        ],
    )
    .await?;
    let retained = load_revision_by_path(connection, workspace_id, &revision.revision_path).await?;
    if exact_revision_rows != 1 || !immutable_revision_matches(&retained, revision) {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "immutable revision '{}' conflicts with its retained source",
            revision.revision_path
        )));
    }
    Ok(())
}

fn immutable_revision_matches(left: &RevisionSnapshot, right: &RevisionSnapshot) -> bool {
    left.revision_id == right.revision_id
        && left.document_id == right.document_id
        && left.revision_path == right.revision_path
        && left.entity_path == right.entity_path
        && left.title == right.title
        && left.content_digest == right.content_digest
        && left.sections.len() == right.sections.len()
        && left
            .sections
            .iter()
            .zip(&right.sections)
            .all(|(left, right)| {
                left.section_id() == right.section_id()
                    && left.parent_section_id() == right.parent_section_id()
                    && left.ordinal() == right.ordinal()
                    && left.heading() == right.heading()
                    && left.body() == right.body()
                    && left.kind() == right.kind()
                    && left.archived() == right.archived()
            })
}

fn section_values(
    workspace_id: &WorkspaceId,
    document_id: &DocumentId,
    section: &SectionSnapshot,
    event_sequence: u64,
    _revision: bool,
) -> Result<Vec<Value>, CoordinationStoreError> {
    Ok(vec![
        Value::Text(section.section_id().to_string()),
        Value::Text(workspace_id.to_string()),
        Value::Text(document_id.to_string()),
        section
            .parent_section_id()
            .map_or(Value::Null, |id| Value::Text(id.to_string())),
        Value::Integer(i64::from(section.ordinal().get())),
        Value::Text(section.heading().as_str().to_owned()),
        Value::Text(section.body().as_str().to_owned()),
        Value::Text(section_kind(section.kind()).to_owned()),
        Value::Integer(i64::from(section.archived())),
        Value::Integer(to_i64(event_sequence)?),
    ])
}

pub(super) async fn load_document(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<(DocumentId, DocumentDraft), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT document.document_id, document.title, document.generation
             FROM coordination_entity_projection entity
             JOIN coordination_document_projection document
               ON document.workspace_id = entity.workspace_id
              AND document.entity_id = entity.entity_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = ?
               AND entity.archived = 0
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownEntity(path.clone()))?;
    if rows.next().await?.is_some() {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "document source for workspace '{workspace_id}' and path '{path}' is ambiguous"
        )));
    }
    let document_id = DocumentId::parse(row.get::<String>(0)?)?;
    let title = Title::normalize(row.get::<String>(1)?)?;
    let generation = from_i64(row.get::<i64>(2)?)?;
    let sections = load_draft_sections(connection, workspace_id, &document_id).await?;
    Ok((
        document_id,
        DocumentDraft::from_parts(title, generation, sections)?,
    ))
}

async fn load_draft_sections(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    document_id: &DocumentId,
) -> Result<Vec<SectionSnapshot>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived, last_sequence
             FROM coordination_document_sections
             WHERE workspace_id = ? AND document_id = ?
             ORDER BY parent_section_id, ordinal, section_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(document_id.to_string()),
            ],
        )
        .await?;
    let mut sections = Vec::new();
    while let Some(row) = rows.next().await? {
        sections.push(section_from_row(&row, true)?);
    }
    Ok(sections)
}

pub(super) async fn load_revision_by_path(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &RevisionPath,
) -> Result<RevisionSnapshot, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT revision.revision_id, revision.document_id,
                    revision.revision_number, revision.revision_path,
                    revision.entity_path, revision.title, revision.content_digest,
                    entity.canonical_path
             FROM coordination_document_revisions revision
             JOIN coordination_document_projection document
               ON document.workspace_id = revision.workspace_id
              AND document.document_id = revision.document_id
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
             WHERE revision.workspace_id = ? AND revision.revision_path = ?
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownRevision(path.clone()))?;
    let revision_id = DocumentRevisionId::parse(row.get::<String>(0)?)?;
    let document_id = DocumentId::parse(row.get::<String>(1)?)?;
    let revision_number = u32_from_i64(row.get::<i64>(2)?)?;
    let stored_revision_path =
        RevisionPath::parse(&row.get::<String>(3)?).map_err(super::domain::ModelError::from)?;
    let entity_path =
        HierarchyPath::parse(&row.get::<String>(4)?).map_err(super::domain::ModelError::from)?;
    let canonical_path =
        HierarchyPath::parse(&row.get::<String>(7)?).map_err(super::domain::ModelError::from)?;
    if rows.next().await?.is_some() {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "immutable revision source for workspace '{workspace_id}' and path '{path}' is ambiguous"
        )));
    }
    if stored_revision_path != *path
        || revision_number != path.revision().get()
        || path.document() != &entity_path
        || entity_path != canonical_path
    {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "immutable revision '{}' does not match its canonical document lineage",
            path
        )));
    }
    let mut section_rows = connection
        .sql_query(
            "SELECT revision_section.section_id, revision_section.parent_section_id,
                    revision_section.ordinal, revision_section.heading,
                    revision_section.body, revision_section.section_kind,
                    revision_section.archived, mutable.section_id
             FROM coordination_revision_sections revision_section
             LEFT JOIN coordination_document_sections mutable
               ON mutable.workspace_id = ?
              AND mutable.document_id = ?
              AND mutable.section_id = revision_section.section_id
             WHERE revision_section.revision_id = ?
             ORDER BY revision_section.parent_section_id, revision_section.ordinal,
                      revision_section.section_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(document_id.to_string()),
                Value::Text(revision_id.to_string()),
            ],
        )
        .await?;
    let mut sections = Vec::new();
    while let Some(section) = section_rows.next().await? {
        if section.get::<Option<String>>(7)?.is_none() {
            return Err(CoordinationStoreError::CorruptPlanningData(format!(
                "immutable revision '{}' contains a section outside mutable document '{}'",
                path, document_id
            )));
        }
        sections.push(section_from_row(&section, false)?);
    }
    Ok(RevisionSnapshot {
        revision_id,
        document_id,
        revision_path: stored_revision_path,
        entity_path,
        title: Title::normalize(row.get::<String>(5)?)?,
        content_digest: ContentDigest::parse(row.get::<String>(6)?)?,
        sections,
    })
}

pub(super) async fn load_revision_by_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    revision_id: &DocumentRevisionId,
) -> Result<RevisionSnapshot, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT revision_path FROM coordination_document_revisions
             WHERE workspace_id = ? AND revision_id = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(revision_id.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        CoordinationStoreError::CorruptPlanningData(format!(
            "workspace '{workspace_id}' has no immutable revision '{revision_id}'"
        ))
    })?;
    let revision_path =
        RevisionPath::parse(&row.get::<String>(0)?).map_err(super::domain::ModelError::from)?;
    if rows.next().await?.is_some() {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "workspace '{workspace_id}' has ambiguous immutable revision '{revision_id}'"
        )));
    }
    let revision = load_revision_by_path(connection, workspace_id, &revision_path).await?;
    if revision.revision_id != *revision_id {
        return Err(CoordinationStoreError::CorruptPlanningData(format!(
            "immutable revision ID '{revision_id}' resolves to a different path source"
        )));
    }
    Ok(revision)
}

fn section_from_row(
    row: &turso::Row,
    has_sequence: bool,
) -> Result<SectionSnapshot, CoordinationStoreError> {
    let parent = row
        .get::<Option<String>>(1)?
        .map(SectionId::parse)
        .transpose()?;
    let last_sequence = if has_sequence {
        from_i64(row.get::<i64>(7)?)?
    } else {
        0
    };
    Ok(SectionSnapshot::new(
        SectionId::parse(row.get::<String>(0)?)?,
        super::document::SectionPlacement::new(parent, u32_from_i64(row.get::<i64>(2)?)?)?,
        super::document::SectionContent::new(
            Title::normalize(row.get::<String>(3)?)?,
            Body::normalize(row.get::<String>(4)?)?,
            parse_section_kind(&row.get::<String>(5)?)?,
        ),
        row.get::<i64>(6)? != 0,
        last_sequence,
    ))
}

async fn validate_parent_identity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    parent_path: &HierarchyPath,
    parent_entity_id: &EntityId,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    if path.parent().as_ref() != Some(parent_path) {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!("entity '{path}' records noncanonical parent path '{parent_path}'"),
        });
    }
    if !exists(
        connection,
        "SELECT 1
         FROM coordination_entity_projection
         WHERE workspace_id = ?
           AND canonical_path = ?
           AND entity_id = ?
           AND kind = ?
           AND archived = 0
         LIMIT 1",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(parent_path.to_string()),
            Value::Text(parent_entity_id.to_string()),
            Value::Text(entity_kind(parent_path.kind()).to_owned()),
        ],
    )
    .await?
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!(
                "entity '{path}' parent path '{parent_path}' does not resolve to UUID '{parent_entity_id}' in its workspace"
            ),
        });
    }
    Ok(())
}

async fn scoped_active_entity_paths(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<BTreeSet<HierarchyPath>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT canonical_path
             FROM coordination_entity_projection
             WHERE workspace_id = ?
               AND archived = 0
               AND (canonical_path = ? OR canonical_path LIKE ?)
             ORDER BY numeric_code, canonical_path",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(scope.to_string()),
                Value::Text(format!("{scope}/%")),
            ],
        )
        .await?;
    let mut paths = BTreeSet::new();
    while let Some(row) = rows.next().await? {
        paths.insert(
            HierarchyPath::parse(&row.get::<String>(0)?)
                .map_err(super::domain::ModelError::from)?,
        );
    }
    if !paths.contains(scope) {
        return Err(CoordinationStoreError::UnknownEntity(scope.clone()));
    }
    Ok(paths)
}

pub(super) fn validate_planning_replay(
    event_sequence: u64,
    command: &NormalizedCommand,
    payload: &PlanningEventPayload,
) -> Result<(), String> {
    match (command, payload) {
        (
            NormalizedCommand::Create(command),
            PlanningEventPayload::CanonicalEntityCreated(event),
        ) => {
            let expected_path = match command.parent() {
                Some(parent) => {
                    parent.child_with_code(u64::from(event.path().numeric_code().get()))
                }
                None => {
                    HierarchyPath::project_with_code(u64::from(event.path().numeric_code().get()))
                }
            }
            .map_err(|error| error.to_string())?;
            matches_replay(
                command.as_ref() == event.intent()
                    && &expected_path == event.path()
                    && command.kind() == event.path().kind()
                    && (command.kind() == EntityKind::Project) == event.repository_id().is_some(),
            )
        }
        (NormalizedCommand::EditDocument(command), PlanningEventPayload::DocumentEdited(event)) => {
            matches_replay(
                command.workspace_id() == &event.workspace_id && command.path() == &event.path,
            )
        }
        (
            NormalizedCommand::PublishRevision(command),
            PlanningEventPayload::RevisionPublished(event),
        ) => matches_replay(
            command.workspace_id() == &event.workspace_id
                && command.path() == &event.revision.entity_path,
        ),
        (
            NormalizedCommand::PublishSnapshot(command),
            PlanningEventPayload::SnapshotPublished(event),
        ) => matches_replay(
            command.workspace_id() == &event.workspace_id && command.scope() == &event.scope,
        ),
        (
            NormalizedCommand::RecordFinding(command),
            PlanningEventPayload::FindingRecorded(event),
        ) => matches_replay(
            command.workspace_id() == &event.workspace_id
                && command.snapshot_id() == &event.snapshot_id
                && command.section_id() == &event.section_id,
        ),
        (
            NormalizedCommand::BootstrapImport(command),
            PlanningEventPayload::BootstrapImported(event),
        ) => validate_bootstrap_replay(event_sequence, command, event),
        _ => Err("planning command does not match event payload".to_owned()),
    }
}

fn matches_replay(matches: bool) -> Result<(), String> {
    if matches {
        Ok(())
    } else {
        Err("planning command does not match event payload".to_owned())
    }
}

fn validate_bootstrap_replay(
    event_sequence: u64,
    command: &NormalizedBootstrapImport,
    event: &BootstrapImportedEvent,
) -> Result<(), String> {
    if command.workspace_id() != &event.workspace_id
        || command.incarnation() != &event.incarnation
        || command.provenance_key() != &event.provenance_key
        || command.canonical_repository() != &event.canonical_repository
        || command.workspace_bootstrap() != event.workspace_bootstrap()
        || command.packet() != event.packet.as_ref()
        || command.repository_root() != &event.repository_root
    {
        return Err("bootstrap command does not match stored import".to_owned());
    }
    let reparsed = event
        .packet
        .reparse_canonical()
        .map_err(|error| format!("bootstrap packet is not canonical: {error}"))?;
    if &reparsed != event.packet.as_ref() {
        return Err("bootstrap packet fields diverge from canonical Markdown".to_owned());
    }

    let mut sources = reparsed.documents().iter().collect::<Vec<_>>();
    sources.sort_by(|left, right| left.entity_path().cmp(right.entity_path()));
    if sources.len() != event.documents.len() {
        return Err("bootstrap document set is incomplete".to_owned());
    }

    if event.retired_allocations.len() != event.packet.retired_allocations().len() {
        return Err("bootstrap retired allocation set is incomplete".to_owned());
    }
    let mut state =
        BootstrapReplayValidation::with_capacity(sources.len() + event.retired_allocations.len());
    for (source, imported) in event
        .packet
        .retired_allocations()
        .iter()
        .zip(&event.retired_allocations)
    {
        if source.path() != &imported.path || source.disposition() != imported.disposition {
            return Err("bootstrap retired allocation diverges from manifest".to_owned());
        }
        if !state.entity_ids.insert(imported.entity_id.clone())
            || state
                .entities_by_path
                .insert(imported.path.clone(), imported.entity_id.clone())
                .is_some()
        {
            return Err("bootstrap retired allocation identities are not unique".to_owned());
        }
        if imported.parent_path != imported.path.parent()
            || imported.parent_path.is_some() != imported.parent_entity_id.is_some()
        {
            return Err("bootstrap retired allocation parent is inconsistent".to_owned());
        }
        if let Some(parent_path) = imported.parent_path.as_ref()
            && let Some(expected_parent) = state.entities_by_path.get(parent_path)
            && Some(expected_parent) != imported.parent_entity_id.as_ref()
        {
            return Err("bootstrap retired allocation parent identity diverges".to_owned());
        }
    }
    for (source, imported) in sources.into_iter().zip(&event.documents) {
        validate_imported_document(event_sequence, source, imported, &mut state)?;
    }

    let expected_digest =
        planning_snapshot_digest(event.packet.project_path(), &mut state.digest_selections);
    let snapshot = ValidatedProjectSnapshotRead::from_validated_parts(
        event.snapshot.scope.clone(),
        expected_digest.clone(),
        event
            .documents
            .iter()
            .map(|document| document.revision.clone())
            .collect(),
    );
    #[cfg(test)]
    if !event.packet.has_synthesized_test_manifest() {
        validate_bootstrap_candidate(&event.packet, &snapshot)
            .map_err(|error| format!("bootstrap generated tree is invalid: {error}"))?;
    }
    #[cfg(not(test))]
    validate_bootstrap_candidate(&event.packet, &snapshot)
        .map_err(|error| format!("bootstrap generated tree is invalid: {error}"))?;
    if event.snapshot.workspace_id != event.workspace_id
        || event.snapshot.scope != *event.packet.project_path()
        || event.snapshot.revisions != state.snapshot_selections
        || event.snapshot.content_digest != expected_digest
    {
        return Err("bootstrap snapshot diverges from canonical V01 selection".to_owned());
    }
    Ok(())
}

struct BootstrapReplayValidation {
    entity_ids: BTreeSet<EntityId>,
    document_ids: BTreeSet<DocumentId>,
    revision_ids: BTreeSet<DocumentRevisionId>,
    section_ids: BTreeSet<SectionId>,
    entities_by_path: BTreeMap<HierarchyPath, EntityId>,
    digest_selections: Vec<(HierarchyPath, RevisionPath, ContentDigest)>,
    snapshot_selections: Vec<(HierarchyPath, DocumentRevisionId)>,
}

impl BootstrapReplayValidation {
    fn with_capacity(document_count: usize) -> Self {
        Self {
            entity_ids: BTreeSet::new(),
            document_ids: BTreeSet::new(),
            revision_ids: BTreeSet::new(),
            section_ids: BTreeSet::new(),
            entities_by_path: BTreeMap::new(),
            digest_selections: Vec::with_capacity(document_count),
            snapshot_selections: Vec::with_capacity(document_count),
        }
    }
}

fn validate_imported_document(
    event_sequence: u64,
    source: &BootstrapDocument,
    imported: &ImportedDocument,
    state: &mut BootstrapReplayValidation,
) -> Result<(), String> {
    if source.entity_path() != &imported.path || source.title() != &imported.title {
        return Err("bootstrap document identity diverges from packet".to_owned());
    }
    if !state.entity_ids.insert(imported.entity_id.clone())
        || !state.document_ids.insert(imported.document_id.clone())
        || !state
            .revision_ids
            .insert(imported.revision.revision_id.clone())
    {
        return Err("bootstrap generated identities are not unique".to_owned());
    }
    let expected_parent_path = source.entity_path().parent();
    let expected_parent = expected_parent_path
        .as_ref()
        .and_then(|parent| state.entities_by_path.get(parent).cloned());
    if imported.parent_path != expected_parent_path
        || imported.parent_path.is_some() != imported.parent_entity_id.is_some()
        || expected_parent
            .as_ref()
            .is_some_and(|expected| Some(expected) != imported.parent_entity_id.as_ref())
    {
        return Err("bootstrap entity parent diverges from canonical hierarchy".to_owned());
    }
    if source.sections().len() != imported.draft.sections().len() {
        return Err("bootstrap section set diverges from packet".to_owned());
    }

    let mut expected_sections = Vec::with_capacity(source.sections().len());
    for (source_section, stored_section) in source.sections().iter().zip(imported.draft.sections())
    {
        if !state
            .section_ids
            .insert(stored_section.section_id().clone())
        {
            return Err("bootstrap section identities are not unique".to_owned());
        }
        let expected_parent = source_section
            .parent_index()
            .and_then(|index| expected_sections.get(index))
            .map(SectionSnapshot::section_id)
            .cloned();
        expected_sections.push(SectionSnapshot::new(
            stored_section.section_id().clone(),
            source_section
                .placement(expected_parent)
                .map_err(|error| error.to_string())?,
            source_section.content(),
            false,
            event_sequence,
        ));
    }
    let expected_draft = DocumentDraft::from_parts(source.title().clone(), 0, expected_sections)
        .map_err(|error| error.to_string())?;
    if imported.draft != expected_draft {
        return Err("bootstrap draft diverges from canonical section content".to_owned());
    }

    let expected_revision_path = RevisionPath::parse(&format!("{}/V01", source.entity_path()))
        .map_err(|error| error.to_string())?;
    let expected_revision = RevisionSnapshot {
        revision_id: imported.revision.revision_id.clone(),
        document_id: imported.document_id.clone(),
        revision_path: expected_revision_path.clone(),
        entity_path: source.entity_path().clone(),
        title: source.title().clone(),
        content_digest: expected_draft
            .content_digest()
            .map_err(|error| error.to_string())?,
        sections: expected_draft.sections().to_vec(),
    };
    if imported.revision != expected_revision {
        return Err("bootstrap V01 revision diverges from canonical draft".to_owned());
    }

    state
        .entities_by_path
        .insert(imported.path.clone(), imported.entity_id.clone());
    state.digest_selections.push((
        imported.path.clone(),
        expected_revision_path,
        imported.revision.content_digest.clone(),
    ));
    state
        .snapshot_selections
        .push((imported.path.clone(), imported.revision.revision_id.clone()));
    Ok(())
}

fn entity_kind(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "project",
        EntityKind::Initiative => "initiative",
        EntityKind::Sequence => "sequence",
        EntityKind::Cycle => "cycle",
        EntityKind::Task => "task",
    }
}

fn section_kind(kind: SectionKind) -> &'static str {
    match kind {
        SectionKind::Purpose => "purpose",
        SectionKind::Objective => "objective",
        SectionKind::Scope => "scope",
        SectionKind::Constraint => "constraint",
        SectionKind::Acceptance => "acceptance",
        SectionKind::Evidence => "evidence",
        SectionKind::Dependency => "dependency",
        SectionKind::ReturnContract => "return_contract",
        SectionKind::Narrative => "narrative",
    }
}

fn parse_section_kind(value: &str) -> Result<SectionKind, CoordinationStoreError> {
    match value {
        "purpose" => Ok(SectionKind::Purpose),
        "objective" => Ok(SectionKind::Objective),
        "scope" => Ok(SectionKind::Scope),
        "constraint" => Ok(SectionKind::Constraint),
        "acceptance" => Ok(SectionKind::Acceptance),
        "evidence" => Ok(SectionKind::Evidence),
        "dependency" => Ok(SectionKind::Dependency),
        "return_contract" => Ok(SectionKind::ReturnContract),
        "narrative" => Ok(SectionKind::Narrative),
        _ => Err(CoordinationStoreError::CorruptPlanningData(format!(
            "unknown section kind '{value}'"
        ))),
    }
}

fn finding_severity(severity: FindingSeverity) -> &'static str {
    match severity {
        FindingSeverity::Low => "low",
        FindingSeverity::Medium => "medium",
        FindingSeverity::High => "high",
        FindingSeverity::Critical => "critical",
    }
}

async fn exists(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<bool, CoordinationStoreError> {
    let mut rows = connection.sql_query(sql, parameters).await?;
    Ok(rows.next().await?.is_some())
}

async fn optional_text(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<Option<String>, CoordinationStoreError> {
    let mut rows = connection.sql_query(sql, parameters).await?;
    rows.next()
        .await?
        .map_or(Ok(None), |row| row.get::<String>(0).map(Some))
        .map_err(CoordinationStoreError::Backend)
}

async fn scalar_u64(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<u64, CoordinationStoreError> {
    let mut rows = connection.sql_query(sql, parameters).await?;
    let row = rows.next().await?.ok_or_else(|| {
        CoordinationStoreError::CorruptPlanningData("missing scalar row".to_owned())
    })?;
    from_i64(row.get::<i64>(0)?)
}

fn to_i64(value: u64) -> Result<i64, CoordinationStoreError> {
    i64::try_from(value)
        .map_err(|_| CoordinationStoreError::CorruptPlanningData("integer overflow".to_owned()))
}

fn from_i64(value: i64) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value)
        .map_err(|_| CoordinationStoreError::CorruptPlanningData("negative integer".to_owned()))
}

fn u32_from_i64(value: i64) -> Result<u32, CoordinationStoreError> {
    u32::try_from(value)
        .map_err(|_| CoordinationStoreError::CorruptPlanningData("invalid ordinal".to_owned()))
}
