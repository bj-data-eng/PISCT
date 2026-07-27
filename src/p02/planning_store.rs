use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use crate::sha256;

use super::{
    bootstrap::{BootstrapPacket, NormalizedBootstrapImport},
    document::{
        DocumentDraft, DocumentEditedEvent, DocumentError, EntityCreatedEvent,
        FindingRecordedEvent, NormalizedCreateEntity, NormalizedEditDocument,
        NormalizedPublishRevision, NormalizedPublishSnapshot, NormalizedRecordFinding,
        PlanningInvalidation, PlanningInvalidationTarget, RevisionPublishedEvent, RevisionSnapshot,
        SectionSnapshot, SnapshotPublishedEvent,
    },
    domain::{
        Body, ContentDigest, DocumentId, DocumentRevisionId, EntityId, FindingId, FindingSeverity,
        NormalizedCommand, PlanningSnapshotId, SectionId, SectionKind, Title, WorkspaceId,
    },
    path::{EntityKind, HierarchyPath, RevisionPath},
    store::P02StoreError,
};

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
    packet: BootstrapPacket,
    documents: Vec<ImportedDocument>,
    snapshot: SnapshotPublishedEvent,
}

#[derive(Serialize)]
struct CanonicalSnapshot<'a> {
    scope: &'a HierarchyPath,
    revisions: &'a [(HierarchyPath, RevisionPath, ContentDigest)],
}

#[derive(Serialize)]
struct BootstrapRevisionDigest {
    entity_path: HierarchyPath,
    revision_id: DocumentRevisionId,
    revision_path: RevisionPath,
    content_digest: ContentDigest,
}

#[derive(Serialize)]
struct BootstrapSnapshotDigest<'a> {
    scope: &'a HierarchyPath,
    revisions: &'a [BootstrapRevisionDigest],
}

pub(super) async fn prepare_planning_event(
    connection: &Connection,
    command: &NormalizedCommand,
    anticipated_event_sequence: u64,
) -> Result<PlanningEventPayload, P02StoreError> {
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
            unreachable!("legacy P02 commands are prepared by the base store")
        }
    }
}

async fn prepare_entity(
    connection: &Connection,
    command: &NormalizedCreateEntity,
) -> Result<PlanningEventPayload, P02StoreError> {
    let parent_path = command
        .path()
        .parent()
        .ok_or(DocumentError::InvalidEntityKind)?;
    let parent_entity_id = entity_id(connection, command.workspace_id(), &parent_path).await?;
    Ok(PlanningEventPayload::EntityCreated(EntityCreatedEvent {
        workspace_id: command.workspace_id().clone(),
        entity_id: EntityId::generate(),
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
) -> Result<PlanningEventPayload, P02StoreError> {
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
) -> Result<PlanningEventPayload, P02StoreError> {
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
         FROM p02_document_revisions
         WHERE document_id = ?",
        vec![Value::Text(document_id.to_string())],
    )
    .await?;
    let revision_path = RevisionPath::parse(&format!("{}/V{revision_number:02}", command.path()))
        .map_err(super::domain::ModelError::from)?;
    let revision_id = DocumentRevisionId::generate();
    let invalidations = planning_invalidations(connection, &document_id, &revision_id).await?;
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
            invalidations,
        },
    ))
}

