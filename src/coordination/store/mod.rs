mod repository_mutation;

pub(super) use repository_mutation::{
    RepositoryMutationAdmissionRegistry, RepositoryMutationGuard,
    RetainedRepositoryMutationDiagnostic,
};

use super::transaction_boundary::StoreSql as _;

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
    bootstrap::{BootstrapError, NormalizedBootstrapImport},
    database_family::{self, DatabaseFamilyDiagnostic, DatabaseFamilyState},
    document::DocumentError,
    domain::{
        AuthoredCreateIntent, CanonicalRepositoryRoot, CommandId, ContentDigest,
        CoordinatorCreateAuthorization, CreateRequestKey, EntityId, EventId,
        FrozenWorkspaceAuthority, ModelError, NormalizedCommand, NormalizedCreateIntent,
        PlanningSnapshotId, Title, WorkspaceAllocationCursor, WorkspaceBootstrap,
        WorkspaceDisplayLabel, WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey,
    },
    git_journal::GitJournalError,
    path::HierarchyPath,
    planning_store::{
        PlanningEventPayload, apply_planning_event, prepare_planning_event,
        record_planning_allocations, validate_planning_replay,
    },
    role::{CoordinatorCreateKind, CoordinatorCreateResult, ImportResult},
    schema::{
        CANONICAL_SCHEMA_IDENTITY, CanonicalSchemaContract, PROJECTION_SCHEMA_IDENTITY, SCHEMA_V5,
        SchemaContractError, install_current_schema,
    },
    schema_migration, sha256,
    transaction_boundary::{MutationClassification, MutationProcedure},
};

#[cfg(test)]
use super::{
    bootstrap::BootstrapPacket,
    git_journal::{apply_snapshot as apply_git_snapshot, reduce_events as reduce_git_events},
    schema::{SchemaContract, SchemaObject},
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
    DatabaseFamily(Box<DatabaseFamilyDiagnostic>),
    SchemaContract(SchemaContractError),
    SchemaMigrationSourceMismatch,
    SchemaMigrationResultMismatch,
    SchemaMigrationMetadataMismatch,
    SchemaMigrationIssueMetadataMismatch,
    #[cfg(test)]
    UnsupportedSchema {
        found: Vec<String>,
    },
    #[cfg(test)]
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
    ImportWorkspaceMissing {
        provenance_key: WorkspaceProvenanceKey,
        expected: WorkspaceAllocationCursor,
    },
    ImportCursorMismatch {
        provenance_key: WorkspaceProvenanceKey,
        expected: WorkspaceAllocationCursor,
        actual: WorkspaceAllocationCursor,
    },
    CreateWorkspaceMissing {
        provenance_key: WorkspaceProvenanceKey,
        expected: WorkspaceAllocationCursor,
    },
    CreateCursorMismatch {
        expected: WorkspaceAllocationCursor,
        actual: WorkspaceAllocationCursor,
    },
    CreateCodeExhausted {
        parent: Option<HierarchyPath>,
        cursor: WorkspaceAllocationCursor,
    },
    CreateAuthorizationDenied,
    CreateTargetWorkspaceStale {
        provenance_key: WorkspaceProvenanceKey,
    },
    ImportCollision(String),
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
    ReauthoringDocumentDenied(HierarchyPath),
    FindingTargetMismatch,
    CorruptPlanningData(String),
    InvalidSearchBound(&'static str),
    SearchCandidateLimitExceeded,
    SearchCandidateByteLimitExceeded,
    SearchPayloadByteLimitExceeded,
    SearchScannedByteLimitExceeded,
    SearchBasisStale,
    InvalidSearchContinuation,
    DocumentReadBasisStale,
    DocumentReadBasisTooBroad,
    InvalidDocumentReadContinuation,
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
            Self::DatabaseFamily(diagnostic) => diagnostic.fmt(formatter),
            Self::SchemaContract(error) => error.fmt(formatter),
            Self::SchemaMigrationSourceMismatch => formatter.write_str(
                "coordination schema migration source changed before the migration transaction",
            ),
            Self::SchemaMigrationResultMismatch => formatter
                .write_str("coordination schema migration did not produce the exact v7 catalog"),
            Self::SchemaMigrationMetadataMismatch => formatter.write_str(
                "coordination schema migration did not update exactly the canonical metadata",
            ),
            Self::SchemaMigrationIssueMetadataMismatch => formatter.write_str(
                "coordination schema migration did not seed exactly one zero issue cursor per workspace",
            ),
            #[cfg(test)]
            Self::UnsupportedSchema { found } => {
                write!(
                    formatter,
                    "database is not the exact coordination schema: {found:?}"
                )
            }
            #[cfg(test)]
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
            Self::ImportWorkspaceMissing {
                provenance_key,
                expected,
            } => write!(
                formatter,
                "workspace '{provenance_key}' is missing at expected allocation cursor {}",
                expected.get()
            ),
            Self::ImportCursorMismatch {
                provenance_key,
                expected,
                actual,
            } => write!(
                formatter,
                "workspace '{provenance_key}' allocation changed: expected {}, current cursor is {}",
                expected.get(),
                actual.get()
            ),
            Self::CreateWorkspaceMissing {
                provenance_key,
                expected,
            } => write!(
                formatter,
                "workspace '{provenance_key}' is missing at expected allocation cursor {}",
                expected.get()
            ),
            Self::CreateCursorMismatch { expected, actual } => write!(
                formatter,
                "workspace allocation changed: expected {}, current cursor is {}",
                expected.get(),
                actual.get()
            ),
            Self::CreateCodeExhausted { parent, .. } => match parent {
                Some(parent) => write!(formatter, "child code space for '{parent}' is exhausted"),
                None => formatter.write_str("project code space for the workspace is exhausted"),
            },
            Self::CreateAuthorizationDenied => {
                formatter.write_str("coordinator creation authorization is no longer current")
            }
            Self::CreateTargetWorkspaceStale { provenance_key } => write!(
                formatter,
                "target workspace '{provenance_key}' is not its authorized active incarnation"
            ),
            Self::ImportCollision(reason) => {
                write!(
                    formatter,
                    "bootstrap import collides with committed state: {reason}"
                )
            }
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
            Self::ReauthoringDocumentDenied(path) => write!(
                formatter,
                "document '{path}' is outside the checked-out parent reauthoring authority"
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
            Self::SearchCandidateLimitExceeded => {
                formatter.write_str("document search candidate count exceeds 4096")
            }
            Self::SearchCandidateByteLimitExceeded => {
                formatter.write_str("document search candidate identities exceed 512 KiB")
            }
            Self::SearchPayloadByteLimitExceeded => {
                formatter.write_str("document search selected payload exceeds 1 MiB")
            }
            Self::SearchScannedByteLimitExceeded => {
                formatter.write_str("document search scanned payload exceeds 8 MiB")
            }
            Self::SearchBasisStale => {
                formatter.write_str("document search basis is no longer current")
            }
            Self::InvalidSearchContinuation => {
                formatter.write_str("document search continuation is invalid")
            }
            Self::DocumentReadBasisStale => {
                formatter.write_str("document read basis is no longer current")
            }
            Self::DocumentReadBasisTooBroad => {
                formatter.write_str("document read draft basis is too broad")
            }
            Self::InvalidDocumentReadContinuation => {
                formatter.write_str("document read continuation is invalid")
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

impl From<SchemaContractError> for CoordinationStoreError {
    fn from(error: SchemaContractError) -> Self {
        Self::SchemaContract(error)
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

    const fn advances_allocation_cursor(self) -> bool {
        matches!(self, Self::EntityCreated | Self::BootstrapImported)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum StoredEventPayload {
    Planning(PlanningEventPayload),
}

impl StoredEventPayload {
    const fn kind(&self) -> StoredEventKind {
        match self {
            Self::Planning(payload) => match payload {
                PlanningEventPayload::CanonicalEntityCreated(_) => StoredEventKind::EntityCreated,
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
            Self::Planning(payload) => Some(payload.subject_path()),
        }
    }

    const fn workspace_id(&self) -> &WorkspaceId {
        match self {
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
    incarnation: WorkspaceIncarnationId,
    allocation_cursor: Option<WorkspaceAllocationCursor>,
    command_id: CommandId,
    kind: StoredEventKind,
    subject_path: Option<HierarchyPath>,
}

impl StoredEvent {
    pub(super) const fn sequence(&self) -> u64 {
        self.sequence
    }

    #[must_use]
    pub const fn workspace_sequence(&self) -> u64 {
        self.workspace_sequence
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandResult {
    event: StoredEvent,
    create_result: Option<CoordinatorCreateResult>,
    import_result: Option<ImportResult>,
}

impl CommandResult {
    #[must_use]
    pub const fn event(&self) -> &StoredEvent {
        &self.event
    }

    #[must_use]
    pub const fn import_result(&self) -> Option<&ImportResult> {
        self.import_result.as_ref()
    }

    #[must_use]
    pub const fn create_result(&self) -> Option<&CoordinatorCreateResult> {
        self.create_result.as_ref()
    }
}

#[derive(Debug, Clone, Copy)]
struct EventApplication<'a> {
    event_id: &'a EventId,
    incarnation: &'a WorkspaceIncarnationId,
    previous_allocation_cursor: Option<WorkspaceAllocationCursor>,
    allocation_cursor: Option<WorkspaceAllocationCursor>,
    mode: EventApplicationMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventApplicationMode {
    Live,
    ProjectionRebuild,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AllocationDisposition {
    Active,
    Archived,
    PlanningRejected,
}

impl AllocationDisposition {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
            Self::PlanningRejected => "planning_rejected",
        }
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "archived" => Some(Self::Archived),
            "planning_rejected" => Some(Self::PlanningRejected),
            _ => None,
        }
    }
}

pub(super) struct AllocationHistoryRecord<'a> {
    pub(super) workspace_id: &'a WorkspaceId,
    pub(super) incarnation: &'a WorkspaceIncarnationId,
    pub(super) entity_id: &'a EntityId,
    pub(super) parent_entity_id: Option<&'a EntityId>,
    pub(super) path: &'a HierarchyPath,
    pub(super) disposition: AllocationDisposition,
    pub(super) event_id: &'a EventId,
    pub(super) cursor: WorkspaceAllocationCursor,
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
    repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
}

impl fmt::Debug for CoordinationStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CoordinationStore")
            .finish_non_exhaustive()
    }
}

impl CoordinationStore {
    pub async fn open(
        path: impl AsRef<Path>,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
        let path = path.as_ref();
        let classification = database_family::classify(path).await;
        match classification.validated_state()? {
            DatabaseFamilyState::FamilyAbsent => {
                Self::initialize_path(path, repository_mutations).await
            }
            DatabaseFamilyState::ExactV5 => Self::migrate_v5_path(path, repository_mutations).await,
            DatabaseFamilyState::ExactV6 => Self::migrate_v6_path(path, repository_mutations).await,
            DatabaseFamilyState::ExactV7 => Self::open_exact_path(path, repository_mutations).await,
            _ => Err(CoordinationStoreError::DatabaseFamily(Box::new(
                classification
                    .diagnostic(path)
                    .expect("rejected database family has a diagnostic"),
            ))),
        }
    }

    #[cfg(test)]
    pub async fn open_isolated(path: impl AsRef<Path>) -> Result<Self, CoordinationStoreError> {
        Self::open(path, Arc::new(RepositoryMutationAdmissionRegistry::new())).await
    }

    async fn initialize_path(
        path: &Path,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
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
        Self::initialize_fresh(database, repository_mutations).await
    }

    async fn open_exact_path(
        path: &Path,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
        let path_text = path
            .to_str()
            .ok_or_else(|| CoordinationStoreError::InvalidPath(path.to_path_buf()))?;
        let database = Builder::new_local(path_text).build().await?;
        Ok(Self::from_open_database(database, repository_mutations))
    }

    async fn migrate_v5_path(
        path: &Path,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
        let path_text = path
            .to_str()
            .ok_or_else(|| CoordinationStoreError::InvalidPath(path.to_path_buf()))?;
        let database = Builder::new_local(path_text).build().await?;
        schema_migration::migrate_canonical_v5(&database).await?;
        Ok(Self::from_open_database(database, repository_mutations))
    }

    async fn migrate_v6_path(
        path: &Path,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
        let path_text = path
            .to_str()
            .ok_or_else(|| CoordinationStoreError::InvalidPath(path.to_path_buf()))?;
        let database = Builder::new_local(path_text).build().await?;
        schema_migration::migrate_canonical_v6(&database).await?;
        Ok(Self::from_open_database(database, repository_mutations))
    }

    #[cfg(test)]
    pub async fn open_memory_isolated() -> Result<Self, CoordinationStoreError> {
        Self::open_memory_in_family(Arc::new(RepositoryMutationAdmissionRegistry::new())).await
    }

    #[cfg(test)]
    pub async fn open_memory_in_family(
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
        let database = Builder::new_local(":memory:").build().await?;
        Self::initialize_fresh(database, repository_mutations).await
    }

    async fn initialize_fresh(
        database: Database,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Result<Self, CoordinationStoreError> {
        let contract = CanonicalSchemaContract::compiled().await?;
        let mut connection = database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::InitializeSchema,
            MutationClassification::InitializeSchema,
        )
        .await?;
        install_current_schema(&transaction).await?;
        transaction
            .sql_execute(
                "INSERT INTO coordination_schema_metadata (key, value)
                 VALUES ('schema_identity', ?), ('schema_contract_digest', ?)",
                vec![
                    Value::Text(CANONICAL_SCHEMA_IDENTITY.to_owned()),
                    Value::Text(contract.digest().to_owned()),
                ],
            )
            .await?;
        transaction.commit().await?;
        Ok(Self::from_open_database(database, repository_mutations))
    }

    fn from_open_database(
        database: Database,
        repository_mutations: Arc<RepositoryMutationAdmissionRegistry>,
    ) -> Self {
        Self {
            database,
            writer: Arc::new(Mutex::new(())),
            planning_transitions: Arc::new(Mutex::new(())),
            repository_mutations,
        }
    }

    #[cfg(test)]
    pub(super) fn from_test_database_without_family_admission(database: Database) -> Self {
        Self::from_open_database(
            database,
            Arc::new(RepositoryMutationAdmissionRegistry::new()),
        )
    }

    #[cfg(test)]
    async fn initialize_or_validate_isolated(
        database: Database,
    ) -> Result<Self, CoordinationStoreError> {
        let repository_mutations = Arc::new(RepositoryMutationAdmissionRegistry::new());
        let connection = database.connect()?;
        let found_schema = SchemaContract::read(&connection).await?;
        if found_schema.is_empty() {
            return Self::initialize_fresh(database, repository_mutations).await;
        }
        let contract = CanonicalSchemaContract::compiled().await?;
        if found_schema.as_slice() != contract.objects() {
            return Err(CoordinationStoreError::UnsupportedSchema {
                found: found_schema.iter().map(SchemaObject::diagnostic).collect(),
            });
        }
        let metadata = schema_metadata(&connection).await?;
        if metadata != contract.metadata() {
            return Err(CoordinationStoreError::SchemaIdentityMismatch {
                found: metadata
                    .iter()
                    .find(|(key, _)| key == "schema_identity")
                    .map(|(_, value)| value.clone()),
            });
        }
        Ok(Self::from_open_database(database, repository_mutations))
    }

    pub(super) async fn planning_transition_guard(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.planning_transitions).lock_owned().await
    }

    pub(super) async fn repository_mutation_guard(
        &self,
        repository_directory: &str,
    ) -> Result<RepositoryMutationGuard, RetainedRepositoryMutationDiagnostic> {
        self.repository_mutations
            .acquire(repository_directory)
            .await
    }

    pub(super) const fn repository_mutation_registry(
        &self,
    ) -> &Arc<RepositoryMutationAdmissionRegistry> {
        &self.repository_mutations
    }

    pub(super) async fn create_receipt(
        &self,
        actor_provenance: &WorkspaceProvenanceKey,
        actor_repository: &CanonicalRepositoryRoot,
        request_key: &CreateRequestKey,
    ) -> Result<Option<CoordinatorCreateResult>, CoordinationStoreError> {
        let connection = self.database.connect()?;
        let Some(actor) =
            active_create_workspace(&connection, actor_provenance, actor_repository).await?
        else {
            return Ok(None);
        };
        semantic_create_result(&connection, &actor, request_key).await
    }

    pub(super) async fn create(
        &self,
        authored: AuthoredCreateIntent,
    ) -> Result<CoordinatorCreateResult, CoordinationStoreError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::CreateHierarchy,
            MutationClassification::CreateHierarchy,
        )
        .await?;
        let result = execute_create_in_transaction(&transaction, authored).await;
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

    pub async fn execute(
        &self,
        command: &NormalizedCommand,
    ) -> Result<CommandResult, CoordinationStoreError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::ExecuteCoordinationCommand,
            command.mutation_classification(),
        )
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

    #[cfg(test)]
    pub(super) async fn import_test_packet(
        &self,
        packet: BootstrapPacket,
        canonical_repository: CanonicalRepositoryRoot,
    ) -> Result<WorkspaceId, CoordinationStoreError> {
        let title = Title::normalize("Test workspace")?;
        let display_label =
            WorkspaceDisplayLabel::for_repository(title.as_str(), &canonical_repository)?;
        let command = NormalizedBootstrapImport::for_caller(
            CommandId::generate(),
            WorkspaceAllocationCursor::ZERO,
            packet,
            title,
            display_label,
            WorkspaceProvenanceKey::for_repository(&canonical_repository),
            canonical_repository,
        );
        let workspace_id = command.workspace_id().clone();
        self.execute(&NormalizedCommand::BootstrapImport(command))
            .await?;
        Ok(workspace_id)
    }
}

async fn execute_create_in_transaction(
    transaction: &Connection,
    authored: AuthoredCreateIntent,
) -> Result<CoordinatorCreateResult, CoordinationStoreError> {
    let supplied_authorization = authored.authorization.as_ref().map(|authorization| {
        (
            &authorization.frozen.assignment_path,
            authorization.frozen.generation,
            &authorization.context_digest,
        )
    });
    let expected_key = CreateRequestKey::derive(
        &authored.actor_repository,
        authored.parent.as_ref(),
        &authored.title,
        authored.expected_cursor,
        supplied_authorization,
    )?;
    if expected_key != authored.request_key {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "normalized create request key diverges from its authored fields".into(),
        });
    }

    let active_actor = active_create_workspace(
        transaction,
        &authored.actor_provenance,
        &authored.actor_repository,
    )
    .await?;
    if let Some(actor) = &active_actor
        && let Some(result) =
            semantic_create_result(transaction, actor, &authored.request_key).await?
    {
        return Ok(result);
    }

    let (actor, target, parent_entity_id, workspace_bootstrap) = match (
        authored.parent.as_ref(),
        authored.authorization.as_ref(),
        active_actor,
    ) {
        (None, None, Some(actor)) => (actor.clone(), actor, None, None),
        (None, None, None) => {
            if authored.expected_cursor != WorkspaceAllocationCursor::ZERO {
                return Err(CoordinationStoreError::CreateWorkspaceMissing {
                    provenance_key: authored.actor_provenance.clone(),
                    expected: authored.expected_cursor,
                });
            }
            let bootstrap = WorkspaceBootstrap::generate(
                authored.workspace_title.clone(),
                authored.actor_provenance.clone(),
                authored.display_label.clone(),
                authored.actor_repository.clone(),
            );
            let authority = bootstrap.frozen_authority();
            (authority.clone(), authority, None, Some(bootstrap))
        }
        (Some(parent), Some(authorization), Some(actor)) => {
            if authorization.parent_path != *parent
                || authorization.expected_cursor != authored.expected_cursor
                || authorization.frozen.actor != actor
            {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: 0,
                    reason: "resolved create authorization diverges from its authored intent"
                        .into(),
                });
            }
            require_active_frozen_workspace(transaction, &authorization.frozen.target).await?;
            require_current_create_authorization(transaction, authorization).await?;
            require_active_parent(
                transaction,
                &authorization.frozen.target.workspace_id,
                parent,
                &authorization.parent_entity_id,
            )
            .await?;
            (
                actor,
                authorization.frozen.target.clone(),
                Some(authorization.parent_entity_id.clone()),
                None,
            )
        }
        (Some(_), _, None) => {
            return Err(CoordinationStoreError::CreateWorkspaceMissing {
                provenance_key: authored.actor_provenance.clone(),
                expected: authored.expected_cursor,
            });
        }
        _ => {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: "normalized create authorization shape is inconsistent".into(),
            });
        }
    };

    let observed_cursor = if workspace_bootstrap.is_some() {
        WorkspaceAllocationCursor::ZERO
    } else {
        active_workspace_allocation_cursor(transaction, &target).await?
    };
    if observed_cursor != authored.expected_cursor {
        return Err(CoordinationStoreError::CreateCursorMismatch {
            expected: authored.expected_cursor,
            actual: observed_cursor,
        });
    }
    authored.expected_cursor.checked_next()?;
    let expected_workspace_sequence = workspace_sequence(transaction, &target.workspace_id).await?;
    let intent = NormalizedCreateIntent::bind(
        authored,
        expected_workspace_sequence,
        actor,
        target,
        parent_entity_id,
        workspace_bootstrap,
    )?;
    let command = NormalizedCommand::Create(Box::new(intent));
    let result = execute_bound_command(transaction, &command).await?;
    result
        .create_result()
        .cloned()
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: result.event.sequence,
            reason: "canonical create command committed without its specialized receipt".into(),
        })
}

