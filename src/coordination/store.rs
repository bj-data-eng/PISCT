use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, OwnedMutexGuard};
use turso::{Builder, Connection, Database, Error as TursoError, Value};

use super::{
    bootstrap::BootstrapError,
    document::DocumentError,
    domain::{
        CanonicalRepositoryRoot, CommandId, ContentDigest, DocumentId, EntityId, EventId,
        ModelError, NormalizedCommand, NormalizedCreateWorkspace, PlanningSnapshotId, RepositoryId,
        Title, WorkspaceId, WorkspaceIncarnationId,
    },
    git_journal::GitJournalError,
    path::HierarchyPath,
    planning_store::{PlanningEventPayload, apply_planning_event, prepare_planning_event},
    schema::{SCHEMA, SCHEMA_IDENTITY},
};

#[cfg(test)]
use super::{
    git_journal::{apply_snapshot as apply_git_snapshot, reduce_events as reduce_git_events},
    planning_store::validate_planning_replay,
};

#[derive(Debug)]
pub enum CoordinationStoreError {
    InvalidPath(PathBuf),
    CreateDirectory {
        path: PathBuf,
        source: std::io::Error,
    },
    Backend(TursoError),
    Serialize(serde_json::Error),
    Model(ModelError),
    UnsupportedSchema {
        found: Vec<String>,
    },
    SchemaIdentityMismatch {
        found: Option<String>,
    },
    CorruptLedger {
        sequence: u64,
        reason: String,
    },
    UnknownWorkspace(WorkspaceId),
    StaleWorkspace {
        workspace_id: WorkspaceId,
        expected: u64,
        actual: u64,
    },
    IdempotencyConflict {
        command_id: CommandId,
    },
    DuplicateEntityPath(HierarchyPath),
    UnknownEntity(HierarchyPath),
    UnknownRevision(super::path::RevisionPath),
    SnapshotOutsideScope(super::path::RevisionPath),
    DuplicateSnapshotEntity(HierarchyPath),
    StaleRevision(super::path::RevisionPath),
    IncompleteSnapshot {
        required: Vec<HierarchyPath>,
        selected: Vec<HierarchyPath>,
    },
    FindingTargetMismatch,
    CorruptPlanningData(String),
    InvalidSearchBound(&'static str),
    #[cfg(test)]
    UnknownFinding(super::domain::FindingId),
    UnknownSnapshot(HierarchyPath),
    ProjectSnapshotRequired(HierarchyPath),
    MissingSnapshotRevision(HierarchyPath),
    SnapshotDigestMismatch {
        expected: super::domain::ContentDigest,
        observed: super::domain::ContentDigest,
    },
    RevisionDigestMismatch {
        revision: super::path::RevisionPath,
        expected: super::domain::ContentDigest,
        observed: super::domain::ContentDigest,
    },
    Document(DocumentError),
    Bootstrap(BootstrapError),
    ProjectionMismatch {
        expected_workspace_sequence: u64,
        observed_workspace_sequence: u64,
    },
    GitJournal(GitJournalError),
}

impl fmt::Display for CoordinationStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => {
                write!(
                    formatter,
                    "coordination database path is not UTF-8: {}",
                    path.display()
                )
            }
            Self::CreateDirectory { path, source } => {
                write!(formatter, "cannot create {}: {source}", path.display())
            }
            Self::Backend(error) => {
                write!(formatter, "coordination Turso operation failed: {error}")
            }
            Self::Serialize(error) => {
                write!(formatter, "coordination serialization failed: {error}")
            }
            Self::Model(error) => error.fmt(formatter),
            Self::UnsupportedSchema { found } => {
                write!(
                    formatter,
                    "database is not the exact coordination schema: {found:?}"
                )
            }
            Self::SchemaIdentityMismatch { found } => {
                write!(
                    formatter,
                    "database coordination schema identity is invalid: {found:?}"
                )
            }
            Self::CorruptLedger { sequence, reason } => {
                write!(
                    formatter,
                    "coordination event {sequence} is corrupt: {reason}"
                )
            }
            Self::UnknownWorkspace(workspace_id) => {
                write!(formatter, "workspace '{workspace_id}' does not exist")
            }
            Self::StaleWorkspace {
                workspace_id,
                expected,
                actual,
            } => write!(
                formatter,
                "workspace '{workspace_id}' changed: expected {expected}, current sequence is {actual}"
            ),
            Self::IdempotencyConflict { command_id } => write!(
                formatter,
                "command '{command_id}' was already accepted with a different payload"
            ),
            Self::DuplicateEntityPath(path) => {
                write!(formatter, "hierarchy path '{path}' already exists")
            }
            Self::UnknownEntity(path) => {
                write!(formatter, "hierarchy entity '{path}' does not exist")
            }
            Self::UnknownRevision(path) => {
                write!(formatter, "document revision '{path}' does not exist")
            }
            Self::SnapshotOutsideScope(path) => {
                write!(
                    formatter,
                    "document revision '{path}' is outside snapshot scope"
                )
            }
            Self::DuplicateSnapshotEntity(path) => {
                write!(
                    formatter,
                    "snapshot selects more than one revision for '{path}'"
                )
            }
            Self::StaleRevision(path) => {
                write!(formatter, "document revision '{path}' is not current")
            }
            Self::IncompleteSnapshot { required, selected } => write!(
                formatter,
                "snapshot selection is incomplete: required {required:?}, selected {selected:?}"
            ),
            Self::FindingTargetMismatch => formatter
                .write_str("planning finding target is not an exact selected revision section"),
            Self::CorruptPlanningData(reason) => {
                write!(
                    formatter,
                    "coordination planning projection is corrupt: {reason}"
                )
            }
            Self::InvalidSearchBound(field) => {
                write!(formatter, "document search {field} is outside its bound")
            }
            #[cfg(test)]
            Self::UnknownFinding(finding_id) => {
                write!(formatter, "planning finding '{finding_id}' does not exist")
            }
            Self::UnknownSnapshot(scope) => {
                write!(formatter, "planning snapshot for '{scope}' does not exist")
            }
            Self::ProjectSnapshotRequired(_)
            | Self::MissingSnapshotRevision(_)
            | Self::SnapshotDigestMismatch { .. }
            | Self::RevisionDigestMismatch { .. } => format_snapshot_error(self, formatter),
            Self::Document(error) => error.fmt(formatter),
            Self::Bootstrap(error) => error.fmt(formatter),
            Self::ProjectionMismatch {
                expected_workspace_sequence,
                observed_workspace_sequence,
            } => write!(
                formatter,
                "projection sequence mismatch: expected {expected_workspace_sequence}, observed {observed_workspace_sequence}"
            ),
            Self::GitJournal(error) => error.fmt(formatter),
        }
    }
}