async fn planning_invalidations(
    connection: &Connection,
    document_id: &DocumentId,
    replacement_revision_id: &DocumentRevisionId,
) -> Result<Vec<PlanningInvalidation>, P02StoreError> {
    let mut invalidations = Vec::new();
    let mut rows = connection
        .query(
            "SELECT finding.finding_id, prior.revision_id
             FROM p02_findings finding
             JOIN p02_snapshot_revisions selection
               ON selection.snapshot_id = finding.snapshot_id
              AND selection.revision_id = finding.revision_id
             JOIN p02_document_revisions prior
               ON prior.revision_id = selection.revision_id
             WHERE finding.invalidated_sequence IS NULL
               AND prior.document_id = ?
             ORDER BY finding.finding_id",
            vec![Value::Text(document_id.to_string())],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        invalidations.push(PlanningInvalidation {
            target_kind: PlanningInvalidationTarget::Finding,
            target_id: row.get::<String>(0)?,
            prior_revision_id: DocumentRevisionId::parse(row.get::<String>(1)?)?,
            replacement_revision_id: replacement_revision_id.clone(),
        });
    }
    let mut rows = connection
        .query(
            "SELECT evidence.evidence_id, prior.revision_id
             FROM p02_planning_review_evidence evidence
             JOIN p02_snapshot_revisions selection
               ON selection.snapshot_id = evidence.snapshot_id
             JOIN p02_document_revisions prior
               ON prior.revision_id = selection.revision_id
             WHERE evidence.invalidated_sequence IS NULL
               AND prior.document_id = ?
             ORDER BY evidence.evidence_id",
            vec![Value::Text(document_id.to_string())],
        )
        .await?;
    while let Some(row) = rows.next().await? {
        invalidations.push(PlanningInvalidation {
            target_kind: PlanningInvalidationTarget::ReviewEvidence,
            target_id: row.get::<String>(0)?,
            prior_revision_id: DocumentRevisionId::parse(row.get::<String>(1)?)?,
            replacement_revision_id: replacement_revision_id.clone(),
        });
    }
    Ok(invalidations)
}

