use super::transaction_boundary::StoreSql as _;

use std::{
    fmt, fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::Serialize;
use turso::{
    Builder, Connection, Error as TursoError, Value,
    core::{
        Clock, File, IO, LimboError, MonotonicInstant, OpenFlags, PlatformIO, WallClockInstant,
    },
};

use super::{
    schema::{
        CANONICAL_SCHEMA_IDENTITY, CanonicalSchemaContract, IMMEDIATE_PREDECESSOR_SCHEMA_IDENTITY,
        ImmediatePredecessorSchemaContract, LEGACY_PREDECESSOR_SCHEMA_IDENTITY,
        LegacyPredecessorSchemaContract, SchemaContract, SchemaContractError,
    },
    store::{
        CoordinationStoreError, validate_core_ledger_read_only,
        validate_specialized_receipts_read_only,
    },
};

const INSPECT_RECOVERY: &str = "inspect_database_family";
const DELETE_RECOVERY: &str = "stop_and_delete_database_family";
const MAX_OBSERVED_SCHEMA_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DatabaseFamilyState {
    FamilyAbsent,
    FamilyUnavailable,
    FamilyUnsafe,
    OrphanSidecar,
    ZeroLength,
    Malformed,
    EmptySchema,
    MissingIdentity,
    IdentityMismatch,
    StructureMismatch,
    ExactV7,
    ExactV6,
    ExactV5,
}

impl DatabaseFamilyState {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::FamilyAbsent => "family_absent",
            Self::FamilyUnavailable => "family_unavailable",
            Self::FamilyUnsafe => "family_unsafe",
            Self::OrphanSidecar => "orphan_sidecar",
            Self::ZeroLength => "zero_length",
            Self::Malformed => "malformed",
            Self::EmptySchema => "empty_schema",
            Self::MissingIdentity => "missing_identity",
            Self::IdentityMismatch => "identity_mismatch",
            Self::StructureMismatch => "structure_mismatch",
            Self::ExactV7 => "exact_v7",
            Self::ExactV6 => "exact_v6",
            Self::ExactV5 => "exact_v5",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DatabaseFamilyClassification {
    Family {
        state: DatabaseFamilyState,
        observed_schema: Option<String>,
    },
    CorruptLedger {
        sequence: u64,
        reason: String,
    },
}

impl DatabaseFamilyClassification {
    const fn new(state: DatabaseFamilyState) -> Self {
        Self::Family {
            state,
            observed_schema: None,
        }
    }

    fn observed(state: DatabaseFamilyState, observed_schema: String) -> Self {
        Self::Family {
            state,
            observed_schema: Some(observed_schema),
        }
    }

    fn corrupt_ledger(sequence: u64, reason: impl Into<String>) -> Self {
        Self::CorruptLedger {
            sequence,
            reason: reason.into(),
        }
    }

    fn from_validation_error(error: CoordinationStoreError) -> Self {
        match error {
            CoordinationStoreError::CorruptLedger { sequence, reason } => {
                Self::corrupt_ledger(sequence, reason)
            }
            error => Self::corrupt_ledger(
                0,
                format!("read-only typed ledger validation failed: {error}"),
            ),
        }
    }

    #[cfg(test)]
    pub(super) const fn state(&self) -> Option<DatabaseFamilyState> {
        match self {
            Self::Family { state, .. } => Some(*state),
            Self::CorruptLedger { .. } => None,
        }
    }

    pub(super) fn validated_state(&self) -> Result<DatabaseFamilyState, CoordinationStoreError> {
        match self {
            Self::Family { state, .. } => Ok(*state),
            Self::CorruptLedger { sequence, reason } => {
                Err(CoordinationStoreError::CorruptLedger {
                    sequence: *sequence,
                    reason: reason.clone(),
                })
            }
        }
    }

    pub(super) fn diagnostic(&self, database_path: &Path) -> Option<DatabaseFamilyDiagnostic> {
        let database_path = database_path.to_string_lossy().into_owned();
        match self {
            Self::CorruptLedger { sequence, reason } => {
                let message = CoordinationStoreError::CorruptLedger {
                    sequence: *sequence,
                    reason: reason.clone(),
                }
                .to_string();
                Some(DatabaseFamilyDiagnostic::CorruptLedger(
                    CorruptLedgerDiagnostic {
                        code: "corrupt_ledger",
                        message,
                        retryable: false,
                    },
                ))
            }
            Self::Family {
                state:
                    DatabaseFamilyState::FamilyAbsent
                    | DatabaseFamilyState::ExactV7
                    | DatabaseFamilyState::ExactV6
                    | DatabaseFamilyState::ExactV5,
                ..
            } => None,
            Self::Family {
                state: DatabaseFamilyState::FamilyUnavailable,
                ..
            } => Some(DatabaseFamilyDiagnostic::Backend(BackendDiagnostic {
                code: "backend_error",
                message: "coordination database family is unavailable",
                retryable: true,
                database_state: DatabaseFamilyState::FamilyUnavailable.as_str(),
                database_path,
                recovery: INSPECT_RECOVERY,
            })),
            Self::Family {
                state: DatabaseFamilyState::FamilyUnsafe,
                ..
            } => Some(DatabaseFamilyDiagnostic::Backend(BackendDiagnostic {
                code: "backend_error",
                message: "coordination database family is unsafe",
                retryable: false,
                database_state: DatabaseFamilyState::FamilyUnsafe.as_str(),
                database_path,
                recovery: INSPECT_RECOVERY,
            })),
            Self::Family {
                state,
                observed_schema,
            } => Some(DatabaseFamilyDiagnostic::Schema(SchemaDiagnostic {
                code: "schema_mismatch",
                message: "coordination database family is not the exact v7 schema",
                retryable: false,
                expected_schema: CANONICAL_SCHEMA_IDENTITY,
                observed_schema: observed_schema.clone(),
                database_state: state.as_str(),
                database_path,
                recovery: DELETE_RECOVERY,
            })),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(super) enum DatabaseFamilyDiagnostic {
    Backend(BackendDiagnostic),
    Schema(SchemaDiagnostic),
    CorruptLedger(CorruptLedgerDiagnostic),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct BackendDiagnostic {
    code: &'static str,
    message: &'static str,
    retryable: bool,
    database_state: &'static str,
    database_path: String,
    recovery: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct SchemaDiagnostic {
    code: &'static str,
    message: &'static str,
    retryable: bool,
    expected_schema: &'static str,
    observed_schema: Option<String>,
    database_state: &'static str,
    database_path: String,
    recovery: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct CorruptLedgerDiagnostic {
    code: &'static str,
    message: String,
    retryable: bool,
}

impl fmt::Display for DatabaseFamilyDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        serde_json::to_string(self)
            .map_err(|_| fmt::Error)
            .and_then(|diagnostic| formatter.write_str(&diagnostic))
    }
}

impl std::error::Error for DatabaseFamilyDiagnostic {}

#[derive(Debug)]
struct FamilyPaths {
    primary: PathBuf,
    wal: PathBuf,
    shm: PathBuf,
}

impl FamilyPaths {
    fn for_database(database: &Path) -> Self {
        Self {
            primary: database.to_path_buf(),
            wal: append_suffix(database, "-wal"),
            shm: append_suffix(database, "-shm"),
        }
    }

    fn entries(&self) -> [&Path; 3] {
        [&self.primary, &self.wal, &self.shm]
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

pub(super) async fn classify(database_path: &Path) -> DatabaseFamilyClassification {
    if database_path.to_str().is_none() {
        return DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnavailable);
    }

    let paths = FamilyPaths::for_database(database_path);
    let mut metadata = Vec::with_capacity(3);
    for path in paths.entries() {
        match fs::symlink_metadata(path) {
            Ok(found) => metadata.push(Some(found)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => metadata.push(None),
            Err(_) => {
                return DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnavailable);
            }
        }
    }

    if metadata.iter().all(Option::is_none) {
        return DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyAbsent);
    }

    for (path, found) in paths.entries().into_iter().zip(&metadata) {
        let Some(found) = found else {
            continue;
        };
        if found.is_file() {
            let mut file = match fs::File::open(path) {
                Ok(file) => file,
                Err(_) => {
                    return DatabaseFamilyClassification::new(
                        DatabaseFamilyState::FamilyUnavailable,
                    );
                }
            };
            let mut probe = [0_u8; 1];
            if file.read(&mut probe).is_err() {
                return DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnavailable);
            }
        }
    }

    if metadata
        .iter()
        .flatten()
        .any(|found| found.file_type().is_symlink() || !found.is_file())
    {
        return DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnsafe);
    }

    let Some(primary_metadata) = metadata[0].as_ref() else {
        return DatabaseFamilyClassification::new(DatabaseFamilyState::OrphanSidecar);
    };
    if primary_metadata.len() == 0 {
        return DatabaseFamilyClassification::new(DatabaseFamilyState::ZeroLength);
    }

    classify_readable_family(database_path).await
}

async fn classify_readable_family(database_path: &Path) -> DatabaseFamilyClassification {
    let database = match read_only_database(database_path).await {
        Ok(database) => database,
        Err(error) => {
            return DatabaseFamilyClassification::new(classify_open_error(&error));
        }
    };
    let connection = match database.connect() {
        Ok(connection) => connection,
        Err(error) => {
            return DatabaseFamilyClassification::new(classify_open_error(&error));
        }
    };
    let objects = match SchemaContract::read(&connection).await {
        Ok(objects) => objects,
        Err(error) => {
            return DatabaseFamilyClassification::new(classify_schema_error(&error));
        }
    };
    if objects.is_empty() {
        return DatabaseFamilyClassification::new(DatabaseFamilyState::EmptySchema);
    }

    let identity = match schema_identity(&connection, &objects).await {
        Ok(Some(identity)) => identity,
        Ok(None) | Err(_) => {
            return DatabaseFamilyClassification::new(DatabaseFamilyState::MissingIdentity);
        }
    };
    let exact_state = if identity == CANONICAL_SCHEMA_IDENTITY {
        let contract = match CanonicalSchemaContract::compiled().await {
            Ok(contract) => contract,
            Err(_) => {
                return DatabaseFamilyClassification::observed(
                    DatabaseFamilyState::StructureMismatch,
                    identity,
                );
            }
        };
        if objects.as_slice() != contract.objects()
            || schema_metadata(&connection).await.ok().as_ref() != Some(&contract.metadata())
        {
            return DatabaseFamilyClassification::observed(
                DatabaseFamilyState::StructureMismatch,
                identity,
            );
        }
        DatabaseFamilyState::ExactV7
    } else if identity == IMMEDIATE_PREDECESSOR_SCHEMA_IDENTITY {
        let contract = match ImmediatePredecessorSchemaContract::compiled().await {
            Ok(contract) => contract,
            Err(_) => {
                return DatabaseFamilyClassification::observed(
                    DatabaseFamilyState::StructureMismatch,
                    identity,
                );
            }
        };
        if objects.as_slice() != contract.objects()
            || schema_metadata(&connection).await.ok().as_ref() != Some(&contract.metadata())
        {
            return DatabaseFamilyClassification::observed(
                DatabaseFamilyState::StructureMismatch,
                identity,
            );
        }
        DatabaseFamilyState::ExactV6
    } else if identity == LEGACY_PREDECESSOR_SCHEMA_IDENTITY {
        let contract = match LegacyPredecessorSchemaContract::compiled().await {
            Ok(contract) => contract,
            Err(_) => {
                return DatabaseFamilyClassification::observed(
                    DatabaseFamilyState::StructureMismatch,
                    identity,
                );
            }
        };
        if objects.as_slice() != contract.objects()
            || schema_metadata(&connection).await.ok().as_ref() != Some(&contract.metadata())
        {
            return DatabaseFamilyClassification::observed(
                DatabaseFamilyState::StructureMismatch,
                identity,
            );
        }
        DatabaseFamilyState::ExactV5
    } else {
        return DatabaseFamilyClassification::observed(
            DatabaseFamilyState::IdentityMismatch,
            identity,
        );
    };

    if let Err(error) = validate_relational_ledger_read_only(&connection).await {
        return DatabaseFamilyClassification::from_validation_error(error);
    }

    if let Err(error) = validate_core_ledger_read_only(&connection).await {
        return DatabaseFamilyClassification::from_validation_error(error);
    }
    if let Err(error) = validate_specialized_receipts_read_only(&connection).await {
        return DatabaseFamilyClassification::from_validation_error(error);
    }
    if exact_state == DatabaseFamilyState::ExactV7
        && let Err(error) = super::lifecycle::validate_issue_ledger_read_only(&connection).await
    {
        return DatabaseFamilyClassification::from_validation_error(error);
    }
    if exact_state == DatabaseFamilyState::ExactV7
        && let Err(error) =
            super::lifecycle::validate_parent_reauthoring_ledger_read_only(&connection).await
    {
        return DatabaseFamilyClassification::from_validation_error(error);
    }
    DatabaseFamilyClassification::new(exact_state)
}

pub(super) async fn validate_relational_ledger_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    match replay_invariants_hold(connection).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: "relational ledger invariants do not hold".to_owned(),
        }),
        Err(error) => Err(CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: format!("read-only relational ledger validation failed: {error}"),
        }),
    }
}

