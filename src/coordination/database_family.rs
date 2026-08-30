use super::transaction_boundary::{StoreSql as _, begin_deferred_read};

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
        CANONICAL_SCHEMA_IDENTITY, CanonicalSchemaContract, SchemaContract, SchemaContractError,
    },
    store::{
        CoordinationStoreError, validate_core_ledger_read_only,
        validate_specialized_receipts_read_only,
    },
    workflow::active_workflow,
};

const INSPECT_RECOVERY: &str = "inspect_database_family";
const DELETE_RECOVERY: &str = "stop_and_delete_database_family";
const MAX_OBSERVED_SCHEMA_BYTES: usize = 256;

#[cfg(test)]
mod p14_identity_tests {
    #[test]
    fn database_family_identity_is_fresh_v12() {
        assert_eq!(super::CANONICAL_SCHEMA_IDENTITY, "pisct:coordination:v12");
    }
}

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
    ExactV12,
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
            Self::ExactV12 => "exact_v12",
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
                state: DatabaseFamilyState::FamilyAbsent | DatabaseFamilyState::ExactV12,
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
                message: "coordination database family is not the exact v12 schema",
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
    let mut connection = match database.connect() {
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
    if identity == CANONICAL_SCHEMA_IDENTITY {
        let contract = match CanonicalSchemaContract::compiled().await {
            Ok(contract) => contract,
            Err(_) => {
                return DatabaseFamilyClassification::observed(
                    DatabaseFamilyState::StructureMismatch,
                    identity,
                );
            }
        };
        let workflow_digest = match active_workflow()
            .map_err(|error| error.clone())
            .and_then(|workflow| workflow.contract_digest())
        {
            Ok(digest) => digest,
            Err(_) => {
                return DatabaseFamilyClassification::observed(
                    DatabaseFamilyState::StructureMismatch,
                    identity,
                );
            }
        };
        if objects.as_slice() != contract.objects()
            || schema_metadata(&connection).await.ok().as_ref()
                != Some(&contract.family_metadata(&workflow_digest))
        {
            return DatabaseFamilyClassification::observed(
                DatabaseFamilyState::StructureMismatch,
                identity,
            );
        }
    } else {
        return DatabaseFamilyClassification::observed(
            DatabaseFamilyState::IdentityMismatch,
            identity,
        );
    }

    let transaction = match begin_deferred_read(&mut connection).await {
        Ok(transaction) => transaction,
        Err(_) => {
            return DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnavailable);
        }
    };
    let validation = validate_readable_family_data(&transaction).await;
    match validation {
        Ok(()) => match transaction.commit().await {
            Ok(()) => DatabaseFamilyClassification::new(DatabaseFamilyState::ExactV12),
            Err(_) => DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnavailable),
        },
        Err(error) => {
            if transaction.rollback().await.is_err() {
                DatabaseFamilyClassification::new(DatabaseFamilyState::FamilyUnavailable)
            } else {
                DatabaseFamilyClassification::from_validation_error(error)
            }
        }
    }
}

async fn validate_readable_family_data(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    super::direct_reopen_storage::validate_read_only(connection).await?;
    validate_relational_ledger_read_only(connection).await?;
    validate_core_ledger_read_only(connection).await?;
    validate_specialized_receipts_read_only(connection).await?;
    super::lifecycle::validate_role_ledger_read_only(connection).await?;
    super::issue_storage::validate_issue_ledger_read_only(connection).await?;
    super::sequence_storage::validate_sequence_ledger_read_only(connection).await?;
    super::review_graph_storage::validate_read_only(connection).await?;
    super::closure_storage::validate_read_only(connection)
        .await
        .map_err(|error| CoordinationStoreError::CorruptLedger {
            sequence: 0,
            reason: error.to_string(),
        })?;
    Ok(())
}

pub(super) async fn validate_relational_ledger_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    super::lifecycle::sequence_materialization::validate_relational_materialization_ledger_read_only(
        connection,
    )
    .await?;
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
         LEFT JOIN coordination_sequence_events sequence_event
           ON sequence_event.event_id = cursor.last_event_id
          AND sequence_event.workspace_id = cursor.workspace_id
          AND json_extract(sequence_event.fact_json, '$.workspace_cursor') = cursor.cursor
         LEFT JOIN coordination_role_events materialization_event
           ON materialization_event.event_id = cursor.last_event_id
          AND materialization_event.workspace_id = cursor.workspace_id
          AND materialization_event.command_kind = 'cycle_materialized'
          AND json_extract(
                materialization_event.payload_json,
                '$.materialization.result.workspace_cursor'
              ) = cursor.cursor
         WHERE runtime.workspace_id IS NULL
            OR (event.event_id IS NULL AND sequence_event.event_id IS NULL
                AND materialization_event.event_id IS NULL)
            OR cursor.cursor <> (
                SELECT MAX(candidate_cursor)
                FROM (
                    SELECT allocation_cursor AS candidate_cursor
                    FROM coordination_events candidate
                    WHERE candidate.workspace_id = cursor.workspace_id
                      AND candidate.incarnation = cursor.incarnation
                    UNION ALL
                    SELECT json_extract(sequence.fact_json, '$.workspace_cursor')
                    FROM coordination_sequence_events sequence
                    WHERE sequence.workspace_id = cursor.workspace_id
                    UNION ALL
                    SELECT json_extract(
                               materialization.payload_json,
                               '$.materialization.result.workspace_cursor'
                           )
                    FROM coordination_role_events materialization
                    WHERE materialization.workspace_id = cursor.workspace_id
                      AND materialization.command_kind = 'cycle_materialized'
                )
            )
         LIMIT 1",
        "SELECT 1
         FROM coordination_events event
         WHERE event.allocation_cursor IS NOT NULL
           AND event.allocation_cursor <> (
               SELECT COUNT(*) + COALESCE((
                   SELECT SUM(json_array_length(sequence.fact_json, '$.allocated_paths'))
                   FROM coordination_sequence_events sequence
                   WHERE sequence.workspace_id = event.workspace_id
                     AND json_extract(sequence.fact_json, '$.workspace_cursor')
                         <= event.allocation_cursor
               ), 0) + COALESCE((
                   SELECT COUNT(*)
                   FROM coordination_role_events materialization
                   WHERE materialization.workspace_id = event.workspace_id
                     AND materialization.command_kind = 'cycle_materialized'
                     AND json_extract(
                           materialization.payload_json,
                           '$.materialization.result.workspace_cursor'
                         ) <= event.allocation_cursor
               ), 0)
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
         LEFT JOIN coordination_sequence_events sequence_event
           ON sequence_event.event_id = history.event_id
          AND sequence_event.workspace_id = history.workspace_id
          AND sequence_event.kind = 'edited'
          AND EXISTS (
              SELECT 1 FROM json_each(sequence_event.fact_json, '$.allocated_paths') allocated
              WHERE allocated.value = history.canonical_path
         )
         WHERE (event.event_id IS NULL AND sequence_event.event_id IS NULL)
            OR (event.event_id IS NOT NULL AND entity.entity_id IS NULL)
            OR (
                sequence_event.event_id IS NOT NULL
                AND entity.entity_id IS NOT NULL
                AND NOT EXISTS (
                    SELECT 1
                    FROM coordination_role_events materialization
                    WHERE materialization.workspace_id = history.workspace_id
                      AND materialization.command_kind = 'cycle_materialized'
                      AND materialization.subject_path = history.canonical_path
                      AND json_extract(
                            materialization.payload_json,
                            '$.materialization.target.incarnation'
                          ) = history.incarnation
                      AND json_extract(
                            materialization.payload_json,
                            '$.materialization.entity_id'
                          ) = history.entity_id
                )
            )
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
         FROM coordination_document_sections section
         LEFT JOIN coordination_document_projection document
           ON document.document_id = section.document_id
          AND document.workspace_id = section.workspace_id
         LEFT JOIN coordination_entity_projection entity
           ON entity.entity_id = document.entity_id
          AND entity.workspace_id = section.workspace_id
         WHERE document.document_id IS NULL OR entity.entity_id IS NULL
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
         FROM coordination_revision_sections section
         LEFT JOIN coordination_document_revisions revision
           ON revision.revision_id = section.revision_id
         LEFT JOIN coordination_document_sections mutable_section
           ON mutable_section.workspace_id = revision.workspace_id
          AND mutable_section.document_id = revision.document_id
          AND mutable_section.section_id = section.section_id
         WHERE revision.revision_id IS NULL OR mutable_section.section_id IS NULL
         LIMIT 1",
        "SELECT 1
         FROM coordination_snapshot_revisions selection
         LEFT JOIN coordination_planning_snapshots snapshot
           ON snapshot.snapshot_id = selection.snapshot_id
         LEFT JOIN coordination_document_revisions revision
           ON revision.revision_id = selection.revision_id
          AND revision.workspace_id = snapshot.workspace_id
          AND revision.entity_path = selection.entity_path
         LEFT JOIN coordination_document_projection document
           ON document.document_id = revision.document_id
          AND document.workspace_id = snapshot.workspace_id
         LEFT JOIN coordination_entity_projection entity
           ON entity.entity_id = document.entity_id
          AND entity.workspace_id = snapshot.workspace_id
          AND entity.canonical_path = selection.entity_path
         WHERE snapshot.snapshot_id IS NULL
            OR revision.revision_id IS NULL
            OR document.document_id IS NULL
            OR entity.entity_id IS NULL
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
        collections::{BTreeMap, BTreeSet},
        ffi::OsString,
        fs,
        net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
        path::{Path, PathBuf},
        process::{Command, Stdio},
    };

    use serde_json::{Value as JsonValue, json};
    use turso::{Builder, Connection, Value};
    use uuid::Uuid;

    use super::super::issue_tests::{bulk_create, bulk_update};
    use super::super::{
        bootstrap::NormalizedBootstrapImport,
        bootstrap_tests::{
            canonical_project_intent, canonical_projects, child_entry, project_entry, strict_packet,
        },
        command_boundary::{CoordinationCommandBoundary, PublishDocumentRevision},
        direct_reopen_tests::accepted_sequence_fixture_from_structured_observed,
        document::{
            DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument, SectionContent,
            SectionPlacement,
        },
        domain::{
            AssignmentId, Body, CanonicalRepositoryRoot, CommandId, EntityId,
            FrozenWorkspaceAuthority, GitOperationId, NormalizedCommand, PlanningSnapshotId,
            SectionId, SectionKind, Title, WorkspaceAllocationCursor, WorkspaceDisplayLabel,
            WorkspaceId, WorkspaceProvenanceKey,
        },
        git_publication::{PublicationTarget, RemoteName},
        lifecycle::sequence_materialization::AuthoredCycleMaterialization,
        path::HierarchyPath,
        role::{
            CoordinatorCreateReference, SequenceEditInput,
            control_contract::{CycleMaterializedReceipt, PredecessorPublicationInput},
        },
        runtime::{CoordinationRuntimeConfig, DEFAULT_DASHBOARD_ADDRESS},
        schema::{CANONICAL_SCHEMA_IDENTITY, SchemaContract, SchemaObject},
        sequence::AuthoredSequenceEdits,
        shared_runtime,
        store::{CoordinationStore, CoordinationStoreError},
        workflow::active_workflow,
    };

    const V4_IDENTITY: &str = "pisct:coordination:v4";
    const BACKEND_ERROR: &str = "backend_error";
    const SCHEMA_MISMATCH: &str = "schema_mismatch";
    const INSPECT_RECOVERY: &str = "inspect_database_family";
    const DELETE_RECOVERY: &str = "stop_and_delete_database_family";
    const TEST_MAX_OBSERVED_SCHEMA_BYTES: usize = 256;
    const EXACT_PRE_V12_SCHEMA_DIGEST: &str =
        "sha256:79842b1989042b5137c1512f40b0398c6f14856c9216a51126306ea42058bad6";
    const EXACT_PRE_V12_SECTION_SCHEMA: &str = r"