fn format_snapshot_error(
    error: &CoordinationStoreError,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    match error {
        CoordinationStoreError::ProjectSnapshotRequired(scope) => {
            write!(
                formatter,
                "generated planning snapshot scope '{scope}' is not a project"
            )
        }
        CoordinationStoreError::MissingSnapshotRevision(path) => {
            write!(
                formatter,
                "planning snapshot selection for '{path}' has no immutable revision"
            )
        }
        CoordinationStoreError::SnapshotDigestMismatch { expected, observed } => write!(
            formatter,
            "planning snapshot digest is corrupt: expected {}, observed {}",
            expected.as_str(),
            observed.as_str()
        ),
        CoordinationStoreError::RevisionDigestMismatch {
            revision,
            expected,
            observed,
        } => write!(
            formatter,
            "document revision '{revision}' digest is corrupt: expected {}, observed {}",
            expected.as_str(),
            observed.as_str()
        ),
        _ => unreachable!("only snapshot errors are delegated to this formatter"),
    }
}

impl std::error::Error for CoordinationStoreError {}

impl From<TursoError> for CoordinationStoreError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<GitJournalError> for CoordinationStoreError {
    fn from(error: GitJournalError) -> Self {
        Self::GitJournal(error)
    }
}

impl From<serde_json::Error> for CoordinationStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

impl From<ModelError> for CoordinationStoreError {
    fn from(error: ModelError) -> Self {
        Self::Model(error)
    }
}

impl From<DocumentError> for CoordinationStoreError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<BootstrapError> for CoordinationStoreError {
    fn from(error: BootstrapError) -> Self {
        Self::Bootstrap(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoredEventKind {
    WorkspaceCreated,
    ProjectRegistered,
    EntityCreated,
    DocumentEdited,
    RevisionPublished,
    SnapshotPublished,
    FindingRecorded,
    BootstrapImported,
}

impl StoredEventKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::WorkspaceCreated => "workspace_created",
            Self::ProjectRegistered => "project_registered",
            Self::EntityCreated => "entity_created",
            Self::DocumentEdited => "document_edited",
            Self::RevisionPublished => "revision_published",
            Self::SnapshotPublished => "snapshot_published",
            Self::FindingRecorded => "finding_recorded",
            Self::BootstrapImported => "bootstrap_imported",
        }
    }

