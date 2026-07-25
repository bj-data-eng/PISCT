use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::sync::Mutex;
use turso::{
    Builder, Connection, Database, Error as TursoError, Value, transaction::TransactionBehavior,
};
use uuid::Uuid;

use crate::{
    history_import::{
        ImportIssue, NormalizedPreviewRepositoryHistoryImportRequest,
        RepositoryHistoryImportPreview,
    },
    history_import_store::{
        apply_repository_history_import_projection, resolve_repository_history_import,
    },
    model::{
        CandidateDefinition, CandidateSnapshot, Command, CoordinationParticipantDefinition,
        CoordinationParticipantSnapshot, CoordinationRunDefinition, CoordinationRunSnapshot,
        CoordinationRunStatus, CoordinationRunTransition, CoordinationRunsResult, CyclePhase,
        CycleSnapshot, EntityDefinition, EntityFields, EntityKind, EventPayload, EventRecord,
        GitCommitAttributionDefinition, GitCommitDefinition, GitCommitSnapshot, HandoffDefinition,
        HandoffSnapshot, HandoffStatus, HandoffTransition, InitiativeSnapshot,
        NormalizedCoordinationRunsRequest, NormalizedPurgeWorkspaceRequest,
        NormalizedReviewCommitsRequest, NormalizedTaskInput, NormalizedTimelineRequest,
        NormalizedWorkQueueRequest, ProjectDefinition, ProjectSnapshot, RecordResult,
        ReviewCommitsResult, RevisionOwnerKind, SequenceSnapshot, SpecRevisionDefinition,
        SpecRevisionSnapshot, TaskDefinition, TaskSnapshot, TaskStatus, TaskTransition, WorkQueue,
        WorkspaceCursor, WorkspacePurgeResult, WorkspaceSummary,
    },
    reference::{EntityPath, RevisionPath, SubjectPath},
    schema_upgrade::upgrade_schema_seven_to_eight,
    workflow::finalize_work_queue,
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
const PURGE_COUNT_SQL: &str = "
SELECT
    (SELECT COUNT(*) FROM coordination_events WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_task_dependency_closure
        WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
    (SELECT COUNT(*) FROM coordination_task_dependencies
        WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)),
    (SELECT COUNT(*) FROM coordination_run_participants
        WHERE run_id IN (SELECT run_id FROM coordination_runs WHERE workspace_id = ?)),
    (SELECT COUNT(*) FROM coordination_candidates WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_handoffs WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_runs WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_git_commits WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_tasks WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_cycles WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_sequences WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_spec_revisions WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_initiatives WHERE workspace_id = ?),
    (SELECT COUNT(*) FROM coordination_projects WHERE workspace_id = ?)";

#[derive(Debug)]
struct PurgeCounts {
    events: i64,
    projection_rows: i64,
}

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
        validate_purge_target(&transaction, request).await?;
        let result = count_purge_partition(&transaction, request).await?;
        delete_purge_relationships(&transaction, request.workspace_id()).await?;
        delete_purge_coordination(&transaction, request.workspace_id()).await?;
        delete_purge_hierarchy(&transaction, request.workspace_id()).await?;
        delete_purge_events_and_sync_marker(&transaction, request.workspace_id()).await?;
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
        let mut connection = self.database.connect().map_err(StoreError::Backend)?;
        let transaction = connection
            .transaction()
            .await
            .map_err(StoreError::Backend)?;
        let subject_id = match request.subject_path() {
            Some(path) => {
                Some(resolve_subject_path(&transaction, request.workspace_id(), path).await?)
            }
            None => None,
        };
        let events = read_timeline_on(
            &transaction,
            request.workspace_id(),
            subject_id.as_deref(),
            request.limit(),
        )
        .await?;
        transaction.commit().await.map_err(StoreError::Backend)?;
        Ok(events)
    }

    pub(crate) async fn review_commits(
        &self,
        request: &NormalizedReviewCommitsRequest,
    ) -> Result<ReviewCommitsResult, StoreError> {
        let mut connection = self.database.connect().map_err(StoreError::Backend)?;
        let transaction = connection
            .transaction()
            .await
            .map_err(StoreError::Backend)?;
        let target =
            resolve_entity_path(&transaction, request.workspace_id(), request.target_path())
                .await?;
        let result = build_review_commits(
            &transaction,
            request.workspace_id(),
            request.target_path().kind(),
            &target.entity_id,
        )
        .await?;
        transaction.commit().await.map_err(StoreError::Backend)?;
        Ok(result)
    }

    /// Read the most recently appended coordination events.
    ///
    /// # Errors
    ///
    /// Returns an error when Turso cannot be read or an event is corrupt.
    pub async fn recent_events(&self, limit: u32) -> Result<Vec<EventRecord>, StoreError> {
        let connection = self.database.connect().map_err(StoreError::Backend)?;
        let sql = format!(
            "SELECT {EVENT_COLUMNS} FROM coordination_events ORDER BY sequence DESC LIMIT ?"
        );
        let mut rows = connection
            .query(sql, vec![Value::Integer(i64::from(limit))])
            .await
            .map_err(StoreError::Backend)?;
        let mut events = Vec::new();
        while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
            events.push(decode_stored_event(&row)?.event);
        }
        Ok(events)
    }

    pub(crate) async fn workspace_summaries(
        &self,
        limit: u32,
    ) -> Result<Vec<WorkspaceSummary>, StoreError> {
        let connection = self.database.connect().map_err(StoreError::Backend)?;
        let mut rows = connection
            .query(
                "SELECT workspace_id, MAX(sequence) AS last_sequence FROM coordination_events GROUP BY workspace_id ORDER BY last_sequence DESC, workspace_id LIMIT ?",
                vec![Value::Integer(i64::from(limit))],
            )
            .await
            .map_err(StoreError::Backend)?;
        let mut identities = Vec::new();
        while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
            identities.push((
                row.get::<String>(0).map_err(StoreError::Backend)?,
                row.get::<i64>(1).map_err(StoreError::Backend)?,
            ));
        }
        drop(rows);

        let mut workspaces = Vec::with_capacity(identities.len());
        for (workspace_id, as_of_sequence) in identities {
            let mut project_rows = connection
                .query(
                    "SELECT code FROM coordination_projects WHERE workspace_id = ? ORDER BY ordinal, code",
                    vec![Value::Text(workspace_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
            let mut project_paths = Vec::new();
            while let Some(row) = project_rows.next().await.map_err(StoreError::Backend)? {
                project_paths.push(row.get::<String>(0).map_err(StoreError::Backend)?);
            }
            let project_count = u32::try_from(project_paths.len()).unwrap_or(u32::MAX);
            workspaces.push(WorkspaceSummary {
                workspace_id,
                as_of_sequence,
                project_count,
                project_paths,
            });
        }
        Ok(workspaces)
    }

    pub(crate) async fn workspace_cursor(
        &self,
        workspace_id: &str,
    ) -> Result<WorkspaceCursor, StoreError> {
        let connection = self.database.connect().map_err(StoreError::Backend)?;
        let mut rows = connection
            .query(
                "SELECT event_id FROM coordination_events WHERE workspace_id = ? ORDER BY sequence LIMIT 1",
                vec![Value::Text(workspace_id.to_owned())],
            )
            .await
            .map_err(StoreError::Backend)?;
        let Some(first_event) = rows.next().await.map_err(StoreError::Backend)? else {
            return Err(StoreError::UnknownWorkspace(workspace_id.to_owned()));
        };
        let workspace_incarnation = first_event.get::<String>(0).map_err(StoreError::Backend)?;
        drop(rows);
        Ok(WorkspaceCursor {
            workspace_id: workspace_id.to_owned(),
            workspace_incarnation,
            as_of_sequence: workspace_sequence_on(&connection, workspace_id).await?,
        })
    }
}

const _: () = {
    let _ = TelemetryStore::purge_workspace;
};

async fn validate_purge_target(
    connection: &Connection,
    request: &NormalizedPurgeWorkspaceRequest,
) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT event_id FROM coordination_events WHERE workspace_id = ? ORDER BY sequence LIMIT 1",
            workspace_parameter(request.workspace_id()),
        )
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Err(StoreError::UnknownWorkspace(
            request.workspace_id().to_owned(),
        ));
    };
    let actual_incarnation = row.get::<String>(0).map_err(StoreError::Backend)?;
    drop(rows);
    if actual_incarnation != request.workspace_incarnation() {
        return Err(StoreError::WorkspaceIncarnationMismatch {
            workspace_id: request.workspace_id().to_owned(),
            expected: request.workspace_incarnation().to_owned(),
            actual: actual_incarnation,
        });
    }
    let actual_sequence = workspace_sequence_on(connection, request.workspace_id()).await?;
    if actual_sequence != request.expected_workspace_sequence() {
        return Err(StoreError::StaleWorkspace {
            workspace_id: request.workspace_id().to_owned(),
            expected: request.expected_workspace_sequence(),
            actual: actual_sequence,
        });
    }
    Ok(())
}

async fn count_purge_partition(
    connection: &Connection,
    request: &NormalizedPurgeWorkspaceRequest,
) -> Result<WorkspacePurgeResult, StoreError> {
    let mut rows = connection
        .query(
            PURGE_COUNT_SQL,
            (0..14)
                .map(|_| Value::Text(request.workspace_id().to_owned()))
                .collect::<Vec<_>>(),
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("purge count query returned no row".into()))?;
    let events = row.get::<i64>(0).map_err(StoreError::Backend)?;
    let mut projection_rows = 0_i64;
    for index in 1..14 {
        let count = row.get::<i64>(index).map_err(StoreError::Backend)?;
        projection_rows = projection_rows.checked_add(count).ok_or_else(|| {
            StoreError::CorruptProjection("purge projection count overflowed i64".into())
        })?;
    }
    PurgeCounts {
        events,
        projection_rows,
    }
    .into_result(request)
}

impl PurgeCounts {
    fn into_result(
        self,
        request: &NormalizedPurgeWorkspaceRequest,
    ) -> Result<WorkspacePurgeResult, StoreError> {
        WorkspacePurgeResult::from_database_counts(
            request.workspace_id().to_owned(),
            request.workspace_incarnation().to_owned(),
            request.expected_workspace_sequence(),
            self.events,
            self.projection_rows,
        )
        .map_err(|reason| StoreError::CorruptProjection(reason.into()))
    }
}

async fn delete_purge_relationships(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_task_dependency_closure
             WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_task_dependencies
             WHERE task_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ?)",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_run_participants
             WHERE run_id IN (SELECT run_id FROM coordination_runs WHERE workspace_id = ?)",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn delete_purge_coordination(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_candidates WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_handoffs WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_runs WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_git_commits WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn delete_purge_hierarchy(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_tasks WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_cycles WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_sequences WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_spec_revisions WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_initiatives WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "DELETE FROM coordination_projects WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn delete_purge_events_and_sync_marker(
    connection: &Connection,
    workspace_id: &str,
) -> Result<(), StoreError> {
    connection
        .execute(
            "DELETE FROM coordination_events WHERE workspace_id = ?",
            workspace_parameter(workspace_id),
        )
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute(
            "UPDATE coordination_projection_meta
             SET last_sequence = (SELECT COALESCE(MAX(sequence), 0) FROM coordination_events)
             WHERE singleton = 1",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

fn workspace_parameter(workspace_id: &str) -> Vec<Value> {
    vec![Value::Text(workspace_id.to_owned())]
}

async fn public_event_subject(
    connection: &Connection,
    command: &Command,
    payload: &EventPayload,
) -> Result<String, StoreError> {
    let workspace_id = command.header().workspace_id();
    let subject = match command {
        Command::CreateProject { path, .. }
        | Command::CreateInitiative { path, .. }
        | Command::CreateSequence { path, .. }
        | Command::CreateCycle { path, .. }
        | Command::SetEntityArchived { path, .. } => path.as_str().to_owned(),
        Command::PublishSpecRevision { revision_path, .. } => revision_path.as_str().to_owned(),
        Command::ApplyRepositoryHistoryImport { .. } => workspace_id.to_owned(),
        Command::AddTask { task, .. } => task.path.as_str().to_owned(),
        Command::UpdateEntity { path, new_path, .. } => new_path
            .as_ref()
            .map_or_else(|| path.as_str(), EntityPath::as_str)
            .to_owned(),
        Command::AdoptSpecRevision { sequence_path, .. } => sequence_path.as_str().to_owned(),
        Command::RebaseCycle { cycle_path, .. } => cycle_path.as_str().to_owned(),
        Command::CheckInTask { task_path, .. } | Command::SetTaskState { task_path, .. } => {
            task_path.as_str().to_owned()
        }
        Command::RecordGitCommit { target_path, .. } => target_path.as_str().to_owned(),
        Command::CheckOutNextTask { .. } => {
            let EventPayload::TaskCheckedOut { task_id } = payload else {
                return Err(StoreError::CorruptProjection(
                    "checkout command produced an unexpected event payload".into(),
                ));
            };
            let entity =
                require_entity(connection, EntityKind::Task, task_id, workspace_id).await?;
            entity_path(connection, workspace_id, EntityKind::Task, &entity).await?
        }
        Command::SupersedeGitCommit { .. } => {
            let EventPayload::GitCommitSuperseded { previous, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "Git supersession command produced an unexpected event payload".into(),
                ));
            };
            let entity = require_entity(
                connection,
                previous.entity_kind,
                &previous.entity_id,
                workspace_id,
            )
            .await?;
            entity_path(connection, workspace_id, previous.entity_kind, &entity).await?
        }
        Command::CreateCoordinationRun { .. } => {
            let EventPayload::CoordinationRunCreated { run, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "coordination-run command produced an unexpected event payload".into(),
                ));
            };
            run.run_id.clone()
        }
        Command::SetCoordinationRunState { run_id, .. } => run_id.clone(),
        Command::IssueHandoff { .. } => {
            let EventPayload::HandoffIssued { handoff, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "handoff command produced an unexpected event payload".into(),
                ));
            };
            handoff.handoff_id.clone()
        }
        Command::PublishCandidate { .. } => {
            let EventPayload::CandidatePublished { candidate, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "candidate command produced an unexpected event payload".into(),
                ));
            };
            candidate.candidate_id.clone()
        }
        Command::SetHandoffState { handoff_id, .. }
        | Command::SetHandoffBlocked { handoff_id, .. } => handoff_id.clone(),
    };
    Ok(subject)
}

async fn prepare_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    match command {
        Command::CreateProject { .. } | Command::CreateInitiative { .. } => {
            prepare_hierarchy_root_payload(connection, command).await
        }
        Command::PublishSpecRevision { .. } | Command::ApplyRepositoryHistoryImport { .. } => {
            prepare_revision_publication_payload(connection, command).await
        }
        Command::CreateSequence { .. } => prepare_sequence_payload(connection, command).await,
        Command::CreateCycle { .. } | Command::AddTask { .. } => {
            prepare_cycle_task_payload(connection, command).await
        }
        Command::UpdateEntity { .. } | Command::SetEntityArchived { .. } => {
            prepare_entity_change_payload(connection, command).await
        }
        Command::AdoptSpecRevision { .. } | Command::RebaseCycle { .. } => {
            prepare_revision_binding_payload(connection, command).await
        }
        Command::CheckOutNextTask { .. }
        | Command::CheckInTask { .. }
        | Command::SetTaskState { .. } => prepare_task_state_payload(connection, command).await,
        Command::RecordGitCommit { .. } => prepare_git_record_payload(connection, command).await,
        Command::SupersedeGitCommit { .. } => {
            prepare_git_supersession_payload(connection, command).await
        }
        Command::CreateCoordinationRun { .. } => {
            prepare_coordination_run_payload(connection, command).await
        }
        Command::SetCoordinationRunState { .. } => {
            prepare_coordination_run_state_payload(connection, command).await
        }
        Command::IssueHandoff { .. } => prepare_handoff_payload(connection, command).await,
        Command::PublishCandidate { .. } => prepare_candidate_payload(connection, command).await,
        Command::SetHandoffState { .. } | Command::SetHandoffBlocked { .. } => {
            prepare_handoff_state_payload(connection, command).await
        }
    }
}