CREATE TABLE coordination_document_sections (
    section_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    parent_section_id TEXT,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    heading TEXT NOT NULL,
    body TEXT NOT NULL,
    section_kind TEXT NOT NULL CHECK (section_kind IN (
        'purpose', 'objective', 'scope', 'constraint', 'acceptance',
        'evidence', 'dependency', 'return_contract', 'narrative'
    )),
    archived INTEGER NOT NULL CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (document_id, parent_section_id, ordinal)
);
CREATE TRIGGER coordination_section_parent_document
BEFORE INSERT ON coordination_document_sections
WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM coordination_document_sections parent
    WHERE parent.section_id = NEW.parent_section_id
      AND parent.document_id = NEW.document_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination section parent must belong to the same document');
END;
CREATE TRIGGER coordination_section_parent_document_update
BEFORE UPDATE OF document_id, parent_section_id ON coordination_document_sections
WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM coordination_document_sections parent
    WHERE parent.section_id = NEW.parent_section_id
      AND parent.document_id = NEW.document_id
)
BEGIN
    SELECT RAISE(ABORT, 'coordination section parent must belong to the same document');
END;
";

    #[derive(Debug)]
    struct TestRoot {
        path: PathBuf,
    }

    impl TestRoot {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("pisct-{label}-{}", Uuid::now_v7()));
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
                "message": "coordination database family is not the exact v12 schema",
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
                .contains(&format!("coordination event {sequence} is corrupt")),
            "unexpected corrupt-ledger sequence: {diagnostic}"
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
            .env("PISCT_COORDINATION_DB", &database)
            .env("PISCT_DASHBOARD_ADDR", cli_address.to_string())
            .stdin(Stdio::null())
            .output()
            .expect("rejected oversized-identity server process");
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty(), "rejection emitted an MCP frame");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 startup diagnostic");
        let diagnostic = stderr
            .strip_prefix("pisct: ")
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
            .env("PISCT_COORDINATION_DB", database)
            .env(
                "PISCT_DASHBOARD_ADDR",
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
            .strip_prefix("pisct: ")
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
            .env("PISCT_COORDINATION_DB", database)
            .env("PISCT_DASHBOARD_ADDR", cli_address.to_string())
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
            .strip_prefix("pisct: ")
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
        profile.join(format!("pisct-mcp{}", std::env::consts::EXE_SUFFIX))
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

    async fn rewrite_current_family_as_exact_prior(path: &Path, identity: &str) {
        let database = Builder::new_local(path.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("exact prior-family fixture database");
        let connection = database
            .connect()
            .expect("exact prior-family fixture connection");
        connection
            .sql_execute_batch(
                "DROP TRIGGER coordination_section_parent_document;
                 DROP TRIGGER coordination_section_parent_document_update;
                 DROP TABLE coordination_document_sections;",
            )
            .await
            .expect("remove v12 mutable-section schema");
        connection
            .sql_execute_batch(EXACT_PRE_V12_SECTION_SCHEMA)
            .await
            .expect("install exact prior mutable-section schema");

        let observed = SchemaContract::from_sorted_objects(schema_objects(&connection).await)
            .expect("exact prior-family schema digest");
        assert_eq!(
            observed.digest(),
            EXACT_PRE_V12_SCHEMA_DIGEST,
            "reconstructed prior family must have the exact pre-v12 catalog"
        );
        connection
            .sql_execute(
                "UPDATE coordination_schema_metadata SET value = ? WHERE key = ?",
                vec![
                    Value::Text(EXACT_PRE_V12_SCHEMA_DIGEST.to_owned()),
                    Value::Text("schema_contract_digest".to_owned()),
                ],
            )
            .await
            .expect("set exact prior-family schema digest");
        connection
            .sql_execute(
                "UPDATE coordination_schema_metadata SET value = ? WHERE key = ?",
                vec![
                    Value::Text(identity.to_owned()),
                    Value::Text("schema_identity".to_owned()),
                ],
            )
            .await
            .expect("set exact prior-family schema identity");
        drop(connection);
        drop(database);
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

    async fn create_hierarchy_ledger(path: &Path) -> CoordinationStore {
        let store = CoordinationStore::open_isolated(path)
            .await
            .expect("file-backed exact-v12 store");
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

    async fn create_multi_workspace_planning_lineage_ledger(
        path: &Path,
    ) -> (CoordinationStore, WorkspaceId, WorkspaceId) {
        let store = CoordinationStore::open_isolated(path)
            .await
            .expect("file-backed planning-lineage store");
        let first =
            import_planning_lineage_workspace(&store, "/workspace/planning-lineage-first").await;
        let second =
            import_planning_lineage_workspace(&store, "/workspace/planning-lineage-second").await;
        (store, first, second)
    }

    async fn import_planning_lineage_workspace(
        store: &CoordinationStore,
        repository: &str,
    ) -> WorkspaceId {
        store
            .import_test_packet(
                strict_packet(
                    "P01",
                    vec![
                        project_entry("P01"),
                        child_entry("P01/I01", "Planning lineage initiative"),
                    ],
                    Vec::new(),
                ),
                CanonicalRepositoryRoot::normalize(repository)
                    .expect("canonical planning-lineage repository"),
            )
            .await
            .expect("planning-lineage import")
    }

    async fn update_immutable_lineage(
        store: &CoordinationStore,
        trigger_name: &str,
        update: &str,
        values: Vec<Value>,
    ) {
        let connection = store.database.connect().expect("corruption connection");
        let mut rows = connection
            .sql_query(
                "SELECT sql FROM sqlite_schema
                 WHERE type = 'trigger' AND name = ? LIMIT 1",
                vec![Value::Text(trigger_name.to_owned())],
            )
            .await
            .expect("immutable trigger query");
        let trigger_sql = rows
            .next()
            .await
            .expect("immutable trigger row")
            .expect("immutable trigger")
            .get::<String>(0)
            .expect("immutable trigger SQL");
        drop(rows);
        connection
            .sql_execute_batch(&format!("DROP TRIGGER {trigger_name}"))
            .await
            .expect("drop immutable trigger");
        connection
            .sql_execute(update, values)
            .await
            .expect("apply cross-lineage corruption");
        connection
            .sql_execute_batch(&trigger_sql)
            .await
            .expect("restore immutable trigger");
    }

    async fn corrupt_planning_lineage(
        store: &CoordinationStore,
        first: &WorkspaceId,
        second: &WorkspaceId,
        corruption: &str,
    ) {
        match corruption {
            "mutable_section_document" => {
                let connection = store.database.connect().expect("corruption connection");
                connection
                    .sql_execute(
                        "UPDATE coordination_document_sections
                         SET document_id = (
                             SELECT document.document_id
                             FROM coordination_document_projection document
                             JOIN coordination_entity_projection entity
                               ON entity.entity_id = document.entity_id
                              AND entity.workspace_id = document.workspace_id
                             WHERE document.workspace_id = ?
                               AND entity.canonical_path = 'P01/I01'
                         )
                         WHERE rowid = (
                             SELECT section.rowid
                             FROM coordination_document_sections section
                             JOIN coordination_document_projection document
                               ON document.document_id = section.document_id
                              AND document.workspace_id = section.workspace_id
                             JOIN coordination_entity_projection entity
                               ON entity.entity_id = document.entity_id
                              AND entity.workspace_id = document.workspace_id
                             WHERE section.workspace_id = ?
                               AND entity.canonical_path = 'P01'
                               AND section.parent_section_id IS NULL
                             ORDER BY section.ordinal, section.section_id
                             LIMIT 1
                         )",
                        vec![
                            Value::Text(second.to_string()),
                            Value::Text(first.to_string()),
                        ],
                    )
                    .await
                    .expect("rebind mutable section document");
            }
            "revision_section_document" => {
                update_immutable_lineage(
                    store,
                    "coordination_revision_sections_no_update",
                    "UPDATE coordination_revision_sections
                     SET section_id = (
                         SELECT section.section_id
                         FROM coordination_document_sections section
                         JOIN coordination_document_projection document
                           ON document.document_id = section.document_id
                          AND document.workspace_id = section.workspace_id
                         JOIN coordination_entity_projection entity
                           ON entity.entity_id = document.entity_id
                          AND entity.workspace_id = document.workspace_id
                         WHERE section.workspace_id = ?
                           AND entity.canonical_path = 'P01/I01'
                         ORDER BY section.ordinal, section.section_id
                         LIMIT 1
                     )
                     WHERE rowid = (
                         SELECT section.rowid
                         FROM coordination_revision_sections section
                         JOIN coordination_document_revisions revision
                           ON revision.revision_id = section.revision_id
                         WHERE revision.workspace_id = ?
                           AND revision.entity_path = 'P01'
                         ORDER BY section.ordinal, section.section_id
                         LIMIT 1
                     )",
                    vec![
                        Value::Text(first.to_string()),
                        Value::Text(first.to_string()),
                    ],
                )
                .await;
            }
            "snapshot_selection_workspace" => {
                update_immutable_lineage(
                    store,
                    "coordination_snapshot_revisions_no_update",
                    "UPDATE coordination_snapshot_revisions
                     SET revision_id = (
                         SELECT revision_id
                         FROM coordination_document_revisions
                         WHERE workspace_id = ? AND entity_path = 'P01'
                     )
                     WHERE rowid = (
                         SELECT selection.rowid
                         FROM coordination_snapshot_revisions selection
                         JOIN coordination_planning_snapshots snapshot
                           ON snapshot.snapshot_id = selection.snapshot_id
                         WHERE snapshot.workspace_id = ?
                           AND selection.entity_path = 'P01'
                         LIMIT 1
                     )",
                    vec![
                        Value::Text(second.to_string()),
                        Value::Text(first.to_string()),
                    ],
                )
                .await;
            }
            other => panic!("unknown planning-lineage corruption {other}"),
        }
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

    async fn create_sequence_receipt_ledger(path: &Path) -> CoordinationStore {
        let store = CoordinationStore::open_isolated(path)
            .await
            .expect("file-backed exact-v12 store");
        let sequence = HierarchyPath::parse("P01/I01/S01").expect("sequence path");
        let workspace = store
            .import_test_packet(
                strict_packet(
                    "P01",
                    vec![
                        project_entry("P01"),
                        child_entry("P01/I01", "Receipt integrity initiative"),
                        child_entry("P01/I01/S01", "Receipt integrity sequence"),
                    ],
                    Vec::new(),
                ),
                CanonicalRepositoryRoot::normalize("/workspace/sequence-receipt")
                    .expect("canonical import repository"),
            )
            .await
            .expect("imported sequence hierarchy");
        let cursor = store
            .workspace_cursor(&workspace)
            .await
            .expect("workspace allocation cursor");
        let specification_section_id = first_active_section_id(&store, &workspace, "P01").await;
        let edits = AuthoredSequenceEdits::new(vec![
            serde_json::from_value::<SequenceEditInput>(json!({
                "operation": "declare_cycle",
                "title": "Receipt integrity cycle",
                "outcome": "Canonical receipt",
                "repository": "pisct",
                "specification_sections": [{"path":"P01","section_id":specification_section_id}],
                "entry_conditions": ["Reviewed plan"],
                "exit_evidence": ["Focused tests"],
                "handoff": "Candidate"
            }))
            .expect("sequence declaration"),
        ])
        .expect("authored sequence edit")
        .normalize(&sequence)
        .expect("normalized sequence edit");
        store
            .edit_sequence(
                &workspace,
                &sequence,
                0,
                Some(cursor),
                edits,
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("persisted sequence edit");
        store
    }

    async fn first_active_section_id(
        store: &CoordinationStore,
        workspace: &super::super::domain::WorkspaceId,
        path: &str,
    ) -> String {
        let connection = store
            .database
            .connect()
            .expect("section identity connection");
        let mut rows = connection
            .sql_query(
                "SELECT section.section_id
                 FROM coordination_document_sections section
                 JOIN coordination_document_projection document
                   ON document.document_id = section.document_id
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE entity.workspace_id = ? AND entity.canonical_path = ?
                   AND section.archived = 0
                 ORDER BY section.ordinal, section.section_id LIMIT 1",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(path.to_owned()),
                ],
            )
            .await
            .expect("section identity query");
        rows.next()
            .await
            .expect("section identity row")
            .expect("active specification section")
            .get::<String>(0)
            .expect("section identity value")
    }

    async fn materialization_command(
        store: &CoordinationStore,
        workspace: &super::super::domain::WorkspaceId,
        sequence: &HierarchyPath,
        actor: &super::super::domain::FrozenWorkspaceAuthority,
    ) -> AuthoredCycleMaterialization {
        let cursor =
            WorkspaceAllocationCursor::new(store.workspace_cursor(workspace).await.unwrap())
                .unwrap();
        let available = store
            .sequence_availability(workspace, sequence)
            .await
            .unwrap()
            .into_iter()
            .next()
            .expect("one ready reviewed cycle");
        AuthoredCycleMaterialization {
            actor_workspace: actor.provenance_key.clone(),
            path: HierarchyPath::parse(&available.declaration.path).unwrap(),
            expected_workspace_cursor: cursor,
            authorization: CoordinatorCreateReference {
                session_id: uuid::Uuid::now_v7().to_string(),
                project_path: available.sequence_path.clone(),
                generation: available.sequence_generation,
                context_digest: available.sequence_digest.clone(),
            },
            sequence_path: sequence.clone(),
            sequence_generation: available.sequence_generation,
            sequence_digest: available.sequence_digest,
            predecessor_publications: available
                .predecessor_publications
                .into_iter()
                .map(|receipt| PredecessorPublicationInput {
                    cycle_path: receipt.cycle_path,
                    cycle_generation: receipt.cycle_generation,
                    publication_receipt_id: receipt.publication_receipt_id,
                    remote: receipt.remote,
                    remote_main_commit: receipt.remote_main_commit,
                })
                .collect(),
            availability_digest: available.availability_digest,
        }
    }

    async fn create_materialized_dependency_ledger(
        path: &Path,
    ) -> (
        CoordinationStore,
        super::super::domain::WorkspaceId,
        AuthoredCycleMaterialization,
        super::super::domain::FrozenWorkspaceAuthority,
    ) {
        let store = CoordinationStore::open_isolated(path)
            .await
            .expect("file-backed materialization store");
        let sequence = HierarchyPath::parse("P01/I01/S01").unwrap();
        let repository =
            CanonicalRepositoryRoot::normalize("/workspace/materialization-reopen").unwrap();
        let provenance = WorkspaceProvenanceKey::for_repository(&repository);
        let workspace = store
            .import_test_packet(
                strict_packet(
                    "P01",
                    vec![
                        project_entry("P01"),
                        child_entry("P01/I01", "Materialization initiative"),
                        child_entry("P01/I01/S01", "Materialization sequence"),
                    ],
                    Vec::new(),
                ),
                repository,
            )
            .await
            .unwrap();
        let cursor = store.workspace_cursor(&workspace).await.unwrap();
        let specification_section_id = first_active_section_id(&store, &workspace, "P01").await;
        let operations = vec![
            serde_json::from_value::<SequenceEditInput>(json!({
                "operation": "declare_cycle",
                "title": "Predecessor",
                "outcome": "Published predecessor",
                "repository": "pisct",
                "specification_sections": [{"path":"P01","section_id":specification_section_id}],
                "entry_conditions": ["Reviewed sequence"],
                "exit_evidence": ["Published candidate"],
                "handoff": "Dependent"
            }))
            .unwrap(),
            serde_json::from_value::<SequenceEditInput>(json!({
                "operation": "declare_cycle",
                "title": "Dependent",
                "outcome": "Dependent cycle",
                "repository": "pisct",
                "specification_sections": [{"path":"P01","section_id":specification_section_id}],
                "entry_conditions": ["Published predecessor"],
                "exit_evidence": ["Materialized candidate"],
                "handoff": "Complete"
            }))
            .unwrap(),
            serde_json::from_value::<SequenceEditInput>(json!({
                "operation": "add_predecessor",
                "cycle_path": "P01/I01/S01/C02",
                "depends_on": "P01/I01/S01/C01"
            }))
            .unwrap(),
        ];
        let edits = AuthoredSequenceEdits::new(operations)
            .unwrap()
            .normalize(&sequence)
            .unwrap();
        store
            .edit_sequence(
                &workspace,
                &sequence,
                0,
                Some(cursor),
                edits,
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .unwrap();
        CoordinationCommandBoundary::new(store.clone())
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new(sequence.to_string(), 1),
            )
            .await
            .unwrap();
        let connection = store.database.connect().unwrap();
        connection
            .sql_execute(
                "UPDATE coordination_sequence_candidate_projection
                 SET review_status = 'accepted'
                 WHERE workspace_id = ? AND sequence_path = ?",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(sequence.to_string()),
                ],
            )
            .await
            .unwrap();
        drop(connection);
        let actor = store
            .workspace_for_provenance(&provenance)
            .await
            .unwrap()
            .unwrap()
            .frozen_authority();
        let predecessor = materialization_command(&store, &workspace, &sequence, &actor).await;
        store
            .materialize_cycle(predecessor, actor.clone(), actor.clone())
            .await
            .unwrap();

        CoordinationCommandBoundary::new(store.clone())
            .publish_revision_in_workspace(
                &workspace,
                PublishDocumentRevision::new("P01/I01/S01/C01".into(), 0),
            )
            .await
            .unwrap();
        let connection = store.database.connect().unwrap();
        let mut revision_rows = connection
            .sql_query(
                "SELECT revision_id FROM coordination_document_revisions
                 WHERE workspace_id = ? AND entity_path = 'P01/I01/S01/C01'
                 ORDER BY revision_number DESC LIMIT 1",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        let revision_id = revision_rows
            .next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap();
        let operation_id = GitOperationId::generate().to_string();
        let snapshot_id = PlanningSnapshotId::generate().to_string();
        let snapshot_digest = super::super::sha256::digest_hex(b"materialization-snapshot");
        let prepared_digest = super::super::sha256::digest_hex(b"materialization-prepared");
        let attestation_digest = super::super::sha256::digest_hex(b"materialization-attestation");
        let target_json = serde_json::to_string(
            &PublicationTarget::push(RemoteName::new("origin").unwrap(), "refs/heads/main")
                .unwrap(),
        )
        .unwrap();
        connection
            .sql_execute(
                "INSERT INTO coordination_planning_snapshots (
                    snapshot_id, workspace_id, scope_path, content_digest, published_sequence
                 ) VALUES (?, ?, 'P01', ?, 1)",
                vec![
                    Value::Text(snapshot_id.clone()),
                    Value::Text(workspace.to_string()),
                    Value::Text(snapshot_digest.clone()),
                ],
            )
            .await
            .unwrap();
        connection
            .sql_execute(
                "INSERT INTO coordination_snapshot_revisions (
                    snapshot_id, revision_id, entity_path
                 ) VALUES (?, ?, 'P01/I01/S01/C01')",
                vec![Value::Text(snapshot_id), Value::Text(revision_id)],
            )
            .await
            .unwrap();
        connection
            .sql_execute(
                "INSERT INTO coordination_git_operations (
                    operation_id, workspace_id, assignment_id, project_path,
                    operation_kind, state, prepared_digest, expected_head,
                    resulting_commit, worktree_root, git_directory, head_reference,
                    snapshot_digest, project_folder, target_json, external_before, failure
                 ) VALUES (?, ?, ?, 'P01', 'publication', 'recorded', ?, ?, ?,
                           '/repo', '/repo/.git', 'refs/heads/main', ?, NULL, ?, NULL, NULL)",
                vec![
                    Value::Text(operation_id.clone()),
                    Value::Text(workspace.to_string()),
                    Value::Text(AssignmentId::generate().to_string()),
                    Value::Text(prepared_digest.clone()),
                    Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                    Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                    Value::Text(snapshot_digest.clone()),
                    Value::Text(target_json.clone()),
                ],
            )
            .await
            .unwrap();
        connection
            .sql_execute(
                "INSERT INTO coordination_publication_attestations (
                    attestation_digest, operation_id, project_path, publication_kind,
                    target_json, snapshot_digest, expected_head,
                    prepared_operation_digest, state
                 ) VALUES (?, ?, 'P01', 'push', ?, ?, ?, ?, 'consumed')",
                vec![
                    Value::Text(attestation_digest),
                    Value::Text(operation_id.clone()),
                    Value::Text(target_json),
                    Value::Text(snapshot_digest),
                    Value::Text("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                    Value::Text(prepared_digest),
                ],
            )
            .await
            .unwrap();
        super::super::git_journal::append_checkpoint(
            &connection,
            &operation_id,
            &workspace,
            &HierarchyPath::parse("P01/I01/S01/C01").unwrap(),
            "publication_recorded",
        )
        .await
        .unwrap();
        drop(connection);

        let dependent = materialization_command(&store, &workspace, &sequence, &actor).await;
        assert_eq!(dependent.path.to_string(), "P01/I01/S01/C02");
        store
            .materialize_cycle(dependent.clone(), actor.clone(), actor.clone())
            .await
            .unwrap();
        (store, workspace, dependent, actor)
    }

    async fn immutable_materialization(
        store: &CoordinationStore,
        workspace: &WorkspaceId,
    ) -> (
        AuthoredCycleMaterialization,
        FrozenWorkspaceAuthority,
        FrozenWorkspaceAuthority,
        CycleMaterializedReceipt,
    ) {
        let connection = store
            .database
            .connect()
            .expect("immutable materialization connection");
        let mut rows = connection
            .sql_query(
                "SELECT command_json, payload_json
                 FROM coordination_role_events
                 WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
                 ORDER BY sequence LIMIT 2",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .expect("immutable materialization query");
        let row = rows
            .next()
            .await
            .expect("immutable materialization row read")
            .expect("immutable materialization event");
        let command = serde_json::from_str::<AuthoredCycleMaterialization>(
            &row.get::<String>(0)
                .expect("immutable materialization command"),
        )
        .expect("canonical immutable materialization command");
        let payload = serde_json::from_str::<JsonValue>(
            &row.get::<String>(1)
                .expect("immutable materialization payload"),
        )
        .expect("canonical immutable materialization payload");
        assert!(
            rows.next()
                .await
                .expect("immutable materialization uniqueness")
                .is_none()
        );
        let event = &payload["materialization"];
        (
            command,
            serde_json::from_value(event["actor"].clone())
                .expect("immutable materialization actor"),
            serde_json::from_value(event["target"].clone())
                .expect("immutable materialization target"),
            serde_json::from_value(event["result"].clone())
                .expect("immutable materialization receipt"),
        )
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct MaterializationPrefixProjection {
        planning: Vec<u8>,
        role: Vec<u8>,
        sequence: Vec<u8>,
        complete_database: Vec<u8>,
    }

    async fn materialization_prefix_projection(
        store: &CoordinationStore,
    ) -> MaterializationPrefixProjection {
        let connection = store.database.connect().expect("prefix connection");
        MaterializationPrefixProjection {
            planning: store
                .planning_state_bytes()
                .await
                .expect("prefix planning projection"),
            role: store
                .role_projection_bytes()
                .await
                .expect("prefix role projection"),
            sequence: super::super::sequence_storage::projection_snapshot_bytes(&connection)
                .await
                .expect("prefix sequence projection"),
            complete_database: Box::pin(database_census(store)).await,
        }
    }

    fn copy_database_family_snapshot(source: &Path, target: &Path) {
        for suffix in ["", "-wal"] {
            let source_file = family_sidecar(source, suffix);
            if source_file.exists() {
                fs::copy(&source_file, family_sidecar(target, suffix))
                    .expect("database-family scratch snapshot");
            }
        }
    }

    async fn assert_closed_materialization_prefix_replays_exactly(
        authoritative_root: &TestRoot,
        database: &Path,
        label: &str,
        expected: &MaterializationPrefixProjection,
    ) {
        let authoritative_before = tree_snapshot(&authoritative_root.path);
        let scratch = TestRoot::new(&format!("p14-d15-prefix-{label}"));
        let scratch_database = scratch.database();
        copy_database_family_snapshot(database, &scratch_database);

        let scratch_store = CoordinationStore::open_isolated(&scratch_database)
            .await
            .expect("accepted prefix reopens from its scratch copy");
        assert_eq!(
            materialization_prefix_projection(&scratch_store).await,
            *expected,
            "{label} prefix changed during fresh-store admission"
        );
        scratch_store
            .rebuild_projections()
            .await
            .expect("accepted prefix rebuilds from immutable authority");
        assert_eq!(
            materialization_prefix_projection(&scratch_store).await,
            *expected,
            "{label} prefix changed during replay"
        );
        drop(scratch_store);
        assert_eq!(
            tree_snapshot(&authoritative_root.path),
            authoritative_before,
            "{label} scratch replay mutated authoritative evidence"
        );
    }

    async fn assert_captured_materialization_prefixes_replay_exactly(
        accepted_prefixes: &[(&'static str, TestRoot)],
    ) {
        for (label, snapshot) in accepted_prefixes {
            let snapshot_database = snapshot.database();
            let snapshot_store = CoordinationStore::open_isolated(&snapshot_database)
                .await
                .unwrap_or_else(|error| {
                    panic!("{label} accepted prefix failed admission: {error}")
                });
            let expected = Box::pin(materialization_prefix_projection(&snapshot_store)).await;
            drop(snapshot_store);
            Box::pin(assert_closed_materialization_prefix_replays_exactly(
                snapshot,
                &snapshot_database,
                label,
                &expected,
            ))
            .await;
        }
    }

    fn capture_materialization_prefix(
        database: &Path,
        accepted_prefixes: &mut Vec<(&'static str, TestRoot)>,
        label: &'static str,
    ) {
        let snapshot = TestRoot::new(&format!("p14-d15-accepted-prefix-{label}"));
        copy_database_family_snapshot(database, &snapshot.database());
        accepted_prefixes.push((label, snapshot));
    }

    async fn sequence_receipt_event_sequence(store: &CoordinationStore) -> u64 {
        let connection = store.database.connect().expect("receipt read connection");
        let mut rows = connection
            .sql_query(
                "SELECT sequence FROM coordination_sequence_events LIMIT 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("sequence event query");
        u64::try_from(
            rows.next()
                .await
                .expect("sequence event row")
                .expect("sequence event")
                .get::<i64>(0)
                .expect("sequence event number"),
        )
        .expect("nonnegative sequence event number")
    }

    #[tokio::test]
    async fn sequence_allocations_before_later_core_allocation_reopen_as_exact_v12() {
        let root = TestRoot::new("p09-c05-t07-materialization-reopen");
        let database = root.database();
        let (store, workspace, dependent, actor) =
            create_materialized_dependency_ledger(&database).await;
        let later = store
            .create(canonical_project_intent(
                "/workspace/materialization-reopen",
                "Later project",
                5,
            ))
            .await
            .expect("later core allocation follows sequence allocations");
        assert_eq!(later.path, "P02");
        assert_eq!(later.workspace_cursor, 6);
        drop(store);

        let reopened = CoordinationStore::open_isolated(&database)
            .await
            .expect("materialized predecessor and dependent reopen as exact v12");
        let connection = reopened.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                vec![Value::Text(workspace.to_string())],
            )
            .await
            .unwrap();
        assert_eq!(
            rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
            6
        );
        drop(rows);
        drop(connection);
        let retry = reopened
            .materialize_cycle(dependent, actor.clone(), actor)
            .await
            .expect("exact dependent retry survives reopen");
        assert_eq!(retry.workspace_cursor, 5);
        drop(reopened);
    }

    #[tokio::test]
    async fn materialization_successor_document_restarts_replays_and_retries_exactly() {
        Box::pin(assert_materialization_successor_prefixes_replay_exactly()).await;
    }

    async fn assert_materialization_successor_prefixes_replay_exactly() {
        let root = TestRoot::new("p14-d15-materialization-successor-restart");
        let database = root.database();
        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("file-backed materialization successor store");
        let mut accepted_prefixes = Vec::new();
        let (store, workspace, _project, repository, _actor_key) = {
            let mut capture_prefix = |label| {
                capture_materialization_prefix(&database, &mut accepted_prefixes, label);
            };
            Box::pin(accepted_sequence_fixture_from_structured_observed(
                store,
                true,
                &mut capture_prefix,
            ))
            .await
        };
        let (command, actor, target, original_receipt) =
            immutable_materialization(&store, &workspace).await;
        let materialized_prefix = materialization_prefix_projection(&store).await;
        drop(store);
        assert_closed_materialization_prefix_replays_exactly(
            &root,
            &database,
            "materialized",
            &materialized_prefix,
        )
        .await;

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("materialized prefix reopens for accepted document edits");
        assert_eq!(
            materialization_prefix_projection(&store).await,
            materialized_prefix
        );
        let container = SectionId::generate();
        let detail = SectionId::generate();
        let first_edit = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
            CommandId::generate(),
            workspace.clone(),
            store
                .core_workspace_cursor(&workspace)
                .await
                .expect("first edit workspace sequence"),
            command.path.clone(),
            DocumentEditBatch::new(
                0,
                vec![
                    DocumentEditOperation::Insert {
                        section_id: container.clone(),
                        placement: SectionPlacement::root(1).expect("container placement"),
                        content: SectionContent::new(
                            Title::normalize("Container title").expect("container title"),
                            Body::normalize("Container body").expect("container body"),
                            SectionKind::Narrative,
                        ),
                    },
                    DocumentEditOperation::Insert {
                        section_id: detail.clone(),
                        placement: SectionPlacement::root(2).expect("detail placement"),
                        content: SectionContent::new(
                            Title::normalize("Initial detail title").expect("detail title"),
                            Body::normalize("Initial detail body").expect("detail body"),
                            SectionKind::Evidence,
                        ),
                    },
                ],
            )
            .expect("first accepted document edit"),
        ));
        store
            .execute(&first_edit)
            .await
            .expect("accepted materialized document insert");
        capture_materialization_prefix(&database, &mut accepted_prefixes, "first-document-edit");
        let first_edit_prefix = materialization_prefix_projection(&store).await;
        drop(store);
        assert_closed_materialization_prefix_replays_exactly(
            &root,
            &database,
            "first-document-edit",
            &first_edit_prefix,
        )
        .await;

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("first document-edit prefix reopens");
        assert_eq!(
            materialization_prefix_projection(&store).await,
            first_edit_prefix
        );
        let second_edit = NormalizedCommand::EditDocument(NormalizedEditDocument::new(
            CommandId::generate(),
            workspace.clone(),
            store
                .core_workspace_cursor(&workspace)
                .await
                .expect("second edit workspace sequence"),
            command.path.clone(),
            DocumentEditBatch::new(
                1,
                vec![
                    DocumentEditOperation::Replace {
                        section_id: detail.clone(),
                        content: SectionContent::new(
                            Title::normalize("Accepted detail title").expect("accepted title"),
                            Body::normalize("Accepted detail body").expect("accepted body"),
                            SectionKind::Evidence,
                        ),
                    },
                    DocumentEditOperation::Move {
                        section_id: detail.clone(),
                        placement: SectionPlacement::child(container.clone(), 1)
                            .expect("accepted nested placement"),
                    },
                ],
            )
            .expect("second accepted document edit"),
        ));
        store
            .execute(&second_edit)
            .await
            .expect("accepted materialized document replacement and move");
        capture_materialization_prefix(&database, &mut accepted_prefixes, "second-document-edit");

        let document = store
            .read_document(&workspace, &command.path, 0, 8, 4096)
            .await
            .expect("exact current materialized document");
        assert_eq!(document.title().as_str(), "Materialized reviewed cycle");
        assert_eq!(document.generation(), Some(2));
        assert_eq!(document.total_sections(), 2);
        assert_eq!(document.sections()[0].section_id(), &container);
        assert_eq!(document.sections()[0].heading().as_str(), "Container title");
        assert_eq!(document.sections()[0].body().as_str(), "Container body");
        assert_eq!(document.sections()[1].section_id(), &detail);
        assert_eq!(document.sections()[1].parent_section_id(), Some(&container));
        assert_eq!(
            document.sections()[1].heading().as_str(),
            "Accepted detail title"
        );
        assert_eq!(
            document.sections()[1].body().as_str(),
            "Accepted detail body"
        );
        let connection = store.database.connect().expect("last-sequence connection");
        let mut rows = connection
            .sql_query(
                "SELECT document.last_sequence,
                        (SELECT MAX(sequence) FROM coordination_events
                         WHERE workspace_id = document.workspace_id)
                 FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity
                   ON entity.workspace_id = document.workspace_id
                  AND entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ? AND entity.canonical_path = ? LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(command.path.to_string()),
                ],
            )
            .await
            .expect("last-sequence query");
        let row = rows
            .next()
            .await
            .expect("last-sequence row read")
            .expect("materialized document last sequence");
        assert_eq!(row.get::<i64>(0).unwrap(), row.get::<i64>(1).unwrap());
        assert!(
            rows.next()
                .await
                .expect("last-sequence uniqueness")
                .is_none()
        );
        drop(rows);
        drop(connection);

        let final_projection = materialization_prefix_projection(&store).await;
        drop(store);
        assert_eq!(
            accepted_prefixes
                .iter()
                .map(|(label, _)| *label)
                .collect::<Vec<_>>(),
            [
                "project-created",
                "planning-imported",
                "lifecycle-started",
                "imported-review-git-reserved",
                "imported-review-checked-out",
                "imported-review-returned",
                "sequence-edited",
                "sequence-revision-published",
                "planning-session-opened",
                "planning-candidate-published",
                "candidate-review-checked-out",
                "candidate-review-verification-recorded",
                "candidate-review-completed",
                "candidate-review-accepted",
                "cycle-materialized",
                "first-document-edit",
                "second-document-edit",
            ],
            "the focused causal chain must expose every completed transaction boundary"
        );
        Box::pin(assert_captured_materialization_prefixes_replay_exactly(
            &accepted_prefixes,
        ))
        .await;
        assert_closed_materialization_prefix_replays_exactly(
            &root,
            &database,
            "second-document-edit",
            &final_projection,
        )
        .await;

        let reopened = CoordinationStore::open_isolated(&database)
            .await
            .expect("fresh store admits materialization with successor edits");
        assert_eq!(
            materialization_prefix_projection(&reopened).await,
            final_projection,
            "fresh-store projection differs from the accepted current projection"
        );
        let retry = reopened
            .materialize_cycle(command.clone(), actor, target)
            .await
            .expect("original exact materialization retry after durable successor edits");
        assert_eq!(
            serde_json::to_vec(&retry).expect("retry receipt JSON"),
            serde_json::to_vec(&original_receipt).expect("original receipt JSON")
        );
        drop(reopened);

        let corrupt = TestRoot::new("p14-d15-materialization-successor-corrupt");
        let corrupt_database = corrupt.database();
        copy_database_family_snapshot(&database, &corrupt_database);
        let corrupt_store = CoordinationStore::open_isolated(&corrupt_database)
            .await
            .expect("corruption scratch store");
        let connection = corrupt_store
            .database
            .connect()
            .expect("corrupt event sequence connection");
        let mut rows = connection
            .sql_query(
                "SELECT sequence FROM coordination_role_events
                 WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
                   AND subject_path = ? LIMIT 2",
                vec![
                    Value::Text(workspace.to_string()),
                    Value::Text(command.path.to_string()),
                ],
            )
            .await
            .expect("corrupt event sequence query");
        let corrupt_sequence = u64::try_from(
            rows.next()
                .await
                .expect("corrupt event sequence row")
                .expect("dependent materialization event")
                .get::<i64>(0)
                .expect("dependent materialization sequence"),
        )
        .expect("nonnegative dependent materialization sequence");
        assert!(
            rows.next()
                .await
                .expect("dependent materialization uniqueness")
                .is_none()
        );
        drop(rows);
        drop(connection);
        replace_role_event_column(
            &corrupt_store,
            "UPDATE coordination_role_events SET command_digest = ?
             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
               AND subject_path = ?",
            vec![
                Value::Text(format!("sha256:{}", "0".repeat(64))),
                Value::Text(workspace.to_string()),
                Value::Text(command.path.to_string()),
            ],
        )
        .await;
        drop(corrupt_store);
        assert_corrupt_ledger_rejection(
            &corrupt,
            &corrupt_database,
            corrupt_sequence,
            "role command digest mismatch",
        )
        .await;
        drop(repository);
    }

    async fn replace_role_event_column(
        store: &CoordinationStore,
        update: &str,
        values: Vec<Value>,
    ) {
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT sql FROM sqlite_schema
                 WHERE type = 'trigger' AND name = 'coordination_role_events_no_update'",
                Vec::<Value>::new(),
            )
            .await
            .unwrap();
        let trigger = rows
            .next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap();
        drop(rows);
        connection
            .sql_execute_batch("DROP TRIGGER coordination_role_events_no_update")
            .await
            .unwrap();
        connection.sql_execute(update, values).await.unwrap();
        connection.sql_execute_batch(&trigger).await.unwrap();
    }

    async fn database_census(store: &CoordinationStore) -> Vec<u8> {
        let connection = store.database.connect().expect("census connection");
        let mut table_rows = connection
            .sql_query(
                "SELECT name FROM sqlite_schema
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
                 ORDER BY name",
                Vec::<Value>::new(),
            )
            .await
            .expect("census table query");
        let mut tables = Vec::new();
        while let Some(row) = table_rows.next().await.expect("census table row") {
            tables.push(row.get::<String>(0).expect("census table name"));
        }
        drop(table_rows);

        let mut census = Vec::new();
        for table in tables {
            let query = format!("SELECT * FROM {table} ORDER BY rowid");
            let mut rows = connection
                .sql_query(&query, Vec::<Value>::new())
                .await
                .expect("census row query");
            let mut table_census = Vec::new();
            while let Some(row) = rows.next().await.expect("census row") {
                table_census.push(
                    (0..row.column_count())
                        .map(
                            |column| match row.get_value(column).expect("census value") {
                                Value::Null => JsonValue::Null,
                                Value::Integer(value) => value.into(),
                                Value::Real(value) => serde_json::Number::from_f64(value)
                                    .map_or(JsonValue::Null, JsonValue::Number),
                                Value::Text(value) => value.into(),
                                Value::Blob(value) => {
                                    value.into_iter().map(JsonValue::from).collect()
                                }
                            },
                        )
                        .collect::<Vec<_>>(),
                );
            }
            census.push((table, table_census));
        }
        serde_json::to_vec(&census).expect("canonical database census")
    }

    async fn corrupt_materialization_ledger(
        store: &CoordinationStore,
        workspace: &super::super::domain::WorkspaceId,
        corruption: &str,
    ) {
        let connection = store.database.connect().unwrap();
        match corruption {
            "missing_role_event" => {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_purge_guard (workspace_id) VALUES (?)",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
                connection
                    .sql_execute(
                        "DELETE FROM coordination_role_events
                         WHERE workspace_id = ? AND subject_path = 'P01/I01/S01/C02'",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
                connection
                    .sql_execute(
                        "DELETE FROM coordination_purge_guard WHERE workspace_id = ?",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
            }
            "duplicate_role_event" => {
                let mut rows = connection
                    .sql_query(
                        "SELECT historical_allocation_cursor,
                                historical_allocation_source,
                                historical_allocation_event_sequence,
                                command_json, payload_json
                         FROM coordination_role_events
                         WHERE workspace_id = ? AND subject_path = 'P01/I01/S01/C02'",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
                let row = rows.next().await.unwrap().unwrap();
                let mut command =
                    serde_json::from_str::<JsonValue>(&row.get::<String>(3).unwrap()).unwrap();
                let mut payload =
                    serde_json::from_str::<JsonValue>(&row.get::<String>(4).unwrap()).unwrap();
                command["expected_workspace_cursor"] = json!(99);
                payload["materialization"]["command"]["expected_workspace_cursor"] = json!(99);
                payload["materialization"]["result"]["workspace_cursor"] = json!(100);
                let command_json = serde_json::to_string(&command).unwrap();
                let payload_json = serde_json::to_string(&payload).unwrap();
                connection
                    .sql_execute(
                        "INSERT INTO coordination_role_events (
                            sequence, event_id, workspace_sequence, workspace_id,
                            historical_allocation_cursor, historical_allocation_source,
                            historical_allocation_event_sequence, command_digest,
                            command_kind, subject_path, command_json, payload_json
                         ) VALUES (
                            (SELECT MAX(sequence) + 1 FROM coordination_role_events), ?,
                            (SELECT MAX(workspace_sequence) + 1 FROM coordination_role_events
                             WHERE workspace_id = ?), ?, ?, ?, ?, ?, 'cycle_materialized',
                            'P01/I01/S01/C02', ?, ?
                         )",
                        vec![
                            Value::Text(Uuid::now_v7().to_string()),
                            Value::Text(workspace.to_string()),
                            Value::Text(workspace.to_string()),
                            Value::Integer(row.get::<i64>(0).unwrap()),
                            Value::Text(row.get::<String>(1).unwrap()),
                            Value::Integer(row.get::<i64>(2).unwrap()),
                            Value::Text(super::super::sha256::digest_hex(command_json.as_bytes())),
                            Value::Text(command_json),
                            Value::Text(payload_json),
                        ],
                    )
                    .await
                    .unwrap();
            }
            "divergent_role_event" => {
                drop(connection);
                replace_role_event_column(
                    store,
                    "UPDATE coordination_role_events
                     SET payload_json = json_set(
                         payload_json, '$.materialization.entity_id', ?
                     ) WHERE workspace_id = ? AND subject_path = 'P01/I01/S01/C02'",
                    vec![
                        Value::Text(EntityId::generate().to_string()),
                        Value::Text(workspace.to_string()),
                    ],
                )
                .await;
            }
            "causal_source" => {
                drop(connection);
                replace_role_event_column(
                    store,
                    "UPDATE coordination_role_events
                     SET historical_allocation_source = 'core'
                     WHERE workspace_id = ? AND subject_path = 'P01/I01/S01/C02'",
                    vec![Value::Text(workspace.to_string())],
                )
                .await;
            }
            "causal_sequence" => {
                drop(connection);
                replace_role_event_column(
                    store,
                    "UPDATE coordination_role_events
                     SET historical_allocation_event_sequence =
                         historical_allocation_event_sequence + 1
                     WHERE workspace_id = ? AND subject_path = 'P01/I01/S01/C02'",
                    vec![Value::Text(workspace.to_string())],
                )
                .await;
            }
            "causal_cursor" => {
                drop(connection);
                replace_role_event_column(
                    store,
                    "UPDATE coordination_role_events
                     SET historical_allocation_cursor = historical_allocation_cursor - 1
                     WHERE workspace_id = ? AND subject_path = 'P01/I01/S01/C02'",
                    vec![Value::Text(workspace.to_string())],
                )
                .await;
            }
            "cursor" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_workspace_cursor SET cursor = cursor - 1
                         WHERE workspace_id = ?",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
            }
            "entity" => {
                connection
                    .sql_execute(
                        "UPDATE coordination_entity_projection SET numeric_code = 99
                         WHERE workspace_id = ? AND canonical_path = 'P01/I01/S01/C02'",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
            }
            "reservation" => {
                connection
                    .sql_execute_batch("DROP TRIGGER coordination_allocation_history_no_delete")
                    .await
                    .unwrap();
                connection
                    .sql_execute(
                        "DELETE FROM coordination_allocation_history
                         WHERE workspace_id = ? AND canonical_path = 'P01/I01/S01/C02'",
                        vec![Value::Text(workspace.to_string())],
                    )
                    .await
                    .unwrap();
                connection
                    .sql_execute_batch(
                        "CREATE TRIGGER coordination_allocation_history_no_delete
                         BEFORE DELETE ON coordination_allocation_history
                         WHEN NOT EXISTS (SELECT 1 FROM coordination_purge_guard)
                         BEGIN
                             SELECT RAISE(ABORT, 'coordination allocation history is immutable');
                         END;",
                    )
                    .await
                    .unwrap();
            }
            other => panic!("unknown materialization corruption {other}"),
        }
    }

    #[tokio::test]
    async fn materialization_causal_corruption_rejects_rebuild_and_startup_without_mutation() {
        for corruption in ["causal_source", "causal_sequence", "causal_cursor"] {
            let root = TestRoot::new(&format!("p09-c05-t07-rebuild-{corruption}"));
            let database = root.database();
            let (store, workspace, _, _) = create_materialized_dependency_ledger(&database).await;
            corrupt_materialization_ledger(&store, &workspace, corruption).await;
            let before_rebuild = database_census(&store).await;

            let rebuild_error = store
                .rebuild_projections()
                .await
                .expect_err("causal corruption must reject rebuild");
            assert!(
                matches!(rebuild_error, CoordinationStoreError::CorruptLedger { .. }),
                "{corruption} rebuild returned {rebuild_error}"
            );
            assert_eq!(
                database_census(&store).await,
                before_rebuild,
                "{corruption} rebuild mutated the database before rejection"
            );
            drop(store);
            let before_startup = tree_snapshot(&root.path);

            let startup_error = match CoordinationStore::open_isolated(&database).await {
                Ok(_) => panic!("{corruption} must fail before store publication"),
                Err(error) => error,
            };
            assert_eq!(
                startup_error.to_string(),
                rebuild_error.to_string(),
                "{corruption} startup and rebuild validation diverged"
            );
            assert_eq!(
                tree_snapshot(&root.path),
                before_startup,
                "{corruption} startup rejection mutated the database family"
            );
        }
    }

    #[tokio::test]
    async fn exact_v12_document_lineage_corruption_rejects_rebuild_and_startup_without_mutation() {
        for corruption in [
            "mutable_section_document",
            "revision_section_document",
            "snapshot_selection_workspace",
        ] {
            let root = TestRoot::new(&format!("p14-d16-t04-{corruption}"));
            let database = root.database();
            let (store, first, second) =
                create_multi_workspace_planning_lineage_ledger(&database).await;
            corrupt_planning_lineage(&store, &first, &second, corruption).await;
            let before_rebuild = database_census(&store).await;

            let rebuild_error = store
                .rebuild_projections()
                .await
                .expect_err("cross-lineage corruption must reject rebuild");
            assert!(
                matches!(
                    rebuild_error,
                    CoordinationStoreError::CorruptLedger { sequence: 0, ref reason }
                        if reason.contains("relational ledger invariants do not hold")
                ),
                "{corruption} rebuild returned {rebuild_error}"
            );
            assert_eq!(
                database_census(&store).await,
                before_rebuild,
                "{corruption} rebuild mutated the database before rejection"
            );
            drop(store);
            let before_startup = tree_snapshot(&root.path);

            let startup_error = CoordinationStore::open_isolated(&database)
                .await
                .expect_err("cross-lineage corruption must reject startup");
            assert_eq!(
                startup_error.to_string(),
                rebuild_error.to_string(),
                "{corruption} startup and rebuild validation diverged"
            );
            assert_eq!(
                tree_snapshot(&root.path),
                before_startup,
                "{corruption} startup rejection mutated the database family"
            );
        }
    }

    #[tokio::test]
    async fn materialization_corruption_fails_before_open_without_mutation() {
        for corruption in [
            "missing_role_event",
            "duplicate_role_event",
            "divergent_role_event",
            "causal_source",
            "cursor",
            "entity",
            "reservation",
        ] {
            let root = TestRoot::new(&format!("p09-c05-t07-{corruption}"));
            let database = root.database();
            let (store, workspace, _, _) = create_materialized_dependency_ledger(&database).await;
            corrupt_materialization_ledger(&store, &workspace, corruption).await;
            drop(store);
            let before = tree_snapshot(&root.path);

            let error = match CoordinationStore::open_isolated(&database).await {
                Ok(_) => panic!("{corruption} must fail before store publication"),
                Err(error) => error,
            };
            assert!(
                matches!(error, CoordinationStoreError::CorruptLedger { .. }),
                "{corruption} returned {error}"
            );
            assert_eq!(
                tree_snapshot(&root.path),
                before,
                "{corruption} rejection mutated the database family"
            );
        }
    }

    async fn sequence_receipt_result_json(store: &CoordinationStore) -> String {
        let connection = store.database.connect().expect("receipt read connection");
        let mut rows = connection
            .sql_query(
                "SELECT result_json FROM coordination_sequence_receipts LIMIT 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("sequence receipt query");
        rows.next()
            .await
            .expect("sequence receipt row")
            .expect("sequence receipt")
            .get::<String>(0)
            .expect("sequence receipt result JSON")
    }

    async fn replace_sequence_receipt_result_preserving_schema(
        store: &CoordinationStore,
        result_json: String,
    ) {
        let connection = store
            .database
            .connect()
            .expect("receipt corruption connection");
        let mut rows = connection
            .sql_query(
                "SELECT sql FROM sqlite_schema
                 WHERE type = 'trigger'
                   AND name = 'coordination_sequence_receipts_no_update'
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
            .sql_execute_batch("DROP TRIGGER coordination_sequence_receipts_no_update;")
            .await
            .expect("drop immutable sequence-receipt trigger");
        connection
            .sql_execute(
                "UPDATE coordination_sequence_receipts SET result_json = ?",
                vec![Value::Text(result_json)],
            )
            .await
            .expect("replace sequence-receipt result");
        connection
            .sql_execute_batch(&trigger_sql)
            .await
            .expect("restore exact immutable sequence-receipt trigger");
    }

    async fn remove_sequence_receipt(store: &CoordinationStore) {
        let connection = store
            .database
            .connect()
            .expect("receipt corruption connection");
        connection
            .sql_execute_batch(
                "INSERT INTO coordination_purge_guard (workspace_id)
                 SELECT workspace_id FROM coordination_sequence_receipts LIMIT 1;
                 DELETE FROM coordination_sequence_receipts;
                 DELETE FROM coordination_purge_guard;",
            )
            .await
            .expect("remove sequence receipt through purge guard");
    }

    async fn add_extra_sequence_receipt(store: &CoordinationStore) {
        let connection = store
            .database
            .connect()
            .expect("receipt corruption connection");
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_receipts (
                    workspace_id, event_id, workspace_sequence, sequence_path,
                    generation, command_digest, result_json
                 )
                 SELECT workspace_id, ?, workspace_sequence + 1000, sequence_path,
                        generation, command_digest, result_json
                 FROM coordination_sequence_receipts LIMIT 1",
                vec![Value::Text(Uuid::now_v7().to_string())],
            )
            .await
            .expect("insert unmatched sequence receipt");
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
        let database = create_schema_family(
            path,
            "CREATE TABLE coordination_schema_metadata (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
             );",
        )
        .await;
        if let Some(identity) = identity {
            insert_metadata(&database, &[("schema_identity", identity)]).await;
        }
        insert_metadata(
            &database,
            &[("schema_contract_digest", "sha256:pre-p09-fixture")],
        )
        .await;
        drop(database);
    }

    #[tokio::test]
    async fn absent_database_initializes_updated_exact_v12_catalog() {
        let root = TestRoot::new("p09-c02-t02-absent-catalog");
        let database = root.database();

        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("absent family initializes");
        let connection = store.database.connect().expect("catalog connection");
        let metadata = query_text_rows(
            &connection,
            "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
            2,
        )
        .await;
        let object_names = schema_objects(&connection)
            .await
            .into_iter()
            .map(|object| object.name)
            .collect::<BTreeSet<_>>();

        assert_eq!(metadata.len(), 3);
        assert_eq!(metadata[1][1], CANONICAL_SCHEMA_IDENTITY);
        for required in [
            "coordination_issue_events",
            "coordination_issue_current",
            "coordination_issue_activity",
            "coordination_issue_search_projection",
            "coordination_issue_receipts",
            "coordination_sequence_events",
            "coordination_sequence_projection",
            "coordination_sequence_declaration_projection",
            "coordination_sequence_edge_projection",
            "coordination_sequence_candidate_projection",
            "coordination_sequence_receipts",
            "coordination_review_graph_events",
            "coordination_review_graph_operation_receipts",
            "coordination_action_prerequisite_set_projection",
            "coordination_action_prerequisite_projection",
            "coordination_boundary_review_basis_projection",
            "coordination_review_receipt_projection",
            "coordination_review_invalidation_projection",
            "coordination_cycle_materialization_projection",
        ] {
            assert!(
                object_names.contains(required),
                "fresh C05 catalog is missing {required}"
            );
        }
        assert!(
            object_names.contains("coordination_issue_events_no_update")
                && object_names.contains("coordination_issue_activity_no_update")
                && object_names.contains("coordination_issue_receipts_no_update")
                && object_names.contains("coordination_sequence_events_no_update")
                && object_names.contains("coordination_sequence_receipts_no_update")
                && object_names.contains("coordination_review_graph_events_no_update")
                && object_names.contains("coordination_review_graph_operation_receipts_no_update"),
            "authoritative issue, sequence, and review-graph rows must be immutable"
        );
        let sequence_event_schema = query_text_rows(
            &connection,
            "SELECT sql FROM sqlite_schema WHERE type = 'table' \
             AND name = 'coordination_sequence_events'",
            1,
        )
        .await;
        assert_eq!(sequence_event_schema.len(), 1);
        assert!(
            sequence_event_schema[0][0].contains("kind IN ('edited', 'reopened')"),
            "the compiled sequence event vocabulary must expose only reducer-owned edited and reopened facts"
        );
        assert!(issue_cursors(&database).await.is_empty());
    }

    #[tokio::test]
    async fn exact_v12_binds_workflow_contract_digest() {
        let root = TestRoot::new("p14-c11-t01-exact-v12-workflow-binding");
        let database = root.database();
        let store = CoordinationStore::open_isolated(&database)
            .await
            .expect("absent family initializes");
        let connection = store.database.connect().expect("metadata connection");
        let metadata = query_text_rows(
            &connection,
            "SELECT key, value FROM coordination_schema_metadata ORDER BY key",
            2,
        )
        .await;
        let workflow_digest = active_workflow()
            .expect("production workflow")
            .contract_digest()
            .expect("workflow digest");

        assert_eq!(metadata.len(), 3);
        assert_eq!(metadata[1], ["schema_identity", CANONICAL_SCHEMA_IDENTITY]);
        assert_eq!(
            metadata[2],
            ["workflow_contract_digest", workflow_digest.as_str()]
        );
        assert!(metadata[0][1].starts_with("sha256:"));
        assert!(metadata[2][1].starts_with("sha256:"));
    }

    #[tokio::test]
    async fn workflow_digest_mismatch_rejects_without_mutation() {
        for (label, mutation) in [
            (
                "missing",
                "DELETE FROM coordination_schema_metadata
                 WHERE key = 'workflow_contract_digest'"
                    .to_owned(),
            ),
            (
                "mismatch",
                format!(
                    "UPDATE coordination_schema_metadata SET value = 'sha256:{}'
                     WHERE key = 'workflow_contract_digest'",
                    "0".repeat(64)
                ),
            ),
        ] {
            let root = TestRoot::new(&format!("p12-c01-t03-workflow-digest-{label}"));
            let database = root.database();
            drop(
                CoordinationStore::open_isolated(&database)
                    .await
                    .expect("fresh family fixture"),
            );
            let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
                .build()
                .await
                .expect("altered database");
            altered
                .connect()
                .expect("altered connection")
                .sql_execute_batch(&mutation)
                .await
                .expect("workflow digest fixture mutation");
            drop(altered);
            let before = tree_snapshot(&root.path);

            let error = CoordinationStore::open_isolated(&database)
                .await
                .expect_err("workflow metadata mismatch must reject before store publication");

            assert_eq!(
                parse_diagnostic(&error.to_string()),
                expected_diagnostic(
                    "structure_mismatch",
                    &database,
                    Some(CANONICAL_SCHEMA_IDENTITY)
                )
            );
            assert_eq!(tree_snapshot(&root.path), before);
        }
    }

    #[tokio::test]
    async fn pre_v12_catalogs_fail_without_reset_or_mutation() {
        for (label, identity) in [
            ("p14-c11-t01-reject-v11", "pisct:coordination:v11"),
            ("p14-c02-t02-reject-v10", "pisct:coordination:v10"),
            ("p13-c01-t01-reject-v9", "pisct:coordination:v9"),
            ("p12-c01-t03-reject-v8", "pisct:coordination:v8"),
            ("p09-c02-t02-reject-v7", "pisct:coordination:v7"),
            ("p09-c02-t02-reject-v6", "pisct:coordination:v6"),
            ("p09-c02-t02-reject-v5", "pisct:coordination:v5"),
        ] {
            let root = TestRoot::new(label);
            let database = root.database();
            create_identity_fixture(&database, Some(identity)).await;
            let before = tree_snapshot(&root.path);

            let error = CoordinationStore::open_isolated(&database)
                .await
                .expect_err("every pre-v12 catalog must fail closed");
            assert_eq!(
                parse_diagnostic(&error.to_string()),
                expected_diagnostic("identity_mismatch", &database, Some(identity))
            );

            assert_eq!(
                tree_snapshot(&root.path),
                before,
                "rejected {identity} catalog changed bytes or metadata"
            );
        }
    }

    #[tokio::test]
    async fn partial_and_future_catalogs_fail_without_mutation() {
        for (label, identity, state) in [
            (
                "p09-c02-t02-partial-current",
                CANONICAL_SCHEMA_IDENTITY,
                "structure_mismatch",
            ),
            (
                "p13-c01-t01-future",
                "pisct:coordination:v13",
                "identity_mismatch",
            ),
        ] {
            let root = TestRoot::new(label);
            let database = root.database();
            create_identity_fixture(&database, Some(identity)).await;

            assert_rejection(&root, &database, state, Some(identity)).await;
        }
    }

    #[tokio::test]
    async fn altered_issue_catalog_is_rejected_before_publish() {
        let root = TestRoot::new("p09-c02-t02-altered-issue-catalog");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog fixture"),
        );
        let fixture = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered issue database");
        fixture
            .connect()
            .expect("altered issue connection")
            .sql_execute_batch("DROP TRIGGER coordination_issue_receipts_no_update;")
            .await
            .expect("alter issue catalog");
        drop(fixture);
        let before = tree_snapshot(&root.path);

        CoordinationStore::open_isolated(&database)
            .await
            .expect_err("altered issue catalog must fail before store publication");

        assert_eq!(tree_snapshot(&root.path), before);
    }

    #[tokio::test]
    async fn concurrent_absent_openers_publish_or_observe_one_exact_catalog() {
        let root = TestRoot::new("p09-c02-t02-concurrent-absent-openers");
        let database = root.database();

        let (left, right) = tokio::join!(
            CoordinationStore::open_isolated(&database),
            CoordinationStore::open_isolated(&database),
        );
        for result in [left, right] {
            let store = result.expect("concurrent opener publishes or observes exact catalog");
            drop(store);
        }

        assert_eq!(
            super::classify(&database).await.state(),
            Some(super::DatabaseFamilyState::ExactV12)
        );
        let reopened = CoordinationStore::open_isolated(&database)
            .await
            .expect("concurrent catalog reopens exactly");
        assert!(issue_cursors(&database).await.is_empty());
        drop(reopened);
    }

    #[tokio::test]
    async fn exact_c02_reopen_is_read_only() {
        let root = TestRoot::new("p09-c02-t02-read-only-reopen");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("fresh exact catalog"),
        );
        let before = tree_snapshot(&root.path);

        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog reopens"),
        );

        assert_eq!(tree_snapshot(&root.path), before);
    }

    #[tokio::test]
    async fn exact_v12_orphan_issue_current_rejects_startup_without_mutation() {
        let root = TestRoot::new("p09-c02-t02-orphan-issue-current");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("fresh exact catalog"),
        );
        let direct = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("direct corruption database");
        direct
            .connect()
            .expect("direct corruption connection")
            .sql_execute_batch(
                "INSERT INTO coordination_workspace_projection (workspace_id, title)
                 VALUES ('workspace-1', 'Workspace');
                 INSERT INTO coordination_entity_projection (
                     entity_id, workspace_id, kind, parent_entity_id, owner_key,
                     canonical_path, numeric_code, title, archived, last_sequence
                 ) VALUES (
                     'entity-1', 'workspace-1', 'project', NULL, 'workspace',
                     'P01', 1, 'Project', 0, 1
                 );
                 INSERT INTO coordination_issue_metadata (workspace_id, issue_cursor)
                 VALUES ('workspace-1', 0);
                 INSERT INTO coordination_issue_current (
                     issue_id, workspace_id, entity_id, canonical_path, entity_kind,
                     title, body, priority, state, labels_json, attributes_json,
                     references_json, revision, comment_count, created_sequence,
                     updated_sequence
                 ) VALUES (
                     '00000000-0000-7000-8000-000000000001', 'workspace-1',
                     'entity-1', 'P01', 'project', 'Orphan issue', 'No event',
                     'normal', 'open', '[]', '{}', '[]', 1, 0, 1, 1
                 );",
            )
            .await
            .expect("structurally exact orphan issue fixture");
        drop(direct);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            1,
            "issue current projection differs from its latest event",
        )
        .await;
    }

    #[tokio::test]
    async fn exact_v12_issue_event_activity_current_search_and_receipt_corruption_preserves_bytes()
    {
        for (label, corruption, sequence, reason) in [
            (
                "event",
                "DROP TRIGGER coordination_issue_events_no_update;
                 UPDATE coordination_issue_events SET event_json = '{}';
                 CREATE TRIGGER coordination_issue_events_no_update
                 BEFORE UPDATE ON coordination_issue_events
                 BEGIN
                     SELECT RAISE(ABORT, 'coordination issue events are append-only');
                 END;",
                1,
                "issue event does not match its batch role envelope",
            ),
            (
                "activity",
                "INSERT INTO coordination_purge_guard (workspace_id)
                     SELECT workspace_id FROM coordination_issue_activity LIMIT 1;
                 DELETE FROM coordination_issue_activity;
                 DELETE FROM coordination_purge_guard;",
                1,
                "issue activity projection differs from its event",
            ),
            (
                "current",
                "UPDATE coordination_issue_current SET title = 'Projection drift';",
                1,
                "issue current projection differs from its latest event",
            ),
            (
                "search",
                "UPDATE coordination_issue_search_projection
                 SET value_text = 'Search drift' WHERE source_kind = 'title';",
                1,
                "issue create search projection is incomplete or orphaned",
            ),
            (
                "receipt",
                "DROP TRIGGER coordination_issue_receipts_no_update;
                 UPDATE coordination_issue_receipts SET result_json = '{}';
                 CREATE TRIGGER coordination_issue_receipts_no_update
                 BEFORE UPDATE ON coordination_issue_receipts
                 BEGIN
                     SELECT RAISE(ABORT, 'coordination issue receipts are immutable');
                 END;",
                1,
                "issue receipt does not match its batch role envelope",
            ),
        ] {
            let root = TestRoot::new(&format!("p09-c02-t02-issue-{label}-corrupt"));
            let database = root.database();
            let store = CoordinationStore::open_isolated(&database)
                .await
                .expect("fresh exact issue catalog");
            let repository = format!("/workspace/p09-c02-t02-issue-{label}-corrupt");
            canonical_projects(&store, &repository, &["Issue corruption project"]).await;
            bulk_create::create(
                &store,
                &repository,
                crate::coordination::role::issue_contract::IssueCreateRequest {
                    expected_issue_cursor: 0,
                    rows: vec![bulk_update::create_row(0)],
                },
            )
            .await
            .expect("final issue corruption fixture");
            drop(store);

            let direct = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
                .build()
                .await
                .expect("direct corruption database");
            direct
                .connect()
                .expect("direct corruption connection")
                .sql_execute_batch(corruption)
                .await
                .expect("structurally exact semantic corruption");
            drop(direct);

            assert_corrupt_ledger_rejection(&root, &database, sequence, reason).await;
        }
    }

    #[tokio::test]
    async fn family_absent_initializes_atomically_as_exact_v12() {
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
            Some("exact_v12")
        );
        drop(store);

        let reopened = CoordinationStore::open_isolated(&database)
            .await
            .expect("initialized exact-v12 family reopens");
        let connection = reopened.database.connect().expect("v12 connection");
        let mut rows = connection
            .sql_query(
                "SELECT key, value
                 FROM coordination_schema_metadata
                 ORDER BY key",
                Vec::<Value>::new(),
            )
            .await
            .expect("v12 metadata query");
        let mut metadata = Vec::new();
        while let Some(row) = rows.next().await.expect("v12 metadata row") {
            metadata.push((
                row.get::<String>(0).expect("metadata key"),
                row.get::<String>(1).expect("metadata value"),
            ));
        }
        assert_eq!(metadata.len(), 3);
        assert_eq!(metadata[1].0, "schema_identity");
        assert_eq!(metadata[1].1, CANONICAL_SCHEMA_IDENTITY);
    }

    #[tokio::test]
    async fn exact_v11_family_is_rejected_byte_preserved_before_publication() {
        let root = TestRoot::new("p14-c11-t01-exact-v11-byte-preserved");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("create exact current catalog"),
        );
        rewrite_current_family_as_exact_prior(&database, "pisct:coordination:v11").await;

        assert_rejection(
            &root,
            &database,
            "identity_mismatch",
            Some("pisct:coordination:v11"),
        )
        .await;
    }

    #[tokio::test]
    async fn exact_v10_family_is_rejected_byte_preserved() {
        let root = TestRoot::new("p14-c02-t02-exact-v10-byte-preserved");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("create exact current catalog"),
        );
        rewrite_current_family_as_exact_prior(&database, "pisct:coordination:v10").await;
        assert_rejection(
            &root,
            &database,
            "identity_mismatch",
            Some("pisct:coordination:v10"),
        )
        .await;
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
    async fn extra_catalog_object_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-structure-mismatch");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog fixture"),
        );
        let altered = Builder::new_local(database.to_str().expect("UTF-8 fixture path"))
            .build()
            .await
            .expect("altered database");
        altered
            .connect()
            .expect("altered connection")
            .sql_execute_batch("CREATE TABLE unexpected_catalog_object (value TEXT NOT NULL);")
            .await
            .expect("unexpected catalog object");
        drop(altered);
        assert_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(CANONICAL_SCHEMA_IDENTITY),
        )
        .await;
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
    async fn sequence_receipt_changed_result_rejects_exact_v12_startup_without_mutation() {
        let root = TestRoot::new("p09-c04-t03-corrupt-sequence-result");
        let database = root.database();
        let store = create_sequence_receipt_ledger(&database).await;
        let event_sequence = sequence_receipt_event_sequence(&store).await;
        let mut result =
            serde_json::from_str::<JsonValue>(&sequence_receipt_result_json(&store).await)
                .expect("sequence receipt result JSON");
        result["operation"] = json!("changed");
        replace_sequence_receipt_result_preserving_schema(
            &store,
            serde_json::to_string(&result).expect("changed sequence receipt result"),
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            event_sequence,
            "sequence receipt result differs from its immutable event",
        )
        .await;
    }

    #[tokio::test]
    async fn v12_rejects_v10_sequence_string_records_byte_preserved() {
        let root = TestRoot::new("p14-c02-t02-v10-sequence-string");
        let database = root.database();
        let store = create_sequence_receipt_ledger(&database).await;
        let event_sequence = sequence_receipt_event_sequence(&store).await;
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT fact_json FROM coordination_sequence_events WHERE sequence = ?",
                vec![Value::Integer(i64::try_from(event_sequence).unwrap())],
            )
            .await
            .unwrap();
        let mut fact = serde_json::from_str::<JsonValue>(
            &rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap(),
        )
        .unwrap();
        fact["declarations"][0]["specification_sections"] = json!(["P09-S09.2"]);
        drop(rows);
        let mut role_rows = connection
            .sql_query(
                "SELECT payload_json FROM coordination_role_events WHERE sequence = ?",
                vec![Value::Integer(i64::try_from(event_sequence).unwrap())],
            )
            .await
            .unwrap();
        let mut role_payload = serde_json::from_str::<JsonValue>(
            &role_rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<String>(0)
                .unwrap(),
        )
        .unwrap();
        role_payload["edit"] = fact.clone();
        let role_payload = serde_json::to_string(&role_payload).unwrap();
        drop(role_rows);
        let mut trigger_rows = connection
            .sql_query(
                "SELECT sql FROM sqlite_schema
                 WHERE type = 'trigger' AND name = 'coordination_sequence_events_no_update'",
                Vec::<Value>::new(),
            )
            .await
            .unwrap();
        let trigger = trigger_rows
            .next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap();
        drop(trigger_rows);
        connection
            .sql_execute_batch("DROP TRIGGER coordination_sequence_events_no_update;")
            .await
            .unwrap();
        connection
            .sql_execute(
                "UPDATE coordination_sequence_events SET fact_json = ? WHERE sequence = ?",
                vec![
                    Value::Text(serde_json::to_string(&fact).unwrap()),
                    Value::Integer(i64::try_from(event_sequence).unwrap()),
                ],
            )
            .await
            .unwrap();
        connection.sql_execute_batch(&trigger).await.unwrap();
        drop(connection);
        replace_role_event_column(
            &store,
            "UPDATE coordination_role_events SET payload_json = ? WHERE sequence = ?",
            vec![
                Value::Text(role_payload),
                Value::Integer(i64::try_from(event_sequence).unwrap()),
            ],
        )
        .await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            0,
            "expected struct FrozenSpecificationSectionTarget",
        )
        .await;
    }

    #[tokio::test]
    async fn sequence_receipt_noncanonical_result_bytes_reject_exact_v12_startup_without_mutation()
    {
        let root = TestRoot::new("p09-c04-t03-noncanonical-sequence-result");
        let database = root.database();
        let store = create_sequence_receipt_ledger(&database).await;
        let event_sequence = sequence_receipt_event_sequence(&store).await;
        let result_json = sequence_receipt_result_json(&store).await;
        replace_sequence_receipt_result_preserving_schema(&store, format!(" {result_json}")).await;
        drop(store);

        assert_corrupt_ledger_rejection(
            &root,
            &database,
            event_sequence,
            "sequence receipt result differs from its immutable event",
        )
        .await;
    }

    #[tokio::test]
    async fn sequence_receipt_missing_or_extra_rejects_exact_v12_startup_without_mutation() {
        for corruption in ["missing", "extra"] {
            let root = TestRoot::new(&format!("p09-c04-t03-{corruption}-sequence-receipt"));
            let database = root.database();
            let store = create_sequence_receipt_ledger(&database).await;
            let event_sequence = sequence_receipt_event_sequence(&store).await;
            let (sequence, reason) = match corruption {
                "missing" => {
                    remove_sequence_receipt(&store).await;
                    (
                        event_sequence,
                        "sequence fact, role envelope, and receipt differ",
                    )
                }
                "extra" => {
                    add_extra_sequence_receipt(&store).await;
                    (0, "sequence receipt has no authority fact")
                }
                _ => unreachable!(),
            };
            drop(store);

            assert_corrupt_ledger_rejection(&root, &database, sequence, reason).await;
        }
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
    async fn changed_index_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-changed-index");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog fixture"),
        );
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
            Some(CANONICAL_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn changed_trigger_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-changed-trigger");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog fixture"),
        );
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
            Some(CANONICAL_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn unexpected_metadata_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-extra-metadata");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog fixture"),
        );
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
            Some(CANONICAL_SCHEMA_IDENTITY),
        )
        .await;
    }

    #[tokio::test]
    async fn digest_metadata_mismatch_is_structure_mismatch_without_mutation() {
        let root = TestRoot::new("p04-t02-digest-metadata");
        let database = root.database();
        drop(
            CoordinationStore::open_isolated(&database)
                .await
                .expect("exact catalog fixture"),
        );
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
        assert_rejection(
            &root,
            &database,
            "structure_mismatch",
            Some(CANONICAL_SCHEMA_IDENTITY),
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
            .env("PISCT_COORDINATION_DB", &database)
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
    async fn stopped_v4_deletion_recreates_clean_exact_v12() {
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
            .expect("deleted v4 family recreates as exact v12");
        assert_eq!(
            super::classify(&database).await.state(),
            Some(super::DatabaseFamilyState::ExactV12)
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
