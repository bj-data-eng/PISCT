use super::transaction_boundary::StoreSql as _;

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};
use turso::{Connection, Error as TursoError, Value};

#[cfg(test)]
use turso::Database;

use super::{domain::WorkspaceId, path::HierarchyPath};

#[derive(Debug)]
pub(super) enum GitJournalError {
    Backend(TursoError),
    Serialize(serde_json::Error),
    Corrupt { sequence: u64, reason: String },
}

impl fmt::Display for GitJournalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "coordination Git journal failed: {error}"),
            Self::Serialize(error) => {
                write!(formatter, "coordination Git journal is invalid: {error}")
            }
            Self::Corrupt { sequence, reason } => {
                write!(
                    formatter,
                    "coordination Git event {sequence} is corrupt: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for GitJournalError {}

impl From<TursoError> for GitJournalError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for GitJournalError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
enum JournalValue {
    Null,
    Integer(i64),
    Text(String),
    Blob(Vec<u8>),
}

impl From<Value> for JournalValue {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Integer(value) => Self::Integer(value),
            Value::Text(value) => Self::Text(value),
            Value::Blob(value) => Self::Blob(value),
            Value::Real(_) => unreachable!("Git projections contain no real values"),
        }
    }
}

impl From<JournalValue> for Value {
    fn from(value: JournalValue) -> Self {
        match value {
            JournalValue::Null => Self::Null,
            JournalValue::Integer(value) => Self::Integer(value),
            JournalValue::Text(value) => Self::Text(value),
            JournalValue::Blob(value) => Self::Blob(value),
        }
    }
}