async fn prepare_hierarchy_root_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateProject {
            path,
            title,
            repository,
            ..
        } => {
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_projects",
                "workspace_id",
                workspace_id,
                code,
                ordinal,
            )
            .await?;
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_projects WHERE workspace_id = ? AND repository = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_owned()),
                    Value::Text(repository.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::DuplicateRepository(repository.clone()));
            }
            Ok(EventPayload::ProjectCreated {
                project: ProjectDefinition {
                    entity: new_entity(code, ordinal, title),
                    repository: repository.clone(),
                },
            })
        }
        Command::CreateInitiative { path, title, .. } => {
            let project_path = path.parent().expect("initiative path has a project parent");
            let project = resolve_entity_path(connection, workspace_id, &project_path).await?;
            ensure_active(&project).map_err(|error| error.with_hierarchy_path(&project_path))?;
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_initiatives",
                "project_id",
                &project.entity_id,
                code,
                ordinal,
            )
            .await?;
            Ok(EventPayload::InitiativeCreated {
                project_id: project.entity_id,
                initiative: new_entity(code, ordinal, title),
            })
        }
        _ => unreachable!("hierarchy root commands are routed by prepare_payload"),
    }
}

async fn prepare_revision_publication_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::PublishSpecRevision {
            revision_path,
            artifact_uri,
            artifact_digest,
            ..
        } => {
            let owner_kind = revision_path.owner_kind();
            let owner_path = revision_path.owner();
            let owner = resolve_entity_path(connection, workspace_id, &owner_path).await?;
            ensure_active(&owner).map_err(|error| error.with_hierarchy_path(&owner_path))?;
            let project_id = match owner_kind {
                RevisionOwnerKind::Project => owner.entity_id.clone(),
                RevisionOwnerKind::Initiative => owner.parent_id.clone(),
            };
            let project =
                require_entity(connection, EntityKind::Project, &project_id, workspace_id).await?;
            ensure_active(&project).map_err(|error| error.with_hierarchy_path(&owner_path))?;
            let revision = revision_path.revision();
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_spec_revisions WHERE owner_id = ? AND revision = ? LIMIT 1",
                vec![
                    Value::Text(owner.entity_id.clone()),
                    Value::Text(revision.to_owned()),
                ],
            )
            .await?
            {
                return Err(StoreError::DuplicateRevision {
                    owner_id: owner.entity_id.clone(),
                    revision: revision.to_owned(),
                });
            }
            Ok(EventPayload::SpecRevisionPublished {
                owner_kind,
                owner_id: owner.entity_id,
                spec_revision: SpecRevisionDefinition {
                    spec_revision_id: Uuid::now_v7().to_string(),
                    revision: revision.to_owned(),
                    artifact_uri: artifact_uri.clone(),
                    artifact_digest: artifact_digest.clone(),
                },
            })
        }
        Command::ApplyRepositoryHistoryImport {
            header,
            preview_digest,
            manifest,
        } => {
            let workspace_sequence =
                workspace_sequence_on(connection, header.workspace_id()).await?;
            let preview = resolve_repository_history_import(
                connection,
                header.workspace_id(),
                workspace_sequence,
                manifest,
            )
            .await?;
            if !preview.applicable {
                return Err(StoreError::RepositoryHistoryImportRejected(preview.issues));
            }
            let resolved_digest = preview.preview_digest.ok_or_else(|| {
                StoreError::CorruptProjection(
                    "applicable import preview did not contain a digest".into(),
                )
            })?;
            if *preview_digest != resolved_digest {
                return Err(StoreError::PreviewDigestMismatch {
                    supplied: preview_digest.clone(),
                    resolved: resolved_digest,
                });
            }
            let import = preview.resolved.ok_or_else(|| {
                StoreError::CorruptProjection(
                    "applicable import preview did not contain a resolved plan".into(),
                )
            })?;
            Ok(EventPayload::RepositoryHistoryImported {
                workspace_id: header.workspace_id().to_owned(),
                preview_digest: preview_digest.clone(),
                import,
            })
        }
        _ => unreachable!("revision publication commands are routed by prepare_payload"),
    }
}

async fn prepare_sequence_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateSequence {
            path,
            spec_revision_path,
            title,
            ..
        } => {
            let initiative_path = path
                .parent()
                .expect("sequence path has an initiative parent");
            let initiative =
                resolve_entity_path(connection, workspace_id, &initiative_path).await?;
            ensure_active(&initiative)
                .map_err(|error| error.with_hierarchy_path(&initiative_path))?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            ensure_active(&project).map_err(|error| error.with_hierarchy_path(&initiative_path))?;
            let spec_revision_id =
                resolve_revision_path(connection, workspace_id, spec_revision_path).await?;
            require_sequence_spec_revision(
                connection,
                &spec_revision_id,
                &project.entity_id,
                &initiative.entity_id,
                workspace_id,
            )
            .await?;
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_sequences",
                "initiative_id",
                &initiative.entity_id,
                code,
                ordinal,
            )
            .await?;
            Ok(EventPayload::SequenceCreated {
                initiative_id: initiative.entity_id,
                spec_revision_id,
                sequence: new_entity(code, ordinal, title),
            })
        }
        _ => unreachable!("sequence commands are routed by prepare_payload"),
    }
}

async fn prepare_cycle_task_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateCycle {
            path, title, tasks, ..
        } => {
            let sequence_path = path.parent().expect("cycle path has a sequence parent");
            let sequence = resolve_entity_path(connection, workspace_id, &sequence_path).await?;
            let context =
                require_sequence_context(connection, &sequence.entity_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(&sequence_path));
            }
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_cycles",
                "sequence_id",
                &sequence.entity_id,
                code,
                ordinal,
            )
            .await?;
            let cycle = new_entity(code, ordinal, title);
            let task_definitions =
                resolve_new_tasks(connection, workspace_id, &cycle.entity_id, tasks).await?;
            Ok(EventPayload::CycleCreated {
                initiative_id: context.initiative_id,
                sequence_id: sequence.entity_id,
                spec_revision_id: context.spec_revision_id,
                cycle,
                tasks: task_definitions,
            })
        }
        Command::AddTask { task, .. } => {
            let cycle_path = task.path.parent().expect("task path has a cycle parent");
            let cycle = resolve_entity_path(connection, workspace_id, &cycle_path).await?;
            let cycle_id = &cycle.entity_id;
            let context = require_cycle_context(connection, cycle_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(&cycle_path));
            }
            ensure_unique_entity(
                connection,
                "coordination_tasks",
                "cycle_id",
                cycle_id,
                task.path.code(),
                task.path.ordinal(),
            )
            .await?;
            if cycle_is_complete(connection, cycle_id).await? {
                return Err(StoreError::invalid_hierarchy_transition(
                    &cycle_path,
                    "is complete and cannot receive additional tasks",
                ));
            }
            let mut resolved = resolve_new_tasks(
                connection,
                workspace_id,
                cycle_id,
                std::slice::from_ref(task),
            )
            .await?;
            Ok(EventPayload::TaskAdded {
                initiative_id: context.initiative_id,
                sequence_id: context.sequence_id,
                cycle_id: cycle_id.clone(),
                task: resolved
                    .pop()
                    .expect("one normalized task produces one definition"),
            })
        }
        _ => unreachable!("cycle and task commands are routed by prepare_payload"),
    }
}

async fn prepare_entity_change_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::UpdateEntity {
            path,
            new_path,
            title,
            ..
        } => {
            let entity = resolve_entity_path(connection, workspace_id, path).await?;
            ensure_active(&entity).map_err(|error| error.with_hierarchy_path(path))?;
            ensure_active_ancestors(connection, &entity, workspace_id)
                .await
                .map_err(|error| error.with_hierarchy_path(path))?;
            let entity_kind = path.kind();
            let entity_id = &entity.entity_id;
            let current = EntityFields {
                code: new_path
                    .as_ref()
                    .map_or_else(|| entity.code.clone(), |path| path.code().to_owned()),
                ordinal: new_path
                    .as_ref()
                    .map_or(entity.ordinal, EntityPath::ordinal),
                title: title.clone().unwrap_or_else(|| entity.title.clone()),
            };
            let previous = EntityFields {
                code: entity.code,
                ordinal: entity.ordinal,
                title: entity.title,
            };
            if previous == current {
                return Err(StoreError::invalid_hierarchy_transition(
                    path,
                    "update does not change current state",
                ));
            }
            ensure_unique_code_for_update(
                connection,
                entity_kind,
                &entity.parent_id,
                entity_id,
                &current.code,
            )
            .await?;
            Ok(EventPayload::EntityUpdated {
                entity_kind,
                entity_id: entity_id.clone(),
                parent_id: Some(entity.parent_id),
                previous,
                current,
            })
        }
        Command::SetEntityArchived {
            path,
            archived,
            reason,
            ..
        } => {
            // Restoration is the only hierarchy mutation allowed to load an archived target.
            // Its ancestors must already be active, so restoration proceeds parent-first.
            let entity = resolve_entity_path(connection, workspace_id, path).await?;
            let entity_kind = path.kind();
            let entity_id = &entity.entity_id;
            if entity.archived == *archived {
                return Err(StoreError::invalid_hierarchy_transition(
                    path,
                    format!(
                        "is already {}",
                        if *archived { "archived" } else { "active" }
                    ),
                ));
            }
            ensure_active_ancestors(connection, &entity, workspace_id)
                .await
                .map_err(|error| error.with_hierarchy_path(path))?;
            Ok(EventPayload::EntityArchiveChanged {
                entity_kind,
                entity_id: entity_id.clone(),
                archived: *archived,
                reason: reason.clone(),
            })
        }
        _ => unreachable!("entity change commands are routed by prepare_payload"),
    }
}

async fn prepare_revision_binding_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::AdoptSpecRevision {
            sequence_path,
            spec_revision_path,
            ..
        } => {
            let sequence = resolve_entity_path(connection, workspace_id, sequence_path).await?;
            let sequence_id = &sequence.entity_id;
            let spec_revision_id =
                resolve_revision_path(connection, workspace_id, spec_revision_path).await?;
            let context = require_sequence_context(connection, sequence_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(sequence_path));
            }
            require_sequence_spec_revision(
                connection,
                &spec_revision_id,
                &context.project_id,
                &context.initiative_id,
                workspace_id,
            )
            .await?;
            if context.spec_revision_id == spec_revision_id {
                return Err(StoreError::invalid_hierarchy_transition(
                    sequence_path,
                    format!(
                        "already adopts specification revision '{}'",
                        spec_revision_path.as_str()
                    ),
                ));
            }
            Ok(EventPayload::SequenceSpecRevisionAdopted {
                sequence_id: sequence_id.clone(),
                previous_spec_revision_id: context.spec_revision_id,
                spec_revision_id,
            })
        }
        Command::RebaseCycle {
            cycle_path,
            spec_revision_path,
            reason,
            ..
        } => {
            let cycle = resolve_entity_path(connection, workspace_id, cycle_path).await?;
            let cycle_id = &cycle.entity_id;
            let spec_revision_id =
                resolve_revision_path(connection, workspace_id, spec_revision_path).await?;
            let context = require_cycle_context(connection, cycle_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(cycle_path));
            }
            require_sequence_spec_revision(
                connection,
                &spec_revision_id,
                &context.project_id,
                &context.initiative_id,
                workspace_id,
            )
            .await?;
            if context.spec_revision_id == spec_revision_id {
                return Err(StoreError::invalid_hierarchy_transition(
                    cycle_path,
                    format!(
                        "already uses specification revision '{}'",
                        spec_revision_path.as_str()
                    ),
                ));
            }
            if cycle_is_complete(connection, cycle_id).await? {
                return Err(StoreError::invalid_hierarchy_transition(
                    cycle_path,
                    "is complete and retains the specification revision it executed against",
                ));
            }
            Ok(EventPayload::CycleRebased {
                cycle_id: cycle_id.clone(),
                previous_spec_revision_id: context.spec_revision_id,
                spec_revision_id,
                reason: reason.clone(),
            })
        }
        _ => unreachable!("revision binding commands are routed by prepare_payload"),
    }
}

async fn prepare_task_state_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CheckOutNextTask { scope, .. } => {
            let ids = resolve_scope_ids(connection, workspace_id, scope.as_ref()).await?;
            validate_checkout_filters(
                connection,
                workspace_id,
                scope.as_ref(),
                ids.project.as_deref(),
                ids.initiative.as_deref(),
                ids.sequence.as_deref(),
                ids.cycle.as_deref(),
            )
            .await?;
            let candidate = select_ready_task(
                connection,
                workspace_id,
                ids.project.as_deref(),
                ids.initiative.as_deref(),
                ids.sequence.as_deref(),
                ids.cycle.as_deref(),
            )
            .await?
            .ok_or(StoreError::NoReadyTask)?;
            Ok(EventPayload::TaskCheckedOut {
                task_id: candidate.task_id,
            })
        }
        Command::CheckInTask {
            task_path, note, ..
        } => {
            let task_entity = resolve_entity_path(connection, workspace_id, task_path).await?;
            let task_id = &task_entity.entity_id;
            let task = require_task_state(connection, task_id, workspace_id).await?;
            if let Some(archived) = task.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(task_path));
            }
            if !matches!(task.status, TaskStatus::CheckedOut | TaskStatus::Blocked) {
                return Err(StoreError::invalid_hierarchy_transition(
                    task_path,
                    "must be checked out or blocked before it can be checked in",
                ));
            }
            Ok(EventPayload::TaskCheckedIn {
                task_id: task_id.clone(),
                previous: task.status,
                checked_out_by_workspace_id: task.checked_out_by_workspace_id.ok_or_else(|| {
                    StoreError::CorruptProjection(format!(
                        "task '{task_id}' is checked out without a workspace owner"
                    ))
                })?,
                note: note.clone(),
            })
        }
        Command::SetTaskState {
            task_path,
            transition,
            note,
            ..
        } => {
            let task_entity = resolve_entity_path(connection, workspace_id, task_path).await?;
            let task_id = &task_entity.entity_id;
            let task = require_task_state(connection, task_id, workspace_id).await?;
            if let Some(archived) = task.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(task_path));
            }
            let current = match transition {
                TaskTransition::Complete => {
                    require_checked_out(&task, task_path)?;
                    TaskStatus::Completed
                }
                TaskTransition::Block => {
                    require_checked_out(&task, task_path)?;
                    TaskStatus::Blocked
                }
            };
            Ok(EventPayload::TaskStateChanged {
                task_id: task_id.clone(),
                previous: task.status,
                current,
                note: note.clone(),
            })
        }
        _ => unreachable!("task state commands are routed by prepare_payload"),
    }
}

async fn prepare_git_record_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::RecordGitCommit {
            target_path,
            commit,
            ..
        } => {
            let entity = resolve_entity_path(connection, workspace_id, target_path).await?;
            let entity_kind = target_path.kind();
            let entity_id = &entity.entity_id;
            require_active_entity_hierarchy(connection, entity_kind, entity_id, workspace_id)
                .await
                .map_err(|error| error.with_hierarchy_path(target_path))?;
            let project =
                require_project_for_entity(connection, entity_kind, entity_id, workspace_id)
                    .await?;
            if project.repository != commit.repository {
                return Err(StoreError::RepositoryMismatch {
                    expected: project.repository,
                    actual: commit.repository.clone(),
                });
            }
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_git_commits WHERE workspace_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_owned()),
                    Value::Text(commit.repository.clone()),
                    Value::Text(commit.commit_sha.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::invalid_hierarchy_transition(
                    target_path,
                    format!(
                        "already has Git commit '{}' attributed in repository '{}'",
                        commit.commit_sha, commit.repository
                    ),
                ));
            }
            Ok(EventPayload::GitCommitRecorded {
                entity_kind,
                entity_id: entity_id.clone(),
                commit: commit.clone(),
            })
        }
        _ => unreachable!("Git record commands are routed by prepare_payload"),
    }
}

