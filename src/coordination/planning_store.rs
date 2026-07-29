use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::sha256;

use super::{
    bootstrap::{BootstrapPacket, NormalizedBootstrapImport},
    document::{
        DocumentDraft, DocumentEditedEvent, DocumentError, EntityCreatedEvent,
        FindingRecordedEvent, NormalizedCreateEntity, NormalizedEditDocument,
        NormalizedPublishRevision, NormalizedPublishSnapshot, NormalizedRecordFinding,
        RevisionPublishedEvent, RevisionSnapshot, SectionSnapshot, SnapshotPublishedEvent,
    },
    domain::{
        Body, CanonicalRepositoryRoot, ContentDigest, DocumentId, DocumentRevisionId, EntityId,
        EventId, FindingId, FindingSeverity, NormalizedCommand, PlanningSnapshotId, RepositoryId,
        SectionId, SectionKind, Title, WorkspaceAllocationCursor, WorkspaceId,
        WorkspaceIncarnationId,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    renderer::validate_bootstrap_candidate,
    search::ValidatedProjectSnapshotRead,
    store::{AllocationHistoryRecord, CoordinationStoreError, insert_allocation_history},
};

#[cfg(test)]
use super::bootstrap::BootstrapDocument;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "planning_event", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PlanningEventPayload {
    EntityCreated(EntityCreatedEvent),
    DocumentEdited(DocumentEditedEvent),
    RevisionPublished(RevisionPublishedEvent),
    SnapshotPublished(SnapshotPublishedEvent),
    FindingRecorded(FindingRecordedEvent),
    BootstrapImported(BootstrapImportedEvent),
}

impl PlanningEventPayload {
    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        match self {
            Self::EntityCreated(event) => &event.workspace_id,
            Self::DocumentEdited(event) => &event.workspace_id,
            Self::RevisionPublished(event) => &event.workspace_id,
            Self::SnapshotPublished(event) => &event.workspace_id,
            Self::FindingRecorded(event) => &event.workspace_id,
            Self::BootstrapImported(event) => &event.workspace_id,
        }
    }

    pub(super) const fn subject_path(&self) -> &HierarchyPath {
        match self {
            Self::EntityCreated(event) => &event.path,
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
pub(super) struct BootstrapImportedEvent {
    workspace_id: WorkspaceId,
    repository_id: RepositoryId,
    repository_root: CanonicalRepositoryRoot,
    packet: BootstrapPacket,
    documents: Vec<ImportedDocument>,
    snapshot: SnapshotPublishedEvent,
}

const SNAPSHOT_DIGEST_FRAME: &[u8] = b"surgeist-agent:coordination:planning-snapshot:v1";

pub(super) async fn prepare_planning_event(
    connection: &Connection,
    command: &NormalizedCommand,
    anticipated_event_sequence: u64,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    match command {
        NormalizedCommand::CreateEntity(command) => prepare_entity(connection, command).await,
        NormalizedCommand::EditDocument(command) => {
            prepare_edit(connection, command, anticipated_event_sequence).await
        }
        NormalizedCommand::PublishRevision(command) => prepare_revision(connection, command).await,
        NormalizedCommand::PublishSnapshot(command) => prepare_snapshot(connection, command).await,
        NormalizedCommand::RecordFinding(command) => prepare_finding(connection, command).await,
        NormalizedCommand::BootstrapImport(command) => {
            prepare_bootstrap(connection, command, anticipated_event_sequence).await
        }
        NormalizedCommand::CreateWorkspace(_) | NormalizedCommand::RegisterProject(_) => {
            unreachable!("workspace and project commands are prepared by the base store")
        }
    }
}

async fn prepare_entity(
    connection: &Connection,
    command: &NormalizedCreateEntity,
) -> Result<PlanningEventPayload, CoordinationStoreError> {
    let parent_path = command
        .path()
        .parent()
        .ok_or(DocumentError::InvalidEntityKind)?;
    let parent_entity_id = entity_id(connection, command.workspace_id(), &parent_path).await?;
    Ok(PlanningEventPayload::EntityCreated(EntityCreatedEvent {
        workspace_id: command.workspace_id().clone(),
        entity_id: EntityId::generate(),
        parent_path,
        parent_entity_id,
        document_id: DocumentId::generate(),
        path: command.path().clone(),
        title: command.title().clone(),
    }))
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
        },
    ))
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
    validate_bootstrap_target(connection, command).await?;
    let repository_id = bootstrap_repository_id(connection, command).await?;
    let documents = build_imported_documents(command.packet(), anticipated_event_sequence)?;
    let snapshot = build_bootstrap_snapshot(command, &documents);
    validate_bootstrap_candidate(
        command.packet(),
        &ValidatedProjectSnapshotRead::from_validated_parts(
            snapshot.scope.clone(),
            snapshot.content_digest.clone(),
            documents
                .iter()
                .map(|document| document.revision.clone())
                .collect(),
        ),
    )?;
    Ok(PlanningEventPayload::BootstrapImported(
        BootstrapImportedEvent {
            workspace_id: command.workspace_id().clone(),
            repository_id,
            repository_root: command.repository_root().clone(),
            packet: command.packet().clone(),
            documents,
            snapshot,
        },
    ))
}