async fn schema_identity(
    connection: &Connection,
    objects: &[super::schema::SchemaObject],
) -> Result<Option<String>, TursoError> {
    if !objects.iter().any(|object| {
        object.object_type == "table" && object.name == "coordination_schema_metadata"
    }) {
        return Ok(None);
    }
    let prefix_characters = i64::try_from(MAX_OBSERVED_SCHEMA_BYTES)
        .map_err(|_| TursoError::Error("observed schema bound is unsupported".into()))?;
    let mut rows = connection
        .sql_query(
            "SELECT length(CAST(value AS BLOB)), substr(value, 1, ?)
             FROM coordination_schema_metadata
             WHERE key = 'schema_identity'
             LIMIT 1",
            vec![Value::Integer(prefix_characters)],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let original_bytes = row.get::<i64>(0)?;
    let prefix = row.get::<String>(1)?;
    bounded_observed_schema(prefix, original_bytes).map(Some)
}

fn bounded_observed_schema(mut prefix: String, original_bytes: i64) -> Result<String, TursoError> {
    let original_bytes = u64::try_from(original_bytes)
        .map_err(|_| TursoError::Error("stored schema identity has an invalid length".into()))?;
    let byte_limit = u64::try_from(MAX_OBSERVED_SCHEMA_BYTES)
        .map_err(|_| TursoError::Error("observed schema bound is unsupported".into()))?;
    if original_bytes <= byte_limit {
        let exact_bytes = usize::try_from(original_bytes).map_err(|_| {
            TursoError::Error("stored schema identity length is unsupported".into())
        })?;
        if prefix.len() != exact_bytes {
            return Err(TursoError::Error(
                "stored schema identity extraction was incomplete".into(),
            ));
        }
        return Ok(prefix);
    }

    let marker = format!("...[truncated; original_bytes={original_bytes}]");
    let mut end = MAX_OBSERVED_SCHEMA_BYTES
        .checked_sub(marker.len())
        .ok_or_else(|| TursoError::Error("observed schema marker exceeds its bound".into()))?;
    if prefix.len() < end {
        return Err(TursoError::Error(
            "stored schema identity prefix was incomplete".into(),
        ));
    }
    while !prefix.is_char_boundary(end) {
        end -= 1;
    }
    prefix.truncate(end);
    prefix.push_str(&marker);
    Ok(prefix)
}

async fn schema_metadata(connection: &Connection) -> Result<Vec<(String, String)>, TursoError> {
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

async fn replay_invariants_hold(connection: &Connection) -> Result<bool, TursoError> {
    let mut integrity = connection
        .sql_query("PRAGMA quick_check", Vec::<Value>::new())
        .await?;
    while let Some(row) = integrity.next().await? {
        if row.get::<String>(0)? != "ok" {
            return Ok(false);
        }
    }

    for query in [
        "SELECT 1
         FROM coordination_workspace_runtime runtime
         LEFT JOIN coordination_workspace_cursor cursor
           ON cursor.workspace_id = runtime.workspace_id
          AND cursor.incarnation = runtime.incarnation
         WHERE cursor.workspace_id IS NULL
         LIMIT 1",
        "SELECT 1
         FROM coordination_workspace_cursor cursor
         LEFT JOIN coordination_workspace_runtime runtime
           ON runtime.workspace_id = cursor.workspace_id
          AND runtime.incarnation = cursor.incarnation
         LEFT JOIN coordination_events event
           ON event.event_id = cursor.last_event_id
          AND event.workspace_id = cursor.workspace_id
          AND event.incarnation = cursor.incarnation
          AND event.allocation_cursor = cursor.cursor
         WHERE runtime.workspace_id IS NULL
            OR event.event_id IS NULL
            OR cursor.cursor <> (
                SELECT MAX(allocation_cursor)
                FROM coordination_events candidate
                WHERE candidate.workspace_id = cursor.workspace_id
                  AND candidate.incarnation = cursor.incarnation
            )
         LIMIT 1",
        "SELECT 1
         FROM coordination_events event
         WHERE event.allocation_cursor IS NOT NULL
           AND event.allocation_cursor <> (
               SELECT COUNT(*)
               FROM coordination_events preceding
               WHERE preceding.workspace_id = event.workspace_id
                 AND preceding.incarnation = event.incarnation
                 AND preceding.allocation_cursor IS NOT NULL
                 AND preceding.allocation_cursor <= event.allocation_cursor
           )
         LIMIT 1",
        "SELECT 1
         FROM coordination_allocation_history history
         LEFT JOIN coordination_events event
           ON event.event_id = history.event_id
          AND event.workspace_id = history.workspace_id
          AND event.incarnation = history.incarnation
          AND event.allocation_cursor = history.cursor
         LEFT JOIN coordination_entity_projection entity
           ON entity.entity_id = history.entity_id
          AND entity.workspace_id = history.workspace_id
          AND entity.canonical_path = history.canonical_path
          AND entity.owner_key = history.owner_key
          AND entity.kind = history.kind
          AND entity.numeric_code = history.numeric_code
         WHERE event.event_id IS NULL OR entity.entity_id IS NULL
         LIMIT 1",
        "SELECT 1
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
            OR history.cursor <> receipt.result_cursor
         LIMIT 1",
        "SELECT 1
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
            OR runtime.canonical_repository <> receipt.canonical_repository
         LIMIT 1",
        "SELECT 1
         FROM coordination_document_revisions revision
         LEFT JOIN coordination_document_projection document
           ON document.document_id = revision.document_id
          AND document.workspace_id = revision.workspace_id
         LEFT JOIN coordination_entity_projection entity
           ON entity.entity_id = document.entity_id
          AND entity.workspace_id = revision.workspace_id
          AND entity.canonical_path = revision.entity_path
         WHERE document.document_id IS NULL OR entity.entity_id IS NULL
         LIMIT 1",
        "SELECT 1
         FROM coordination_entity_projection entity
         LEFT JOIN coordination_entity_projection parent
           ON parent.entity_id = entity.parent_entity_id
          AND parent.workspace_id = entity.workspace_id
         WHERE (
             entity.kind = 'project'
             AND (entity.parent_entity_id IS NOT NULL OR entity.owner_key <> 'workspace')
         ) OR (
             entity.kind <> 'project'
             AND (
                 parent.entity_id IS NULL
                 OR entity.owner_key <> entity.parent_entity_id
                 OR parent.kind <> CASE entity.kind
                     WHEN 'initiative' THEN 'project'
                     WHEN 'sequence' THEN 'initiative'
                     WHEN 'cycle' THEN 'sequence'
                     WHEN 'task' THEN 'cycle'
                 END
             )
         )
         LIMIT 1",
    ] {
        if query_has_row(connection, query).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

async fn query_has_row(connection: &Connection, query: &str) -> Result<bool, TursoError> {
    let mut rows = connection.sql_query(query, Vec::<Value>::new()).await?;
    Ok(rows.next().await?.is_some())
}

fn classify_open_error(error: &TursoError) -> DatabaseFamilyState {
    match error {
        TursoError::IoError(
            std::io::ErrorKind::NotFound
            | std::io::ErrorKind::NotADirectory
            | std::io::ErrorKind::PermissionDenied,
            _,
        ) => DatabaseFamilyState::FamilyUnavailable,
        _ => DatabaseFamilyState::Malformed,
    }
}

fn classify_schema_error(error: &SchemaContractError) -> DatabaseFamilyState {
    error
        .backend()
        .map_or(DatabaseFamilyState::Malformed, classify_open_error)
}

async fn read_only_database(database_path: &Path) -> Result<turso::Database, TursoError> {
    let path = database_path.to_str().ok_or_else(|| {
        TursoError::IoError(
            std::io::ErrorKind::InvalidInput,
            "database path is not UTF-8",
        )
    })?;
    let io = ReadOnlyIo::new().map_err(|error| TursoError::Error(error.to_string()))?;
    Builder::new_local(path)
        .with_io_impl(Arc::new(io))
        .build()
        .await
}

struct ReadOnlyIo {
    inner: PlatformIO,
}

impl ReadOnlyIo {
    fn new() -> Result<Self, LimboError> {
        PlatformIO::new().map(|inner| Self { inner })
    }
}

impl Clock for ReadOnlyIo {
    fn current_time_monotonic(&self) -> MonotonicInstant {
        self.inner.current_time_monotonic()
    }

    fn current_time_wall_clock(&self) -> WallClockInstant {
        self.inner.current_time_wall_clock()
    }
}

impl IO for ReadOnlyIo {
    fn open_file(
        &self,
        path: &str,
        flags: OpenFlags,
        direct: bool,
    ) -> Result<Arc<dyn File>, LimboError> {
        let flags = (flags | OpenFlags::ReadOnly) & !OpenFlags::Create;
        self.inner.open_file(path, flags, direct)
    }

    fn remove_file(&self, _path: &str) -> Result<(), LimboError> {
        Err(LimboError::ReadOnly)
    }

    fn supports_shared_wal_coordination(&self) -> bool {
        false
    }

    fn step(&self) -> Result<(), LimboError> {
        self.inner.step()
    }

    fn cancel(&self, completions: &[turso::core::Completion]) -> Result<(), LimboError> {
        self.inner.cancel(completions)
    }
}

#[cfg(test)]
mod tests {
    use super::super::transaction_boundary::StoreSql as _;

    use std::{
        collections::BTreeMap,
        ffi::OsString,
        fs,
        net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
        path::{Path, PathBuf},
        process::{Command, Stdio},
        time::Duration,
    };

    use serde_json::{Value as JsonValue, json};
    use turso::{Builder, Connection, Value};
    use uuid::Uuid;

    use super::super::{
        bootstrap::NormalizedBootstrapImport,
        bootstrap_tests::{canonical_projects, child_entry, project_entry, strict_packet},
        domain::{
            CanonicalRepositoryRoot, CommandId, EntityId, NormalizedCommand, Title,
            WorkspaceAllocationCursor, WorkspaceDisplayLabel, WorkspaceProvenanceKey,
        },
        issues::NormalizedIssueMutation,
        role::{CoordinatorIssueCommandInput, CoordinatorIssueRequest, IssuePriorityInput},
        runtime::{CoordinationRuntimeConfig, DEFAULT_DASHBOARD_ADDRESS},
        schema::{
            CANONICAL_SCHEMA_IDENTITY, CanonicalSchemaContract,
            IMMEDIATE_PREDECESSOR_SCHEMA_IDENTITY, ImmediatePredecessorSchemaContract,
            LEGACY_PREDECESSOR_SCHEMA_IDENTITY, SCHEMA_V5, SchemaContract, SchemaObject,
            install_v6_migration_additions,
        },
        shared_runtime,
        store::{CoordinationStore, CoordinationStoreError},
        transaction_boundary::{InterruptionPoint, MutationClassification, with_interruption},
    };

    const V4_IDENTITY: &str = "surgeist-agent:coordination:v4";
    const BACKEND_ERROR: &str = "backend_error";
    const SCHEMA_MISMATCH: &str = "schema_mismatch";
    const INSPECT_RECOVERY: &str = "inspect_database_family";
    const DELETE_RECOVERY: &str = "stop_and_delete_database_family";
    const TEST_MAX_OBSERVED_SCHEMA_BYTES: usize = 256;

    #[derive(Debug)]
    struct TestRoot {
        path: PathBuf,
    }

    impl TestRoot {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("surgeist-{label}-{}", Uuid::now_v7()));
            fs::create_dir(&path).expect("database-family test root");
            Self { path }
        }

        fn database(&self) -> PathBuf {
            self.path.join("coordination.db")
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum EntrySnapshot {
        Directory,
        Regular(Vec<u8>),
        Symlink(PathBuf),
        Other,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum LogicalValue {
        Null,
        Integer(i64),
        Real(u64),
        Text(String),
        Blob(Vec<u8>),
    }

    impl From<Value> for LogicalValue {
        fn from(value: Value) -> Self {
            match value {
                Value::Null => Self::Null,
                Value::Integer(value) => Self::Integer(value),
                Value::Real(value) => Self::Real(value.to_bits()),
                Value::Text(value) => Self::Text(value),
                Value::Blob(value) => Self::Blob(value),
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct LogicalTableSnapshot {
        columns: Vec<String>,
        rows: Vec<Vec<LogicalValue>>,
    }

    type LogicalDatabaseSnapshot = BTreeMap<String, LogicalTableSnapshot>;

    fn tree_snapshot(root: &Path) -> BTreeMap<PathBuf, EntrySnapshot> {
        fn collect(root: &Path, directory: &Path, entries: &mut BTreeMap<PathBuf, EntrySnapshot>) {
            let mut children = fs::read_dir(directory)
                .expect("snapshot directory")
                .map(|entry| entry.expect("snapshot entry").path())
                .collect::<Vec<_>>();
            children.sort();
            for path in children {
                let relative = path
                    .strip_prefix(root)
                    .expect("snapshot path below root")
                    .to_path_buf();
                let metadata = fs::symlink_metadata(&path).expect("snapshot metadata");
                let snapshot = if metadata.file_type().is_symlink() {
                    EntrySnapshot::Symlink(fs::read_link(&path).expect("snapshot symlink"))
                } else if metadata.is_dir() {
                    EntrySnapshot::Directory
                } else if metadata.is_file() {
                    EntrySnapshot::Regular(fs::read(&path).expect("snapshot bytes"))
                } else {
                    EntrySnapshot::Other
                };
                entries.insert(relative, snapshot);
                if metadata.is_dir() {
                    collect(root, &path, entries);
                }
            }
        }

        let mut entries = BTreeMap::new();
        collect(root, root, &mut entries);
        entries
    }

    fn family_sidecar(database: &Path, suffix: &str) -> PathBuf {
        let mut path = database.as_os_str().to_os_string();
        path.push(suffix);
        PathBuf::from(path)
    }

    fn runtime_sidecar(database: &Path, suffix: &str) -> PathBuf {
        family_sidecar(database, suffix)
    }

    fn expected_diagnostic(
        state: &str,
        database: &Path,
        observed_schema: Option<&str>,
    ) -> JsonValue {
        match state {
            "family_unavailable" => json!({
                "code": BACKEND_ERROR,
                "message": "coordination database family is unavailable",
                "retryable": true,
                "database_state": state,
                "database_path": database.to_string_lossy(),
                "recovery": INSPECT_RECOVERY,
            }),
            "family_unsafe" => json!({
                "code": BACKEND_ERROR,
                "message": "coordination database family is unsafe",
                "retryable": false,
                "database_state": state,
                "database_path": database.to_string_lossy(),
                "recovery": INSPECT_RECOVERY,
            }),
            _ => json!({
                "code": SCHEMA_MISMATCH,
                "message": "coordination database family is not the exact v7 schema",
                "retryable": false,
                "expected_schema": CANONICAL_SCHEMA_IDENTITY,
                "observed_schema": observed_schema,
                "database_state": state,
                "database_path": database.to_string_lossy(),
                "recovery": DELETE_RECOVERY,
            }),
        }
    }

    fn parse_diagnostic(rendered: &str) -> JsonValue {
        serde_json::from_str(rendered).unwrap_or_else(|error| {
            panic!("startup diagnostic is not structured: {error}: {rendered}")
        })
    }

    fn assert_corrupt_ledger_diagnostic(rendered: &str, sequence: u64, reason_fragment: &str) {
        let diagnostic = parse_diagnostic(rendered);
        assert_eq!(diagnostic["code"], "corrupt_ledger");
        assert_eq!(diagnostic["retryable"], false);
        assert!(
            diagnostic["message"]
                .as_str()
                .expect("corrupt-ledger message")
                .contains(&format!("coordination event {sequence} is corrupt"))
        );
        assert!(
            diagnostic["message"]
                .as_str()
                .expect("corrupt-ledger message")
                .contains(reason_fragment),
            "unexpected corrupt-ledger diagnostic: {diagnostic}"
        );
        assert!(
            diagnostic.get("database_state").is_none(),
            "ledger corruption must not become a database-family state"
        );
    }

    fn expected_oversized_observed_schema(identity: &str) -> String {
        assert!(identity.len() > TEST_MAX_OBSERVED_SCHEMA_BYTES);
        let marker = format!("...[truncated; original_bytes={}]", identity.len());
        let mut end = TEST_MAX_OBSERVED_SCHEMA_BYTES - marker.len();
        while !identity.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}{}", &identity[..end], marker)
    }

    fn assert_bounded_identity_diagnostic(
        rendered: &str,
        database: &Path,
        identity: &str,
        expected_observed: &str,
    ) {
        assert!(
            !rendered.contains('\n'),
            "startup diagnostic must remain one line"
        );
        let expected = expected_diagnostic("identity_mismatch", database, Some(expected_observed));
        let expected_bytes = serde_json::to_string(&expected)
            .expect("expected diagnostic serialization")
            .len();
        assert!(
            rendered.len() <= expected_bytes,
            "startup diagnostic was unbounded: observed {} bytes, expected at most {expected_bytes}",
            rendered.len()
        );

        let diagnostic = parse_diagnostic(rendered);
        assert_eq!(diagnostic, expected);
        let observed = diagnostic["observed_schema"]
            .as_str()
            .expect("identity mismatch observed schema");
        assert!(observed.len() <= TEST_MAX_OBSERVED_SCHEMA_BYTES);
        assert_eq!(observed, expected_observed);

        let marker = format!("...[truncated; original_bytes={}]", identity.len());
        let prefix = observed
            .strip_suffix(&marker)
            .expect("oversized identity has an explicit truncation marker");
        assert!(
            identity.is_char_boundary(prefix.len()),
            "observed identity prefix must end on a source UTF-8 boundary"
        );
        assert_eq!(prefix, &identity[..prefix.len()]);
    }

    fn unbound_loopback_address() -> SocketAddr {
        let listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
            .expect("temporary loopback listener");
        listener.local_addr().expect("temporary loopback address")
    }

    async fn assert_oversized_identity_rejection(label: &str, identity: &str) {
        let root = TestRoot::new(label);
        let database = root.database();
        create_identity_fixture(&database, Some(identity)).await;
        let before = tree_snapshot(&root.path);
        let expected_observed = expected_oversized_observed_schema(identity);

        let classification = super::classify(&database).await;
        assert_eq!(
            classification.state(),
            Some(super::DatabaseFamilyState::IdentityMismatch)
        );
        let diagnostic = classification
            .diagnostic(&database)
            .expect("identity mismatch diagnostic")
            .to_string();
        assert_bounded_identity_diagnostic(&diagnostic, &database, identity, &expected_observed);
        assert_eq!(
            classification
                .diagnostic(&database)
                .expect("repeat identity mismatch diagnostic")
                .to_string(),
            diagnostic,
            "bounded representation must be deterministic"
        );
        assert_eq!(tree_snapshot(&root.path), before);

        let store_error = CoordinationStore::open_isolated(&database)
            .await
            .expect_err("oversized identity must be rejected before opening");
        assert_bounded_identity_diagnostic(
            &store_error.to_string(),
            &database,
            identity,
            &expected_observed,
        );
        assert_eq!(tree_snapshot(&root.path), before);

        let runtime_address = unbound_loopback_address();
        let runtime_error = shared_runtime::elect_for_test(CoordinationRuntimeConfig {
            database_path: database.clone(),
            dashboard_address: runtime_address,
        })
        .await
        .expect_err("oversized identity must stop shared runtime election");
        assert_bounded_identity_diagnostic(
            &runtime_error.to_string(),
            &database,
            identity,
            &expected_observed,
        );
        let runtime_probe =
            TcpListener::bind(runtime_address).expect("runtime rejection leaked no listener");
        drop(runtime_probe);
        assert!(!runtime_sidecar(&database, ".runtime.lock").exists());
        assert!(!runtime_sidecar(&database, ".runtime.json").exists());
        assert_eq!(tree_snapshot(&root.path), before);

        let cli_address = unbound_loopback_address();
        let output = Command::new(binary_path())
            .arg("serve")
            .env("SURGEIST_COORDINATION_DB", &database)
            .env("SURGEIST_DASHBOARD_ADDR", cli_address.to_string())
            .stdin(Stdio::null())
            .output()
            .expect("rejected oversized-identity server process");
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty(), "rejection emitted an MCP frame");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 startup diagnostic");
        let diagnostic = stderr
            .strip_prefix("surgeist-agent: ")
            .expect("single startup diagnostic prefix")
            .strip_suffix('\n')
            .expect("single startup diagnostic line");
        assert_bounded_identity_diagnostic(diagnostic, &database, identity, &expected_observed);
        let cli_probe = TcpListener::bind(cli_address).expect("CLI rejection leaked no listener");
        drop(cli_probe);
        assert!(!runtime_sidecar(&database, ".runtime.lock").exists());
        assert!(!runtime_sidecar(&database, ".runtime.json").exists());
        assert_eq!(
            tree_snapshot(&root.path),
            before,
            "oversized identity rejection changed database-family bytes or leaked artifacts"
        );
    }

    async fn assert_store_rejection(
        root: &TestRoot,
        database: &Path,
        state: &str,
        observed_schema: Option<&str>,
    ) {
        let before = tree_snapshot(&root.path);
        let error = CoordinationStore::open_isolated(database)
            .await
            .expect_err("database family must be rejected before opening");
        assert_eq!(
            parse_diagnostic(&error.to_string()),
            expected_diagnostic(state, database, observed_schema)
        );
        assert_eq!(
            tree_snapshot(&root.path),
            before,
            "{state} rejection changed database-family bytes"
        );
    }

    async fn assert_runtime_rejection(
        root: &TestRoot,
        database: &Path,
        state: &str,
        observed_schema: Option<&str>,
    ) {
        let before = tree_snapshot(&root.path);
        let occupied_dashboard =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .expect("occupied dashboard fixture");
        let error = shared_runtime::elect_for_test(CoordinationRuntimeConfig {
            database_path: database.to_path_buf(),
            dashboard_address: occupied_dashboard
                .local_addr()
                .expect("occupied dashboard address"),
        })
        .await
        .expect_err("database family must stop shared runtime election");
        assert_eq!(
            parse_diagnostic(&error.to_string()),
            expected_diagnostic(state, database, observed_schema)
        );
        assert_eq!(
            tree_snapshot(&root.path),
            before,
            "{state} startup leaked a runtime or database artifact"
        );
        assert!(!runtime_sidecar(database, ".runtime.lock").exists());
        assert!(!runtime_sidecar(database, ".runtime.json").exists());
    }

    async fn assert_cli_rejection(
        root: &TestRoot,
        database: &Path,
        state: &str,
        observed_schema: Option<&str>,
    ) {
        let before = tree_snapshot(&root.path);
        let occupied_dashboard =
            TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
                .expect("occupied dashboard fixture");
        let output = Command::new(binary_path())
            .arg("serve")
            .env("SURGEIST_COORDINATION_DB", database)
            .env(
                "SURGEIST_DASHBOARD_ADDR",
                occupied_dashboard
                    .local_addr()
                    .expect("occupied dashboard address")
                    .to_string(),
            )
            .stdin(Stdio::null())
            .output()
            .expect("rejected server process");
        assert_eq!(output.status.code(), Some(1), "{state} exit status");
        assert!(output.stdout.is_empty(), "{state} emitted an MCP frame");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 startup diagnostic");
        let diagnostic = stderr
            .strip_prefix("surgeist-agent: ")
            .expect("single startup diagnostic prefix")
            .strip_suffix('\n')
            .expect("single startup diagnostic line");
        assert!(!diagnostic.contains('\n'));
        assert_eq!(
            parse_diagnostic(diagnostic),
            expected_diagnostic(state, database, observed_schema)
        );
        assert_eq!(
            tree_snapshot(&root.path),
            before,
            "{state} process startup changed bytes or leaked artifacts"
        );
    }

    async fn assert_rejection(
        root: &TestRoot,
        database: &Path,
        state: &str,
        observed_schema: Option<&str>,
    ) {
        assert_store_rejection(root, database, state, observed_schema).await;
        assert_runtime_rejection(root, database, state, observed_schema).await;
        assert_cli_rejection(root, database, state, observed_schema).await;
    }

    async fn assert_corrupt_ledger_rejection(
        root: &TestRoot,
        database: &Path,
        sequence: u64,
        reason_fragment: &str,
    ) {
        let before = tree_snapshot(&root.path);

        let classification = super::classify(database).await;
        assert_eq!(
            classification.state(),
            None,
            "typed ledger corruption must not have a database-family state"
        );
        let diagnostic = classification
            .diagnostic(database)
            .expect("typed ledger corruption must not classify as exact-v5");
        assert_corrupt_ledger_diagnostic(&diagnostic.to_string(), sequence, reason_fragment);
        assert_eq!(tree_snapshot(&root.path), before);

        let store_error = CoordinationStore::open_isolated(database)
            .await
            .expect_err("typed ledger corruption must reject write-capable open");
        assert!(
            matches!(
                store_error,
                CoordinationStoreError::CorruptLedger {
                    sequence: observed,
                    ref reason,
                } if observed == sequence && reason.contains(reason_fragment)
            ),
            "unexpected store error: {store_error}"
        );
        assert_eq!(tree_snapshot(&root.path), before);

        let runtime_address = unbound_loopback_address();
        let runtime_error = shared_runtime::elect_for_test(CoordinationRuntimeConfig {
            database_path: database.to_path_buf(),
            dashboard_address: runtime_address,
        })
        .await
        .expect_err("typed ledger corruption must stop shared runtime election");
        assert_corrupt_ledger_diagnostic(&runtime_error.to_string(), sequence, reason_fragment);
        let runtime_probe =
            TcpListener::bind(runtime_address).expect("runtime rejection leaked no listener");
        drop(runtime_probe);
        assert!(!runtime_sidecar(database, ".runtime.lock").exists());
        assert!(!runtime_sidecar(database, ".runtime.json").exists());
        assert_eq!(tree_snapshot(&root.path), before);

        let cli_address = unbound_loopback_address();
        let output = Command::new(binary_path())
            .arg("serve")
            .env("SURGEIST_COORDINATION_DB", database)
            .env("SURGEIST_DASHBOARD_ADDR", cli_address.to_string())
            .stdin(Stdio::null())
            .output()
            .expect("rejected corrupt-ledger server process");
        assert_eq!(output.status.code(), Some(1));
        assert!(
            output.stdout.is_empty(),
            "corrupt ledger emitted an MCP frame"
        );
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 startup diagnostic");
        let diagnostic = stderr
            .strip_prefix("surgeist-agent: ")
            .expect("single startup diagnostic prefix")
            .strip_suffix('\n')
            .expect("single startup diagnostic line");
        assert!(!diagnostic.contains('\n'));
        assert_corrupt_ledger_diagnostic(diagnostic, sequence, reason_fragment);
        let cli_probe = TcpListener::bind(cli_address).expect("CLI rejection leaked no listener");
        drop(cli_probe);
        assert!(!runtime_sidecar(database, ".runtime.lock").exists());
        assert!(!runtime_sidecar(database, ".runtime.json").exists());
        assert_eq!(
            tree_snapshot(&root.path),
            before,
            "corrupt-ledger rejection changed database-family bytes or leaked artifacts"
        );
    }

    fn binary_path() -> PathBuf {
        let test_binary = std::env::current_exe().expect("current test executable");
        let profile = test_binary
            .parent()
            .and_then(Path::parent)
            .expect("Cargo target profile");
        profile.join(format!(
            "surgeist-agent-mcp{}",
            std::env::consts::EXE_SUFFIX
        ))
    }

    async fn schema_objects(connection: &Connection) -> Vec<SchemaObject> {
        let mut rows = connection
            .sql_query(
                "SELECT type, name, tbl_name, COALESCE(sql, '')
                 FROM sqlite_schema
                 WHERE name NOT LIKE 'sqlite_%'",
                Vec::<Value>::new(),
            )
            .await
            .expect("schema catalog query");
        let mut objects = Vec::new();
        while let Some(row) = rows.next().await.expect("schema catalog row") {
            objects.push(SchemaObject {
                object_type: row.get::<String>(0).expect("schema object type"),
                name: row.get::<String>(1).expect("schema object name"),
                table: row.get::<String>(2).expect("schema owning table"),
                sql: row.get::<String>(3).expect("schema SQL"),
            });
        }
        objects.sort_by(|left, right| {
            (&left.object_type, &left.name, &left.table, &left.sql).cmp(&(
                &right.object_type,
                &right.name,
                &right.table,
                &right.sql,
            ))
        });
        objects
    }

    fn quoted_identifier(identifier: &str) -> String {
        format!("\"{}\"", identifier.replace('"', "\"\""))
    }

    async fn logical_database_snapshot(
        connection: &Connection,
        schema: Option<&LogicalDatabaseSnapshot>,
    ) -> LogicalDatabaseSnapshot {
        let table_columns = if let Some(schema) = schema {
            schema
                .iter()
                .map(|(table, snapshot)| (table.clone(), snapshot.columns.clone()))
                .collect::<BTreeMap<_, _>>()
        } else {
            let mut tables = connection
                .sql_query(
                    "SELECT name
                     FROM sqlite_schema
                     WHERE type = 'table'
                       AND name NOT LIKE 'sqlite_%'
                       AND name <> 'coordination_schema_metadata'
                     ORDER BY name",
                    Vec::<Value>::new(),
                )
                .await
                .expect("logical table inventory");
            let mut table_names = Vec::new();
            while let Some(row) = tables.next().await.expect("logical table row") {
                table_names.push(row.get::<String>(0).expect("logical table name"));
            }

            let mut table_columns = BTreeMap::new();
            for table in table_names {
                let mut columns = connection
                    .sql_query(
                        format!("PRAGMA table_info({})", quoted_identifier(&table)),
                        Vec::<Value>::new(),
                    )
                    .await
                    .expect("logical column inventory");
                let mut names = Vec::new();
                while let Some(row) = columns.next().await.expect("logical column row") {
                    names.push(row.get::<String>(1).expect("logical column name"));
                }
                table_columns.insert(table, names);
            }
            table_columns
        };

        let mut snapshot = BTreeMap::new();
        for (table, columns) in table_columns {
            let select = columns
                .iter()
                .map(|column| quoted_identifier(column))
                .collect::<Vec<_>>()
                .join(", ");
            let mut rows = connection
                .sql_query(
                    format!(
                        "SELECT {select} FROM {} ORDER BY rowid",
                        quoted_identifier(&table)
                    ),
                    Vec::<Value>::new(),
                )
                .await
                .expect("logical row inventory");
            let mut values = Vec::new();
            while let Some(row) = rows.next().await.expect("logical row") {
                let mut logical_row = Vec::with_capacity(row.column_count());
                for index in 0..row.column_count() {
                    logical_row.push(
                        row.get_value(index)
                            .map(LogicalValue::from)
                            .expect("logical row value"),
                    );
                }
                values.push(logical_row);
            }
            snapshot.insert(
                table,
                LogicalTableSnapshot {
                    columns,
                    rows: values,
                },
            );
        }
        snapshot
    }

    async fn compiled_contract() -> SchemaContract {
        let database = Builder::new_local(":memory:")
            .build()
            .await
            .expect("contract database");
        let connection = database.connect().expect("contract connection");
        connection
            .sql_execute_batch(SCHEMA_V5)
            .await
            .expect("compiled v5 schema");
        SchemaContract::from_sorted_objects(schema_objects(&connection).await)
            .expect("compiled schema contract")
    }

    async fn create_schema_family(path: &Path, schema: &str) -> turso::Database {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("fixture database");
        database
            .connect()
            .expect("fixture connection")
            .sql_execute_batch(schema)
            .await
            .expect("fixture schema");
        database
    }

    async fn insert_metadata(database: &turso::Database, rows: &[(&str, &str)]) {
        let connection = database.connect().expect("metadata connection");
        for (key, value) in rows {
            connection
                .sql_execute(
                    "INSERT INTO coordination_schema_metadata (key, value) VALUES (?, ?)",
                    vec![
                        Value::Text((*key).to_owned()),
                        Value::Text((*value).to_owned()),
                    ],
                )
                .await
                .expect("fixture metadata row");
        }
    }

    async fn create_exact_v5(path: &Path) {
        let contract = compiled_contract().await;
        let database = create_schema_family(path, SCHEMA_V5).await;
        insert_metadata(
            &database,
            &[
                ("schema_identity", LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
                ("schema_contract_digest", contract.digest()),
            ],
        )
        .await;
        drop(database);
    }

    async fn create_exact_v6(path: &Path) {
        let contract = ImmediatePredecessorSchemaContract::compiled()
            .await
            .expect("compiled v6 contract");
        let database = create_schema_family(path, SCHEMA_V5).await;
        let connection = database.connect().expect("v6 fixture connection");
        install_v6_migration_additions(&connection)
            .await
            .expect("v6 fixture additions");
        drop(connection);
        insert_metadata(
            &database,
            &[
                ("schema_identity", IMMEDIATE_PREDECESSOR_SCHEMA_IDENTITY),
                ("schema_contract_digest", contract.digest()),
            ],
        )
        .await;
        drop(database);
    }

    async fn seed_existing_workspaces(path: &Path) {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("workspace fixture database");
        database
            .connect()
            .expect("workspace fixture connection")
            .sql_execute_batch(
                "INSERT INTO coordination_workspace_projection (workspace_id, title)
                 VALUES ('workspace-a', 'Workspace A'), ('workspace-b', 'Workspace B');",
            )
            .await
            .expect("existing workspace rows");
    }

    async fn seed_existing_user_rows(path: &Path, label: &str) {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("user-row fixture database");
        let store = CoordinationStore::from_test_database_without_family_admission(database);
        canonical_projects(
            &store,
            &format!("/workspace/{label}"),
            &["Preserved project", "Preserved sibling project"],
        )
        .await;
    }

    async fn assert_zero_cursor_first_issue_create(store: &CoordinationStore, repository: &str) {
        let runtime = store
            .workspace_for_repository(repository)
            .await
            .expect("migrated workspace lookup")
            .expect("migrated issue workspace");
        let mutation = NormalizedIssueMutation::try_from(CoordinatorIssueRequest {
            command: CoordinatorIssueCommandInput::Create {
                path: "P01".into(),
                expected_issue_cursor: 0,
                title: "First migrated issue".into(),
                detail: "The predecessor cursor begins at zero".into(),
                priority: IssuePriorityInput::Normal,
            },
        })
        .expect("migrated issue command");
        let result: super::super::role::IssueMutationResult = store
            .mutate_issue(&runtime, mutation)
            .await
            .map(Into::into)
            .expect("first migrated issue create");
        assert_eq!((result.revision, result.issue_cursor), (1, 1));
    }

    async fn expected_zero_issue_cursors(path: &Path) -> Vec<Vec<String>> {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("workspace cursor expectation database");
        query_text_rows(
            &database
                .connect()
                .expect("workspace cursor expectation connection"),
            "SELECT workspace_id, '0'
             FROM coordination_workspace_projection
             ORDER BY workspace_id",
            2,
        )
        .await
    }

    async fn seed_legacy_review_rows(path: &Path) {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("legacy review fixture database");
        database
            .connect()
            .expect("legacy review fixture connection")
            .sql_execute_batch(
                "INSERT INTO coordination_findings (
                    finding_id, workspace_id, finding_kind, snapshot_id, revision_id,
                    section_id, assignment_id, severity, summary, detail, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (
                    'legacy-finding', 'legacy-workspace', 'planning', 'legacy-snapshot',
                    'legacy-revision', 'legacy-section', NULL, 'high',
                    'legacy summary', 'legacy detail — preserve bytes', 'open', 41, NULL
                 );
                 INSERT INTO coordination_planning_review_evidence (
                    evidence_id, workspace_id, snapshot_id, disposition,
                    recorded_sequence, invalidated_sequence
                 ) VALUES (
                    'legacy-evidence', 'legacy-workspace', 'legacy-snapshot',
                    'changes_requested', 42, NULL
                 );",
            )
            .await
            .expect("legacy review fixture rows");
    }

    async fn query_text_rows(
        connection: &Connection,
        query: &str,
        width: usize,
    ) -> Vec<Vec<String>> {
        let mut rows = connection
            .sql_query(query, Vec::<Value>::new())
            .await
            .expect("logical row query");
        let mut result = Vec::new();
        while let Some(row) = rows.next().await.expect("logical row") {
            result.push(
                (0..width)
                    .map(|column| row.get::<String>(column).expect("logical row value"))
                    .collect(),
            );
        }
        result
    }

    async fn legacy_review_rows(path: &Path) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("legacy review read database");
        let connection = database.connect().expect("legacy review read connection");
        let findings = query_text_rows(
            &connection,
            "SELECT finding_id, workspace_id, finding_kind,
                    COALESCE(snapshot_id, '<null>'), COALESCE(revision_id, '<null>'),
                    COALESCE(section_id, '<null>'), COALESCE(assignment_id, '<null>'),
                    severity, summary, detail, disposition,
                    CAST(recorded_sequence AS TEXT),
                    COALESCE(CAST(invalidated_sequence AS TEXT), '<null>')
             FROM coordination_findings
             ORDER BY finding_id",
            13,
        )
        .await;
        let evidence = query_text_rows(
            &connection,
            "SELECT evidence_id, workspace_id, snapshot_id, disposition,
                    CAST(recorded_sequence AS TEXT),
                    COALESCE(CAST(invalidated_sequence AS TEXT), '<null>')
             FROM coordination_planning_review_evidence
             ORDER BY evidence_id",
            6,
        )
        .await;
        (findings, evidence)
    }

    async fn assert_exact_v7_store(store: &CoordinationStore) {
        let connection = store.database.connect().expect("exact-v7 connection");
        let contract = CanonicalSchemaContract::compiled()
            .await
            .expect("compiled v7 contract");
        assert_eq!(schema_objects(&connection).await, contract.objects());
        let metadata = query_text_rows(
            &connection,
            "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
            2,
        )
        .await;
        assert_eq!(
            metadata,
            contract
                .metadata()
                .into_iter()
                .map(|(key, value)| vec![key, value])
                .collect::<Vec<_>>()
        );
    }

    async fn issue_cursors(path: &Path) -> Vec<Vec<String>> {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("issue metadata read database");
        query_text_rows(
            &database.connect().expect("issue metadata read connection"),
            "SELECT workspace_id, CAST(issue_cursor AS TEXT)
             FROM coordination_issue_metadata
             ORDER BY workspace_id",
            2,
        )
        .await
    }

    async fn report_association_count(path: &Path) -> i64 {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("report association read database");
        let connection = database
            .connect()
            .expect("report association read connection");
        let mut rows = connection
            .sql_query(
                "SELECT COUNT(*) FROM coordination_planning_review_report_findings",
                Vec::<Value>::new(),
            )
            .await
            .expect("report association count query");
        rows.next()
            .await
            .expect("report association count row")
            .expect("report association count")
            .get::<i64>(0)
            .expect("report association count value")
    }

    async fn create_hierarchy_ledger(path: &Path) -> CoordinationStore {
        let store = CoordinationStore::open_isolated(path)
            .await
            .expect("file-backed exact-v5 store");
        canonical_projects(
            &store,
            "/workspace/typed-replay",
            &[
                "Reserved project",
                "Typed replay project",
                "Third replay project",
            ],
        )
        .await;
        store
    }

    async fn create_import_receipt_ledger(path: &Path) -> CoordinationStore {
        let store = CoordinationStore::open_isolated(path)
            .await
            .expect("file-backed exact-v5 store");
        let repository = CanonicalRepositoryRoot::normalize("/workspace/import-receipt")
            .expect("canonical import repository");
        let title = Title::normalize("Import receipt workspace").expect("workspace title");
        let display_label = WorkspaceDisplayLabel::for_repository(title.as_str(), &repository)
            .expect("workspace display label");
        let command = NormalizedCommand::BootstrapImport(NormalizedBootstrapImport::for_caller(
            CommandId::generate(),
            WorkspaceAllocationCursor::ZERO,
            strict_packet("P01", vec![project_entry("P01")], Vec::new()),
            title,
            display_label,
            WorkspaceProvenanceKey::for_repository(&repository),
            repository,
        ));
        store
            .execute(&command)
            .await
            .expect("file-backed strict import");
        store
    }

    async fn import_receipt_result_json(store: &CoordinationStore) -> String {
        let connection = store.database.connect().expect("receipt read connection");
        let mut rows = connection
            .sql_query(
                "SELECT result_json FROM coordination_import_receipts LIMIT 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("receipt value query");
        let row = rows
            .next()
            .await
            .expect("receipt value row")
            .expect("import receipt");
        row.get::<String>(0).expect("receipt result JSON")
    }

    async fn replace_import_receipt_value_preserving_schema(
        store: &CoordinationStore,
        column: &str,
        value: Value,
    ) {
        let update = match column {
            "request_key" => "UPDATE coordination_import_receipts SET request_key = ?",
            "packet_digest" => "UPDATE coordination_import_receipts SET packet_digest = ?",
            "expected_cursor" => "UPDATE coordination_import_receipts SET expected_cursor = ?",
            "result_json" => "UPDATE coordination_import_receipts SET result_json = ?",
            _ => panic!("unsupported import-receipt fixture column: {column}"),
        };
        let connection = store
            .database
            .connect()
            .expect("receipt corruption connection");
        let mut rows = connection
            .sql_query(
                "SELECT sql
                 FROM sqlite_schema
                 WHERE type = 'trigger'
                   AND name = 'coordination_import_receipts_no_update'
                 LIMIT 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("receipt trigger query");
        let trigger_sql = rows
            .next()
            .await
            .expect("receipt trigger row")
            .expect("receipt update trigger")
            .get::<String>(0)
            .expect("receipt trigger SQL");
        connection
            .sql_execute_batch("DROP TRIGGER coordination_import_receipts_no_update;")
            .await
            .expect("drop immutable-receipt trigger");
        connection
            .sql_execute(update, vec![value])
            .await
            .expect("replace import-receipt value");
        connection
            .sql_execute_batch(&trigger_sql)
            .await
            .expect("restore exact immutable-receipt trigger");
    }

    async fn replace_payload_preserving_schema(
        store: &CoordinationStore,
        sequence: u64,
        payload_json: String,
    ) {
        let connection = store.database.connect().expect("corruption connection");
        let mut rows = connection
            .sql_query(
                "SELECT sql
                 FROM sqlite_schema
                 WHERE type = 'trigger' AND name = 'coordination_events_no_update'
                 LIMIT 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("event trigger query");
        let trigger_sql = rows
            .next()
            .await
            .expect("event trigger row")
            .expect("event update trigger")
            .get::<String>(0)
            .expect("event trigger SQL");
        connection
            .sql_execute_batch("DROP TRIGGER coordination_events_no_update;")
            .await
            .expect("drop immutable-event trigger");
        connection
            .sql_execute(
                "UPDATE coordination_events SET payload_json = ? WHERE sequence = ?",
                vec![
                    Value::Text(payload_json),
                    Value::Integer(i64::try_from(sequence).expect("fixture sequence")),
                ],
            )
            .await
            .expect("replace event payload");
        connection
            .sql_execute_batch(&trigger_sql)
            .await
            .expect("restore exact immutable-event trigger");
    }

    async fn create_identity_fixture(path: &Path, identity: Option<&str>) {
        let contract = compiled_contract().await;
        let database = create_schema_family(path, SCHEMA_V5).await;
        if let Some(identity) = identity {
            insert_metadata(&database, &[("schema_identity", identity)]).await;
        }
        insert_metadata(&database, &[("schema_contract_digest", contract.digest())]).await;
        drop(database);
    }

    #[tokio::test]
    async fn family_absent_initializes_atomically_as_exact_v7() {
        let root = TestRoot::new("p04-t02-family-absent");
        let database = root.database();
        assert!(tree_snapshot(&root.path).is_empty());

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("absent family initializes");
        let classification = super::classify(&database).await;
        assert_eq!(
            classification
                .state()
                .map(super::DatabaseFamilyState::as_str),
            Some("exact_v7")
        );
        drop(store);

        let reopened = CoordinationStore::open_isolated(&database)
            .await
            .expect("initialized exact-v7 family reopens");
        let connection = reopened.database.connect().expect("v7 connection");
        let mut rows = connection
            .sql_query(
                "SELECT key, value
                 FROM coordination_schema_metadata
                 ORDER BY key",
                Vec::<Value>::new(),
            )
            .await
            .expect("v7 metadata query");
        let mut metadata = Vec::new();
        while let Some(row) = rows.next().await.expect("v6 metadata row") {
            metadata.push((
                row.get::<String>(0).expect("metadata key"),
                row.get::<String>(1).expect("metadata value"),
            ));
        }
        assert_eq!(metadata.len(), 2);
        assert_eq!(metadata[1].0, "schema_identity");
        assert_eq!(metadata[1].1, "surgeist-agent:coordination:v7");
    }

    #[tokio::test]
    async fn family_classifies_exact_v7_v6_and_v5_without_accepting_partial_v7() {
        let current_root = TestRoot::new("p08-c01-t01-exact-v7-family");
        let current_database = current_root.database();
        let current_store = CoordinationStore::open_isolated(&current_database)
            .await
            .expect("fresh exact-v7 family");
        assert_eq!(
            super::classify(&current_database)
                .await
                .state()
                .map(super::DatabaseFamilyState::as_str),
            Some("exact_v7")
        );
        drop(current_store);

        let immediate_root = TestRoot::new("p08-c01-t01-exact-v6-family");
        let immediate_database = immediate_root.database();
        create_exact_v6(&immediate_database).await;
        assert_eq!(
            super::classify(&immediate_database).await.state(),
            Some(super::DatabaseFamilyState::ExactV6)
        );

        let legacy_root = TestRoot::new("p08-c01-t01-exact-v5-family");
        let legacy_database = legacy_root.database();
        create_exact_v5(&legacy_database).await;
        assert_eq!(
            super::classify(&legacy_database).await.state(),
            Some(super::DatabaseFamilyState::ExactV5)
        );

        let partial_root = TestRoot::new("p08-c01-t01-partial-v7-family");
        let partial_database = partial_root.database();
        create_exact_v6(&partial_database).await;
        let partial = Builder::new_local(partial_database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("partial-v7 database");
        let partial_connection = partial.connect().expect("partial-v7 connection");
        partial_connection
            .sql_execute_batch(
                "CREATE TABLE coordination_issue_metadata (
                    workspace_id TEXT PRIMARY KEY,
                    issue_cursor INTEGER NOT NULL CHECK (
                        issue_cursor BETWEEN 0 AND 9223372036854775807
                    )
                 );
                 UPDATE coordination_schema_metadata
                 SET value = 'surgeist-agent:coordination:v7'
                 WHERE key = 'schema_identity';",
            )
            .await
            .expect("partial-v7 fixture");
        drop(partial_connection);
        drop(partial);
        assert_eq!(
            super::classify(&partial_database).await.state(),
            Some(super::DatabaseFamilyState::StructureMismatch)
        );
    }

    #[tokio::test]
    async fn family_unavailable_has_retryable_backend_diagnostic() {
        let root = TestRoot::new("p04-t02-family-unavailable");
        let blocker = root.path.join("not-a-directory");
        fs::write(&blocker, b"preserve unavailable ancestor").expect("path blocker");
        let database = blocker.join("coordination.db");
        assert_rejection(&root, &database, "family_unavailable", None).await;
    }

    #[tokio::test]
    async fn family_unsafe_rejects_non_regular_family_entry() {
        let root = TestRoot::new("p04-t02-family-unsafe");
        let database = root.database();
        fs::create_dir(&database).expect("unsafe primary directory");
        assert_rejection(&root, &database, "family_unsafe", None).await;
    }

    #[tokio::test]
    async fn orphan_sidecar_is_not_initialized() {
        let root = TestRoot::new("p04-t02-orphan-sidecar");
        let database = root.database();
        fs::write(family_sidecar(&database, "-wal"), b"orphan wal").expect("orphan WAL fixture");
        assert_rejection(&root, &database, "orphan_sidecar", None).await;
    }

    #[tokio::test]
    async fn zero_length_primary_is_not_initialized() {
        let root = TestRoot::new("p04-t02-zero-length");
        let database = root.database();
        fs::write(&database, []).expect("zero-length primary");
        assert_rejection(&root, &database, "zero_length", None).await;
    }

    #[tokio::test]
    async fn malformed_family_is_byte_preserved() {
        let root = TestRoot::new("p04-t02-malformed");
        let database = root.database();
        fs::write(&database, b"not a local Turso database").expect("malformed primary");
        assert_rejection(&root, &database, "malformed", None).await;
    }

    #[tokio::test]
    async fn empty_schema_database_is_not_initialized() {
        let root = TestRoot::new("p04-t02-empty-schema");
        let database = root.database();
        let fixture = create_schema_family(&database, "PRAGMA user_version = 1;").await;
        drop(fixture);
        assert_rejection(&root, &database, "empty_schema", None).await;
    }

    #[tokio::test]
    async fn missing_identity_is_not_treated_as_empty() {
        let root = TestRoot::new("p04-t02-missing-identity");
        let database = root.database();
        create_identity_fixture(&database, None).await;
        assert_rejection(&root, &database, "missing_identity", None).await;
    }

    #[tokio::test]
    async fn identity_mismatch_reports_exact_stored_identity() {
        let root = TestRoot::new("p04-t02-identity-mismatch");
        let database = root.database();
        create_identity_fixture(&database, Some(V4_IDENTITY)).await;
        assert_rejection(&root, &database, "identity_mismatch", Some(V4_IDENTITY)).await;
    }

    #[tokio::test]
    async fn identity_at_observed_schema_bound_is_reported_exactly() {
        for (label, identity) in [
            (
                "p04-t02-bounded-ascii",
                "a".repeat(TEST_MAX_OBSERVED_SCHEMA_BYTES),
            ),
            (
                "p04-t02-bounded-multibyte",
                "\u{00e9}".repeat(TEST_MAX_OBSERVED_SCHEMA_BYTES / 2),
            ),
        ] {
            let root = TestRoot::new(label);
            let database = root.database();
            create_identity_fixture(&database, Some(&identity)).await;
            assert_rejection(&root, &database, "identity_mismatch", Some(&identity)).await;
        }
    }

    #[tokio::test]
    async fn oversized_ascii_identity_has_bounded_startup_diagnostic() {
        let identity = "x".repeat(1024 * 1024);
        assert_oversized_identity_rejection("p04-t02-oversized-ascii", &identity).await;
    }

    #[tokio::test]
    async fn oversized_multibyte_identity_has_utf8_bounded_startup_diagnostic() {
        let identity = "\u{00e9}".repeat(200_000);
        assert_oversized_identity_rejection("p04-t02-oversized-multibyte", &identity).await;
    }

    #[tokio::test]
    async fn structure_mismatch_reports_v5_identity() {
        let root = TestRoot::new("p04-t02-structure-mismatch");
        let database = root.database();
        create_exact_v5(&database).await;
        let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered database");
        altered
            .connect()
            .expect("altered connection")
            .sql_execute_batch("CREATE TABLE unexpected_v5_object (value TEXT NOT NULL);")
            .await
            .expect("unexpected catalog object");
        drop(altered);
        assert_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn canonical_v6_migrates_atomically_to_exact_v7_with_zero_issue_cursors() {
        let root = TestRoot::new("p08-c01-t02-canonical-v6-migration");
        let database = root.database();
        create_exact_v6(&database).await;
        seed_existing_user_rows(&database, "v6-row-preservation").await;
        seed_legacy_review_rows(&database).await;
        let before_rows = legacy_review_rows(&database).await;
        let expected_cursors = expected_zero_issue_cursors(&database).await;
        let before_database = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("pre-migration logical database");
        let before_connection = before_database
            .connect()
            .expect("pre-migration logical connection");
        let before_logical_rows = logical_database_snapshot(&before_connection, None).await;
        drop(before_connection);
        drop(before_database);

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("exact-v6 family migrates");
        assert_exact_v7_store(&store).await;
        assert_eq!(issue_cursors(&database).await, expected_cursors);
        assert_eq!(legacy_review_rows(&database).await, before_rows);
        let after_connection = store
            .database
            .connect()
            .expect("post-migration logical connection");
        assert_eq!(
            logical_database_snapshot(&after_connection, Some(&before_logical_rows)).await,
            before_logical_rows,
            "v6-to-v7 migration changed predecessor logical rows"
        );
        assert_zero_cursor_first_issue_create(&store, "/workspace/v6-row-preservation").await;
        drop(store);

        shared_runtime::elect_for_test(CoordinationRuntimeConfig {
            database_path: database.clone(),
            dashboard_address: unbound_loopback_address(),
        })
        .await
        .expect("migrated v7 passes runtime admission");

        let cli_address = unbound_loopback_address();
        let mut child = Command::new(binary_path())
            .arg("serve")
            .env("SURGEIST_COORDINATION_DB", &database)
            .env("SURGEIST_DASHBOARD_ADDR", cli_address.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("migrated v7 CLI admission");
        let runtime_record = runtime_sidecar(&database, ".runtime.json");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            if runtime_record.exists() {
                break;
            }
            if let Some(status) = child.try_wait().expect("CLI admission status") {
                panic!("migrated v7 CLI exited before publishing its runtime record: {status}");
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "migrated v7 CLI did not publish its runtime record before the deadline"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            super::classify(&database).await.state(),
            Some(super::DatabaseFamilyState::ExactV7)
        );
        child.kill().expect("terminate admitted CLI fixture");
        child.wait().expect("reap admitted CLI fixture");
    }

    #[tokio::test]
    async fn canonical_v5_migrates_through_v6_to_v7_in_one_transaction() {
        let root = TestRoot::new("p08-c01-t02-canonical-v5-migration");
        let database = root.database();
        create_exact_v5(&database).await;
        seed_existing_user_rows(&database, "v5-row-preservation").await;
        seed_legacy_review_rows(&database).await;
        let before_rows = legacy_review_rows(&database).await;
        let expected_cursors = expected_zero_issue_cursors(&database).await;
        let before_database = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("pre-migration logical database");
        let before_connection = before_database
            .connect()
            .expect("pre-migration logical connection");
        let before_logical_rows = logical_database_snapshot(&before_connection, None).await;
        drop(before_connection);
        drop(before_database);

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("exact-v5 family migrates through v6 to v7");
        assert_exact_v7_store(&store).await;
        assert_eq!(issue_cursors(&database).await, expected_cursors);
        assert_eq!(legacy_review_rows(&database).await, before_rows);
        assert_eq!(report_association_count(&database).await, 0);
        let after_connection = store
            .database
            .connect()
            .expect("post-migration logical connection");
        assert_eq!(
            logical_database_snapshot(&after_connection, Some(&before_logical_rows)).await,
            before_logical_rows,
            "v5-to-v7 migration changed predecessor logical rows"
        );
        assert_zero_cursor_first_issue_create(&store, "/workspace/v5-row-preservation").await;
    }

    #[tokio::test]
    async fn failed_v5_or_v6_migration_rolls_back_catalog_rows_and_metadata() {
        for (label, immediate, expected_state) in [
            (
                "p08-c01-t02-v5-rollback",
                false,
                super::DatabaseFamilyState::ExactV5,
            ),
            (
                "p08-c01-t02-v6-rollback",
                true,
                super::DatabaseFamilyState::ExactV6,
            ),
        ] {
            let root = TestRoot::new(label);
            let database = root.database();
            if immediate {
                create_exact_v6(&database).await;
            } else {
                create_exact_v5(&database).await;
            }
            seed_existing_workspaces(&database).await;
            seed_legacy_review_rows(&database).await;
            let before_rows = legacy_review_rows(&database).await;
            let before_database =
                Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
                    .build()
                    .await
                    .expect("pre-migration database");
            let before_connection = before_database.connect().expect("pre-migration connection");
            let before_catalog = schema_objects(&before_connection).await;
            let before_metadata = query_text_rows(
                &before_connection,
                "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
                2,
            )
            .await;
            drop(before_connection);
            drop(before_database);

            let error = with_interruption(
                MutationClassification::MigrateSchema,
                InterruptionPoint::BeforeCommit,
                CoordinationStore::open_isolated(&database),
            )
            .await
            .expect_err("interrupted migration must fail before store publication");
            assert!(matches!(error, CoordinationStoreError::Backend(_)));

            let after_database = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
                .build()
                .await
                .expect("post-interruption database");
            let after_connection = after_database
                .connect()
                .expect("post-interruption connection");
            assert_eq!(schema_objects(&after_connection).await, before_catalog);
            assert_eq!(
                query_text_rows(
                    &after_connection,
                    "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
                    2,
                )
                .await,
                before_metadata
            );
            assert_eq!(legacy_review_rows(&database).await, before_rows);
            assert_eq!(
                super::classify(&database).await.state(),
                Some(expected_state)
            );
        }
    }

    #[tokio::test]
    async fn concurrent_predecessor_openers_observe_only_complete_v7() {
        for (label, immediate) in [
            ("p08-c01-t02-concurrent-v5-openers", false),
            ("p08-c01-t02-concurrent-v6-openers", true),
        ] {
            let root = TestRoot::new(label);
            let database = root.database();
            if immediate {
                create_exact_v6(&database).await;
            } else {
                create_exact_v5(&database).await;
            }
            seed_existing_workspaces(&database).await;
            seed_legacy_review_rows(&database).await;
            let before_rows = legacy_review_rows(&database).await;

            let (first, second) = tokio::join!(
                CoordinationStore::open_isolated(&database),
                CoordinationStore::open_isolated(&database),
            );
            for result in [first, second] {
                match result {
                    Ok(store) => assert_exact_v7_store(&store).await,
                    Err(CoordinationStoreError::Backend(_)) => {
                        let retry = CoordinationStore::open_isolated(&database)
                            .await
                            .expect("retryable concurrent opener recovers");
                        assert_exact_v7_store(&retry).await;
                    }
                    Err(error) => panic!("concurrent opener returned destructive error: {error}"),
                }
            }
            assert_eq!(legacy_review_rows(&database).await, before_rows);
            assert_eq!(
                super::classify(&database).await.state(),
                Some(super::DatabaseFamilyState::ExactV7)
            );
            assert_eq!(
                issue_cursors(&database).await,
                vec![
                    vec!["workspace-a".to_owned(), "0".to_owned()],
                    vec!["workspace-b".to_owned(), "0".to_owned()],
                ]
            );
        }
    }

    #[tokio::test]
    async fn committed_unacknowledged_v7_migration_reopens_without_reapplying_ddl() {
        for (label, immediate) in [
            ("p08-c01-t02-lost-v5-migration-ack", false),
            ("p08-c01-t02-lost-v6-migration-ack", true),
        ] {
            let root = TestRoot::new(label);
            let database = root.database();
            if immediate {
                create_exact_v6(&database).await;
            } else {
                create_exact_v5(&database).await;
            }
            seed_existing_workspaces(&database).await;
            seed_legacy_review_rows(&database).await;
            let before_rows = legacy_review_rows(&database).await;

            let error = with_interruption(
                MutationClassification::MigrateSchema,
                InterruptionPoint::AfterCommitBeforeAcknowledge,
                CoordinationStore::open_isolated(&database),
            )
            .await
            .expect_err("committed migration acknowledgement is lost");
            assert!(matches!(error, CoordinationStoreError::Backend(_)));
            assert_eq!(
                super::classify(&database).await.state(),
                Some(super::DatabaseFamilyState::ExactV7)
            );

            let reopened = with_interruption(
                MutationClassification::MigrateSchema,
                InterruptionPoint::BeforeCommit,
                CoordinationStore::open_isolated(&database),
            )
            .await
            .expect("committed migration reopens without replaying DDL");
            assert_exact_v7_store(&reopened).await;
            assert_eq!(legacy_review_rows(&database).await, before_rows);
            assert_eq!(
                issue_cursors(&database).await,
                vec![
                    vec!["workspace-a".to_owned(), "0".to_owned()],
                    vec!["workspace-b".to_owned(), "0".to_owned()],
                ]
            );
        }
    }

    #[tokio::test]
    async fn migrated_legacy_review_rows_remain_unlinked() {
        let root = TestRoot::new("p07-c01-t02-unlinked-legacy-review");
        let database = root.database();
        create_exact_v5(&database).await;
        seed_legacy_review_rows(&database).await;
        let before_rows = legacy_review_rows(&database).await;

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("legacy review database migrates");
        assert_exact_v7_store(&store).await;
        assert_eq!(legacy_review_rows(&database).await, before_rows);
        assert_eq!(report_association_count(&database).await, 0);
    }

    #[tokio::test]
    async fn import_receipt_request_key_corruption_rejects_startup_without_mutation() {
        let root = TestRoot::new("p04-t04-corrupt-import-request-key");
        let database = root.database();
        let store = create_import_receipt_ledger(&database).await;
        replace_import_receipt_value_preserving_schema(
            &store,
            "request_key",
            Value::Text(format!("sha256:{}", "0".repeat(64))),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            1,
            "import receipt does not preserve its exact request and result",
        )
        .await;
    }

    #[tokio::test]
    async fn import_receipt_packet_identity_corruption_rejects_startup_without_mutation() {
        let root = TestRoot::new("p04-t04-corrupt-import-packet");
        let database = root.database();
        let store = create_import_receipt_ledger(&database).await;
        replace_import_receipt_value_preserving_schema(
            &store,
            "packet_digest",
            Value::Text(format!("sha256:{}", "f".repeat(64))),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            1,
            "import receipt does not preserve its exact request and result",
        )
        .await;
    }

    #[tokio::test]
    async fn import_receipt_cursor_identity_corruption_rejects_startup_without_mutation() {
        let root = TestRoot::new("p04-t04-corrupt-import-cursor");
        let database = root.database();
        let store = create_import_receipt_ledger(&database).await;
        replace_import_receipt_value_preserving_schema(
            &store,
            "expected_cursor",
            Value::Integer(1),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            1,
            "import receipt does not preserve its exact request and result",
        )
        .await;
    }

    #[tokio::test]
    async fn import_receipt_noncanonical_result_bytes_reject_startup_without_mutation() {
        let root = TestRoot::new("p04-t04-corrupt-import-result-bytes");
        let database = root.database();
        let store = create_import_receipt_ledger(&database).await;
        let result_json = import_receipt_result_json(&store).await;
        replace_import_receipt_value_preserving_schema(
            &store,
            "result_json",
            Value::Text(format!(" {result_json}")),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            1,
            "import receipt does not preserve its exact request and result",
        )
        .await;
    }

    #[tokio::test]
    async fn project_payload_command_title_mismatch_is_corrupt_before_open_without_artifacts() {
        let root = TestRoot::new("p04-t02-project-command-payload-mismatch");
        let database = root.database();
        let store = create_hierarchy_ledger(&database).await;
        let mut payload = serde_json::from_str::<JsonValue>(
            &store.event_payload(2).await.expect("project event payload"),
        )
        .expect("project payload JSON");
        payload["title"] = json!("Payload title disagrees with command");
        replace_payload_preserving_schema(
            &store,
            2,
            serde_json::to_string(&payload).expect("mismatched project payload"),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            2,
            "project payload title does not match command title",
        )
        .await;
    }

    #[tokio::test]
    async fn malformed_event_payload_is_corrupt_before_open_without_artifacts() {
        let root = TestRoot::new("p04-t02-malformed-event-payload");
        let database = root.database();
        let store = create_hierarchy_ledger(&database).await;
        replace_payload_preserving_schema(&store, 3, "{malformed".to_owned()).await;
        drop(store);

        assert_corrupt_ledger_rejection(&root, &database, 3, "invalid payload_json").await;
    }

    #[tokio::test]
    async fn parent_path_uuid_mismatch_is_corrupt_before_open_without_artifacts() {
        let root = TestRoot::new("p04-t02-parent-identity-mismatch");
        let database = root.database();
        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("file-backed exact-v5 store");
        store
            .import_test_packet(
                strict_packet(
                    "P02",
                    vec![
                        project_entry("P02"),
                        child_entry("P02/I01", "Typed replay initiative"),
                    ],
                    vec![("P01", "archived")],
                ),
                CanonicalRepositoryRoot::normalize("/workspace/typed-replay")
                    .expect("canonical import repository"),
            )
            .await
            .expect("imported hierarchy");
        let mut payload = serde_json::from_str::<JsonValue>(
            &store.event_payload(1).await.expect("import event payload"),
        )
        .expect("import payload JSON");
        payload["documents"][1]["parent_entity_id"] = json!(EntityId::generate().to_string());
        replace_payload_preserving_schema(
            &store,
            1,
            serde_json::to_string(&payload).expect("mismatched import payload"),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            1,
            "bootstrap entity parent diverges from canonical hierarchy",
        )
        .await;
    }

    #[tokio::test]
    async fn changed_column_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-changed-column");
        let database = root.database();
        let altered_schema = SCHEMA_V5.replace(
            "display_label TEXT NOT NULL CHECK (length(display_label) > 0)",
            "display_label BLOB NOT NULL CHECK (length(display_label) > 0)",
        );
        let contract = compiled_contract().await;
        let fixture = create_schema_family(&database, &altered_schema).await;
        insert_metadata(
            &fixture,
            &[
                ("schema_identity", LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
                ("schema_contract_digest", contract.digest()),
            ],
        )
        .await;
        drop(fixture);
        assert_store_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn changed_index_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-changed-index");
        let database = root.database();
        create_exact_v5(&database).await;
        let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered database");
        altered
            .connect()
            .expect("altered connection")
            .sql_execute_batch(
                "DROP INDEX coordination_events_workspace_sequence;
                 CREATE INDEX coordination_events_workspace_sequence
                     ON coordination_events (workspace_sequence, workspace_id);",
            )
            .await
            .expect("changed index");
        drop(altered);
        assert_store_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn changed_trigger_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-changed-trigger");
        let database = root.database();
        create_exact_v5(&database).await;
        let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered database");
        altered
            .connect()
            .expect("altered connection")
            .sql_execute_batch(
                "DROP TRIGGER coordination_events_no_update;
                 CREATE TRIGGER coordination_events_no_update
                 BEFORE UPDATE ON coordination_events
                 BEGIN
                     SELECT RAISE(ABORT, 'changed trigger');
                 END;",
            )
            .await
            .expect("changed trigger");
        drop(altered);
        assert_store_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn unexpected_metadata_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-extra-metadata");
        let database = root.database();
        create_exact_v5(&database).await;
        let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered database");
        altered
            .connect()
            .expect("altered connection")
            .sql_execute(
                "INSERT INTO coordination_schema_metadata (key, value) VALUES ('extra', 'row')",
                Vec::<Value>::new(),
            )
            .await
            .expect("extra metadata");
        drop(altered);
        assert_store_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn digest_metadata_mismatch_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-digest-metadata");
        let database = root.database();
        create_exact_v5(&database).await;
        let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered database");
        altered
            .connect()
            .expect("altered connection")
            .sql_execute(
                "UPDATE coordination_schema_metadata
                 SET value = ?
                 WHERE key = 'schema_contract_digest'",
                vec![Value::Text(format!("sha256:{}", "0".repeat(64)))],
            )
            .await
            .expect("changed metadata digest");
        drop(altered);
        assert_store_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(LEGACY_PREDECESSOR_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn print_path_does_not_open_or_change_family() {
        let root = TestRoot::new("p04-t02-print-path");
        let database = root.database();
        fs::write(&database, b"preserve malformed primary").expect("print-path primary");
        fs::write(family_sidecar(&database, "-wal"), b"preserve wal").expect("print-path WAL");
        fs::write(family_sidecar(&database, "-shm"), b"preserve shm").expect("print-path SHM");
        let before = tree_snapshot(&root.path);

        let output = Command::new(binary_path())
            .arg("print-path")
            .env("SURGEIST_COORDINATION_DB", &database)
            .output()
            .expect("print-path process");
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 print-path output"),
            format!("{}\n", database.display())
        );
        assert!(output.stderr.is_empty());
        assert_eq!(tree_snapshot(&root.path), before);
    }

    #[tokio::test]
    async fn stopped_v4_deletion_recreates_clean_exact_v7() {
        let root = TestRoot::new("p04-t02-v4-recreation");
        let database = root.database();
        let v4 = create_schema_family(
            &database,
            "CREATE TABLE coordination_schema_metadata (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE coordination_workspace_runtime (
                 workspace_id TEXT PRIMARY KEY,
                 workspace_key TEXT NOT NULL UNIQUE
             );",
        )
        .await;
        insert_metadata(
            &v4,
            &[
                ("schema_identity", V4_IDENTITY),
                ("schema_contract_digest", "sha256:v4-fixture"),
            ],
        )
        .await;
        drop(v4);

        assert_store_rejection(&root, &database, "identity_mismatch", Some(V4_IDENTITY)).await;

        fs::write(family_sidecar(&database, "-wal"), b"stopped v4 wal").expect("stopped v4 WAL");
        fs::write(family_sidecar(&database, "-shm"), b"stopped v4 shm").expect("stopped v4 SHM");
        for path in [
            database.clone(),
            family_sidecar(&database, "-wal"),
            family_sidecar(&database, "-shm"),
        ] {
            fs::remove_file(path).expect("documented stopped-server family deletion");
        }
        assert!(tree_snapshot(&root.path).is_empty());

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("deleted v4 family recreates as exact v7");
        assert_eq!(
            super::classify(&database).await.state(),
            Some(super::DatabaseFamilyState::ExactV7)
        );
        drop(store);
    }

    #[test]
    fn configured_dashboard_fixture_is_loopback() {
        let address: SocketAddr = DEFAULT_DASHBOARD_ADDRESS
            .parse()
            .expect("dashboard fixture address");
        assert_eq!(address.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn sidecars_append_to_exact_filename() {
        let database = Path::new("/tmp/archive.data/coordination.db");
        assert_eq!(
            family_sidecar(database, "-wal"),
            Path::new("/tmp/archive.data/coordination.db-wal")
        );
        assert_eq!(
            family_sidecar(database, "-shm"),
            Path::new("/tmp/archive.data/coordination.db-shm")
        );
        let mut expected = OsString::from(database.as_os_str());
        expected.push("-wal");
        assert_eq!(family_sidecar(database, "-wal").as_os_str(), expected);
    }
}