async fn prepare_git_supersession_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::SupersedeGitCommit {
            commit,
            replacement,
            reason,
            ..
        } => {
            let previous = require_git_commit_attribution(connection, workspace_id, commit).await?;
            let resolved_replacement = if let Some(replacement) = replacement {
                let replacement_path = replacement.target_path.clone();
                let entity =
                    resolve_entity_path(connection, workspace_id, &replacement_path).await?;
                let entity_kind = replacement_path.kind();
                require_active_entity_hierarchy(
                    connection,
                    entity_kind,
                    &entity.entity_id,
                    workspace_id,
                )
                .await
                .map_err(|error| error.with_hierarchy_path(&replacement_path))?;
                let project = require_project_for_entity(
                    connection,
                    entity_kind,
                    &entity.entity_id,
                    workspace_id,
                )
                .await?;
                if project.repository != commit.repository {
                    return Err(StoreError::RepositoryMismatch {
                        expected: project.repository,
                        actual: commit.repository.clone(),
                    });
                }
                let replacement = GitCommitAttributionDefinition {
                    entity_kind,
                    entity_id: entity.entity_id,
                    commit: replacement.commit.clone(),
                };
                if previous == replacement {
                    return Err(StoreError::invalid_hierarchy_transition(
                        &replacement_path,
                        "replacement must change the Git SHA or hierarchy target",
                    ));
                }
                if replacement.commit.commit_sha != commit.commit_sha
                    && scalar_exists(
                        connection,
                        "SELECT 1 FROM coordination_git_commits WHERE workspace_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
                        vec![
                            Value::Text(workspace_id.to_owned()),
                            Value::Text(commit.repository.clone()),
                            Value::Text(replacement.commit.commit_sha.clone()),
                        ],
                    )
                    .await?
                {
                    return Err(StoreError::invalid_hierarchy_transition(
                        &replacement_path,
                        format!(
                            "already has replacement Git commit '{}' attributed in repository '{}'",
                            replacement.commit.commit_sha, replacement.commit.repository
                        ),
                    ));
                }
                Some(replacement)
            } else {
                None
            };
            Ok(EventPayload::GitCommitSuperseded {
                previous,
                replacement: resolved_replacement,
                reason: reason.clone(),
            })
        }
        _ => unreachable!("Git supersession commands are routed by prepare_payload"),
    }
}

async fn prepare_coordination_run_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateCoordinationRun {
            owner_project_path,
            code,
            ordinal,
            title,
            kind,
            participants,
            ..
        } => {
            let owner_entity =
                resolve_entity_path(connection, workspace_id, owner_project_path).await?;
            let owner_project_id = &owner_entity.entity_id;
            let owner = require_project(connection, owner_project_id, workspace_id).await?;
            if owner.archived {
                return Err(StoreError::ArchivedHierarchyEntity {
                    entity_kind: EntityKind::Project,
                    path: owner_project_path.as_str().to_owned(),
                });
            }
            ensure_unique_entity(
                connection,
                "coordination_runs",
                "owner_project_id",
                owner_project_id,
                code,
                *ordinal,
            )
            .await?;
            let mut definitions = Vec::with_capacity(participants.len());
            for participant in participants {
                let participant_entity =
                    resolve_entity_path(connection, workspace_id, &participant.project_path)
                        .await?;
                let project =
                    require_project(connection, &participant_entity.entity_id, workspace_id)
                        .await?;
                if project.archived {
                    return Err(StoreError::ArchivedHierarchyEntity {
                        entity_kind: EntityKind::Project,
                        path: participant.project_path.as_str().to_owned(),
                    });
                }
                definitions.push(CoordinationParticipantDefinition {
                    project_id: participant_entity.entity_id,
                    ordinal: participant.ordinal,
                    role: participant.role.clone(),
                });
            }
            Ok(EventPayload::CoordinationRunCreated {
                owner_project_id: owner_project_id.clone(),
                run: CoordinationRunDefinition {
                    run_id: Uuid::now_v7().to_string(),
                    code: code.clone(),
                    ordinal: *ordinal,
                    title: title.clone(),
                    kind: kind.clone(),
                },
                participants: definitions,
            })
        }
        _ => unreachable!("coordination run commands are routed by prepare_payload"),
    }
}

async fn prepare_coordination_run_state_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::SetCoordinationRunState {
            run_id,
            transition,
            note,
            ..
        } => {
            let run = require_run(connection, run_id, workspace_id).await?;
            let current = match (run.status, transition) {
                (CoordinationRunStatus::Planned, CoordinationRunTransition::Activate)
                | (CoordinationRunStatus::Blocked, CoordinationRunTransition::Resume) => {
                    CoordinationRunStatus::Active
                }
                (CoordinationRunStatus::Active, CoordinationRunTransition::Block) => {
                    CoordinationRunStatus::Blocked
                }
                (CoordinationRunStatus::Active, CoordinationRunTransition::Complete) => {
                    if scalar_exists(
                        connection,
                        "SELECT 1 FROM coordination_handoffs WHERE run_id = ? AND status NOT IN ('integrated', 'superseded') LIMIT 1",
                        vec![Value::Text(run_id.clone())],
                    )
                    .await?
                    {
                        return Err(StoreError::InvalidTransition(
                            "a coordination run can complete only after every handoff is integrated or superseded".into(),
                        ));
                    }
                    CoordinationRunStatus::Completed
                }
                (status, CoordinationRunTransition::Supersede) if !status.is_terminal() => {
                    CoordinationRunStatus::Superseded
                }
                _ => {
                    return Err(StoreError::InvalidTransition(format!(
                        "coordination run '{run_id}' cannot apply {transition:?} while {}",
                        run.status.as_str()
                    )));
                }
            };
            Ok(EventPayload::CoordinationRunStateChanged {
                run_id: run_id.clone(),
                previous: run.status,
                current,
                note: note.clone(),
            })
        }
        _ => unreachable!("coordination run state commands are routed by prepare_payload"),
    }
}

async fn prepare_handoff_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::IssueHandoff {
            run_id,
            issuer_project_path,
            recipient_project_path,
            code,
            ordinal,
            objective,
            ..
        } => {
            let run = require_run(connection, run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active {
                return Err(StoreError::InvalidTransition(
                    "handoffs can be issued only while their coordination run is active".into(),
                ));
            }
            let issuer_project_id =
                resolve_entity_path(connection, workspace_id, issuer_project_path)
                    .await?
                    .entity_id;
            let recipient_project_id =
                resolve_entity_path(connection, workspace_id, recipient_project_path)
                    .await?
                    .entity_id;
            for (project_path, project_id) in [
                (issuer_project_path, &issuer_project_id),
                (recipient_project_path, &recipient_project_id),
            ] {
                if !scalar_exists(
                    connection,
                    "SELECT 1 FROM coordination_run_participants WHERE run_id = ? AND project_id = ? LIMIT 1",
                    vec![Value::Text(run_id.clone()), Value::Text(project_id.clone())],
                )
                .await?
                {
                    return Err(StoreError::invalid_hierarchy_filter(
                        project_path,
                        format!("is not a participant in coordination run '{run_id}'"),
                    ));
                }
            }
            ensure_unique_entity(
                connection,
                "coordination_handoffs",
                "run_id",
                run_id,
                code,
                *ordinal,
            )
            .await?;
            Ok(EventPayload::HandoffIssued {
                run_id: run_id.clone(),
                handoff: HandoffDefinition {
                    handoff_id: Uuid::now_v7().to_string(),
                    code: code.clone(),
                    ordinal: *ordinal,
                    objective: objective.clone(),
                    issuer_project_id,
                    recipient_project_id,
                },
            })
        }
        _ => unreachable!("handoff commands are routed by prepare_payload"),
    }
}

async fn prepare_candidate_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::PublishCandidate {
            handoff_id,
            repository,
            commit_sha,
            report_uri,
            report_digest,
            ..
        } => {
            let handoff = require_handoff(connection, handoff_id, workspace_id).await?;
            let run = require_run(connection, &handoff.run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active {
                return Err(StoreError::InvalidTransition(
                    "candidates can be published only while their coordination run is active"
                        .into(),
                ));
            }
            if handoff.blocked_reason.is_some() {
                return Err(StoreError::InvalidTransition(
                    "blocked handoffs cannot publish candidates".into(),
                ));
            }
            if !matches!(
                handoff.status,
                HandoffStatus::Issued | HandoffStatus::Rejected
            ) {
                return Err(StoreError::InvalidTransition(format!(
                    "handoff '{handoff_id}' cannot publish a candidate while {}",
                    handoff.status.as_str()
                )));
            }
            let project =
                require_project(connection, &handoff.recipient_project_id, workspace_id).await?;
            if project.repository != *repository {
                return Err(StoreError::RepositoryMismatch {
                    expected: project.repository,
                    actual: repository.clone(),
                });
            }
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_candidates WHERE workspace_id = ? AND handoff_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_owned()),
                    Value::Text(handoff_id.clone()),
                    Value::Text(repository.clone()),
                    Value::Text(commit_sha.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::InvalidTransition(
                    "this immutable candidate has already been published".into(),
                ));
            }
            Ok(EventPayload::CandidatePublished {
                handoff_id: handoff_id.clone(),
                candidate: CandidateDefinition {
                    candidate_id: Uuid::now_v7().to_string(),
                    project_id: handoff.recipient_project_id,
                    repository: repository.clone(),
                    commit_sha: commit_sha.clone(),
                    report_uri: report_uri.clone(),
                    report_digest: report_digest.clone(),
                },
            })
        }
        _ => unreachable!("candidate commands are routed by prepare_payload"),
    }
}

async fn prepare_handoff_state_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::SetHandoffState {
            handoff_id,
            transition,
            note,
            ..
        } => {
            let handoff = require_handoff(connection, handoff_id, workspace_id).await?;
            let run = require_run(connection, &handoff.run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active
                && *transition != HandoffTransition::Supersede
            {
                return Err(StoreError::InvalidTransition(
                    "handoff state can advance only while its coordination run is active".into(),
                ));
            }
            if handoff.blocked_reason.is_some()
                && matches!(
                    transition,
                    HandoffTransition::Accept | HandoffTransition::Integrate
                )
            {
                return Err(StoreError::InvalidTransition(
                    "blocked handoffs cannot be accepted or integrated".into(),
                ));
            }
            let current = match (handoff.status, transition) {
                (HandoffStatus::CandidatePublished, HandoffTransition::Accept) => {
                    HandoffStatus::Accepted
                }
                (HandoffStatus::CandidatePublished, HandoffTransition::Reject) => {
                    HandoffStatus::Rejected
                }
                (HandoffStatus::Accepted, HandoffTransition::Integrate) => {
                    HandoffStatus::Integrated
                }
                (status, HandoffTransition::Supersede) if !status.is_terminal() => {
                    HandoffStatus::Superseded
                }
                _ => {
                    return Err(StoreError::InvalidTransition(format!(
                        "handoff '{handoff_id}' cannot apply {transition:?} while {}",
                        handoff.status.as_str()
                    )));
                }
            };
            Ok(EventPayload::HandoffStateChanged {
                handoff_id: handoff_id.clone(),
                previous: handoff.status,
                current,
                note: note.clone(),
            })
        }
        Command::SetHandoffBlocked {
            handoff_id,
            blocked,
            reason,
            ..
        } => {
            let handoff = require_handoff(connection, handoff_id, workspace_id).await?;
            let run = require_run(connection, &handoff.run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active {
                return Err(StoreError::InvalidTransition(
                    "handoff blockers can change only while their coordination run is active"
                        .into(),
                ));
            }
            if handoff.status.is_terminal() {
                return Err(StoreError::InvalidTransition(
                    "terminal handoffs cannot change blocker state".into(),
                ));
            }
            if *blocked == handoff.blocked_reason.is_some() {
                return Err(StoreError::InvalidTransition(format!(
                    "handoff '{handoff_id}' is already {}",
                    if *blocked { "blocked" } else { "unblocked" }
                )));
            }
            Ok(EventPayload::HandoffBlockChanged {
                handoff_id: handoff_id.clone(),
                blocked: *blocked,
                reason: reason.clone(),
            })
        }
        _ => unreachable!("handoff state commands are routed by prepare_payload"),
    }
}

fn new_entity(code: &str, ordinal: u32, title: &str) -> EntityDefinition {
    EntityDefinition {
        entity_id: Uuid::now_v7().to_string(),
        code: code.to_owned(),
        ordinal,
        title: title.to_owned(),
    }
}

async fn resolve_new_tasks(
    connection: &Connection,
    workspace_id: &str,
    cycle_id: &str,
    tasks: &[NormalizedTaskInput],
) -> Result<Vec<TaskDefinition>, StoreError> {
    let ids = tasks
        .iter()
        .map(|task| (task.path.as_str().to_owned(), Uuid::now_v7().to_string()))
        .collect::<HashMap<_, _>>();
    let mut definitions = Vec::with_capacity(tasks.len());

    for task in tasks {
        let entity_id = ids
            .get(task.path.as_str())
            .expect("every normalized task has a generated identity")
            .clone();
        let mut dependencies = Vec::with_capacity(task.depends_on.len());
        let mut seen = HashSet::with_capacity(task.depends_on.len());
        for authored in &task.depends_on {
            let dependency_id = if let Some(local_id) = ids.get(authored.as_str()) {
                local_id.clone()
            } else {
                let dependency = resolve_entity_path(connection, workspace_id, authored).await?;
                require_task_dependency(
                    connection,
                    &dependency.entity_id,
                    cycle_id,
                    workspace_id,
                    &task.path,
                    authored,
                )
                .await?;
                dependency.entity_id
            };
            if dependency_id == entity_id {
                return Err(StoreError::invalid_hierarchy_dependency(
                    &task.path,
                    Some(authored),
                    "cannot depend on itself",
                ));
            }
            if seen.insert(dependency_id.clone()) {
                dependencies.push(dependency_id);
            }
        }
        definitions.push(TaskDefinition {
            entity: EntityDefinition {
                entity_id,
                code: task.path.code().to_owned(),
                ordinal: task.path.ordinal(),
                title: task.title.clone(),
            },
            depends_on_task_ids: dependencies,
        });
    }
    ensure_acyclic_dependencies(&definitions, tasks)?;
    Ok(definitions)
}

fn ensure_acyclic_dependencies(
    definitions: &[TaskDefinition],
    authored_tasks: &[NormalizedTaskInput],
) -> Result<(), StoreError> {
    let local_ids = definitions
        .iter()
        .map(|task| task.entity.entity_id.as_str())
        .collect::<HashSet<_>>();
    let edges = definitions.iter().flat_map(|task| {
        task.depends_on_task_ids
            .iter()
            .filter(|dependency| local_ids.contains(dependency.as_str()))
            .map(|dependency| (task.entity.entity_id.as_str(), dependency.as_str()))
    });
    if dependency_graph_has_cycle(edges) {
        let cycle_path = authored_tasks
            .first()
            .and_then(|task| task.path.parent())
            .expect("a dependency cycle contains at least one task");
        return Err(StoreError::invalid_hierarchy_dependency(
            &cycle_path,
            None,
            "contains a cyclic task dependency graph",
        ));
    }
    Ok(())
}

fn dependency_graph_has_cycle<'a>(edges: impl IntoIterator<Item = (&'a str, &'a str)>) -> bool {
    let mut indegree = HashMap::<&str, usize>::new();
    let mut dependents = HashMap::<&str, Vec<&str>>::new();
    for (task_id, dependency_id) in edges {
        *indegree.entry(task_id).or_default() += 1;
        indegree.entry(dependency_id).or_default();
        dependents.entry(dependency_id).or_default().push(task_id);
    }

    let mut ready = indegree
        .iter()
        .filter_map(|(task_id, degree)| (*degree == 0).then_some(*task_id))
        .collect::<Vec<_>>();
    let mut visited = 0_usize;
    while let Some(task_id) = ready.pop() {
        visited += 1;
        for dependent in dependents.get(task_id).into_iter().flatten() {
            let degree = indegree
                .get_mut(dependent)
                .expect("every dependent is present in the graph");
            *degree -= 1;
            if *degree == 0 {
                ready.push(dependent);
            }
        }
    }
    visited != indegree.len()
}