    fn parse(value: &str, sequence: u64) -> Result<Self, CoordinationStoreError> {
        match value {
            "workspace_created" => Ok(Self::WorkspaceCreated),
            "project_registered" => Ok(Self::ProjectRegistered),
            "entity_created" => Ok(Self::EntityCreated),
            "document_edited" => Ok(Self::DocumentEdited),
            "revision_published" => Ok(Self::RevisionPublished),
            "snapshot_published" => Ok(Self::SnapshotPublished),
            "finding_recorded" => Ok(Self::FindingRecorded),
            "bootstrap_imported" => Ok(Self::BootstrapImported),
            _ => Err(CoordinationStoreError::CorruptLedger {
                sequence,
                reason: format!("unknown event kind '{value}'"),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum StoredEventPayload {
    WorkspaceCreated {
        workspace_id: WorkspaceId,
        title: Title,
        workspace_key: Title,
        incarnation: WorkspaceIncarnationId,
        canonical_repository: CanonicalRepositoryRoot,
    },
    ProjectRegistered {
        workspace_id: WorkspaceId,
        entity_id: EntityId,
        document_id: DocumentId,
        path: HierarchyPath,
        title: Title,
        repository_id: RepositoryId,
        repository_root: CanonicalRepositoryRoot,
    },
    Planning(PlanningEventPayload),
}

impl StoredEventPayload {
    const fn kind(&self) -> StoredEventKind {
        match self {
            Self::WorkspaceCreated { .. } => StoredEventKind::WorkspaceCreated,
            Self::ProjectRegistered { .. } => StoredEventKind::ProjectRegistered,
            Self::Planning(payload) => match payload {
                PlanningEventPayload::EntityCreated(_) => StoredEventKind::EntityCreated,
                PlanningEventPayload::DocumentEdited(_) => StoredEventKind::DocumentEdited,
                PlanningEventPayload::RevisionPublished(_) => StoredEventKind::RevisionPublished,
                PlanningEventPayload::SnapshotPublished(_) => StoredEventKind::SnapshotPublished,
                PlanningEventPayload::FindingRecorded(_) => StoredEventKind::FindingRecorded,
                PlanningEventPayload::BootstrapImported(_) => StoredEventKind::BootstrapImported,
            },
        }
    }

    fn subject_path(&self) -> Option<&HierarchyPath> {
        match self {
            Self::WorkspaceCreated { .. } => None,
            Self::ProjectRegistered { path, .. } => Some(path),
            Self::Planning(payload) => Some(payload.subject_path()),
        }
    }

    #[cfg(test)]
    const fn workspace_id(&self) -> &WorkspaceId {
        match self {
            Self::WorkspaceCreated { workspace_id, .. }
            | Self::ProjectRegistered { workspace_id, .. } => workspace_id,
            Self::Planning(payload) => payload.workspace_id(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredEvent {
    sequence: u64,
    workspace_sequence: u64,
    event_id: EventId,
    workspace_id: WorkspaceId,
    command_id: CommandId,
    kind: StoredEventKind,
    subject_path: Option<HierarchyPath>,
}

impl StoredEvent {
    #[must_use]
    pub const fn workspace_sequence(&self) -> u64 {
        self.workspace_sequence
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandResult {
    event: StoredEvent,
}

impl CommandResult {
    #[must_use]
    pub const fn event(&self) -> &StoredEvent {
        &self.event
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectProjection {
    path: HierarchyPath,
    title: Title,
    repository_root: CanonicalRepositoryRoot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceProjection {
    workspace_id: WorkspaceId,
    title: Title,
    last_workspace_sequence: u64,
    projects: Vec<ProjectProjection>,
}

impl WorkspaceProjection {
    pub(super) const fn workspace_id(&self) -> &WorkspaceId {
        &self.workspace_id
    }

    #[must_use]
    pub fn projects(&self) -> &[ProjectProjection] {
        &self.projects
    }
}

impl ProjectProjection {
    #[must_use]
    pub const fn path(&self) -> &HierarchyPath {
        &self.path
    }

    #[cfg(test)]
    #[must_use]
    pub const fn repository_root(&self) -> &CanonicalRepositoryRoot {
        &self.repository_root
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectionSnapshot {
    workspaces: Vec<WorkspaceProjection>,
}

impl ProjectionSnapshot {
    #[cfg(test)]
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, CoordinationStoreError> {
        serde_json::to_vec(self).map_err(CoordinationStoreError::Serialize)
    }

    #[must_use]
    pub fn workspaces(&self) -> &[WorkspaceProjection] {
        &self.workspaces
    }
}

#[derive(Clone)]
pub(super) struct CoordinationStore {
    pub(super) database: Database,
    pub(super) writer: Arc<Mutex<()>>,
    planning_transitions: Arc<Mutex<()>>,
    repository_mutations: Arc<Mutex<BTreeMap<String, Arc<Mutex<()>>>>>,
}

impl fmt::Debug for CoordinationStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CoordinationStore")
            .finish_non_exhaustive()
    }
}

impl CoordinationStore {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, CoordinationStoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| {
                CoordinationStoreError::CreateDirectory {
                    path: parent.to_path_buf(),
                    source,
                }
            })?;
        }
        let path_text = path
            .to_str()
            .ok_or_else(|| CoordinationStoreError::InvalidPath(path.to_path_buf()))?;
        let database = Builder::new_local(path_text).build().await?;
        Self::initialize(database).await
    }

    pub async fn open_memory() -> Result<Self, CoordinationStoreError> {
        let database = Builder::new_local(":memory:").build().await?;
        Self::initialize(database).await
    }

    async fn initialize(database: Database) -> Result<Self, CoordinationStoreError> {
        let connection = database.connect()?;
        let found_schema = schema_description(&connection).await?;
        if found_schema.is_empty() {
            let mut connection = database.connect()?;
            let transaction = connection
                .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
                .await?;
            transaction.execute_batch(SCHEMA).await?;
            transaction.commit().await?;
        } else {
            let expected_schema = compiled_schema_description().await?;
            if found_schema != expected_schema {
                return Err(CoordinationStoreError::UnsupportedSchema {
                    found: found_schema.iter().map(SchemaObject::diagnostic).collect(),
                });
            }
            let identity = schema_identity(&connection).await?;
            if identity.as_deref() != Some(SCHEMA_IDENTITY) {
                return Err(CoordinationStoreError::SchemaIdentityMismatch { found: identity });
            }
        }
        Ok(Self {
            database,
            writer: Arc::new(Mutex::new(())),
            planning_transitions: Arc::new(Mutex::new(())),
            repository_mutations: Arc::new(Mutex::new(BTreeMap::new())),
        })
    }

    pub(super) async fn planning_transition_guard(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.planning_transitions).lock_owned().await
    }

    pub(super) async fn repository_mutation_guard(
        &self,
        repository_directory: &str,
    ) -> OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.repository_mutations.lock().await;
            Arc::clone(
                locks
                    .entry(repository_directory.to_owned())
                    .or_insert_with(|| Arc::new(Mutex::new(()))),
            )
        };
        lock.lock_owned().await
    }

    pub async fn execute(
        &self,
        command: &NormalizedCommand,
    ) -> Result<CommandResult, CoordinationStoreError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        let result = execute_in_transaction(&transaction, command).await;
        match result {
            Ok(result) => {
                transaction.commit().await?;
                Ok(result)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }

    pub(super) async fn ensure_repository_workspace(
        &self,
        command: &NormalizedCreateWorkspace,
    ) -> Result<WorkspaceId, CoordinationStoreError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        if let Some(workspace_id) =
            workspace_id_for_repository(&transaction, command.canonical_repository()).await?
        {
            transaction.commit().await?;
            return Ok(workspace_id);
        }
        let workspace_id = command.workspace_id().clone();
        let normalized = NormalizedCommand::CreateWorkspace(command.clone());
        let result = execute_in_transaction(&transaction, &normalized).await;
        match result {
            Ok(_) => {
                transaction.commit().await?;
                Ok(workspace_id)
            }
            Err(error) => {
                transaction.rollback().await?;
                Err(error)
            }
        }
    }
}

pub(super) async fn execute_in_transaction(
    transaction: &Connection,
    command: &NormalizedCommand,
) -> Result<CommandResult, CoordinationStoreError> {
    let command_json = serde_json::to_string(command)?;
    if let Some(result) = idempotent_result(transaction, command, &command_json).await? {
        return Ok(result);
    }

    let actual_sequence = workspace_sequence(transaction, command.workspace_id()).await?;
    if actual_sequence != command.expected_workspace_sequence() {
        return Err(CoordinationStoreError::StaleWorkspace {
            workspace_id: command.workspace_id().clone(),
            expected: command.expected_workspace_sequence(),
            actual: actual_sequence,
        });
    }

    let anticipated_event_sequence = scalar_u64(
        transaction,
        "SELECT COALESCE(MAX(sequence), 0) + 1 FROM coordination_events",
        Vec::new(),
    )
    .await?;
    let payload = prepare_payload(transaction, command, anticipated_event_sequence).await?;
    let workspace_sequence = actual_sequence + 1;
    let event_id = EventId::generate();
    transaction
        .execute(
            "INSERT INTO coordination_events (
                event_id, workspace_sequence, workspace_id, command_id, kind,
                subject_path, command_json, payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(command.workspace_id().to_string()),
                Value::Text(command.command_id().to_string()),
                Value::Text(payload.kind().as_str().to_owned()),
                payload
                    .subject_path()
                    .map_or(Value::Null, |path| Value::Text(path.to_string())),
                Value::Text(command_json.clone()),
                Value::Text(serde_json::to_string(&payload)?),
            ],
        )
        .await?;
    let event_sequence = u64::try_from(transaction.last_insert_rowid()).map_err(|_| {
        CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "negative event sequence".to_owned(),
        }
    })?;
    if event_sequence != anticipated_event_sequence {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!(
                "allocated event sequence differs from anticipated sequence {anticipated_event_sequence}"
            ),
        });
    }

    apply_payload(transaction, &payload, workspace_sequence, event_sequence).await?;

    transaction
        .execute(
            "INSERT INTO coordination_command_receipts (
                workspace_id, command_id, command_json, event_sequence, workspace_sequence
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(command.workspace_id().to_string()),
                Value::Text(command.command_id().to_string()),
                Value::Text(command_json),
                Value::Integer(to_i64(event_sequence)?),
                Value::Integer(to_i64(workspace_sequence)?),
            ],
        )
        .await?;

    Ok(CommandResult {
        event: StoredEvent {
            sequence: event_sequence,
            workspace_sequence,
            event_id,
            workspace_id: command.workspace_id().clone(),
            command_id: command.command_id().clone(),
            kind: payload.kind(),
            subject_path: payload.subject_path().cloned(),
        },
    })
}

pub(super) async fn published_snapshot_for_result(
    connection: &Connection,
    result: &CommandResult,
) -> Result<(PlanningSnapshotId, ContentDigest), CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT payload_json FROM coordination_events WHERE sequence = ? LIMIT 1",
            vec![Value::Integer(to_i64(result.event.sequence)?)],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: result.event.sequence,
            reason: "snapshot command result references a missing event".into(),
        })?;
    let payload: StoredEventPayload = serde_json::from_str(&row.get::<String>(0)?)?;
    let StoredEventPayload::Planning(PlanningEventPayload::SnapshotPublished(snapshot)) = payload
    else {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: result.event.sequence,
            reason: "snapshot command result references a non-snapshot event".into(),
        });
    };
    Ok((snapshot.snapshot_id, snapshot.content_digest))
}