async fn active_create_workspace(
    connection: &Connection,
    provenance_key: &WorkspaceProvenanceKey,
    canonical_repository: &CanonicalRepositoryRoot,
) -> Result<Option<FrozenWorkspaceAuthority>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, incarnation, provenance_key, canonical_repository
             FROM coordination_workspace_runtime
             WHERE provenance_key = ? OR canonical_repository = ?
             ORDER BY workspace_id
             LIMIT 2",
            vec![
                Value::Text(provenance_key.as_str().to_owned()),
                Value::Text(canonical_repository.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let workspace = FrozenWorkspaceAuthority {
        workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
        incarnation: WorkspaceIncarnationId::parse(row.get::<String>(1)?)?,
        provenance_key: WorkspaceProvenanceKey::parse(row.get::<String>(2)?)?,
        canonical_repository: CanonicalRepositoryRoot::normalize(row.get::<String>(3)?)?,
    };
    if rows.next().await?.is_some()
        || workspace.provenance_key
            != WorkspaceProvenanceKey::for_repository(&workspace.canonical_repository)
        || &workspace.provenance_key != provenance_key
        || &workspace.canonical_repository != canonical_repository
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "create caller identity does not uniquely bind an active workspace".into(),
        });
    }
    Ok(Some(workspace))
}

async fn require_active_frozen_workspace(
    connection: &Connection,
    workspace: &FrozenWorkspaceAuthority,
) -> Result<(), CoordinationStoreError> {
    if !exists(
        connection,
        "SELECT 1
         FROM coordination_workspace_runtime
         WHERE workspace_id = ? AND incarnation = ?
           AND provenance_key = ? AND canonical_repository = ?
         LIMIT 1",
        vec![
            Value::Text(workspace.workspace_id.to_string()),
            Value::Text(workspace.incarnation.to_string()),
            Value::Text(workspace.provenance_key.as_str().to_owned()),
            Value::Text(workspace.canonical_repository.as_str().to_owned()),
        ],
    )
    .await?
        || workspace.provenance_key
            != WorkspaceProvenanceKey::for_repository(&workspace.canonical_repository)
    {
        return Err(CoordinationStoreError::CreateTargetWorkspaceStale {
            provenance_key: workspace.provenance_key.clone(),
        });
    }
    Ok(())
}