impl JournalValue {
    #[cfg(test)]
    fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GitProjectionSnapshot {
    tables: BTreeMap<String, Vec<Vec<JournalValue>>>,
}

impl Default for GitProjectionSnapshot {
    fn default() -> Self {
        let mut tables = TABLES
            .iter()
            .map(|table| (table.name.to_owned(), Vec::new()))
            .collect::<BTreeMap<_, _>>();
        tables.insert(
            "coordination_repository_git_observation".to_owned(),
            Vec::new(),
        );
        Self { tables }
    }
}

impl GitProjectionSnapshot {
    #[cfg(test)]
    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, GitJournalError> {
        Ok(serde_json::to_vec(self)?)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GitEventEnvelope {
    operation_id: String,
    workspace_id: WorkspaceId,
    subject_path: HierarchyPath,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GitCheckpoint {
    operation_id: String,
    workspace_id: WorkspaceId,
    subject_path: HierarchyPath,
    transition: String,
    projection: GitProjectionSnapshot,
}

struct TableSpec {
    name: &'static str,
    columns: &'static str,
    order: &'static str,
    #[cfg(test)]
    placeholders: &'static str,
}

const TABLES: &[TableSpec] = &[
    TableSpec {
        name: "coordination_git_worktrees",
        columns: "worktree_id, workspace_id, repository_id, canonical_root, git_directory, active_assignment_id",
        order: "worktree_id",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_git_bases",
        columns: "git_basis_id, workspace_id, assignment_id, repository_id, worktree_id, head_reference, base_commit, base_tree, status_digest, status_json, check_set_digest, authorized_paths_json, basis_json",
        order: "git_basis_id",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_assignments",
        columns: "assignment_id, workspace_id, target_path, generation, role, action_kind, state, context_digest, planning_snapshot_id, git_basis_id, last_sequence",
        order: "assignment_id",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_git_spans",
        columns: "git_span_id, workspace_id, git_basis_id, assignment_id, target_path, head_commit",
        order: "git_span_id",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_git_span_commits",
        columns: "git_span_id, repository_id, ordinal, commit_id, tree_id, parents_json, changed_paths_json",
        order: "git_span_id, ordinal",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_git_operations",
        columns: "operation_id, workspace_id, assignment_id, project_path, operation_kind, state, prepared_digest, expected_head, resulting_commit, worktree_root, git_directory, head_reference, snapshot_digest, project_folder, target_json, external_before, failure",
        order: "operation_id",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_git_operation_files",
        columns: "operation_id, ordinal, relative_path, content, content_digest",
        order: "operation_id, ordinal",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?",
    },
    TableSpec {
        name: "coordination_publication_attestations",
        columns: "attestation_digest, operation_id, project_path, publication_kind, target_json, snapshot_digest, expected_head, prepared_operation_digest, state",
        order: "attestation_digest",
        #[cfg(test)]
        placeholders: "?, ?, ?, ?, ?, ?, ?, ?, ?",
    },
];

pub(super) async fn projection_snapshot(
    connection: &Connection,
) -> Result<GitProjectionSnapshot, GitJournalError> {
    let mut tables = BTreeMap::new();
    for table in TABLES {
        let sql = format!(
            "SELECT {} FROM {} ORDER BY {}",
            table.columns, table.name, table.order
        );
        let mut rows = connection.sql_query(&sql, Vec::<Value>::new()).await?;
        let mut stored = Vec::new();
        while let Some(row) = rows.next().await? {
            let mut values = Vec::with_capacity(row.column_count());
            for index in 0..row.column_count() {
                values.push(JournalValue::from(row.get_value(index)?));
            }
            stored.push(values);
        }
        tables.insert(table.name.to_owned(), stored);
    }
    let mut repository_rows = connection
        .sql_query(
            "SELECT repository_id, object_format, common_directory
             FROM coordination_repository_projection
             WHERE object_format IS NOT NULL OR common_directory IS NOT NULL
             ORDER BY repository_id",
            Vec::<Value>::new(),
        )
        .await?;
    let mut repositories = Vec::new();
    while let Some(row) = repository_rows.next().await? {
        repositories.push(vec![
            JournalValue::from(row.get_value(0)?),
            JournalValue::from(row.get_value(1)?),
            JournalValue::from(row.get_value(2)?),
        ]);
    }
    tables.insert(
        "coordination_repository_git_observation".to_owned(),
        repositories,
    );
    Ok(GitProjectionSnapshot { tables })
}

pub(super) async fn append_checkpoint(
    connection: &Connection,
    operation_id: &str,
    workspace_id: &WorkspaceId,
    subject_path: &HierarchyPath,
    transition: &str,
) -> Result<(), GitJournalError> {
    if !valid_transition(transition) {
        return Err(GitJournalError::Corrupt {
            sequence: 0,
            reason: format!("unknown transition '{transition}'"),
        });
    }
    let projection = projection_snapshot(connection).await?;
    let envelope = GitEventEnvelope {
        operation_id: operation_id.to_owned(),
        workspace_id: workspace_id.clone(),
        subject_path: subject_path.clone(),
    };
    let content = GitCheckpoint {
        operation_id: operation_id.to_owned(),
        workspace_id: workspace_id.clone(),
        subject_path: subject_path.clone(),
        transition: transition.to_owned(),
        projection,
    };
    connection
        .sql_execute(
            "INSERT INTO coordination_git_events (
                operation_id, event_kind, envelope_json, content_json
             ) VALUES (?, ?, ?, ?)",
            vec![
                Value::Text(operation_id.to_owned()),
                Value::Text(transition.to_owned()),
                Value::Text(serde_json::to_string(&envelope)?),
                Value::Text(serde_json::to_string(&content)?),
            ],
        )
        .await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn reduce_events(
    database: &Database,
) -> Result<GitProjectionSnapshot, GitJournalError> {
    let connection = database.connect()?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, operation_id, event_kind, envelope_json, content_json
             FROM coordination_git_events ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut expected = 1_u64;
    let mut state = GitProjectionSnapshot::default();
    while let Some(row) = rows.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?).map_err(|_| GitJournalError::Corrupt {
            sequence: 0,
            reason: "negative sequence".to_owned(),
        })?;
        if sequence != expected {
            return Err(GitJournalError::Corrupt {
                sequence,
                reason: format!("expected sequence {expected}"),
            });
        }
        let operation_id = row.get::<String>(1)?;
        let transition = row.get::<String>(2)?;
        let envelope: GitEventEnvelope = serde_json::from_str(&row.get::<String>(3)?)
            .map_err(|error| corrupt(sequence, error.to_string()))?;
        let content: GitCheckpoint = serde_json::from_str(&row.get::<String>(4)?)
            .map_err(|error| corrupt(sequence, error.to_string()))?;
        if !valid_transition(&transition)
            || envelope.operation_id != operation_id
            || content.operation_id != operation_id
            || content.transition != transition
            || content.workspace_id != envelope.workspace_id
            || content.subject_path != envelope.subject_path
        {
            return Err(corrupt(sequence, "envelope/content mismatch"));
        }
        validate_snapshot(sequence, &content.projection)?;
        validate_transition(sequence, &content)?;
        state = content.projection;
        expected = expected
            .checked_add(1)
            .ok_or_else(|| corrupt(sequence, "sequence overflow"))?;
    }
    Ok(state)
}

#[cfg(test)]
pub(super) async fn apply_snapshot(
    connection: &Connection,
    snapshot: GitProjectionSnapshot,
) -> Result<(), GitJournalError> {
    if let Some(rows) = snapshot
        .tables
        .get("coordination_repository_git_observation")
    {
        for row in rows {
            connection
                .sql_execute(
                    "UPDATE coordination_repository_projection
                     SET object_format = ?, common_directory = ?
                     WHERE repository_id = ?",
                    Vec::<Value>::from([
                        row[1].clone().into(),
                        row[2].clone().into(),
                        row[0].clone().into(),
                    ]),
                )
                .await?;
        }
    }
    for table in TABLES {
        let Some(rows) = snapshot.tables.get(table.name) else {
            return Err(corrupt(0, format!("snapshot missing {}", table.name)));
        };
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            table.name, table.columns, table.placeholders
        );
        for row in rows {
            connection
                .sql_execute(
                    &sql,
                    row.iter().cloned().map(Value::from).collect::<Vec<_>>(),
                )
                .await?;
        }
    }
    Ok(())
}

fn valid_transition(value: &str) -> bool {
    matches!(
        value,
        "repository_registered"
            | "worktree_registered"
            | "reservation_acquired"
            | "reservation_released"
            | "basis_checked_out"
            | "span_recorded"
            | "attribution_recorded"
            | "generated_prepared"
            | "generated_git_committed"
            | "generated_recorded"
            | "generated_cancelled"
            | "publication_prepared"
            | "attestation_registered"
            | "attestation_consuming"
            | "publication_external_applied"
            | "publication_failed_no_mutation"
            | "publication_recorded"
            | "attestation_cancelled"
            | "attestation_superseded"
    )
}

#[cfg(test)]
fn validate_snapshot(
    sequence: u64,
    snapshot: &GitProjectionSnapshot,
) -> Result<(), GitJournalError> {
    if snapshot.tables.len() != TABLES.len() + 1
        || !snapshot
            .tables
            .contains_key("coordination_repository_git_observation")
    {
        return Err(corrupt(sequence, "snapshot table set is incomplete"));
    }
    for table in TABLES {
        let rows = snapshot
            .tables
            .get(table.name)
            .ok_or_else(|| corrupt(sequence, format!("snapshot missing {}", table.name)))?;
        let width = table
            .placeholders
            .bytes()
            .filter(|byte| *byte == b'?')
            .count();
        if rows.iter().any(|row| row.len() != width) {
            return Err(corrupt(
                sequence,
                format!("{} row width is invalid", table.name),
            ));
        }
    }
    let repositories = snapshot
        .tables
        .get("coordination_repository_git_observation")
        .expect("checked above");
    if repositories.iter().any(|row| row.len() != 3) {
        return Err(corrupt(
            sequence,
            "repository observation row width is invalid",
        ));
    }
    Ok(())
}

#[cfg(test)]
fn validate_transition(sequence: u64, checkpoint: &GitCheckpoint) -> Result<(), GitJournalError> {
    let rows = |table: &str| {
        checkpoint
            .projection
            .tables
            .get(table)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let contains = |table: &str, id_column: usize, id: &str| {
        rows(table)
            .iter()
            .any(|row| row[id_column].as_text() == Some(id))
    };
    let operation_state = || {
        rows("coordination_git_operations")
            .iter()
            .find(|row| row[0].as_text() == Some(&checkpoint.operation_id))
            .and_then(|row| row[5].as_text())
    };
    let attestation_state = || {
        rows("coordination_publication_attestations")
            .iter()
            .find(|row| row[1].as_text() == Some(&checkpoint.operation_id))
            .and_then(|row| row[8].as_text())
    };
    let valid = match checkpoint.transition.as_str() {
        "repository_registered" | "worktree_registered" => {
            contains("coordination_git_worktrees", 0, &checkpoint.operation_id)
        }
        "reservation_acquired" | "basis_checked_out" => {
            contains("coordination_assignments", 0, &checkpoint.operation_id)
                && rows("coordination_assignments").iter().any(|row| {
                    row[0].as_text() == Some(&checkpoint.operation_id)
                        && row[6].as_text() == Some("checked_out")
                })
        }
        "reservation_released" => rows("coordination_assignments").iter().any(|row| {
            row[0].as_text() == Some(&checkpoint.operation_id)
                && matches!(row[6].as_text(), Some("returned" | "completed"))
        }),
        "span_recorded" | "attribution_recorded" => {
            contains("coordination_git_spans", 0, &checkpoint.operation_id)
        }
        "generated_prepared" | "publication_prepared" => operation_state() == Some("prepared"),
        "generated_git_committed" => operation_state() == Some("git_committed"),
        "generated_recorded" => operation_state() == Some("recorded"),
        "generated_cancelled" => operation_state() == Some("cancelled"),
        "attestation_registered" => attestation_state() == Some("available"),
        "attestation_consuming" => attestation_state() == Some("consuming"),
        "publication_external_applied" => operation_state() == Some("external_applied"),
        "publication_failed_no_mutation" => {
            operation_state() == Some("failed_no_mutation")
                && attestation_state() == Some("retryable")
        }
        "publication_recorded" => {
            operation_state() == Some("recorded") && attestation_state() == Some("consumed")
        }
        "attestation_cancelled" => attestation_state() == Some("cancelled"),
        "attestation_superseded" => attestation_state() == Some("superseded"),
        _ => false,
    };
    if !valid {
        return Err(corrupt(
            sequence,
            format!(
                "transition '{}' is inconsistent with its projection",
                checkpoint.transition
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
fn corrupt(sequence: u64, reason: impl Into<String>) -> GitJournalError {
    GitJournalError::Corrupt {
        sequence,
        reason: reason.into(),
    }
}