async fn bootstrap_repository_id(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<RepositoryId, CoordinationStoreError> {
    let mut rows = connection
        .query(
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
) -> Result<(), CoordinationStoreError> {
    if !exists(
        connection,
        "SELECT 1 FROM coordination_workspace_projection WHERE workspace_id = ? LIMIT 1",
        vec![Value::Text(command.workspace_id().to_string())],
    )
    .await?
    {
        return Err(CoordinationStoreError::UnknownWorkspace(
            command.workspace_id().clone(),
        ));
    }
    if exists(
        connection,
        "SELECT 1
         FROM coordination_entity_projection
         WHERE workspace_id = ? AND canonical_path = ?
         LIMIT 1",
        vec![
            Value::Text(command.workspace_id().to_string()),
            Value::Text(command.packet().project_path().to_string()),
        ],
    )
    .await?
    {
        return Err(CoordinationStoreError::DuplicateEntityPath(
            command.packet().project_path().clone(),
        ));
    }
    Ok(())
}

fn build_imported_documents(
    packet: &BootstrapPacket,
    anticipated_event_sequence: u64,
) -> Result<Vec<ImportedDocument>, CoordinationStoreError> {
    let mut source_documents = packet.documents().iter().collect::<Vec<_>>();
    source_documents.sort_by(|left, right| left.entity_path().cmp(right.entity_path()));
    let mut entity_ids = BTreeMap::new();
    let mut documents = Vec::with_capacity(source_documents.len());
    for source in source_documents {
        let entity_id = EntityId::generate();
        let parent_path = source.entity_path().parent();
        let parent_entity_id = parent_path
            .as_ref()
            .and_then(|parent| entity_ids.get(parent).cloned());
        let document_id = DocumentId::generate();
        let mut section_ids = Vec::with_capacity(source.sections().len());
        let mut sections = Vec::with_capacity(source.sections().len());
        for section in source.sections() {
            let section_id = SectionId::generate();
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
        entity_ids.insert(source.entity_path().clone(), entity_id.clone());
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

fn planning_snapshot_digest(
    scope: &HierarchyPath,
    revisions: &mut [(HierarchyPath, RevisionPath, ContentDigest)],
) -> ContentDigest {
    revisions
        .sort_by(|left, right| (&left.0, &left.1, &left.2).cmp(&(&right.0, &right.1, &right.2)));
    let mut framed = Vec::new();
    append_digest_part(&mut framed, SNAPSHOT_DIGEST_FRAME);
    append_digest_part(&mut framed, scope.to_string().as_bytes());
    framed.extend_from_slice(
        &u64::try_from(revisions.len())
            .unwrap_or(u64::MAX)
            .to_be_bytes(),
    );
    for (entity_path, revision_path, content_digest) in revisions {
        append_digest_part(&mut framed, entity_path.to_string().as_bytes());
        append_digest_part(&mut framed, revision_path.to_string().as_bytes());
        append_digest_part(&mut framed, content_digest.as_str().as_bytes());
    }
    ContentDigest::parse(sha256::digest_hex(&framed))
        .expect("sha256 helper emits a canonical digest")
}

fn append_digest_part(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&u64::try_from(value.len()).unwrap_or(u64::MAX).to_be_bytes());
    output.extend_from_slice(value);
}

pub(super) async fn apply_planning_event(
    connection: &Connection,
    payload: &PlanningEventPayload,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    match payload {
        PlanningEventPayload::EntityCreated(event) => {
            apply_entity(connection, event, event_sequence).await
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
        PlanningEventPayload::EntityCreated(event) => {
            insert_allocation_history(
                connection,
                &AllocationHistoryRecord {
                    workspace_id: &event.workspace_id,
                    incarnation,
                    entity_id: &event.entity_id,
                    parent_entity_id: Some(&event.parent_entity_id),
                    path: &event.path,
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

async fn apply_entity(
    connection: &Connection,
    event: &EntityCreatedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    validate_parent_identity(
        connection,
        &event.workspace_id,
        &event.path,
        &event.parent_path,
        &event.parent_entity_id,
        event_sequence,
    )
    .await?;
    insert_entity_document(
        connection,
        &event.workspace_id,
        &event.entity_id,
        Some(&event.parent_entity_id),
        &event.document_id,
        &event.path,
        &event.title,
        0,
        event_sequence,
    )
    .await
}

async fn apply_document_edit(
    connection: &Connection,
    event: &DocumentEditedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .execute(
            "UPDATE coordination_document_projection
             SET generation = ?, title = ?, last_sequence = ?
             WHERE document_id = ? AND workspace_id = ?",
            vec![
                Value::Integer(to_i64(event.draft.generation())?),
                Value::Text(event.draft.title().as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event.document_id.to_string()),
                Value::Text(event.workspace_id.to_string()),
            ],
        )
        .await?;
    connection
        .execute(
            "DELETE FROM coordination_document_sections WHERE document_id = ?",
            vec![Value::Text(event.document_id.to_string())],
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
    Ok(())
}

async fn apply_snapshot(
    connection: &Connection,
    event: &SnapshotPublishedEvent,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .execute(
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
            .execute(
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
        .execute(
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
    for document in &event.documents {
        match (&document.parent_path, &document.parent_entity_id) {
            (Some(parent_path), Some(parent_entity_id)) => {
                validate_parent_identity(
                    connection,
                    &event.workspace_id,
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
        insert_entity_document(
            connection,
            &event.workspace_id,
            &document.entity_id,
            document.parent_entity_id.as_ref(),
            &document.document_id,
            &document.path,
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
        .execute(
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
        .execute(
            "INSERT INTO coordination_project_repository_projection (
                project_entity_id, repository_id
             ) VALUES (?, ?)",
            vec![
                Value::Text(project.entity_id.to_string()),
                Value::Text(event.repository_id.to_string()),
            ],
        )
        .await?;
    apply_snapshot(connection, &event.snapshot, event_sequence).await?;
    connection
        .execute(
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

#[expect(
    clippy::too_many_arguments,
    reason = "one entity and its owned document are inserted atomically"
)]
async fn insert_entity_document(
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
    connection
        .execute(
            "INSERT INTO coordination_entity_projection (
                entity_id, workspace_id, kind, parent_entity_id, owner_key,
                canonical_path, numeric_code, title, archived, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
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
                Value::Text(title.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    connection
        .execute(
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
            .execute(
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
        .execute(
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
            .execute(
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
    Ok(())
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
        .query(
            "SELECT document.document_id, document.title, document.generation
             FROM coordination_entity_projection entity
             JOIN coordination_document_projection document
               ON document.entity_id = entity.entity_id
             WHERE entity.workspace_id = ? AND entity.canonical_path = ?
             LIMIT 1",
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
    let document_id = DocumentId::parse(row.get::<String>(0)?)?;
    let title = Title::normalize(row.get::<String>(1)?)?;
    let generation = from_i64(row.get::<i64>(2)?)?;
    let sections = load_draft_sections(connection, &document_id).await?;
    Ok((
        document_id,
        DocumentDraft::from_parts(title, generation, sections)?,
    ))
}

async fn load_draft_sections(
    connection: &Connection,
    document_id: &DocumentId,
) -> Result<Vec<SectionSnapshot>, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived, last_sequence
             FROM coordination_document_sections
             WHERE document_id = ?
             ORDER BY parent_section_id, ordinal, section_id",
            vec![Value::Text(document_id.to_string())],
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
        .query(
            "SELECT revision_id, document_id, entity_path, title, content_digest
             FROM coordination_document_revisions
             WHERE workspace_id = ? AND revision_path = ?
             LIMIT 1",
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
    let mut section_rows = connection
        .query(
            "SELECT section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived
             FROM coordination_revision_sections
             WHERE revision_id = ?
             ORDER BY parent_section_id, ordinal, section_id",
            vec![Value::Text(revision_id.to_string())],
        )
        .await?;
    let mut sections = Vec::new();
    while let Some(section) = section_rows.next().await? {
        sections.push(section_from_row(&section, false)?);
    }
    Ok(RevisionSnapshot {
        revision_id,
        document_id: DocumentId::parse(row.get::<String>(1)?)?,
        revision_path: path.clone(),
        entity_path: HierarchyPath::parse(&row.get::<String>(2)?)
            .map_err(super::domain::ModelError::from)?,
        title: Title::normalize(row.get::<String>(3)?)?,
        content_digest: ContentDigest::parse(row.get::<String>(4)?)?,
        sections,
    })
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

async fn entity_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<EntityId, CoordinationStoreError> {
    let value = optional_text(
        connection,
        "SELECT entity_id
         FROM coordination_entity_projection
         WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
         LIMIT 1",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(path.to_string()),
        ],
    )
    .await?
    .ok_or_else(|| CoordinationStoreError::UnknownEntity(path.clone()))?;
    EntityId::parse(value).map_err(CoordinationStoreError::Model)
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
        .query(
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

#[cfg(test)]
pub(super) fn validate_planning_replay(
    event_sequence: u64,
    command: &NormalizedCommand,
    payload: &PlanningEventPayload,
) -> Result<(), String> {
    match (command, payload) {
        (NormalizedCommand::CreateEntity(command), PlanningEventPayload::EntityCreated(event)) => {
            matches_replay(
                command.workspace_id() == &event.workspace_id
                    && command.path() == &event.path
                    && command.path().parent().as_ref() == Some(&event.parent_path)
                    && command.title() == &event.title,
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

#[cfg(test)]
fn matches_replay(matches: bool) -> Result<(), String> {
    if matches {
        Ok(())
    } else {
        Err("planning command does not match event payload".to_owned())
    }
}

#[cfg(test)]
fn validate_bootstrap_replay(
    event_sequence: u64,
    command: &NormalizedBootstrapImport,
    event: &BootstrapImportedEvent,
) -> Result<(), String> {
    if command.workspace_id() != &event.workspace_id
        || command.packet() != &event.packet
        || command.repository_root() != &event.repository_root
    {
        return Err("bootstrap command does not match stored import".to_owned());
    }
    let reparsed = event
        .packet
        .reparse_canonical()
        .map_err(|error| format!("bootstrap packet is not canonical: {error}"))?;
    if reparsed != event.packet {
        return Err("bootstrap packet fields diverge from canonical Markdown".to_owned());
    }

    let mut sources = reparsed.documents().iter().collect::<Vec<_>>();
    sources.sort_by(|left, right| left.entity_path().cmp(right.entity_path()));
    if sources.len() != event.documents.len() {
        return Err("bootstrap document set is incomplete".to_owned());
    }

    let mut state = BootstrapReplayValidation::with_capacity(sources.len());
    for (source, imported) in sources.into_iter().zip(&event.documents) {
        validate_imported_document(event_sequence, source, imported, &mut state)?;
    }

    let expected_digest =
        planning_snapshot_digest(event.packet.project_path(), &mut state.digest_selections);
    validate_bootstrap_candidate(
        &event.packet,
        &ValidatedProjectSnapshotRead::from_validated_parts(
            event.snapshot.scope.clone(),
            expected_digest.clone(),
            event
                .documents
                .iter()
                .map(|document| document.revision.clone())
                .collect(),
        ),
    )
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

#[cfg(test)]
struct BootstrapReplayValidation {
    entity_ids: BTreeSet<EntityId>,
    document_ids: BTreeSet<DocumentId>,
    revision_ids: BTreeSet<DocumentRevisionId>,
    section_ids: BTreeSet<SectionId>,
    entities_by_path: BTreeMap<HierarchyPath, EntityId>,
    digest_selections: Vec<(HierarchyPath, RevisionPath, ContentDigest)>,
    snapshot_selections: Vec<(HierarchyPath, DocumentRevisionId)>,
}

#[cfg(test)]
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

#[cfg(test)]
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
    if imported.parent_path != expected_parent_path || imported.parent_entity_id != expected_parent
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
    let mut rows = connection.query(sql, parameters).await?;
    Ok(rows.next().await?.is_some())
}

async fn optional_text(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<Option<String>, CoordinationStoreError> {
    let mut rows = connection.query(sql, parameters).await?;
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
    let mut rows = connection.query(sql, parameters).await?;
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