impl CoordinationStore {
    pub async fn snapshot(&self) -> Result<ProjectionSnapshot, CoordinationStoreError> {
        projection_snapshot(&self.database).await
    }

    #[cfg(test)]
    pub async fn rebuild_projections(&self) -> Result<(), CoordinationStoreError> {
        let _writer = self.writer.lock().await;
        let events = read_all_events(&self.database).await?;
        let git_projection = reduce_git_events(&self.database).await?;
        let role_events = super::lifecycle::read_role_events(&self.database)
            .await
            .map_err(|error| CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: error.to_string(),
            })?;
        let mut connection = self.database.connect()?;
        let transaction = connection
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
            .await?;
        transaction
            .execute_batch(
                "DELETE FROM coordination_findings;
                 DELETE FROM coordination_verification_runs;
                 DELETE FROM coordination_role_assignment_context;
                 DELETE FROM coordination_action_dependencies;
                 DELETE FROM coordination_action_projection;
                 DELETE FROM coordination_lifecycle_decisions;
                 DELETE FROM coordination_project_planning_projection;
                 DELETE FROM coordination_workspace_runtime;
                 DELETE FROM coordination_role_projection_metadata;
                 DELETE FROM coordination_publication_attestations;
                 DELETE FROM coordination_git_operation_files;
                 DELETE FROM coordination_git_operations;
                 DELETE FROM coordination_git_span_commits;
                 DELETE FROM coordination_git_spans;
                 DELETE FROM coordination_assignments;
                 DELETE FROM coordination_git_bases;
                 DELETE FROM coordination_git_worktrees;
                 DELETE FROM coordination_document_sections;
                 DELETE FROM coordination_project_repository_projection;
                 DELETE FROM coordination_document_projection;
                 DELETE FROM coordination_entity_projection;
                 DELETE FROM coordination_repository_projection;
                 DELETE FROM coordination_projection_metadata;
                 DELETE FROM coordination_workspace_projection;",
            )
            .await?;
        for event in events {
            apply_payload(
                &transaction,
                &event.payload,
                event.envelope.workspace_sequence,
                event.envelope.sequence,
            )
            .await?;
        }
        super::lifecycle::apply_role_events(&transaction, role_events)
            .await
            .map_err(|error| CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: error.to_string(),
            })?;
        apply_git_snapshot(&transaction, git_projection).await?;
        super::lifecycle::apply_role_assignment_digests(&transaction)
            .await
            .map_err(|error| CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: error.to_string(),
            })?;
        transaction.commit().await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn git_projection_snapshot(
        &self,
    ) -> Result<super::git_journal::GitProjectionSnapshot, CoordinationStoreError> {
        let connection = self.database.connect()?;
        Ok(super::git_journal::projection_snapshot(&connection).await?)
    }

    #[cfg(test)]
    pub(super) async fn schema_tables(&self) -> Result<Vec<String>, CoordinationStoreError> {
        let connection = self.database.connect()?;
        table_names(&connection).await
    }

    #[cfg(test)]
    pub(super) async fn event_count(&self) -> Result<u64, CoordinationStoreError> {
        let connection = self.database.connect()?;
        scalar_u64(
            &connection,
            "SELECT COUNT(*) FROM coordination_events",
            Vec::new(),
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn event_payload(
        &self,
        sequence: u64,
    ) -> Result<String, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .query(
                "SELECT payload_json FROM coordination_events WHERE sequence = ?",
                vec![Value::Integer(to_i64(sequence)?)],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "test event payload is missing".to_owned(),
            })?;
        Ok(row.get::<String>(0)?)
    }

    #[cfg(test)]
    pub(super) async fn event_command(
        &self,
        sequence: u64,
    ) -> Result<String, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let mut rows = connection
            .query(
                "SELECT command_json FROM coordination_events WHERE sequence = ?",
                vec![Value::Integer(to_i64(sequence)?)],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "test event command is missing".to_owned(),
            })?;
        Ok(row.get::<String>(0)?)
    }

    #[cfg(test)]
    pub(super) async fn replace_event_payload(
        &self,
        sequence: u64,
        payload_json: String,
    ) -> Result<(), CoordinationStoreError> {
        let connection = self.database.connect()?;
        connection
            .execute_batch("DROP TRIGGER coordination_events_no_update;")
            .await?;
        connection
            .execute(
                "UPDATE coordination_events SET payload_json = ? WHERE sequence = ?",
                vec![Value::Text(payload_json), Value::Integer(to_i64(sequence)?)],
            )
            .await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn replace_event_field(
        &self,
        sequence: u64,
        field: &str,
        value: Value,
    ) -> Result<(), CoordinationStoreError> {
        let sql = match field {
            "sequence" => "UPDATE coordination_events SET sequence = ? WHERE sequence = ?",
            "event_id" => "UPDATE coordination_events SET event_id = ? WHERE sequence = ?",
            "workspace_sequence" => {
                "UPDATE coordination_events SET workspace_sequence = ? WHERE sequence = ?"
            }
            "workspace_id" => "UPDATE coordination_events SET workspace_id = ? WHERE sequence = ?",
            "command_id" => "UPDATE coordination_events SET command_id = ? WHERE sequence = ?",
            "kind" => "UPDATE coordination_events SET kind = ? WHERE sequence = ?",
            "subject_path" => "UPDATE coordination_events SET subject_path = ? WHERE sequence = ?",
            "command_json" => "UPDATE coordination_events SET command_json = ? WHERE sequence = ?",
            _ => {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence,
                    reason: format!("unknown test event field '{field}'"),
                });
            }
        };
        let connection = self.database.connect()?;
        connection
            .execute_batch("DROP TRIGGER IF EXISTS coordination_events_no_update;")
            .await?;
        connection
            .execute(sql, vec![value, Value::Integer(to_i64(sequence)?)])
            .await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn execute_test_sql(&self, sql: &str) -> Result<(), CoordinationStoreError> {
        let connection = self.database.connect()?;
        connection.execute_batch(sql).await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn from_database(database: Database) -> Result<Self, CoordinationStoreError> {
        Self::initialize(database).await
    }
}