async fn require_current_create_authorization(
    connection: &Connection,
    authorization: &CoordinatorCreateAuthorization,
) -> Result<(), CoordinationStoreError> {
    let frozen = &authorization.frozen;
    let required_stage = if frozen.parent_reauthoring.is_some() {
        "reauthoring"
    } else {
        "authored_planning"
    };
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_action_projection action
         JOIN coordination_role_assignment_context context
           ON context.assignment_id = action.assignment_id
         WHERE action.assignment_id = ?
           AND action.workspace_id = ?
           AND action.target_path = ?
           AND action.generation = ?
           AND action.role = 'coordinator'
           AND action.action_kind = 'author'
           AND action.lifecycle_stage = ?
           AND action.state = 'checked_out'
           AND action.invalidated_sequence IS NULL
           AND context.workspace_id = ?
           AND context.target_path = ?
           AND context.generation = ?
           AND context.context_digest = ?",
        vec![
            Value::Text(frozen.assignment_id.to_string()),
            Value::Text(frozen.target.workspace_id.to_string()),
            Value::Text(frozen.assignment_path.to_string()),
            Value::Integer(to_i64(frozen.generation)?),
            Value::Text(required_stage.to_owned()),
            Value::Text(frozen.target.workspace_id.to_string()),
            Value::Text(frozen.assignment_path.to_string()),
            Value::Integer(to_i64(frozen.generation)?),
            Value::Text(authorization.context_digest.as_str().to_owned()),
        ],
    )
    .await?;
    match count {
        1 => {
            if let Some(session) = &frozen.parent_reauthoring {
                require_reauthoring_create_authorization(connection, authorization, session)
                    .await?;
            }
            Ok(())
        }
        0 => Err(CoordinationStoreError::CreateAuthorizationDenied),
        _ => Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "create authorization resolves to multiple current assignments".into(),
        }),
    }
}

async fn require_reauthoring_create_authorization(
    connection: &Connection,
    authorization: &CoordinatorCreateAuthorization,
    session: &super::parent_reauthoring::FrozenParentReauthoringAuthority,
) -> Result<(), CoordinationStoreError> {
    let frozen = &authorization.frozen;
    if frozen.stage != super::domain::LifecycleStage::Reauthoring
        || frozen.role != super::domain::CoordinationRole::Coordinator
        || frozen.action != "author"
        || frozen.actor != frozen.target
        || frozen.assignment_path != *session.scope().parent()
        || frozen.authorized_scope_id != *session.parent_entity_id()
        || frozen.planning_snapshot_id != *session.base_snapshot_id()
        || frozen.planning_snapshot_digest != *session.base_snapshot_digest()
    {
        return Err(CoordinationStoreError::CreateAuthorizationDenied);
    }
    let session_count = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_parent_reauthoring_projection session
         JOIN coordination_action_projection action
           ON action.workspace_id = session.workspace_id
          AND action.action_id = session.author_action_id
         WHERE session.workspace_id = ? AND session.session_id = ?
           AND session.parent_entity_id = ? AND session.parent_path = ?
           AND session.generation = ? AND session.accepted_snapshot_id = ?
           AND session.accepted_snapshot_digest = ? AND session.interrupted_stage = ?
           AND session.state = 'authoring'
           AND action.assignment_id = ? AND action.generation = ?
           AND action.lifecycle_stage = 'reauthoring' AND action.state = 'checked_out'
           AND action.invalidated_sequence IS NULL",
        vec![
            Value::Text(frozen.target.workspace_id.to_string()),
            Value::Text(session.session_id().as_str().to_owned()),
            Value::Text(session.parent_entity_id().to_string()),
            Value::Text(session.scope().parent().to_string()),
            Value::Integer(to_i64(session.generation().get())?),
            Value::Text(session.base_snapshot_id().to_string()),
            Value::Text(session.base_snapshot_digest().as_str().to_owned()),
            Value::Text(super::lifecycle::stage_text(session.interrupted_stage().get()).to_owned()),
            Value::Text(frozen.assignment_id.to_string()),
            Value::Integer(to_i64(frozen.generation)?),
        ],
    )
    .await?;
    if session_count != 1 {
        return Err(CoordinationStoreError::CreateAuthorizationDenied);
    }
    let parent_is_reopened = authorization.parent_path == *session.scope().parent()
        && authorization.parent_entity_id == *session.parent_entity_id();
    let parent_is_session_created = if parent_is_reopened {
        false
    } else {
        exists(
            connection,
            "SELECT 1 FROM coordination_parent_reauthoring_entities
             WHERE workspace_id = ? AND session_id = ? AND entity_id = ?
               AND canonical_path = ? AND entity_kind <> 'task' LIMIT 1",
            vec![
                Value::Text(frozen.target.workspace_id.to_string()),
                Value::Text(session.session_id().as_str().to_owned()),
                Value::Text(authorization.parent_entity_id.to_string()),
                Value::Text(authorization.parent_path.to_string()),
            ],
        )
        .await?
    };
    if !parent_is_reopened && !parent_is_session_created {
        return Err(CoordinationStoreError::CreateAuthorizationDenied);
    }
    Ok(())
}

async fn require_active_parent(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    parent: &HierarchyPath,
    parent_entity_id: &EntityId,
) -> Result<(), CoordinationStoreError> {
    if !exists(
        connection,
        "SELECT 1
         FROM coordination_entity_projection
         WHERE workspace_id = ? AND canonical_path = ? AND entity_id = ?
           AND archived = 0
         LIMIT 1",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(parent.to_string()),
            Value::Text(parent_entity_id.to_string()),
        ],
    )
    .await?
    {
        return Err(CoordinationStoreError::UnknownEntity(parent.clone()));
    }
    Ok(())
}

async fn active_workspace_allocation_cursor(
    connection: &Connection,
    workspace: &FrozenWorkspaceAuthority,
) -> Result<WorkspaceAllocationCursor, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT cursor
             FROM coordination_workspace_cursor
             WHERE workspace_id = ? AND incarnation = ?
             LIMIT 1",
            vec![
                Value::Text(workspace.workspace_id.to_string()),
                Value::Text(workspace.incarnation.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "active workspace '{}' has no allocation cursor",
                workspace.workspace_id
            ),
        })?;
    WorkspaceAllocationCursor::from_sql(row.get::<i64>(0)?).map_err(CoordinationStoreError::Model)
}

pub(super) async fn execute_in_transaction(
    transaction: &Connection,
    command: &NormalizedCommand,
) -> Result<CommandResult, CoordinationStoreError> {
    if let NormalizedCommand::BootstrapImport(command) = command {
        return execute_bootstrap_import_in_transaction(transaction, command).await;
    }
    execute_bound_command(transaction, command).await
}

struct ActiveImportWorkspace {
    workspace_id: WorkspaceId,
    incarnation: WorkspaceIncarnationId,
    provenance_key: WorkspaceProvenanceKey,
    repository: CanonicalRepositoryRoot,
    workspace_sequence: u64,
    allocation_cursor: WorkspaceAllocationCursor,
}

async fn execute_bootstrap_import_in_transaction(
    transaction: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<CommandResult, CoordinationStoreError> {
    if command.workspace_bootstrap().is_some()
        && let Some(result) = semantic_import_result(transaction, command).await?
    {
        return Ok(result);
    }

    let bound = match active_import_workspace(transaction, command).await? {
        Some(active) => {
            let expected_cursor = {
                let requested = command.expected_workspace_cursor();
                #[cfg(test)]
                {
                    if command.workspace_bootstrap().is_none()
                        && requested.get() == active.workspace_sequence
                    {
                        active.allocation_cursor
                    } else {
                        requested
                    }
                }
                #[cfg(not(test))]
                {
                    requested
                }
            };
            let bound = command.bind_existing(
                active.workspace_id,
                active.incarnation,
                active.workspace_sequence,
                expected_cursor,
                active.provenance_key,
                active.repository,
            );
            if let Some(result) = semantic_import_result(transaction, &bound).await? {
                return Ok(result);
            }
            if expected_cursor != active.allocation_cursor {
                return Err(CoordinationStoreError::ImportCursorMismatch {
                    provenance_key: bound.provenance_key().clone(),
                    expected: expected_cursor,
                    actual: active.allocation_cursor,
                });
            }
            bound
        }
        None => {
            if command.expected_workspace_cursor() != WorkspaceAllocationCursor::ZERO {
                return Err(CoordinationStoreError::ImportWorkspaceMissing {
                    provenance_key: command.provenance_key().clone(),
                    expected: command.expected_workspace_cursor(),
                });
            }
            command.bind_bootstrap()?
        }
    };
    execute_bound_command(transaction, &NormalizedCommand::BootstrapImport(bound)).await
}

async fn active_import_workspace(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<Option<ActiveImportWorkspace>, CoordinationStoreError> {
    let direct_workspace = command.workspace_bootstrap().is_none();
    let (query, parameters) = if direct_workspace {
        (
            "SELECT workspace_id, incarnation, provenance_key, canonical_repository
             FROM coordination_workspace_runtime
             WHERE workspace_id = ?
             ORDER BY workspace_id
             LIMIT 2",
            vec![Value::Text(command.workspace_id().to_string())],
        )
    } else {
        (
            "SELECT workspace_id, incarnation, provenance_key, canonical_repository
             FROM coordination_workspace_runtime
             WHERE provenance_key = ? OR canonical_repository = ?
             ORDER BY workspace_id
             LIMIT 2",
            vec![
                Value::Text(command.provenance_key().as_str().to_owned()),
                Value::Text(command.canonical_repository().as_str().to_owned()),
            ],
        )
    };
    let mut rows = connection.sql_query(query, parameters).await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let workspace_id = WorkspaceId::parse(row.get::<String>(0)?)?;
    let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(1)?)?;
    let provenance_key = WorkspaceProvenanceKey::parse(row.get::<String>(2)?)?;
    let repository = CanonicalRepositoryRoot::normalize(row.get::<String>(3)?)?;
    if rows.next().await?.is_some()
        || (!direct_workspace
            && (provenance_key != *command.provenance_key()
                || repository != *command.canonical_repository()))
        || provenance_key != WorkspaceProvenanceKey::for_repository(&repository)
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "import caller identity does not uniquely bind an active workspace".into(),
        });
    }
    let workspace_sequence = workspace_sequence(connection, &workspace_id).await?;
    let mut cursor_rows = connection
        .sql_query(
            "SELECT incarnation, cursor
             FROM coordination_workspace_cursor
             WHERE workspace_id = ?
             LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let cursor_row =
        cursor_rows
            .next()
            .await?
            .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                sequence: 0,
                reason: format!("active workspace '{workspace_id}' has no allocation cursor"),
            })?;
    let cursor_incarnation = WorkspaceIncarnationId::parse(cursor_row.get::<String>(0)?)?;
    if cursor_incarnation != incarnation {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "active workspace '{workspace_id}' cursor belongs to another incarnation"
            ),
        });
    }
    Ok(Some(ActiveImportWorkspace {
        workspace_id,
        incarnation,
        provenance_key,
        repository,
        workspace_sequence,
        allocation_cursor: WorkspaceAllocationCursor::from_sql(cursor_row.get::<i64>(1)?)?,
    }))
}

