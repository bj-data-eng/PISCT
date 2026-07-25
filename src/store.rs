use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::sync::Mutex;
use turso::{Builder, Database, Error as TursoError, Value, transaction::TransactionBehavior};
use uuid::Uuid;

use crate::{
    history_import::{
        ImportIssue, NormalizedPreviewRepositoryHistoryImportRequest,
        RepositoryHistoryImportPreview,
    },
    history_import_store::resolve_repository_history_import,
    model::{
        Command, CoordinationRunSnapshot, CoordinationRunsResult, EntityKind, EventRecord,
        NormalizedCoordinationRunsRequest, NormalizedPurgeWorkspaceRequest,
        NormalizedReviewCommitsRequest, NormalizedTimelineRequest, NormalizedWorkQueueRequest,
        RecordResult, ReviewCommitsResult, WorkQueue, WorkspaceCursor, WorkspacePurgeResult,
        WorkspaceSummary,
    },
    reference::EntityPath,
    schema_upgrade::{upgrade_schema_eight_to_nine, upgrade_schema_seven_to_eight},
};

mod command;
mod projection;
mod purge;
mod read;

use command::{dependency_graph_has_cycle, prepare_payload, public_event_subject};
use projection::rebuild_projection_if_needed;
pub(crate) use projection::{
    apply_projection, audit_dependency_projection, rebuild_dependency_closure,
};
use read::{
    build_coordination_runs, build_work_queue, command_event_on, decode_stored_event, entity_table,
    scalar_exists, scalar_i64, scalar_text, workspace_sequence_on,
};

const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS telemetry_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS coordination_events (
    sequence INTEGER PRIMARY KEY,
    event_id TEXT NOT NULL UNIQUE,
    command_id TEXT NOT NULL,
    command_json TEXT NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    workspace_id TEXT NOT NULL,
    actor_workspace_id TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    subject TEXT NOT NULL,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    UNIQUE (workspace_id, command_id)
);
CREATE INDEX IF NOT EXISTS coordination_events_workspace_sequence
    ON coordination_events (workspace_id, sequence);
CREATE INDEX IF NOT EXISTS coordination_events_subject_sequence
    ON coordination_events (workspace_id, subject_id, sequence);

CREATE TABLE IF NOT EXISTS coordination_projects (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    repository TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (workspace_id, code),
    UNIQUE (workspace_id, repository)
);
CREATE TABLE IF NOT EXISTS coordination_initiatives (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (project_id, code)
);
CREATE TABLE IF NOT EXISTS coordination_spec_revisions (
    spec_revision_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    owner_kind TEXT NOT NULL CHECK (owner_kind IN ('project', 'initiative')),
    owner_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    artifact_uri TEXT NOT NULL,
    artifact_digest TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    UNIQUE (owner_id, revision)
);
CREATE TABLE IF NOT EXISTS coordination_sequences (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    initiative_id TEXT NOT NULL,
    spec_revision_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (initiative_id, code)
);
CREATE TABLE IF NOT EXISTS coordination_cycles (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    initiative_id TEXT NOT NULL,
    sequence_id TEXT NOT NULL,
    spec_revision_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    closed INTEGER NOT NULL DEFAULT 0 CHECK (closed IN (0, 1)),
    close_sequence INTEGER,
    close_review_sequence INTEGER,
    published_commit_sha TEXT,
    publication_attestation_uri TEXT,
    publication_attestation_digest TEXT,
    last_sequence INTEGER NOT NULL,
    UNIQUE (sequence_id, code),
    CHECK (
        (closed = 0 AND close_sequence IS NULL AND close_review_sequence IS NULL
            AND published_commit_sha IS NULL
            AND publication_attestation_uri IS NULL
            AND publication_attestation_digest IS NULL)
        OR
        (closed = 1 AND close_sequence IS NOT NULL AND close_review_sequence IS NOT NULL
            AND published_commit_sha IS NOT NULL
            AND publication_attestation_uri IS NOT NULL
            AND publication_attestation_digest IS NOT NULL)
    )
);
CREATE TABLE IF NOT EXISTS coordination_cycle_reviews (
    cycle_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('clean', 'not_clean')),
    reviewed_commit_sha TEXT NOT NULL,
    artifact_uri TEXT NOT NULL,
    artifact_digest TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL,
    valid INTEGER NOT NULL CHECK (valid IN (0, 1)),
    invalidated_sequence INTEGER,
    CHECK (
        (valid = 1 AND invalidated_sequence IS NULL)
        OR (valid = 0 AND invalidated_sequence IS NOT NULL)
    )
);
CREATE TABLE IF NOT EXISTS coordination_tasks (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    initiative_id TEXT NOT NULL,
    sequence_id TEXT NOT NULL,
    cycle_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'checked_out', 'blocked', 'completed')),
    checked_out_by_workspace_id TEXT,
    blocked_reason TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (cycle_id, code),
    CHECK (
        (status = 'pending' AND checked_out_by_workspace_id IS NULL AND blocked_reason IS NULL)
        OR (status = 'checked_out' AND checked_out_by_workspace_id IS NOT NULL AND blocked_reason IS NULL)
        OR (status = 'blocked' AND checked_out_by_workspace_id IS NOT NULL AND blocked_reason IS NOT NULL)
        OR (status = 'completed' AND checked_out_by_workspace_id IS NULL AND blocked_reason IS NULL)
    )
);
CREATE TABLE IF NOT EXISTS coordination_task_dependencies (
    task_id TEXT NOT NULL,
    depends_on_task_id TEXT NOT NULL,
    PRIMARY KEY (task_id, depends_on_task_id)
);
CREATE TABLE IF NOT EXISTS coordination_task_dependency_closure (
    task_id TEXT NOT NULL,
    depends_on_task_id TEXT NOT NULL,
    PRIMARY KEY (task_id, depends_on_task_id)
);
CREATE TRIGGER IF NOT EXISTS coordination_task_dependencies_same_cycle
BEFORE INSERT ON coordination_task_dependencies
WHEN NOT EXISTS (
    SELECT 1
    FROM coordination_tasks task
    JOIN coordination_tasks dependency
      ON dependency.entity_id = NEW.depends_on_task_id
    WHERE task.entity_id = NEW.task_id
      AND task.workspace_id = dependency.workspace_id
      AND task.cycle_id = dependency.cycle_id
)
BEGIN
    SELECT RAISE(ABORT, 'task dependencies must reference an existing task in the same workspace and cycle');