pub(crate) async fn apply_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    apply_event_projection(
        connection,
        workspace_id,
        actor_workspace_id,
        payload,
        sequence,
    )
    .await?;
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = ? WHERE singleton = 1",
            vec![Value::Integer(sequence)],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn apply_event_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::ProjectCreated { .. } | EventPayload::InitiativeCreated { .. } => {
            apply_hierarchy_root_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::SpecRevisionPublished { .. }
        | EventPayload::RepositoryHistoryImported { .. } => {
            apply_revision_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                payload,
                sequence,
            )
            .await
        }
        EventPayload::SequenceCreated { .. } => {
            apply_sequence_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::CycleCreated { .. } => {
            apply_cycle_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::TaskAdded { .. } => {
            apply_task_addition_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::EntityUpdated { .. }
        | EventPayload::EntityArchiveChanged { .. }
        | EventPayload::SequenceSpecRevisionAdopted { .. }
        | EventPayload::CycleRebased { .. } => {
            apply_entity_change_projection(connection, payload, sequence).await
        }
        EventPayload::TaskCheckedOut { .. }
        | EventPayload::TaskCheckedIn { .. }
        | EventPayload::TaskStateChanged { .. } => {
            apply_task_state_projection(connection, actor_workspace_id, payload, sequence).await
        }
        EventPayload::GitCommitRecorded { .. } => {
            apply_git_record_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                payload,
                sequence,
            )
            .await
        }
        EventPayload::GitCommitSuperseded { .. } => {
            apply_git_supersession_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                payload,
                sequence,
            )
            .await
        }
        EventPayload::CoordinationRunCreated { .. }
        | EventPayload::CoordinationRunStateChanged { .. } => {
            apply_coordination_run_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::HandoffIssued { .. } => {
            apply_handoff_issue_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::HandoffStateChanged { .. } | EventPayload::HandoffBlockChanged { .. } => {
            apply_handoff_state_projection(connection, payload, sequence).await
        }
        EventPayload::CandidatePublished { .. } => {
            apply_candidate_projection(connection, workspace_id, payload, sequence).await
        }
    }
}

async fn apply_hierarchy_root_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::ProjectCreated { project } => {
            connection
                .execute(
                    "INSERT INTO coordination_projects (entity_id, workspace_id, code, ordinal, title, repository, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(project.entity.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project.entity.code.clone()),
                        Value::Integer(i64::from(project.entity.ordinal)),
                        Value::Text(project.entity.title.clone()),
                        Value::Text(project.repository.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::InitiativeCreated {
            project_id,
            initiative,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_initiatives (entity_id, workspace_id, project_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(initiative.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id.clone()),
                        Value::Text(initiative.code.clone()),
                        Value::Integer(i64::from(initiative.ordinal)),
                        Value::Text(initiative.title.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("hierarchy root events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_revision_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::SpecRevisionPublished {
            owner_kind,
            owner_id,
            spec_revision,
        } => {
            let project_id = match owner_kind {
                RevisionOwnerKind::Project => owner_id.clone(),
                RevisionOwnerKind::Initiative => scalar_text(
                    connection,
                    "SELECT project_id FROM coordination_initiatives WHERE entity_id = ? LIMIT 1",
                    vec![Value::Text(owner_id.clone())],
                )
                .await?,
            };
            connection
                .execute(
                    "INSERT INTO coordination_spec_revisions (spec_revision_id, workspace_id, project_id, owner_kind, owner_id, revision, artifact_uri, artifact_digest, published_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(spec_revision.spec_revision_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id),
                        Value::Text(owner_kind.as_str().to_owned()),
                        Value::Text(owner_id.clone()),
                        Value::Text(spec_revision.revision.clone()),
                        Value::Text(spec_revision.artifact_uri.clone()),
                        Value::Text(spec_revision.artifact_digest.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::RepositoryHistoryImported { import, .. } => {
            apply_repository_history_import_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                import,
                sequence,
            )
            .await?;
        }
        _ => unreachable!("revision events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_sequence_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::SequenceCreated {
            initiative_id,
            spec_revision_id,
            sequence: entity,
        } => {
            let project_id = scalar_text(
                connection,
                "SELECT project_id FROM coordination_initiatives WHERE entity_id = ? LIMIT 1",
                vec![Value::Text(initiative_id.clone())],
            )
            .await?;
            connection
                .execute(
                    "INSERT INTO coordination_sequences (entity_id, workspace_id, project_id, initiative_id, spec_revision_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(entity.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id),
                        Value::Text(initiative_id.clone()),
                        Value::Text(spec_revision_id.clone()),
                        Value::Text(entity.code.clone()),
                        Value::Integer(i64::from(entity.ordinal)),
                        Value::Text(entity.title.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("sequence events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_cycle_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::CycleCreated {
            initiative_id,
            sequence_id,
            spec_revision_id,
            cycle,
            tasks,
        } => {
            let project_id = scalar_text(
                connection,
                "SELECT project_id FROM coordination_sequences WHERE entity_id = ? LIMIT 1",
                vec![Value::Text(sequence_id.clone())],
            )
            .await?;
            connection
                .execute(
                    "INSERT INTO coordination_cycles (entity_id, workspace_id, project_id, initiative_id, sequence_id, spec_revision_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(cycle.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id.clone()),
                        Value::Text(initiative_id.clone()),
                        Value::Text(sequence_id.clone()),
                        Value::Text(spec_revision_id.clone()),
                        Value::Text(cycle.code.clone()),
                        Value::Integer(i64::from(cycle.ordinal)),
                        Value::Text(cycle.title.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            let location = TaskLocation {
                workspace: workspace_id,
                project: &project_id,
                initiative: initiative_id,
                sequence: sequence_id,
                cycle: &cycle.entity_id,
            };
            for task in tasks {
                insert_task_row(connection, &location, task, sequence).await?;
            }
            for task in tasks {
                insert_task_dependencies(connection, task).await?;
            }
        }
        _ => unreachable!("cycle events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_task_addition_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::TaskAdded {
            initiative_id,
            sequence_id,
            cycle_id,
            task,
        } => {
            let project_id = scalar_text(
                connection,
                "SELECT project_id FROM coordination_cycles WHERE entity_id = ? LIMIT 1",
                vec![Value::Text(cycle_id.clone())],
            )
            .await?;
            let location = TaskLocation {
                workspace: workspace_id,
                project: &project_id,
                initiative: initiative_id,
                sequence: sequence_id,
                cycle: cycle_id,
            };
            insert_task_row(connection, &location, task, sequence).await?;
            insert_task_dependencies(connection, task).await?;
        }
        _ => unreachable!("task addition events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_entity_change_projection(
    connection: &Connection,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::EntityUpdated {
            entity_kind,
            entity_id,
            parent_id: _,
            previous: _,
            current,
        } => {
            apply_entity_update(connection, *entity_kind, entity_id, current, sequence).await?;
        }
        EventPayload::EntityArchiveChanged {
            entity_kind,
            entity_id,
            archived,
            ..
        } => {
            let table = entity_table(*entity_kind);
            let sql =
                format!("UPDATE {table} SET archived = ?, last_sequence = ? WHERE entity_id = ?");
            connection
                .execute(
                    sql,
                    vec![
                        Value::Integer(i64::from(*archived)),
                        Value::Integer(sequence),
                        Value::Text(entity_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::SequenceSpecRevisionAdopted {
            sequence_id,
            spec_revision_id,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_sequences SET spec_revision_id = ?, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(spec_revision_id.clone()),
                        Value::Integer(sequence),
                        Value::Text(sequence_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::CycleRebased {
            cycle_id,
            spec_revision_id,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_cycles SET spec_revision_id = ?, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(spec_revision_id.clone()),
                        Value::Integer(sequence),
                        Value::Text(cycle_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("entity change events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_task_state_projection(
    connection: &Connection,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::TaskCheckedOut { task_id } => {
            execute_task_update(
                connection,
                "UPDATE coordination_tasks SET status = 'checked_out', checked_out_by_workspace_id = ?, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                vec![
                    Value::Text(actor_workspace_id.to_owned()),
                    Value::Integer(sequence),
                    Value::Text(task_id.clone()),
                ],
                task_id,
            )
            .await?;
        }
        EventPayload::TaskCheckedIn { task_id, .. } => {
            execute_task_update(
                connection,
                "UPDATE coordination_tasks SET status = 'pending', checked_out_by_workspace_id = NULL, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                vec![Value::Integer(sequence), Value::Text(task_id.clone())],
                task_id,
            )
            .await?;
        }
        EventPayload::TaskStateChanged {
            task_id,
            current,
            note,
            ..
        } => {
            if *current == TaskStatus::Blocked {
                execute_task_update(
                    connection,
                    "UPDATE coordination_tasks SET status = 'blocked', blocked_reason = ?, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        note.clone().map_or(Value::Null, Value::Text),
                        Value::Integer(sequence),
                        Value::Text(task_id.clone()),
                    ],
                    task_id,
                )
                .await?;
            } else {
                execute_task_update(
                    connection,
                    "UPDATE coordination_tasks SET status = ?, checked_out_by_workspace_id = NULL, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(current.as_str().to_owned()),
                        Value::Integer(sequence),
                        Value::Text(task_id.clone()),
                    ],
                    task_id,
                )
                .await?;
            }
        }
        _ => unreachable!("task state events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn execute_task_update(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
    task_id: &str,
) -> Result<(), StoreError> {
    let changed = connection
        .execute(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    if changed == 1 {
        Ok(())
    } else {
        Err(StoreError::CorruptProjection(format!(
            "task state event references missing task '{task_id}'"
        )))
    }
}

async fn apply_git_record_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::GitCommitRecorded {
            entity_kind,
            entity_id,
            commit,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(entity_kind.as_str().to_owned()),
                        Value::Text(commit.repository.clone()),
                        Value::Text(commit.commit_sha.clone()),
                        Value::Text(actor_workspace_id.to_owned()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            let table = entity_table(*entity_kind);
            connection
                .execute(
                    format!("UPDATE {table} SET last_sequence = ? WHERE entity_id = ?"),
                    vec![Value::Integer(sequence), Value::Text(entity_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("Git record events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_git_supersession_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::GitCommitSuperseded {
            previous,
            replacement,
            ..
        } => {
            let deleted = connection
                .execute(
                    "DELETE FROM coordination_git_commits WHERE entity_id = ? AND workspace_id = ? AND entity_kind = ? AND repository = ? AND commit_sha = ?",
                    vec![
                        Value::Text(previous.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(previous.entity_kind.as_str().to_owned()),
                        Value::Text(previous.commit.repository.clone()),
                        Value::Text(previous.commit.commit_sha.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            if deleted != 1 {
                return Err(StoreError::CorruptProjection(format!(
                    "superseded Git commit '{}' is not the current attribution in repository '{}'",
                    previous.commit.commit_sha, previous.commit.repository
                )));
            }
            let previous_table = entity_table(previous.entity_kind);
            connection
                .execute(
                    format!("UPDATE {previous_table} SET last_sequence = ? WHERE entity_id = ?"),
                    vec![
                        Value::Integer(sequence),
                        Value::Text(previous.entity_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;

            if let Some(replacement) = replacement {
                connection
                    .execute(
                        "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                        vec![
                            Value::Text(replacement.entity_id.clone()),
                            Value::Text(workspace_id.to_owned()),
                            Value::Text(replacement.entity_kind.as_str().to_owned()),
                            Value::Text(replacement.commit.repository.clone()),
                            Value::Text(replacement.commit.commit_sha.clone()),
                            Value::Text(actor_workspace_id.to_owned()),
                            Value::Integer(sequence),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
                let replacement_table = entity_table(replacement.entity_kind);
                connection
                    .execute(
                        format!(
                            "UPDATE {replacement_table} SET last_sequence = ? WHERE entity_id = ?"
                        ),
                        vec![
                            Value::Integer(sequence),
                            Value::Text(replacement.entity_id.clone()),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
            }
        }
        _ => unreachable!("Git supersession events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_coordination_run_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::CoordinationRunCreated {
            owner_project_id,
            run,
            participants,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, 'planned', NULL, ?)",
                    vec![
                        Value::Text(run.run_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(owner_project_id.clone()),
                        Value::Text(run.code.clone()),
                        Value::Integer(i64::from(run.ordinal)),
                        Value::Text(run.title.clone()),
                        Value::Text(run.kind.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            for participant in participants {
                connection
                    .execute(
                        "INSERT INTO coordination_run_participants (run_id, project_id, ordinal, role) VALUES (?, ?, ?, ?)",
                        vec![
                            Value::Text(run.run_id.clone()),
                            Value::Text(participant.project_id.clone()),
                            Value::Integer(i64::from(participant.ordinal)),
                            Value::Text(participant.role.clone()),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
            }
        }
        EventPayload::CoordinationRunStateChanged {
            run_id,
            current,
            note,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_runs SET status = ?, note = ?, last_sequence = ? WHERE run_id = ?",
                    vec![
                        Value::Text(current.as_str().to_owned()),
                        note.clone().map_or(Value::Null, Value::Text),
                        Value::Integer(sequence),
                        Value::Text(run_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("coordination run events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_handoff_issue_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::HandoffIssued { run_id, handoff } => {
            connection
                .execute(
                    "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'issued', NULL, NULL, ?)",
                    vec![
                        Value::Text(handoff.handoff_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(run_id.clone()),
                        Value::Text(handoff.issuer_project_id.clone()),
                        Value::Text(handoff.recipient_project_id.clone()),
                        Value::Text(handoff.code.clone()),
                        Value::Integer(i64::from(handoff.ordinal)),
                        Value::Text(handoff.objective.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            connection
                .execute(
                    "UPDATE coordination_runs SET last_sequence = ? WHERE run_id = ?",
                    vec![Value::Integer(sequence), Value::Text(run_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("handoff issue events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_candidate_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::CandidatePublished {
            handoff_id,
            candidate,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(candidate.candidate_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(handoff_id.clone()),
                        Value::Text(candidate.project_id.clone()),
                        Value::Text(candidate.repository.clone()),
                        Value::Text(candidate.commit_sha.clone()),
                        Value::Text(candidate.report_uri.clone()),
                        Value::Text(candidate.report_digest.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            connection
                .execute(
                    "UPDATE coordination_handoffs SET status = 'candidate_published', note = NULL, last_sequence = ? WHERE handoff_id = ?",
                    vec![Value::Integer(sequence), Value::Text(handoff_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
            touch_run_for_handoff(connection, handoff_id, sequence).await?;
        }
        _ => unreachable!("candidate events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_handoff_state_projection(
    connection: &Connection,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::HandoffStateChanged {
            handoff_id,
            current,
            note,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_handoffs SET status = ?, note = ?, last_sequence = ? WHERE handoff_id = ?",
                    vec![
                        Value::Text(current.as_str().to_owned()),
                        note.clone().map_or(Value::Null, Value::Text),
                        Value::Integer(sequence),
                        Value::Text(handoff_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            touch_run_for_handoff(connection, handoff_id, sequence).await?;
        }
        EventPayload::HandoffBlockChanged {
            handoff_id,
            blocked,
            reason,
        } => {
            connection
                .execute(
                    "UPDATE coordination_handoffs SET blocked_reason = ?, last_sequence = ? WHERE handoff_id = ?",
                    vec![
                        if *blocked {
                            Value::Text(reason.clone())
                        } else {
                            Value::Null
                        },
                        Value::Integer(sequence),
                        Value::Text(handoff_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            touch_run_for_handoff(connection, handoff_id, sequence).await?;
        }
        _ => unreachable!("handoff state events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn touch_run_for_handoff(
    connection: &Connection,
    handoff_id: &str,
    sequence: i64,
) -> Result<(), StoreError> {
    connection
        .execute(
            "UPDATE coordination_runs SET last_sequence = ? WHERE run_id = (SELECT run_id FROM coordination_handoffs WHERE handoff_id = ?)",
            vec![Value::Integer(sequence), Value::Text(handoff_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

struct TaskLocation<'a> {
    workspace: &'a str,
    project: &'a str,
    initiative: &'a str,
    sequence: &'a str,
    cycle: &'a str,
}

async fn insert_task_row(
    connection: &Connection,
    location: &TaskLocation<'_>,
    task: &TaskDefinition,
    sequence: i64,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO coordination_tasks (entity_id, workspace_id, project_id, initiative_id, sequence_id, cycle_id, code, ordinal, title, status, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', 0, ?)",
            vec![
                Value::Text(task.entity.entity_id.clone()),
                Value::Text(location.workspace.to_owned()),
                Value::Text(location.project.to_owned()),
                Value::Text(location.initiative.to_owned()),
                Value::Text(location.sequence.to_owned()),
                Value::Text(location.cycle.to_owned()),
                Value::Text(task.entity.code.clone()),
                Value::Integer(i64::from(task.entity.ordinal)),
                Value::Text(task.entity.title.clone()),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_task_dependencies(
    connection: &Connection,
    task: &TaskDefinition,
) -> Result<(), StoreError> {
    for dependency_id in &task.depends_on_task_ids {
        connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![
                    Value::Text(task.entity.entity_id.clone()),
                    Value::Text(dependency_id.clone()),
                ],
            )
            .await
            .map_err(StoreError::Backend)?;
    }
    Ok(())
}

async fn apply_entity_update(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    current: &EntityFields,
    sequence: i64,
) -> Result<(), StoreError> {
    let table = entity_table(kind);
    let sql = format!(
        "UPDATE {table} SET code = ?, ordinal = ?, title = ?, last_sequence = ? WHERE entity_id = ?"
    );
    connection
        .execute(
            sql,
            vec![
                Value::Text(current.code.clone()),
                Value::Integer(i64::from(current.ordinal)),
                Value::Text(current.title.clone()),
                Value::Integer(sequence),
                Value::Text(entity_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn rebuild_projection_if_needed(database: &Database) -> Result<(), StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(StoreError::Backend)?;
    let event_sequence = scalar_i64(
        &transaction,
        "SELECT COALESCE(MAX(sequence), 0) FROM coordination_events",
        Vec::new(),
    )
    .await?;
    let projection_sequence = scalar_i64(
        &transaction,
        "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
        Vec::new(),
    )
    .await?;
    audit_dependency_projection(&transaction).await?;
    if event_sequence == projection_sequence {
        transaction.commit().await.map_err(StoreError::Backend)?;
        return Ok(());
    }

    transaction
        .execute_batch(
            "DELETE FROM coordination_candidates;
             DELETE FROM coordination_handoffs;
             DELETE FROM coordination_run_participants;
             DELETE FROM coordination_runs;
             DELETE FROM coordination_git_commits;
             DELETE FROM coordination_task_dependency_closure;
             DELETE FROM coordination_task_dependencies;
             DELETE FROM coordination_tasks;
             DELETE FROM coordination_cycles;
             DELETE FROM coordination_sequences;
             DELETE FROM coordination_spec_revisions;
             DELETE FROM coordination_initiatives;
             DELETE FROM coordination_projects;
             UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1;",
        )
        .await
        .map_err(StoreError::Backend)?;

    let sql = format!("SELECT {EVENT_COLUMNS} FROM coordination_events ORDER BY sequence ASC");
    let mut rows = transaction
        .query(sql, Vec::<Value>::new())
        .await
        .map_err(StoreError::Backend)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        events.push(decode_stored_event(&row)?.event);
    }
    drop(rows);
    for event in events {
        apply_projection(
            &transaction,
            &event.workspace_id,
            &event.actor_workspace_id,
            &event.payload,
            event.sequence,
        )
        .await?;
    }
    audit_dependency_projection(&transaction).await?;
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(())
}

pub(crate) async fn audit_dependency_projection(connection: &Connection) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT d.task_id, d.depends_on_task_id
             FROM coordination_task_dependencies d
             LEFT JOIN coordination_tasks task ON task.entity_id = d.task_id
             LEFT JOIN coordination_tasks dependency ON dependency.entity_id = d.depends_on_task_id
             WHERE task.entity_id IS NULL
                OR dependency.entity_id IS NULL
                OR task.workspace_id <> dependency.workspace_id
                OR task.cycle_id <> dependency.cycle_id
             LIMIT 1",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    if rows.next().await.map_err(StoreError::Backend)?.is_some() {
        return Err(StoreError::CorruptProjection(
            "task dependency crosses a workspace or cycle boundary".into(),
        ));
    }
    drop(rows);

    let mut rows = connection
        .query(
            "SELECT task_id, depends_on_task_id
             FROM coordination_task_dependencies
             ORDER BY task_id, depends_on_task_id",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut edges = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        edges.push((
            row.get::<String>(0).map_err(StoreError::Backend)?,
            row.get::<String>(1).map_err(StoreError::Backend)?,
        ));
    }
    if dependency_graph_has_cycle(
        edges
            .iter()
            .map(|(task_id, dependency_id)| (task_id.as_str(), dependency_id.as_str())),
    ) {
        return Err(StoreError::CorruptProjection(
            "task dependency graph contains a cycle".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn rebuild_dependency_closure(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute_batch(
            "DELETE FROM coordination_task_dependency_closure;
             INSERT INTO coordination_task_dependency_closure (task_id, depends_on_task_id)
             SELECT task_id, depends_on_task_id
             FROM coordination_task_dependencies;",
        )
        .await
        .map_err(StoreError::Backend)?;

    loop {
        let inserted = connection
            .execute(
                "INSERT OR IGNORE INTO coordination_task_dependency_closure (task_id, depends_on_task_id)
                 SELECT path.task_id, edge.depends_on_task_id
                 FROM coordination_task_dependency_closure path
                 JOIN coordination_task_dependencies edge
                   ON edge.task_id = path.depends_on_task_id",
                Vec::<Value>::new(),
            )
            .await
            .map_err(StoreError::Backend)?;
        if inserted == 0 {
            break;
        }
    }

    if scalar_exists(
        connection,
        "SELECT 1
         FROM coordination_task_dependency_closure
         WHERE task_id = depends_on_task_id
         LIMIT 1",
        Vec::new(),
    )
    .await?
    {
        return Err(StoreError::CorruptProjection(
            "task dependency graph contains a cycle".into(),
        ));
    }
    Ok(())
}

async fn build_work_queue(
    database: &Database,
    workspace_id: &str,
    scope: Option<&EntityPath>,
    include_archived: bool,
) -> Result<WorkQueue, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let as_of_sequence = workspace_sequence_on(&transaction, workspace_id).await?;
    let filters = resolve_scope_ids(&transaction, workspace_id, scope).await?;
    let mut assembly =
        WorkQueueAssembly::load(&transaction, workspace_id, filters, include_archived).await?;
    let projects = assembly.assemble_projects(load_projects(&transaction, workspace_id).await?)?;
    transaction.commit().await.map_err(StoreError::Backend)?;

    Ok(finalize_work_queue(WorkQueue {
        workspace_id: workspace_id.to_owned(),
        as_of_sequence,
        projects,
        current: Vec::new(),
        ready: Vec::new(),
        blocked: Vec::new(),
        next: None,
    }))
}

struct WorkQueueAssembly {
    filters: ScopeIds,
    include_archived: bool,
    revisions: HashMap<String, RevisionRow>,
    git_commits: HashMap<String, Vec<GitCommitSnapshot>>,
    dependencies: HashMap<String, Vec<String>>,
    statuses: HashMap<String, TaskStatus>,
    tasks_by_cycle: HashMap<String, Vec<TaskRow>>,
    cycles_by_sequence: HashMap<String, Vec<CycleRow>>,
    sequences_by_initiative: HashMap<String, Vec<SequenceRow>>,
    initiatives_by_project: HashMap<String, Vec<InitiativeRow>>,
    revisions_by_owner: HashMap<String, Vec<SpecRevisionSnapshot>>,
}

impl WorkQueueAssembly {
    async fn load(
        connection: &Connection,
        workspace_id: &str,
        filters: ScopeIds,
        include_archived: bool,
    ) -> Result<Self, StoreError> {
        let revisions = load_revisions(connection, workspace_id).await?;
        let git_commits = load_git_commits(connection, workspace_id).await?;
        let dependencies = load_dependencies(connection, workspace_id).await?;
        let task_rows = load_tasks(connection, workspace_id).await?;
        let statuses = task_rows
            .iter()
            .map(|task| (task.entity_id.clone(), task.status))
            .collect();
        let mut tasks_by_cycle: HashMap<String, Vec<TaskRow>> = HashMap::new();
        for task in task_rows {
            tasks_by_cycle
                .entry(task.cycle_id.clone())
                .or_default()
                .push(task);
        }
        let mut cycles_by_sequence: HashMap<String, Vec<CycleRow>> = HashMap::new();
        for cycle in load_cycles(connection, workspace_id).await? {
            cycles_by_sequence
                .entry(cycle.sequence_id.clone())
                .or_default()
                .push(cycle);
        }
        let mut sequences_by_initiative: HashMap<String, Vec<SequenceRow>> = HashMap::new();
        for sequence in load_sequences(connection, workspace_id).await? {
            sequences_by_initiative
                .entry(sequence.initiative_id.clone())
                .or_default()
                .push(sequence);
        }
        let mut initiatives_by_project: HashMap<String, Vec<InitiativeRow>> = HashMap::new();
        for initiative in load_initiatives(connection, workspace_id).await? {
            initiatives_by_project
                .entry(initiative.project_id.clone())
                .or_default()
                .push(initiative);
        }
        let mut revisions_by_owner: HashMap<String, Vec<SpecRevisionSnapshot>> = HashMap::new();
        for revision in revisions.values() {
            revisions_by_owner
                .entry(revision.snapshot.owner_id.clone())
                .or_default()
                .push(revision.snapshot.clone());
        }
        for values in revisions_by_owner.values_mut() {
            values.sort_by_key(|revision| revision.published_sequence);
        }
        Ok(Self {
            filters,
            include_archived,
            revisions,
            git_commits,
            dependencies,
            statuses,
            tasks_by_cycle,
            cycles_by_sequence,
            sequences_by_initiative,
            initiatives_by_project,
            revisions_by_owner,
        })
    }

    fn assemble_projects(
        &mut self,
        projects: Vec<ProjectRow>,
    ) -> Result<Vec<ProjectSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for project in projects {
            if self
                .filters
                .project
                .as_deref()
                .is_some_and(|filter| filter != project.entity_id)
                || (!self.include_archived && project.archived)
            {
                continue;
            }
            let project_path = project.code.clone();
            let initiatives = self.assemble_initiatives(&project.entity_id, &project_path)?;
            snapshots.push(ProjectSnapshot {
                entity_id: project.entity_id.clone(),
                code: project.code,
                ordinal: project.ordinal,
                title: project.title,
                repository: project.repository,
                path: project_path,
                spec_revisions: self
                    .revisions_by_owner
                    .remove(&project.entity_id)
                    .unwrap_or_default(),
                direct_git_commits: self
                    .git_commits
                    .remove(&project.entity_id)
                    .unwrap_or_default(),
                initiatives,
                archived: project.archived,
                last_sequence: project.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_initiatives(
        &mut self,
        project_id: &str,
        project_path: &str,
    ) -> Result<Vec<InitiativeSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for initiative in self
            .initiatives_by_project
            .remove(project_id)
            .unwrap_or_default()
        {
            if self
                .filters
                .initiative
                .as_deref()
                .is_some_and(|filter| filter != initiative.entity_id)
                || (!self.include_archived && initiative.archived)
            {
                continue;
            }
            let path = format!("{project_path}/{}", initiative.code);
            let sequences = self.assemble_sequences(&initiative.entity_id, &path)?;
            snapshots.push(InitiativeSnapshot {
                entity_id: initiative.entity_id.clone(),
                code: initiative.code,
                ordinal: initiative.ordinal,
                title: initiative.title,
                path,
                spec_revisions: self
                    .revisions_by_owner
                    .remove(&initiative.entity_id)
                    .unwrap_or_default(),
                direct_git_commits: self
                    .git_commits
                    .remove(&initiative.entity_id)
                    .unwrap_or_default(),
                sequences,
                archived: initiative.archived,
                last_sequence: initiative.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_sequences(
        &mut self,
        initiative_id: &str,
        initiative_path: &str,
    ) -> Result<Vec<SequenceSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for sequence in self
            .sequences_by_initiative
            .remove(initiative_id)
            .unwrap_or_default()
        {
            if self
                .filters
                .sequence
                .as_deref()
                .is_some_and(|filter| filter != sequence.entity_id)
                || (!self.include_archived && sequence.archived)
            {
                continue;
            }
            let revision = revision_snapshot(&self.revisions, &sequence.spec_revision_id)?;
            let path = format!("{initiative_path}/{}", sequence.code);
            let cycles = self.assemble_cycles(&sequence.entity_id, &path)?;
            snapshots.push(SequenceSnapshot {
                entity_id: sequence.entity_id.clone(),
                code: sequence.code,
                ordinal: sequence.ordinal,
                title: sequence.title,
                path,
                adopted_spec_revision: revision,
                direct_git_commits: self
                    .git_commits
                    .remove(&sequence.entity_id)
                    .unwrap_or_default(),
                cycles,
                archived: sequence.archived,
                last_sequence: sequence.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_cycles(
        &mut self,
        sequence_id: &str,
        sequence_path: &str,
    ) -> Result<Vec<CycleSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for cycle in self
            .cycles_by_sequence
            .remove(sequence_id)
            .unwrap_or_default()
        {
            if self
                .filters
                .cycle
                .as_deref()
                .is_some_and(|filter| filter != cycle.entity_id)
                || (!self.include_archived && cycle.archived)
            {
                continue;
            }
            let revision = revision_snapshot(&self.revisions, &cycle.spec_revision_id)?;
            let path = format!("{sequence_path}/{}", cycle.code);
            let tasks = self.assemble_tasks(&cycle.entity_id, &path)?;
            snapshots.push(CycleSnapshot {
                entity_id: cycle.entity_id.clone(),
                code: cycle.code,
                ordinal: cycle.ordinal,
                title: cycle.title,
                path,
                phase: CyclePhase::Planned,
                spec_revision: revision,
                direct_git_commits: self
                    .git_commits
                    .remove(&cycle.entity_id)
                    .unwrap_or_default(),
                tasks,
                archived: cycle.archived,
                last_sequence: cycle.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_tasks(
        &mut self,
        cycle_id: &str,
        cycle_path: &str,
    ) -> Result<Vec<TaskSnapshot>, StoreError> {
        let cycle_tasks = self.tasks_by_cycle.remove(cycle_id).unwrap_or_default();
        let task_paths = cycle_tasks
            .iter()
            .map(|task| {
                (
                    task.entity_id.clone(),
                    format!("{cycle_path}/{}", task.code),
                )
            })
            .collect::<HashMap<_, _>>();
        let mut snapshots = Vec::new();
        for task in cycle_tasks {
            if !self.include_archived && task.archived {
                continue;
            }
            let dependency_ids = self
                .dependencies
                .get(&task.entity_id)
                .cloned()
                .unwrap_or_default();
            let dependency_paths = dependency_ids
                .iter()
                .map(|dependency_id| {
                    task_paths.get(dependency_id).cloned().ok_or_else(|| {
                        StoreError::CorruptProjection(format!(
                            "task '{}' references dependency '{dependency_id}' outside its cycle",
                            task.entity_id
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut dependencies_satisfied = true;
            for dependency_id in &dependency_ids {
                let Some(status) = self.statuses.get(dependency_id) else {
                    return Err(StoreError::CorruptProjection(format!(
                        "task '{}' references missing dependency '{dependency_id}'",
                        task.entity_id
                    )));
                };
                dependencies_satisfied &= *status == TaskStatus::Completed;
            }
            snapshots.push(TaskSnapshot {
                entity_id: task.entity_id.clone(),
                code: task.code.clone(),
                ordinal: task.ordinal,
                title: task.title,
                path: format!("{cycle_path}/{}", task.code),
                status: task.status,
                checked_out_by_workspace_id: task.checked_out_by_workspace_id,
                blocked_reason: task.blocked_reason,
                depends_on: dependency_paths,
                dependencies_satisfied,
                direct_git_commits: self.git_commits.remove(&task.entity_id).unwrap_or_default(),
                archived: task.archived,
                last_sequence: task.last_sequence,
            });
        }
        Ok(snapshots)
    }
}

async fn build_coordination_runs(
    database: &Database,
    workspace_filter: Option<&str>,
    owner_project_path: Option<&EntityPath>,
    include_terminal: bool,
) -> Result<CoordinationRunsResult, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let as_of_sequence = scalar_i64(
        &transaction,
        "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
        Vec::new(),
    )
    .await?;
    let run_rows = load_coordination_run_rows(
        &transaction,
        workspace_filter,
        owner_project_path,
        include_terminal,
    )
    .await?;
    let mut runs = Vec::with_capacity(run_rows.len());
    for row in run_rows {
        let participants =
            load_coordination_participants(&transaction, &row.run_id, &row.workspace_id).await?;
        let handoffs = load_handoffs(&transaction, &row.run_id, &row.workspace_id).await?;
        runs.push(CoordinationRunSnapshot {
            run_id: row.run_id,
            workspace_id: row.workspace_id,
            owner_project_path: row.owner_project_path,
            code: row.code,
            ordinal: row.ordinal,
            title: row.title,
            kind: row.kind,
            status: row.status,
            note: row.note,
            participants,
            handoffs,
            last_sequence: row.last_sequence,
        });
    }
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(CoordinationRunsResult {
        as_of_sequence,
        runs,
    })
}

struct CoordinationRunRow {
    run_id: String,
    workspace_id: String,
    owner_project_path: String,
    code: String,
    ordinal: u32,
    title: String,
    kind: String,
    status: CoordinationRunStatus,
    note: Option<String>,
    last_sequence: i64,
}

async fn load_coordination_run_rows(
    connection: &Connection,
    workspace_filter: Option<&str>,
    owner_project_path: Option<&EntityPath>,
    include_terminal: bool,
) -> Result<Vec<CoordinationRunRow>, StoreError> {
    let owner_project_filter = match (workspace_filter, owner_project_path) {
        (Some(workspace_id), Some(path)) => Some(
            resolve_entity_path(connection, workspace_id, path)
                .await?
                .entity_id,
        ),
        (None, Some(_)) => {
            return Err(StoreError::InvalidFilter(
                "workspace_id is required with owner_project_path".into(),
            ));
        }
        (_, None) => None,
    };
    let mut sql = String::from(
        "SELECT r.run_id, r.workspace_id, p.code, r.code, r.ordinal, r.title, r.kind, r.status, COALESCE(r.note, ''), r.last_sequence FROM coordination_runs r JOIN coordination_projects p ON p.entity_id = r.owner_project_id AND p.workspace_id = r.workspace_id WHERE 1 = 1",
    );
    let mut parameters = Vec::new();
    if let Some(workspace_id) = workspace_filter {
        sql.push_str(" AND r.workspace_id = ?");
        parameters.push(Value::Text(workspace_id.to_owned()));
    }
    if let Some(project_id) = owner_project_filter {
        sql.push_str(" AND r.owner_project_id = ?");
        parameters.push(Value::Text(project_id));
    }
    if !include_terminal {
        sql.push_str(" AND r.status NOT IN ('completed', 'superseded')");
    }
    sql.push_str(
        " ORDER BY r.workspace_id, p.ordinal, p.code, p.entity_id, r.ordinal, r.code, r.run_id",
    );
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let mut run_rows = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let run_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(7).map_err(StoreError::Backend)?;
        let status = CoordinationRunStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "coordination run '{run_id}' has unknown status '{status_text}'"
            ))
        })?;
        let note = row.get::<String>(8).map_err(StoreError::Backend)?;
        run_rows.push(CoordinationRunRow {
            run_id,
            workspace_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            owner_project_path: row.get::<String>(2).map_err(StoreError::Backend)?,
            code: row.get::<String>(3).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 4)?,
            title: row.get::<String>(5).map_err(StoreError::Backend)?,
            kind: row.get::<String>(6).map_err(StoreError::Backend)?,
            status,
            note: (!note.is_empty()).then_some(note),
            last_sequence: row.get::<i64>(9).map_err(StoreError::Backend)?,
        });
    }
    Ok(run_rows)
}

async fn load_coordination_participants(
    connection: &Connection,
    run_id: &str,
    workspace_id: &str,
) -> Result<Vec<CoordinationParticipantSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT p.entity_id, p.workspace_id, p.code, p.title, p.repository, rp.ordinal, rp.role FROM coordination_run_participants rp JOIN coordination_runs r ON r.run_id = rp.run_id JOIN coordination_projects p ON p.entity_id = rp.project_id AND p.workspace_id = r.workspace_id WHERE rp.run_id = ? AND r.workspace_id = ? ORDER BY rp.ordinal, p.code, p.entity_id",
            vec![
                Value::Text(run_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut participants = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        participants.push(CoordinationParticipantSnapshot {
            project_path: row.get::<String>(2).map_err(StoreError::Backend)?,
            workspace_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            title: row.get::<String>(3).map_err(StoreError::Backend)?,
            repository: row.get::<String>(4).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 5)?,
            role: row.get::<String>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(participants)
}

async fn load_handoffs(
    connection: &Connection,
    run_id: &str,
    workspace_id: &str,
) -> Result<Vec<HandoffSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT h.handoff_id, h.workspace_id, h.code, h.ordinal, h.objective, issuer.code, recipient.code, h.status, COALESCE(h.blocked_reason, ''), h.last_sequence FROM coordination_handoffs h JOIN coordination_runs r ON r.run_id = h.run_id AND r.workspace_id = h.workspace_id JOIN coordination_projects issuer ON issuer.entity_id = h.issuer_project_id AND issuer.workspace_id = h.workspace_id JOIN coordination_projects recipient ON recipient.entity_id = h.recipient_project_id AND recipient.workspace_id = h.workspace_id WHERE h.run_id = ? AND h.workspace_id = ? ORDER BY h.ordinal, h.code, h.handoff_id",
            vec![
                Value::Text(run_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut handoff_rows = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let handoff_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(7).map_err(StoreError::Backend)?;
        let status = HandoffStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "handoff '{handoff_id}' has unknown status '{status_text}'"
            ))
        })?;
        let blocked = row.get::<String>(8).map_err(StoreError::Backend)?;
        handoff_rows.push((
            handoff_id,
            row.get::<String>(2).map_err(StoreError::Backend)?,
            decode_ordinal(&row, 3)?,
            row.get::<String>(4).map_err(StoreError::Backend)?,
            row.get::<String>(5).map_err(StoreError::Backend)?,
            row.get::<String>(6).map_err(StoreError::Backend)?,
            status,
            (!blocked.is_empty()).then_some(blocked),
            row.get::<i64>(9).map_err(StoreError::Backend)?,
        ));
    }
    drop(rows);
    let mut handoffs = Vec::with_capacity(handoff_rows.len());
    for (
        handoff_id,
        code,
        ordinal,
        objective,
        issuer_project_path,
        recipient_project_path,
        status,
        blocked_reason,
        last_sequence,
    ) in handoff_rows
    {
        let candidates = load_candidates(connection, &handoff_id, workspace_id).await?;
        handoffs.push(HandoffSnapshot {
            handoff_id,
            run_id: run_id.to_owned(),
            code,
            ordinal,
            objective,
            issuer_project_path,
            recipient_project_path,
            status,
            blocked_reason,
            candidates,
            last_sequence,
        });
    }
    Ok(handoffs)
}

async fn load_candidates(
    connection: &Connection,
    handoff_id: &str,
    workspace_id: &str,
) -> Result<Vec<CandidateSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT c.candidate_id, p.code, c.repository, c.commit_sha, c.report_uri, c.report_digest, c.published_sequence FROM coordination_candidates c JOIN coordination_handoffs h ON h.handoff_id = c.handoff_id AND h.workspace_id = c.workspace_id JOIN coordination_projects p ON p.entity_id = c.project_id AND p.workspace_id = c.workspace_id WHERE c.handoff_id = ? AND c.workspace_id = ? ORDER BY c.published_sequence, c.candidate_id",
            vec![
                Value::Text(handoff_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        candidates.push(CandidateSnapshot {
            candidate_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            project_path: row.get::<String>(1).map_err(StoreError::Backend)?,
            repository: row.get::<String>(2).map_err(StoreError::Backend)?,
            commit_sha: row.get::<String>(3).map_err(StoreError::Backend)?,
            report_uri: row.get::<String>(4).map_err(StoreError::Backend)?,
            report_digest: row.get::<String>(5).map_err(StoreError::Backend)?,
            published_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(candidates)
}

async fn build_review_commits(
    connection: &Connection,
    workspace_id: &str,
    entity_kind: EntityKind,
    entity_id: &str,
) -> Result<ReviewCommitsResult, StoreError> {
    let entity = require_entity(connection, entity_kind, entity_id, workspace_id).await?;
    let as_of_sequence = workspace_sequence_on(connection, workspace_id).await?;
    let path = entity_path(connection, workspace_id, entity_kind, &entity).await?;
    let (sql, parameters) = match entity_kind {
        EntityKind::Project => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_initiatives WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_sequences WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND project_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Initiative => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_sequences WHERE workspace_id = ? AND initiative_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND initiative_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND initiative_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Sequence => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND sequence_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND sequence_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Cycle => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND cycle_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Task => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND entity_id = ? ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
    };
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let mut commits = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        commits.push(decode_git_commit(&row)?);
    }
    drop(rows);
    populate_git_commit_paths(connection, workspace_id, &mut commits).await?;
    Ok(ReviewCommitsResult {
        workspace_id: workspace_id.to_owned(),
        as_of_sequence,
        entity_kind,
        code: entity.code,
        title: entity.title,
        path,
        recursive_git_commits: commits,
    })
}

async fn entity_path(
    connection: &Connection,
    workspace_id: &str,
    entity_kind: EntityKind,
    entity: &EntityState,
) -> Result<String, StoreError> {
    match entity_kind {
        EntityKind::Project => Ok(entity.code.clone()),
        EntityKind::Initiative => {
            let project = require_entity(
                connection,
                EntityKind::Project,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!("{}/{}", project.code, entity.code))
        }
        EntityKind::Sequence => {
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!(
                "{}/{}/{}",
                project.code, initiative.code, entity.code
            ))
        }
        EntityKind::Cycle => {
            let sequence = require_entity(
                connection,
                EntityKind::Sequence,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                &sequence.parent_id,
                workspace_id,
            )
            .await?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!(
                "{}/{}/{}/{}",
                project.code, initiative.code, sequence.code, entity.code
            ))
        }
        EntityKind::Task => {
            let cycle = require_entity(
                connection,
                EntityKind::Cycle,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            let sequence = require_entity(
                connection,
                EntityKind::Sequence,
                &cycle.parent_id,
                workspace_id,
            )
            .await?;
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                &sequence.parent_id,
                workspace_id,
            )
            .await?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!(
                "{}/{}/{}/{}/{}",
                project.code, initiative.code, sequence.code, cycle.code, entity.code
            ))
        }
    }
}

async fn read_timeline_on(
    connection: &Connection,
    workspace_id: &str,
    subject_id: Option<&str>,
    limit: u32,
) -> Result<Vec<EventRecord>, StoreError> {
    let (sql, parameters) = if let Some(subject_id) = subject_id {
        (
            format!(
                "SELECT {EVENT_COLUMNS} FROM coordination_events WHERE workspace_id = ? AND subject_id = ? ORDER BY sequence DESC LIMIT ?"
            ),
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(subject_id.to_owned()),
                Value::Integer(i64::from(limit)),
            ],
        )
    } else {
        (
            format!(
                "SELECT {EVENT_COLUMNS} FROM coordination_events WHERE workspace_id = ? ORDER BY sequence DESC LIMIT ?"
            ),
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Integer(i64::from(limit)),
            ],
        )
    };
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        events.push(decode_stored_event(&row)?.event);
    }
    events.reverse();
    Ok(events)
}

#[derive(Debug)]
struct StoredEvent {
    event: EventRecord,
    command_json: String,
}

fn decode_stored_event(row: &turso::Row) -> Result<StoredEvent, StoreError> {
    let sequence = row.get::<i64>(0).map_err(StoreError::Backend)?;
    let stored_kind = row.get::<String>(8).map_err(StoreError::Backend)?;
    let payload_json = row.get::<String>(9).map_err(StoreError::Backend)?;
    let payload: EventPayload =
        serde_json::from_str(&payload_json).map_err(|error| StoreError::CorruptRecord {
            sequence,
            reason: error.to_string(),
        })?;
    let kind = payload.kind();
    if kind.as_str() != stored_kind {
        return Err(StoreError::CorruptRecord {
            sequence,
            reason: format!(
                "stored kind '{stored_kind}' does not match payload kind '{}'",
                kind.as_str()
            ),
        });
    }
    Ok(StoredEvent {
        event: EventRecord {
            sequence,
            event_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            command_id: row.get::<String>(2).map_err(StoreError::Backend)?,
            observed_at_ms: row.get::<i64>(3).map_err(StoreError::Backend)?,
            workspace_id: row.get::<String>(4).map_err(StoreError::Backend)?,
            actor_workspace_id: row.get::<String>(5).map_err(StoreError::Backend)?,
            subject: row.get::<String>(7).map_err(StoreError::Backend)?,
            subject_id: row.get::<String>(6).map_err(StoreError::Backend)?,
            kind,
            payload,
        },
        command_json: row.get::<String>(10).map_err(StoreError::Backend)?,
    })
}

async fn command_event_on(
    connection: &Connection,
    workspace_id: &str,
    command_id: &str,
) -> Result<Option<StoredEvent>, StoreError> {
    let sql = format!(
        "SELECT {EVENT_COLUMNS} FROM coordination_events WHERE workspace_id = ? AND command_id = ? LIMIT 1"
    );
    let mut rows = connection
        .query(
            sql,
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(command_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next()
        .await
        .map_err(StoreError::Backend)?
        .map(|row| decode_stored_event(&row))
        .transpose()
}

async fn workspace_sequence_on(
    connection: &Connection,
    workspace_id: &str,
) -> Result<i64, StoreError> {
    scalar_i64(
        connection,
        "SELECT COALESCE(MAX(sequence), 0) FROM coordination_events WHERE workspace_id = ?",
        vec![Value::Text(workspace_id.to_owned())],
    )
    .await
}

async fn scalar_i64(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<i64, StoreError> {
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("scalar query returned no row".into()))?;
    row.get::<i64>(0).map_err(StoreError::Backend)
}

async fn scalar_text(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<String, StoreError> {
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("text query returned no row".into()))?;
    row.get::<String>(0).map_err(StoreError::Backend)
}

async fn scalar_exists(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<bool, StoreError> {
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    Ok(rows.next().await.map_err(StoreError::Backend)?.is_some())
}

async fn require_git_commit_attribution(
    connection: &Connection,
    workspace_id: &str,
    commit: &GitCommitDefinition,
) -> Result<GitCommitAttributionDefinition, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_kind, entity_id FROM coordination_git_commits WHERE workspace_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(commit.repository.clone()),
                Value::Text(commit.commit_sha.clone()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Err(StoreError::InvalidTransition(format!(
            "Git commit '{}' has no current attribution in repository '{}' for this workspace",
            commit.commit_sha, commit.repository
        )));
    };
    let entity_kind_text = row.get::<String>(0).map_err(StoreError::Backend)?;
    let entity_kind = EntityKind::parse(&entity_kind_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "Git commit '{}' has unknown entity kind '{entity_kind_text}'",
            commit.commit_sha
        ))
    })?;
    Ok(GitCommitAttributionDefinition {
        entity_kind,
        entity_id: row.get::<String>(1).map_err(StoreError::Backend)?,
        commit: commit.clone(),
    })
}

#[derive(Debug)]
struct ProjectIdentity {
    repository: String,
    archived: bool,
}

async fn require_project(
    connection: &Connection,
    project_id: &str,
    workspace_id: &str,
) -> Result<ProjectIdentity, StoreError> {
    let mut rows = connection
        .query(
            "SELECT repository, archived FROM coordination_projects WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            vec![
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Project,
            entity_id: project_id.to_owned(),
        })?;
    Ok(ProjectIdentity {
        repository: row.get::<String>(0).map_err(StoreError::Backend)?,
        archived: row.get::<i64>(1).map_err(StoreError::Backend)? != 0,
    })
}

async fn require_project_for_entity(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    workspace_id: &str,
) -> Result<ProjectIdentity, StoreError> {
    let entity = require_entity(connection, kind, entity_id, workspace_id).await?;
    let project_id = match kind {
        EntityKind::Project => entity_id.to_owned(),
        EntityKind::Initiative => entity.parent_id,
        EntityKind::Sequence => {
            scalar_text(
                connection,
                "SELECT project_id FROM coordination_sequences WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
                vec![
                    Value::Text(entity_id.to_owned()),
                    Value::Text(workspace_id.to_owned()),
                ],
            )
            .await?
        }
        EntityKind::Cycle => {
            scalar_text(
                connection,
                "SELECT project_id FROM coordination_cycles WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
                vec![
                    Value::Text(entity_id.to_owned()),
                    Value::Text(workspace_id.to_owned()),
                ],
            )
            .await?
        }
        EntityKind::Task => {
            scalar_text(
                connection,
                "SELECT project_id FROM coordination_tasks WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
                vec![
                    Value::Text(entity_id.to_owned()),
                    Value::Text(workspace_id.to_owned()),
                ],
            )
            .await?
        }
    };
    require_project(connection, &project_id, workspace_id).await
}

#[derive(Debug)]
struct RunStateRow {
    status: CoordinationRunStatus,
}

async fn require_run(
    connection: &Connection,
    run_id: &str,
    workspace_id: &str,
) -> Result<RunStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT status FROM coordination_runs WHERE run_id = ? AND workspace_id = ? LIMIT 1",
            vec![
                Value::Text(run_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CoordinationRunNotFound(run_id.to_owned()))?;
    let status_text = row.get::<String>(0).map_err(StoreError::Backend)?;
    let status = CoordinationRunStatus::parse(&status_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "coordination run '{run_id}' has unknown status '{status_text}'"
        ))
    })?;
    Ok(RunStateRow { status })
}

#[derive(Debug)]
struct HandoffStateRow {
    run_id: String,
    recipient_project_id: String,
    status: HandoffStatus,
    blocked_reason: Option<String>,
}

async fn require_handoff(
    connection: &Connection,
    handoff_id: &str,
    workspace_id: &str,
) -> Result<HandoffStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT run_id, recipient_project_id, status, COALESCE(blocked_reason, '') FROM coordination_handoffs WHERE handoff_id = ? AND workspace_id = ? LIMIT 1",
            vec![
                Value::Text(handoff_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::HandoffNotFound(handoff_id.to_owned()))?;
    let status_text = row.get::<String>(2).map_err(StoreError::Backend)?;
    let status = HandoffStatus::parse(&status_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "handoff '{handoff_id}' has unknown status '{status_text}'"
        ))
    })?;
    let blocked = row.get::<String>(3).map_err(StoreError::Backend)?;
    Ok(HandoffStateRow {
        run_id: row.get::<String>(0).map_err(StoreError::Backend)?,
        recipient_project_id: row.get::<String>(1).map_err(StoreError::Backend)?,
        status,
        blocked_reason: (!blocked.is_empty()).then_some(blocked),
    })
}

async fn ensure_unique_entity(
    connection: &Connection,
    table: &str,
    scope_column: &str,
    scope_id: &str,
    code: &str,
    ordinal: u32,
) -> Result<(), StoreError> {
    let sql = format!(
        "SELECT code, ordinal FROM {table} WHERE {scope_column} = ? AND (code = ? OR ordinal = ?) LIMIT 1"
    );
    let mut rows = connection
        .query(
            sql,
            vec![
                Value::Text(scope_id.to_owned()),
                Value::Text(code.to_owned()),
                Value::Integer(i64::from(ordinal)),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    if let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let existing_code = row.get::<String>(0).map_err(StoreError::Backend)?;
        let existing_ordinal = row.get::<i64>(1).map_err(StoreError::Backend)?;
        if existing_code == code {
            return Err(StoreError::DuplicateCode {
                parent_id: scope_id.to_owned(),
                code: code.to_owned(),
            });
        }
        return Err(StoreError::DuplicateOrdinal {
            parent_id: scope_id.to_owned(),
            ordinal: existing_ordinal,
        });
    }
    Ok(())
}

async fn ensure_unique_code_for_update(
    connection: &Connection,
    kind: EntityKind,
    parent_id: &str,
    entity_id: &str,
    code: &str,
) -> Result<(), StoreError> {
    let table = entity_table(kind);
    let scope_column = entity_scope_column(kind);
    let sql = format!(
        "SELECT 1 FROM {table} WHERE {scope_column} = ? AND code = ? AND entity_id <> ? LIMIT 1"
    );
    if scalar_exists(
        connection,
        &sql,
        vec![
            Value::Text(parent_id.to_owned()),
            Value::Text(code.to_owned()),
            Value::Text(entity_id.to_owned()),
        ],
    )
    .await?
    {
        return Err(StoreError::DuplicateCode {
            parent_id: parent_id.to_owned(),
            code: code.to_owned(),
        });
    }
    Ok(())
}

fn entity_table(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "coordination_projects",
        EntityKind::Initiative => "coordination_initiatives",
        EntityKind::Sequence => "coordination_sequences",
        EntityKind::Cycle => "coordination_cycles",
        EntityKind::Task => "coordination_tasks",
    }
}

fn entity_scope_column(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "workspace_id",
        EntityKind::Initiative => "project_id",
        EntityKind::Sequence => "initiative_id",
        EntityKind::Cycle => "sequence_id",
        EntityKind::Task => "cycle_id",
    }
}

#[derive(Debug)]
struct EntityState {
    entity_kind: EntityKind,
    entity_id: String,
    parent_id: String,
    code: String,
    ordinal: u32,
    title: String,
    archived: bool,
}

async fn resolve_entity_path(
    connection: &Connection,
    workspace_id: &str,
    path: &EntityPath,
) -> Result<EntityState, StoreError> {
    let kinds = [
        EntityKind::Project,
        EntityKind::Initiative,
        EntityKind::Sequence,
        EntityKind::Cycle,
        EntityKind::Task,
    ];
    let mut scope_id = workspace_id.to_owned();
    let mut entity_id = None;
    for (kind, code) in kinds.into_iter().zip(path.components()) {
        let sql = format!(
            "SELECT entity_id FROM {} WHERE {} = ? AND code = ? LIMIT 1",
            entity_table(kind),
            entity_scope_column(kind)
        );
        let mut rows = connection
            .query(
                sql,
                vec![Value::Text(scope_id), Value::Text(code.to_owned())],
            )
            .await
            .map_err(StoreError::Backend)?;
        let id = rows
            .next()
            .await
            .map_err(StoreError::Backend)?
            .ok_or_else(|| StoreError::EntityPathNotFound {
                entity_kind: path.kind(),
                path: path.as_str().to_owned(),
            })?
            .get::<String>(0)
            .map_err(StoreError::Backend)?;
        entity_id = Some(id.clone());
        scope_id = id;
        if kind == path.kind() {
            break;
        }
    }
    require_entity(
        connection,
        path.kind(),
        entity_id
            .as_deref()
            .expect("validated path contains at least one component"),
        workspace_id,
    )
    .await
}

async fn resolve_revision_path(
    connection: &Connection,
    workspace_id: &str,
    path: &RevisionPath,
) -> Result<String, StoreError> {
    let owner = resolve_entity_path(connection, workspace_id, &path.owner()).await?;
    let mut rows = connection
        .query(
            "SELECT spec_revision_id FROM coordination_spec_revisions WHERE workspace_id = ? AND owner_id = ? AND owner_kind = ? AND revision = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(owner.entity_id),
                Value::Text(path.owner_kind().as_str().to_owned()),
                Value::Text(path.revision().to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::RevisionPathNotFound(path.as_str().to_owned()))?
        .get::<String>(0)
        .map_err(StoreError::Backend)
}

async fn resolve_subject_path(
    connection: &Connection,
    workspace_id: &str,
    path: &SubjectPath,
) -> Result<String, StoreError> {
    match path {
        SubjectPath::Entity(path) => Ok(resolve_entity_path(connection, workspace_id, path)
            .await?
            .entity_id),
        SubjectPath::Revision(path) => resolve_revision_path(connection, workspace_id, path).await,
    }
}

#[derive(Default)]
struct ScopeIds {
    project: Option<String>,
    initiative: Option<String>,
    sequence: Option<String>,
    cycle: Option<String>,
}

async fn resolve_scope_ids(
    connection: &Connection,
    workspace_id: &str,
    scope: Option<&EntityPath>,
) -> Result<ScopeIds, StoreError> {
    let Some(scope) = scope else {
        return Ok(ScopeIds::default());
    };
    let entity = resolve_entity_path(connection, workspace_id, scope).await?;
    let mut ids = ScopeIds::default();
    match scope.kind() {
        EntityKind::Project => ids.project = Some(entity.entity_id),
        EntityKind::Initiative => ids.initiative = Some(entity.entity_id),
        EntityKind::Sequence => ids.sequence = Some(entity.entity_id),
        EntityKind::Cycle => ids.cycle = Some(entity.entity_id),
        EntityKind::Task => {
            return Err(StoreError::InvalidFilter(
                "task paths cannot be used as hierarchy scopes".into(),
            ));
        }
    }
    Ok(ids)
}

async fn require_entity(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    workspace_id: &str,
) -> Result<EntityState, StoreError> {
    let (sql, parent_index) = match kind {
        EntityKind::Project => (
            "SELECT workspace_id, code, ordinal, title, archived FROM coordination_projects WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Initiative => (
            "SELECT project_id, code, ordinal, title, archived FROM coordination_initiatives WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Sequence => (
            "SELECT initiative_id, code, ordinal, title, archived FROM coordination_sequences WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Cycle => (
            "SELECT sequence_id, code, ordinal, title, archived FROM coordination_cycles WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Task => (
            "SELECT cycle_id, code, ordinal, title, archived FROM coordination_tasks WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
    };
    let mut rows = connection
        .query(
            sql,
            vec![
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: kind,
            entity_id: entity_id.to_owned(),
        })?;
    Ok(EntityState {
        entity_kind: kind,
        entity_id: entity_id.to_owned(),
        parent_id: row
            .get::<String>(parent_index)
            .map_err(StoreError::Backend)?,
        code: row.get::<String>(1).map_err(StoreError::Backend)?,
        ordinal: decode_ordinal(&row, 2)?,
        title: row.get::<String>(3).map_err(StoreError::Backend)?,
        archived: row.get::<i64>(4).map_err(StoreError::Backend)? != 0,
    })
}

fn ensure_active(entity: &EntityState) -> Result<(), StoreError> {
    if entity.archived {
        Err(StoreError::ArchivedEntity {
            entity_kind: entity.entity_kind,
            entity_id: entity.entity_id.clone(),
        })
    } else {
        Ok(())
    }
}

fn parent_entity_kind(kind: EntityKind) -> Option<EntityKind> {
    match kind {
        EntityKind::Project => None,
        EntityKind::Initiative => Some(EntityKind::Project),
        EntityKind::Sequence => Some(EntityKind::Initiative),
        EntityKind::Cycle => Some(EntityKind::Sequence),
        EntityKind::Task => Some(EntityKind::Cycle),
    }
}

async fn ensure_active_ancestors(
    connection: &Connection,
    entity: &EntityState,
    workspace_id: &str,
) -> Result<(), StoreError> {
    let mut ancestor_kind = parent_entity_kind(entity.entity_kind);
    let mut ancestor_id = entity.parent_id.clone();
    while let Some(kind) = ancestor_kind {
        let ancestor = require_entity(connection, kind, &ancestor_id, workspace_id).await?;
        ensure_active(&ancestor)?;
        ancestor_kind = parent_entity_kind(kind);
        ancestor_id = ancestor.parent_id;
    }
    Ok(())
}

async fn require_active_entity_hierarchy(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    workspace_id: &str,
) -> Result<EntityState, StoreError> {
    let entity = require_entity(connection, kind, entity_id, workspace_id).await?;
    ensure_active(&entity)?;
    ensure_active_ancestors(connection, &entity, workspace_id).await?;
    Ok(entity)
}

#[derive(Debug)]
struct ArchivedEntity {
    entity_kind: EntityKind,
    entity_id: String,
}

impl ArchivedEntity {
    fn into_error(self) -> StoreError {
        StoreError::ArchivedEntity {
            entity_kind: self.entity_kind,
            entity_id: self.entity_id,
        }
    }
}

async fn require_sequence_spec_revision(
    connection: &Connection,
    spec_revision_id: &str,
    project_id: &str,
    initiative_id: &str,
    workspace_id: &str,
) -> Result<(), StoreError> {
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_spec_revisions WHERE spec_revision_id = ? AND project_id = ? AND workspace_id = ? AND ((owner_kind = 'initiative' AND owner_id = ?) OR (owner_kind = 'project' AND owner_id = ?)) LIMIT 1",
        vec![
            Value::Text(spec_revision_id.to_owned()),
            Value::Text(project_id.to_owned()),
            Value::Text(workspace_id.to_owned()),
            Value::Text(initiative_id.to_owned()),
            Value::Text(project_id.to_owned()),
        ],
    )
    .await?
    {
        Ok(())
    } else {
        Err(StoreError::SpecRevisionNotFound {
            spec_revision_id: spec_revision_id.to_owned(),
            owner_id: initiative_id.to_owned(),
        })
    }
}

#[derive(Debug)]
struct SequenceContext {
    project_id: String,
    initiative_id: String,
    spec_revision_id: String,
    archived_entity: Option<ArchivedEntity>,
}

async fn require_sequence_context(
    connection: &Connection,
    sequence_id: &str,
    workspace_id: &str,
) -> Result<SequenceContext, StoreError> {
    let mut rows = connection
        .query(
            "SELECT s.project_id, s.initiative_id, s.spec_revision_id, s.archived, i.archived, p.archived FROM coordination_sequences s JOIN coordination_initiatives i ON i.entity_id = s.initiative_id AND i.workspace_id = s.workspace_id JOIN coordination_projects p ON p.entity_id = s.project_id AND p.workspace_id = s.workspace_id WHERE s.entity_id = ? AND s.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(sequence_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Sequence,
            entity_id: sequence_id.to_owned(),
        })?;
    let project_id = row.get::<String>(0).map_err(StoreError::Backend)?;
    let initiative_id = row.get::<String>(1).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(3).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: sequence_id.to_owned(),
        })
    } else if row.get::<i64>(4).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: initiative_id.clone(),
        })
    } else if row.get::<i64>(5).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: project_id.clone(),
        })
    } else {
        None
    };
    Ok(SequenceContext {
        project_id,
        initiative_id,
        spec_revision_id: row.get::<String>(2).map_err(StoreError::Backend)?,
        archived_entity,
    })
}

#[derive(Debug)]
struct CycleContext {
    project_id: String,
    initiative_id: String,
    sequence_id: String,
    spec_revision_id: String,
    archived_entity: Option<ArchivedEntity>,
}

async fn require_cycle_context(
    connection: &Connection,
    cycle_id: &str,
    workspace_id: &str,
) -> Result<CycleContext, StoreError> {
    let mut rows = connection
        .query(
            "SELECT c.project_id, c.initiative_id, c.sequence_id, c.spec_revision_id, c.archived, s.archived, i.archived, p.archived FROM coordination_cycles c JOIN coordination_sequences s ON s.entity_id = c.sequence_id AND s.workspace_id = c.workspace_id JOIN coordination_initiatives i ON i.entity_id = c.initiative_id AND i.workspace_id = c.workspace_id JOIN coordination_projects p ON p.entity_id = c.project_id AND p.workspace_id = c.workspace_id WHERE c.entity_id = ? AND c.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(cycle_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Cycle,
            entity_id: cycle_id.to_owned(),
        })?;
    let project_id = row.get::<String>(0).map_err(StoreError::Backend)?;
    let initiative_id = row.get::<String>(1).map_err(StoreError::Backend)?;
    let sequence_id = row.get::<String>(2).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(4).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Cycle,
            entity_id: cycle_id.to_owned(),
        })
    } else if row.get::<i64>(5).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: sequence_id.clone(),
        })
    } else if row.get::<i64>(6).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: initiative_id.clone(),
        })
    } else if row.get::<i64>(7).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: project_id.clone(),
        })
    } else {
        None
    };
    Ok(CycleContext {
        project_id,
        initiative_id,
        sequence_id,
        spec_revision_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        archived_entity,
    })
}

async fn cycle_is_complete(connection: &Connection, cycle_id: &str) -> Result<bool, StoreError> {
    let total = scalar_i64(
        connection,
        "SELECT COUNT(*) FROM coordination_tasks WHERE cycle_id = ? AND archived = 0",
        vec![Value::Text(cycle_id.to_owned())],
    )
    .await?;
    if total == 0 {
        return Ok(false);
    }
    let completed = scalar_i64(
        connection,
        "SELECT COUNT(*) FROM coordination_tasks WHERE cycle_id = ? AND archived = 0 AND status = 'completed'",
        vec![Value::Text(cycle_id.to_owned())],
    )
    .await?;
    Ok(total == completed)
}

async fn require_task_dependency(
    connection: &Connection,
    task_id: &str,
    cycle_id: &str,
    workspace_id: &str,
    dependent_path: &EntityPath,
    dependency_path: &EntityPath,
) -> Result<(), StoreError> {
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_tasks WHERE entity_id = ? AND cycle_id = ? AND workspace_id = ? LIMIT 1",
        vec![
            Value::Text(task_id.to_owned()),
            Value::Text(cycle_id.to_owned()),
            Value::Text(workspace_id.to_owned()),
        ],
    )
    .await?
    {
        Ok(())
    } else {
        Err(StoreError::invalid_hierarchy_dependency(
            dependent_path,
            Some(dependency_path),
            "requires every dependency to belong to the same cycle",
        ))
    }
}

#[derive(Debug)]
struct TaskStateRow {
    status: TaskStatus,
    checked_out_by_workspace_id: Option<String>,
    archived_entity: Option<ArchivedEntity>,
}

async fn require_task_state(
    connection: &Connection,
    task_id: &str,
    workspace_id: &str,
) -> Result<TaskStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT t.status, COALESCE(t.checked_out_by_workspace_id, ''), t.archived, t.cycle_id, c.archived, t.sequence_id, s.archived, t.initiative_id, i.archived, t.project_id, p.archived FROM coordination_tasks t JOIN coordination_cycles c ON c.entity_id = t.cycle_id AND c.workspace_id = t.workspace_id JOIN coordination_sequences s ON s.entity_id = t.sequence_id AND s.workspace_id = t.workspace_id JOIN coordination_initiatives i ON i.entity_id = t.initiative_id AND i.workspace_id = t.workspace_id JOIN coordination_projects p ON p.entity_id = t.project_id AND p.workspace_id = t.workspace_id WHERE t.entity_id = ? AND t.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(task_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Task,
            entity_id: task_id.to_owned(),
        })?;
    let status_text = row.get::<String>(0).map_err(StoreError::Backend)?;
    let status = TaskStatus::parse(&status_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!("task '{task_id}' has status '{status_text}'"))
    })?;
    let checked_out_by_workspace_id = row.get::<String>(1).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(2).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Task,
            entity_id: task_id.to_owned(),
        })
    } else if row.get::<i64>(4).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Cycle,
            entity_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(6).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: row.get::<String>(5).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(8).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: row.get::<String>(7).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(10).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: row.get::<String>(9).map_err(StoreError::Backend)?,
        })
    } else {
        None
    };
    Ok(TaskStateRow {
        status,
        checked_out_by_workspace_id: (!checked_out_by_workspace_id.is_empty())
            .then_some(checked_out_by_workspace_id),
        archived_entity,
    })
}

fn require_checked_out(task: &TaskStateRow, task_path: &EntityPath) -> Result<(), StoreError> {
    if task.status != TaskStatus::CheckedOut {
        return Err(StoreError::invalid_hierarchy_transition(
            task_path,
            "must be checked out before it can be completed or blocked",
        ));
    }
    Ok(())
}

async fn validate_checkout_filters(
    connection: &Connection,
    workspace_id: &str,
    scope: Option<&EntityPath>,
    project_id: Option<&str>,
    initiative_id: Option<&str>,
    sequence_id: Option<&str>,
    cycle_id: Option<&str>,
) -> Result<(), StoreError> {
    let scope = (project_id.is_some()
        || initiative_id.is_some()
        || sequence_id.is_some()
        || cycle_id.is_some())
    .then(|| scope.expect("resolved checkout filters require a canonical scope"));
    if let Some(project_id) = project_id {
        let project =
            require_entity(connection, EntityKind::Project, project_id, workspace_id).await?;
        ensure_active(&project)
            .map_err(|error| error.with_hierarchy_path(scope.expect("project scope")))?;
    }
    if let Some(initiative_id) = initiative_id {
        let initiative = require_active_entity_hierarchy(
            connection,
            EntityKind::Initiative,
            initiative_id,
            workspace_id,
        )
        .await
        .map_err(|error| error.with_hierarchy_path(scope.expect("initiative scope")))?;
        if project_id.is_some_and(|id| id != initiative.parent_id) {
            return Err(StoreError::CorruptProjection(
                "resolved initiative scope does not belong to its project path".into(),
            ));
        }
    }
    if let Some(sequence_id) = sequence_id {
        let sequence = require_sequence_context(connection, sequence_id, workspace_id).await?;
        if let Some(archived) = sequence.archived_entity {
            return Err(archived
                .into_error()
                .with_hierarchy_path(scope.expect("sequence scope")));
        }
        if project_id.is_some_and(|id| id != sequence.project_id)
            || initiative_id.is_some_and(|id| id != sequence.initiative_id)
        {
            return Err(StoreError::CorruptProjection(
                "resolved sequence scope does not belong to its canonical path".into(),
            ));
        }
    }
    if let Some(cycle_id) = cycle_id {
        let cycle = require_cycle_context(connection, cycle_id, workspace_id).await?;
        if let Some(archived) = cycle.archived_entity {
            return Err(archived
                .into_error()
                .with_hierarchy_path(scope.expect("cycle scope")));
        }
        if project_id.is_some_and(|id| id != cycle.project_id)
            || initiative_id.is_some_and(|id| id != cycle.initiative_id)
            || sequence_id.is_some_and(|id| id != cycle.sequence_id)
        {
            return Err(StoreError::CorruptProjection(
                "resolved cycle scope does not belong to its canonical path".into(),
            ));
        }
    }
    Ok(())
}

#[derive(Debug)]
struct ReadyTask {
    task_id: String,
}

async fn select_ready_task(
    connection: &Connection,
    workspace_id: &str,
    project_id: Option<&str>,
    initiative_id: Option<&str>,
    sequence_id: Option<&str>,
    cycle_id: Option<&str>,
) -> Result<Option<ReadyTask>, StoreError> {
    let mut sql = String::from(
        "SELECT t.entity_id
         FROM coordination_tasks t
         JOIN coordination_cycles c ON c.entity_id = t.cycle_id AND c.workspace_id = t.workspace_id
         JOIN coordination_sequences s ON s.entity_id = t.sequence_id AND s.workspace_id = t.workspace_id
         JOIN coordination_initiatives i ON i.entity_id = t.initiative_id AND i.workspace_id = t.workspace_id
         JOIN coordination_projects p ON p.entity_id = t.project_id AND p.workspace_id = t.workspace_id
         WHERE t.workspace_id = ?
           AND t.archived = 0 AND c.archived = 0 AND s.archived = 0 AND i.archived = 0 AND p.archived = 0
           AND t.status = 'pending'
           AND NOT EXISTS (
               SELECT 1 FROM coordination_task_dependencies d
               JOIN coordination_tasks dependency ON dependency.entity_id = d.depends_on_task_id
               WHERE d.task_id = t.entity_id AND dependency.status <> 'completed'
           )",
    );
    let mut parameters = vec![Value::Text(workspace_id.to_owned())];
    if let Some(id) = project_id {
        sql.push_str(" AND p.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    if let Some(id) = initiative_id {
        sql.push_str(" AND i.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    if let Some(id) = sequence_id {
        sql.push_str(" AND s.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    if let Some(id) = cycle_id {
        sql.push_str(" AND c.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    sql.push_str(
        " ORDER BY p.ordinal, p.code, p.entity_id, i.ordinal, i.code, i.entity_id, s.ordinal, s.code, s.entity_id, c.ordinal, c.code, c.entity_id, t.ordinal, t.code, t.entity_id LIMIT 1",
    );
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Ok(None);
    };
    Ok(Some(ReadyTask {
        task_id: row.get::<String>(0).map_err(StoreError::Backend)?,
    }))
}

#[derive(Debug, Clone)]
struct RevisionRow {
    snapshot: SpecRevisionSnapshot,
}

async fn load_git_commits(
    connection: &Connection,
    workspace_id: &str,
) -> Result<HashMap<String, Vec<GitCommitSnapshot>>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? ORDER BY recorded_sequence, repository, commit_sha",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut commits: HashMap<String, Vec<GitCommitSnapshot>> = HashMap::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let commit = decode_git_commit(&row)?;
        commits
            .entry(commit.attributed_entity_id.clone())
            .or_default()
            .push(commit);
    }
    drop(rows);
    for values in commits.values_mut() {
        populate_git_commit_paths(connection, workspace_id, values).await?;
    }
    Ok(commits)
}

async fn populate_git_commit_paths(
    connection: &Connection,
    workspace_id: &str,
    commits: &mut [GitCommitSnapshot],
) -> Result<(), StoreError> {
    let mut paths = HashMap::new();
    for commit in commits {
        let key = commit.attributed_entity_id.clone();
        if let Some(path) = paths.get(&key) {
            commit.attributed_entity_path.clone_from(path);
            continue;
        }
        let entity = require_entity(
            connection,
            commit.attributed_entity_kind,
            &key,
            workspace_id,
        )
        .await?;
        let path = entity_path(
            connection,
            workspace_id,
            commit.attributed_entity_kind,
            &entity,
        )
        .await?;
        commit.attributed_entity_path.clone_from(&path);
        paths.insert(key, path);
    }
    Ok(())
}

fn decode_git_commit(row: &turso::Row) -> Result<GitCommitSnapshot, StoreError> {
    let entity_kind_text = row.get::<String>(2).map_err(StoreError::Backend)?;
    let attributed_entity_kind = EntityKind::parse(&entity_kind_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "Git commit has unknown entity kind '{entity_kind_text}'"
        ))
    })?;
    Ok(GitCommitSnapshot {
        repository: row.get::<String>(0).map_err(StoreError::Backend)?,
        commit_sha: row.get::<String>(1).map_err(StoreError::Backend)?,
        attributed_entity_kind,
        attributed_entity_path: String::new(),
        attributed_entity_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        recorded_by_workspace_id: row.get::<String>(4).map_err(StoreError::Backend)?,
        recorded_sequence: row.get::<i64>(5).map_err(StoreError::Backend)?,
    })
}

async fn load_revisions(
    connection: &Connection,
    workspace_id: &str,
) -> Result<HashMap<String, RevisionRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT spec_revision_id, owner_kind, owner_id, revision, artifact_uri, artifact_digest, published_sequence FROM coordination_spec_revisions WHERE workspace_id = ? ORDER BY published_sequence",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut raw_revisions = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let spec_revision_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let owner_kind_text = row.get::<String>(1).map_err(StoreError::Backend)?;
        let owner_kind = RevisionOwnerKind::parse(&owner_kind_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "specification revision '{spec_revision_id}' has unknown owner kind '{owner_kind_text}'"
            ))
        })?;
        raw_revisions.push((
            spec_revision_id,
            owner_kind,
            row.get::<String>(2).map_err(StoreError::Backend)?,
            row.get::<String>(3).map_err(StoreError::Backend)?,
            row.get::<String>(4).map_err(StoreError::Backend)?,
            row.get::<String>(5).map_err(StoreError::Backend)?,
            row.get::<i64>(6).map_err(StoreError::Backend)?,
        ));
    }
    drop(rows);
    let mut revisions = HashMap::new();
    for (
        spec_revision_id,
        owner_kind,
        owner_id,
        revision,
        artifact_uri,
        artifact_digest,
        published_sequence,
    ) in raw_revisions
    {
        let entity_kind = match owner_kind {
            RevisionOwnerKind::Project => EntityKind::Project,
            RevisionOwnerKind::Initiative => EntityKind::Initiative,
        };
        let owner = require_entity(connection, entity_kind, &owner_id, workspace_id).await?;
        let owner_path = entity_path(connection, workspace_id, entity_kind, &owner).await?;
        revisions.insert(
            spec_revision_id.clone(),
            RevisionRow {
                snapshot: SpecRevisionSnapshot {
                    path: format!("{owner_path}/{revision}"),
                    owner_kind,
                    owner_path,
                    revision,
                    artifact_uri,
                    artifact_digest,
                    published_sequence,
                    spec_revision_id,
                    owner_id,
                },
            },
        );
    }
    Ok(revisions)
}

fn revision_snapshot(
    revisions: &HashMap<String, RevisionRow>,
    revision_id: &str,
) -> Result<SpecRevisionSnapshot, StoreError> {
    revisions
        .get(revision_id)
        .map(|revision| revision.snapshot.clone())
        .ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "projection references missing specification revision '{revision_id}'"
            ))
        })
}

async fn load_dependencies(
    connection: &Connection,
    workspace_id: &str,
) -> Result<HashMap<String, Vec<String>>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT d.task_id, d.depends_on_task_id FROM coordination_task_dependencies d JOIN coordination_tasks t ON t.entity_id = d.task_id WHERE t.workspace_id = ? ORDER BY d.task_id, d.depends_on_task_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut dependencies: HashMap<String, Vec<String>> = HashMap::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        dependencies
            .entry(row.get::<String>(0).map_err(StoreError::Backend)?)
            .or_default()
            .push(row.get::<String>(1).map_err(StoreError::Backend)?);
    }
    Ok(dependencies)
}

#[derive(Debug)]
struct ProjectRow {
    entity_id: String,
    code: String,
    ordinal: u32,
    title: String,
    repository: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_projects(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<ProjectRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, code, ordinal, title, repository, archived, last_sequence FROM coordination_projects WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(ProjectRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            code: row.get::<String>(1).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 2)?,
            title: row.get::<String>(3).map_err(StoreError::Backend)?,
            repository: row.get::<String>(4).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(5).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct InitiativeRow {
    entity_id: String,
    project_id: String,
    code: String,
    ordinal: u32,
    title: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_initiatives(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<InitiativeRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, project_id, code, ordinal, title, archived, last_sequence FROM coordination_initiatives WHERE workspace_id = ? ORDER BY project_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(InitiativeRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            project_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 3)?,
            title: row.get::<String>(4).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(5).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct SequenceRow {
    entity_id: String,
    initiative_id: String,
    spec_revision_id: String,
    code: String,
    ordinal: u32,
    title: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_sequences(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<SequenceRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, initiative_id, spec_revision_id, code, ordinal, title, archived, last_sequence FROM coordination_sequences WHERE workspace_id = ? ORDER BY initiative_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(SequenceRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            initiative_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            spec_revision_id: row.get::<String>(2).map_err(StoreError::Backend)?,
            code: row.get::<String>(3).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 4)?,
            title: row.get::<String>(5).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(6).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(7).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct CycleRow {
    entity_id: String,
    sequence_id: String,
    spec_revision_id: String,
    code: String,
    ordinal: u32,
    title: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_cycles(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<CycleRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, sequence_id, spec_revision_id, code, ordinal, title, archived, last_sequence FROM coordination_cycles WHERE workspace_id = ? ORDER BY sequence_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(CycleRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            sequence_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            spec_revision_id: row.get::<String>(2).map_err(StoreError::Backend)?,
            code: row.get::<String>(3).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 4)?,
            title: row.get::<String>(5).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(6).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(7).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct TaskRow {
    entity_id: String,
    cycle_id: String,
    code: String,
    ordinal: u32,
    title: String,
    status: TaskStatus,
    checked_out_by_workspace_id: Option<String>,
    blocked_reason: Option<String>,
    archived: bool,
    last_sequence: i64,
}

async fn load_tasks(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<TaskRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, cycle_id, code, ordinal, title, status, COALESCE(checked_out_by_workspace_id, ''), COALESCE(blocked_reason, ''), archived, last_sequence FROM coordination_tasks WHERE workspace_id = ? ORDER BY cycle_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let entity_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(5).map_err(StoreError::Backend)?;
        let status = TaskStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "task '{entity_id}' has unknown status '{status_text}'"
            ))
        })?;
        let checked_out_by_workspace_id = row.get::<String>(6).map_err(StoreError::Backend)?;
        let blocked = row.get::<String>(7).map_err(StoreError::Backend)?;
        result.push(TaskRow {
            entity_id,
            cycle_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 3)?,
            title: row.get::<String>(4).map_err(StoreError::Backend)?,
            status,
            checked_out_by_workspace_id: (!checked_out_by_workspace_id.is_empty())
                .then_some(checked_out_by_workspace_id),
            blocked_reason: (!blocked.is_empty()).then_some(blocked),
            archived: row.get::<i64>(8).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(9).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

fn decode_ordinal(row: &turso::Row, index: usize) -> Result<u32, StoreError> {
    let value = row.get::<i64>(index).map_err(StoreError::Backend)?;
    u32::try_from(value).map_err(|_| {
        StoreError::CorruptProjection(format!("ordinal {value} cannot be represented as u32"))
    })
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
    use crate::model::{
        AdoptSpecRevisionRequest, CheckInTaskRequest, CheckOutNextTaskRequest,
        CoordinationParticipantInput, CoordinationRunTransition, CoordinationRunsRequest,
        CreateCoordinationRunRequest, CreateCycleRequest, CreateInitiativeRequest,
        CreateProjectRequest, CreateSequenceRequest, EntityKind, GitCommitReplacementInput,
        HandoffStatus, HandoffTransition, IssueHandoffRequest, PublishCandidateRequest,
        PublishSpecRevisionRequest, PurgeWorkspaceRequest, RebaseCycleRequest,
        RecordGitCommitRequest, ReviewCommitsRequest, RevisionOwnerKind,
        SetCoordinationRunStateRequest, SetEntityArchivedRequest, SetHandoffStateRequest,
        SetTaskStateRequest, SupersedeGitCommitRequest, TaskDefinitionInput, TaskTransition,
        TimelineRequest, UpdateEntityRequest, WorkQueueRequest,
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