async fn semantic_create_result(
    connection: &Connection,
    actor: &FrozenWorkspaceAuthority,
    request_key: &CreateRequestKey,
) -> Result<Option<CoordinatorCreateResult>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT receipt.target_workspace_id, receipt.target_incarnation,
                    receipt.intent_digest, receipt.intent_json, receipt.event_id,
                    receipt.kind, receipt.canonical_path, receipt.result_cursor,
                    receipt.result_json, receipt.authorization_json,
                    event.sequence, event.workspace_sequence,
                    event.command_json, event.payload_json
             FROM coordination_create_receipts receipt
             LEFT JOIN coordination_events event ON event.event_id = receipt.event_id
             WHERE receipt.actor_workspace_id = ?
               AND receipt.actor_incarnation = ?
               AND receipt.request_key = ?
             LIMIT 1",
            vec![
                Value::Text(actor.workspace_id.to_string()),
                Value::Text(actor.incarnation.to_string()),
                Value::Text(request_key.as_str().to_owned()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let target_workspace_id = WorkspaceId::parse(row.get::<String>(0)?)?;
    let target_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(1)?)?;
    let intent_digest = ContentDigest::parse(row.get::<String>(2)?)?;
    let intent_json = row.get::<String>(3)?;
    let event_id = EventId::parse(row.get::<String>(4)?)?;
    let stored_kind = row.get::<String>(5)?;
    let canonical_path = HierarchyPath::parse(&row.get::<String>(6)?).map_err(ModelError::from)?;
    let result_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(7)?)?;
    let result_json = row.get::<String>(8)?;
    let authorization_json = row.get::<Option<String>>(9)?;
    let event_sequence = row
        .get::<Option<i64>>(10)?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "create receipt references a missing event".into(),
        })
        .and_then(|value| from_i64(value, 0))?;
    let workspace_sequence = row
        .get::<Option<i64>>(11)?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "create receipt event has no workspace sequence".into(),
        })
        .and_then(|value| from_i64(value, event_sequence))?;
    let event_command = serde_json::from_str::<NormalizedCommand>(&row.get::<String>(12)?)
        .map_err(|error| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!("create receipt event command is invalid: {error}"),
        })?;
    let event_intent = match event_command {
        NormalizedCommand::Create(intent) => intent,
        _ => {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence: event_sequence,
                reason: "create receipt event does not contain a create command".into(),
            });
        }
    };
    let event_payload = serde_json::from_str::<StoredEventPayload>(&row.get::<String>(13)?)
        .map_err(|error| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!("create receipt event payload is invalid: {error}"),
        })?;
    let StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(created_event)) =
        event_payload
    else {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "create receipt event does not contain a canonical creation payload".into(),
        });
    };
    let intent = serde_json::from_str::<NormalizedCreateIntent>(&intent_json).map_err(|error| {
        CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!("create receipt intent is invalid: {error}"),
        }
    })?;
    let result =
        serde_json::from_str::<CoordinatorCreateResult>(&result_json).map_err(|error| {
            CoordinationStoreError::CorruptLedger {
                sequence: event_sequence,
                reason: format!("create receipt result is invalid: {error}"),
            }
        })?;
    let expected_authorization = intent
        .authorization()
        .map(serde_json::to_string)
        .transpose()?;
    let expected_session_origin = intent
        .authorization()
        .and_then(|authorization| authorization.frozen.parent_reauthoring.as_ref())
        .map(|authority| authority.session_id());
    let expected_intent_digest = sha256::digest_hex(intent_json.as_bytes());
    let target = intent.target();
    if intent.request_key() != request_key
        || intent.actor() != actor
        || target.workspace_id != target_workspace_id
        || target.incarnation != target_incarnation
        || event_intent.as_ref() != &intent
        || created_event.intent() != &intent
        || created_event.path() != &canonical_path
        || created_event.parent_reauthoring_session_origin() != expected_session_origin
        || intent_digest.as_str() != expected_intent_digest
        || authorization_json != expected_authorization
        || stored_kind != entity_kind_name(intent.kind())
        || canonical_path.kind() != intent.kind()
        || result.kind != CoordinatorCreateKind::from_entity_kind(intent.kind())
        || result.path != canonical_path.to_string()
        || result.workspace_cursor != result_cursor.get()
        || result.actor_workspace != actor.provenance_key
        || result.target_workspace != target.provenance_key
        || serde_json::to_string(&result)? != result_json
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "create receipt does not preserve its exact request and result".into(),
        });
    }
    if !frozen_workspace_is_active(connection, target).await? {
        return Ok(None);
    }
    let event = read_event(connection, event_sequence, workspace_sequence).await?;
    if event.event_id != event_id
        || event.workspace_id != target_workspace_id
        || event.incarnation != target_incarnation
        || event.kind != StoredEventKind::EntityCreated
        || event.subject_path.as_ref() != Some(&canonical_path)
        || event.allocation_cursor != Some(result_cursor)
        || !exists(
            connection,
            "SELECT 1
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ? AND event_id = ?
               AND canonical_path = ? AND kind = ? AND cursor = ?
             LIMIT 1",
            vec![
                Value::Text(target_workspace_id.to_string()),
                Value::Text(target_incarnation.to_string()),
                Value::Text(event_id.to_string()),
                Value::Text(canonical_path.to_string()),
                Value::Text(stored_kind),
                Value::Integer(result_cursor.as_sql()),
            ],
        )
        .await?
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "create receipt diverges from its event and allocation history".into(),
        });
    }
    Ok(Some(result))
}

async fn frozen_workspace_is_active(
    connection: &Connection,
    workspace: &FrozenWorkspaceAuthority,
) -> Result<bool, CoordinationStoreError> {
    exists(
        connection,
        "SELECT 1
         FROM coordination_workspace_runtime
         WHERE workspace_id = ? AND incarnation = ?
           AND provenance_key = ? AND canonical_repository = ?
         LIMIT 1",
        vec![
            Value::Text(workspace.workspace_id.to_string()),
            Value::Text(workspace.incarnation.to_string()),
            Value::Text(workspace.provenance_key.as_str().to_owned()),
            Value::Text(workspace.canonical_repository.as_str().to_owned()),
        ],
    )
    .await
}

async fn semantic_import_result(
    connection: &Connection,
    command: &NormalizedBootstrapImport,
) -> Result<Option<CommandResult>, CoordinationStoreError> {
    let request_key = command.request_key();
    let mut rows = connection
        .sql_query(
            "SELECT receipt.canonical_repository, receipt.workspace_id,
                    receipt.incarnation, receipt.packet_digest,
                    receipt.expected_cursor, receipt.event_id,
                    receipt.result_cursor, receipt.result_json,
                    event.sequence, event.workspace_sequence
             FROM coordination_import_receipts receipt
             LEFT JOIN coordination_events event ON event.event_id = receipt.event_id
             WHERE receipt.provenance_key = ? AND receipt.request_key = ?
             LIMIT 1",
            vec![
                Value::Text(command.provenance_key().as_str().to_owned()),
                Value::Text(request_key),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let repository = CanonicalRepositoryRoot::normalize(row.get::<String>(0)?)?;
    let workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
    let incarnation = WorkspaceIncarnationId::parse(row.get::<String>(2)?)?;
    let packet_digest = ContentDigest::parse(row.get::<String>(3)?)?;
    let expected_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(4)?)?;
    let event_id = EventId::parse(row.get::<String>(5)?)?;
    let result_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(6)?)?;
    let result_json = row.get::<String>(7)?;
    let event_sequence = row
        .get::<Option<i64>>(8)?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "import receipt references a missing event".into(),
        })
        .and_then(|value| from_i64(value, 0))?;
    let workspace_sequence = row
        .get::<Option<i64>>(9)?
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "import receipt event has no workspace sequence".into(),
        })
        .and_then(|value| from_i64(value, event_sequence))?;

    if repository != *command.canonical_repository()
        || packet_digest != *command.packet().digest()
        || expected_cursor != command.expected_workspace_cursor()
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "import receipt identity diverges from its request key".into(),
        });
    }
    if !exists(
        connection,
        "SELECT 1
         FROM coordination_workspace_runtime
         WHERE workspace_id = ? AND incarnation = ?
           AND provenance_key = ? AND canonical_repository = ?
         LIMIT 1",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(incarnation.to_string()),
            Value::Text(command.provenance_key().as_str().to_owned()),
            Value::Text(command.canonical_repository().as_str().to_owned()),
        ],
    )
    .await?
    {
        return Ok(None);
    }

    let event = read_event(connection, event_sequence, workspace_sequence).await?;
    let result = serde_json::from_str::<ImportResult>(&result_json).map_err(|error| {
        CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!("import receipt result is invalid: {error}"),
        }
    })?;
    let document_count = u32::try_from(command.packet().documents().len()).map_err(|_| {
        CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "import packet document count exceeds its stored result domain".into(),
        }
    })?;
    let retired_allocation_count = u32::try_from(command.packet().retired_allocations().len())
        .map_err(|_| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "import packet retired allocation count exceeds its result domain".into(),
        })?;
    if event.event_id != event_id
        || event.workspace_id != workspace_id
        || event.incarnation != incarnation
        || event.kind != StoredEventKind::BootstrapImported
        || event.allocation_cursor != Some(result_cursor)
        || result.workspace != *command.provenance_key()
        || result.project_path != command.packet().project_path().to_string()
        || result.packet_digest != command.packet().digest().as_str()
        || result.workspace_cursor != result_cursor.get()
        || result.document_count != document_count
        || result.retired_allocation_count != retired_allocation_count
    {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "import receipt result diverges from its event and packet".into(),
        });
    }
    Ok(Some(CommandResult {
        event,
        create_result: None,
        import_result: Some(result),
    }))
}

async fn execute_bound_command(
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
    let workspace_sequence =
        actual_sequence
            .checked_add(1)
            .ok_or_else(|| CoordinationStoreError::CorruptLedger {
                sequence: anticipated_event_sequence,
                reason: "core workspace event sequence overflow".to_owned(),
            })?;
    let incarnation = event_incarnation(transaction, &payload).await?;
    let previous_allocation_cursor = if payload.kind().advances_allocation_cursor() {
        Some(
            allocation_cursor_before_event(
                transaction,
                command.workspace_id(),
                &incarnation,
                &payload,
            )
            .await?,
        )
    } else {
        None
    };
    let allocation_cursor = previous_allocation_cursor
        .map(WorkspaceAllocationCursor::checked_next)
        .transpose()?;
    let event_id = EventId::generate();
    transaction
        .sql_execute(
            "INSERT INTO coordination_events (
                event_id, workspace_sequence, workspace_id, incarnation,
                allocation_cursor, command_id, kind, subject_path, command_json,
                payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(command.workspace_id().to_string()),
                Value::Text(incarnation.to_string()),
                allocation_cursor.map_or(Value::Null, |cursor| Value::Integer(cursor.as_sql())),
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

    let application = EventApplication {
        event_id: &event_id,
        incarnation: &incarnation,
        previous_allocation_cursor,
        allocation_cursor,
        mode: EventApplicationMode::Live,
    };
    apply_payload(
        transaction,
        &payload,
        workspace_sequence,
        event_sequence,
        &application,
    )
    .await?;
    let (create_result, import_result) =
        insert_specialized_receipt(transaction, command, &command_json, &payload, &application)
            .await?;

    transaction
        .sql_execute(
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
            incarnation,
            allocation_cursor,
            command_id: command.command_id().clone(),
            kind: payload.kind(),
            subject_path: payload.subject_path().cloned(),
        },
        create_result,
        import_result,
    })
}

pub(super) async fn published_snapshot_for_result(
    connection: &Connection,
    result: &CommandResult,
) -> Result<(PlanningSnapshotId, ContentDigest), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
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
        let validation_connection = self.database.connect()?;
        super::lifecycle::validate_parent_reauthoring_rebuild_read_only(&validation_connection)
            .await?;
        let mut connection = self.database.connect()?;
        let transaction = super::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::RebuildProjections,
            MutationClassification::RebuildProjections,
        )
        .await?;
        super::transaction_boundary::enter_projection_rebuild_guard(&transaction).await?;
        super::parent_reauthoring_storage::clear_for_rebuild(&transaction).await?;
        super::issue_storage::clear_for_rebuild(&transaction).await?;
        transaction
            .sql_execute_batch(
                "DELETE FROM coordination_planning_review_report_findings;
                 DELETE FROM coordination_planning_review_evidence;
                 DELETE FROM coordination_findings;
                 DELETE FROM coordination_verification_runs;
                 DELETE FROM coordination_role_assignment_context;
                 DELETE FROM coordination_action_dependencies;
                 DELETE FROM coordination_action_projection;
                 DELETE FROM coordination_lifecycle_decisions;
                 DELETE FROM coordination_project_planning_projection;
                 DELETE FROM coordination_allocation_history;
                 DELETE FROM coordination_workspace_cursor;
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
        apply_replay_events(&transaction, &events).await?;
        super::issue_storage::seed_rebuilt_workspaces(&transaction).await?;
        validate_specialized_receipts_read_only(&transaction).await?;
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
        super::transaction_boundary::leave_projection_rebuild_guard(&transaction).await?;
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
            .sql_query(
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
            .sql_query(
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
            .sql_execute_batch("DROP TRIGGER coordination_events_no_update;")
            .await?;
        connection
            .sql_execute(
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
            "incarnation" => "UPDATE coordination_events SET incarnation = ? WHERE sequence = ?",
            "allocation_cursor" => {
                "UPDATE coordination_events SET allocation_cursor = ? WHERE sequence = ?"
            }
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
            .sql_execute_batch("DROP TRIGGER IF EXISTS coordination_events_no_update;")
            .await?;
        connection
            .sql_execute(sql, vec![value, Value::Integer(to_i64(sequence)?)])
            .await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn execute_test_sql(&self, sql: &str) -> Result<(), CoordinationStoreError> {
        let connection = self.database.connect()?;
        connection.sql_execute_batch(sql).await?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) async fn from_database_isolated(
        database: Database,
    ) -> Result<Self, CoordinationStoreError> {
        Self::initialize_or_validate_isolated(database).await
    }
}

#[cfg(test)]
async fn table_names(connection: &Connection) -> Result<Vec<String>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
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

#[cfg(test)]
async fn schema_metadata(
    connection: &Connection,
) -> Result<Vec<(String, String)>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT key, value
             FROM coordination_schema_metadata
             ORDER BY key",
            Vec::<Value>::new(),
        )
        .await?;
    let mut metadata = Vec::new();
    while let Some(row) = rows.next().await? {
        metadata.push((row.get::<String>(0)?, row.get::<String>(1)?));
    }
    Ok(metadata)
}

async fn idempotent_result(
    connection: &Connection,
    command: &NormalizedCommand,
    command_json: &str,
) -> Result<Option<CommandResult>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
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
    Ok(Some(CommandResult {
        event,
        create_result: None,
        import_result: None,
    }))
}