END;
CREATE TRIGGER IF NOT EXISTS coordination_task_dependencies_acyclic
BEFORE INSERT ON coordination_task_dependencies
WHEN NEW.task_id = NEW.depends_on_task_id
  OR EXISTS (
      SELECT 1
      FROM coordination_task_dependency_closure
      WHERE task_id = NEW.depends_on_task_id
        AND depends_on_task_id = NEW.task_id
  )
BEGIN
    SELECT RAISE(ABORT, 'task dependencies must form an acyclic graph');
END;
CREATE TRIGGER IF NOT EXISTS coordination_task_dependencies_close
AFTER INSERT ON coordination_task_dependencies
BEGIN
    INSERT OR IGNORE INTO coordination_task_dependency_closure (task_id, depends_on_task_id)
    SELECT upstream.task_id, downstream.depends_on_task_id
    FROM (
        SELECT NEW.task_id AS task_id
        UNION
        SELECT task_id
        FROM coordination_task_dependency_closure
        WHERE depends_on_task_id = NEW.task_id
    ) upstream
    CROSS JOIN (
        SELECT NEW.depends_on_task_id AS depends_on_task_id
        UNION
        SELECT depends_on_task_id
        FROM coordination_task_dependency_closure
        WHERE task_id = NEW.depends_on_task_id
    ) downstream;
END;
CREATE TABLE IF NOT EXISTS coordination_git_commits (
    entity_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    entity_kind TEXT NOT NULL CHECK (entity_kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')),
    repository TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    recorded_by_workspace_id TEXT NOT NULL,
    recorded_sequence INTEGER NOT NULL,
    PRIMARY KEY (entity_id, repository, commit_sha),
    UNIQUE (workspace_id, repository, commit_sha)
);
CREATE INDEX IF NOT EXISTS coordination_git_commits_workspace_entity
    ON coordination_git_commits (workspace_id, entity_id, recorded_sequence);

CREATE TABLE IF NOT EXISTS coordination_runs (
    run_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    owner_project_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('planned', 'active', 'blocked', 'completed', 'superseded')),
    note TEXT,
    last_sequence INTEGER NOT NULL,
    UNIQUE (owner_project_id, code),
    UNIQUE (owner_project_id, ordinal)
);
CREATE TABLE IF NOT EXISTS coordination_run_participants (
    run_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    role TEXT NOT NULL,
    PRIMARY KEY (run_id, project_id),
    UNIQUE (run_id, ordinal)
);
CREATE TABLE IF NOT EXISTS coordination_handoffs (
    handoff_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    issuer_project_id TEXT NOT NULL,
    recipient_project_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    objective TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('issued', 'candidate_published', 'accepted', 'rejected', 'integrated', 'superseded')),
    blocked_reason TEXT,
    note TEXT,
    last_sequence INTEGER NOT NULL,
    UNIQUE (run_id, code),
    UNIQUE (run_id, ordinal)
);
CREATE TABLE IF NOT EXISTS coordination_candidates (
    candidate_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    handoff_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    repository TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    report_uri TEXT NOT NULL,
    report_digest TEXT NOT NULL,
    published_sequence INTEGER NOT NULL,
    UNIQUE (handoff_id, repository, commit_sha)
);
CREATE TABLE IF NOT EXISTS coordination_projection_meta (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    last_sequence INTEGER NOT NULL
);
INSERT OR IGNORE INTO coordination_projection_meta (singleton, last_sequence) VALUES (1, 0);
INSERT OR REPLACE INTO telemetry_meta (key, value) VALUES ('schema_version', '9');
";