#[cfg(test)]
async fn table_names(connection: &Connection) -> Result<Vec<String>, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT name
             FROM sqlite_schema
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
             ORDER BY name",
            Vec::<Value>::new(),
        )
        .await?;
    let mut names = Vec::new();
    while let Some(row) = rows.next().await? {
        names.push(row.get::<String>(0)?);
    }
    Ok(names)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SchemaObject {
    object_type: String,
    name: String,
    table_name: String,
    sql: String,
}

impl SchemaObject {
    fn diagnostic(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.object_type, self.name, self.table_name, self.sql
        )
    }
}

async fn schema_description(
    connection: &Connection,
) -> Result<Vec<SchemaObject>, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT type, name, tbl_name, COALESCE(sql, '')
             FROM sqlite_schema
             WHERE name NOT LIKE 'sqlite_%'
             ORDER BY type, name, tbl_name, sql",
            Vec::<Value>::new(),
        )
        .await?;
    let mut description = Vec::new();
    while let Some(row) = rows.next().await? {
        description.push(SchemaObject {
            object_type: row.get::<String>(0)?,
            name: row.get::<String>(1)?,
            table_name: row.get::<String>(2)?,
            sql: row.get::<String>(3)?,
        });
    }
    Ok(description)
}

async fn compiled_schema_description() -> Result<Vec<SchemaObject>, CoordinationStoreError> {
    let database = Builder::new_local(":memory:").build().await?;
    let connection = database.connect()?;
    connection.execute_batch(SCHEMA).await?;
    schema_description(&connection).await
}

async fn schema_identity(
    connection: &Connection,
) -> Result<Option<String>, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT value
             FROM coordination_schema_metadata
             WHERE key = 'schema_identity'
             LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    rows.next()
        .await?
        .map_or(Ok(None), |row| row.get::<String>(0).map(Some))
        .map_err(CoordinationStoreError::Backend)
}

async fn idempotent_result(
    connection: &Connection,
    command: &NormalizedCommand,
    command_json: &str,
) -> Result<Option<CommandResult>, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT command_json, event_sequence, workspace_sequence
             FROM coordination_command_receipts
             WHERE workspace_id = ? AND command_id = ?
             LIMIT 1",
            vec![
                Value::Text(command.workspace_id().to_string()),
                Value::Text(command.command_id().to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let existing_json = row.get::<String>(0)?;
    if existing_json != command_json {
        return Err(CoordinationStoreError::IdempotencyConflict {
            command_id: command.command_id().clone(),
        });
    }
    let event_sequence = from_i64(row.get::<i64>(1)?, 0)?;
    let workspace_sequence = from_i64(row.get::<i64>(2)?, event_sequence)?;
    let event = read_event(connection, event_sequence, workspace_sequence).await?;
    Ok(Some(CommandResult { event }))
}

async fn prepare_payload(
    connection: &Connection,
    command: &NormalizedCommand,
    anticipated_event_sequence: u64,
) -> Result<StoredEventPayload, CoordinationStoreError> {
    match command {
        NormalizedCommand::CreateWorkspace(command) => Ok(StoredEventPayload::WorkspaceCreated {
            workspace_id: command.workspace_id().clone(),
            title: command.title().clone(),
            workspace_key: command.workspace_key().clone(),
            incarnation: command.incarnation().clone(),
            canonical_repository: command.canonical_repository().clone(),
        }),
        NormalizedCommand::RegisterProject(command) => {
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
            let repository_id = repository_id(
                connection,
                command.workspace_id(),
                command.repository_root(),
            )
            .await?
            .unwrap_or_else(RepositoryId::generate);
            Ok(StoredEventPayload::ProjectRegistered {
                workspace_id: command.workspace_id().clone(),
                entity_id: EntityId::generate(),
                document_id: DocumentId::generate(),
                path: command.path().clone(),
                title: command.title().clone(),
                repository_id,
                repository_root: command.repository_root().clone(),
            })
        }
        NormalizedCommand::CreateEntity(_)
        | NormalizedCommand::EditDocument(_)
        | NormalizedCommand::PublishRevision(_)
        | NormalizedCommand::PublishSnapshot(_)
        | NormalizedCommand::RecordFinding(_)
        | NormalizedCommand::BootstrapImport(_) => Ok(StoredEventPayload::Planning(
            prepare_planning_event(connection, command, anticipated_event_sequence).await?,
        )),
    }
}

async fn apply_payload(
    connection: &Connection,
    payload: &StoredEventPayload,
    workspace_sequence: u64,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    match payload {
        StoredEventPayload::WorkspaceCreated {
            workspace_id,
            title,
            workspace_key,
            incarnation,
            canonical_repository,
        } => {
            apply_workspace_created(
                connection,
                workspace_id,
                title,
                workspace_key,
                incarnation,
                canonical_repository,
            )
            .await?;
        }
        StoredEventPayload::ProjectRegistered {
            workspace_id,
            entity_id,
            document_id,
            path,
            title,
            repository_id,
            repository_root,
        } => {
            let project = ProjectEventData {
                workspace_id,
                entity_id,
                document_id,
                path,
                title,
                repository_id,
                repository_root,
            };
            apply_project_registered(connection, project, event_sequence).await?;
        }
        StoredEventPayload::Planning(payload) => {
            apply_planning_event(connection, payload, event_sequence).await?;
        }
    }
    connection
        .execute(
            "INSERT INTO coordination_projection_metadata (
                workspace_id, last_workspace_sequence, last_event_sequence, schema_identity
             ) VALUES (?, ?, ?, ?)
             ON CONFLICT (workspace_id) DO UPDATE SET
                last_workspace_sequence = excluded.last_workspace_sequence,
                last_event_sequence = excluded.last_event_sequence",
            vec![
                Value::Text(match payload {
                    StoredEventPayload::WorkspaceCreated { workspace_id, .. }
                    | StoredEventPayload::ProjectRegistered { workspace_id, .. } => {
                        workspace_id.to_string()
                    }
                    StoredEventPayload::Planning(payload) => payload.workspace_id().to_string(),
                }),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(SCHEMA_IDENTITY.to_owned()),
            ],
        )
        .await?;
    Ok(())
}