async fn prepare_payload(
    connection: &Connection,
    command: &NormalizedCommand,
    anticipated_event_sequence: u64,
) -> Result<StoredEventPayload, CoordinationStoreError> {
    let planning = match command {
        NormalizedCommand::Create(_)
        | NormalizedCommand::EditDocument(_)
        | NormalizedCommand::PublishRevision(_)
        | NormalizedCommand::PublishSnapshot(_)
        | NormalizedCommand::RecordFinding(_)
        | NormalizedCommand::BootstrapImport(_) => {
            prepare_planning_event(connection, command, anticipated_event_sequence).await?
        }
    };
    debug_assert_eq!(
        planning.mutation_classification(),
        command.mutation_classification()
    );
    Ok(StoredEventPayload::Planning(planning))
}

async fn apply_payload(
    connection: &Connection,
    payload: &StoredEventPayload,
    workspace_sequence: u64,
    event_sequence: u64,
    application: &EventApplication<'_>,
) -> Result<(), CoordinationStoreError> {
    match payload {
        StoredEventPayload::Planning(payload) => {
            if let PlanningEventPayload::CanonicalEntityCreated(event) = payload
                && let Some(bootstrap) = event.intent().workspace_bootstrap()
            {
                if bootstrap.workspace_id() != payload.workspace_id()
                    || bootstrap.frozen_authority() != *event.intent().target()
                    || bootstrap.provenance_key()
                        != &WorkspaceProvenanceKey::for_repository(bootstrap.canonical_repository())
                {
                    return Err(CoordinationStoreError::CorruptLedger {
                        sequence: event_sequence,
                        reason: "create workspace bootstrap identity is inconsistent".into(),
                    });
                }
                apply_workspace_bootstrap(
                    connection,
                    bootstrap.workspace_id(),
                    bootstrap.title(),
                    bootstrap.display_label(),
                    bootstrap.incarnation(),
                    bootstrap.canonical_repository(),
                )
                .await?;
                if application.mode == EventApplicationMode::Live {
                    super::issue_storage::initialize_workspace(
                        connection,
                        bootstrap.workspace_id(),
                    )
                    .await?;
                }
            }
            if let PlanningEventPayload::BootstrapImported(event) = payload
                && let Some(bootstrap) = event.workspace_bootstrap()
            {
                if bootstrap.workspace_id() != payload.workspace_id()
                    || bootstrap.incarnation() != event.incarnation()
                    || bootstrap.provenance_key() != event.provenance_key()
                    || bootstrap.canonical_repository() != event.canonical_repository()
                    || bootstrap.provenance_key()
                        != &WorkspaceProvenanceKey::for_repository(bootstrap.canonical_repository())
                {
                    return Err(CoordinationStoreError::CorruptLedger {
                        sequence: event_sequence,
                        reason: "import workspace bootstrap identity is inconsistent".into(),
                    });
                }
                apply_workspace_bootstrap(
                    connection,
                    bootstrap.workspace_id(),
                    bootstrap.title(),
                    bootstrap.display_label(),
                    bootstrap.incarnation(),
                    bootstrap.canonical_repository(),
                )
                .await?;
                if application.mode == EventApplicationMode::Live {
                    super::issue_storage::initialize_workspace(
                        connection,
                        bootstrap.workspace_id(),
                    )
                    .await?;
                }
            }
            apply_planning_event(connection, payload, event_sequence).await?;
            if let PlanningEventPayload::CanonicalEntityCreated(event) = payload
                && let Some(session_id) = event.parent_reauthoring_session_origin()
                && exists(
                    connection,
                    "SELECT 1 FROM sqlite_schema
                     WHERE type = 'table' AND name = 'coordination_parent_reauthoring_entities'",
                    Vec::new(),
                )
                .await?
            {
                super::parent_reauthoring_storage::insert_created_entity(
                    connection,
                    &event.intent().target().workspace_id,
                    session_id,
                    event.entity_id(),
                    event.path(),
                    event_sequence,
                )
                .await
                .map_err(|error| CoordinationStoreError::CorruptLedger {
                    sequence: event_sequence,
                    reason: error.to_string(),
                })?;
            }
            if let Some(cursor) = application.allocation_cursor {
                record_planning_allocations(
                    connection,
                    payload,
                    application.incarnation,
                    application.event_id,
                    cursor,
                )
                .await?;
            }
        }
    }
    apply_workspace_allocation_cursor(
        connection,
        payload.workspace_id(),
        application,
        event_sequence,
    )
    .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_projection_metadata (
                workspace_id, last_workspace_sequence, last_event_sequence, schema_identity
             ) VALUES (?, ?, ?, ?)
             ON CONFLICT (workspace_id) DO UPDATE SET
                last_workspace_sequence = excluded.last_workspace_sequence,
                last_event_sequence = excluded.last_event_sequence",
            vec![
                Value::Text(payload.workspace_id().to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(PROJECTION_SCHEMA_IDENTITY.to_owned()),
            ],
        )
        .await?;
    Ok(())
}

async fn apply_workspace_bootstrap(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    title: &Title,
    workspace_key: &WorkspaceDisplayLabel,
    incarnation: &WorkspaceIncarnationId,
    canonical_repository: &CanonicalRepositoryRoot,
) -> Result<(), CoordinationStoreError> {
    let provenance_key = WorkspaceProvenanceKey::for_repository(canonical_repository);
    connection
        .sql_execute(
            "INSERT INTO coordination_workspace_projection (workspace_id, title) VALUES (?, ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(title.as_str().to_owned()),
            ],
        )
        .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_workspace_runtime (
                workspace_id, provenance_key, incarnation, canonical_repository,
                display_label
             ) VALUES (?, ?, ?, ?, ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(provenance_key.as_str().to_owned()),
                Value::Text(incarnation.to_string()),
                Value::Text(canonical_repository.as_str().to_owned()),
                Value::Text(workspace_key.as_str().to_owned()),
            ],
        )
        .await?;
    Ok(())
}

async fn event_incarnation(
    connection: &Connection,
    payload: &StoredEventPayload,
) -> Result<WorkspaceIncarnationId, CoordinationStoreError> {
    if let StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(event)) =
        payload
        && event.intent().workspace_bootstrap().is_some()
    {
        return Ok(event.intent().target().incarnation.clone());
    }
    if let StoredEventPayload::Planning(PlanningEventPayload::BootstrapImported(event)) = payload {
        return Ok(event.incarnation().clone());
    }
    let workspace_id = payload.workspace_id();
    let mut rows = connection
        .sql_query(
            "SELECT incarnation
             FROM coordination_workspace_runtime
             WHERE workspace_id = ?
             LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownWorkspace(workspace_id.clone()))?;
    WorkspaceIncarnationId::parse(row.get::<String>(0)?).map_err(CoordinationStoreError::Model)
}

async fn allocation_cursor_before_event(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &WorkspaceIncarnationId,
    payload: &StoredEventPayload,
) -> Result<WorkspaceAllocationCursor, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT incarnation, cursor
             FROM coordination_workspace_cursor
             WHERE workspace_id = ?
             LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        let private_create_bootstrap = matches!(
            payload,
            StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(event))
                if event.intent().workspace_bootstrap().is_some()
        );
        let private_import_bootstrap = matches!(
            payload,
            StoredEventPayload::Planning(PlanningEventPayload::BootstrapImported(event))
                if event.workspace_bootstrap().is_some()
        );
        if private_create_bootstrap || private_import_bootstrap {
            return Ok(WorkspaceAllocationCursor::ZERO);
        }
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!("workspace '{workspace_id}' has no active allocation cursor"),
        });
    };
    let stored_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(0)?)?;
    if &stored_incarnation != incarnation {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!(
                "workspace '{workspace_id}' allocation cursor belongs to another incarnation"
            ),
        });
    }
    WorkspaceAllocationCursor::from_sql(row.get::<i64>(1)?).map_err(CoordinationStoreError::Model)
}

fn required_allocation_cursor(
    application: &EventApplication<'_>,
    event_sequence: u64,
) -> Result<WorkspaceAllocationCursor, CoordinationStoreError> {
    application
        .allocation_cursor
        .ok_or_else(|| CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "allocation-bearing event has no allocation cursor".to_owned(),
        })
}

async fn apply_workspace_allocation_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    application: &EventApplication<'_>,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let Some(cursor) = application.allocation_cursor else {
        return Ok(());
    };
    let previous = application.previous_allocation_cursor.ok_or_else(|| {
        CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: "allocation-bearing event has no previous cursor".to_owned(),
        }
    })?;
    let affected = if previous == WorkspaceAllocationCursor::ZERO
        && !exists(
            connection,
            "SELECT 1 FROM coordination_workspace_cursor WHERE workspace_id = ? LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?
    {
        connection
            .sql_execute(
                "INSERT INTO coordination_workspace_cursor (
                    workspace_id, incarnation, cursor, last_event_id
                 ) VALUES (?, ?, ?, ?)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(application.incarnation.to_string()),
                    Value::Integer(cursor.as_sql()),
                    Value::Text(application.event_id.to_string()),
                ],
            )
            .await?
    } else {
        connection
            .sql_execute(
                "UPDATE coordination_workspace_cursor
                 SET cursor = ?, last_event_id = ?
                 WHERE workspace_id = ? AND incarnation = ? AND cursor = ?",
                vec![
                    Value::Integer(cursor.as_sql()),
                    Value::Text(application.event_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(application.incarnation.to_string()),
                    Value::Integer(previous.as_sql()),
                ],
            )
            .await?
    };
    if affected != 1 {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: event_sequence,
            reason: format!(
                "workspace '{workspace_id}' allocation cursor did not advance atomically"
            ),
        });
    }
    Ok(())
}

pub(super) async fn insert_allocation_history(
    connection: &Connection,
    record: &AllocationHistoryRecord<'_>,
) -> Result<(), CoordinationStoreError> {
    let numeric_code = u64::from(record.path.numeric_code().get());
    let checked_path = match record.path.parent() {
        Some(parent) => parent
            .child_with_code(numeric_code)
            .map_err(ModelError::from)?,
        None => HierarchyPath::project_with_code(numeric_code).map_err(ModelError::from)?,
    };
    if &checked_path != record.path {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: record.cursor.get(),
            reason: format!(
                "allocation path '{}' is not the checked path for its owner and code",
                record.path
            ),
        });
    }
    let owner_entity_id = record
        .parent_entity_id
        .map_or(Value::Null, |entity_id| Value::Text(entity_id.to_string()));
    let owner_key = record
        .parent_entity_id
        .map_or_else(|| "workspace".to_owned(), ToString::to_string);
    connection
        .sql_execute(
            "INSERT INTO coordination_allocation_history (
                workspace_id, incarnation, owner_key, owner_entity_id, entity_id,
                kind, numeric_code, canonical_path, disposition, event_id, cursor
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            vec![
                Value::Text(record.workspace_id.to_string()),
                Value::Text(record.incarnation.to_string()),
                Value::Text(owner_key),
                owner_entity_id,
                Value::Text(record.entity_id.to_string()),
                Value::Text(entity_kind_name(record.path.kind()).to_owned()),
                Value::Integer(i64::from(record.path.numeric_code().get())),
                Value::Text(record.path.to_string()),
                Value::Text(record.disposition.as_str().to_owned()),
                Value::Text(record.event_id.to_string()),
                Value::Integer(record.cursor.as_sql()),
            ],
        )
        .await?;
    Ok(())
}