const EVENT_COLUMNS: &str = "sequence, event_id, command_id, observed_at_ms, workspace_id, actor_workspace_id, subject_id, subject, kind, payload_json, command_json";
const MAX_WRITE_ATTEMPTS: u32 = 8;
#[derive(Clone)]
pub struct TelemetryStore {
    database: Database,
    writer: Arc<Mutex<()>>,
}

impl fmt::Debug for TelemetryStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TelemetryStore")
            .finish_non_exhaustive()
    }
}

impl TelemetryStore {
    /// Open or create a local Turso database at `path`.
    ///
    /// # Errors
    ///
    /// Returns an error when the directory, database, schema, or projection cannot be initialized.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| StoreError::CreateDirectory {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let path_text = path
            .to_str()
            .ok_or_else(|| StoreError::InvalidPath(path.to_path_buf()))?;
        let database = Builder::new_local(path_text)
            .experimental_multiprocess_wal(true)
            .build()
            .await
            .map_err(StoreError::Backend)?;
        Self::initialize(database).await
    }

    /// Open an isolated in-memory store.
    ///
    /// # Errors
    ///
    /// Returns an error when the database, schema, or projection cannot be initialized.
    pub async fn open_memory() -> Result<Self, StoreError> {
        let database = Builder::new_local(":memory:")
            .build()
            .await
            .map_err(StoreError::Backend)?;
        Self::initialize(database).await
    }

    async fn initialize(database: Database) -> Result<Self, StoreError> {
        let connection = database.connect().map_err(StoreError::Backend)?;
        if scalar_exists(
            &connection,
            "SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'telemetry_meta' LIMIT 1",
            Vec::new(),
        )
        .await?
        {
            let mut rows = connection
                .query(
                    "SELECT value FROM telemetry_meta WHERE key = 'schema_version' LIMIT 1",
                    Vec::<Value>::new(),
                )
                .await
                .map_err(StoreError::Backend)?;
            let found = rows
                .next()
                .await
                .map_err(StoreError::Backend)?
                .map_or_else(
                    || Ok("<missing>".to_owned()),
                    |row| row.get::<String>(0).map_err(StoreError::Backend),
                )?;
            match found.as_str() {
                "7" => {
                    upgrade_schema_seven_to_eight(&database).await?;
                    upgrade_schema_eight_to_nine(&database).await?;
                }
                "8" => upgrade_schema_eight_to_nine(&database).await?,
                "9" => {}
                _ => {
                    return Err(StoreError::UnsupportedSchema {
                        found,
                        expected: "9",
                    });
                }
            }
        }
        connection
            .execute_batch(SCHEMA)
            .await
            .map_err(StoreError::Backend)?;
        rebuild_projection_if_needed(&database).await?;
        Ok(Self {
            database,
            writer: Arc::new(Mutex::new(())),
        })
    }

    pub(crate) async fn execute(&self, command: &Command) -> Result<RecordResult, StoreError> {
        let _writer = self.writer.lock().await;
        let command_json = serde_json::to_string(command).map_err(StoreError::Serialize)?;

        for attempt in 0..MAX_WRITE_ATTEMPTS {
            let result = self.execute_once(command, &command_json).await;
            if !matches!(&result, Err(StoreError::Backend(error)) if is_retryable(error)) {
                return result;
            }
            if attempt + 1 == MAX_WRITE_ATTEMPTS {
                return Err(StoreError::WriteContention {
                    attempts: MAX_WRITE_ATTEMPTS,
                });
            }
            tokio::time::sleep(Duration::from_millis(1_u64 << attempt.min(6))).await;
        }

        Err(StoreError::WriteContention {
            attempts: MAX_WRITE_ATTEMPTS,
        })
    }

    async fn execute_once(
        &self,
        command: &Command,
        command_json: &str,
    ) -> Result<RecordResult, StoreError> {
        let mut connection = self.database.connect().map_err(StoreError::Backend)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await
            .map_err(StoreError::Backend)?;
        let header = command.header();

        if let Some(existing) =
            command_event_on(&transaction, header.workspace_id(), header.command_id()).await?
        {
            if existing.command_json != command_json {
                return Err(StoreError::IdempotencyConflict {
                    command_id: header.command_id().to_owned(),
                });
            }
            let workspace_sequence = existing.event.sequence;
            transaction.commit().await.map_err(StoreError::Backend)?;
            return Ok(RecordResult {
                event: existing.event,
                workspace_sequence,
            });
        }

        let actual_sequence = workspace_sequence_on(&transaction, header.workspace_id()).await?;
        if actual_sequence != header.expected_workspace_sequence() {
            return Err(StoreError::StaleWorkspace {
                workspace_id: header.workspace_id().to_owned(),
                expected: header.expected_workspace_sequence(),
                actual: actual_sequence,
            });
        }

        let observed_at_ms = now_ms()?;
        let payload = prepare_payload(&transaction, command).await?;
        let subject = public_event_subject(&transaction, command, &payload).await?;
        let payload_json = serde_json::to_string(&payload).map_err(StoreError::Serialize)?;
        let event_id = Uuid::now_v7().to_string();
        transaction
            .execute(
                "INSERT INTO coordination_events (event_id, command_id, command_json, observed_at_ms, workspace_id, actor_workspace_id, subject_id, subject, kind, payload_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(event_id.clone()),
                    Value::Text(header.command_id().to_owned()),
                    Value::Text(command_json.to_owned()),
                    Value::Integer(observed_at_ms),
                    Value::Text(header.workspace_id().to_owned()),
                    Value::Text(header.actor_workspace_id().to_owned()),
                    Value::Text(payload.subject_id().to_owned()),
                    Value::Text(subject.clone()),
                    Value::Text(payload.kind().as_str().to_owned()),
                    Value::Text(payload_json),
                ],
            )
            .await
            .map_err(StoreError::Backend)?;
        let sequence = transaction.last_insert_rowid();
        apply_projection(
            &transaction,
            header.workspace_id(),
            header.actor_workspace_id(),
            &payload,
            sequence,
        )
        .await?;
        transaction.commit().await.map_err(StoreError::Backend)?;

        Ok(RecordResult {
            event: EventRecord {
                sequence,
                event_id,
                command_id: header.command_id().to_owned(),
                observed_at_ms,
                workspace_id: header.workspace_id().to_owned(),
                actor_workspace_id: header.actor_workspace_id().to_owned(),
                subject,
                subject_id: payload.subject_id().to_owned(),
                kind: payload.kind(),
                payload,
            },
            workspace_sequence: sequence,
        })
    }

    /// Permanently remove one exact workspace ledger and projection partition.
    ///
    /// # Errors
    ///
    /// Returns an error when the workspace is absent, its incarnation or cursor changed,
    /// contention is exhausted, or the atomic storage transition fails.
    pub(crate) async fn purge_workspace(
        &self,
        request: &NormalizedPurgeWorkspaceRequest,
    ) -> Result<WorkspacePurgeResult, StoreError> {
        let _writer = self.writer.lock().await;
        for attempt in 0..MAX_WRITE_ATTEMPTS {
            let result = self.purge_workspace_once(request).await;
            if !matches!(&result, Err(StoreError::Backend(error)) if is_retryable(error)) {
                return result;
            }
            if attempt + 1 == MAX_WRITE_ATTEMPTS {
                return Err(StoreError::WriteContention {
                    attempts: MAX_WRITE_ATTEMPTS,
                });
            }
            tokio::time::sleep(Duration::from_millis(1_u64 << attempt.min(6))).await;
        }
        Err(StoreError::WriteContention {
            attempts: MAX_WRITE_ATTEMPTS,
        })
    }

    async fn purge_workspace_once(
        &self,
        request: &NormalizedPurgeWorkspaceRequest,
    ) -> Result<WorkspacePurgeResult, StoreError> {
        let mut connection = self.database.connect().map_err(StoreError::Backend)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await
            .map_err(StoreError::Backend)?;
        purge::validate_purge_target(&transaction, request).await?;
        let result = purge::count_purge_partition(&transaction, request).await?;
        purge::delete_purge_relationships(&transaction, request.workspace_id()).await?;
        purge::delete_purge_coordination(&transaction, request.workspace_id()).await?;
        transaction
            .execute(
                "DELETE FROM coordination_cycle_reviews WHERE workspace_id = ?",
                vec![Value::Text(request.workspace_id().to_owned())],
            )
            .await
            .map_err(StoreError::Backend)?;
        purge::delete_purge_hierarchy(&transaction, request.workspace_id()).await?;
        purge::delete_purge_events_and_sync_marker(&transaction, request.workspace_id()).await?;
        audit_dependency_projection(&transaction).await?;
        transaction.commit().await.map_err(StoreError::Backend)?;
        Ok(result)
    }

    pub(crate) async fn work_queue(
        &self,
        request: &NormalizedWorkQueueRequest,
    ) -> Result<WorkQueue, StoreError> {
        build_work_queue(
            &self.database,
            request.workspace_id(),
            request.scope(),
            request.include_archived(),
        )
        .await
    }

    pub(crate) async fn preview_repository_history_import(
        &self,
        request: &NormalizedPreviewRepositoryHistoryImportRequest,
    ) -> Result<RepositoryHistoryImportPreview, StoreError> {
        let mut connection = self.database.connect().map_err(StoreError::Backend)?;
        let transaction = connection
            .transaction()
            .await
            .map_err(StoreError::Backend)?;
        let workspace_sequence = workspace_sequence_on(&transaction, &request.workspace_id).await?;
        let preview = resolve_repository_history_import(
            &transaction,
            &request.workspace_id,
            workspace_sequence,
            &request.manifest,
        )
        .await?;
        transaction.commit().await.map_err(StoreError::Backend)?;
        Ok(preview)
    }

    #[cfg(test)]
    pub(crate) async fn work_queue_for_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<WorkQueue, StoreError> {
        build_work_queue(&self.database, workspace_id, None, false).await
    }

    pub(crate) async fn coordination_runs(
        &self,
        request: &NormalizedCoordinationRunsRequest,
    ) -> Result<CoordinationRunsResult, StoreError> {
        build_coordination_runs(
            &self.database,
            request.workspace_id(),
            request.owner_project_path(),
            request.include_terminal(),
        )
        .await
    }

    pub(crate) async fn coordination_runs_all(
        &self,
    ) -> Result<Vec<CoordinationRunSnapshot>, StoreError> {
        Ok(build_coordination_runs(&self.database, None, None, true)
            .await?
            .runs)
    }

    /// Read events in ascending ledger order.
    ///
    /// # Errors
    ///
    /// Returns an error when Turso cannot be read or an event is corrupt.
    pub(crate) async fn timeline(
        &self,
        request: &NormalizedTimelineRequest,
    ) -> Result<Vec<EventRecord>, StoreError> {
        read::timeline(&self.database, request).await
    }

    pub(crate) async fn review_commits(
        &self,
        request: &NormalizedReviewCommitsRequest,
    ) -> Result<ReviewCommitsResult, StoreError> {
        read::review_commits(&self.database, request).await
    }

    /// Read the most recently appended coordination events.
    ///
    /// # Errors
    ///
    /// Returns an error when Turso cannot be read or an event is corrupt.
    pub async fn recent_events(&self, limit: u32) -> Result<Vec<EventRecord>, StoreError> {
        read::recent_events(&self.database, limit).await
    }

    pub(crate) async fn workspace_summaries(
        &self,
        limit: u32,
    ) -> Result<Vec<WorkspaceSummary>, StoreError> {
        read::workspace_summaries(&self.database, limit).await
    }

    pub(crate) async fn workspace_cursor(
        &self,
        workspace_id: &str,
    ) -> Result<WorkspaceCursor, StoreError> {
        read::workspace_cursor(&self.database, workspace_id).await
    }
}

