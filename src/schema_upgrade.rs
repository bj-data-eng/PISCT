use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use turso::{Connection, Database, Value, transaction::TransactionBehavior};

use crate::{
    model::{EventPayload, TaskStatus},
    store::{StoreError, apply_projection, audit_dependency_projection},
};

const SCHEMA_EIGHT_TASK_TABLE: &str = r"
CREATE TABLE coordination_tasks (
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
);";

const CLEAR_PROJECTION: &str = "
DELETE FROM coordination_candidates;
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
UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1;
DROP TABLE coordination_tasks;";

#[derive(Debug)]
struct UpgradedEvent {
    sequence: i64,
    workspace_id: String,
    actor_workspace_id: String,
    kind: String,
    payload_json: String,
    command_json: String,
    payload: EventPayload,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct UpgradeCommandHeader {
    command_id: String,
    workspace_id: String,
    actor_workspace_id: String,
    expected_workspace_sequence: i64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
enum SchemaSevenTaskCommand {
    CheckInNextTask {
        header: UpgradeCommandHeader,
        scope: Option<String>,
    },
    CheckOutTask {
        header: UpgradeCommandHeader,
        task_path: String,
        note: Option<String>,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
enum SchemaEightTaskCommand {
    CheckOutNextTask {
        header: UpgradeCommandHeader,
        scope: Option<String>,
    },
    CheckInTask {
        header: UpgradeCommandHeader,
        task_path: String,
        note: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SchemaSevenTaskStatus {
    Pending,
    CheckedIn,
    Blocked,
    Completed,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SchemaSevenPayload {
    TaskCheckedIn {
        task_id: String,
    },
    TaskCheckedOut {
        task_id: String,
        previous: SchemaSevenTaskStatus,
        checked_in_by_workspace_id: String,
        note: Option<String>,
    },
    TaskStateChanged {
        task_id: String,
        previous: SchemaSevenTaskStatus,
        current: SchemaSevenTaskStatus,
        note: Option<String>,
    },
    #[serde(other)]
    Other,
}

pub(crate) async fn upgrade_schema_seven_to_eight(database: &Database) -> Result<(), StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(StoreError::Backend)?;
    match schema_version_on(&transaction).await?.as_str() {
        "7" => {}
        "8" | "9" => return transaction.commit().await.map_err(StoreError::Backend),
        found => {
            return Err(StoreError::UnsupportedSchema {
                found: found.to_owned(),
                expected: "8",
            });
        }
    }
    let events = load_upgraded_events(&transaction).await?;
    write_upgraded_events(&transaction, &events).await?;
    rebuild_schema_eight_projection(&transaction, &events).await?;
    transaction
        .execute(
            "UPDATE telemetry_meta SET value = '8' WHERE key = 'schema_version'",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    transaction.commit().await.map_err(StoreError::Backend)
}

pub(crate) async fn upgrade_schema_eight_to_nine(database: &Database) -> Result<(), StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(StoreError::Backend)?;
    match schema_version_on(&transaction).await?.as_str() {
        "8" => {}
        "9" => return transaction.commit().await.map_err(StoreError::Backend),
        found => {
            return Err(StoreError::UnsupportedSchema {
                found: found.to_owned(),
                expected: "9",
            });
        }
    }
    transaction
        .execute_batch(
            "ALTER TABLE coordination_cycles
                 ADD COLUMN closed INTEGER NOT NULL DEFAULT 0 CHECK (closed IN (0, 1));
             ALTER TABLE coordination_cycles ADD COLUMN close_sequence INTEGER;
             ALTER TABLE coordination_cycles ADD COLUMN close_review_sequence INTEGER;
             ALTER TABLE coordination_cycles ADD COLUMN published_commit_sha TEXT;
             ALTER TABLE coordination_cycles ADD COLUMN publication_attestation_uri TEXT;
             ALTER TABLE coordination_cycles ADD COLUMN publication_attestation_digest TEXT;
             CREATE TABLE coordination_cycle_reviews (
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
             UPDATE telemetry_meta SET value = '9' WHERE key = 'schema_version';",
        )
        .await
        .map_err(StoreError::Backend)?;
    transaction.commit().await.map_err(StoreError::Backend)
}

async fn schema_version_on(connection: &Connection) -> Result<String, StoreError> {
    let mut rows = connection
        .query(
            "SELECT value FROM telemetry_meta WHERE key = 'schema_version' LIMIT 1",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next().await.map_err(StoreError::Backend)?.map_or_else(
        || Ok("<missing>".to_owned()),
        |row| row.get::<String>(0).map_err(StoreError::Backend),
    )
}

async fn load_upgraded_events(connection: &Connection) -> Result<Vec<UpgradedEvent>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT sequence, workspace_id, actor_workspace_id, kind, payload_json, command_json
             FROM coordination_events ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let sequence = row.get::<i64>(0).map_err(StoreError::Backend)?;
        let workspace_id = row.get::<String>(1).map_err(StoreError::Backend)?;
        let actor_workspace_id = row.get::<String>(2).map_err(StoreError::Backend)?;
        let stored_kind = row.get::<String>(3).map_err(StoreError::Backend)?;
        let payload_json = row.get::<String>(4).map_err(StoreError::Backend)?;
        let command_json = row.get::<String>(5).map_err(StoreError::Backend)?;
        events.push(transform_event(
            sequence,
            workspace_id,
            actor_workspace_id,
            &stored_kind,
            &payload_json,
            &command_json,
        )?);
    }
    Ok(events)
}

fn transform_event(
    sequence: i64,
    workspace_id: String,
    actor_workspace_id: String,
    stored_kind: &str,
    payload_json: &str,
    command_json: &str,
) -> Result<UpgradedEvent, StoreError> {
    let command_json = transform_command(sequence, command_json)?;
    let (kind, payload_json, payload) = transform_payload(sequence, stored_kind, payload_json)?;
    Ok(UpgradedEvent {
        sequence,
        workspace_id,
        actor_workspace_id,
        kind,
        payload_json,
        command_json,
        payload,
    })
}

fn transform_command(sequence: i64, input: &str) -> Result<String, StoreError> {
    let value: JsonValue = decode_json(sequence, "command receipt", input)?;
    let command = value
        .get("command")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| corrupt(sequence, "command receipt lacks a string command tag"))?;
    match command {
        "check_in_next_task" | "check_out_task" => {
            let legacy: SchemaSevenTaskCommand =
                decode_json(sequence, "task command receipt", input)?;
            let canonical = match legacy {
                SchemaSevenTaskCommand::CheckInNextTask { header, scope } => {
                    SchemaEightTaskCommand::CheckOutNextTask { header, scope }
                }
                SchemaSevenTaskCommand::CheckOutTask {
                    header,
                    task_path,
                    note,
                } => SchemaEightTaskCommand::CheckInTask {
                    header,
                    task_path,
                    note,
                },
            };
            serde_json::to_string(&canonical).map_err(StoreError::Serialize)
        }
        _ => Ok(input.to_owned()),
    }
}

fn transform_payload(
    sequence: i64,
    stored_kind: &str,
    input: &str,
) -> Result<(String, String, EventPayload), StoreError> {
    let legacy: SchemaSevenPayload = decode_json(sequence, "event payload", input)?;
    if matches!(legacy, SchemaSevenPayload::Other) {
        let payload: EventPayload = decode_json(sequence, "event payload", input)?;
        require_kind(sequence, stored_kind, payload.kind().as_str())?;
        return Ok((stored_kind.to_owned(), input.to_owned(), payload));
    }
    let mut value: JsonValue = decode_json(sequence, "event payload", input)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| corrupt(sequence, "event payload is not an object"))?;
    match legacy {
        SchemaSevenPayload::TaskCheckedIn { task_id } => {
            require_text(&task_id, sequence, "task_checked_in task_id")?;
            require_kind(sequence, stored_kind, "task_checked_in")?;
            set_string(object, "type", "task_checked_out");
        }
        SchemaSevenPayload::TaskCheckedOut {
            task_id,
            previous,
            checked_in_by_workspace_id,
            note,
        } => {
            validate_release(
                sequence,
                previous,
                &task_id,
                &checked_in_by_workspace_id,
                note,
            )?;
            require_kind(sequence, stored_kind, "task_checked_out")?;
            set_string(object, "type", "task_checked_in");
            rename_checkout_domain(sequence, object)?;
            canonicalize_status(object, "previous", previous);
        }
        SchemaSevenPayload::TaskStateChanged {
            task_id,
            previous,
            current,
            note,
        } => {
            validate_state_change(sequence, previous, current, &task_id, note)?;
            require_kind(sequence, stored_kind, schema_seven_state_kind(current))?;
            canonicalize_status(object, "previous", previous);
            canonicalize_status(object, "current", current);
        }
        SchemaSevenPayload::Other => unreachable!("handled before task payload transformation"),
    }
    let payload_json = serde_json::to_string(&value).map_err(StoreError::Serialize)?;
    let payload: EventPayload = decode_json(sequence, "canonical event payload", &payload_json)?;
    let kind = payload.kind().as_str();
    if kind == canonical_task_kind(&payload) {
        Ok((kind.to_owned(), payload_json, payload))
    } else {
        Err(corrupt(sequence, "canonical event kind is inconsistent"))
    }
}

fn validate_release(
    sequence: i64,
    previous: SchemaSevenTaskStatus,
    task_id: &str,
    checkout_domain: &str,
    _note: Option<String>,
) -> Result<(), StoreError> {
    require_text(task_id, sequence, "task_checked_out task_id")?;
    require_text(
        checkout_domain,
        sequence,
        "task_checked_out checkout workspace",
    )?;
    if matches!(
        previous,
        SchemaSevenTaskStatus::CheckedIn | SchemaSevenTaskStatus::Blocked
    ) {
        Ok(())
    } else {
        Err(corrupt(
            sequence,
            "task_checked_out has an impossible previous status",
        ))
    }
}

fn validate_state_change(
    sequence: i64,
    previous: SchemaSevenTaskStatus,
    current: SchemaSevenTaskStatus,
    task_id: &str,
    _note: Option<String>,
) -> Result<(), StoreError> {
    require_text(task_id, sequence, "task_state_changed task_id")?;
    if previous == SchemaSevenTaskStatus::CheckedIn
        && matches!(
            current,
            SchemaSevenTaskStatus::Blocked | SchemaSevenTaskStatus::Completed
        )
    {
        Ok(())
    } else {
        Err(corrupt(
            sequence,
            "task_state_changed contains an impossible transition",
        ))
    }
}

fn schema_seven_state_kind(status: SchemaSevenTaskStatus) -> &'static str {
    match status {
        SchemaSevenTaskStatus::Pending => "task_checked_out",
        SchemaSevenTaskStatus::CheckedIn => "task_checked_in",
        SchemaSevenTaskStatus::Blocked => "task_blocked",
        SchemaSevenTaskStatus::Completed => "task_completed",
    }
}

fn canonical_task_kind(payload: &EventPayload) -> &'static str {
    match payload {
        EventPayload::TaskCheckedOut { .. } => "task_checked_out",
        EventPayload::TaskCheckedIn { .. } => "task_checked_in",
        EventPayload::TaskStateChanged { current, .. } => match current {
            TaskStatus::Pending => "task_checked_in",
            TaskStatus::CheckedOut => "task_checked_out",
            TaskStatus::Blocked => "task_blocked",
            TaskStatus::Completed => "task_completed",
        },
        _ => unreachable!("only task lifecycle payloads are transformed"),
    }
}

fn canonicalize_status(
    object: &mut Map<String, JsonValue>,
    field: &str,
    status: SchemaSevenTaskStatus,
) {
    if status == SchemaSevenTaskStatus::CheckedIn {
        set_string(object, field, "checked_out");
    }
}

fn rename_checkout_domain(
    sequence: i64,
    object: &mut Map<String, JsonValue>,
) -> Result<(), StoreError> {
    if object.contains_key("checked_out_by_workspace_id") {
        return Err(corrupt(
            sequence,
            "schema 7 release payload already has a schema 8 checkout field",
        ));
    }
    let value = object.remove("checked_in_by_workspace_id").ok_or_else(|| {
        corrupt(
            sequence,
            "schema 7 release payload lacks its checkout field",
        )
    })?;
    object.insert("checked_out_by_workspace_id".into(), value);
    Ok(())
}

fn set_string(object: &mut Map<String, JsonValue>, field: &str, value: &str) {
    object.insert(field.to_owned(), JsonValue::String(value.to_owned()));
}

fn require_kind(sequence: i64, actual: &str, expected: &str) -> Result<(), StoreError> {
    if actual == expected {
        Ok(())
    } else {
        Err(corrupt(
            sequence,
            format!("stored kind '{actual}' does not match schema 7 payload kind '{expected}'"),
        ))
    }
}

fn require_text(value: &str, sequence: i64, field: &str) -> Result<(), StoreError> {
    if value.is_empty() {
        Err(corrupt(sequence, format!("{field} is empty")))
    } else {
        Ok(())
    }
}

fn decode_json<T: for<'de> Deserialize<'de>>(
    sequence: i64,
    label: &str,
    input: &str,
) -> Result<T, StoreError> {
    serde_json::from_str(input)
        .map_err(|error| corrupt(sequence, format!("{label} is malformed: {error}")))
}

fn corrupt(sequence: i64, reason: impl Into<String>) -> StoreError {
    StoreError::CorruptRecord {
        sequence,
        reason: reason.into(),
    }
}

async fn write_upgraded_events(
    connection: &Connection,
    events: &[UpgradedEvent],
) -> Result<(), StoreError> {
    for event in events {
        connection
            .execute(
                "UPDATE coordination_events
                 SET command_json = ?, kind = ?, payload_json = ?
                 WHERE sequence = ?",
                vec![
                    Value::Text(event.command_json.clone()),
                    Value::Text(event.kind.clone()),
                    Value::Text(event.payload_json.clone()),
                    Value::Integer(event.sequence),
                ],
            )
            .await
            .map_err(StoreError::Backend)?;
    }
    Ok(())
}

async fn rebuild_schema_eight_projection(
    connection: &Connection,
    events: &[UpgradedEvent],
) -> Result<(), StoreError> {
    connection
        .execute_batch(CLEAR_PROJECTION)
        .await
        .map_err(StoreError::Backend)?;
    connection
        .execute_batch(SCHEMA_EIGHT_TASK_TABLE)
        .await
        .map_err(StoreError::Backend)?;
    for event in events {
        apply_projection(
            connection,
            &event.workspace_id,
            &event.actor_workspace_id,
            &event.payload,
            event.sequence,
        )
        .await?;
    }
    audit_dependency_projection(connection).await
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use turso::Builder;
    use uuid::Uuid;

    use super::*;
    use crate::{
        model::{
            CheckInTaskRequest, CheckOutNextTaskRequest, CreateCycleRequest,
            CreateInitiativeRequest, CreateProjectRequest, CreateSequenceRequest,
            PublishSpecRevisionRequest, SetTaskStateRequest, TaskDefinitionInput, TaskTransition,
        },
        read_output::CompactRead,
        store::TelemetryStore,
    };

    const SCHEMA_SEVEN_TASK_FIXTURE: &str = r"
DROP TABLE coordination_cycle_reviews;
ALTER TABLE coordination_cycles RENAME TO schema_nine_cycles;
CREATE TABLE coordination_cycles (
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
INSERT INTO coordination_cycles (
    entity_id, workspace_id, project_id, initiative_id, sequence_id,
    spec_revision_id, code, ordinal, title, archived, last_sequence
)
SELECT entity_id, workspace_id, project_id, initiative_id, sequence_id,
       spec_revision_id, code, ordinal, title, archived, last_sequence
FROM schema_nine_cycles;
DROP TABLE schema_nine_cycles;
DROP TRIGGER coordination_task_dependencies_same_cycle;
DROP TRIGGER coordination_task_dependencies_acyclic;
DROP TRIGGER coordination_task_dependencies_close;
ALTER TABLE coordination_tasks RENAME TO schema_eight_tasks;
CREATE TABLE coordination_tasks (
    entity_id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    initiative_id TEXT NOT NULL,
    sequence_id TEXT NOT NULL,
    cycle_id TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'checked_in', 'blocked', 'completed')),
    checked_in_by_workspace_id TEXT,
    blocked_reason TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    last_sequence INTEGER NOT NULL,
    UNIQUE (cycle_id, code),
    CHECK (
        (status = 'pending' AND checked_in_by_workspace_id IS NULL AND blocked_reason IS NULL)
        OR (status = 'checked_in' AND checked_in_by_workspace_id IS NOT NULL AND blocked_reason IS NULL)
        OR (status = 'blocked' AND checked_in_by_workspace_id IS NOT NULL AND blocked_reason IS NOT NULL)
        OR (status = 'completed' AND checked_in_by_workspace_id IS NULL AND blocked_reason IS NULL)
    )
);
INSERT INTO coordination_tasks
SELECT entity_id, workspace_id, project_id, initiative_id, sequence_id, cycle_id, code, ordinal,
       title, CASE status WHEN 'checked_out' THEN 'checked_in' ELSE status END,
       checked_out_by_workspace_id, blocked_reason, archived, last_sequence
FROM schema_eight_tasks;
DROP TABLE schema_eight_tasks;
CREATE TRIGGER coordination_task_dependencies_same_cycle
BEFORE INSERT ON coordination_task_dependencies
WHEN NOT EXISTS (
    SELECT 1 FROM coordination_tasks task
    JOIN coordination_tasks dependency ON dependency.entity_id = NEW.depends_on_task_id
    WHERE task.entity_id = NEW.task_id
      AND task.workspace_id = dependency.workspace_id
      AND task.cycle_id = dependency.cycle_id
)
BEGIN
    SELECT RAISE(ABORT, 'task dependencies must reference an existing task in the same workspace and cycle');
END;
CREATE TRIGGER coordination_task_dependencies_acyclic
BEFORE INSERT ON coordination_task_dependencies
WHEN NEW.task_id = NEW.depends_on_task_id
  OR EXISTS (
      SELECT 1 FROM coordination_task_dependency_closure
      WHERE task_id = NEW.depends_on_task_id AND depends_on_task_id = NEW.task_id
  )
BEGIN
    SELECT RAISE(ABORT, 'task dependencies must form an acyclic graph');
END;
CREATE TRIGGER coordination_task_dependencies_close
AFTER INSERT ON coordination_task_dependencies
BEGIN
    INSERT OR IGNORE INTO coordination_task_dependency_closure (task_id, depends_on_task_id)
    SELECT upstream.task_id, downstream.depends_on_task_id
    FROM (
        SELECT NEW.task_id AS task_id
        UNION
        SELECT task_id FROM coordination_task_dependency_closure
        WHERE depends_on_task_id = NEW.task_id
    ) upstream
    CROSS JOIN (
        SELECT NEW.depends_on_task_id AS depends_on_task_id
        UNION
        SELECT depends_on_task_id FROM coordination_task_dependency_closure
        WHERE task_id = NEW.depends_on_task_id
    ) downstream;
END;
UPDATE telemetry_meta SET value = '7' WHERE key = 'schema_version';";

    const SCHEMA_EIGHT_CYCLE_FIXTURE: &str = r"
DROP TABLE coordination_cycle_reviews;
ALTER TABLE coordination_cycles RENAME TO schema_nine_cycles;
CREATE TABLE coordination_cycles (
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
INSERT INTO coordination_cycles (
    entity_id, workspace_id, project_id, initiative_id, sequence_id,
    spec_revision_id, code, ordinal, title, archived, last_sequence
)
SELECT entity_id, workspace_id, project_id, initiative_id, sequence_id,
       spec_revision_id, code, ordinal, title, archived, last_sequence
FROM schema_nine_cycles;
DROP TABLE schema_nine_cycles;
UPDATE telemetry_meta SET value = '8' WHERE key = 'schema_version';";

    struct IsolatedDatabase {
        directory: PathBuf,
        path: PathBuf,
    }

    impl IsolatedDatabase {
        fn new() -> Self {
            let directory =
                std::env::temp_dir().join(format!("surgeist-schema-eight-{}", Uuid::now_v7()));
            std::fs::create_dir(&directory).expect("isolated database directory");
            Self {
                path: directory.join("telemetry.db"),
                directory,
            }
        }
    }

    impl Drop for IsolatedDatabase {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    #[derive(Clone)]
    struct SeedResult {
        retry: CheckOutNextTaskRequest,
        retry_event_id: String,
    }

    async fn seed_schema_eight(path: &Path) -> SeedResult {
        let store = TelemetryStore::open(path).await.expect("fresh schema nine");
        let workspace = "/schema-upgrade";
        let project = execute_project(&store, workspace).await;
        let initiative = store
            .execute(
                &CreateInitiativeRequest {
                    command_id: "cmd-initiative".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: project,
                    path: "P01/I01".into(),
                    title: "Upgrade".into(),
                }
                .normalize()
                .expect("initiative command"),
            )
            .await
            .expect("initiative");
        let cycle =
            seed_revision_sequence_cycle(&store, workspace, initiative.workspace_sequence).await;
        seed_task_transitions(&store, workspace, cycle).await
    }

    async fn execute_project(store: &TelemetryStore, workspace: &str) -> i64 {
        store
            .execute(
                &CreateProjectRequest {
                    command_id: "cmd-project".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: 0,
                    path: "P01".into(),
                    title:
                        "checked_in check_in_next_task task_checked_out checked_in_by_workspace_id"
                            .into(),
                    repository: "/schema-upgrade".into(),
                }
                .normalize()
                .expect("project command"),
            )
            .await
            .expect("project")
            .workspace_sequence
    }

    async fn seed_revision_sequence_cycle(
        store: &TelemetryStore,
        workspace: &str,
        cursor: i64,
    ) -> i64 {
        let revision = store
            .execute(
                &PublishSpecRevisionRequest {
                    command_id: "cmd-revision".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    revision_path: "P01/I01/V01".into(),
                    artifact_uri: "plans/check_in_next_task.md".into(),
                    artifact_digest: format!("sha256:{}", "a".repeat(64)),
                }
                .normalize()
                .expect("revision command"),
            )
            .await
            .expect("revision");
        let sequence = store
            .execute(
                &CreateSequenceRequest {
                    command_id: "cmd-sequence".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: revision.workspace_sequence,
                    path: "P01/I01/S01".into(),
                    spec_revision_path: "P01/I01/V01".into(),
                    title: "Sequence".into(),
                }
                .normalize()
                .expect("sequence command"),
            )
            .await
            .expect("sequence");
        store
            .execute(
                &CreateCycleRequest {
                    command_id: "cmd-cycle".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: sequence.workspace_sequence,
                    path: "P01/I01/S01/C01".into(),
                    title: "Cycle".into(),
                    tasks: task_inputs(),
                }
                .normalize()
                .expect("cycle command"),
            )
            .await
            .expect("cycle")
            .workspace_sequence
    }

    fn task_inputs() -> Vec<TaskDefinitionInput> {
        (1..=4)
            .map(|ordinal| TaskDefinitionInput {
                path: format!("P01/I01/S01/C01/T{ordinal:02}"),
                title: format!("Task {ordinal}"),
                depends_on: if ordinal == 4 {
                    vec!["P01/I01/S01/C01/T01".into()]
                } else {
                    Vec::new()
                },
            })
            .collect()
    }

    async fn seed_task_transitions(
        store: &TelemetryStore,
        workspace: &str,
        mut cursor: i64,
    ) -> SeedResult {
        let first = checkout(store, workspace, "/actor-one", "cmd-checkout-1", cursor).await;
        cursor = set_state(
            store,
            workspace,
            "P01/I01/S01/C01/T01",
            TaskTransition::Complete,
            None,
            first.workspace_sequence,
        )
        .await;
        let retry = checkout_request(workspace, "/actor-two", "cmd-checkout-2", cursor);
        let second = store
            .execute(&retry.clone().normalize().expect("second checkout"))
            .await
            .expect("second checkout");
        let third = checkout(
            store,
            workspace,
            "/actor-three",
            "cmd-checkout-3",
            second.workspace_sequence,
        )
        .await;
        cursor = set_state(
            store,
            workspace,
            "P01/I01/S01/C01/T03",
            TaskTransition::Block,
            Some("blocked checked_in text"),
            third.workspace_sequence,
        )
        .await;
        let fourth = checkout(store, workspace, "/actor-four", "cmd-checkout-4", cursor).await;
        checkin(store, workspace, fourth.workspace_sequence).await;
        SeedResult {
            retry,
            retry_event_id: second.event.event_id,
        }
    }

    fn checkout_request(
        workspace: &str,
        actor: &str,
        command_id: &str,
        cursor: i64,
    ) -> CheckOutNextTaskRequest {
        CheckOutNextTaskRequest {
            command_id: command_id.into(),
            workspace_id: workspace.into(),
            actor_workspace_id: Some(actor.into()),
            expected_workspace_sequence: cursor,
            scope: None,
        }
    }

    async fn checkout(
        store: &TelemetryStore,
        workspace: &str,
        actor: &str,
        command_id: &str,
        cursor: i64,
    ) -> crate::model::RecordResult {
        store
            .execute(
                &checkout_request(workspace, actor, command_id, cursor)
                    .normalize()
                    .expect("checkout command"),
            )
            .await
            .expect("checkout")
    }

    async fn set_state(
        store: &TelemetryStore,
        workspace: &str,
        task_path: &str,
        transition: TaskTransition,
        note: Option<&str>,
        cursor: i64,
    ) -> i64 {
        store
            .execute(
                &SetTaskStateRequest {
                    command_id: format!("cmd-state-{task_path}-{cursor}"),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    task_path: task_path.into(),
                    transition,
                    note: note.map(str::to_owned),
                }
                .normalize()
                .expect("state command"),
            )
            .await
            .expect("state transition")
            .workspace_sequence
    }

    async fn checkin(store: &TelemetryStore, workspace: &str, cursor: i64) {
        store
            .execute(
                &CheckInTaskRequest {
                    command_id: "cmd-checkin-4".into(),
                    workspace_id: workspace.into(),
                    actor_workspace_id: None,
                    expected_workspace_sequence: cursor,
                    task_path: "P01/I01/S01/C01/T04".into(),
                    note: Some("return checked_in note".into()),
                }
                .normalize()
                .expect("checkin command"),
            )
            .await
            .expect("checkin");
    }

    async fn direct_database(path: &Path) -> Database {
        Builder::new_local(path.to_str().expect("UTF-8 database path"))
            .experimental_multiprocess_wal(true)
            .build()
            .await
            .expect("direct database")
    }

    async fn downgrade_to_schema_seven(path: &Path) {
        let database = direct_database(path).await;
        let connection = database.connect().expect("direct connection");
        downgrade_events(&connection).await;
        connection
            .execute_batch(SCHEMA_SEVEN_TASK_FIXTURE)
            .await
            .expect("schema seven task fixture");
    }

    async fn downgrade_to_schema_eight(path: &Path) {
        let database = direct_database(path).await;
        let connection = database.connect().expect("direct connection");
        connection
            .execute_batch(SCHEMA_EIGHT_CYCLE_FIXTURE)
            .await
            .expect("schema eight cycle fixture");
    }

    async fn downgrade_events(connection: &Connection) {
        let mut rows = connection
            .query(
                "SELECT sequence, command_json, kind, payload_json
                 FROM coordination_events ORDER BY sequence",
                Vec::<Value>::new(),
            )
            .await
            .expect("events");
        let mut updates = Vec::new();
        while let Some(row) = rows.next().await.expect("event row") {
            updates.push((
                row.get::<i64>(0).expect("sequence"),
                downgrade_command(&row.get::<String>(1).expect("command")),
                row.get::<String>(2).expect("kind"),
                downgrade_payload(&row.get::<String>(3).expect("payload")),
            ));
        }
        drop(rows);
        for (sequence, command, kind, (legacy_kind, payload)) in updates {
            let kind = legacy_kind.unwrap_or(kind);
            connection
                .execute(
                    "UPDATE coordination_events
                     SET command_json = ?, kind = ?, payload_json = ? WHERE sequence = ?",
                    vec![
                        Value::Text(command),
                        Value::Text(kind),
                        Value::Text(payload),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .expect("downgrade event");
        }
    }

    fn downgrade_command(input: &str) -> String {
        let mut value: JsonValue = serde_json::from_str(input).expect("canonical command");
        let object = value.as_object_mut().expect("command object");
        match object.get("command").and_then(JsonValue::as_str) {
            Some("check_out_next_task") => set_string(object, "command", "check_in_next_task"),
            Some("check_in_task") => set_string(object, "command", "check_out_task"),
            _ => {}
        }
        serde_json::to_string(&value).expect("legacy command")
    }

    fn downgrade_payload(input: &str) -> (Option<String>, String) {
        let mut value: JsonValue = serde_json::from_str(input).expect("canonical payload");
        let object = value.as_object_mut().expect("payload object");
        let kind = match object.get("type").and_then(JsonValue::as_str) {
            Some("task_checked_out") => {
                set_string(object, "type", "task_checked_in");
                Some("task_checked_in".into())
            }
            Some("task_checked_in") => {
                set_string(object, "type", "task_checked_out");
                rename_fixture_field(
                    object,
                    "checked_out_by_workspace_id",
                    "checked_in_by_workspace_id",
                );
                downgrade_statuses(object);
                Some("task_checked_out".into())
            }
            Some("task_state_changed") => {
                downgrade_statuses(object);
                None
            }
            _ => None,
        };
        (kind, serde_json::to_string(&value).expect("legacy payload"))
    }

    fn downgrade_statuses(object: &mut Map<String, JsonValue>) {
        for field in ["previous", "current"] {
            if object.get(field).and_then(JsonValue::as_str) == Some("checked_out") {
                set_string(object, field, "checked_in");
            }
        }
    }

    fn rename_fixture_field(object: &mut Map<String, JsonValue>, from: &str, to: &str) {
        let value = object.remove(from).expect("fixture field");
        object.insert(to.into(), value);
    }

    async fn schema_version(path: &Path) -> String {
        let database = direct_database(path).await;
        let connection = database.connect().expect("version connection");
        let mut rows = connection
            .query(
                "SELECT value FROM telemetry_meta WHERE key = 'schema_version'",
                Vec::<Value>::new(),
            )
            .await
            .expect("version query");
        rows.next()
            .await
            .expect("version row")
            .expect("version exists")
            .get::<String>(0)
            .expect("version text")
    }

    async fn event_metadata(
        path: &Path,
    ) -> Vec<(i64, String, String, i64, String, String, String, String)> {
        let database = direct_database(path).await;
        let connection = database.connect().expect("metadata connection");
        let mut rows = connection
            .query(
                "SELECT sequence, event_id, command_id, observed_at_ms, workspace_id,
                        actor_workspace_id, subject_id, subject
                 FROM coordination_events ORDER BY sequence",
                Vec::<Value>::new(),
            )
            .await
            .expect("metadata query");
        let mut metadata = Vec::new();
        while let Some(row) = rows.next().await.expect("metadata row") {
            metadata.push((
                row.get(0).expect("sequence"),
                row.get(1).expect("event id"),
                row.get(2).expect("command id"),
                row.get(3).expect("observed time"),
                row.get(4).expect("workspace"),
                row.get(5).expect("actor workspace"),
                row.get(6).expect("subject id"),
                row.get(7).expect("subject"),
            ));
        }
        metadata
    }

    async fn event_kind_and_payload(path: &Path, kind: &str) -> (String, String) {
        let database = direct_database(path).await;
        let connection = database.connect().expect("event connection");
        let mut rows = connection
            .query(
                "SELECT kind, payload_json FROM coordination_events
                 WHERE kind = ? ORDER BY sequence LIMIT 1",
                vec![Value::Text(kind.to_owned())],
            )
            .await
            .expect("event query");
        let row = rows
            .next()
            .await
            .expect("event row query")
            .expect("event row");
        (
            row.get(0).expect("event kind"),
            row.get(1).expect("event payload"),
        )
    }

    fn noncanonical_json(value: &JsonValue) -> String {
        match value {
            JsonValue::Object(object) => {
                let fields = object
                    .iter()
                    .rev()
                    .map(|(key, value)| {
                        format!(
                            "\n  {} : {}",
                            serde_json::to_string(key).expect("JSON key"),
                            noncanonical_json(value)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ,");
                format!("{{{fields}\n}}")
            }
            JsonValue::Array(values) => {
                let items = values
                    .iter()
                    .map(noncanonical_json)
                    .collect::<Vec<_>>()
                    .join(" , ");
                format!("[ {items} ]")
            }
            scalar => serde_json::to_string(scalar).expect("JSON scalar"),
        }
    }

    async fn cycle_columns(path: &Path) -> Vec<String> {
        let database = direct_database(path).await;
        let connection = database.connect().expect("column connection");
        let mut rows = connection
            .query(
                "PRAGMA table_info(coordination_cycles)",
                Vec::<Value>::new(),
            )
            .await
            .expect("cycle columns");
        let mut columns = Vec::new();
        while let Some(row) = rows.next().await.expect("column row") {
            columns.push(row.get::<String>(1).expect("column name"));
        }
        columns
    }

    #[tokio::test]
    async fn schema_nine_upgrade_preserves_schema_eight_data_and_leaves_cycles_open() {
        let isolated = IsolatedDatabase::new();
        let seed = seed_schema_eight(&isolated.path).await;
        let before = event_metadata(&isolated.path).await;
        downgrade_to_schema_eight(&isolated.path).await;
        assert_eq!(schema_version(&isolated.path).await, "8");
        assert!(
            !cycle_columns(&isolated.path)
                .await
                .contains(&"closed".into())
        );

        let store = TelemetryStore::open(&isolated.path)
            .await
            .expect("schema eight to nine upgrade");
        assert_eq!(schema_version(&isolated.path).await, "9");
        assert_eq!(event_metadata(&isolated.path).await, before);
        let columns = cycle_columns(&isolated.path).await;
        for column in [
            "closed",
            "close_sequence",
            "close_review_sequence",
            "published_commit_sha",
            "publication_attestation_uri",
            "publication_attestation_digest",
        ] {
            assert!(columns.contains(&column.into()), "missing column {column}");
        }
        let queue = store
            .work_queue_for_workspace("/schema-upgrade")
            .await
            .expect("migrated queue");
        let cycle = &queue.projects[0].initiatives[0].sequences[0].cycles[0];
        assert!(cycle.holistic_review.is_none());
        assert!(cycle.closure.is_none());
        let retry = store
            .execute(&seed.retry.normalize().expect("retry command"))
            .await
            .expect("idempotent retry");
        assert_eq!(retry.event.event_id, seed.retry_event_id);
        drop(store);
        TelemetryStore::open(&isolated.path)
            .await
            .expect("reopen schema nine");
    }

    #[tokio::test]
    async fn schema_nine_upgrade_rolls_back_and_retries_after_failure() {
        let isolated = IsolatedDatabase::new();
        seed_schema_eight(&isolated.path).await;
        downgrade_to_schema_eight(&isolated.path).await;
        let before_events = event_metadata(&isolated.path).await;
        let database = direct_database(&isolated.path).await;
        let connection = database.connect().expect("failure fixture connection");
        connection
            .execute_batch("CREATE TABLE coordination_cycle_reviews (collision TEXT);")
            .await
            .expect("failure fixture");
        drop(connection);
        drop(database);

        assert!(TelemetryStore::open(&isolated.path).await.is_err());
        assert_eq!(schema_version(&isolated.path).await, "8");
        assert_eq!(event_metadata(&isolated.path).await, before_events);
        assert!(
            !cycle_columns(&isolated.path)
                .await
                .contains(&"closed".into())
        );

        let database = direct_database(&isolated.path).await;
        let connection = database.connect().expect("repair connection");
        connection
            .execute_batch("DROP TABLE coordination_cycle_reviews;")
            .await
            .expect("remove failure fixture");
        drop(connection);
        drop(database);
        TelemetryStore::open(&isolated.path)
            .await
            .expect("retry schema nine upgrade");
        assert_eq!(schema_version(&isolated.path).await, "9");
    }

    #[tokio::test]
    async fn schema_eight_upgrade_preserves_raw_non_task_payload_and_kind() {
        let isolated = IsolatedDatabase::new();
        seed_schema_eight(&isolated.path).await;
        downgrade_to_schema_seven(&isolated.path).await;
        let (kind, canonical_payload) =
            event_kind_and_payload(&isolated.path, "project_created").await;
        let raw_payload =
            noncanonical_json(&serde_json::from_str(&canonical_payload).expect("project payload"));
        assert_ne!(raw_payload, canonical_payload);
        let database = direct_database(&isolated.path).await;
        let connection = database.connect().expect("event update connection");
        connection
            .execute(
                "UPDATE coordination_events SET payload_json = ?
                 WHERE kind = ?",
                vec![Value::Text(raw_payload.clone()), Value::Text(kind.clone())],
            )
            .await
            .expect("noncanonical project payload");
        drop(connection);
        drop(database);

        let store = TelemetryStore::open(&isolated.path)
            .await
            .expect("schema seven upgrade");
        assert_eq!(
            event_kind_and_payload(&isolated.path, "project_created").await,
            (kind, raw_payload)
        );
        drop(store);
    }

    #[tokio::test]
    async fn schema_eight_upgrade_preserves_lifecycle_metadata_and_idempotency() {
        let isolated = IsolatedDatabase::new();
        let seed = seed_schema_eight(&isolated.path).await;
        downgrade_to_schema_seven(&isolated.path).await;
        let before = event_metadata(&isolated.path).await;

        let store = TelemetryStore::open(&isolated.path)
            .await
            .expect("schema seven upgrade");
        assert_eq!(schema_version(&isolated.path).await, "9");
        assert_eq!(event_metadata(&isolated.path).await, before);
        let queue = store
            .work_queue_for_workspace("/schema-upgrade")
            .await
            .expect("canonical queue");
        let statuses = queue.projects[0].initiatives[0].sequences[0].cycles[0]
            .tasks
            .iter()
            .map(|task| task.status)
            .collect::<Vec<_>>();
        assert_eq!(
            statuses,
            vec![
                TaskStatus::Completed,
                TaskStatus::CheckedOut,
                TaskStatus::Blocked,
                TaskStatus::Pending
            ]
        );
        let tasks = &queue.projects[0].initiatives[0].sequences[0].cycles[0].tasks;
        assert_eq!(
            tasks[1].checked_out_by_workspace_id.as_deref(),
            Some("/actor-two")
        );
        assert_eq!(
            tasks[2].checked_out_by_workspace_id.as_deref(),
            Some("/actor-three")
        );
        assert_eq!(
            tasks[2].blocked_reason.as_deref(),
            Some("blocked checked_in text")
        );
        assert!(tasks[3].dependencies_satisfied);
        assert_eq!(queue.ready[0].path, "P01/I01/S01/C01/T04");
        assert!(queue.compact_read().contains("checked_out"));
        let events = store.recent_events(100).await.expect("canonical timeline");
        assert!(
            events
                .iter()
                .any(|event| event.kind.as_str() == "task_checked_out")
        );
        assert!(
            events
                .iter()
                .any(|event| event.kind.as_str() == "task_checked_in")
        );
        assert!(events.iter().any(|event| matches!(
            event.payload,
            EventPayload::TaskCheckedIn {
                ref checked_out_by_workspace_id,
                ref note,
                ..
            } if checked_out_by_workspace_id == "/actor-four"
                && note.as_deref() == Some("return checked_in note")
        )));
        let replay = store
            .execute(&seed.retry.normalize().expect("canonical retry"))
            .await
            .expect("idempotent canonical retry");
        assert_eq!(replay.event.event_id, seed.retry_event_id);
        drop(store);
        let reopened = TelemetryStore::open(&isolated.path)
            .await
            .expect("restart-stable schema nine");
        assert_eq!(
            reopened
                .work_queue_for_workspace("/schema-upgrade")
                .await
                .expect("reopened queue")
                .current
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn schema_eight_upgrade_preserves_unrelated_authored_strings() {
        let isolated = IsolatedDatabase::new();
        seed_schema_eight(&isolated.path).await;
        downgrade_to_schema_seven(&isolated.path).await;

        let store = TelemetryStore::open(&isolated.path)
            .await
            .expect("schema seven upgrade");
        let queue = store
            .work_queue_for_workspace("/schema-upgrade")
            .await
            .expect("queue");
        assert_eq!(
            queue.projects[0].title,
            "checked_in check_in_next_task task_checked_out checked_in_by_workspace_id"
        );
        assert_eq!(
            queue.projects[0].initiatives[0].sequences[0].cycles[0]
                .spec_revision
                .artifact_uri,
            "plans/check_in_next_task.md"
        );
    }

    #[tokio::test]
    async fn schema_eight_upgrade_concurrent_open_runs_once() {
        let isolated = IsolatedDatabase::new();
        seed_schema_eight(&isolated.path).await;
        downgrade_to_schema_seven(&isolated.path).await;

        let (first, second) = tokio::join!(
            TelemetryStore::open(&isolated.path),
            TelemetryStore::open(&isolated.path)
        );
        let first = first.expect("first concurrent open");
        let second = second.expect("second concurrent open");
        assert_eq!(schema_version(&isolated.path).await, "9");
        assert_eq!(
            first
                .work_queue_for_workspace("/schema-upgrade")
                .await
                .expect("first queue"),
            second
                .work_queue_for_workspace("/schema-upgrade")
                .await
                .expect("second queue")
        );
    }

    #[tokio::test]
    async fn schema_eight_upgrade_rolls_back_malformed_receipt_and_replay_failure() {
        for corruption in ["command", "payload"] {
            let isolated = IsolatedDatabase::new();
            seed_schema_eight(&isolated.path).await;
            downgrade_to_schema_seven(&isolated.path).await;
            inject_corruption(&isolated.path, corruption).await;
            let before = schema_seven_storage(&isolated.path).await;

            assert!(TelemetryStore::open(&isolated.path).await.is_err());
            assert_eq!(schema_seven_storage(&isolated.path).await, before);
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct SchemaSevenStorage {
        version: String,
        events: Vec<String>,
        tasks: Vec<String>,
        projection_cursor: i64,
    }

    async fn schema_seven_storage(path: &Path) -> SchemaSevenStorage {
        let database = direct_database(path).await;
        let connection = database.connect().expect("storage connection");
        SchemaSevenStorage {
            version: schema_version(path).await,
            events: event_storage_rows(&connection).await,
            tasks: task_storage_rows(&connection).await,
            projection_cursor: scalar_storage_i64(
                &connection,
                "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
            )
            .await,
        }
    }

    async fn event_storage_rows(connection: &Connection) -> Vec<String> {
        let mut rows = connection
            .query(
                "SELECT sequence, event_id, command_id, command_json, observed_at_ms,
                        workspace_id, actor_workspace_id, subject_id, subject, kind, payload_json
                 FROM coordination_events ORDER BY sequence",
                Vec::<Value>::new(),
            )
            .await
            .expect("stored events");
        let mut output = Vec::new();
        while let Some(row) = rows.next().await.expect("stored event row") {
            output.push(
                serde_json::to_string(&(
                    row.get::<i64>(0).expect("sequence"),
                    row.get::<String>(1).expect("event id"),
                    row.get::<String>(2).expect("command id"),
                    row.get::<String>(3).expect("command"),
                    row.get::<i64>(4).expect("observed time"),
                    row.get::<String>(5).expect("workspace"),
                    row.get::<String>(6).expect("actor workspace"),
                    row.get::<String>(7).expect("subject id"),
                    row.get::<String>(8).expect("subject"),
                    row.get::<String>(9).expect("kind"),
                    row.get::<String>(10).expect("payload"),
                ))
                .expect("stored event JSON"),
            );
        }
        output
    }

    async fn task_storage_rows(connection: &Connection) -> Vec<String> {
        let mut rows = connection
            .query(
                "SELECT entity_id, workspace_id, project_id, initiative_id, sequence_id,
                        cycle_id, code, ordinal, title, status,
                        COALESCE(checked_in_by_workspace_id, ''),
                        COALESCE(blocked_reason, ''), archived, last_sequence
                 FROM coordination_tasks ORDER BY entity_id",
                Vec::<Value>::new(),
            )
            .await
            .expect("stored tasks");
        let mut output = Vec::new();
        while let Some(row) = rows.next().await.expect("stored task row") {
            let values = (0..14)
                .map(|index| {
                    if matches!(index, 7 | 12 | 13) {
                        row.get::<i64>(index).expect("task integer").to_string()
                    } else {
                        row.get::<String>(index).expect("task text")
                    }
                })
                .collect::<Vec<_>>();
            output.push(serde_json::to_string(&values).expect("stored task JSON"));
        }
        output
    }

    async fn scalar_storage_i64(connection: &Connection, sql: &str) -> i64 {
        let mut rows = connection
            .query(sql, Vec::<Value>::new())
            .await
            .expect("scalar query");
        rows.next()
            .await
            .expect("scalar row")
            .expect("scalar exists")
            .get::<i64>(0)
            .expect("scalar integer")
    }

    async fn inject_corruption(path: &Path, corruption: &str) {
        let database = direct_database(path).await;
        let connection = database.connect().expect("corruption connection");
        if corruption == "command" {
            connection
                .execute(
                    "UPDATE coordination_events SET command_json = '{' WHERE sequence = 1",
                    Vec::<Value>::new(),
                )
                .await
                .expect("malformed receipt");
        } else {
            connection
                .execute(
                    "UPDATE coordination_events
                     SET payload_json = json_set(payload_json, '$.task_id', 'missing-task')
                     WHERE kind = 'task_checked_in' LIMIT 1",
                    Vec::<Value>::new(),
                )
                .await
                .expect("replay corruption");
        }
    }
}