async fn apply_workspace_created(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    title: &Title,
    workspace_key: &Title,
    incarnation: &WorkspaceIncarnationId,
    canonical_repository: &CanonicalRepositoryRoot,
) -> Result<(), CoordinationStoreError> {
    connection
        .execute(
            "INSERT INTO coordination_workspace_projection (workspace_id, title) VALUES (?, ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(title.as_str().to_owned()),
            ],
        )
        .await?;
    connection
        .execute(
            "INSERT INTO coordination_workspace_runtime (
                workspace_id, workspace_key, incarnation, canonical_repository
             ) VALUES (?, ?, ?, ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(workspace_key.as_str().to_owned()),
                Value::Text(incarnation.to_string()),
                Value::Text(canonical_repository.as_str().to_owned()),
            ],
        )
        .await?;
    Ok(())
}

struct ProjectEventData<'a> {
    workspace_id: &'a WorkspaceId,
    entity_id: &'a EntityId,
    document_id: &'a DocumentId,
    path: &'a HierarchyPath,
    title: &'a Title,
    repository_id: &'a RepositoryId,
    repository_root: &'a CanonicalRepositoryRoot,
}

async fn apply_project_registered(
    connection: &Connection,
    project: ProjectEventData<'_>,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    connection
        .execute(
            "INSERT OR IGNORE INTO coordination_repository_projection (
                repository_id, workspace_id, canonical_root
             ) VALUES (?, ?, ?)",
            vec![
                Value::Text(project.repository_id.to_string()),
                Value::Text(project.workspace_id.to_string()),
                Value::Text(project.repository_root.as_str().to_owned()),
            ],
        )
        .await?;
    let code = match project.path {
        HierarchyPath::Project { project } => project.get(),
        _ => {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence: event_sequence,
                reason: "project event contains a non-project path".to_owned(),
            });
        }
    };
    if let Err(error) = connection
        .execute(
            "INSERT INTO coordination_entity_projection (
                entity_id, workspace_id, kind, parent_entity_id, canonical_path,
                numeric_code, title, last_sequence
             ) VALUES (?, ?, 'project', NULL, ?, ?, ?, ?)",
            vec![
                Value::Text(project.entity_id.to_string()),
                Value::Text(project.workspace_id.to_string()),
                Value::Text(project.path.to_string()),
                Value::Integer(i64::from(code)),
                Value::Text(project.title.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await
    {
        if is_unique_violation(&error) {
            return Err(CoordinationStoreError::DuplicateEntityPath(
                project.path.clone(),
            ));
        }
        return Err(CoordinationStoreError::Backend(error));
    }
    connection
        .execute(
            "INSERT INTO coordination_document_projection (
                document_id, workspace_id, entity_id, generation, title, last_sequence
             ) VALUES (?, ?, ?, 0, ?, ?)",
            vec![
                Value::Text(project.document_id.to_string()),
                Value::Text(project.workspace_id.to_string()),
                Value::Text(project.entity_id.to_string()),
                Value::Text(project.title.as_str().to_owned()),
                Value::Integer(to_i64(event_sequence)?),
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
                Value::Text(project.repository_id.to_string()),
            ],
        )
        .await?;
    Ok(())
}

async fn workspace_id_for_repository(
    connection: &Connection,
    repository: &CanonicalRepositoryRoot,
) -> Result<Option<WorkspaceId>, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT workspace_id
             FROM coordination_workspace_runtime
             WHERE canonical_repository = ?
             LIMIT 1",
            vec![Value::Text(repository.as_str().to_owned())],
        )
        .await?;
    rows.next().await?.map_or(Ok(None), |row| {
        WorkspaceId::parse(row.get::<String>(0)?)
            .map(Some)
            .map_err(CoordinationStoreError::Model)
    })
}

async fn workspace_sequence(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<u64, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT last_workspace_sequence
             FROM coordination_projection_metadata
             WHERE workspace_id = ?
             LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    rows.next()
        .await?
        .map_or(Ok(0), |row| from_i64(row.get::<i64>(0)?, 0))
}