async fn insert_specialized_receipt(
    connection: &Connection,
    command: &NormalizedCommand,
    _command_json: &str,
    payload: &StoredEventPayload,
    application: &EventApplication<'_>,
) -> Result<(Option<CoordinatorCreateResult>, Option<ImportResult>), CoordinationStoreError> {
    match command {
        NormalizedCommand::Create(intent) => {
            let StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(event)) =
                payload
            else {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: 0,
                    reason: "canonical create command has a non-create event payload".into(),
                });
            };
            if event.intent() != intent.as_ref() {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: 0,
                    reason: "canonical create event diverges from its normalized intent".into(),
                });
            }
            let cursor = required_allocation_cursor(application, 0)?;
            let result = CoordinatorCreateResult {
                kind: CoordinatorCreateKind::from_entity_kind(intent.kind()),
                path: event.path().to_string(),
                workspace_cursor: cursor.get(),
                actor_workspace: intent.actor().provenance_key.clone(),
                target_workspace: intent.target().provenance_key.clone(),
            };
            let intent_json = serde_json::to_string(intent)?;
            let intent_digest = sha256::digest_hex(intent_json.as_bytes());
            let result_json = serde_json::to_string(&result)?;
            let authorization_json = intent
                .authorization()
                .map(serde_json::to_string)
                .transpose()?
                .map_or(Value::Null, Value::Text);
            connection
                .sql_execute(
                    "INSERT INTO coordination_create_receipts (
                        actor_workspace_id, actor_incarnation, request_key,
                        target_workspace_id, target_incarnation, intent_digest,
                        intent_json, event_id, kind, canonical_path, result_cursor,
                        result_json, authorization_json
                     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(intent.actor().workspace_id.to_string()),
                        Value::Text(intent.actor().incarnation.to_string()),
                        Value::Text(intent.request_key().as_str().to_owned()),
                        Value::Text(intent.target().workspace_id.to_string()),
                        Value::Text(intent.target().incarnation.to_string()),
                        Value::Text(intent_digest),
                        Value::Text(intent_json),
                        Value::Text(application.event_id.to_string()),
                        Value::Text(entity_kind_name(intent.kind()).to_owned()),
                        Value::Text(event.path().to_string()),
                        Value::Integer(cursor.as_sql()),
                        Value::Text(result_json),
                        authorization_json,
                    ],
                )
                .await?;
            Ok((Some(result), None))
        }
        NormalizedCommand::BootstrapImport(command) => {
            let cursor = required_allocation_cursor(application, 0)?;
            let previous = application.previous_allocation_cursor.ok_or_else(|| {
                CoordinationStoreError::CorruptLedger {
                    sequence: 0,
                    reason: "import receipt has no expected allocation cursor".to_owned(),
                }
            })?;
            let (stored_provenance, stored_repository) =
                workspace_runtime_storage(connection, command.workspace_id()).await?;
            if stored_provenance != *command.provenance_key()
                || stored_repository != *command.canonical_repository()
                || application.incarnation != command.incarnation()
            {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence: 0,
                    reason: "import receipt authority diverges from active workspace".into(),
                });
            }
            let result = ImportResult {
                workspace: command.provenance_key().clone(),
                project_path: command.packet().project_path().to_string(),
                packet_digest: command.packet().digest().as_str().to_owned(),
                workspace_cursor: cursor.get(),
                document_count: u32::try_from(command.packet().documents().len()).map_err(
                    |_| CoordinationStoreError::CorruptLedger {
                        sequence: 0,
                        reason: "import document count exceeds its public result domain".into(),
                    },
                )?,
                retired_allocation_count: u32::try_from(
                    command.packet().retired_allocations().len(),
                )
                .map_err(|_| CoordinationStoreError::CorruptLedger {
                    sequence: 0,
                    reason: "import retired count exceeds its public result domain".into(),
                })?,
            };
            let result_json = serde_json::to_string(&result)?;
            connection
                .sql_execute(
                    "INSERT INTO coordination_import_receipts (
                        provenance_key, request_key, canonical_repository, workspace_id,
                        incarnation, packet_digest, expected_cursor, event_id,
                        result_cursor, result_json
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(command.provenance_key().as_str().to_owned()),
                        Value::Text(command.request_key()),
                        Value::Text(command.canonical_repository().as_str().to_owned()),
                        Value::Text(command.workspace_id().to_string()),
                        Value::Text(application.incarnation.to_string()),
                        Value::Text(command.packet().digest().as_str().to_owned()),
                        Value::Integer(previous.as_sql()),
                        Value::Text(application.event_id.to_string()),
                        Value::Integer(cursor.as_sql()),
                        Value::Text(result_json),
                    ],
                )
                .await?;
            Ok((None, Some(result)))
        }
        NormalizedCommand::EditDocument(_)
        | NormalizedCommand::PublishRevision(_)
        | NormalizedCommand::PublishSnapshot(_)
        | NormalizedCommand::RecordFinding(_) => Ok((None, None)),
    }
}

pub(super) async fn validate_specialized_receipts_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let missing_create_receipts = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_events event
         LEFT JOIN coordination_create_receipts receipt
           ON receipt.event_id = event.event_id
         WHERE json_extract(event.command_json, '$.command') = 'create'
           AND receipt.event_id IS NULL",
        Vec::new(),
    )
    .await?;
    if missing_create_receipts != 0 {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "canonical create event has no immutable creation receipt".to_owned(),
        });
    }
    let invalid_create_receipts = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_create_receipts receipt
         LEFT JOIN coordination_events event ON event.event_id = receipt.event_id
         LEFT JOIN coordination_allocation_history history
           ON history.event_id = receipt.event_id
          AND history.workspace_id = receipt.target_workspace_id
          AND history.incarnation = receipt.target_incarnation
          AND history.canonical_path = receipt.canonical_path
         WHERE event.event_id IS NULL
            OR event.workspace_id <> receipt.target_workspace_id
            OR event.incarnation <> receipt.target_incarnation
            OR event.kind <> 'entity_created'
            OR event.subject_path <> receipt.canonical_path
            OR event.allocation_cursor <> receipt.result_cursor
            OR history.entity_id IS NULL
            OR history.kind <> receipt.kind
            OR history.cursor <> receipt.result_cursor",
        Vec::new(),
    )
    .await?;
    if invalid_create_receipts != 0 {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "create receipt does not match its allocation event and history".to_owned(),
        });
    }
    let mut create_rows = connection
        .sql_query(
            "SELECT receipt.actor_workspace_id, receipt.actor_incarnation,
                    receipt.request_key, receipt.target_workspace_id,
                    receipt.target_incarnation, receipt.intent_digest,
                    receipt.intent_json, receipt.event_id, receipt.kind,
                    receipt.canonical_path, receipt.result_cursor,
                    receipt.result_json, receipt.authorization_json,
                    event.command_json, event.payload_json, event.sequence
             FROM coordination_create_receipts receipt
             JOIN coordination_events event ON event.event_id = receipt.event_id
             ORDER BY event.sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = create_rows.next().await? {
        let sequence = from_i64(row.get::<i64>(15)?, 0)?;
        let command = serde_json::from_str::<NormalizedCommand>(&row.get::<String>(13)?).map_err(
            |error| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: format!("create receipt command is invalid: {error}"),
            },
        )?;
        let intent = match command {
            NormalizedCommand::Create(intent) => intent,
            _ => {
                return Err(CoordinationStoreError::CorruptLedger {
                    sequence,
                    reason: "create receipt references a non-create command".into(),
                });
            }
        };
        let payload = serde_json::from_str::<StoredEventPayload>(&row.get::<String>(14)?).map_err(
            |error| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: format!("create receipt event payload is invalid: {error}"),
            },
        )?;
        let StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(event)) =
            payload
        else {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "canonical create receipt references a non-create event".into(),
            });
        };
        let stored_actor = FrozenWorkspaceAuthority {
            workspace_id: WorkspaceId::parse(row.get::<String>(0)?)?,
            incarnation: WorkspaceIncarnationId::parse(row.get::<String>(1)?)?,
            provenance_key: intent.actor().provenance_key.clone(),
            canonical_repository: intent.actor().canonical_repository.clone(),
        };
        let stored_request_key = CreateRequestKey::parse(row.get::<String>(2)?)?;
        let stored_target = FrozenWorkspaceAuthority {
            workspace_id: WorkspaceId::parse(row.get::<String>(3)?)?,
            incarnation: WorkspaceIncarnationId::parse(row.get::<String>(4)?)?,
            provenance_key: intent.target().provenance_key.clone(),
            canonical_repository: intent.target().canonical_repository.clone(),
        };
        let stored_intent_digest = ContentDigest::parse(row.get::<String>(5)?)?;
        let stored_intent_json = row.get::<String>(6)?;
        let stored_event_id = EventId::parse(row.get::<String>(7)?)?;
        let stored_kind = row.get::<String>(8)?;
        let stored_path = HierarchyPath::parse(&row.get::<String>(9)?).map_err(ModelError::from)?;
        let stored_result_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(10)?)?;
        let stored_result_json = row.get::<String>(11)?;
        let stored_authorization_json = row.get::<Option<String>>(12)?;
        let result = serde_json::from_str::<CoordinatorCreateResult>(&stored_result_json).map_err(
            |error| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: format!("create receipt result is invalid: {error}"),
            },
        )?;
        let expected_intent_json = serde_json::to_string(&intent)?;
        let expected_intent_digest = sha256::digest_hex(expected_intent_json.as_bytes());
        let expected_authorization_json = intent
            .authorization()
            .map(serde_json::to_string)
            .transpose()?;
        let expected_session_origin = intent
            .authorization()
            .and_then(|authorization| authorization.frozen.parent_reauthoring.as_ref())
            .map(|authority| authority.session_id());
        let supplied_authorization = intent.authorization().map(|authorization| {
            (
                &authorization.frozen.assignment_path,
                authorization.frozen.generation,
                &authorization.context_digest,
            )
        });
        let expected_request_key = CreateRequestKey::derive(
            &intent.actor().canonical_repository,
            intent.parent(),
            intent.title(),
            intent.expected_cursor(),
            supplied_authorization,
        )?;
        let expected_result_cursor = intent
            .expected_cursor()
            .checked_next()
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let create_shape_is_valid = match intent.parent() {
            None => {
                intent.kind() == super::path::EntityKind::Project
                    && intent.parent_entity_id().is_none()
                    && intent.authorization().is_none()
                    && event.path().parent().is_none()
            }
            Some(parent) => {
                intent.parent_entity_id().is_some()
                    && intent.authorization().is_some()
                    && event.path().parent().as_ref() == Some(parent)
                    && intent.parent_entity_id().is_some_and(|parent_entity_id| {
                        intent.authorization().is_some_and(|authorization| {
                            authorization.parent_path == *parent
                                && authorization.parent_entity_id == *parent_entity_id
                                && authorization.expected_cursor == intent.expected_cursor()
                                && authorization.frozen.actor == *intent.actor()
                                && authorization.frozen.target == *intent.target()
                        })
                    })
            }
        };
        if event.intent() != intent.as_ref()
            || event.parent_reauthoring_session_origin() != expected_session_origin
            || stored_actor != *intent.actor()
            || stored_target != *intent.target()
            || stored_request_key != *intent.request_key()
            || expected_request_key != stored_request_key
            || stored_intent_json != expected_intent_json
            || stored_intent_digest.as_str() != expected_intent_digest
            || stored_event_id.to_string() != row.get::<String>(7)?
            || stored_kind != entity_kind_name(intent.kind())
            || stored_path != *event.path()
            || stored_path.kind() != intent.kind()
            || stored_result_cursor != expected_result_cursor
            || stored_authorization_json != expected_authorization_json
            || result.kind != CoordinatorCreateKind::from_entity_kind(intent.kind())
            || result.path != stored_path.to_string()
            || result.workspace_cursor != stored_result_cursor.get()
            || result.actor_workspace != intent.actor().provenance_key
            || result.target_workspace != intent.target().provenance_key
            || serde_json::to_string(&result)? != stored_result_json
            || !create_shape_is_valid
        {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "create receipt does not preserve its exact request and result".into(),
            });
        }
        if !frozen_workspace_is_active(connection, intent.actor()).await?
            || !frozen_workspace_is_active(connection, intent.target()).await?
        {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "create receipt authority is not an active workspace incarnation".into(),
            });
        }
    }

    let invalid_import_receipts = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_import_receipts receipt
         LEFT JOIN coordination_events event ON event.event_id = receipt.event_id
         LEFT JOIN coordination_workspace_runtime runtime
           ON runtime.workspace_id = receipt.workspace_id
          AND runtime.incarnation = receipt.incarnation
         WHERE event.event_id IS NULL
            OR event.workspace_id <> receipt.workspace_id
            OR event.incarnation <> receipt.incarnation
            OR event.kind <> 'bootstrap_imported'
            OR event.allocation_cursor <> receipt.result_cursor
            OR runtime.provenance_key <> receipt.provenance_key
            OR runtime.canonical_repository <> receipt.canonical_repository",
        Vec::new(),
    )
    .await?;
    if invalid_import_receipts != 0 {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "import receipt does not match its allocation event".to_owned(),
        });
    }
    let mut rows = connection
        .sql_query(
            "SELECT receipt.provenance_key, receipt.request_key,
                    receipt.canonical_repository, receipt.workspace_id,
                    receipt.incarnation, receipt.packet_digest,
                    receipt.expected_cursor, receipt.result_cursor,
                    receipt.result_json, event.command_json, event.sequence
             FROM coordination_import_receipts receipt
             JOIN coordination_events event ON event.event_id = receipt.event_id
             ORDER BY event.sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(10)?, 0)?;
        let command =
            serde_json::from_str::<NormalizedCommand>(&row.get::<String>(9)?).map_err(|error| {
                CoordinationStoreError::CorruptLedger {
                    sequence,
                    reason: format!("import receipt command is invalid: {error}"),
                }
            })?;
        let NormalizedCommand::BootstrapImport(command) = command else {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "import receipt references a non-import command".into(),
            });
        };
        let stored_provenance = WorkspaceProvenanceKey::parse(row.get::<String>(0)?)?;
        let stored_request_key = row.get::<String>(1)?;
        let stored_repository = CanonicalRepositoryRoot::normalize(row.get::<String>(2)?)?;
        let stored_workspace = WorkspaceId::parse(row.get::<String>(3)?)?;
        let stored_incarnation = WorkspaceIncarnationId::parse(row.get::<String>(4)?)?;
        let stored_packet_digest = ContentDigest::parse(row.get::<String>(5)?)?;
        let stored_expected = WorkspaceAllocationCursor::from_sql(row.get::<i64>(6)?)?;
        let stored_result_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(7)?)?;
        let stored_result_json = row.get::<String>(8)?;
        let result =
            serde_json::from_str::<ImportResult>(&stored_result_json).map_err(|error| {
                CoordinationStoreError::CorruptLedger {
                    sequence,
                    reason: format!("import receipt result is invalid: {error}"),
                }
            })?;
        let document_count = u32::try_from(command.packet().documents().len()).map_err(|_| {
            CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "import receipt document count exceeds its public domain".into(),
            }
        })?;
        let retired_allocation_count = u32::try_from(command.packet().retired_allocations().len())
            .map_err(|_| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "import receipt retired count exceeds its public domain".into(),
            })?;
        if stored_provenance != *command.provenance_key()
            || stored_request_key != command.request_key()
            || stored_repository != *command.canonical_repository()
            || stored_workspace != *command.workspace_id()
            || stored_incarnation != *command.incarnation()
            || stored_packet_digest != *command.packet().digest()
            || stored_expected != command.expected_workspace_cursor()
            || result.workspace != stored_provenance
            || result.project_path != command.packet().project_path().to_string()
            || result.packet_digest != stored_packet_digest.as_str()
            || result.workspace_cursor != stored_result_cursor.get()
            || result.document_count != document_count
            || result.retired_allocation_count != retired_allocation_count
            || serde_json::to_string(&result)? != stored_result_json
        {
            return Err(CoordinationStoreError::CorruptLedger {
                sequence,
                reason: "import receipt does not preserve its exact request and result".into(),
            });
        }
    }
    Ok(())
}