const _: () = {
    let _ = TelemetryStore::purge_workspace;
};

fn workspace_parameter(workspace_id: &str) -> Vec<Value> {
    vec![Value::Text(workspace_id.to_owned())]
}

fn is_retryable(error: &TursoError) -> bool {
    matches!(error, TursoError::Busy(_) | TursoError::BusySnapshot(_))
        || error.to_string().to_ascii_lowercase().contains("conflict")
}

/// Resolve the local telemetry database path without opening it.
///
/// # Errors
///
/// Returns an error when no local user data directory is available.
pub fn default_database_path() -> Result<PathBuf, StoreError> {
    if let Some(path) = std::env::var_os("SURGEIST_TELEMETRY_DB") {
        return Ok(PathBuf::from(path));
    }

    #[cfg(target_os = "windows")]
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        return Ok(PathBuf::from(root)
            .join("surgeist-agent")
            .join("telemetry.db"));
    }

    if let Some(root) = std::env::var_os("XDG_DATA_HOME") {
        return Ok(PathBuf::from(root)
            .join("surgeist-agent")
            .join("telemetry.db"));
    }

    let home = std::env::var_os("HOME").ok_or(StoreError::MissingDataDirectory)?;
    #[cfg(target_os = "macos")]
    return Ok(PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("surgeist-agent")
        .join("telemetry.db"));

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Ok(PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("surgeist-agent")
        .join("telemetry.db"));

    #[cfg(target_os = "windows")]
    Err(StoreError::MissingDataDirectory)
}

