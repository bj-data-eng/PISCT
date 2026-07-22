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
    model::{
        CandidateDefinition, CandidateSnapshot, Command, CoordinationParticipantDefinition,
        CoordinationParticipantSnapshot, CoordinationRunDefinition, CoordinationRunSnapshot,
        CoordinationRunStatus, CoordinationRunTransition, CoordinationRunsResult, CyclePhase,
        CycleSnapshot, EntityDefinition, EntityFields, EntityKind, EventPayload, EventRecord,
        GitCommitSnapshot, HandoffDefinition, HandoffSnapshot, HandoffStatus, HandoffTransition,
        InitiativeSnapshot, NormalizedCoordinationRunsRequest, NormalizedReviewCommitsRequest,
        NormalizedTaskInput, NormalizedTimelineRequest, NormalizedWorkQueueRequest,
        ProjectDefinition, ProjectSnapshot, RecordResult, ReviewCommitsResult, RevisionOwnerKind,
        SequenceSnapshot, SpecRevisionDefinition, SpecRevisionSnapshot, TaskDefinition,
        TaskSnapshot, TaskStatus, TaskTransition, WorkQueue,
    },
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
    actor_id TEXT NOT NULL,
    subject_id TEXT NOT NULL,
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
    status TEXT NOT NULL CHECK (status IN ('pending', 'claimed', 'blocked', 'completed')),
    claimed_by TEXT,
    lease_until_ms INTEGER,
    blocked_reason TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (cycle_id, code),
    CHECK (
        (status = 'pending' AND claimed_by IS NULL AND lease_until_ms IS NULL AND blocked_reason IS NULL)
        OR (status = 'claimed' AND claimed_by IS NOT NULL AND lease_until_ms IS NOT NULL AND blocked_reason IS NULL)
        OR (status = 'blocked' AND claimed_by IS NOT NULL AND lease_until_ms IS NULL AND blocked_reason IS NOT NULL)
        OR (status = 'completed' AND claimed_by IS NULL AND lease_until_ms IS NULL AND blocked_reason IS NULL)
    )
);
CREATE TABLE IF NOT EXISTS coordination_task_dependencies (
    task_id TEXT NOT NULL,
    depends_on_task_id TEXT NOT NULL,
    PRIMARY KEY (task_id, depends_on_task_id)
);
CREATE TABLE IF NOT EXISTS coordination_git_commits (
    entity_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    entity_kind TEXT NOT NULL CHECK (entity_kind IN ('project', 'initiative', 'sequence', 'cycle', 'task')),
    repository TEXT NOT NULL,
    commit_sha TEXT NOT NULL,
    recorded_by TEXT NOT NULL,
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
INSERT OR REPLACE INTO telemetry_meta (key, value) VALUES ('schema_version', '3');
";

const EVENT_COLUMNS: &str = "sequence, event_id, command_id, observed_at_ms, workspace_id, actor_id, subject_id, kind, payload_json, command_json";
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
            if let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
                let found = row.get::<String>(0).map_err(StoreError::Backend)?;
                if found != "3" {
                    return Err(StoreError::UnsupportedSchema {
                        found,
                        expected: "3",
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
        let payload = prepare_payload(&transaction, command, observed_at_ms).await?;
        let payload_json = serde_json::to_string(&payload).map_err(StoreError::Serialize)?;
        let event_id = Uuid::now_v7().to_string();
        transaction
            .execute(
                "INSERT INTO coordination_events (event_id, command_id, command_json, observed_at_ms, workspace_id, actor_id, subject_id, kind, payload_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(event_id.clone()),
                    Value::Text(header.command_id().to_owned()),
                    Value::Text(command_json.to_owned()),
                    Value::Integer(observed_at_ms),
                    Value::Text(header.workspace_id().to_owned()),
                    Value::Text(header.actor_id().to_owned()),
                    Value::Text(payload.subject_id().to_owned()),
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
            header.actor_id(),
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
                actor_id: header.actor_id().to_owned(),
                subject_id: payload.subject_id().to_owned(),
                kind: payload.kind(),
                payload,
            },
            workspace_sequence: sequence,
        })
    }

    pub(crate) async fn work_queue(
        &self,
        request: &NormalizedWorkQueueRequest,
    ) -> Result<WorkQueue, StoreError> {
        build_work_queue(
            &self.database,
            request.workspace_id(),
            request.project_id(),
            request.initiative_id(),
            request.sequence_id(),
            request.include_archived(),
        )
        .await
    }

    pub(crate) async fn work_queue_for_workspace(
        &self,
        workspace_id: &str,
    ) -> Result<WorkQueue, StoreError> {
        build_work_queue(&self.database, workspace_id, None, None, None, false).await
    }

    pub(crate) async fn coordination_runs(
        &self,
        request: &NormalizedCoordinationRunsRequest,
    ) -> Result<CoordinationRunsResult, StoreError> {
        build_coordination_runs(
            &self.database,
            request.workspace_id(),
            request.owner_project_id(),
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
        let connection = self.database.connect().map_err(StoreError::Backend)?;
        read_timeline_on(
            &connection,
            request.workspace_id(),
            request.subject_id(),
            request.limit(),
        )
        .await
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
        let result = build_review_commits(
            &transaction,
            request.workspace_id(),
            request.entity_kind(),
            request.entity_id(),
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

    pub(crate) async fn workspaces(&self, limit: u32) -> Result<Vec<String>, StoreError> {
        let connection = self.database.connect().map_err(StoreError::Backend)?;
        let mut rows = connection
            .query(
                "SELECT workspace_id, MAX(sequence) AS last_sequence FROM coordination_events GROUP BY workspace_id ORDER BY last_sequence DESC LIMIT ?",
                vec![Value::Integer(i64::from(limit))],
            )
            .await
            .map_err(StoreError::Backend)?;
        let mut workspaces = Vec::new();
        while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
            workspaces.push(row.get::<String>(0).map_err(StoreError::Backend)?);
        }
        Ok(workspaces)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "command validation is centralized so every mutation shares one transactional gate"
)]
async fn prepare_payload(
    connection: &Connection,
    command: &Command,
    observed_at_ms: i64,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateProject {
            code,
            ordinal,
            title,
            repository,
            ..
        } => {
            ensure_unique_entity(
                connection,
                "coordination_projects",
                "workspace_id",
                workspace_id,
                code,
                *ordinal,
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
                    entity: new_entity(code, *ordinal, title),
                    repository: repository.clone(),
                },
            })
        }
        Command::CreateInitiative {
            project_id,
            code,
            ordinal,
            title,
            ..
        } => {
            let project =
                require_entity(connection, EntityKind::Project, project_id, workspace_id).await?;
            ensure_active(&project)?;
            ensure_unique_entity(
                connection,
                "coordination_initiatives",
                "project_id",
                project_id,
                code,
                *ordinal,
            )
            .await?;
            Ok(EventPayload::InitiativeCreated {
                project_id: project_id.clone(),
                initiative: new_entity(code, *ordinal, title),
            })
        }
        Command::PublishSpecRevision {
            owner_kind,
            owner_id,
            revision,
            artifact_uri,
            artifact_digest,
            ..
        } => {
            let owner = require_entity(
                connection,
                match owner_kind {
                    RevisionOwnerKind::Project => EntityKind::Project,
                    RevisionOwnerKind::Initiative => EntityKind::Initiative,
                },
                owner_id,
                workspace_id,
            )
            .await?;
            ensure_active(&owner)?;
            let project_id = match owner_kind {
                RevisionOwnerKind::Project => owner_id.clone(),
                RevisionOwnerKind::Initiative => owner.parent_id.clone(),
            };
            let project =
                require_entity(connection, EntityKind::Project, &project_id, workspace_id).await?;
            ensure_active(&project)?;
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_spec_revisions WHERE owner_id = ? AND revision = ? LIMIT 1",
                vec![
                    Value::Text(owner_id.clone()),
                    Value::Text(revision.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::DuplicateRevision {
                    owner_id: owner_id.clone(),
                    revision: revision.clone(),
                });
            }
            Ok(EventPayload::SpecRevisionPublished {
                owner_kind: *owner_kind,
                owner_id: owner_id.clone(),
                spec_revision: SpecRevisionDefinition {
                    spec_revision_id: Uuid::now_v7().to_string(),
                    revision: revision.clone(),
                    artifact_uri: artifact_uri.clone(),
                    artifact_digest: artifact_digest.clone(),
                },
            })
        }
        Command::CreateSequence {
            initiative_id,
            spec_revision_id,
            code,
            ordinal,
            title,
            ..
        } => {
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                initiative_id,
                workspace_id,
            )
            .await?;
            ensure_active(&initiative)?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            ensure_active(&project)?;
            require_sequence_spec_revision(
                connection,
                spec_revision_id,
                &project.entity_id,
                initiative_id,
                workspace_id,
            )
            .await?;
            ensure_unique_entity(
                connection,
                "coordination_sequences",
                "initiative_id",
                initiative_id,
                code,
                *ordinal,
            )
            .await?;
            Ok(EventPayload::SequenceCreated {
                initiative_id: initiative_id.clone(),
                spec_revision_id: spec_revision_id.clone(),
                sequence: new_entity(code, *ordinal, title),
            })
        }
        Command::CreateCycle {
            sequence_id,
            code,
            ordinal,
            title,
            tasks,
            ..
        } => {
            let context = require_sequence_context(connection, sequence_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error());
            }
            ensure_unique_entity(
                connection,
                "coordination_cycles",
                "sequence_id",
                sequence_id,
                code,
                *ordinal,
            )
            .await?;
            let task_definitions = resolve_new_tasks(connection, workspace_id, tasks).await?;
            Ok(EventPayload::CycleCreated {
                initiative_id: context.initiative_id,
                sequence_id: sequence_id.clone(),
                spec_revision_id: context.spec_revision_id,
                cycle: new_entity(code, *ordinal, title),
                tasks: task_definitions,
            })
        }
        Command::AddTask { cycle_id, task, .. } => {
            let context = require_cycle_context(connection, cycle_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error());
            }
            ensure_unique_entity(
                connection,
                "coordination_tasks",
                "cycle_id",
                cycle_id,
                &task.code,
                task.ordinal,
            )
            .await?;
            if cycle_is_complete(connection, cycle_id).await? {
                return Err(StoreError::InvalidTransition(
                    "completed cycles cannot receive additional tasks".into(),
                ));
            }
            let mut resolved =
                resolve_new_tasks(connection, workspace_id, std::slice::from_ref(task)).await?;
            Ok(EventPayload::TaskAdded {
                initiative_id: context.initiative_id,
                sequence_id: context.sequence_id,
                cycle_id: cycle_id.clone(),
                task: resolved
                    .pop()
                    .expect("one normalized task produces one definition"),
            })
        }
        Command::UpdateEntity {
            entity_kind,
            entity_id,
            code,
            ordinal,
            title,
            ..
        } => {
            let entity =
                require_active_entity_hierarchy(connection, *entity_kind, entity_id, workspace_id)
                    .await?;
            let current = EntityFields {
                code: code.clone().unwrap_or_else(|| entity.code.clone()),
                ordinal: ordinal.unwrap_or(entity.ordinal),
                title: title.clone().unwrap_or_else(|| entity.title.clone()),
            };
            let previous = EntityFields {
                code: entity.code,
                ordinal: entity.ordinal,
                title: entity.title,
            };
            if previous == current {
                return Err(StoreError::InvalidTransition(
                    "entity update does not change current state".into(),
                ));
            }
            ensure_unique_code_for_update(
                connection,
                *entity_kind,
                &entity.parent_id,
                entity_id,
                &current.code,
            )
            .await?;
            Ok(EventPayload::EntityUpdated {
                entity_kind: *entity_kind,
                entity_id: entity_id.clone(),
                parent_id: Some(entity.parent_id),
                previous,
                current,
            })
        }
        Command::SetEntityArchived {
            entity_kind,
            entity_id,
            archived,
            reason,
            ..
        } => {
            // Restoration is the only hierarchy mutation allowed to load an archived target.
            // Its ancestors must already be active, so restoration proceeds parent-first.
            let entity = require_entity(connection, *entity_kind, entity_id, workspace_id).await?;
            if entity.archived == *archived {
                return Err(StoreError::InvalidTransition(format!(
                    "{} '{entity_id}' is already {}",
                    entity_kind.as_str(),
                    if *archived { "archived" } else { "active" }
                )));
            }
            ensure_active_ancestors(connection, &entity, workspace_id).await?;
            Ok(EventPayload::EntityArchiveChanged {
                entity_kind: *entity_kind,
                entity_id: entity_id.clone(),
                archived: *archived,
                reason: reason.clone(),
            })
        }
        Command::AdoptSpecRevision {
            sequence_id,
            spec_revision_id,
            ..
        } => {
            let context = require_sequence_context(connection, sequence_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error());
            }
            require_sequence_spec_revision(
                connection,
                spec_revision_id,
                &context.project_id,
                &context.initiative_id,
                workspace_id,
            )
            .await?;
            if context.spec_revision_id == *spec_revision_id {
                return Err(StoreError::InvalidTransition(
                    "sequence already adopts that specification revision".into(),
                ));
            }
            Ok(EventPayload::SequenceSpecRevisionAdopted {
                sequence_id: sequence_id.clone(),
                previous_spec_revision_id: context.spec_revision_id,
                spec_revision_id: spec_revision_id.clone(),
            })
        }
        Command::RebaseCycle {
            cycle_id,
            spec_revision_id,
            reason,
            ..
        } => {
            let context = require_cycle_context(connection, cycle_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error());
            }
            require_sequence_spec_revision(
                connection,
                spec_revision_id,
                &context.project_id,
                &context.initiative_id,
                workspace_id,
            )
            .await?;
            if context.spec_revision_id == *spec_revision_id {
                return Err(StoreError::InvalidTransition(
                    "cycle already uses that specification revision".into(),
                ));
            }
            if cycle_is_complete(connection, cycle_id).await? {
                return Err(StoreError::InvalidTransition(
                    "completed cycles retain the specification revision they executed against"
                        .into(),
                ));
            }
            Ok(EventPayload::CycleRebased {
                cycle_id: cycle_id.clone(),
                previous_spec_revision_id: context.spec_revision_id,
                spec_revision_id: spec_revision_id.clone(),
                reason: reason.clone(),
            })
        }
        Command::ClaimNextTask {
            project_id,
            initiative_id,
            sequence_id,
            cycle_id,
            lease_seconds,
            ..
        } => {
            validate_claim_filters(
                connection,
                workspace_id,
                project_id.as_deref(),
                initiative_id.as_deref(),
                sequence_id.as_deref(),
                cycle_id.as_deref(),
            )
            .await?;
            let candidate = select_ready_task(
                connection,
                workspace_id,
                project_id.as_deref(),
                initiative_id.as_deref(),
                sequence_id.as_deref(),
                cycle_id.as_deref(),
            )
            .await?
            .ok_or(StoreError::NoReadyTask)?;
            let lease_ms = i64::from(*lease_seconds)
                .checked_mul(1_000)
                .and_then(|duration| observed_at_ms.checked_add(duration))
                .ok_or(StoreError::ClockOverflow)?;
            Ok(EventPayload::TaskClaimed {
                task_id: candidate.task_id,
                lease_until_ms: lease_ms,
                replaced_expired_actor_id: None,
            })
        }
        Command::RecoverTask {
            task_id,
            expected_displaced_actor_id,
            lease_seconds,
            reason,
            ..
        } => {
            let task = require_task_state(connection, task_id, workspace_id).await?;
            if let Some(archived) = task.archived_entity {
                return Err(archived.into_error());
            }
            if !matches!(task.status, TaskStatus::Claimed | TaskStatus::Blocked) {
                return Err(StoreError::InvalidTransition(format!(
                    "task '{task_id}' must be claimed or blocked to be recovered"
                )));
            }
            if task.claimed_by.as_deref() != Some(expected_displaced_actor_id) {
                return Err(StoreError::InvalidTransition(format!(
                    "task '{task_id}' is not assigned to expected displaced actor '{expected_displaced_actor_id}'"
                )));
            }
            if command.header().actor_id() == expected_displaced_actor_id {
                return Err(StoreError::InvalidTransition(
                    "recovery actor must differ from the displaced actor".into(),
                ));
            }
            let lease_until_ms = i64::from(*lease_seconds)
                .checked_mul(1_000)
                .and_then(|duration| observed_at_ms.checked_add(duration))
                .ok_or(StoreError::ClockOverflow)?;
            Ok(EventPayload::TaskRecovered {
                task_id: task_id.clone(),
                previous: task.status,
                displaced_actor_id: expected_displaced_actor_id.clone(),
                lease_until_ms,
                reason: reason.clone(),
            })
        }
        Command::SetTaskState {
            task_id,
            transition,
            note,
            ..
        } => {
            let task = require_task_state(connection, task_id, workspace_id).await?;
            if let Some(archived) = task.archived_entity {
                return Err(archived.into_error());
            }
            let actor_id = command.header().actor_id();
            let current = match transition {
                TaskTransition::Complete => {
                    require_active_claim(&task, actor_id, observed_at_ms)?;
                    TaskStatus::Completed
                }
                TaskTransition::Block => {
                    require_active_claim(&task, actor_id, observed_at_ms)?;
                    TaskStatus::Blocked
                }
                TaskTransition::Ready => {
                    if task.status != TaskStatus::Blocked
                        || task.claimed_by.as_deref() != Some(actor_id)
                    {
                        return Err(invalid_task_transition(task_id, task.status, *transition));
                    }
                    TaskStatus::Pending
                }
                TaskTransition::Release => {
                    if task.status != TaskStatus::Claimed
                        || task.claimed_by.as_deref() != Some(actor_id)
                    {
                        return Err(invalid_task_transition(task_id, task.status, *transition));
                    }
                    TaskStatus::Pending
                }
            };
            Ok(EventPayload::TaskStateChanged {
                task_id: task_id.clone(),
                previous: task.status,
                current,
                note: note.clone(),
            })
        }
        Command::RecordGitCommit {
            entity_kind,
            entity_id,
            commit,
            ..
        } => {
            require_active_entity_hierarchy(connection, *entity_kind, entity_id, workspace_id)
                .await?;
            let project =
                require_project_for_entity(connection, *entity_kind, entity_id, workspace_id)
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
                return Err(StoreError::InvalidTransition(
                    "Git commit is already attributed in this workspace and repository".into(),
                ));
            }
            Ok(EventPayload::GitCommitRecorded {
                entity_kind: *entity_kind,
                entity_id: entity_id.clone(),
                commit: commit.clone(),
            })
        }
        Command::CreateCoordinationRun {
            owner_project_id,
            code,
            ordinal,
            title,
            kind,
            participants,
            ..
        } => {
            let owner = require_project(connection, owner_project_id, workspace_id).await?;
            if owner.archived {
                return Err(StoreError::ArchivedEntity {
                    entity_kind: EntityKind::Project,
                    entity_id: owner_project_id.clone(),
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
                let project =
                    require_project(connection, &participant.project_id, workspace_id).await?;
                if project.archived {
                    return Err(StoreError::ArchivedEntity {
                        entity_kind: EntityKind::Project,
                        entity_id: participant.project_id.clone(),
                    });
                }
                definitions.push(CoordinationParticipantDefinition {
                    project_id: participant.project_id.clone(),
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
        Command::IssueHandoff {
            run_id,
            issuer_project_id,
            recipient_project_id,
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
            for project_id in [issuer_project_id, recipient_project_id] {
                if !scalar_exists(
                    connection,
                    "SELECT 1 FROM coordination_run_participants WHERE run_id = ? AND project_id = ? LIMIT 1",
                    vec![Value::Text(run_id.clone()), Value::Text(project_id.clone())],
                )
                .await?
                {
                    return Err(StoreError::InvalidFilter(format!(
                        "project '{project_id}' is not a participant in coordination run '{run_id}'"
                    )));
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
                    issuer_project_id: issuer_project_id.clone(),
                    recipient_project_id: recipient_project_id.clone(),
                },
            })
        }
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
    tasks: &[NormalizedTaskInput],
) -> Result<Vec<TaskDefinition>, StoreError> {
    let ids = tasks
        .iter()
        .map(|task| (task.code.clone(), Uuid::now_v7().to_string()))
        .collect::<HashMap<_, _>>();
    let mut definitions = Vec::with_capacity(tasks.len());

    for task in tasks {
        let entity_id = ids
            .get(&task.code)
            .expect("every normalized task has a generated identity")
            .clone();
        let mut dependencies = Vec::with_capacity(task.depends_on.len());
        let mut seen = HashSet::with_capacity(task.depends_on.len());
        for authored in &task.depends_on {
            let dependency_id = if let Some(local_id) = ids.get(authored) {
                local_id.clone()
            } else {
                let parsed = Uuid::parse_str(authored).map_err(|_| {
                    StoreError::InvalidDependency(format!(
                        "dependency '{authored}' is neither a task code in this cycle nor a task UUIDv7"
                    ))
                })?;
                if parsed.get_version_num() != 7 {
                    return Err(StoreError::InvalidDependency(format!(
                        "dependency '{authored}' is not a UUIDv7"
                    )));
                }
                require_task_dependency(connection, authored, workspace_id).await?;
                parsed.to_string()
            };
            if dependency_id == entity_id {
                return Err(StoreError::InvalidDependency(format!(
                    "task '{}' depends on itself",
                    task.code
                )));
            }
            if seen.insert(dependency_id.clone()) {
                dependencies.push(dependency_id);
            }
        }
        definitions.push(TaskDefinition {
            entity: EntityDefinition {
                entity_id,
                code: task.code.clone(),
                ordinal: task.ordinal,
                title: task.title.clone(),
            },
            depends_on_task_ids: dependencies,
        });
    }
    ensure_acyclic_dependencies(&definitions)?;
    Ok(definitions)
}

fn ensure_acyclic_dependencies(tasks: &[TaskDefinition]) -> Result<(), StoreError> {
    let local_ids = tasks
        .iter()
        .map(|task| task.entity.entity_id.as_str())
        .collect::<HashSet<_>>();
    let mut indegree = tasks
        .iter()
        .map(|task| (task.entity.entity_id.as_str(), 0_usize))
        .collect::<HashMap<_, _>>();
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();

    for task in tasks {
        for dependency in &task.depends_on_task_ids {
            if local_ids.contains(dependency.as_str()) {
                *indegree
                    .get_mut(task.entity.entity_id.as_str())
                    .expect("every local task has an indegree") += 1;
                dependents
                    .entry(dependency)
                    .or_default()
                    .push(&task.entity.entity_id);
            }
        }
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
                .expect("every dependent is a local task");
            *degree -= 1;
            if *degree == 0 {
                ready.push(dependent);
            }
        }
    }
    if visited != tasks.len() {
        return Err(StoreError::InvalidDependency(
            "task dependencies must form an acyclic graph".into(),
        ));
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "the projection reducer keeps all persisted event variants in one exhaustive match"
)]
async fn apply_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_id: &str,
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
            for task in tasks {
                insert_task(
                    connection,
                    TaskLocation {
                        workspace: workspace_id,
                        project: &project_id,
                        initiative: initiative_id,
                        sequence: sequence_id,
                        cycle: &cycle.entity_id,
                    },
                    task,
                    sequence,
                )
                .await?;
            }
        }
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
            insert_task(
                connection,
                TaskLocation {
                    workspace: workspace_id,
                    project: &project_id,
                    initiative: initiative_id,
                    sequence: sequence_id,
                    cycle: cycle_id,
                },
                task,
                sequence,
            )
            .await?;
        }
        EventPayload::EntityUpdated {
            entity_kind,
            entity_id,
            parent_id,
            previous,
            current,
        } => {
            apply_entity_update(
                connection,
                *entity_kind,
                entity_id,
                parent_id.as_deref().unwrap_or(workspace_id),
                previous,
                current,
                sequence,
            )
            .await?;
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
        EventPayload::TaskClaimed {
            task_id,
            lease_until_ms,
            ..
        }
        | EventPayload::TaskRecovered {
            task_id,
            lease_until_ms,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_tasks SET status = 'claimed', claimed_by = ?, lease_until_ms = ?, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(actor_id.to_owned()),
                        Value::Integer(*lease_until_ms),
                        Value::Integer(sequence),
                        Value::Text(task_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::TaskStateChanged {
            task_id,
            current,
            note,
            ..
        } => {
            if *current == TaskStatus::Blocked {
                connection
                    .execute(
                        "UPDATE coordination_tasks SET status = 'blocked', lease_until_ms = NULL, blocked_reason = ?, last_sequence = ? WHERE entity_id = ?",
                        vec![
                            note.clone().map_or(Value::Null, Value::Text),
                            Value::Integer(sequence),
                            Value::Text(task_id.clone()),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
            } else {
                connection
                    .execute(
                        "UPDATE coordination_tasks SET status = ?, claimed_by = NULL, lease_until_ms = NULL, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                        vec![
                            Value::Text(current.as_str().to_owned()),
                            Value::Integer(sequence),
                            Value::Text(task_id.clone()),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
            }
        }
        EventPayload::GitCommitRecorded {
            entity_kind,
            entity_id,
            commit,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(entity_kind.as_str().to_owned()),
                        Value::Text(commit.repository.clone()),
                        Value::Text(commit.commit_sha.clone()),
                        Value::Text(actor_id.to_owned()),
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
    }

    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = ? WHERE singleton = 1",
            vec![Value::Integer(sequence)],
        )
        .await
        .map_err(StoreError::Backend)?;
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

async fn insert_task(
    connection: &Connection,
    location: TaskLocation<'_>,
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
    parent_id: &str,
    previous: &EntityFields,
    current: &EntityFields,
    sequence: i64,
) -> Result<(), StoreError> {
    let table = entity_table(kind);
    let scope_column = entity_scope_column(kind);
    if previous.ordinal < current.ordinal {
        let sql = format!(
            "UPDATE {table} SET ordinal = ordinal - 1, last_sequence = ? WHERE {scope_column} = ? AND entity_id <> ? AND ordinal > ? AND ordinal <= ?"
        );
        connection
            .execute(
                sql,
                vec![
                    Value::Integer(sequence),
                    Value::Text(parent_id.to_owned()),
                    Value::Text(entity_id.to_owned()),
                    Value::Integer(i64::from(previous.ordinal)),
                    Value::Integer(i64::from(current.ordinal)),
                ],
            )
            .await
            .map_err(StoreError::Backend)?;
    } else if previous.ordinal > current.ordinal {
        let sql = format!(
            "UPDATE {table} SET ordinal = ordinal + 1, last_sequence = ? WHERE {scope_column} = ? AND entity_id <> ? AND ordinal >= ? AND ordinal < ?"
        );
        connection
            .execute(
                sql,
                vec![
                    Value::Integer(sequence),
                    Value::Text(parent_id.to_owned()),
                    Value::Text(entity_id.to_owned()),
                    Value::Integer(i64::from(current.ordinal)),
                    Value::Integer(i64::from(previous.ordinal)),
                ],
            )
            .await
            .map_err(StoreError::Backend)?;
    }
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
            &event.actor_id,
            &event.payload,
            event.sequence,
        )
        .await?;
    }
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "queue assembly constructs the complete ordered hierarchy in one consistent read"
)]
async fn build_work_queue(
    database: &Database,
    workspace_id: &str,
    project_filter: Option<&str>,
    initiative_filter: Option<&str>,
    sequence_filter: Option<&str>,
    include_archived: bool,
) -> Result<WorkQueue, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let as_of_sequence = workspace_sequence_on(&transaction, workspace_id).await?;
    let now = now_ms()?;

    if let Some(project_id) = project_filter {
        require_entity(&transaction, EntityKind::Project, project_id, workspace_id).await?;
    }
    if let Some(initiative_id) = initiative_filter {
        let initiative = require_entity(
            &transaction,
            EntityKind::Initiative,
            initiative_id,
            workspace_id,
        )
        .await?;
        if project_filter.is_some_and(|id| id != initiative.parent_id) {
            return Err(StoreError::InvalidFilter(
                "initiative_id does not belong to project_id".into(),
            ));
        }
    }
    if let Some(sequence_id) = sequence_filter {
        let context = require_sequence_context(&transaction, sequence_id, workspace_id).await?;
        if project_filter.is_some_and(|id| id != context.project_id) {
            return Err(StoreError::InvalidFilter(
                "sequence_id does not belong to project_id".into(),
            ));
        }
        if initiative_filter.is_some_and(|id| id != context.initiative_id) {
            return Err(StoreError::InvalidFilter(
                "sequence_id does not belong to initiative_id".into(),
            ));
        }
    }

    let revisions = load_revisions(&transaction, workspace_id).await?;
    let mut git_commits = load_git_commits(&transaction, workspace_id).await?;
    let dependencies = load_dependencies(&transaction, workspace_id).await?;
    let task_rows = load_tasks(&transaction, workspace_id).await?;
    let statuses = task_rows
        .iter()
        .map(|task| (task.entity_id.clone(), task.status))
        .collect::<HashMap<_, _>>();
    let mut tasks_by_cycle: HashMap<String, Vec<TaskRow>> = HashMap::new();
    for task in task_rows {
        tasks_by_cycle
            .entry(task.cycle_id.clone())
            .or_default()
            .push(task);
    }

    let mut cycles_by_sequence: HashMap<String, Vec<CycleRow>> = HashMap::new();
    for cycle in load_cycles(&transaction, workspace_id).await? {
        cycles_by_sequence
            .entry(cycle.sequence_id.clone())
            .or_default()
            .push(cycle);
    }
    let mut sequences_by_initiative: HashMap<String, Vec<SequenceRow>> = HashMap::new();
    for sequence in load_sequences(&transaction, workspace_id).await? {
        sequences_by_initiative
            .entry(sequence.initiative_id.clone())
            .or_default()
            .push(sequence);
    }
    let mut initiatives_by_project: HashMap<String, Vec<InitiativeRow>> = HashMap::new();
    for initiative in load_initiatives(&transaction, workspace_id).await? {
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

    let mut projects = Vec::new();
    for project in load_projects(&transaction, workspace_id).await? {
        if project_filter.is_some_and(|filter| filter != project.entity_id)
            || (!include_archived && project.archived)
        {
            continue;
        }
        let project_path = project.code.clone();
        let mut initiative_snapshots = Vec::new();
        for initiative in initiatives_by_project
            .remove(&project.entity_id)
            .unwrap_or_default()
        {
            if initiative_filter.is_some_and(|filter| filter != initiative.entity_id)
                || (!include_archived && initiative.archived)
            {
                continue;
            }
            let initiative_path = format!("{project_path}/{}", initiative.code);
            let mut sequence_snapshots = Vec::new();
            for sequence in sequences_by_initiative
                .remove(&initiative.entity_id)
                .unwrap_or_default()
            {
                if sequence_filter.is_some_and(|filter| filter != sequence.entity_id)
                    || (!include_archived && sequence.archived)
                {
                    continue;
                }
                let sequence_revision = revision_snapshot(&revisions, &sequence.spec_revision_id)?;
                let sequence_path = format!("{initiative_path}/{}", sequence.code);
                let mut cycle_snapshots = Vec::new();
                for cycle in cycles_by_sequence
                    .remove(&sequence.entity_id)
                    .unwrap_or_default()
                {
                    if !include_archived && cycle.archived {
                        continue;
                    }
                    let cycle_revision = revision_snapshot(&revisions, &cycle.spec_revision_id)?;
                    let cycle_path = format!("{sequence_path}/{}", cycle.code);
                    let mut task_snapshots = Vec::new();
                    for task in tasks_by_cycle.remove(&cycle.entity_id).unwrap_or_default() {
                        if !include_archived && task.archived {
                            continue;
                        }
                        let dependency_ids = dependencies
                            .get(&task.entity_id)
                            .cloned()
                            .unwrap_or_default();
                        let mut dependencies_satisfied = true;
                        for dependency_id in &dependency_ids {
                            let Some(status) = statuses.get(dependency_id) else {
                                return Err(StoreError::CorruptProjection(format!(
                                    "task '{}' references missing dependency '{dependency_id}'",
                                    task.entity_id
                                )));
                            };
                            dependencies_satisfied &= *status == TaskStatus::Completed;
                        }
                        let task_git_commits =
                            git_commits.remove(&task.entity_id).unwrap_or_default();
                        task_snapshots.push(TaskSnapshot {
                            entity_id: task.entity_id,
                            code: task.code.clone(),
                            ordinal: task.ordinal,
                            title: task.title,
                            path: format!("{cycle_path}/{}", task.code),
                            status: task.status,
                            claimed_by: task.claimed_by,
                            lease_until_ms: task.lease_until_ms,
                            blocked_reason: task.blocked_reason,
                            depends_on_task_ids: dependency_ids,
                            dependencies_satisfied,
                            git_commits: task_git_commits,
                            archived: task.archived,
                            last_sequence: task.last_sequence,
                        });
                    }
                    let mut cycle_git_commits =
                        git_commits.remove(&cycle.entity_id).unwrap_or_default();
                    for task in &task_snapshots {
                        cycle_git_commits.extend(task.git_commits.iter().cloned());
                    }
                    sort_git_commits(&mut cycle_git_commits);
                    cycle_snapshots.push(CycleSnapshot {
                        entity_id: cycle.entity_id,
                        code: cycle.code,
                        ordinal: cycle.ordinal,
                        title: cycle.title,
                        path: cycle_path,
                        phase: CyclePhase::Planned,
                        spec_revision: cycle_revision,
                        git_commits: cycle_git_commits,
                        tasks: task_snapshots,
                        archived: cycle.archived,
                        last_sequence: cycle.last_sequence,
                    });
                }
                let mut sequence_git_commits =
                    git_commits.remove(&sequence.entity_id).unwrap_or_default();
                for cycle in &cycle_snapshots {
                    sequence_git_commits.extend(cycle.git_commits.iter().cloned());
                }
                sort_git_commits(&mut sequence_git_commits);
                sequence_snapshots.push(SequenceSnapshot {
                    entity_id: sequence.entity_id,
                    code: sequence.code,
                    ordinal: sequence.ordinal,
                    title: sequence.title,
                    path: sequence_path,
                    adopted_spec_revision: sequence_revision,
                    git_commits: sequence_git_commits,
                    cycles: cycle_snapshots,
                    archived: sequence.archived,
                    last_sequence: sequence.last_sequence,
                });
            }
            let mut initiative_git_commits = git_commits
                .remove(&initiative.entity_id)
                .unwrap_or_default();
            for sequence in &sequence_snapshots {
                initiative_git_commits.extend(sequence.git_commits.iter().cloned());
            }
            sort_git_commits(&mut initiative_git_commits);
            initiative_snapshots.push(InitiativeSnapshot {
                entity_id: initiative.entity_id.clone(),
                code: initiative.code.clone(),
                ordinal: initiative.ordinal,
                title: initiative.title,
                path: initiative_path,
                spec_revisions: revisions_by_owner
                    .remove(&initiative.entity_id)
                    .unwrap_or_default(),
                git_commits: initiative_git_commits,
                sequences: sequence_snapshots,
                archived: initiative.archived,
                last_sequence: initiative.last_sequence,
            });
        }
        let mut project_git_commits = git_commits.remove(&project.entity_id).unwrap_or_default();
        for initiative in &initiative_snapshots {
            project_git_commits.extend(initiative.git_commits.iter().cloned());
        }
        sort_git_commits(&mut project_git_commits);
        projects.push(ProjectSnapshot {
            entity_id: project.entity_id.clone(),
            code: project.code,
            ordinal: project.ordinal,
            title: project.title,
            repository: project.repository,
            path: project_path,
            spec_revisions: revisions_by_owner
                .remove(&project.entity_id)
                .unwrap_or_default(),
            git_commits: project_git_commits,
            initiatives: initiative_snapshots,
            archived: project.archived,
            last_sequence: project.last_sequence,
        });
    }
    transaction.commit().await.map_err(StoreError::Backend)?;

    Ok(finalize_work_queue(
        WorkQueue {
            workspace_id: workspace_id.to_owned(),
            as_of_sequence,
            projects,
            current: Vec::new(),
            ready: Vec::new(),
            blocked: Vec::new(),
            next: None,
        },
        now,
    ))
}

async fn build_coordination_runs(
    database: &Database,
    workspace_filter: Option<&str>,
    owner_project_filter: Option<&str>,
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
    let mut sql = String::from(
        "SELECT r.run_id, r.workspace_id, r.owner_project_id, r.code, r.ordinal, r.title, r.kind, r.status, COALESCE(r.note, ''), r.last_sequence FROM coordination_runs r JOIN coordination_projects p ON p.entity_id = r.owner_project_id AND p.workspace_id = r.workspace_id WHERE 1 = 1",
    );
    let mut parameters = Vec::new();
    if let Some(workspace_id) = workspace_filter {
        sql.push_str(" AND r.workspace_id = ?");
        parameters.push(Value::Text(workspace_id.to_owned()));
    }
    if let Some(project_id) = owner_project_filter {
        sql.push_str(" AND r.owner_project_id = ?");
        parameters.push(Value::Text(project_id.to_owned()));
    }
    if !include_terminal {
        sql.push_str(" AND r.status NOT IN ('completed', 'superseded')");
    }
    sql.push_str(
        " ORDER BY r.workspace_id, p.ordinal, p.code, p.entity_id, r.ordinal, r.code, r.run_id",
    );
    let mut rows = transaction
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
        run_rows.push((
            run_id,
            row.get::<String>(1).map_err(StoreError::Backend)?,
            row.get::<String>(2).map_err(StoreError::Backend)?,
            row.get::<String>(3).map_err(StoreError::Backend)?,
            decode_ordinal(&row, 4)?,
            row.get::<String>(5).map_err(StoreError::Backend)?,
            row.get::<String>(6).map_err(StoreError::Backend)?,
            status,
            (!note.is_empty()).then_some(note),
            row.get::<i64>(9).map_err(StoreError::Backend)?,
        ));
    }
    drop(rows);

    let mut runs = Vec::with_capacity(run_rows.len());
    for (
        run_id,
        workspace_id,
        owner_project_id,
        code,
        ordinal,
        title,
        kind,
        status,
        note,
        last_sequence,
    ) in run_rows
    {
        let participants =
            load_coordination_participants(&transaction, &run_id, &workspace_id).await?;
        let handoffs = load_handoffs(&transaction, &run_id, &workspace_id).await?;
        runs.push(CoordinationRunSnapshot {
            run_id,
            workspace_id,
            owner_project_id,
            code,
            ordinal,
            title,
            kind,
            status,
            note,
            participants,
            handoffs,
            last_sequence,
        });
    }
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(CoordinationRunsResult {
        as_of_sequence,
        runs,
    })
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
            project_id: row.get::<String>(0).map_err(StoreError::Backend)?,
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
            "SELECT h.handoff_id, h.workspace_id, h.code, h.ordinal, h.objective, h.issuer_project_id, h.recipient_project_id, h.status, COALESCE(h.blocked_reason, ''), h.last_sequence FROM coordination_handoffs h JOIN coordination_runs r ON r.run_id = h.run_id AND r.workspace_id = h.workspace_id JOIN coordination_projects issuer ON issuer.entity_id = h.issuer_project_id AND issuer.workspace_id = h.workspace_id JOIN coordination_projects recipient ON recipient.entity_id = h.recipient_project_id AND recipient.workspace_id = h.workspace_id WHERE h.run_id = ? AND h.workspace_id = ? ORDER BY h.ordinal, h.code, h.handoff_id",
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
        issuer_project_id,
        recipient_project_id,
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
            issuer_project_id,
            recipient_project_id,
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
            "SELECT c.candidate_id, c.project_id, c.repository, c.commit_sha, c.report_uri, c.report_digest, c.published_sequence FROM coordination_candidates c JOIN coordination_handoffs h ON h.handoff_id = c.handoff_id AND h.workspace_id = c.workspace_id JOIN coordination_projects p ON p.entity_id = c.project_id AND p.workspace_id = c.workspace_id WHERE c.handoff_id = ? AND c.workspace_id = ? ORDER BY c.published_sequence, c.candidate_id",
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
            project_id: row.get::<String>(1).map_err(StoreError::Backend)?,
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
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_initiatives WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_sequences WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND project_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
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
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_sequences WHERE workspace_id = ? AND initiative_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND initiative_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND initiative_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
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
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND sequence_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND sequence_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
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
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND cycle_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Task => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND entity_id = ? ORDER BY recorded_sequence, repository, commit_sha",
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
    Ok(ReviewCommitsResult {
        workspace_id: workspace_id.to_owned(),
        as_of_sequence,
        entity_kind,
        entity_id: entity_id.to_owned(),
        code: entity.code,
        title: entity.title,
        path,
        commits,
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
    let stored_kind = row.get::<String>(7).map_err(StoreError::Backend)?;
    let payload_json = row.get::<String>(8).map_err(StoreError::Backend)?;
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
            actor_id: row.get::<String>(5).map_err(StoreError::Backend)?,
            subject_id: row.get::<String>(6).map_err(StoreError::Backend)?,
            kind,
            payload,
        },
        command_json: row.get::<String>(9).map_err(StoreError::Backend)?,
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
    workspace_id: &str,
) -> Result<(), StoreError> {
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_tasks WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
        vec![
            Value::Text(task_id.to_owned()),
            Value::Text(workspace_id.to_owned()),
        ],
    )
    .await?
    {
        Ok(())
    } else {
        Err(StoreError::InvalidDependency(format!(
            "task dependency '{task_id}' does not exist in this workspace"
        )))
    }
}

#[derive(Debug)]
struct TaskStateRow {
    status: TaskStatus,
    claimed_by: Option<String>,
    lease_until_ms: Option<i64>,
    archived_entity: Option<ArchivedEntity>,
}

async fn require_task_state(
    connection: &Connection,
    task_id: &str,
    workspace_id: &str,
) -> Result<TaskStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT t.status, COALESCE(t.claimed_by, ''), COALESCE(t.lease_until_ms, 0), t.archived, t.cycle_id, c.archived, t.sequence_id, s.archived, t.initiative_id, i.archived, t.project_id, p.archived FROM coordination_tasks t JOIN coordination_cycles c ON c.entity_id = t.cycle_id AND c.workspace_id = t.workspace_id JOIN coordination_sequences s ON s.entity_id = t.sequence_id AND s.workspace_id = t.workspace_id JOIN coordination_initiatives i ON i.entity_id = t.initiative_id AND i.workspace_id = t.workspace_id JOIN coordination_projects p ON p.entity_id = t.project_id AND p.workspace_id = t.workspace_id WHERE t.entity_id = ? AND t.workspace_id = ? LIMIT 1",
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
    let claimed = row.get::<String>(1).map_err(StoreError::Backend)?;
    let lease = row.get::<i64>(2).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(3).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Task,
            entity_id: task_id.to_owned(),
        })
    } else if row.get::<i64>(5).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Cycle,
            entity_id: row.get::<String>(4).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(7).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: row.get::<String>(6).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(9).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: row.get::<String>(8).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(11).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: row.get::<String>(10).map_err(StoreError::Backend)?,
        })
    } else {
        None
    };
    Ok(TaskStateRow {
        status,
        claimed_by: (!claimed.is_empty()).then_some(claimed),
        lease_until_ms: (lease != 0).then_some(lease),
        archived_entity,
    })
}