async fn workspace_runtime_storage(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(WorkspaceProvenanceKey, CanonicalRepositoryRoot), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT provenance_key, canonical_repository
             FROM coordination_workspace_runtime
             WHERE workspace_id = ?
             LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| CoordinationStoreError::UnknownWorkspace(workspace_id.clone()))?;
    let provenance_key = WorkspaceProvenanceKey::parse(row.get::<String>(0)?)?;
    let canonical_repository = CanonicalRepositoryRoot::normalize(row.get::<String>(1)?)?;
    if provenance_key != WorkspaceProvenanceKey::for_repository(&canonical_repository) {
        return Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "workspace provenance key does not bind its canonical repository".into(),
        });
    }
    Ok((provenance_key, canonical_repository))
}

const fn entity_kind_name(kind: super::path::EntityKind) -> &'static str {
    match kind {
        super::path::EntityKind::Project => "project",
        super::path::EntityKind::Initiative => "initiative",
        super::path::EntityKind::Sequence => "sequence",
        super::path::EntityKind::Cycle => "cycle",
        super::path::EntityKind::Task => "task",
    }
}

async fn workspace_sequence(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<u64, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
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

async fn exists(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<bool, CoordinationStoreError> {
    let mut rows = connection.sql_query(sql, parameters).await?;
    Ok(rows.next().await?.is_some())
}

struct ReplayEvent {
    envelope: StoredEvent,
    payload: StoredEventPayload,
    command: NormalizedCommand,
}

#[cfg(test)]
async fn read_all_events(database: &Database) -> Result<Vec<ReplayEvent>, CoordinationStoreError> {
    let connection = database.connect()?;
    let events = decode_all_events(&connection).await?;
    for event in &events {
        validate_replay_payload(event.envelope.sequence, &event.command, &event.payload)?;
    }
    Ok(events)
}

pub(super) async fn validate_core_ledger_read_only(
    source: &Connection,
) -> Result<(), CoordinationStoreError> {
    validate_raw_event_relations(source).await?;
    let events = decode_all_events(source).await?;
    for event in &events {
        validate_replay_payload(event.envelope.sequence, &event.command, &event.payload)?;
    }
    let scratch = Builder::new_local(":memory:").build().await?;
    let scratch_connection = scratch.connect()?;
    scratch_connection.sql_execute_batch(SCHEMA_V5).await?;
    apply_replay_events(&scratch_connection, &events).await
}

pub(super) async fn validate_parent_reauthoring_entity_origins_read_only(
    source: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut rows = source
        .sql_query(
            "SELECT sequence, workspace_id, command_json, payload_json
             FROM coordination_events WHERE kind = 'entity_created' ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut derived_count = 0_u64;
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        let stored_workspace = WorkspaceId::parse(row.get::<String>(1)?)?;
        let command = serde_json::from_str::<NormalizedCommand>(&row.get::<String>(2)?)
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let payload = serde_json::from_str::<StoredEventPayload>(&row.get::<String>(3)?)
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let (
            NormalizedCommand::Create(intent),
            StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(event)),
        ) = (command, payload)
        else {
            return Err(corrupt_ledger(
                sequence,
                "entity-created envelope does not contain canonical create data",
            ));
        };
        let Some(session_id) = event.parent_reauthoring_session_origin() else {
            continue;
        };
        derived_count = derived_count
            .checked_add(1)
            .ok_or_else(|| corrupt_ledger(sequence, "reauthoring entity count overflow"))?;
        let authorization = intent.authorization().ok_or_else(|| {
            corrupt_ledger(
                sequence,
                "reauthoring entity event has no create authorization",
            )
        })?;
        let frozen = &authorization.frozen;
        let session = frozen.parent_reauthoring.as_ref().ok_or_else(|| {
            corrupt_ledger(
                sequence,
                "reauthoring entity event has no frozen session authority",
            )
        })?;
        if session.session_id() != session_id
            || stored_workspace != intent.target().workspace_id
            || intent.actor() != intent.target()
            || frozen.target != *intent.target()
            || frozen.actor != *intent.actor()
            || frozen.stage != super::domain::LifecycleStage::Reauthoring
            || frozen.role != super::domain::CoordinationRole::Coordinator
            || frozen.action != "author"
            || frozen.assignment_path != *session.scope().parent()
            || frozen.authorized_scope_id != *session.parent_entity_id()
            || frozen.planning_snapshot_id != *session.base_snapshot_id()
            || frozen.planning_snapshot_digest != *session.base_snapshot_digest()
            || intent.parent() != Some(&authorization.parent_path)
            || intent.parent_entity_id() != Some(&authorization.parent_entity_id)
            || event.intent() != intent.as_ref()
            || event.path().parent().as_ref() != intent.parent()
            || event.path().kind() != intent.kind()
        {
            return Err(corrupt_ledger(
                sequence,
                "reauthoring entity event authority, workspace, path, or kind diverges",
            ));
        }
        let session_action_count = scalar_u64(
            source,
            "SELECT COUNT(*)
             FROM coordination_parent_reauthoring_receipts receipt
             JOIN coordination_action_projection action
               ON action.workspace_id = receipt.workspace_id
              AND action.assignment_id = ?
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = action.assignment_id
             WHERE receipt.workspace_id = ? AND receipt.session_id = ?
               AND receipt.parent_entity_id = ? AND receipt.incarnation = ?
               AND action.target_path = ?
               AND action.generation = ? AND action.role = 'coordinator'
               AND action.action_kind = 'author' AND action.lifecycle_stage = 'reauthoring'
               AND action.state IN ('checked_out', 'blocked', 'completed', 'accepted', 'returned')
               AND action.planning_snapshot_id = ?
               AND action.planning_snapshot_digest = ?
               AND (
                   action.invalidated_sequence IS NULL
                   OR (
                       action.state = 'returned'
                       AND EXISTS (
                           SELECT 1
                           FROM coordination_role_events accepted,
                                json_each(
                                    accepted.payload_json,
                                    '$.decision.invalidated_action_ids'
                                ) invalidated
                           WHERE accepted.workspace_id = receipt.workspace_id
                             AND accepted.command_kind = 'planning_snapshot_accepted_with_review'
                             AND json_extract(
                                 accepted.payload_json,
                                 '$.decision.parent_reauthoring.authority.session_id'
                             ) = receipt.session_id
                             AND invalidated.value = action.action_id
                       )
                   )
               )
               AND context.context_digest = ?",
            vec![
                Value::Text(frozen.assignment_id.to_string()),
                Value::Text(stored_workspace.to_string()),
                Value::Text(session_id.as_str().to_owned()),
                Value::Text(session.parent_entity_id().to_string()),
                Value::Text(frozen.target.incarnation.to_string()),
                Value::Text(session.scope().parent().to_string()),
                Value::Integer(to_i64(frozen.generation)?),
                Value::Text(session.base_snapshot_id().to_string()),
                Value::Text(session.base_snapshot_digest().as_str().to_owned()),
                Value::Text(authorization.context_digest.as_str().to_owned()),
            ],
        )
        .await?;
        if session_action_count != 1 {
            return Err(corrupt_ledger(
                sequence,
                "reauthoring entity event has no matching historical session author authority",
            ));
        }
        let parent_is_reopened = authorization.parent_path == *session.scope().parent()
            && authorization.parent_entity_id == *session.parent_entity_id();
        let parent_is_prior_session_entity = if parent_is_reopened {
            false
        } else {
            exists(
                source,
                "SELECT 1 FROM coordination_parent_reauthoring_entities
                 WHERE workspace_id = ? AND session_id = ? AND entity_id = ?
                   AND canonical_path = ? AND entity_kind <> 'task'
                   AND creation_sequence < ? LIMIT 1",
                vec![
                    Value::Text(stored_workspace.to_string()),
                    Value::Text(session_id.as_str().to_owned()),
                    Value::Text(authorization.parent_entity_id.to_string()),
                    Value::Text(authorization.parent_path.to_string()),
                    Value::Integer(to_i64(sequence)?),
                ],
            )
            .await?
        };
        if !parent_is_reopened && !parent_is_prior_session_entity {
            return Err(corrupt_ledger(
                sequence,
                "reauthoring entity event parent is not the reopened parent or a prior same-session entity",
            ));
        }
        let projection_count = scalar_u64(
            source,
            "SELECT COUNT(*) FROM coordination_parent_reauthoring_entities
             WHERE workspace_id = ? AND session_id = ? AND entity_id = ?
               AND canonical_path = ? AND entity_kind = ? AND creation_sequence = ?",
            vec![
                Value::Text(stored_workspace.to_string()),
                Value::Text(session_id.as_str().to_owned()),
                Value::Text(event.entity_id().to_string()),
                Value::Text(event.path().to_string()),
                Value::Text(entity_kind_name(event.path().kind()).to_owned()),
                Value::Integer(to_i64(sequence)?),
            ],
        )
        .await?;
        if projection_count != 1 {
            return Err(corrupt_ledger(
                sequence,
                "reauthoring entity projection does not match its authoritative creation event",
            ));
        }
    }
    let observed_count = scalar_u64(
        source,
        "SELECT COUNT(*) FROM coordination_parent_reauthoring_entities",
        Vec::new(),
    )
    .await?;
    if observed_count != derived_count {
        return Err(corrupt_ledger(
            0,
            format!(
                "coordination_parent_reauthoring_entities row count {observed_count} disagrees with {derived_count} authoritative creation origins"
            ),
        ));
    }
    Ok(())
}

async fn validate_raw_event_relations(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, command_json, payload_json
             FROM coordination_events
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        let command_json = row.get::<String>(1)?;
        let payload_json = row.get::<String>(2)?;
        let command = serde_json::from_str::<serde_json::Value>(&command_json)
            .map_err(|error| corrupt_ledger(sequence, format!("invalid command_json: {error}")))?;
        let payload = serde_json::from_str::<serde_json::Value>(&payload_json)
            .map_err(|error| corrupt_ledger(sequence, format!("invalid payload_json: {error}")))?;
        if let (Some(command_title), Some(payload_title)) = (
            command.get("title").and_then(serde_json::Value::as_str),
            payload.get("title").and_then(serde_json::Value::as_str),
        ) && command_title != payload_title
        {
            return Err(corrupt_ledger(
                sequence,
                "project payload title does not match command title",
            ));
        }
        let Some(parent_path) = payload
            .get("parent_path")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let Some(parent_entity_id) = payload
            .get("parent_entity_id")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let Some(workspace_id) = payload
            .get("workspace_id")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        if !exists(
            connection,
            "SELECT 1 FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND entity_id = ?
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(parent_path.to_owned()),
                Value::Text(parent_entity_id.to_owned()),
            ],
        )
        .await?
        {
            return Err(corrupt_ledger(
                sequence,
                format!(
                    "entity parent path '{parent_path}' does not resolve to UUID \
                     '{parent_entity_id}' in its workspace"
                ),
            ));
        }
    }
    Ok(())
}