pub(crate) fn now_ms() -> Result<i64, StoreError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StoreError::ClockBeforeEpoch)?;
    i64::try_from(elapsed.as_millis()).map_err(|_| StoreError::ClockOverflow)
}

#[derive(Debug)]
pub enum StoreError {
    InvalidPath(PathBuf),
    CreateDirectory {
        path: PathBuf,
        source: std::io::Error,
    },
    MissingDataDirectory,
    UnsupportedSchema {
        found: String,
        expected: &'static str,
    },
    Backend(TursoError),
    Serialize(serde_json::Error),
    CorruptRecord {
        sequence: i64,
        reason: String,
    },
    CorruptProjection(String),
    IdempotencyConflict {
        command_id: String,
    },
    StaleWorkspace {
        workspace_id: String,
        expected: i64,
        actual: i64,
    },
    WorkspaceIncarnationMismatch {
        workspace_id: String,
        expected: String,
        actual: String,
    },
    UnknownWorkspace(String),
    RepositoryHistoryImportRejected(Vec<ImportIssue>),
    PreviewDigestMismatch {
        supplied: String,
        resolved: String,
    },
    NotFound {
        entity_kind: EntityKind,
        entity_id: String,
    },
    EntityPathNotFound {
        entity_kind: EntityKind,
        path: String,
    },
    RevisionPathNotFound(String),
    SpecRevisionNotFound {
        spec_revision_id: String,
        owner_id: String,
    },
    DuplicateCode {
        parent_id: String,
        code: String,
    },
    DuplicateOrdinal {
        parent_id: String,
        ordinal: i64,
    },
    DuplicateRevision {
        owner_id: String,
        revision: String,
    },
    DuplicateRepository(String),
    RepositoryMismatch {
        expected: String,
        actual: String,
    },
    CoordinationRunNotFound(String),
    HandoffNotFound(String),
    InvalidHierarchyDependency {
        path: String,
        dependency_path: Option<String>,
        reason: String,
    },
    InvalidHierarchyTransition {
        path: String,
        reason: String,
    },
    InvalidHierarchyFilter {
        path: String,
        reason: String,
    },
    InvalidTransition(String),
    InvalidFilter(String),
    ArchivedHierarchyEntity {
        entity_kind: EntityKind,
        path: String,
    },
    ArchivedEntity {
        entity_kind: EntityKind,
        entity_id: String,
    },
    NoReadyTask,
    WriteContention {
        attempts: u32,
    },
    ClockBeforeEpoch,
    ClockOverflow,
}