fn require_active_claim(
    task: &TaskStateRow,
    actor_id: &str,
    now_ms: i64,
) -> Result<(), StoreError> {
    if task.status != TaskStatus::Claimed
        || task.claimed_by.as_deref() != Some(actor_id)
        || task.lease_until_ms.is_none_or(|lease| lease <= now_ms)
    {
        return Err(StoreError::InvalidTransition(
            "task requires an active claim held by the acting agent".into(),
        ));
    }
    Ok(())
}

fn invalid_task_transition(
    task_id: &str,
    status: TaskStatus,
    transition: TaskTransition,
) -> StoreError {
    StoreError::InvalidTransition(format!(
        "task '{task_id}' is {status:?} and cannot apply {transition:?}"
    ))
}

async fn validate_claim_filters(
    connection: &Connection,
    workspace_id: &str,
    project_id: Option<&str>,
    initiative_id: Option<&str>,
    sequence_id: Option<&str>,
    cycle_id: Option<&str>,
) -> Result<(), StoreError> {
    if let Some(project_id) = project_id {
        let project =
            require_entity(connection, EntityKind::Project, project_id, workspace_id).await?;
        ensure_active(&project)?;
    }
    if let Some(initiative_id) = initiative_id {
        let initiative = require_active_entity_hierarchy(
            connection,
            EntityKind::Initiative,
            initiative_id,
            workspace_id,
        )
        .await?;
        if project_id.is_some_and(|id| id != initiative.parent_id) {
            return Err(StoreError::InvalidFilter(
                "initiative_id does not belong to project_id".into(),
            ));
        }
    }
    if let Some(sequence_id) = sequence_id {
        let sequence = require_sequence_context(connection, sequence_id, workspace_id).await?;
        if let Some(archived) = sequence.archived_entity {
            return Err(archived.into_error());
        }
        if project_id.is_some_and(|id| id != sequence.project_id)
            || initiative_id.is_some_and(|id| id != sequence.initiative_id)
        {
            return Err(StoreError::InvalidFilter(
                "sequence_id does not belong to the requested hierarchy".into(),
            ));
        }
    }
    if let Some(cycle_id) = cycle_id {
        let cycle = require_cycle_context(connection, cycle_id, workspace_id).await?;
        if let Some(archived) = cycle.archived_entity {
            return Err(archived.into_error());
        }
        if project_id.is_some_and(|id| id != cycle.project_id)
            || initiative_id.is_some_and(|id| id != cycle.initiative_id)
            || sequence_id.is_some_and(|id| id != cycle.sequence_id)
        {
            return Err(StoreError::InvalidFilter(
                "cycle_id does not belong to the requested hierarchy".into(),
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
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? ORDER BY recorded_sequence, repository, commit_sha",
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
    Ok(commits)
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
        attributed_entity_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        recorded_by: row.get::<String>(4).map_err(StoreError::Backend)?,
        recorded_sequence: row.get::<i64>(5).map_err(StoreError::Backend)?,
    })
}

fn sort_git_commits(commits: &mut [GitCommitSnapshot]) {
    commits.sort_by(|left, right| {
        left.recorded_sequence
            .cmp(&right.recorded_sequence)
            .then_with(|| left.repository.cmp(&right.repository))
            .then_with(|| left.commit_sha.cmp(&right.commit_sha))
            .then_with(|| left.attributed_entity_id.cmp(&right.attributed_entity_id))
    });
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
    let mut revisions = HashMap::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let spec_revision_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let owner_kind_text = row.get::<String>(1).map_err(StoreError::Backend)?;
        let owner_kind = RevisionOwnerKind::parse(&owner_kind_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "specification revision '{spec_revision_id}' has unknown owner kind '{owner_kind_text}'"
            ))
        })?;
        revisions.insert(
            spec_revision_id.clone(),
            RevisionRow {
                snapshot: SpecRevisionSnapshot {
                    spec_revision_id,
                    owner_kind,
                    owner_id: row.get::<String>(2).map_err(StoreError::Backend)?,
                    revision: row.get::<String>(3).map_err(StoreError::Backend)?,
                    artifact_uri: row.get::<String>(4).map_err(StoreError::Backend)?,
                    artifact_digest: row.get::<String>(5).map_err(StoreError::Backend)?,
                    published_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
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
    claimed_by: Option<String>,
    lease_until_ms: Option<i64>,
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
            "SELECT entity_id, cycle_id, code, ordinal, title, status, COALESCE(claimed_by, ''), COALESCE(lease_until_ms, 0), COALESCE(blocked_reason, ''), archived, last_sequence FROM coordination_tasks WHERE workspace_id = ? ORDER BY cycle_id, ordinal, code, entity_id",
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
        let claimed_by = row.get::<String>(6).map_err(StoreError::Backend)?;
        let lease = row.get::<i64>(7).map_err(StoreError::Backend)?;
        let blocked = row.get::<String>(8).map_err(StoreError::Backend)?;
        result.push(TaskRow {
            entity_id,
            cycle_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 3)?,
            title: row.get::<String>(4).map_err(StoreError::Backend)?,
            status,
            claimed_by: (!claimed_by.is_empty()).then_some(claimed_by),
            lease_until_ms: (lease != 0).then_some(lease),
            blocked_reason: (!blocked.is_empty()).then_some(blocked),
            archived: row.get::<i64>(9).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(10).map_err(StoreError::Backend)?,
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
    NotFound {
        entity_kind: EntityKind,
        entity_id: String,
    },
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
    InvalidDependency(String),
    InvalidTransition(String),
    InvalidFilter(String),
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

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(
                formatter,
                "database path is not valid UTF-8: {}",
                path.display()
            ),
            Self::CreateDirectory { path, source } => write!(
                formatter,
                "failed to create database directory {}: {source}",
                path.display()
            ),
            Self::MissingDataDirectory => {
                formatter.write_str("no local user data directory is available")
            }
            Self::UnsupportedSchema { found, expected } => write!(
                formatter,
                "telemetry database schema {found} is unsupported; delete it and create schema {expected}"
            ),
            Self::Backend(error) => write!(formatter, "local Turso operation failed: {error}"),
            Self::Serialize(error) => write!(formatter, "serialization failed: {error}"),
            Self::CorruptRecord { sequence, reason } => {
                write!(formatter, "event {sequence} is corrupt: {reason}")
            }
            Self::CorruptProjection(reason) => {
                write!(formatter, "coordination projection is corrupt: {reason}")
            }
            Self::IdempotencyConflict { command_id } => write!(
                formatter,
                "command_id '{command_id}' was already used for a different command in this workspace"
            ),
            Self::StaleWorkspace {
                workspace_id,
                expected,
                actual,
            } => write!(
                formatter,
                "workspace '{workspace_id}' changed: expected sequence {expected}, current sequence is {actual}"
            ),
            Self::NotFound {
                entity_kind,
                entity_id,
            } => write!(
                formatter,
                "{} '{entity_id}' was not found in this workspace",
                entity_kind.as_str()
            ),
            Self::SpecRevisionNotFound {
                spec_revision_id,
                owner_id,
            } => write!(
                formatter,
                "specification revision '{spec_revision_id}' was not found for owner '{owner_id}'"
            ),
            Self::DuplicateCode { parent_id, code } => write!(
                formatter,
                "code '{code}' already exists under parent '{parent_id}'"
            ),
            Self::DuplicateOrdinal { parent_id, ordinal } => write!(
                formatter,
                "ordinal {ordinal} already exists under parent '{parent_id}'"
            ),
            Self::DuplicateRevision { owner_id, revision } => write!(
                formatter,
                "revision '{revision}' already exists for owner '{owner_id}'"
            ),
            Self::DuplicateRepository(repository) => {
                duplicate_repository_error(formatter, repository)
            }
            Self::RepositoryMismatch { expected, actual } => write!(
                formatter,
                "repository '{actual}' does not match the project's registered repository '{expected}'"
            ),
            Self::CoordinationRunNotFound(run_id) => {
                write!(formatter, "coordination run '{run_id}' was not found")
            }
            Self::HandoffNotFound(handoff_id) => {
                write!(formatter, "handoff '{handoff_id}' was not found")
            }
            Self::InvalidDependency(reason)
            | Self::InvalidTransition(reason)
            | Self::InvalidFilter(reason) => formatter.write_str(reason),
            Self::ArchivedEntity {
                entity_kind,
                entity_id,
            } => {
                write!(
                    formatter,
                    "{} '{entity_id}' is archived",
                    entity_kind.as_str()
                )
            }
            Self::NoReadyTask => formatter.write_str("no eligible task is ready to claim"),
            Self::WriteContention { attempts } => write!(
                formatter,
                "local Turso write remained busy after {attempts} attempts"
            ),
            Self::ClockBeforeEpoch => formatter.write_str("system clock is before the Unix epoch"),
            Self::ClockOverflow => formatter.write_str("system clock cannot be represented"),
        }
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
        AdoptSpecRevisionRequest, ClaimNextTaskRequest, CoordinationParticipantInput,
        CoordinationRunTransition, CoordinationRunsRequest, CreateCoordinationRunRequest,
        CreateCycleRequest, CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
        EntityKind, EventKind, HandoffStatus, HandoffTransition, IssueHandoffRequest,
        PublishCandidateRequest, PublishSpecRevisionRequest, RebaseCycleRequest,
        RecordGitCommitRequest, RecoverTaskRequest, ReviewCommitsRequest, RevisionOwnerKind,
        SetCoordinationRunStateRequest, SetEntityArchivedRequest, SetHandoffStateRequest,
        SetTaskStateRequest, TaskDefinitionInput, TaskTransition, UpdateEntityRequest,
        WorkQueueRequest,
    };

    use super::*;

    fn digest(hex_digit: &str) -> String {
        format!("sha256:{}", hex_digit.repeat(64))
    }

    async fn create_fixture(store: &TelemetryStore, workspace: &str) -> (String, String, String) {
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Agent telemetry".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project");
        let project_id = project.event.subject_id;
        let initiative = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-initiative".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: project.workspace_sequence,
                    project_id,
                    code: "I01".into(),
                    ordinal: 1,
                    title: "Telemetry".into(),
                }
                .normalize()
                .expect("initiative command"),
            )
            .await
            .expect("initiative");
        let initiative_id = initiative.event.subject_id;
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-revision".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: initiative.workspace_sequence,
                    owner_kind: RevisionOwnerKind::Initiative,
                    owner_id: initiative_id.clone(),
                    revision: "R01".into(),
                    artifact_uri: "plans/specs/I01.md".into(),
                    artifact_digest: digest("a"),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision");
        let revision_id = revision.event.subject_id;
        let sequence = store
            .execute(
                &CreateSequenceRequest {
                    command_id: "cmd-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    initiative_id: initiative_id.clone(),
                    spec_revision_id: revision_id.clone(),
                    code: "S01".into(),
                    ordinal: 1,
                    title: "First sequence".into(),
                }
                .normalize()
                .expect("sequence command"),
            )
            .await
            .expect("sequence");
        (initiative_id, revision_id, sequence.event.subject_id)
    }

    async fn create_cycle(store: &TelemetryStore, workspace: &str, sequence_id: &str, cursor: i64) {
        store
            .execute(
                &CreateCycleRequest {
                    command_id: "cmd-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: cursor,
                    sequence_id: sequence_id.into(),
                    code: "C01".into(),
                    ordinal: 1,
                    title: "First cycle".into(),
                    tasks: vec![
                        TaskDefinitionInput {
                            code: "T01".into(),
                            ordinal: 1,
                            title: "Model".into(),
                            depends_on: Vec::new(),
                        },
                        TaskDefinitionInput {
                            code: "T02".into(),
                            ordinal: 2,
                            title: "Expose".into(),
                            depends_on: vec!["T01".into()],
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
            .entity_id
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
            project_id: project.entity_id.clone(),
            initiative_id,
            sequence_id,
            cycle_id: cycle.entity_id.clone(),
            task_id: cycle.tasks[0].entity_id.clone(),
            cursor: queue.as_of_sequence,
        }
    }

    async fn set_archived(
        store: &TelemetryStore,
        workspace: &str,
        cursor: i64,
        entity_kind: EntityKind,
        entity_id: &str,
        archived: bool,
        command_id: &str,
    ) -> Result<RecordResult, StoreError> {
        store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: command_id.into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: cursor,
                    entity_kind,
                    entity_id: entity_id.into(),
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

    async fn claim_task(
        store: &TelemetryStore,
        workspace: &str,
        actor_id: &str,
        command_id: &str,
    ) -> RecordResult {
        let cursor = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .as_of_sequence;
        store
            .execute(
                &ClaimNextTaskRequest {
                    command_id: command_id.into(),
                    workspace_id: workspace.into(),
                    actor_id: actor_id.into(),
                    expected_workspace_sequence: cursor,
                    project_id: None,
                    initiative_id: None,
                    sequence_id: None,
                    cycle_id: None,
                    lease_seconds: Some(300),
                }
                .normalize()
                .expect("claim command"),
            )
            .await
            .expect("claim")
    }

    fn recover_task_command(
        workspace: &str,
        task_id: &str,
        actor_id: &str,
        displaced_actor_id: &str,
        command_id: &str,
        cursor: i64,
    ) -> Command {
        RecoverTaskRequest {
            command_id: command_id.into(),
            workspace_id: workspace.into(),
            actor_id: actor_id.into(),
            expected_workspace_sequence: cursor,
            task_id: task_id.into(),
            expected_displaced_actor_id: displaced_actor_id.into(),
            lease_seconds: Some(600),
            reason: "The previous assignment was abandoned after coordinator verification".into(),
        }
        .normalize()
        .expect("recover command")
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
                    project_id: None,
                    initiative_id: None,
                    sequence_id: None,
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
                    actor_id: "coordinator-a".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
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
                    actor_id: "coordinator-b".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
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
            actor_id: "coordinator".into(),
            expected_workspace_sequence: 0,
            code: "P01".into(),
            ordinal: 1,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: first.workspace_sequence,
                    code: "P02".into(),
                    ordinal: 2,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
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
            actor_id: "coordinator".into(),
            expected_workspace_sequence: first.workspace_sequence,
            code: "P02".into(),
            ordinal: 2,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Project".into(),
                    repository: "/repo-stale".into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("project");
        let project_id = project.event.subject_id;
        let first = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-first".into(),
                    workspace_id: "/repo-stale".into(),
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: project.workspace_sequence,
                    project_id: project_id.clone(),
                    code: "I01".into(),
                    ordinal: 1,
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
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: first.workspace_sequence,
                    project_id: project_id.clone(),
                    code: "I02".into(),
                    ordinal: 2,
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
                    actor_id: "agent-b".into(),
                    expected_workspace_sequence: first.workspace_sequence,
                    project_id,
                    code: "I03".into(),
                    ordinal: 3,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: cursor,
                    sequence_id,
                    code: "C01".into(),
                    ordinal: 1,
                    title: "Cycle".into(),
                    tasks: vec![
                        TaskDefinitionInput {
                            code: "T01".into(),
                            ordinal: 1,
                            title: "One".into(),
                            depends_on: vec!["T02".into()],
                        },
                        TaskDefinitionInput {
                            code: "T02".into(),
                            ordinal: 2,
                            title: "Two".into(),
                            depends_on: vec!["T01".into()],
                        },
                    ],
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect_err("dependency cycle");

        assert!(matches!(error, StoreError::InvalidDependency(_)));
    }

    #[tokio::test]
    async fn entity_reorder_updates_the_deterministic_path_order() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reorder";
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-reorder".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Project".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("command"),
            )
            .await
            .expect("project");
        let project_id = project.event.subject_id;
        let first = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-i1".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: project.workspace_sequence,
                    project_id: project_id.clone(),
                    code: "I01".into(),
                    ordinal: 1,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: first.workspace_sequence,
                    project_id,
                    code: "I02".into(),
                    ordinal: 2,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: second.workspace_sequence,
                    entity_kind: EntityKind::Initiative,
                    entity_id: second.event.subject_id,
                    code: None,
                    ordinal: Some(1),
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
        assert_eq!(queue.projects[0].initiatives[1].ordinal, 2);
    }

    #[tokio::test]
    async fn rebase_keeps_cycle_identity() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-rebase";
        let (initiative_id, _, sequence_id) = create_fixture(&store, workspace).await;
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: before.as_of_sequence,
                    owner_kind: RevisionOwnerKind::Initiative,
                    owner_id: initiative_id,
                    revision: "R02".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    cycle_id: cycle_id.clone(),
                    spec_revision_id: revision.event.subject_id,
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
        assert_eq!(cycle.spec_revision.revision, "R02");
    }

    #[tokio::test]
    async fn sequence_can_be_created_with_a_same_project_project_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-create-sequence-project-revision";
        let (initiative_id, _, _) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let project_id = queue.projects[0].entity_id.clone();
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-project-revision-for-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    owner_kind: RevisionOwnerKind::Project,
                    owner_id: project_id.clone(),
                    revision: "R01".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    initiative_id,
                    spec_revision_id: revision.event.subject_id,
                    code: "S02".into(),
                    ordinal: 2,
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
        assert_eq!(adopted_revision.owner_id, project_id);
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
        let project_id = queue.projects[0].entity_id.clone();
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-project-revision-for-adoption".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    owner_kind: RevisionOwnerKind::Project,
                    owner_id: project_id.clone(),
                    revision: "R01".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    sequence_id,
                    spec_revision_id: revision.event.subject_id,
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
        assert_eq!(adopted_revision.owner_id, project_id);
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
        let project_id = queue.projects[0].entity_id.clone();
        let cycle_id = queue.projects[0].initiatives[0].sequences[0].cycles[0]
            .entity_id
            .clone();
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-project-revision-for-rebase".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    owner_kind: RevisionOwnerKind::Project,
                    owner_id: project_id.clone(),
                    revision: "R01".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    cycle_id: cycle_id.clone(),
                    spec_revision_id: revision.event.subject_id,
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
        assert_eq!(cycle.spec_revision.owner_id, project_id);
    }

    #[tokio::test]
    async fn sequence_rejects_a_project_revision_owned_by_another_project() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reject-other-project-revision";
        let (initiative_id, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let other_project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-other-project".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    code: "P02".into(),
                    ordinal: 2,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: other_project.workspace_sequence,
                    owner_kind: RevisionOwnerKind::Project,
                    owner_id: other_project.event.subject_id,
                    revision: "R01".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    sequence_id,
                    spec_revision_id: revision.event.subject_id.clone(),
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect_err("revision from another project");

        assert!(matches!(
            error,
            StoreError::SpecRevisionNotFound {
                spec_revision_id,
                owner_id,
            } if spec_revision_id == revision.event.subject_id && owner_id == initiative_id
        ));
    }

    #[tokio::test]
    async fn sequence_rejects_a_revision_owned_by_a_sibling_initiative() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-reject-sibling-initiative-revision";
        let (initiative_id, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let sibling = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-sibling-initiative".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    project_id: queue.projects[0].entity_id.clone(),
                    code: "I02".into(),
                    ordinal: 2,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: sibling.workspace_sequence,
                    owner_kind: RevisionOwnerKind::Initiative,
                    owner_id: sibling.event.subject_id,
                    revision: "R01".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    sequence_id,
                    spec_revision_id: revision.event.subject_id.clone(),
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect_err("revision from sibling initiative");

        assert!(matches!(
            error,
            StoreError::SpecRevisionNotFound {
                spec_revision_id,
                owner_id,
            } if spec_revision_id == revision.event.subject_id && owner_id == initiative_id
        ));
    }

    #[tokio::test]
    async fn archived_sequence_cannot_adopt_a_spec_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-adopt-archived-sequence";
        let (initiative_id, _, sequence_id) = create_fixture(&store, workspace).await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-adopt-archived-revision".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    owner_kind: RevisionOwnerKind::Initiative,
                    owner_id: initiative_id,
                    revision: "R02".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    entity_kind: EntityKind::Sequence,
                    entity_id: sequence_id.clone(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    sequence_id: sequence_id.clone(),
                    spec_revision_id: revision.event.subject_id,
                }
                .normalize()
                .expect("adopt command"),
            )
            .await
            .expect_err("archived sequence adoption");

        assert!(matches!(
            error,
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Sequence,
                entity_id,
            } if entity_id == sequence_id
        ));
    }

    #[tokio::test]
    async fn archived_cycle_cannot_rebase_to_a_spec_revision() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-rebase-archived-cycle";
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
        let cycle_id = queue.projects[0].initiatives[0].sequences[0].cycles[0]
            .entity_id
            .clone();
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-rebase-archived-revision".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    owner_kind: RevisionOwnerKind::Initiative,
                    owner_id: initiative_id,
                    revision: "R02".into(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: revision.workspace_sequence,
                    entity_kind: EntityKind::Cycle,
                    entity_id: cycle_id.clone(),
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    cycle_id: cycle_id.clone(),
                    spec_revision_id: revision.event.subject_id,
                    reason: "Requirements changed".into(),
                }
                .normalize()
                .expect("rebase command"),
            )
            .await
            .expect_err("archived cycle rebase");

        assert!(matches!(
            error,
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Cycle,
                entity_id,
            } if entity_id == cycle_id
        ));
    }

    #[tokio::test]
    async fn archived_target_cannot_be_updated_and_diagnostic_names_its_kind_and_uuid() {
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    entity_kind: EntityKind::Task,
                    entity_id: fixture.task_id.clone(),
                    code: None,
                    ordinal: None,
                    title: Some("Updated title".into()),
                }
                .normalize()
                .expect("update command"),
            )
            .await
            .expect_err("update archived task");

        assert!(matches!(
            error,
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Task,
                entity_id,
            } if entity_id == fixture.task_id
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    entity_kind: EntityKind::Task,
                    entity_id: fixture.task_id,
                    code: None,
                    ordinal: None,
                    title: Some("Updated title".into()),
                }
                .normalize()
                .expect("update command"),
            )
            .await
            .expect_err("update under archived sequence");

        assert!(matches!(
            error,
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Sequence,
                entity_id,
            } if entity_id == fixture.sequence_id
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
                    actor_id: "agent-task".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    entity_kind: EntityKind::Task,
                    entity_id: fixture.task_id.clone(),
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
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Task,
                entity_id,
            } if entity_id == fixture.task_id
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
                    actor_id: "agent-task".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    entity_kind: EntityKind::Task,
                    entity_id: fixture.task_id,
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
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Cycle,
                entity_id,
            } if entity_id == fixture.cycle_id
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
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Sequence,
                entity_id,
            } if entity_id == fixture.sequence_id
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
    async fn claim_filter_under_archived_project_reports_the_archived_ancestor() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-claim-filter-archived-ancestor";
        let fixture = create_hierarchy_fixture(&store, workspace).await;
        let archived = set_archived(
            &store,
            workspace,
            fixture.cursor,
            EntityKind::Project,
            &fixture.project_id,
            true,
            "cmd-archive-project-before-filtered-claim",
        )
        .await
        .expect("archive project");

        let error = store
            .execute(
                &ClaimNextTaskRequest {
                    command_id: "cmd-claim-under-archived-project".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-task".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    project_id: None,
                    initiative_id: Some(fixture.initiative_id),
                    sequence_id: None,
                    cycle_id: None,
                    lease_seconds: Some(300),
                }
                .normalize()
                .expect("claim command"),
            )
            .await
            .expect_err("claim filtered beneath archived project");

        assert!(matches!(
            error,
            StoreError::ArchivedEntity {
                entity_kind: EntityKind::Project,
                entity_id,
            } if entity_id == fixture.project_id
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
                    actor_id: "agent-task".into(),
                    expected_workspace_sequence: fixture.cursor,
                    entity_kind: EntityKind::Task,
                    entity_id: fixture.task_id.clone(),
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
                    entity_kind: EntityKind::Task,
                    entity_id: fixture.task_id,
                }
                .normalize()
                .expect("review request"),
            )
            .await
            .expect("historical review commits");
        assert_eq!(review.commits.len(), 1);
        assert_eq!(
            review.commits[0].commit_sha,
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
        let project_id = queue.projects[0].entity_id.clone();
        let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
        let cycle_id = cycle.entity_id.clone();
        let task_id = cycle.tasks[0].entity_id.clone();

        let task_commit = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-task-commit".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-task".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    entity_kind: EntityKind::Task,
                    entity_id: task_id.clone(),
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
                    actor_id: "agent-cycle".into(),
                    expected_workspace_sequence: task_commit.workspace_sequence,
                    entity_kind: EntityKind::Cycle,
                    entity_id: cycle_id.clone(),
                    repository: workspace.into(),
                    commit_sha: "2222222222222222222222222222222222222222".into(),
                }
                .normalize()
                .expect("cycle commit command"),
            )
            .await
            .expect("cycle commit");

        for (entity_kind, entity_id, expected) in [
            (EntityKind::Task, task_id, 1),
            (EntityKind::Cycle, cycle_id, 2),
            (EntityKind::Sequence, sequence_id, 2),
            (EntityKind::Initiative, initiative_id, 2),
            (EntityKind::Project, project_id, 2),
        ] {
            let review = store
                .review_commits(
                    &ReviewCommitsRequest {
                        workspace_id: workspace.into(),
                        entity_kind,
                        entity_id,
                    }
                    .normalize()
                    .expect("review request"),
                )
                .await
                .expect("review commits");
            assert_eq!(review.commits.len(), expected);
        }

        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let project = &queue.projects[0];
        let initiative = &project.initiatives[0];
        let sequence = &initiative.sequences[0];
        let cycle = &sequence.cycles[0];
        assert_eq!(project.git_commits.len(), 2);
        assert_eq!(initiative.git_commits.len(), 2);
        assert_eq!(sequence.git_commits.len(), 2);
        assert_eq!(cycle.git_commits.len(), 2);
        assert_eq!(cycle.tasks[0].git_commits.len(), 1);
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
        let cycle_id = cycle.entity_id.clone();
        let task_id = cycle.tasks[0].entity_id.clone();
        let shared_sha = "1111111111111111111111111111111111111111";

        let task_commit = store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-unique-task-commit".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-task".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    entity_kind: EntityKind::Task,
                    entity_id: task_id,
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
                    actor_id: "agent-cycle".into(),
                    expected_workspace_sequence: task_commit.workspace_sequence,
                    entity_kind: EntityKind::Cycle,
                    entity_id: cycle_id.clone(),
                    repository: workspace.into(),
                    commit_sha: shared_sha.into(),
                }
                .normalize()
                .expect("cycle commit command"),
            )
            .await
            .expect_err("duplicate attribution");
        assert!(matches!(error, StoreError::InvalidTransition(_)));

        store
            .execute(
                &RecordGitCommitRequest {
                    command_id: "cmd-rebased-cycle-commit".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-cycle".into(),
                    expected_workspace_sequence: task_commit.workspace_sequence,
                    entity_kind: EntityKind::Cycle,
                    entity_id: cycle_id.clone(),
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
                "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(cycle_id),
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
    #[expect(
        clippy::too_many_lines,
        reason = "the scenario proves a complete run, handoff, and candidate lifecycle across two projects"
    )]
    async fn shared_workspace_supports_multi_project_coordination() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/shared-coordination";
        let project_a = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-a".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Project A".into(),
                    repository: "/repo-a".into(),
                }
                .normalize()
                .expect("project A command"),
            )
            .await
            .expect("project A");
        let owner_id = project_a.event.subject_id.clone();
        let project_b = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-b".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-b".into(),
                    expected_workspace_sequence: project_a.workspace_sequence,
                    code: "P02".into(),
                    ordinal: 2,
                    title: "Project B".into(),
                    repository: "/repo-b".into(),
                }
                .normalize()
                .expect("project B command"),
            )
            .await
            .expect("project B");
        let producer_id = project_b.event.subject_id.clone();

        let run = store
            .execute(
                &CreateCoordinationRunRequest {
                    command_id: "cmd-run".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: project_b.workspace_sequence,
                    owner_project_id: owner_id.clone(),
                    code: "R01".into(),
                    ordinal: 1,
                    title: "Joint optimization".into(),
                    kind: "intercrate_optimization".into(),
                    participants: vec![
                        CoordinationParticipantInput {
                            project_id: producer_id.clone(),
                            ordinal: 2,
                            role: "producer".into(),
                        },
                        CoordinationParticipantInput {
                            project_id: owner_id.clone(),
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
        let run_id = run.event.subject_id.clone();
        let active = store
            .execute(
                &SetCoordinationRunStateRequest {
                    command_id: "cmd-run-active".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-a".into(),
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
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: active.workspace_sequence,
                    run_id: run_id.clone(),
                    issuer_project_id: owner_id,
                    recipient_project_id: producer_id.clone(),
                    code: "H01".into(),
                    ordinal: 1,
                    objective: "Publish the optimized crate candidate".into(),
                }
                .normalize()
                .expect("handoff command"),
            )
            .await
            .expect("handoff");
        let handoff_id = handoff.event.subject_id.clone();
        let candidate = store
            .execute(
                &PublishCandidateRequest {
                    command_id: "cmd-candidate".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-b".into(),
                    expected_workspace_sequence: handoff.workspace_sequence,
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
                    actor_id: "agent-a".into(),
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
                    actor_id: "agent-a".into(),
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

        let projection = store
            .coordination_runs(
                &CoordinationRunsRequest {
                    workspace_id: Some(workspace.into()),
                    owner_project_id: None,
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
            projection.runs[0].handoffs[0].candidates[0].project_id,
            producer_id
        );
    }

    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "the corruption fixture checks each coordination-run projection workspace boundary"
    )]
    async fn coordination_run_projection_filters_cross_workspace_corruption_at_every_loader() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/projection-workspace";
        let foreign_workspace = "/foreign-projection-workspace";
        let owner = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-projection-owner".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Foreign projection project".into(),
                    repository: "/projection-foreign".into(),
                }
                .normalize()
                .expect("foreign command"),
            )
            .await
            .expect("foreign project");
        let owner_project_id = owner.event.subject_id;
        let foreign_project_id = foreign.event.subject_id;
        let run_id = Uuid::now_v7().to_string();
        let foreign_owner_run_id = Uuid::now_v7().to_string();
        let handoff_id = Uuid::now_v7().to_string();
        let foreign_handoff_id = Uuid::now_v7().to_string();
        let candidate_id = Uuid::now_v7().to_string();
        let foreign_candidate_id = Uuid::now_v7().to_string();
        let connection = store.database.connect().expect("connection");

        connection
            .execute(
                "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, 'R01', 1, 'Valid run', 'test', 'active', NULL, 10)",
                vec![
                    Value::Text(run_id.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(owner_project_id.clone()),
                ],
            )
            .await
            .expect("valid run projection");
        connection
            .execute(
                "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, 'R01', 1, 'Foreign-owner run', 'test', 'active', NULL, 11)",
                vec![
                    Value::Text(foreign_owner_run_id),
                    Value::Text(workspace.into()),
                    Value::Text(foreign_project_id.clone()),
                ],
            )
            .await
            .expect("cross-workspace owner corruption");
        for (project_id, ordinal, role) in [
            (&owner_project_id, 1_i64, "owner"),
            (&foreign_project_id, 2_i64, "foreign"),
        ] {
            connection
                .execute(
                    "INSERT INTO coordination_run_participants (run_id, project_id, ordinal, role) VALUES (?, ?, ?, ?)",
                    vec![
                        Value::Text(run_id.clone()),
                        Value::Text(project_id.clone()),
                        Value::Integer(ordinal),
                        Value::Text(role.into()),
                    ],
                )
                .await
                .expect("participant projection");
        }
        connection
            .execute(
                "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, 'H01', 1, 'Valid handoff', 'issued', NULL, NULL, 12)",
                vec![
                    Value::Text(handoff_id.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(run_id.clone()),
                    Value::Text(owner_project_id.clone()),
                    Value::Text(owner_project_id.clone()),
                ],
            )
            .await
            .expect("valid handoff projection");
        connection
            .execute(
                "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, 'H02', 2, 'Foreign handoff', 'issued', NULL, NULL, 13)",
                vec![
                    Value::Text(foreign_handoff_id),
                    Value::Text(foreign_workspace.into()),
                    Value::Text(run_id.clone()),
                    Value::Text(foreign_project_id.clone()),
                    Value::Text(foreign_project_id.clone()),
                ],
            )
            .await
            .expect("cross-workspace handoff corruption");
        connection
            .execute(
                "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, '/projection-owner', ?, 'valid-report', ?, 14)",
                vec![
                    Value::Text(candidate_id.clone()),
                    Value::Text(workspace.into()),
                    Value::Text(handoff_id.clone()),
                    Value::Text(owner_project_id.clone()),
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
                    Value::Text(foreign_candidate_id),
                    Value::Text(foreign_workspace.into()),
                    Value::Text(handoff_id.clone()),
                    Value::Text(foreign_project_id),
                    Value::Text("b".repeat(40)),
                    Value::Text(digest("b")),
                ],
            )
            .await
            .expect("cross-workspace candidate corruption");

        let scoped = store
            .coordination_runs(
                &CoordinationRunsRequest {
                    workspace_id: Some(workspace.into()),
                    owner_project_id: None,
                    include_terminal: Some(true),
                }
                .normalize()
                .expect("scoped runs request"),
            )
            .await
            .expect("scoped runs");
        assert_eq!(scoped.runs.len(), 1);
        assert_eq!(scoped.runs[0].run_id, run_id);
        assert_eq!(scoped.runs[0].participants.len(), 1);
        assert_eq!(scoped.runs[0].participants[0].project_id, owner_project_id);
        assert_eq!(scoped.runs[0].handoffs.len(), 1);
        assert_eq!(scoped.runs[0].handoffs[0].handoff_id, handoff_id);
        assert_eq!(scoped.runs[0].handoffs[0].candidates.len(), 1);
        assert_eq!(
            scoped.runs[0].handoffs[0].candidates[0].candidate_id,
            candidate_id
        );

        let all_workspaces = store.coordination_runs_all().await.expect("all runs");
        assert_eq!(all_workspaces.len(), 1);
        assert_eq!(all_workspaces[0], scoped.runs[0]);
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
                    actor_id: "owner".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Owner".into(),
                    repository: "/owner-repository".into(),
                }
                .normalize()
                .expect("owner project command"),
            )
            .await
            .expect("owner project");
        let foreign = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-foreign-project".into(),
                    workspace_id: "/foreign-workspace".into(),
                    actor_id: "foreign".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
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
                    actor_id: "owner".into(),
                    expected_workspace_sequence: owner.workspace_sequence,
                    owner_project_id: owner.event.subject_id.clone(),
                    code: "R01".into(),
                    ordinal: 1,
                    title: "Invalid cross-workspace run".into(),
                    kind: "intercrate".into(),
                    participants: vec![
                        CoordinationParticipantInput {
                            project_id: owner.event.subject_id,
                            ordinal: 1,
                            role: "owner".into(),
                        },
                        CoordinationParticipantInput {
                            project_id: foreign.event.subject_id.clone(),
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
            StoreError::NotFound {
                entity_kind: EntityKind::Project,
                entity_id,
            } if entity_id == foreign.event.subject_id
        ));
        assert!(
            store
                .coordination_runs(
                    &CoordinationRunsRequest {
                        workspace_id: Some(owner_workspace.into()),
                        owner_project_id: None,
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
                        actor_id: "coordinator".into(),
                        expected_workspace_sequence: 0,
                        code: "P01".into(),
                        ordinal: 1,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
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
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: project.workspace_sequence,
                    code: "P02".into(),
                    ordinal: 2,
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
    async fn projection_rebuild_replays_v3_events() {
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
        let task_id = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue")
            .projects[0]
            .initiatives[0]
            .sequences[0]
            .cycles[0]
            .tasks[0]
            .entity_id
            .clone();
        let claim = claim_task(&store, workspace, "displaced", "cmd-replay-claim").await;
        let recovery = store
            .execute(&recover_task_command(
                workspace,
                &task_id,
                "replacement",
                "displaced",
                "cmd-replay-recover",
                claim.workspace_sequence,
            ))
            .await
            .expect("recover task");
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
        assert_eq!(task.status, TaskStatus::Claimed);
        assert_eq!(task.claimed_by.as_deref(), Some("replacement"));
        assert_eq!(task.lease_until_ms, queue.current[0].lease_until_ms);
        assert_eq!(task.blocked_reason, None);
        assert_eq!(queue.as_of_sequence, recovery.workspace_sequence);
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
                            actor_id: format!("agent-{index}"),
                            expected_workspace_sequence: 0,
                            code: "P01".into(),
                            ordinal: 1,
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
    async fn claim_next_is_atomic_and_respects_dependencies() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-claim";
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
        let claim = store
            .execute(
                &ClaimNextTaskRequest {
                    command_id: "cmd-claim".into(),
                    workspace_id: workspace.into(),
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: queue.as_of_sequence,
                    project_id: None,
                    initiative_id: None,
                    sequence_id: None,
                    cycle_id: None,
                    lease_seconds: Some(300),
                }
                .normalize()
                .expect("claim command"),
            )
            .await
            .expect("claim");

        let after = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        assert_eq!(claim.event.subject_id, after.current[0].task_id);
        assert!(after.ready.is_empty());
    }

    #[tokio::test]
    async fn ordinary_claim_does_not_replace_an_expired_claim_owner() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-expired-claim";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "original-owner", "cmd-original-claim").await;
        let connection = store.database.connect().expect("connection");
        connection
            .execute(
                "UPDATE coordination_tasks SET lease_until_ms = 1 WHERE entity_id = ?",
                vec![Value::Text(task_id.clone())],
            )
            .await
            .expect("expire claim for clock-boundary test");

        let error = store
            .execute(
                &ClaimNextTaskRequest {
                    command_id: "cmd-ordinary-reclaim".into(),
                    workspace_id: workspace.into(),
                    actor_id: "new-owner".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    project_id: None,
                    initiative_id: None,
                    sequence_id: None,
                    cycle_id: None,
                    lease_seconds: Some(300),
                }
                .normalize()
                .expect("claim command"),
            )
            .await
            .expect_err("expired claim is not ordinary ready work");
        assert!(matches!(error, StoreError::NoReadyTask));

        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let task = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];
        assert_eq!(task.status, TaskStatus::Claimed);
        assert_eq!(task.claimed_by.as_deref(), Some("original-owner"));
        assert_eq!(task.lease_until_ms, Some(1));
        assert!(queue.ready.is_empty());
        assert_eq!(queue.current[0].task_id, task_id);
    }

    #[tokio::test]
    async fn claimed_task_can_be_recovered_before_lease_expiry() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-recover-claimed";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "displaced", "cmd-displaced-claim").await;
        let command = recover_task_command(
            workspace,
            &task_id,
            "replacement",
            "displaced",
            "cmd-recover-claimed",
            claim.workspace_sequence,
        );

        let recovered = store.execute(&command).await.expect("recover claimed task");
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let task = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];

        assert_eq!(recovered.event.kind, EventKind::TaskRecovered);
        assert!(matches!(
            recovered.event.payload,
            EventPayload::TaskRecovered {
                previous: TaskStatus::Claimed,
                ref displaced_actor_id,
                ref reason,
                ..
            } if displaced_actor_id == "displaced"
                && reason == "The previous assignment was abandoned after coordinator verification"
        ));
        assert_eq!(task.status, TaskStatus::Claimed);
        assert_eq!(task.claimed_by.as_deref(), Some("replacement"));
        assert!(task.lease_until_ms.is_some());
        assert_eq!(task.blocked_reason, None);
    }

    #[tokio::test]
    async fn blocked_task_recovery_clears_the_blocker_and_sets_a_fresh_lease() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-recover-blocked";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "displaced", "cmd-displaced-claim").await;
        let blocked = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-block-abandoned".into(),
                    workspace_id: workspace.into(),
                    actor_id: "displaced".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    task_id: task_id.clone(),
                    transition: TaskTransition::Block,
                    note: Some("Assignment stopped".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect("block task");

        let recovered = store
            .execute(&recover_task_command(
                workspace,
                &task_id,
                "replacement",
                "displaced",
                "cmd-recover-blocked",
                blocked.workspace_sequence,
            ))
            .await
            .expect("recover blocked task");
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let task = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];

        assert!(matches!(
            recovered.event.payload,
            EventPayload::TaskRecovered {
                previous: TaskStatus::Blocked,
                ..
            }
        ));
        assert_eq!(task.status, TaskStatus::Claimed);
        assert_eq!(task.claimed_by.as_deref(), Some("replacement"));
        assert!(task.lease_until_ms.is_some());
        assert_eq!(task.blocked_reason, None);
    }

    #[tokio::test]
    async fn recovery_rejects_wrong_displaced_actor_and_same_actor() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-recover-actors";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "displaced", "cmd-displaced-claim").await;

        let wrong = store
            .execute(&recover_task_command(
                workspace,
                &task_id,
                "replacement",
                "not-the-owner",
                "cmd-recover-wrong-owner",
                claim.workspace_sequence,
            ))
            .await
            .expect_err("wrong displaced actor");
        assert!(matches!(wrong, StoreError::InvalidTransition(_)));

        let same = store
            .execute(&recover_task_command(
                workspace,
                &task_id,
                "displaced",
                "displaced",
                "cmd-recover-same-actor",
                claim.workspace_sequence,
            ))
            .await
            .expect_err("same actor recovery");
        assert!(matches!(same, StoreError::InvalidTransition(_)));
    }

    #[tokio::test]
    async fn recovery_rejects_a_task_with_an_archived_parent() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-recover-archived";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "displaced", "cmd-displaced-claim").await;
        let queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("queue");
        let cycle_id = queue.projects[0].initiatives[0].sequences[0].cycles[0]
            .entity_id
            .clone();
        let archived = store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: "cmd-archive-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    entity_kind: EntityKind::Cycle,
                    entity_id: cycle_id.clone(),
                    archived: true,
                    reason: "Cycle paused".into(),
                }
                .normalize()
                .expect("archive command"),
            )
            .await
            .expect("archive cycle");

        let error = store
            .execute(&recover_task_command(
                workspace,
                &task_id,
                "replacement",
                "displaced",
                "cmd-recover-archived",
                archived.workspace_sequence,
            ))
            .await
            .expect_err("archived parent recovery");
        assert_eq!(error.to_string(), format!("cycle '{cycle_id}' is archived"));
    }

    #[tokio::test]
    async fn archived_project_diagnostic_names_the_project_not_the_workspace() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-archived-project-diagnostic";
        let project = store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project-for-archive".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: 0,
                    code: "P01".into(),
                    ordinal: 1,
                    title: "Project".into(),
                    repository: workspace.into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project");
        let project_id = project.event.subject_id;
        let archived = store
            .execute(
                &SetEntityArchivedRequest {
                    command_id: "cmd-archive-project".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: project.workspace_sequence,
                    entity_kind: EntityKind::Project,
                    entity_id: project_id.clone(),
                    archived: true,
                    reason: "Project paused".into(),
                }
                .normalize()
                .expect("archive command"),
            )
            .await
            .expect("archive project");
        let error = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-initiative-under-archive".into(),
                    workspace_id: workspace.into(),
                    actor_id: "coordinator".into(),
                    expected_workspace_sequence: archived.workspace_sequence,
                    project_id: project_id.clone(),
                    code: "I01".into(),
                    ordinal: 1,
                    title: "Initiative".into(),
                }
                .normalize()
                .expect("initiative command"),
            )
            .await
            .expect_err("archived project");

        assert_eq!(
            error.to_string(),
            format!("project '{project_id}' is archived")
        );
    }

    #[tokio::test]
    async fn recovery_rejects_pending_and_completed_tasks() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let pending_workspace = "/repo-recover-pending";
        let pending_task = create_task_fixture(&store, pending_workspace).await;
        let pending_cursor = store
            .work_queue_for_workspace(pending_workspace)
            .await
            .expect("pending queue")
            .as_of_sequence;
        let pending = store
            .execute(&recover_task_command(
                pending_workspace,
                &pending_task,
                "replacement",
                "displaced",
                "cmd-recover-pending",
                pending_cursor,
            ))
            .await
            .expect_err("pending recovery");
        assert!(matches!(pending, StoreError::InvalidTransition(_)));

        let completed_store = TelemetryStore::open_memory()
            .await
            .expect("completed store");
        let completed_workspace = "/repo-recover-completed";
        let completed_task = create_task_fixture(&completed_store, completed_workspace).await;
        let claim = claim_task(
            &completed_store,
            completed_workspace,
            "displaced",
            "cmd-completed-claim",
        )
        .await;
        let completed = completed_store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-complete".into(),
                    workspace_id: completed_workspace.into(),
                    actor_id: "displaced".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    task_id: completed_task.clone(),
                    transition: TaskTransition::Complete,
                    note: None,
                }
                .normalize()
                .expect("complete command"),
            )
            .await
            .expect("complete task");
        let completed_error = completed_store
            .execute(&recover_task_command(
                completed_workspace,
                &completed_task,
                "replacement",
                "displaced",
                "cmd-recover-completed",
                completed.workspace_sequence,
            ))
            .await
            .expect_err("completed recovery");
        assert!(matches!(completed_error, StoreError::InvalidTransition(_)));
    }

    #[tokio::test]
    async fn recovery_obeys_cursor_and_command_idempotency() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-recover-command";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "displaced", "cmd-displaced-claim").await;
        let stale = recover_task_command(
            workspace,
            &task_id,
            "replacement",
            "displaced",
            "cmd-recover-stale",
            claim.workspace_sequence - 1,
        );
        assert!(matches!(
            store.execute(&stale).await.expect_err("stale recovery"),
            StoreError::StaleWorkspace { .. }
        ));

        let command = recover_task_command(
            workspace,
            &task_id,
            "replacement",
            "displaced",
            "cmd-recover-idempotent",
            claim.workspace_sequence,
        );
        let first = store.execute(&command).await.expect("first recovery");
        let replay = store.execute(&command).await.expect("replayed recovery");

        assert_eq!(first.event, replay.event);
        assert_eq!(first.workspace_sequence, replay.workspace_sequence);
        assert_eq!(first, replay);

        let conflicting = RecoverTaskRequest {
            command_id: "cmd-recover-idempotent".into(),
            workspace_id: workspace.into(),
            actor_id: "another-replacement".into(),
            expected_workspace_sequence: first.workspace_sequence,
            task_id,
            expected_displaced_actor_id: "displaced".into(),
            lease_seconds: Some(600),
            reason: "Different command content".into(),
        }
        .normalize()
        .expect("conflicting command");
        assert!(matches!(
            store
                .execute(&conflicting)
                .await
                .expect_err("idempotency conflict"),
            StoreError::IdempotencyConflict { .. }
        ));
    }

    #[tokio::test]
    async fn pending_task_cannot_be_blocked_without_an_active_claim() {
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
                    actor_id: "agent-a".into(),
                    expected_workspace_sequence: cursor,
                    task_id,
                    transition: TaskTransition::Block,
                    note: Some("Waiting for evidence".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect_err("pending task block");

        assert!(matches!(error, StoreError::InvalidTransition(_)));
    }

    #[tokio::test]
    async fn wrong_actor_cannot_block_or_ready_task() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-wrong-actor";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "owner", "cmd-owner-claim").await;

        let block_error = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-intruder-block".into(),
                    workspace_id: workspace.into(),
                    actor_id: "intruder".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    task_id: task_id.clone(),
                    transition: TaskTransition::Block,
                    note: Some("Cannot proceed".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect_err("wrong actor block");
        assert!(matches!(block_error, StoreError::InvalidTransition(_)));

        let blocked = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-owner-block".into(),
                    workspace_id: workspace.into(),
                    actor_id: "owner".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    task_id: task_id.clone(),
                    transition: TaskTransition::Block,
                    note: Some("Cannot proceed".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect("owner block");
        let ready_error = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-intruder-ready".into(),
                    workspace_id: workspace.into(),
                    actor_id: "intruder".into(),
                    expected_workspace_sequence: blocked.workspace_sequence,
                    task_id,
                    transition: TaskTransition::Ready,
                    note: None,
                }
                .normalize()
                .expect("ready command"),
            )
            .await
            .expect_err("wrong actor ready");
        assert!(matches!(ready_error, StoreError::InvalidTransition(_)));
    }

    #[tokio::test]
    async fn claim_owner_can_ready_blocked_task_and_claim_data_is_cleared() {
        let store = TelemetryStore::open_memory().await.expect("store");
        let workspace = "/repo-owner-ready";
        let task_id = create_task_fixture(&store, workspace).await;
        let claim = claim_task(&store, workspace, "owner", "cmd-owner-claim").await;
        let blocked = store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-owner-block".into(),
                    workspace_id: workspace.into(),
                    actor_id: "owner".into(),
                    expected_workspace_sequence: claim.workspace_sequence,
                    task_id: task_id.clone(),
                    transition: TaskTransition::Block,
                    note: Some("Waiting for evidence".into()),
                }
                .normalize()
                .expect("block command"),
            )
            .await
            .expect("owner block");
        let blocked_queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("blocked queue");
        let blocked_task =
            &blocked_queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];
        assert_eq!(blocked_task.status, TaskStatus::Blocked);
        assert_eq!(blocked_task.claimed_by.as_deref(), Some("owner"));
        assert_eq!(blocked_task.lease_until_ms, None);
        assert_eq!(
            blocked_task.blocked_reason.as_deref(),
            Some("Waiting for evidence")
        );

        store
            .execute(
                &SetTaskStateRequest {
                    command_id: "cmd-owner-ready".into(),
                    workspace_id: workspace.into(),
                    actor_id: "owner".into(),
                    expected_workspace_sequence: blocked.workspace_sequence,
                    task_id,
                    transition: TaskTransition::Ready,
                    note: None,
                }
                .normalize()
                .expect("ready command"),
            )
            .await
            .expect("owner ready");
        let ready_queue = store
            .work_queue_for_workspace(workspace)
            .await
            .expect("ready queue");
        let ready_task = &ready_queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks[0];
        assert_eq!(ready_task.status, TaskStatus::Pending);
        assert_eq!(ready_task.claimed_by, None);
        assert_eq!(ready_task.lease_until_ms, None);
        assert_eq!(ready_task.blocked_reason, None);
    }
}