async fn prepare_snapshot(
    connection: &Connection,
    command: &NormalizedPublishSnapshot,
) -> Result<PlanningEventPayload, P02StoreError> {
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
            return Err(P02StoreError::SnapshotOutsideScope(revision.revision_path));
        }
        if selected
            .insert(revision.entity_path.clone(), revision.revision_id.clone())
            .is_some()
        {
            return Err(P02StoreError::DuplicateSnapshotEntity(revision.entity_path));
        }
        let latest = scalar_u64(
            connection,
            "SELECT MAX(revision_number)
             FROM p02_document_revisions
             WHERE document_id = ?",
            vec![Value::Text(revision.document_id.to_string())],
        )
        .await?;
        if latest != u64::from(revision.revision_path.revision().get()) {
            return Err(P02StoreError::StaleRevision(revision.revision_path));
        }
        digest_selections.push((
            revision.entity_path,
            revision.revision_path,
            revision.content_digest,
        ));
    }
    let selected_paths = selected.keys().cloned().collect::<BTreeSet<_>>();
    if selected_paths != required_paths {
        return Err(P02StoreError::IncompleteSnapshot {
            required: required_paths.into_iter().collect(),
            selected: selected_paths.into_iter().collect(),
        });
    }
    digest_selections.sort_by(|left, right| left.0.cmp(&right.0));
    let digest = ContentDigest::parse(sha256::digest_hex(
        &serde_json::to_vec(&CanonicalSnapshot {
            scope: command.scope(),
            revisions: &digest_selections,
        })
        .expect("canonical snapshot serialization cannot fail"),
    ))
    .expect("sha256 helper emits a canonical digest");
    let existing_id = optional_text(
        connection,
        "SELECT snapshot_id
         FROM p02_planning_snapshots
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
) -> Result<PlanningEventPayload, P02StoreError> {
    let revision =
        load_revision_by_path(connection, command.workspace_id(), command.revision_path()).await?;
    let selected = exists(
        connection,
        "SELECT 1
         FROM p02_planning_snapshots snapshot
         JOIN p02_snapshot_revisions selection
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
        return Err(P02StoreError::FindingTargetMismatch);
    }
    if !revision
        .sections
        .iter()
        .any(|section| section.section_id() == command.section_id())
    {
        return Err(P02StoreError::FindingTargetMismatch);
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
) -> Result<PlanningEventPayload, P02StoreError> {
    validate_bootstrap_target(connection, command).await?;
    let documents = build_imported_documents(command.packet(), anticipated_event_sequence)?;
    let snapshot = build_bootstrap_snapshot(command, &documents);
    Ok(PlanningEventPayload::BootstrapImported(
        BootstrapImportedEvent {
            workspace_id: command.workspace_id().clone(),
            packet: command.packet().clone(),
            documents,
            snapshot,
        },
    ))
}

async fn validate_bootstrap_target(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<(), P02StoreError> {
    if !exists(
        connection,
        "SELECT 1 FROM p02_workspace_projection WHERE workspace_id = ? LIMIT 1",
        vec![Value::Text(command.workspace_id().to_string())],
    )
    .await?
    {
        return Err(P02StoreError::UnknownWorkspace(
            command.workspace_id().clone(),
        ));
    }
    if exists(
        connection,
        "SELECT 1
         FROM p02_entity_projection
         WHERE workspace_id = ? AND canonical_path = ?
         LIMIT 1",
        vec![
            Value::Text(command.workspace_id().to_string()),
            Value::Text(command.packet().project_path().to_string()),
        ],
    )
    .await?
    {
        return Err(P02StoreError::DuplicateEntityPath(
            command.packet().project_path().clone(),
        ));
    }
    Ok(())
}

fn build_imported_documents(
    packet: &BootstrapPacket,
    anticipated_event_sequence: u64,
) -> Result<Vec<ImportedDocument>, P02StoreError> {
    let mut source_documents = packet.documents().iter().collect::<Vec<_>>();
    source_documents.sort_by(|left, right| left.entity_path().cmp(right.entity_path()));
    let mut entity_ids = BTreeMap::new();
    let mut documents = Vec::with_capacity(source_documents.len());
    for source in source_documents {
        let entity_id = EntityId::generate();
        let parent_entity_id = source
            .entity_path()
            .parent()
            .and_then(|parent| entity_ids.get(&parent).cloned());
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
    let revisions = documents
        .iter()
        .map(|document| BootstrapRevisionDigest {
            entity_path: document.path.clone(),
            revision_id: document.revision.revision_id.clone(),
            revision_path: document.revision.revision_path.clone(),
            content_digest: document.revision.content_digest.clone(),
        })
        .collect::<Vec<_>>();
    let snapshot_digest = ContentDigest::parse(sha256::digest_hex(
        &serde_json::to_vec(&BootstrapSnapshotDigest {
            scope: command.packet().project_path(),
            revisions: &revisions,
        })
        .expect("bootstrap snapshot serialization cannot fail"),
    ))
    .expect("sha256 helper emits a canonical digest");
    SnapshotPublishedEvent {
        workspace_id: command.workspace_id().clone(),
        snapshot_id: PlanningSnapshotId::generate(),
        scope: command.packet().project_path().clone(),
        content_digest: snapshot_digest,
        revisions: revisions
            .into_iter()
            .map(|revision| (revision.entity_path, revision.revision_id))
            .collect(),
    }
}

pub(super) async fn apply_planning_event(
    connection: &Connection,
    payload: &PlanningEventPayload,
    event_sequence: u64,
) -> Result<(), P02StoreError> {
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

async fn apply_entity(
    connection: &Connection,
    event: &EntityCreatedEvent,
    event_sequence: u64,
) -> Result<(), P02StoreError> {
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
) -> Result<(), P02StoreError> {
    connection
        .execute(
            "UPDATE p02_document_projection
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
            "DELETE FROM p02_document_sections WHERE document_id = ?",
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
) -> Result<(), P02StoreError> {
    insert_revision(
        connection,
        &event.workspace_id,
        &event.revision,
        event_sequence,
    )
    .await?;
    for invalidation in &event.invalidations {
        connection
            .execute(
                "INSERT OR IGNORE INTO p02_planning_dependency_invalidations (
                    target_kind, target_id, prior_revision_id, replacement_revision_id,
                    invalidated_sequence
                 ) VALUES (?, ?, ?, ?, ?)",
                vec![
                    Value::Text(invalidation.target_kind.as_str().to_owned()),
                    Value::Text(invalidation.target_id.clone()),
                    Value::Text(invalidation.prior_revision_id.to_string()),
                    Value::Text(invalidation.replacement_revision_id.to_string()),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
        let (table, id_column) = match invalidation.target_kind {
            PlanningInvalidationTarget::Finding => ("p02_findings", "finding_id"),
            PlanningInvalidationTarget::ReviewEvidence => {
                ("p02_planning_review_evidence", "evidence_id")
            }
        };
        connection
            .execute(
                &format!(
                    "UPDATE {table}
                     SET invalidated_sequence = ?
                     WHERE {id_column} = ? AND invalidated_sequence IS NULL"
                ),
                vec![
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Text(invalidation.target_id.clone()),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn apply_snapshot(
    connection: &Connection,
    event: &SnapshotPublishedEvent,
    event_sequence: u64,
) -> Result<(), P02StoreError> {
    connection
        .execute(
            "INSERT OR IGNORE INTO p02_planning_snapshots (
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
                "INSERT OR IGNORE INTO p02_snapshot_revisions (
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
) -> Result<(), P02StoreError> {
    connection
        .execute(
            "INSERT OR IGNORE INTO p02_findings (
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
) -> Result<(), P02StoreError> {
    for document in &event.documents {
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
    apply_snapshot(connection, &event.snapshot, event_sequence).await?;
    connection
        .execute(
            "INSERT OR IGNORE INTO p02_bootstrap_packets (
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
) -> Result<(), P02StoreError> {
    connection
        .execute(
            "INSERT INTO p02_entity_projection (
                entity_id, workspace_id, kind, parent_entity_id, canonical_path,
                numeric_code, title, archived, last_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?)",
            vec![
                Value::Text(entity_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(entity_kind(path.kind()).to_owned()),
                parent_entity_id.map_or(Value::Null, |id| Value::Text(id.to_string())),
                Value::Text(path.to_string()),
                Value::Integer(i64::from(path.numeric_code().get())),
                Value::Text(title.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    connection
        .execute(
            "INSERT INTO p02_document_projection (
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
) -> Result<(), P02StoreError> {
    for section in sections {
        connection
            .execute(
                "INSERT INTO p02_document_sections (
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
) -> Result<(), P02StoreError> {
    connection
        .execute(
            "INSERT OR IGNORE INTO p02_document_revisions (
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
                "INSERT OR IGNORE INTO p02_revision_sections (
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
) -> Result<Vec<Value>, P02StoreError> {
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
) -> Result<(DocumentId, DocumentDraft), P02StoreError> {
    let mut rows = connection
        .query(
            "SELECT document.document_id, document.title, document.generation
             FROM p02_entity_projection entity
             JOIN p02_document_projection document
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
        .ok_or_else(|| P02StoreError::UnknownEntity(path.clone()))?;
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
) -> Result<Vec<SectionSnapshot>, P02StoreError> {
    let mut rows = connection
        .query(
            "SELECT section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived, last_sequence
             FROM p02_document_sections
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
) -> Result<RevisionSnapshot, P02StoreError> {
    let mut rows = connection
        .query(
            "SELECT revision_id, document_id, entity_path, title, content_digest
             FROM p02_document_revisions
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
        .ok_or_else(|| P02StoreError::UnknownRevision(path.clone()))?;
    let revision_id = DocumentRevisionId::parse(row.get::<String>(0)?)?;
    let mut section_rows = connection
        .query(
            "SELECT section_id, parent_section_id, ordinal, heading, body,
                    section_kind, archived
             FROM p02_revision_sections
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
) -> Result<SectionSnapshot, P02StoreError> {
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
) -> Result<EntityId, P02StoreError> {
    let value = optional_text(
        connection,
        "SELECT entity_id
         FROM p02_entity_projection
         WHERE workspace_id = ? AND canonical_path = ? AND archived = 0
         LIMIT 1",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(path.to_string()),
        ],
    )
    .await?
    .ok_or_else(|| P02StoreError::UnknownEntity(path.clone()))?;
    EntityId::parse(value).map_err(P02StoreError::Model)
}

async fn scoped_active_entity_paths(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    scope: &HierarchyPath,
) -> Result<BTreeSet<HierarchyPath>, P02StoreError> {
    let mut rows = connection
        .query(
            "SELECT canonical_path
             FROM p02_entity_projection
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
        return Err(P02StoreError::UnknownEntity(scope.clone()));
    }
    Ok(paths)
}

pub(super) fn validate_planning_replay(
    command: &NormalizedCommand,
    payload: &PlanningEventPayload,
) -> bool {
    match (command, payload) {
        (NormalizedCommand::CreateEntity(command), PlanningEventPayload::EntityCreated(event)) => {
            command.workspace_id() == &event.workspace_id
                && command.path() == &event.path
                && command.title() == &event.title
        }
        (NormalizedCommand::EditDocument(command), PlanningEventPayload::DocumentEdited(event)) => {
            command.workspace_id() == &event.workspace_id && command.path() == &event.path
        }
        (
            NormalizedCommand::PublishRevision(command),
            PlanningEventPayload::RevisionPublished(event),
        ) => {
            command.workspace_id() == &event.workspace_id
                && command.path() == &event.revision.entity_path
        }
        (
            NormalizedCommand::PublishSnapshot(command),
            PlanningEventPayload::SnapshotPublished(event),
        ) => command.workspace_id() == &event.workspace_id && command.scope() == &event.scope,
        (
            NormalizedCommand::RecordFinding(command),
            PlanningEventPayload::FindingRecorded(event),
        ) => {
            command.workspace_id() == &event.workspace_id
                && command.snapshot_id() == &event.snapshot_id
                && command.section_id() == &event.section_id
        }
        (
            NormalizedCommand::BootstrapImport(command),
            PlanningEventPayload::BootstrapImported(event),
        ) => command.workspace_id() == &event.workspace_id && command.packet() == &event.packet,
        _ => false,
    }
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

fn parse_section_kind(value: &str) -> Result<SectionKind, P02StoreError> {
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
        _ => Err(P02StoreError::CorruptPlanningData(format!(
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
) -> Result<bool, P02StoreError> {
    let mut rows = connection.query(sql, parameters).await?;
    Ok(rows.next().await?.is_some())
}

async fn optional_text(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<Option<String>, P02StoreError> {
    let mut rows = connection.query(sql, parameters).await?;
    rows.next()
        .await?
        .map_or(Ok(None), |row| row.get::<String>(0).map(Some))
        .map_err(P02StoreError::Backend)
}

async fn scalar_u64(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<u64, P02StoreError> {
    let mut rows = connection.query(sql, parameters).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| P02StoreError::CorruptPlanningData("missing scalar row".to_owned()))?;
    from_i64(row.get::<i64>(0)?)
}

fn to_i64(value: u64) -> Result<i64, P02StoreError> {
    i64::try_from(value)
        .map_err(|_| P02StoreError::CorruptPlanningData("integer overflow".to_owned()))
}

fn from_i64(value: i64) -> Result<u64, P02StoreError> {
    u64::try_from(value)
        .map_err(|_| P02StoreError::CorruptPlanningData("negative integer".to_owned()))
}

fn u32_from_i64(value: i64) -> Result<u32, P02StoreError> {
    u32::try_from(value)
        .map_err(|_| P02StoreError::CorruptPlanningData("invalid ordinal".to_owned()))
}