impl StoreError {
    fn invalid_hierarchy_dependency(
        path: &EntityPath,
        dependency_path: Option<&EntityPath>,
        reason: impl Into<String>,
    ) -> Self {
        Self::InvalidHierarchyDependency {
            path: path.as_str().to_owned(),
            dependency_path: dependency_path.map(|path| path.as_str().to_owned()),
            reason: reason.into(),
        }
    }

    fn invalid_hierarchy_transition(path: &EntityPath, reason: impl Into<String>) -> Self {
        Self::InvalidHierarchyTransition {
            path: path.as_str().to_owned(),
            reason: reason.into(),
        }
    }

    fn invalid_hierarchy_filter(path: &EntityPath, reason: impl Into<String>) -> Self {
        Self::InvalidHierarchyFilter {
            path: path.as_str().to_owned(),
            reason: reason.into(),
        }
    }

    fn with_hierarchy_path(self, context: &EntityPath) -> Self {
        match self {
            Self::ArchivedEntity { entity_kind, .. } => Self::ArchivedHierarchyEntity {
                entity_kind,
                path: context
                    .ancestor_or_self(entity_kind)
                    .expect("archived entity belongs to the addressed hierarchy")
                    .as_str()
                    .to_owned(),
            },
            other => other,
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_store_error(self, formatter)
    }
}

fn format_store_error(error: &StoreError, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match error {
        error @ (StoreError::InvalidPath(_)
        | StoreError::CreateDirectory { .. }
        | StoreError::MissingDataDirectory
        | StoreError::UnsupportedSchema { .. }
        | StoreError::Backend(_)
        | StoreError::Serialize(_)
        | StoreError::CorruptRecord { .. }
        | StoreError::CorruptProjection(_)) => format_storage_error(error, formatter),
        error @ (StoreError::IdempotencyConflict { .. }
        | StoreError::StaleWorkspace { .. }
        | StoreError::WorkspaceIncarnationMismatch { .. }
        | StoreError::UnknownWorkspace(_)
        | StoreError::RepositoryHistoryImportRejected(_)
        | StoreError::PreviewDigestMismatch { .. }) => format_workspace_error(error, formatter),
        error @ (StoreError::NotFound { .. }
        | StoreError::EntityPathNotFound { .. }
        | StoreError::RevisionPathNotFound(_)
        | StoreError::SpecRevisionNotFound { .. }
        | StoreError::DuplicateCode { .. }
        | StoreError::DuplicateOrdinal { .. }
        | StoreError::DuplicateRevision { .. }
        | StoreError::DuplicateRepository(_)
        | StoreError::RepositoryMismatch { .. }
        | StoreError::CoordinationRunNotFound(_)
        | StoreError::HandoffNotFound(_)) => format_domain_identity_error(error, formatter),
        error @ (StoreError::InvalidHierarchyDependency { .. }
        | StoreError::InvalidHierarchyTransition { .. }
        | StoreError::InvalidHierarchyFilter { .. }
        | StoreError::InvalidTransition(_)
        | StoreError::InvalidFilter(_)
        | StoreError::ArchivedHierarchyEntity { .. }
        | StoreError::ArchivedEntity { .. }) => format_transition_error(error, formatter),
        error @ (StoreError::NoReadyTask
        | StoreError::WriteContention { .. }
        | StoreError::ClockBeforeEpoch
        | StoreError::ClockOverflow) => format_runtime_error(error, formatter),
    }
}

fn format_storage_error(error: &StoreError, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match error {
        StoreError::InvalidPath(path) => write!(
            formatter,
            "database path is not valid UTF-8: {}",
            path.display()
        ),
        StoreError::CreateDirectory { path, source } => write!(
            formatter,
            "failed to create database directory {}: {source}",
            path.display()
        ),
        StoreError::MissingDataDirectory => {
            formatter.write_str("no local user data directory is available")
        }
        StoreError::UnsupportedSchema { found, expected } => write!(
            formatter,
            "telemetry database schema {found} is unsupported; delete it and create schema {expected}"
        ),
        StoreError::Backend(error) => write!(formatter, "local Turso operation failed: {error}"),
        StoreError::Serialize(error) => write!(formatter, "serialization failed: {error}"),
        StoreError::CorruptRecord { sequence, reason } => {
            write!(formatter, "event {sequence} is corrupt: {reason}")
        }
        StoreError::CorruptProjection(reason) => {
            write!(formatter, "coordination projection is corrupt: {reason}")
        }
        _ => unreachable!("storage errors are routed by format_store_error"),
    }
}

fn format_workspace_error(error: &StoreError, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match error {
        StoreError::IdempotencyConflict { command_id } => write!(
            formatter,
            "command_id '{command_id}' was already used for a different command in this workspace"
        ),
        StoreError::StaleWorkspace {
            workspace_id,
            expected,
            actual,
        } => write!(
            formatter,
            "workspace '{workspace_id}' changed: expected sequence {expected}, current sequence is {actual}"
        ),
        StoreError::WorkspaceIncarnationMismatch {
            workspace_id,
            expected,
            actual,
        } => write!(
            formatter,
            "workspace '{workspace_id}' incarnation changed: expected '{expected}', current incarnation is '{actual}'"
        ),
        StoreError::UnknownWorkspace(workspace_id) => {
            write!(formatter, "workspace '{workspace_id}' was not found")
        }
        StoreError::RepositoryHistoryImportRejected(issues) => write!(
            formatter,
            "repository history import was rejected with {} issue(s)",
            issues.len()
        ),
        StoreError::PreviewDigestMismatch { supplied, resolved } => write!(
            formatter,
            "repository history preview digest changed: supplied '{supplied}', resolved '{resolved}'"
        ),
        _ => unreachable!("workspace errors are routed by format_store_error"),
    }
}

fn format_domain_identity_error(
    error: &StoreError,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    match error {
        StoreError::NotFound {
            entity_kind,
            entity_id,
        } => write!(
            formatter,
            "{} '{entity_id}' was not found in this workspace",
            entity_kind.as_str()
        ),
        StoreError::EntityPathNotFound { entity_kind, path } => write!(
            formatter,
            "{} path '{path}' was not found in this workspace",
            entity_kind.as_str()
        ),
        StoreError::RevisionPathNotFound(path) => {
            write!(
                formatter,
                "specification revision path '{path}' was not found"
            )
        }
        StoreError::SpecRevisionNotFound {
            spec_revision_id,
            owner_id,
        } => write!(
            formatter,
            "specification revision '{spec_revision_id}' was not found for owner '{owner_id}'"
        ),
        StoreError::DuplicateCode { parent_id, code } => write!(
            formatter,
            "code '{code}' already exists under parent '{parent_id}'"
        ),
        StoreError::DuplicateOrdinal { parent_id, ordinal } => write!(
            formatter,
            "ordinal {ordinal} already exists under parent '{parent_id}'"
        ),
        StoreError::DuplicateRevision { owner_id, revision } => write!(
            formatter,
            "revision '{revision}' already exists for owner '{owner_id}'"
        ),
        StoreError::DuplicateRepository(repository) => {
            duplicate_repository_error(formatter, repository)
        }
        StoreError::RepositoryMismatch { expected, actual } => write!(
            formatter,
            "repository '{actual}' does not match the project's registered repository '{expected}'"
        ),
        StoreError::CoordinationRunNotFound(run_id) => {
            write!(formatter, "coordination run '{run_id}' was not found")
        }
        StoreError::HandoffNotFound(handoff_id) => {
            write!(formatter, "handoff '{handoff_id}' was not found")
        }
        _ => unreachable!("domain identity errors are routed by format_store_error"),
    }
}

fn format_transition_error(error: &StoreError, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match error {
        StoreError::InvalidHierarchyDependency {
            path,
            dependency_path,
            reason,
        } => {
            write!(formatter, "path '{path}' {reason}")?;
            if let Some(dependency_path) = dependency_path {
                write!(formatter, " (dependency path '{dependency_path}')")?;
            }
            Ok(())
        }
        StoreError::InvalidHierarchyTransition { path, reason }
        | StoreError::InvalidHierarchyFilter { path, reason } => {
            write!(formatter, "path '{path}' {reason}")
        }
        StoreError::InvalidTransition(reason) | StoreError::InvalidFilter(reason) => {
            formatter.write_str(reason)
        }
        StoreError::ArchivedHierarchyEntity { entity_kind, path } => {
            write!(
                formatter,
                "{} path '{path}' is archived",
                entity_kind.as_str()
            )
        }
        StoreError::ArchivedEntity {
            entity_kind,
            entity_id,
        } => {
            write!(
                formatter,
                "{} '{entity_id}' is archived",
                entity_kind.as_str()
            )
        }
        _ => unreachable!("transition errors are routed by format_store_error"),
    }
}

fn format_runtime_error(error: &StoreError, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match error {
        StoreError::NoReadyTask => formatter.write_str("no eligible task is ready to check out"),
        StoreError::WriteContention { attempts } => write!(
            formatter,
            "local Turso write remained busy after {attempts} attempts"
        ),
        StoreError::ClockBeforeEpoch => {
            formatter.write_str("system clock is before the Unix epoch")
        }
        StoreError::ClockOverflow => formatter.write_str("system clock cannot be represented"),
        _ => unreachable!("runtime errors are routed by format_store_error"),
    }
}

fn duplicate_repository_error(formatter: &mut fmt::Formatter<'_>, repository: &str) -> fmt::Result {
    write!(
        formatter,
        "repository '{repository}' is already registered in this workspace"
    )
}

impl std::error::Error for StoreError {}

#[cfg(test)]
mod tests;