async fn decode_all_events(
    connection: &Connection,
) -> Result<Vec<ReplayEvent>, CoordinationStoreError> {
    validate_command_receipt_relations(connection).await?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, workspace_sequence, event_id, workspace_id,
                    incarnation, allocation_cursor, command_id, kind, subject_path,
                    command_json, payload_json
             FROM coordination_events
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut events = Vec::new();
    let mut previous_event_sequence = 0;
    let mut workspace_sequences = BTreeMap::new();
    let mut workspace_incarnations = BTreeMap::new();
    let mut allocation_cursors = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        if sequence <= previous_event_sequence {
            return Err(corrupt_ledger(
                sequence,
                format!(
                    "global event sequence is not strictly increasing after \
                     {previous_event_sequence}"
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
        let incarnation =
            WorkspaceIncarnationId::parse(replay_text(&row, 4, sequence, "incarnation")?)
                .map_err(|error| corrupt_ledger(sequence, error))?;
        let allocation_cursor = row
            .get::<Option<i64>>(5)
            .map_err(|error| {
                corrupt_ledger(sequence, format!("invalid allocation_cursor: {error}"))
            })?
            .map(WorkspaceAllocationCursor::from_sql)
            .transpose()
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let command_id = CommandId::parse(replay_text(&row, 6, sequence, "command_id")?)
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let kind = StoredEventKind::parse(&replay_text(&row, 7, sequence, "kind")?, sequence)?;
        let subject_path = row
            .get::<Option<String>>(8)
            .map_err(|error| corrupt_ledger(sequence, format!("invalid subject_path: {error}")))?
            .map(|path| HierarchyPath::parse(&path))
            .transpose()
            .map_err(|error| corrupt_ledger(sequence, error))?;
        let command = serde_json::from_str::<NormalizedCommand>(&replay_text(
            &row,
            9,
            sequence,
            "command_json",
        )?)
        .map_err(|error| corrupt_ledger(sequence, format!("invalid command_json: {error}")))?;
        let payload = serde_json::from_str::<StoredEventPayload>(&replay_text(
            &row,
            10,
            sequence,
            "payload_json",
        )?)
        .map_err(|error| corrupt_ledger(sequence, format!("invalid payload_json: {error}")))?;
        let envelope = StoredEvent {
            sequence,
            workspace_sequence,
            event_id,
            workspace_id,
            incarnation,
            allocation_cursor,
            command_id,
            kind,
            subject_path,
        };
        validate_replay_envelope(&envelope, &command, &payload)?;

        match &payload {
            StoredEventPayload::Planning(PlanningEventPayload::CanonicalEntityCreated(event))
                if event.intent().workspace_bootstrap().is_some() =>
            {
                let bootstrap = event
                    .intent()
                    .workspace_bootstrap()
                    .expect("guarded workspace bootstrap");
                if bootstrap.incarnation() != &envelope.incarnation
                    || bootstrap.workspace_id() != &envelope.workspace_id
                    || workspace_incarnations
                        .insert(
                            envelope.workspace_id.clone(),
                            bootstrap.incarnation().clone(),
                        )
                        .is_some()
                {
                    return Err(corrupt_ledger(
                        sequence,
                        "create workspace bootstrap incarnation is inconsistent",
                    ));
                }
            }
            StoredEventPayload::Planning(PlanningEventPayload::BootstrapImported(event))
                if event.workspace_bootstrap().is_some() =>
            {
                if event.incarnation() != &envelope.incarnation
                    || workspace_incarnations
                        .insert(envelope.workspace_id.clone(), event.incarnation().clone())
                        .is_some()
                {
                    return Err(corrupt_ledger(
                        sequence,
                        "import workspace bootstrap incarnation is inconsistent",
                    ));
                }
            }
            StoredEventPayload::Planning(_) => {
                if workspace_incarnations.get(&envelope.workspace_id) != Some(&envelope.incarnation)
                {
                    return Err(corrupt_ledger(
                        sequence,
                        "event incarnation does not match its workspace bootstrap",
                    ));
                }
            }
        }

        if kind.advances_allocation_cursor() != allocation_cursor.is_some() {
            return Err(corrupt_ledger(
                sequence,
                "event allocation cursor presence does not match its kind",
            ));
        }
        if let Some(cursor) = allocation_cursor {
            let key = (envelope.workspace_id.clone(), envelope.incarnation.clone());
            let expected = allocation_cursors
                .get(&key)
                .copied()
                .unwrap_or(WorkspaceAllocationCursor::ZERO)
                .checked_next()
                .map_err(|error| corrupt_ledger(sequence, error))?;
            if cursor != expected {
                return Err(corrupt_ledger(
                    sequence,
                    format!(
                        "allocation cursor is not contiguous: expected {}, observed {}",
                        expected.get(),
                        cursor.get()
                    ),
                ));
            }
            allocation_cursors.insert(key, cursor);
        }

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
        events.push(ReplayEvent {
            envelope,
            payload,
            command,
        });
        previous_event_sequence = sequence;
    }
    Ok(events)
}

async fn validate_command_receipt_relations(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut event_rows = connection
        .sql_query(
            "SELECT event.sequence
             FROM coordination_events event
             LEFT JOIN coordination_command_receipts receipt
               ON receipt.workspace_id = event.workspace_id
              AND receipt.command_id = event.command_id
             WHERE receipt.workspace_id IS NULL
                OR receipt.command_json <> event.command_json
                OR receipt.event_sequence <> event.sequence
                OR receipt.workspace_sequence <> event.workspace_sequence
             ORDER BY event.sequence
             LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    if let Some(row) = event_rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        return Err(corrupt_ledger(
            sequence,
            "event does not match its immutable command receipt",
        ));
    }

    let mut receipt_rows = connection
        .sql_query(
            "SELECT receipt.event_sequence
             FROM coordination_command_receipts receipt
             LEFT JOIN coordination_events event
               ON event.workspace_id = receipt.workspace_id
              AND event.command_id = receipt.command_id
             WHERE event.workspace_id IS NULL
             ORDER BY receipt.event_sequence
             LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    if let Some(row) = receipt_rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        return Err(corrupt_ledger(
            sequence,
            "immutable command receipt has no event",
        ));
    }
    Ok(())
}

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

async fn apply_replay_events(
    connection: &Connection,
    events: &[ReplayEvent],
) -> Result<(), CoordinationStoreError> {
    for event in events {
        let sequence = event.envelope.sequence;
        let previous_allocation_cursor = event
            .envelope
            .allocation_cursor
            .map(|cursor| {
                cursor
                    .get()
                    .checked_sub(1)
                    .ok_or_else(|| corrupt_ledger(sequence, "allocation cursor starts below one"))
                    .and_then(|value| {
                        WorkspaceAllocationCursor::new(value)
                            .map_err(|error| corrupt_ledger(sequence, error))
                    })
            })
            .transpose()?;
        let application = EventApplication {
            event_id: &event.envelope.event_id,
            incarnation: &event.envelope.incarnation,
            previous_allocation_cursor,
            allocation_cursor: event.envelope.allocation_cursor,
            mode: EventApplicationMode::ProjectionRebuild,
        };
        if let Err(error) = apply_payload(
            connection,
            &event.payload,
            event.envelope.workspace_sequence,
            sequence,
            &application,
        )
        .await
        {
            return Err(match error {
                error @ CoordinationStoreError::CorruptLedger { .. } => error,
                _ => corrupt_ledger(sequence, error),
            });
        }
    }
    Ok(())
}

fn validate_replay_payload(
    sequence: u64,
    command: &NormalizedCommand,
    payload: &StoredEventPayload,
) -> Result<(), CoordinationStoreError> {
    match (command, payload) {
        (
            NormalizedCommand::Create(_),
            StoredEventPayload::Planning(payload @ PlanningEventPayload::CanonicalEntityCreated(_)),
        ) => {
            validate_planning_replay(sequence, command, payload)
                .map_err(|reason| corrupt_ledger(sequence, reason))?;
        }
        (
            NormalizedCommand::EditDocument(_)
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

fn replay_text(
    row: &turso::Row,
    index: usize,
    sequence: u64,
    field: &str,
) -> Result<String, CoordinationStoreError> {
    row.get::<String>(index)
        .map_err(|error| corrupt_ledger(sequence, format!("invalid {field}: {error}")))
}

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
        .sql_query(
            "SELECT event_id, workspace_id, incarnation, allocation_cursor,
                    command_id, kind, subject_path, workspace_sequence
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
    let observed_workspace_sequence = from_i64(row.get::<i64>(7)?, sequence)?;
    if observed_workspace_sequence != expected_workspace_sequence {
        return Err(CoordinationStoreError::ProjectionMismatch {
            expected_workspace_sequence,
            observed_workspace_sequence,
        });
    }
    let subject = row.get::<Option<String>>(6)?;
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
        incarnation: WorkspaceIncarnationId::parse(row.get::<String>(2)?).map_err(|error| {
            CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            }
        })?,
        allocation_cursor: row
            .get::<Option<i64>>(3)?
            .map(WorkspaceAllocationCursor::from_sql)
            .transpose()
            .map_err(|error| CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            })?,
        command_id: CommandId::parse(row.get::<String>(4)?).map_err(|error| {
            CoordinationStoreError::CorruptLedger {
                sequence,
                reason: error.to_string(),
            }
        })?,
        kind: StoredEventKind::parse(&row.get::<String>(5)?, sequence)?,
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
        .sql_query(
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
            .sql_query(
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
    let mut rows = connection.sql_query(sql, parameters).await?;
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