async fn repository_id(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    repository_root: &CanonicalRepositoryRoot,
) -> Result<Option<RepositoryId>, CoordinationStoreError> {
    let mut rows = connection
        .query(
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

async fn exists(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<bool, CoordinationStoreError> {
    let mut rows = connection.query(sql, parameters).await?;
    Ok(rows.next().await?.is_some())
}

fn is_unique_violation(error: &TursoError) -> bool {
    let rendered = error.to_string().to_ascii_lowercase();
    rendered.contains("unique") || rendered.contains("constraint")
}

#[cfg(test)]
struct ReplayEvent {
    envelope: StoredEvent,
    payload: StoredEventPayload,
}

#[cfg(test)]
async fn read_all_events(database: &Database) -> Result<Vec<ReplayEvent>, CoordinationStoreError> {
    let connection = database.connect()?;
    let mut rows = connection
        .query(
            "SELECT sequence, workspace_sequence, event_id, workspace_id, command_id,
                    kind, subject_path, command_json, payload_json
             FROM coordination_events
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut events = Vec::new();
    let mut expected_event_sequence = 1;
    let mut workspace_sequences = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        if sequence != expected_event_sequence {
            return Err(corrupt_ledger(
                sequence,
                format!(
                    "global event sequence is not contiguous: expected {expected_event_sequence}"
                ),
            ));
        }
        let workspace_sequence = from_i64(row.get::<i64>(1)?, sequence)?;
        if workspace_sequence == 0 {
            return Err(corrupt_ledger(
                sequence,
                "workspace sequence must be positive",
            ));
        }
        let event_id = EventId::parse(replay_text(&row, 2, sequence, "event_id")?)
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let workspace_id = WorkspaceId::parse(replay_text(&row, 3, sequence, "workspace_id")?)
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let command_id = CommandId::parse(replay_text(&row, 4, sequence, "command_id")?)
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let kind = StoredEventKind::parse(&replay_text(&row, 5, sequence, "kind")?, sequence)?;
        let subject_path = row
            .get::<Option<String>>(6)
            .map_err(|error| corrupt_ledger(sequence, format!("invalid subject_path: {error}")))?
            .map(|path| HierarchyPath::parse(&path))
            .transpose()
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let command = serde_json::from_str::<NormalizedCommand>(&replay_text(
            &row,
            7,
            sequence,
            "command_json",
        )?)
        .map_err(|error| corrupt_ledger(sequence, format!("invalid command_json: {error}")))?;
        let payload = serde_json::from_str::<StoredEventPayload>(&replay_text(
            &row,
            8,
            sequence,
            "payload_json",
        )?)
        .map_err(|error| corrupt_ledger(sequence, format!("invalid payload_json: {error}")))?;
        let envelope = StoredEvent {
            sequence,
            workspace_sequence,
            event_id,
            workspace_id,
            command_id,
            kind,
            subject_path,
        };
        validate_replay_event(&envelope, &command, &payload)?;

        let expected_workspace_sequence = workspace_sequences
            .get(&envelope.workspace_id)
            .copied()
            .unwrap_or(0_u64)
            .checked_add(1)
            .ok_or_else(|| corrupt_ledger(sequence, "workspace sequence overflow"))?;
        if workspace_sequence != expected_workspace_sequence {
            return Err(corrupt_ledger(
                sequence,
                format!(
                    "workspace sequence is not contiguous: expected {expected_workspace_sequence}"
                ),
            ));
        }
        workspace_sequences.insert(envelope.workspace_id.clone(), workspace_sequence);
        events.push(ReplayEvent { envelope, payload });
        expected_event_sequence = expected_event_sequence
            .checked_add(1)
            .ok_or_else(|| corrupt_ledger(sequence, "global event sequence overflow"))?;
    }
    Ok(events)
}

#[cfg(test)]
fn validate_replay_event(
    envelope: &StoredEvent,
    command: &NormalizedCommand,
    payload: &StoredEventPayload,
) -> Result<(), CoordinationStoreError> {
    validate_replay_envelope(envelope, command, payload)?;
    validate_replay_payload(envelope.sequence, command, payload)
}

#[cfg(test)]
fn validate_replay_envelope(
    envelope: &StoredEvent,
    command: &NormalizedCommand,
    payload: &StoredEventPayload,
) -> Result<(), CoordinationStoreError> {
    let sequence = envelope.sequence;
    if payload.kind() != envelope.kind {
        return Err(corrupt_ledger(
            sequence,
            "payload kind does not match event kind",
        ));
    }
    if payload.workspace_id() != &envelope.workspace_id {
        return Err(corrupt_ledger(
            sequence,
            "payload workspace does not match event workspace",
        ));
    }
    if payload.subject_path() != envelope.subject_path.as_ref() {
        return Err(corrupt_ledger(
            sequence,
            "payload subject does not match event subject",
        ));
    }
    if command.command_id() != &envelope.command_id {
        return Err(corrupt_ledger(
            sequence,
            "command identity does not match event command identity",
        ));
    }
    if command.workspace_id() != &envelope.workspace_id {
        return Err(corrupt_ledger(
            sequence,
            "command workspace does not match event workspace",
        ));
    }
    if command.expected_workspace_sequence()
        != envelope.workspace_sequence.checked_sub(1).ok_or_else(|| {
            corrupt_ledger(sequence, "workspace sequence cannot precede its command")
        })?
    {
        return Err(corrupt_ledger(
            sequence,
            "command expectation does not precede event workspace sequence",
        ));
    }
    Ok(())
}

#[cfg(test)]
fn validate_replay_payload(
    sequence: u64,
    command: &NormalizedCommand,
    payload: &StoredEventPayload,
) -> Result<(), CoordinationStoreError> {
    match (command, payload) {
        (
            NormalizedCommand::CreateWorkspace(command),
            StoredEventPayload::WorkspaceCreated {
                title,
                workspace_key,
                incarnation,
                canonical_repository,
                ..
            },
        ) => {
            if command.title() != title {
                return Err(corrupt_ledger(
                    sequence,
                    "workspace payload title does not match command title",
                ));
            }
            if command.workspace_key() != workspace_key {
                return Err(corrupt_ledger(
                    sequence,
                    "workspace payload key does not match command key",
                ));
            }
            if command.incarnation() != incarnation {
                return Err(corrupt_ledger(
                    sequence,
                    "workspace payload incarnation does not match command incarnation",
                ));
            }
            if command.canonical_repository() != canonical_repository {
                return Err(corrupt_ledger(
                    sequence,
                    "workspace payload repository does not match command repository",
                ));
            }
        }
        (
            NormalizedCommand::RegisterProject(command),
            StoredEventPayload::ProjectRegistered {
                path,
                title,
                repository_root,
                ..
            },
        ) => {
            if command.path() != path {
                return Err(corrupt_ledger(
                    sequence,
                    "project payload path does not match command path",
                ));
            }
            if command.title() != title {
                return Err(corrupt_ledger(
                    sequence,
                    "project payload title does not match command title",
                ));
            }
            if command.repository_root() != repository_root {
                return Err(corrupt_ledger(
                    sequence,
                    "project payload repository does not match command repository",
                ));
            }
        }
        (
            NormalizedCommand::CreateEntity(_)
            | NormalizedCommand::EditDocument(_)
            | NormalizedCommand::PublishRevision(_)
            | NormalizedCommand::PublishSnapshot(_)
            | NormalizedCommand::RecordFinding(_)
            | NormalizedCommand::BootstrapImport(_),
            StoredEventPayload::Planning(payload),
        ) => {
            validate_planning_replay(sequence, command, payload)
                .map_err(|reason| corrupt_ledger(sequence, reason))?;
        }
        _ => {
            return Err(corrupt_ledger(
                sequence,
                "command kind does not match event payload kind",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
fn replay_text(
    row: &turso::Row,
    index: usize,
    sequence: u64,
    field: &str,
) -> Result<String, CoordinationStoreError> {
    row.get::<String>(index)
        .map_err(|error| corrupt_ledger(sequence, format!("invalid {field}: {error}")))
}

#[cfg(test)]
fn corrupt_ledger(sequence: u64, reason: impl fmt::Display) -> CoordinationStoreError {
    CoordinationStoreError::CorruptLedger {
        sequence,
        reason: reason.to_string(),
    }
}

async fn read_event(
    connection: &Connection,
    sequence: u64,
    expected_workspace_sequence: u64,
) -> Result<StoredEvent, CoordinationStoreError> {
    let mut rows = connection
        .query(
            "SELECT event_id, workspace_id, command_id, kind, subject_path, workspace_sequence
             FROM coordination_events
             WHERE sequence = ?
             LIMIT 1",
            vec![Value::Integer(to_i64(sequence)?)],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence,
            reason: "command receipt references a missing event".to_owned(),
        })?;
    let observed_workspace_sequence = from_i64(row.get::<i64>(5)?, sequence)?;
    if observed_workspace_sequence != expected_workspace_sequence {
        return Err(CoordinationStoreError::ProjectionMismatch {
            expected_workspace_sequence,
            observed_workspace_sequence,
        });
    }
    let subject = row.get::<Option<String>>(4)?;
    Ok(StoredEvent {
        sequence,
        workspace_sequence: observed_workspace_sequence,
        event_id: EventId::parse(row.get::<String>(0)?).map_err(|error| {
            CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            }
        })?,
        workspace_id: WorkspaceId::parse(row.get::<String>(1)?).map_err(|error| {
            CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            }
        })?,
        command_id: CommandId::parse(row.get::<String>(2)?).map_err(|error| {
            CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            }
        })?,
        kind: StoredEventKind::parse(&row.get::<String>(3)?, sequence)?,
        subject_path: subject
            .map(|path| HierarchyPath::parse(&path))
            .transpose()
            .map_err(|error| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            })?,
    })
}

async fn projection_snapshot(
    database: &Database,
) -> Result<ProjectionSnapshot, CoordinationStoreError> {
    let connection = database.connect()?;
    let mut workspace_rows = connection
        .query(
            "SELECT workspace.workspace_id, workspace.title,
                    metadata.last_workspace_sequence
             FROM coordination_workspace_projection workspace
             JOIN coordination_projection_metadata metadata
               ON metadata.workspace_id = workspace.workspace_id
             ORDER BY workspace.workspace_id",
            Vec::<Value>::new(),
        )
        .await?;
    let mut workspaces = Vec::new();
    while let Some(row) = workspace_rows.next().await? {
        let workspace_id = WorkspaceId::parse(row.get::<String>(0)?)?;
        let mut project_rows = connection
            .query(
                "SELECT entity.canonical_path, entity.title, repository.canonical_root
                 FROM coordination_entity_projection entity
                 JOIN coordination_project_repository_projection project_repository
                   ON project_repository.project_entity_id = entity.entity_id
                 JOIN coordination_repository_projection repository
                   ON repository.repository_id = project_repository.repository_id
                 WHERE entity.workspace_id = ? AND entity.kind = 'project'
                 ORDER BY entity.numeric_code",
                vec![Value::Text(workspace_id.to_string())],
            )
            .await?;
        let mut projects = Vec::new();
        while let Some(project) = project_rows.next().await? {
            projects.push(ProjectProjection {
                path: HierarchyPath::parse(&project.get::<String>(0)?).map_err(ModelError::from)?,
                title: Title::normalize(project.get::<String>(1)?)?,
                repository_root: CanonicalRepositoryRoot::normalize(project.get::<String>(2)?)?,
            });
        }
        workspaces.push(WorkspaceProjection {
            workspace_id,
            title: Title::normalize(row.get::<String>(1)?)?,
            last_workspace_sequence: from_i64(row.get::<i64>(2)?, 0)?,
            projects,
        });
    }
    Ok(ProjectionSnapshot { workspaces })
}

async fn scalar_u64(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<u64, CoordinationStoreError> {
    let mut rows = connection.query(sql, parameters).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "scalar query returned no row".to_owned(),
        })?;
    from_i64(row.get::<i64>(0)?, 0)
}

fn to_i64(value: u64) -> Result<i64, CoordinationStoreError> {
    i64::try_from(value).map_err(|_| CoordinationStoreError::CorruptLedger {
        sequence: value,
        reason: "sequence exceeds SQLite integer range".to_owned(),
    })
}

fn from_i64(value: i64, sequence: u64) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value).map_err(|_| CoordinationStoreError::CorruptLedger {
        sequence,
        reason: "stored sequence is negative".to_owned(),
    })
}
