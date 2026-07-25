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
    schema_upgrade::upgrade_schema_seven_to_eight,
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
    last_sequence INTEGER NOT NULL,
    UNIQUE (sequence_id, code)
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
INSERT OR REPLACE INTO telemetry_meta (key, value) VALUES ('schema_version', '8');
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
                "7" => upgrade_schema_seven_to_eight(&database).await?,
                "8" => {}
                _ => {
                    return Err(StoreError::UnsupportedSchema {
                        found,
                        expected: "8",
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
mod tests {
    use turso::Connection;

    use crate::model::{
        AdoptSpecRevisionRequest, CheckInTaskRequest, CheckOutNextTaskRequest,
        CoordinationParticipantInput, CoordinationRunTransition, CoordinationRunsRequest,
        CreateCoordinationRunRequest, CreateCycleRequest, CreateInitiativeRequest,
        CreateProjectRequest, CreateSequenceRequest, EntityKind, EventPayload,
        GitCommitReplacementInput, HandoffStatus, HandoffTransition, IssueHandoffRequest,
        PublishCandidateRequest, PublishSpecRevisionRequest, PurgeWorkspaceRequest,
        RebaseCycleRequest, RecordGitCommitRequest, ReviewCommitsRequest, RevisionOwnerKind,
        SetCoordinationRunStateRequest, SetEntityArchivedRequest, SetHandoffStateRequest,
        SetTaskStateRequest, SupersedeGitCommitRequest, TaskDefinitionInput, TaskStatus,
        TaskTransition, TimelineRequest, UpdateEntityRequest, WorkQueueRequest,
    };

    use super::*;

    fn digest(hex_digit: &str) -> String {
        format!("sha256:{}", hex_digit.repeat(64))
    }

    #[tokio::test]
    async fn schema_eight_upgrade_fresh_database_starts_at_eight() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let connection = store.database.connect().expect("connection");
        let version = scalar_text(
            &connection,
            "SELECT value FROM telemetry_meta WHERE key = 'schema_version'",
            Vec::new(),
        )
        .await
        .expect("schema version");

        assert_eq!(version, "8");
    }

    async fn create_fixture(store: &TelemetryStore, workspace: &str) -> (String, String, String) {
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Agent telemetry".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project");
        let initiative = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-initiative".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project.workspace_sequence,
                    path: "P01/I01".into(),
                    title: "Telemetry".into(),
                }
                .normalize()
                .expect("initiative command"),
            )
            .await
            .expect("initiative");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: initiative.workspace_sequence,
                    revision_path: "P01/I01/V01".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: digest("a"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision");
        store
            .execute(
                &CreateSequenceRequest {
                    command_id: "cmd-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    path: "P01/I01/S01".into(),
                    spec_revision_path: "P01/I01/V01".into(),
                    title: "First sequence".into(),
                }
                .normalize()
                .expect("sequence command"),
            )
            .await
            .expect("sequence");
        ("P01/I01".into(), "P01/I01/V01".into(), "P01/I01/S01".into())
    }

    async fn create_cycle(store: &TelemetryStore, workspace: &str, sequence_id: &str, cursor: i64) {
        store
            .execute(
                &CreateCycleRequest {
                    command_id: "cmd-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: format!("{sequence_id}/C01"),
                    title: "First cycle".into(),
                    tasks: vec![
                        TaskDefinitionInput {
                            path: format!("{sequence_id}/C01/T01"),
                            title: "Model".into(),
                            depends_on: Vec::new(),
                        },
                        TaskDefinitionInput {
                            path: format!("{sequence_id}/C01/T02"),
                            title: "Expose".into(),
                            depends_on: vec![format!("{sequence_id}/C01/T01")],
                        },
                    ],
                }
                .normalize()
                .expect("cycle command"),
            )
            .await
            .expect("cycle");
    }

    async fn create_task_fixture(store: &TelemetryStore, workspace: &str) -> String {
        let (_, _, sequence_id) = create_fixture(store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(store, workspace, &sequence_id, cursor).await;
        store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .projects[0]
            .initiatives[0]
            .sequences[0]
            .cycles[0]
            .tasks[0]
            .path
            .clone()
    }

    #[derive(Debug)]
    struct HierarchyFixture {
        project_id: String,
        initiative_id: String,
        sequence_id: String,
        cycle_id: String,
        task_id: String,
        cursor: i64,
    }

    async fn create_hierarchy_fixture(store: &TelemetryStore, workspace: &str) -> HierarchyFixture {
        let (initiative_id, _, sequence_id) = create_fixture(store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(store, workspace, &sequence_id, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let project = &queue.projects[0];
        let cycle = &project.initiatives[0].sequences[0].cycles[0];
        HierarchyFixture {
            project_id: project.path.clone(),
            initiative_id,
            sequence_id,
            cycle_id: cycle.path.clone(),
            task_id: cycle.tasks[0].path.clone(),
            cursor: queue.as_of_sequence,
        }
    }

    async fn set_archived(
        store: &TelemetryStore,
        workspace: &str,
        cursor: i64,
        _entity_kind: EntityKind,
        entity_id: &str,
        archived: bool,
        command_id: &str,
    ) -> Result<RecordResult, StoreError> {
        store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: command_id.into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: entity_id.into(),
                    archived,
                    reason: if archived {
                        "Pause hierarchy work".into()
                    } else {
                        "Restore hierarchy work".into()
                    },
                }
                .normalize()
                .expect("archive command"),
            )
            .await
    }

    async fn checkout_task(
        store: &TelemetryStore,
        workspace: &str,
        actor_workspace_id: &str,
        command_id: &str,
    ) -> RecordResult {
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        store
            .execute(
                &CheckOutNextTaskRequest {
                    command_id: command_id.into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: Some(actor_workspace_id.into()),
                    expected_workspace_sequence: cursor,
                    scope: None,
                }
                .normalize()
                .expect("check-in command"),
            )
            .await
            .expect("check in")
    }

    fn checkin_task_command(
        workspace: &str,
        task_id: &str,
        actor_workspace_id: &str,
        command_id: &str,
        cursor: i64,
    ) -> Command {
        CheckInTaskRequest {
            command_id: command_id.into(),
            workspace_id: workspace.into(),
            actor_workspace_id: Some(actor_workspace_id.into()),
            expected_workspace_sequence: cursor,
            task_path: task_id.into(),
            note: Some("Coordinator returned the task to pending work".into()),
        }
        .normalize()
        .expect("check-out command")
    }

    #[tokio::test]
    async fn projection_exposes_deterministic_next_task() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;

        let queue = store
            .work_queue(
                &WorkQueueRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    scope: None,
                    include_archived: None,
                }
                .normalize()
                .expect("request"),
            )
            .await
            .expect("queue");

        assert_eq!(queue.ready.len(), 1);
        assert_eq!(queue.next.expect("next").path, "P01/I01/S01/C01/T01");
    }

    #[tokio::test]
    async fn same_command_id_can_create_distinct_events_in_two_workspaces() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let command_id = "cmd-shared-idempotency-key";
        let first = store
            .execute(
                &CreateProjectRequest {
                    command_id: command_id.into(),
                    workspace_id: "/workspace-command-a".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Project A".into(),
                    repository: "/repository-command-a".into(),
                }
                .normalize()
                .expect("first command"),
            )
            .await
            .expect("first workspace event");
        let second = store
            .execute(
                &CreateProjectRequest {
                    command_id: command_id.into(),
                    workspace_id: "/workspace-command-b".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Project B".into(),
                    repository: "/repository-command-b".into(),
                }
                .normalize()
                .expect("second command"),
            )
            .await
            .expect("second workspace event");

        assert_ne!(first.event.event_id, second.event.event_id);
        assert_ne!(first.event.subject_id, second.event.subject_id);
        assert!(first.event.sequence < second.event.sequence);
        assert_eq!(first.workspace_sequence, first.event.sequence);
        assert_eq!(second.workspace_sequence, second.event.sequence);
        assert_eq!(
            store
                .work_queue_for_workspace("/workspace-command-a")
                .await
                .expect("first workspace queue")
                .as_of_sequence,
            first.event.sequence
        );
        assert_eq!(
            store
                .work_queue_for_workspace("/workspace-command-b")
                .await
                .expect("second workspace queue")
                .as_of_sequence,
            second.event.sequence
        );
    }

    #[tokio::test]
    async fn identical_command_id_reuse_in_one_workspace_returns_immutable_original_response() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let command = CreateProjectRequest {
            command_id: "cmd-idempotent".into(),
            workspace_id: "/repo-idempotent".into(),
            actor_workspace_id: None,
            expected_workspace_sequence: 0,
            path: "P01".into(),
            title: "Project".into(),
            repository: "/repo-idempotent".into(),
        }
        .normalize()
        .expect("command");

        let first = store.execute(&command).await.expect("first execution");
        let later = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-later-project".into(),
                    workspace_id: "/repo-idempotent".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: first.workspace_sequence,
                    path: "P02".into(),
                    title: "Later project".into(),
                    repository: "/repo-idempotent-later".into(),
                }
                .normalize()
                .expect("later command"),
            )
            .await
            .expect("later event");
        let second = store.execute(&command).await.expect("replay");

        assert!(later.workspace_sequence > first.workspace_sequence);
        assert_eq!(first.event, second.event);
        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn differing_command_id_reuse_in_one_workspace_is_an_idempotency_conflict() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-idempotency-conflict";
        let first = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-conflict".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Original project".into(),
                    repository: "/original-project".into(),
                }
                .normalize()
                .expect("original command"),
            )
            .await
            .expect("original event");
        let conflicting = CreateProjectRequest {
            command_id: "cmd-conflict".into(),
            workspace_id: workspace.into(),
            actor_workspace_id: None,
            expected_workspace_sequence: first.workspace_sequence,
            path: "P02".into(),
            title: "Different project".into(),
            repository: "/different-project".into(),
        }
        .normalize()
        .expect("conflicting command");

        let error = store
            .execute(&conflicting)
            .await
            .expect_err("different reuse in one workspace must conflict");
        assert!(matches!(&error, StoreError::IdempotencyConflict { .. }));
        assert!(error.to_string().contains("this workspace"));
    }

    #[tokio::test]
    async fn stale_same_workspace_writer_is_rejected() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-stale".into(),
                    workspace_id: "/repo-stale".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Project".into(),
                    repository: "/repo-stale".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("project");
        let first = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-first".into(),
                    workspace_id: "/repo-stale".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project.workspace_sequence,
                    path: "P01/I01".into(),
                    title: "First".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("first");
        store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-second".into(),
                    workspace_id: "/repo-stale".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: first.workspace_sequence,
                    path: "P01/I02".into(),
                    title: "Second".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("second");
        let error = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-third".into(),
                    workspace_id: "/repo-stale".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: first.workspace_sequence,
                    path: "P01/I03".into(),
                    title: "Third".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect_err("stale command");

        assert!(matches!(error, StoreError::StaleWorkspace { .. }));
    }

    #[tokio::test]
    async fn cyclic_task_dependencies_are_rejected() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-cycle-dependency";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        let error = store
            .execute(
                &CreateCycleRequest {
                    command_id: "cmd-cycle-loop".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: format!("{sequence_id}/C01"),
                    title: "Cycle".into(),
                    tasks: vec![
                        TaskDefinitionInput {
                            path: format!("{sequence_id}/C01/T01"),
                            title: "One".into(),
                            depends_on: vec![format!("{sequence_id}/C01/T02")],
                        },
                        TaskDefinitionInput {
                            path: format!("{sequence_id}/C01/T02"),
                            title: "Two".into(),
                            depends_on: vec![format!("{sequence_id}/C01/T01")],
                        },
                    ],
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect_err("dependency cycle");

        assert!(matches!(
            error,
            StoreError::InvalidHierarchyDependency { path, .. }
                if path == format!("{sequence_id}/C01")
        ));
    }

    #[tokio::test]
    async fn create_cycle_allows_forward_same_cycle_dependency() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-forward-dependency";
        let (_, _, sequence_path) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        store
            .execute(
                &CreateCycleRequest {
                    command_id: "cmd-forward-dependency".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: format!("{sequence_path}/C01"),
                    title: "Forward dependency".into(),
                    tasks: vec![
                        TaskDefinitionInput {
                            path: format!("{sequence_path}/C01/T01"),
                            title: "Depends on later task".into(),
                            depends_on: vec![format!("{sequence_path}/C01/T02")],
                        },
                        TaskDefinitionInput {
                            path: format!("{sequence_path}/C01/T02"),
                            title: "Prerequisite".into(),
                            depends_on: Vec::new(),
                        },
                    ],
                }
                .normalize()
                .expect("cycle command"),
            )
            .await
            .expect("cycle");

        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
        assert_eq!(tasks[0].depends_on, ["P01/I01/S01/C01/T02"]);
        assert_eq!(queue.next.expect("next task").path, "P01/I01/S01/C01/T02");
    }

    #[tokio::test]
    async fn dependency_schema_and_audit_reject_cross_cycle_edges() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-dependency-boundary";
        let (_, _, sequence_path) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_path, cursor).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        store
            .execute(
                &CreateCycleRequest {
                    command_id: "cmd-second-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: format!("{sequence_path}/C02"),
                    title: "Second cycle".into(),
                    tasks: vec![TaskDefinitionInput {
                        path: format!("{sequence_path}/C02/T01"),
                        title: "Second-cycle task".into(),
                        depends_on: Vec::new(),
                    }],
                }
                .normalize()
                .expect("second cycle command"),
            )
            .await
            .expect("second cycle");
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let source = queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0]
            .entity_id
            .clone();
        let dependency = queue.projects[0].initiatives[0].sequences[0].cycles[1].tasks[0]
            .entity_id
            .clone();
        let connection = store.database.connect().expect("connection");
        let rejected = connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![Value::Text(source.clone()), Value::Text(dependency.clone())],
            )
            .await;
        assert!(rejected.is_err(), "schema accepted a cross-cycle edge");

        connection
            .execute_batch("DROP TRIGGER coordination_task_dependencies_same_cycle;")
            .await
            .expect("drop trigger for corruption probe");
        connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![Value::Text(source), Value::Text(dependency)],
            )
            .await
            .expect("inject raw projection corruption");
        assert!(matches!(
            audit_dependency_projection(&connection).await,
            Err(StoreError::CorruptProjection(_))
        ));
    }

    #[tokio::test]
    async fn dependency_schema_and_audit_reject_same_cycle_cycles() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-dependency-cycle";
        let (_, _, sequence_path) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_path, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
        let source = tasks[0].entity_id.clone();
        let dependency = tasks[1].entity_id.clone();
        let connection = store.database.connect().expect("connection");

        let rejected = connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![
                    Value::Text(source.clone()),
                    Value::Text(dependency.clone()),
                ],
            )
            .await;
        assert!(
            rejected.is_err(),
            "schema accepted a same-cycle dependency graph cycle"
        );

        connection
            .execute_batch("DROP TRIGGER coordination_task_dependencies_acyclic;")
            .await
            .expect("drop trigger for corruption probe");
        connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![Value::Text(source), Value::Text(dependency)],
            )
            .await
            .expect("inject cyclic dependency corruption");
        assert!(matches!(
            audit_dependency_projection(&connection).await,
            Err(StoreError::CorruptProjection(message))
                if message == "task dependency graph contains a cycle"
        ));
    }

    #[tokio::test]
    async fn entity_path_change_preserves_code_ordinal_invariants() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reorder";
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-reorder".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Project".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("project");
        let first = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-i1".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project.workspace_sequence,
                    path: "P01/I01".into(),
                    title: "First".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("first");
        let second = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-i2".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: first.workspace_sequence,
                    path: "P01/I02".into(),
                    title: "Second".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("second");
        store
            .execute(
                &UpdateEntityRequest {
                    command_id: "cmd-reorder".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: second.workspace_sequence,
                    path: "P01/I01".into(),
                    new_path: Some("P01/I03".into()),
                    title: None,
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("reorder");

        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        assert_eq!(queue.projects[0].initiatives[0].code, "I02");
        assert_eq!(queue.projects[0].initiatives[0].path, "P01/I02");
        assert_eq!(queue.projects[0].initiatives[0].ordinal, 2);
        assert_eq!(queue.projects[0].initiatives[1].code, "I03");
        assert_eq!(queue.projects[0].initiatives[1].path, "P01/I03");
        assert_eq!(queue.projects[0].initiatives[1].ordinal, 3);
    }

    #[tokio::test]
    async fn rebase_keeps_cycle_identity() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-rebase";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let before = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let cycle_id = before.projects[0].initiatives[0].sequences[0].cycles[0]
            .entity_id
            .clone();
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-revision-2".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: before.as_of_sequence,
                    revision_path: "P01/I01/V02".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision");
        store
            .execute(
                &RebaseCycleRequest {
                    command_id: "cmd-rebase".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    cycle_path: "P01/I01/S01/C01".into(),
                    spec_revision_path: "P01/I01/V02".into(),
                    reason: "Requirements changed".into(),
                }
                .normalize()
                .expect("rebase command"),
            )
            .await
            .expect("rebase");

        let after = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let cycle = &after.projects[0].initiatives[0].sequences[0].cycles[0];
        assert_eq!(cycle.entity_id, cycle_id);
        assert_eq!(cycle.spec_revision.revision, "V02");
    }

    #[tokio::test]
    async fn sequence_can_be_created_with_a_same_project_project_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-create-sequence-project-revision";
        create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-project-revision-for-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    revision_path: "P01/V01".into(),
                    artifact_uri: "plans/specs/P01.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("project revision");

        store
            .execute(
                &CreateSequenceRequest {
                    command_id: "cmd-sequence-project-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    path: "P01/I01/S02".into(),
                    spec_revision_path: "P01/V01".into(),
                    title: "Project sequence".into(),
                }
                .normalize()
                .expect("sequence command"),
            )
            .await
            .expect("sequence using project revision");

        let after = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let adopted_revision = &after.projects[0].initiatives[0].sequences[1].adopted_spec_revision;
        assert_eq!(adopted_revision.owner_kind, RevisionOwnerKind::Project);
        assert_eq!(adopted_revision.owner_path, "P01");
    }

    #[tokio::test]
    async fn sequence_can_adopt_a_same_project_project_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-adopt-project-revision";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-project-revision-for-adoption".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    revision_path: "P01/V01".into(),
                    artifact_uri: "plans/specs/P01.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("project revision");

        store
            .execute(
                &AdoptSpecRevisionRequest {
                    command_id: "cmd-adopt-project-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    sequence_path: sequence_id,
                    spec_revision_path: "P01/V01".into(),
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect("adopt project revision");

        let after = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let adopted_revision = &after.projects[0].initiatives[0].sequences[0].adopted_spec_revision;
        assert_eq!(adopted_revision.owner_kind, RevisionOwnerKind::Project);
        assert_eq!(adopted_revision.owner_path, "P01");
    }

    #[tokio::test]
    async fn incomplete_cycle_can_rebase_to_a_same_project_project_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-rebase-project-revision";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let cycle_id = queue.projects[0].initiatives[0].sequences[0].cycles[0]
            .entity_id
            .clone();
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-project-revision-for-rebase".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    revision_path: "P01/V01".into(),
                    artifact_uri: "plans/specs/P01.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("project revision");

        store
            .execute(
                &RebaseCycleRequest {
                    command_id: "cmd-rebase-project-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    cycle_path: "P01/I01/S01/C01".into(),
                    spec_revision_path: "P01/V01".into(),
                    reason: "Project requirements changed".into(),
                }
                .normalize()
                .expect("rebase command"),
            )
            .await
            .expect("rebase to project revision");

        let after = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let cycle = &after.projects[0].initiatives[0].sequences[0].cycles[0];
        assert_eq!(cycle.entity_id, cycle_id);
        assert_eq!(cycle.spec_revision.owner_kind, RevisionOwnerKind::Project);
        assert_eq!(cycle.spec_revision.owner_path, "P01");
    }

    #[tokio::test]
    async fn sequence_rejects_a_project_revision_owned_by_another_project() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reject-other-project-revision";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let other_project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-other-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    path: "P02".into(),
                    title: "Other project".into(),
                    repository: "/other-project".into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("other project");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-other-project-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: other_project.workspace_sequence,
                    revision_path: "P02/V01".into(),
                    artifact_uri: "plans/specs/P02.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("other project revision");

        let error = store
            .execute(
                &AdoptSpecRevisionRequest {
                    command_id: "cmd-adopt-other-project-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    sequence_path: sequence_id,
                    spec_revision_path: "P02/V01".into(),
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect_err("revision from another project");

        assert!(matches!(error, StoreError::SpecRevisionNotFound { .. }));
    }

    #[tokio::test]
    async fn sequence_rejects_a_revision_owned_by_a_sibling_initiative() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reject-sibling-initiative-revision";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let sibling = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-sibling-initiative".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    path: "P01/I02".into(),
                    title: "Sibling initiative".into(),
                }
                .normalize()
                .expect("initiative command"),
            )
            .await
            .expect("sibling initiative");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-sibling-initiative-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: sibling.workspace_sequence,
                    revision_path: "P01/I02/V01".into(),
                    artifact_uri: "plans/specs/I02.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("sibling revision");

        let error = store
            .execute(
                &AdoptSpecRevisionRequest {
                    command_id: "cmd-adopt-sibling-initiative-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    sequence_path: sequence_id,
                    spec_revision_path: "P01/I02/V01".into(),
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect_err("revision from sibling initiative");

        assert!(matches!(error, StoreError::SpecRevisionNotFound { .. }));
    }

    #[tokio::test]
    async fn archived_sequence_cannot_adopt_a_spec_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-adopt-archived-sequence";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-adopt-archived-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    revision_path: "P01/I01/V02".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision");
        let archived = store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: "cmd-archive-sequence-before-adopt".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    path: sequence_id.clone(),
                    archived: true,
                    reason: "Sequence paused".into(),
                }
                .normalize()
                .expect("archive command"),
            )
            .await
            .expect("archive sequence");

        let error = store
            .execute(
                &AdoptSpecRevisionRequest {
                    command_id: "cmd-adopt-on-archived-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    sequence_path: sequence_id.clone(),
                    spec_revision_path: "P01/I01/V02".into(),
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect_err("archived sequence adoption");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Sequence,
                path,
            } if path == sequence_id
        ));
    }

    #[tokio::test]
    async fn archived_cycle_cannot_rebase_to_a_spec_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-rebase-archived-cycle";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-rebase-archived-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    revision_path: "P01/I01/V02".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: digest("b"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision");
        let archived = store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: "cmd-archive-cycle-before-rebase".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    path: "P01/I01/S01/C01".into(),
                    archived: true,
                    reason: "Cycle paused".into(),
                }
                .normalize()
                .expect("archive command"),
            )
            .await
            .expect("archive cycle");

        let error = store
            .execute(
                &RebaseCycleRequest {
                    command_id: "cmd-rebase-on-archived-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    cycle_path: "P01/I01/S01/C01".into(),
                    spec_revision_path: "P01/I01/V02".into(),
                    reason: "Requirements changed".into(),
                }
                .normalize()
                .expect("rebase command"),
            )
            .await
            .expect_err("archived cycle rebase");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Cycle,
                path,
            } if path == "P01/I01/S01/C01"
        ));
    }

    #[tokio::test]
    async fn archived_target_cannot_be_updated_and_diagnostic_names_its_kind_and_path() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-update-archived-target";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Task,
            &fixture.task_id,
            true,
            "cmd-archive-update-target",
        )
        .await
        .expect("archive task");

        let error = store
            .execute(
                &UpdateEntityRequest {
                    command_id: "cmd-update-archived-target".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    path: fixture.task_id.clone(),
                    new_path: None,
                    title: Some("Updated title".into()),
                }
                .normalize()
                .expect("update command"),
            )
            .await
            .expect_err("update archived task");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Task,
                path,
            } if path == fixture.task_id
        ));
    }

    #[tokio::test]
    async fn entity_under_archived_ancestor_cannot_be_updated_and_names_that_ancestor() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-update-archived-ancestor";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Sequence,
            &fixture.sequence_id,
            true,
            "cmd-archive-update-ancestor",
        )
        .await
        .expect("archive sequence");

        let error = store
            .execute(
                &UpdateEntityRequest {
                    command_id: "cmd-update-under-archived-ancestor".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    path: fixture.task_id,
                    new_path: None,
                    title: Some("Updated title".into()),
                }
                .normalize()
                .expect("update command"),
            )
            .await
            .expect_err("update under archived sequence");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Sequence,
                path,
            } if path == fixture.sequence_id
        ));
    }

    #[tokio::test]
    async fn archived_target_rejects_commit_attribution_with_exact_diagnostic() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-commit-archived-target";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Task,
            &fixture.task_id,
            true,
            "cmd-archive-commit-target",
        )
        .await
        .expect("archive task");

        let error = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-commit-archived-target".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    target_path: fixture.task_id.clone(),
                    repository: workspace.into(),
                    commit_sha: "3333333333333333333333333333333333333333".into(),
                }
                .normalize()
                .expect("commit command"),
            )
            .await
            .expect_err("commit attribution to archived task");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Task,
                path,
            } if path == fixture.task_id
        ));
    }

    #[tokio::test]
    async fn archived_ancestor_rejects_descendant_commit_attribution_with_exact_diagnostic() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-commit-archived-ancestor";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Cycle,
            &fixture.cycle_id,
            true,
            "cmd-archive-commit-ancestor",
        )
        .await
        .expect("archive cycle");

        let error = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-commit-under-archived-ancestor".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    target_path: fixture.task_id,
                    repository: workspace.into(),
                    commit_sha: "4444444444444444444444444444444444444444".into(),
                }
                .normalize()
                .expect("commit command"),
            )
            .await
            .expect_err("commit attribution under archived cycle");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Cycle,
                path,
            } if path == fixture.cycle_id
        ));
    }

    #[tokio::test]
    async fn archived_hierarchy_requires_parent_first_restoration() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-restore-order";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let cycle_archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Cycle,
            &fixture.cycle_id,
            true,
            "cmd-archive-cycle-for-restore",
        )
        .await
        .expect("archive cycle");
        let sequence_archived = set_archived(
            &store,
            workspace,
            cycle_archived.workspace_sequence,
            EntityKind::Sequence,
            &fixture.sequence_id,
            true,
            "cmd-archive-sequence-for-restore",
        )
        .await
        .expect("archive sequence");

        let error = set_archived(
            &store,
            workspace,
            sequence_archived.workspace_sequence,
            EntityKind::Cycle,
            &fixture.cycle_id,
            false,
            "cmd-restore-cycle-too-early",
        )
        .await
        .expect_err("restore child beneath archived ancestor");
        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Sequence,
                path,
            } if path == fixture.sequence_id
        ));

        let sequence_restored = set_archived(
            &store,
            workspace,
            sequence_archived.workspace_sequence,
            EntityKind::Sequence,
            &fixture.sequence_id,
            false,
            "cmd-restore-sequence-first",
        )
        .await
        .expect("restore sequence");
        set_archived(
            &store,
            workspace,
            sequence_restored.workspace_sequence,
            EntityKind::Cycle,
            &fixture.cycle_id,
            false,
            "cmd-restore-cycle-second",
        )
        .await
        .expect("restore cycle");
    }

    #[tokio::test]
    async fn checkout_semantics_scope_under_archived_project_reports_ancestor() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-check-in-filter-archived-ancestor";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Project,
            &fixture.project_id,
            true,
            "cmd-archive-project-before-filtered-check-in",
        )
        .await
        .expect("archive project");

        let error = store
            .execute(
                &CheckOutNextTaskRequest {
                    command_id: "cmd-check-in-under-archived-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: archived.workspace_sequence,
                    scope: Some(fixture.initiative_id),
                }
                .normalize()
                .expect("check-in command"),
            )
            .await
            .expect_err("check in filtered beneath archived project");

        assert!(matches!(
            error,
            StoreError::ArchivedHierarchyEntity {
                entity_kind: EntityKind::Project,
                path,
            } if path == fixture.project_id
        ));
    }

    #[tokio::test]
    async fn historical_commits_remain_readable_after_their_entity_is_archived() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-read-archived-commits";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let recorded = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-record-before-archive".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: fixture.cursor,
                    target_path: fixture.task_id.clone(),
                    repository: workspace.into(),
                    commit_sha: "5555555555555555555555555555555555555555".into(),
                }
                .normalize()
                .expect("commit command"),
            )
            .await
            .expect("record commit");
        set_archived(
            &store,
            workspace,
            recorded.workspace_sequence,
            EntityKind::Task,
            &fixture.task_id,
            true,
            "cmd-archive-recorded-task",
        )
        .await
        .expect("archive task");

        let review = store
            .review_commits(
                &ReviewCommitsRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    target_path: fixture.task_id,
                }
                .normalize()
                .expect("review request"),
            )
            .await
            .expect("historical review commits");
        assert_eq!(review.recursive_git_commits.len(), 1);
        assert_eq!(
            review.recursive_git_commits[0].commit_sha,
            "5555555555555555555555555555555555555555"
        );
    }

    #[tokio::test]
    async fn review_commits_roll_up_each_hierarchy_level() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-review";
        let (initiative_id, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let project_id = queue.projects[0].path.clone();
        let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
        let cycle_id = cycle.path.clone();
        let task_id = cycle.tasks[0].path.clone();

        let task_commit = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-task-commit".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    target_path: task_id.clone(),
                    repository: workspace.into(),
                    commit_sha: "1111111111111111111111111111111111111111".into(),
                }
                .normalize()
                .expect("task commit command"),
            )
            .await
            .expect("task commit");
        store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-cycle-commit".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: task_commit.workspace_sequence,
                    target_path: cycle_id.clone(),
                    repository: workspace.into(),
                    commit_sha: "2222222222222222222222222222222222222222".into(),
                }
                .normalize()
                .expect("cycle commit command"),
            )
            .await
            .expect("cycle commit");

        for (target_path, expected) in [
            (task_id, 1),
            (cycle_id, 2),
            (sequence_id, 2),
            (initiative_id, 2),
            (project_id, 2),
        ] {
            let review = store
                .review_commits(
                    &ReviewCommitsRequest {
                        workspace_id: workspace.into(),
                        format: None,
                        target_path,
                    }
                    .normalize()
                    .expect("review request"),
                )
                .await
                .expect("review commits");
            assert_eq!(review.recursive_git_commits.len(), expected);
        }

        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let project = &queue.projects[0];
        let initiative = &project.initiatives[0];
        let sequence = &initiative.sequences[0];
        let cycle = &sequence.cycles[0];
        assert!(project.direct_git_commits.is_empty());
        assert!(initiative.direct_git_commits.is_empty());
        assert!(sequence.direct_git_commits.is_empty());
        assert_eq!(cycle.direct_git_commits.len(), 1);
        assert_eq!(cycle.tasks[0].direct_git_commits.len(), 1);
    }

    #[tokio::test]
    async fn task_attribution_then_cycle_attribution_of_same_sha_is_rejected() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-unique-commit";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
        let cycle_internal_id = cycle.entity_id.clone();
        let cycle_id = cycle.path.clone();
        let task_id = cycle.tasks[0].path.clone();
        let shared_sha = "1111111111111111111111111111111111111111";

        let task_commit = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-unique-task-commit".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    target_path: task_id,
                    repository: workspace.into(),
                    commit_sha: shared_sha.into(),
                }
                .normalize()
                .expect("task commit command"),
            )
            .await
            .expect("task commit");
        let error = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-duplicate-cycle-commit".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: task_commit.workspace_sequence,
                    target_path: cycle_id.clone(),
                    repository: workspace.into(),
                    commit_sha: shared_sha.into(),
                }
                .normalize()
                .expect("cycle commit command"),
            )
            .await
            .expect_err("duplicate attribution");
        assert!(matches!(
            error,
            StoreError::InvalidHierarchyTransition { path, .. } if path == cycle_id
        ));

        store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-rebased-cycle-commit".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: task_commit.workspace_sequence,
                    target_path: cycle_id,
                    repository: workspace.into(),
                    commit_sha: "2222222222222222222222222222222222222222".into(),
                }
                .normalize()
                .expect("rebased cycle commit command"),
            )
            .await
            .expect("distinct rebased commit");

        let connection = store.database.connect().expect("connection");
        let schema_duplicate = connection
            .execute(
                "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(cycle_internal_id),
                    Value::Text(workspace.into()),
                    Value::Text("cycle".into()),
                    Value::Text(workspace.into()),
                    Value::Text(shared_sha.into()),
                    Value::Text("schema-probe".into()),
                    Value::Integer(task_commit.workspace_sequence + 2),
                ],
            )
            .await;
        assert!(
            schema_duplicate.is_err(),
            "schema must reject duplicate attribution"
        );
    }

    #[tokio::test]
    async fn git_commit_supersession_replaces_moves_and_retires_current_attribution() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-correct-attribution";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let wrong_sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let corrected_sha = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

        let recorded = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-record-wrong-sha".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: fixture.cursor,
                    target_path: fixture.task_id.clone(),
                    repository: workspace.into(),
                    commit_sha: wrong_sha.into(),
                }
                .normalize()
                .expect("record command"),
            )
            .await
            .expect("record wrong attribution");
        let corrected_request = SupersedeGitCommitRequest {
            command_id: "cmd-correct-sha".into(),
            workspace_id: workspace.into(),
            actor_workspace_id: Some("/coordinator-crate".into()),
            expected_workspace_sequence: recorded.workspace_sequence,
            repository: workspace.into(),
            commit_sha: wrong_sha.into(),
            replacement: Some(GitCommitReplacementInput {
                target_path: fixture.task_id.clone(),
                commit_sha: corrected_sha.into(),
            }),
            reason: "The agent reported the pre-commit object ID".into(),
        };
        let corrected = store
            .execute(
                &corrected_request
                    .clone()
                    .normalize()
                    .expect("correction command"),
            )
            .await
            .expect("correct attribution");
        assert!(matches!(
            &corrected.event.payload,
            EventPayload::GitCommitSuperseded {
                previous,
                replacement: Some(replacement),
                reason,
            } if previous.entity_kind == EntityKind::Task
                && previous.commit.commit_sha == wrong_sha
                && replacement.entity_kind == EntityKind::Task
                && replacement.commit.commit_sha == corrected_sha
                && reason == "The agent reported the pre-commit object ID"
        ));

        let replayed = store
            .execute(
                &corrected_request
                    .normalize()
                    .expect("replayed correction command"),
            )
            .await
            .expect("replay correction");
        assert_eq!(replayed.event.event_id, corrected.event.event_id);
        assert_eq!(replayed.workspace_sequence, corrected.workspace_sequence);

        assert_corrected_task_attribution(&store, workspace, &fixture.task_id, corrected_sha).await;

        let moved_sequence = move_git_attribution_and_rebuild(
            &store,
            workspace,
            &fixture,
            corrected_sha,
            corrected.workspace_sequence,
        )
        .await;
        retire_git_attribution(
            &store,
            workspace,
            fixture.cycle_id,
            corrected_sha,
            moved_sequence,
        )
        .await;
    }

    async fn assert_corrected_task_attribution(
        store: &TelemetryStore,
        workspace: &str,
        task_id: &str,
        corrected_sha: &str,
    ) {
        let task_review = store
            .review_commits(
                &ReviewCommitsRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    target_path: task_id.into(),
                }
                .normalize()
                .expect("task review request"),
            )
            .await
            .expect("task review");
        assert_eq!(task_review.recursive_git_commits.len(), 1);
        assert_eq!(
            task_review.recursive_git_commits[0].commit_sha,
            corrected_sha
        );
        assert_eq!(
            task_review.recursive_git_commits[0].recorded_by_workspace_id,
            "/coordinator-crate"
        );
    }

    async fn move_git_attribution_and_rebuild(
        store: &TelemetryStore,
        workspace: &str,
        fixture: &HierarchyFixture,
        corrected_sha: &str,
        expected_workspace_sequence: i64,
    ) -> i64 {
        let moved = store
            .execute(
                &SupersedeGitCommitRequest {
                    command_id: "cmd-move-corrected-sha".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence,
                    repository: workspace.into(),
                    commit_sha: corrected_sha.into(),
                    replacement: Some(GitCommitReplacementInput {
                        target_path: fixture.cycle_id.clone(),
                        commit_sha: corrected_sha.into(),
                    }),
                    reason: "The commit belongs to the cycle integration span".into(),
                }
                .normalize()
                .expect("move command"),
            )
            .await
            .expect("move attribution");
        let connection = store.database.connect().expect("connection");
        connection
            .execute(
                "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("invalidate projection cursor");
        drop(connection);
        rebuild_projection_if_needed(&store.database)
            .await
            .expect("rebuild projection");
        let task_review = store
            .review_commits(
                &ReviewCommitsRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    target_path: fixture.task_id.clone(),
                }
                .normalize()
                .expect("task review request"),
            )
            .await
            .expect("task review");
        assert!(task_review.recursive_git_commits.is_empty());
        let cycle_review = store
            .review_commits(
                &ReviewCommitsRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    target_path: fixture.cycle_id.clone(),
                }
                .normalize()
                .expect("cycle review request"),
            )
            .await
            .expect("cycle review");
        assert_eq!(cycle_review.recursive_git_commits.len(), 1);
        assert_eq!(
            cycle_review.recursive_git_commits[0].commit_sha,
            corrected_sha
        );
        assert_eq!(
            cycle_review.recursive_git_commits[0].attributed_entity_kind,
            EntityKind::Cycle
        );
        moved.workspace_sequence
    }

    async fn retire_git_attribution(
        store: &TelemetryStore,
        workspace: &str,
        cycle_id: String,
        corrected_sha: &str,
        expected_workspace_sequence: i64,
    ) {
        let retired = store
            .execute(
                &SupersedeGitCommitRequest {
                    command_id: "cmd-retire-corrected-sha".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence,
                    repository: workspace.into(),
                    commit_sha: corrected_sha.into(),
                    replacement: None,
                    reason: "The commit is outside the reviewed cycle range".into(),
                }
                .normalize()
                .expect("retire command"),
            )
            .await
            .expect("retire attribution");
        let cycle_review = store
            .review_commits(
                &ReviewCommitsRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    target_path: cycle_id,
                }
                .normalize()
                .expect("cycle review request"),
            )
            .await
            .expect("cycle review");
        assert!(cycle_review.recursive_git_commits.is_empty());
        let timeline = store
            .timeline(
                &TimelineRequest {
                    workspace_id: workspace.into(),
                    format: None,
                    subject_path: None,
                    limit: Some(100),
                }
                .normalize()
                .expect("timeline request"),
            )
            .await
            .expect("timeline");
        let corrections = timeline
            .iter()
            .filter(|event| matches!(&event.payload, EventPayload::GitCommitSuperseded { .. }))
            .count();
        assert_eq!(corrections, 3);
        assert_eq!(
            retired.workspace_sequence,
            timeline.last().expect("last event").sequence
        );
    }

    #[tokio::test]
    async fn git_commit_supersession_rejects_missing_and_noop_attributions() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reject-correction";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let sha = "cccccccccccccccccccccccccccccccccccccccc";

        let missing = store
            .execute(
                &SupersedeGitCommitRequest {
                    command_id: "cmd-correct-missing-sha".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: fixture.cursor,
                    repository: workspace.into(),
                    commit_sha: sha.into(),
                    replacement: None,
                    reason: "Remove bad attribution".into(),
                }
                .normalize()
                .expect("missing correction command"),
            )
            .await
            .expect_err("missing attribution");
        assert!(
            matches!(missing, StoreError::InvalidTransition(message) if message.contains("no current attribution"))
        );

        let recorded = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-record-before-noop".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: fixture.cursor,
                    target_path: fixture.task_id.clone(),
                    repository: workspace.into(),
                    commit_sha: sha.into(),
                }
                .normalize()
                .expect("record command"),
            )
            .await
            .expect("record attribution");
        let noop = store
            .execute(
                &SupersedeGitCommitRequest {
                    command_id: "cmd-noop-correction".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: recorded.workspace_sequence,
                    repository: workspace.into(),
                    commit_sha: sha.into(),
                    replacement: Some(GitCommitReplacementInput {
                        target_path: fixture.task_id,
                        commit_sha: sha.into(),
                    }),
                    reason: "No actual change".into(),
                }
                .normalize()
                .expect("no-op correction command"),
            )
            .await
            .expect_err("no-op attribution correction");
        assert!(matches!(
            noop,
            StoreError::InvalidHierarchyTransition { path, reason }
                if path == "P01/I01/S01/C01/T01" && reason.contains("must change")
        ));
    }

    #[tokio::test]
    async fn shared_workspace_supports_multi_project_coordination() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/shared-coordination";
        let (cursor, owner_id, producer_id) =
            create_shared_coordination_projects(&store, workspace).await;
        let (cursor, handoff_id) =
            create_active_coordination_handoff(&store, workspace, cursor, &owner_id, &producer_id)
                .await;
        publish_and_integrate_candidate(&store, workspace, cursor, handoff_id).await;

        let projection = store
            .coordination_runs(
                &CoordinationRunsRequest {
                    workspace_id: Some(workspace.into()),
                    format: None,
                    owner_project_path: None,
                    include_terminal: Some(true),
                }
                .normalize()
                .expect("runs request"),
            )
            .await
            .expect("runs");
        assert_eq!(projection.runs.len(), 1);
        assert_eq!(projection.runs[0].participants[0].role, "owner");
        assert_eq!(
            projection.runs[0].handoffs[0].status,
            HandoffStatus::Integrated
        );
        assert_eq!(projection.runs[0].handoffs[0].candidates.len(), 1);
        assert_eq!(
            projection.runs[0].handoffs[0].candidates[0].project_path,
            producer_id
        );
    }

    async fn create_shared_coordination_projects(
        store: &TelemetryStore,
        workspace: &str,
    ) -> (i64, String, String) {
        let project_a = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-a".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Project A".into(),
                    repository: "/repo-a".into(),
                }
                .normalize()
                .expect("project A command"),
            )
            .await
            .expect("project A");
        let project_b = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-b".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project_a.workspace_sequence,
                    path: "P02".into(),
                    title: "Project B".into(),
                    repository: "/repo-b".into(),
                }
                .normalize()
                .expect("project B command"),
            )
            .await
            .expect("project B");
        (
            project_b.workspace_sequence,
            "P01".to_owned(),
            "P02".to_owned(),
        )
    }

    async fn create_active_coordination_handoff(
        store: &TelemetryStore,
        workspace: &str,
        expected_workspace_sequence: i64,
        owner_id: &str,
        producer_id: &str,
    ) -> (i64, String) {
        let run = store
            .execute(
                &CreateCoordinationRunRequest {
                    command_id: "cmd-run".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence,
                    owner_project_path: owner_id.into(),
                    code: "R01".into(),
                    ordinal: 1,
                    title: "Joint optimization".into(),
                    kind: "intercrate_optimization".into(),
                    participants: vec![
                        CoordinationParticipantInput {
                            project_path: producer_id.into(),
                            ordinal: 2,
                            role: "producer".into(),
                        },
                        CoordinationParticipantInput {
                            project_path: owner_id.into(),
                            ordinal: 1,
                            role: "owner".into(),
                        },
                    ],
                }
                .normalize()
                .expect("run command"),
            )
            .await
            .expect("run");
        let run_id = run.event.subject.clone();
        let active = store
            .execute(
                &SetCoordinationRunStateRequest {
                    command_id: "cmd-run-active".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: run.workspace_sequence,
                    run_id: run_id.clone(),
                    transition: CoordinationRunTransition::Activate,
                    note: None,
                }
                .normalize()
                .expect("activate command"),
            )
            .await
            .expect("activate");
        let handoff = store
            .execute(
                &IssueHandoffRequest {
                    command_id: "cmd-handoff".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: active.workspace_sequence,
                    run_id,
                    issuer_project_path: owner_id.into(),
                    recipient_project_path: producer_id.into(),
                    code: "H01".into(),
                    ordinal: 1,
                    objective: "Publish the optimized crate candidate".into(),
                }
                .normalize()
                .expect("handoff command"),
            )
            .await
            .expect("handoff");
        (handoff.workspace_sequence, handoff.event.subject)
    }

    async fn publish_and_integrate_candidate(
        store: &TelemetryStore,
        workspace: &str,
        expected_workspace_sequence: i64,
        handoff_id: String,
    ) {
        let candidate = store
            .execute(
                &PublishCandidateRequest {
                    command_id: "cmd-candidate".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence,
                    handoff_id: handoff_id.clone(),
                    repository: "/repo-b".into(),
                    commit_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                    report_uri: "plans/reviews/R01/H01.md".into(),
                    report_digest: digest("c"),
                }
                .normalize()
                .expect("candidate command"),
            )
            .await
            .expect("candidate");
        let accepted = store
            .execute(
                &SetHandoffStateRequest {
                    command_id: "cmd-accept".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: candidate.workspace_sequence,
                    handoff_id: handoff_id.clone(),
                    transition: HandoffTransition::Accept,
                    note: None,
                }
                .normalize()
                .expect("accept command"),
            )
            .await
            .expect("accept");
        store
            .execute(
                &SetHandoffStateRequest {
                    command_id: "cmd-integrate".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: accepted.workspace_sequence,
                    handoff_id,
                    transition: HandoffTransition::Integrate,
                    note: None,
                }
                .normalize()
                .expect("integrate command"),
            )
            .await
            .expect("integrate");
    }

    #[tokio::test]
    async fn coordination_run_projection_filters_cross_workspace_corruption_at_every_loader() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/projection-workspace";
        let foreign_workspace = "/foreign-projection-workspace";
        let (owner_project_id, foreign_project_id) =
            create_projection_workspace_projects(&store, workspace, foreign_workspace).await;
        let ids = ProjectionCorruptionKeys::new();
        let connection = store.database.connect().expect("connection");
        insert_run_participant_corruption(
            &connection,
            workspace,
            &owner_project_id,
            &foreign_project_id,
            &ids,
        )
        .await;
        insert_handoff_candidate_corruption(
            &connection,
            workspace,
            foreign_workspace,
            &owner_project_id,
            &foreign_project_id,
            &ids,
        )
        .await;

        let scoped = store
            .coordination_runs(
                &CoordinationRunsRequest {
                    workspace_id: Some(workspace.into()),
                    format: None,
                    owner_project_path: None,
                    include_terminal: Some(true),
                }
                .normalize()
                .expect("scoped runs request"),
            )
            .await
            .expect("scoped runs");
        assert_eq!(scoped.runs.len(), 1);
        assert_eq!(scoped.runs[0].run_id, ids.run);
        assert_eq!(scoped.runs[0].participants.len(), 1);
        assert_eq!(scoped.runs[0].participants[0].project_path, "P01");
        assert_eq!(scoped.runs[0].handoffs.len(), 1);
        assert_eq!(scoped.runs[0].handoffs[0].handoff_id, ids.handoff);
        assert_eq!(scoped.runs[0].handoffs[0].candidates.len(), 1);
        assert_eq!(
            scoped.runs[0].handoffs[0].candidates[0].candidate_id,
            ids.candidate
        );

        let all_workspaces = store.coordination_runs_all().await.expect("all runs");
        assert_eq!(all_workspaces.len(), 1);
        assert_eq!(all_workspaces[0], scoped.runs[0]);
    }

    struct ProjectionCorruptionKeys {
        run: String,
        foreign_owner_run: String,
        handoff: String,
        foreign_handoff: String,
        candidate: String,
        foreign_candidate: String,
    }

    impl ProjectionCorruptionKeys {
        fn new() -> Self {
            Self {
                run: Uuid::now_v7().to_string(),
                foreign_owner_run: Uuid::now_v7().to_string(),
                handoff: Uuid::now_v7().to_string(),
                foreign_handoff: Uuid::now_v7().to_string(),
                candidate: Uuid::now_v7().to_string(),
                foreign_candidate: Uuid::now_v7().to_string(),
            }
        }
    }

    async fn create_projection_workspace_projects(
        store: &TelemetryStore,
        workspace: &str,
        foreign_workspace: &str,
    ) -> (String, String) {
        let owner = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-projection-owner".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Projection owner".into(),
                    repository: "/projection-owner".into(),
                }
                .normalize()
                .expect("owner command"),
            )
            .await
            .expect("owner project");
        let foreign = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-projection-foreign".into(),
                    workspace_id: foreign_workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Foreign projection project".into(),
                    repository: "/projection-foreign".into(),
                }
                .normalize()
                .expect("foreign command"),
            )
            .await
            .expect("foreign project");
        (owner.event.subject_id, foreign.event.subject_id)
    }

    async fn insert_run_participant_corruption(
        connection: &Connection,
        workspace: &str,
        owner_project_id: &str,
        foreign_project_id: &str,
        ids: &ProjectionCorruptionKeys,
    ) {
        connection
            .execute(
                "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, 'R01', 1, 'Valid run', 'test', 'active', NULL, 10)",
                vec![
                    Value::Text(ids.run.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(owner_project_id.into()),
                ],
            )
            .await
            .expect("valid run projection");
        connection
            .execute(
                "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, 'R01', 1, 'Foreign-owner run', 'test', 'active', NULL, 11)",
                vec![
                    Value::Text(ids.foreign_owner_run.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(foreign_project_id.into()),
                ],
            )
            .await
            .expect("cross-workspace owner corruption");
        for (project_id, ordinal, role) in [
            (owner_project_id, 1_i64, "owner"),
            (foreign_project_id, 2_i64, "foreign"),
        ] {
            connection
                .execute(
                    "INSERT INTO coordination_run_participants (run_id, project_id, ordinal, role) VALUES (?, ?, ?, ?)",
                    vec![
                        Value::Text(ids.run.clone()),
                        Value::Text(project_id.into()),
                        Value::Integer(ordinal),
                        Value::Text(role.into()),
                    ],
                )
                .await
                .expect("participant projection");
        }
    }

    async fn insert_handoff_candidate_corruption(
        connection: &Connection,
        workspace: &str,
        foreign_workspace: &str,
        owner_project_id: &str,
        foreign_project_id: &str,
        ids: &ProjectionCorruptionKeys,
    ) {
        connection
            .execute(
                "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, 'H01', 1, 'Valid handoff', 'issued', NULL, NULL, 12)",
                vec![
                    Value::Text(ids.handoff.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(ids.run.clone()),
                    Value::Text(owner_project_id.into()),
                    Value::Text(owner_project_id.into()),
                ],
            )
            .await
            .expect("valid handoff projection");
        connection
            .execute(
                "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, 'H02', 2, 'Foreign handoff', 'issued', NULL, NULL, 13)",
                vec![
                    Value::Text(ids.foreign_handoff.clone()),
                    Value::Text(foreign_workspace.into()),
                    Value::Text(ids.run.clone()),
                    Value::Text(foreign_project_id.into()),
                    Value::Text(foreign_project_id.into()),
                ],
            )
            .await
            .expect("cross-workspace handoff corruption");
        connection
            .execute(
                "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, '/projection-owner', ?, 'valid-report', ?, 14)",
                vec![
                    Value::Text(ids.candidate.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(ids.handoff.clone()),
                    Value::Text(owner_project_id.into()),
                    Value::Text("a".repeat(40)),
                    Value::Text(digest("a")),
                ],
            )
            .await
            .expect("valid candidate projection");
        connection
            .execute(
                "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, '/projection-foreign', ?, 'foreign-report', ?, 15)",
                vec![
                    Value::Text(ids.foreign_candidate.clone()),
                    Value::Text(foreign_workspace.into()),
                    Value::Text(ids.handoff.clone()),
                    Value::Text(foreign_project_id.into()),
                    Value::Text("b".repeat(40)),
                    Value::Text(digest("b")),
                ],
            )
            .await
            .expect("cross-workspace candidate corruption");
    }

    #[tokio::test]
    async fn coordination_run_rejects_participant_from_another_workspace() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let owner_workspace = "/owner-workspace";
        let owner = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-owner-project".into(),
                    workspace_id: owner_workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Owner".into(),
                    repository: "/owner-repository".into(),
                }
                .normalize()
                .expect("owner project command"),
            )
            .await
            .expect("owner project");
        store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-foreign-project".into(),
                    workspace_id: "/foreign-workspace".into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P02".into(),
                    title: "Foreign".into(),
                    repository: "/foreign-repository".into(),
                }
                .normalize()
                .expect("foreign project command"),
            )
            .await
            .expect("foreign project");

        let error = store
            .execute(
                &CreateCoordinationRunRequest {
                    command_id: "cmd-cross-workspace-run".into(),
                    workspace_id: owner_workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: owner.workspace_sequence,
                    owner_project_path: "P01".into(),
                    code: "R01".into(),
                    ordinal: 1,
                    title: "Invalid cross-workspace run".into(),
                    kind: "intercrate".into(),
                    participants: vec![
                        CoordinationParticipantInput {
                            project_path: "P01".into(),
                            ordinal: 1,
                            role: "owner".into(),
                        },
                        CoordinationParticipantInput {
                            project_path: "P02".into(),
                            ordinal: 2,
                            role: "foreign".into(),
                        },
                    ],
                }
                .normalize()
                .expect("run command"),
            )
            .await
            .expect_err("foreign participant must be rejected");

        assert!(matches!(
            error,
            StoreError::EntityPathNotFound {
                entity_kind: EntityKind::Project,
                path,
            } if path == "P02"
        ));
        assert!(
            store
                .coordination_runs(
                    &CoordinationRunsRequest {
                        workspace_id: Some(owner_workspace.into()),
                        format: None,
                        owner_project_path: None,
                        include_terminal: Some(true),
                    }
                    .normalize()
                    .expect("runs request"),
                )
                .await
                .expect("runs")
                .runs
                .is_empty()
        );
    }

    #[tokio::test]
    async fn same_repository_can_be_registered_once_per_workspace() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let repository = "/shared-repository";
        for (workspace, command_id) in [
            ("/workspace-a", "cmd-project-workspace-a"),
            ("/workspace-b", "cmd-project-workspace-b"),
        ] {
            store
                .execute(
                    &CreateProjectRequest {
                        command_id: command_id.into(),
                        workspace_id: workspace.into(),
                        actor_workspace_id: None,
                        expected_workspace_sequence: 0,
                        path: "P01".into(),
                        title: "Independent registration".into(),
                        repository: repository.into(),
                    }
                    .normalize()
                    .expect("project command"),
                )
                .await
                .expect("repository registration in distinct workspace");
        }

        for workspace in ["/workspace-a", "/workspace-b"] {
            let queue = store
                .work_queue_for_workspace(workspace)
                .await
                .expect("queue");
            assert_eq!(queue.projects.len(), 1);
            assert_eq!(queue.projects[0].repository, repository);
        }
    }

    #[tokio::test]
    async fn duplicate_repository_is_rejected_within_one_workspace_by_validation_and_schema() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/one-workspace";
        let repository = "/one-repository";
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-first-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "First".into(),
                    repository: repository.into(),
                }
                .normalize()
                .expect("first project command"),
            )
            .await
            .expect("first project");

        let duplicate = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-duplicate-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project.workspace_sequence,
                    path: "P02".into(),
                    title: "Duplicate".into(),
                    repository: repository.into(),
                }
                .normalize()
                .expect("duplicate project command"),
            )
            .await
            .expect_err("duplicate repository in one workspace must be rejected");
        assert!(matches!(duplicate, StoreError::DuplicateRepository(value) if value == repository));

        let connection = store.database.connect().expect("connection");
        let schema_duplicate = connection
            .execute(
                "INSERT INTO coordination_projects (entity_id, workspace_id, code, ordinal, title, repository, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
                vec![
                    Value::Text(Uuid::now_v7().to_string()),
                    Value::Text(workspace.into()),
                    Value::Text("P03".into()),
                    Value::Integer(3),
                    Value::Text("Schema duplicate".into()),
                    Value::Text(repository.into()),
                    Value::Integer(project.workspace_sequence + 1),
                ],
            )
            .await;
        assert!(
            schema_duplicate.is_err(),
            "schema must reject duplicate repository registration within one workspace"
        );
    }

    #[tokio::test]
    async fn checkout_semantics_projection_rebuild_replays_current_events() {
        let root = std::env::temp_dir().join(format!("surgeist-replay-{}", Uuid::now_v7()));
        let database_path = root.join("telemetry.db");
        let workspace = "/repo-replay";
        let store = TelemetryStore::open(&database_path).await.expect("store");
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let check_in = checkout_task(
            &store,
            workspace,
            "/source-workspace",
            "cmd-replay-check-in",
        )
        .await;
        let connection = store.database.connect().expect("connection");
        connection
            .execute(
                "UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1",
                Vec::<Value>::new(),
            )
            .await
            .expect("invalidate projection cursor");
        drop(connection);
        drop(store);

        let rebuilt = TelemetryStore::open(&database_path)
            .await
            .expect("rebuilt store");
        let queue = rebuilt
            .work_queue_for_workspace(workspace)
            .await
            .expect("rebuilt queue");
        assert_eq!(queue.projects[0].path, "P01");
        assert_eq!(queue.projects[0].initiatives[0].path, "P01/I01");
        assert_eq!(
            queue.projects[0].initiatives[0].sequences[0].path,
            "P01/I01/S01"
        );
        let task = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];
        assert_eq!(task.status, TaskStatus::CheckedOut);
        assert_eq!(
            task.checked_out_by_workspace_id.as_deref(),
            Some("/source-workspace")
        );
        assert_eq!(task.blocked_reason, None);
        assert_eq!(queue.as_of_sequence, check_in.workspace_sequence);
        drop(rebuilt);
        std::fs::remove_dir_all(root).expect("remove replay fixture");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn seventeen_concurrent_workspace_writes_are_retained() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let mut writers = Vec::new();
        for index in 0..17 {
            let store = store.clone();
            writers.push(tokio::spawn(async move {
                store
                    .execute(
                        &CreateProjectRequest {
                            command_id: format!("cmd-{index}"),
                            workspace_id: format!("/repo-{index}"),
                            actor_workspace_id: None,
                            expected_workspace_sequence: 0,
                            path: "P01".into(),
                            title: "Project".into(),
                            repository: format!("/repo-{index}"),
                        }
                        .normalize()
                        .expect("command"),
                    )
                    .await
            }));
        }
        for writer in writers {
            writer.await.expect("writer task").expect("execute");
        }
        assert_eq!(store.recent_events(20).await.expect("events").len(), 17);
    }

    #[tokio::test]
    async fn checkout_semantics_next_is_atomic_and_respects_dependencies() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-check-in";
        let (_, _, sequence_id) = create_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        create_cycle(&store, workspace, &sequence_id, cursor).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let check_in = store
            .execute(
                &CheckOutNextTaskRequest {
                    command_id: "cmd-check-in".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: queue.as_of_sequence,
                    scope: None,
                }
                .normalize()
                .expect("check-in command"),
            )
            .await
            .expect("check in");

        let after = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        assert_eq!(check_in.event.subject, after.current[0].path);
        assert_eq!(after.current[0].status, TaskStatus::CheckedOut);
        assert_eq!(
            after.current[0].checked_out_by_workspace_id.as_deref(),
            Some(workspace)
        );
        assert!(after.ready.is_empty());
    }

    #[tokio::test]
    async fn checkout_semantics_pending_cannot_block_without_checkout() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-pending-block";
        let task_id = create_task_fixture(&store, workspace).await;
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;

        let error = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-pending-block".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    task_path: task_id,
                    transition: TaskTransition::Block,
                    note: Some("Waiting for evidence".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect_err("pending task block");

        assert!(matches!(
            error,
            StoreError::InvalidHierarchyTransition { path, .. }
                if path == "P01/I01/S01/C01/T01"
        ));
    }

    #[tokio::test]
    async fn checkout_semantics_block_retains_cross_domain_checkout() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-cross-domain";
        let task_id = create_task_fixture(&store, workspace).await;
        let check_in = checkout_task(
            &store,
            workspace,
            "/source-workspace",
            "cmd-source-check-in",
        )
        .await;

        let blocked = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-target-block".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: Some("/target-workspace".into()),
                    expected_workspace_sequence: check_in.workspace_sequence,
                    task_path: task_id,
                    transition: TaskTransition::Block,
                    note: Some("Waiting for root evidence".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect("block checked-in task");

        assert_eq!(blocked.event.actor_workspace_id, "/target-workspace");
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("blocked queue");
        assert_eq!(queue.current[0].status, TaskStatus::Blocked);
        assert_eq!(
            queue.current[0].checked_out_by_workspace_id.as_deref(),
            Some("/source-workspace")
        );
    }

    #[tokio::test]
    async fn checkout_semantics_checkin_clears_blocked_occupancy() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-check-out";
        let task_id = create_task_fixture(&store, workspace).await;
        let check_in = checkout_task(
            &store,
            workspace,
            "/source-workspace",
            "cmd-source-check-in",
        )
        .await;
        let blocked = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-block-before-check-out".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: check_in.workspace_sequence,
                    task_path: task_id.clone(),
                    transition: TaskTransition::Block,
                    note: Some("Waiting for evidence".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect("block task");

        let checked_out = store
            .execute(&checkin_task_command(
                workspace,
                &task_id,
                "/target-workspace",
                "cmd-check-out",
                blocked.workspace_sequence,
            ))
            .await
            .expect("check out task");
        assert!(matches!(
            checked_out.event.payload,
            EventPayload::TaskCheckedIn {
                previous: TaskStatus::Blocked,
                ref checked_out_by_workspace_id,
                ..
            } if checked_out_by_workspace_id == "/source-workspace"
        ));

        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("ready queue");
        assert!(queue.current.is_empty());
        assert_eq!(queue.ready[0].status, TaskStatus::Pending);
        assert_eq!(queue.ready[0].checked_out_by_workspace_id, None);
        assert_eq!(queue.ready[0].blocked_reason, None);
    }

    #[tokio::test]
    async fn workspace_cursor_incarnation_is_first_event_stable_and_distinct() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let first_workspace = "/workspace-incarnation-first";
        let second_workspace = "/workspace-incarnation-second";
        let (_, _, first_sequence) = create_fixture(&store, first_workspace).await;
        create_fixture(&store, second_workspace).await;

        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .query(
                "SELECT event_id FROM coordination_events WHERE workspace_id = ? ORDER BY sequence LIMIT 1",
                vec![Value::Text(first_workspace.into())],
            )
            .await
            .expect("first event query");
        let expected_first_event_id = rows
            .next()
            .await
            .expect("first event row")
            .expect("first event")
            .get::<String>(0)
            .expect("event ID");
        drop(rows);
        drop(connection);

        let before_write = store
            .workspace_cursor(first_workspace)
            .await
            .expect("first cursor");
        let second = store
            .workspace_cursor(second_workspace)
            .await
            .expect("second cursor");
        create_cycle(
            &store,
            first_workspace,
            &first_sequence,
            before_write.as_of_sequence,
        )
        .await;
        let after_write = store
            .workspace_cursor(first_workspace)
            .await
            .expect("updated cursor");

        let incarnation = |cursor: WorkspaceCursor| {
            serde_json::to_value(cursor)
                .expect("cursor JSON")
                .get("workspace_incarnation")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .expect("workspace incarnation")
        };
        let before_incarnation = incarnation(before_write);
        assert_eq!(before_incarnation, expected_first_event_id);
        assert_eq!(
            Uuid::parse_str(&before_incarnation)
                .expect("UUID incarnation")
                .to_string(),
            before_incarnation
        );
        assert_eq!(incarnation(after_write), before_incarnation);
        assert_ne!(incarnation(second), before_incarnation);
    }

    #[tokio::test]
    async fn workspace_reads_are_compact_and_reject_unknown_ids() {
        let store = TelemetryStore::open_memory().await.expect("store");
        create_fixture(&store, "/workspace-discovery").await;

        let summaries = store.workspace_summaries(10).await.expect("summaries");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].workspace_id, "/workspace-discovery");
        assert_eq!(summaries[0].project_count, 1);
        assert_eq!(summaries[0].project_paths, ["P01"]);

        let cursor = store
            .workspace_cursor("/workspace-discovery")
            .await
            .expect("cursor");
        assert_eq!(cursor.workspace_id, "/workspace-discovery");
        assert!(cursor.as_of_sequence > 0);
        assert!(matches!(
            store.workspace_cursor("/missing").await,
            Err(StoreError::UnknownWorkspace(workspace)) if workspace == "/missing"
        ));
    }

    fn normalized_purge(cursor: &WorkspaceCursor) -> NormalizedPurgeWorkspaceRequest {
        PurgeWorkspaceRequest {
            workspace_id: cursor.workspace_id.clone(),
            workspace_incarnation: cursor.workspace_incarnation.clone(),
            expected_workspace_sequence: cursor.as_of_sequence,
            confirmation: format!(
                "purge:{}#{}@{}",
                cursor.workspace_id, cursor.workspace_incarnation, cursor.as_of_sequence
            ),
        }
        .normalize()
        .expect("purge request")
    }

    async fn partition_counts(store: &TelemetryStore, workspace: &str) -> [i64; 14] {
        let connection = store.database.connect().expect("connection");
        let mut rows = connection
            .query(
                "SELECT
                    (SELECT COUNT(*) FROM coordination_events WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_task_dependency_closure WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
                    (SELECT COUNT(*) FROM coordination_task_dependencies WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
                    (SELECT COUNT(*) FROM coordination_run_participants WHERE run_id IN (SELECT run_id FROM coordination_runs WHERE workspace_id = ?)),
                    (SELECT COUNT(*) FROM coordination_candidates WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_handoffs WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_runs WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_git_commits WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_tasks WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_cycles WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_sequences WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_spec_revisions WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_initiatives WHERE workspace_id = ?),
                    (SELECT COUNT(*) FROM coordination_projects WHERE workspace_id = ?)",
                (0..14)
                    .map(|_| Value::Text(workspace.into()))
                    .collect::<Vec<_>>(),
            )
            .await
            .expect("partition count query");
        let row = rows
            .next()
            .await
            .expect("partition count row")
            .expect("partition counts");
        std::array::from_fn(|index| row.get::<i64>(index).expect("partition count"))
    }

    async fn projection_marker(store: &TelemetryStore) -> i64 {
        let connection = store.database.connect().expect("connection");
        scalar_i64(
            &connection,
            "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
            Vec::new(),
        )
        .await
        .expect("projection marker")
    }

    async fn retained_state(
        store: &TelemetryStore,
        workspace: &str,
    ) -> (WorkQueue, WorkspaceCursor, Vec<EventRecord>) {
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("retained queue");
        let cursor = store
            .workspace_cursor(workspace)
            .await
            .expect("retained cursor");
        let events = store
            .timeline(
                &TimelineRequest {
                    workspace_id: workspace.into(),
                    subject_path: None,
                    limit: Some(100),
                    format: None,
                }
                .normalize()
                .expect("timeline request"),
            )
            .await
            .expect("retained timeline");
        (queue, cursor, events)
    }

    async fn create_purge_hierarchy(store: &TelemetryStore, workspace: &str) -> i64 {
        let (_, _, sequence_id) = create_fixture(store, workspace).await;
        let cursor = store
            .workspace_cursor(workspace)
            .await
            .expect("hierarchy cursor")
            .as_of_sequence;
        let producer = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-purge-project-b".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    path: "P02".into(),
                    title: "Producer".into(),
                    repository: "/purge-producer".into(),
                }
                .normalize()
                .expect("producer command"),
            )
            .await
            .expect("producer project");
        create_cycle(store, workspace, &sequence_id, producer.workspace_sequence).await;
        store
            .workspace_cursor(workspace)
            .await
            .expect("cycle cursor")
            .as_of_sequence
    }

    async fn complete_and_attribute_purge_task(
        store: &TelemetryStore,
        workspace: &str,
        cursor: i64,
    ) -> i64 {
        let recorded = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-purge-git".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    target_path: "P01/I01/S01/C01/T01".into(),
                    repository: workspace.into(),
                    commit_sha: "a".repeat(40),
                }
                .normalize()
                .expect("Git attribution command"),
            )
            .await
            .expect("Git attribution");
        let checked_out =
            checkout_task(store, workspace, "/purge-worker", "cmd-purge-check-in").await;
        assert!(checked_out.workspace_sequence > recorded.workspace_sequence);
        store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-purge-complete".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: Some("/purge-worker".into()),
                    expected_workspace_sequence: checked_out.workspace_sequence,
                    task_path: "P01/I01/S01/C01/T01".into(),
                    transition: TaskTransition::Complete,
                    note: None,
                }
                .normalize()
                .expect("complete command"),
            )
            .await
            .expect("completed task")
            .workspace_sequence
    }

    async fn create_purge_coordination(
        store: &TelemetryStore,
        workspace: &str,
        cursor: i64,
    ) -> i64 {
        let (handoff_cursor, handoff_id) =
            create_active_coordination_handoff(store, workspace, cursor, "P01", "P02").await;
        store
            .execute(
                &PublishCandidateRequest {
                    command_id: "cmd-purge-candidate".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: handoff_cursor,
                    handoff_id,
                    repository: "/purge-producer".into(),
                    commit_sha: "b".repeat(40),
                    report_uri: "plans/reviews/purge.md".into(),
                    report_digest: digest("b"),
                }
                .normalize()
                .expect("candidate command"),
            )
            .await
            .expect("candidate")
            .workspace_sequence
    }

    async fn create_complete_purge_partition(
        store: &TelemetryStore,
        workspace: &str,
    ) -> WorkspaceCursor {
        let cursor = create_purge_hierarchy(store, workspace).await;
        let cursor = complete_and_attribute_purge_task(store, workspace, cursor).await;
        create_purge_coordination(store, workspace, cursor).await;
        store
            .workspace_cursor(workspace)
            .await
            .expect("purge cursor")
    }

    async fn create_single_project(
        store: &TelemetryStore,
        workspace: &str,
        command_id: &str,
        actor_workspace_id: Option<&str>,
    ) -> RecordResult {
        store
            .execute(
                &CreateProjectRequest {
                    command_id: command_id.into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: actor_workspace_id.map(str::to_owned),
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title: "Retained project".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project")
    }

    #[tokio::test]
    async fn workspace_purge_removes_complete_partition_and_preserves_another_workspace() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let target = "/workspace-purge-target";
        let retained = "/workspace-purge-retained";
        create_single_project(&store, retained, "cmd-retained-project", Some(target)).await;
        let retained_before = retained_state(&store, retained).await;
        let cursor = create_complete_purge_partition(&store, target).await;
        let before = partition_counts(&store, target).await;
        assert_eq!(before, [13, 1, 1, 2, 1, 1, 1, 1, 2, 1, 1, 1, 1, 2]);

        let result = store
            .purge_workspace(&normalized_purge(&cursor))
            .await
            .expect("purge");

        assert_eq!(
            result,
            WorkspacePurgeResult {
                workspace_id: target.into(),
                workspace_incarnation: cursor.workspace_incarnation,
                purged_through_sequence: cursor.as_of_sequence,
                deleted_events: 13,
                deleted_projection_rows: 16,
            }
        );
        assert_eq!(partition_counts(&store, target).await, [0; 14]);
        assert!(matches!(
            store.workspace_cursor(target).await,
            Err(StoreError::UnknownWorkspace(workspace)) if workspace == target
        ));
        assert_eq!(retained_state(&store, retained).await, retained_before);
        assert_eq!(
            projection_marker(&store).await,
            retained_before.1.as_of_sequence
        );
        assert_eq!(retained_before.2[0].actor_workspace_id, target);
    }

    #[tokio::test]
    async fn workspace_purge_rejects_stale_cursor_without_writes() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/workspace-purge-stale";
        let cursor = create_complete_purge_partition(&store, workspace).await;
        let request = normalized_purge(&cursor);
        store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-purge-later".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor.as_of_sequence,
                    path: "P03".into(),
                    title: "Later project".into(),
                    repository: "/purge-later".into(),
                }
                .normalize()
                .expect("later command"),
            )
            .await
            .expect("later event");
        let before = partition_counts(&store, workspace).await;
        let marker = projection_marker(&store).await;

        let error = store
            .purge_workspace(&request)
            .await
            .expect_err("stale purge must fail");

        assert!(matches!(
            error,
            StoreError::StaleWorkspace { expected, actual, .. }
                if expected == cursor.as_of_sequence && actual > expected
        ));
        assert_eq!(partition_counts(&store, workspace).await, before);
        assert_eq!(projection_marker(&store).await, marker);
    }

    #[tokio::test]
    async fn workspace_purge_rejects_unknown_workspace_without_writes() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let retained = "/workspace-purge-known";
        create_single_project(&store, retained, "cmd-purge-known", None).await;
        let before = retained_state(&store, retained).await;
        let marker = projection_marker(&store).await;
        let incarnation = Uuid::now_v7().to_string();
        let cursor = WorkspaceCursor {
            workspace_id: "/workspace-purge-typo".into(),
            workspace_incarnation: incarnation,
            as_of_sequence: 1,
        };

        let error = store
            .purge_workspace(&normalized_purge(&cursor))
            .await
            .expect_err("unknown purge must fail");

        assert!(matches!(
            error,
            StoreError::UnknownWorkspace(workspace)
                if workspace == "/workspace-purge-typo"
        ));
        assert_eq!(retained_state(&store, retained).await, before);
        assert_eq!(projection_marker(&store).await, marker);
    }

    #[tokio::test]
    async fn workspace_purge_rolls_back_when_retained_projection_audit_fails() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let retained = "/workspace-purge-corrupt-retained";
        let target = "/workspace-purge-rollback-target";
        create_complete_purge_partition(&store, retained).await;
        let cursor = create_complete_purge_partition(&store, target).await;
        let connection = store.database.connect().expect("connection");
        let retained_task = scalar_text(
            &connection,
            "SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND code = 'T02'",
            workspace_parameter(retained),
        )
        .await
        .expect("retained task");
        let target_task = scalar_text(
            &connection,
            "SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND code = 'T01'",
            workspace_parameter(target),
        )
        .await
        .expect("target task");
        connection
            .execute_batch("DROP TRIGGER coordination_task_dependencies_same_cycle;")
            .await
            .expect("drop validation trigger");
        connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![Value::Text(retained_task), Value::Text(target_task)],
            )
            .await
            .expect("retained corruption");
        drop(connection);
        let before = partition_counts(&store, target).await;
        let marker = projection_marker(&store).await;

        let error = store
            .purge_workspace(&normalized_purge(&cursor))
            .await
            .expect_err("audit failure must roll back");

        assert!(matches!(error, StoreError::CorruptProjection(_)));
        assert_eq!(partition_counts(&store, target).await, before);
        assert_eq!(projection_marker(&store).await, marker);
        assert!(store.workspace_cursor(target).await.is_ok());
    }

    #[tokio::test]
    async fn workspace_purge_keeps_projection_rebuild_consistent_after_reopen() {
        let root = std::env::temp_dir().join(format!("surgeist-purge-{}", Uuid::now_v7()));
        let database_path = root.join("telemetry.db");
        let retained = "/workspace-purge-reopen-retained";
        let target = "/workspace-purge-reopen-target";
        let store = TelemetryStore::open(&database_path).await.expect("store");
        create_single_project(&store, retained, "cmd-purge-reopen-retained", None).await;
        let retained_before = retained_state(&store, retained).await;
        let cursor = create_complete_purge_partition(&store, target).await;
        store
            .purge_workspace(&normalized_purge(&cursor))
            .await
            .expect("purge");
        let marker_before = projection_marker(&store).await;
        drop(store);

        let reopened = TelemetryStore::open(&database_path)
            .await
            .expect("reopened store");
        assert_eq!(retained_state(&reopened, retained).await, retained_before);
        assert_eq!(projection_marker(&reopened).await, marker_before);
        assert!(matches!(
            reopened.workspace_cursor(target).await,
            Err(StoreError::UnknownWorkspace(workspace)) if workspace == target
        ));
        drop(reopened);
        std::fs::remove_dir_all(root).expect("remove purge fixture");
    }

    #[tokio::test]
    async fn workspace_id_can_be_recreated_after_purge_without_old_history() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/workspace-purge-recreated";
        create_single_project(
            &store,
            "/workspace-purge-sequence-anchor",
            "cmd-anchor",
            None,
        )
        .await;
        let old_cursor = store
            .workspace_cursor(workspace)
            .await
            .expect_err("workspace starts absent");
        assert!(matches!(old_cursor, StoreError::UnknownWorkspace(_)));
        create_single_project(&store, workspace, "cmd-old-project", None).await;
        let old_cursor = store.workspace_cursor(workspace).await.expect("old cursor");
        store
            .purge_workspace(&normalized_purge(&old_cursor))
            .await
            .expect("purge");

        let recreated = create_single_project(&store, workspace, "cmd-new-project", None).await;
        let events = retained_state(&store, workspace).await.2;

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_id, recreated.event.event_id);
        assert_eq!(events[0].command_id, "cmd-new-project");
        assert_ne!(events[0].event_id, old_cursor.workspace_incarnation);
    }

    #[tokio::test]
    async fn old_workspace_purge_request_rejects_recreated_incarnation_with_reused_cursor() {
        let store = TelemetryStore::open_memory().await.expect("store");
        create_single_project(
            &store,
            "/workspace-purge-reuse-anchor",
            "cmd-reuse-anchor",
            None,
        )
        .await;
        let workspace = "/workspace-purge-reused-cursor";
        create_single_project(&store, workspace, "cmd-reuse-old", None).await;
        let old_cursor = store.workspace_cursor(workspace).await.expect("old cursor");
        let old_request = normalized_purge(&old_cursor);
        store
            .purge_workspace(&old_request)
            .await
            .expect("initial purge");
        create_single_project(&store, workspace, "cmd-reuse-new", None).await;
        let replacement = store
            .workspace_cursor(workspace)
            .await
            .expect("replacement cursor");
        assert_eq!(replacement.as_of_sequence, old_cursor.as_of_sequence);
        assert_ne!(
            replacement.workspace_incarnation,
            old_cursor.workspace_incarnation
        );
        let before = partition_counts(&store, workspace).await;
        let marker = projection_marker(&store).await;

        let error = store
            .purge_workspace(&old_request)
            .await
            .expect_err("old request must reject replacement");

        assert!(matches!(
            error,
            StoreError::WorkspaceIncarnationMismatch {
                expected,
                actual,
                ..
            } if expected == old_cursor.workspace_incarnation
                && actual == replacement.workspace_incarnation
        ));
        assert_eq!(partition_counts(&store, workspace).await, before);
        assert_eq!(projection_marker(&store).await, marker);
        assert_eq!(
            store
                .workspace_cursor(workspace)
                .await
                .expect("replacement remains"),
            replacement
        );
    }
}
