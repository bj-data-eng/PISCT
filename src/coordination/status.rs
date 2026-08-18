use std::fmt;

use serde::Serialize;
use turso::{Database, Error as TursoError, Value, transaction::Transaction};

use super::{
    direct_reopen_storage,
    domain::WorkspaceId,
    path::HierarchyPath,
    role::control_contract::{
        RecoveryContinuationRequest, RecoveryPageInput, RecoveryRecordView, RecoveryStatusResult,
    },
    role::direct_reopen_contract::CurrentReconciliationView,
    sha256,
    transaction_boundary::{StoreSql as _, begin_deferred_read},
};

#[derive(Debug)]
pub(super) enum RecoveryReadError {
    Backend(TursoError),
    Serialize(serde_json::Error),
    InvalidInput(String),
    StaleCursor { expected: u64, observed: u64 },
    Corrupt(String),
}

impl fmt::Display for RecoveryReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(formatter, "recovery status store failed: {error}"),
            Self::Serialize(error) => write!(formatter, "recovery status is invalid: {error}"),
            Self::InvalidInput(reason) => write!(formatter, "invalid recovery page: {reason}"),
            Self::StaleCursor { expected, observed } => write!(
                formatter,
                "recovery cursor is stale: expected {expected}, observed {observed}"
            ),
            Self::Corrupt(reason) => write!(formatter, "recovery projection is corrupt: {reason}"),
        }
    }
}

impl std::error::Error for RecoveryReadError {}

impl From<TursoError> for RecoveryReadError {
    fn from(error: TursoError) -> Self {
        Self::Backend(error)
    }
}

impl From<serde_json::Error> for RecoveryReadError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

#[derive(Debug, Clone, Serialize)]
struct OrderedRecoveryRecord {
    sequence: u64,
    kind: &'static str,
    path: String,
    detail: String,
    reconciliation: Option<CurrentReconciliationView>,
}

pub(super) async fn read_recovery_status(
    database: &Database,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    page: RecoveryPageInput,
) -> Result<RecoveryStatusResult, RecoveryReadError> {
    validate_recovery_page(&page)?;
    let mut connection = database.connect()?;
    let transaction = begin_deferred_read(&mut connection).await?;
    let result = read_in_transaction(&transaction, workspace_id, path, &page).await;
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

fn validate_recovery_page(page: &RecoveryPageInput) -> Result<(), RecoveryReadError> {
    for (field, value) in [
        ("recovery_cursor", page.recovery_cursor),
        ("after", page.after),
    ] {
        if value.is_some_and(|value| value > i64::MAX as u64) {
            return Err(RecoveryReadError::InvalidInput(format!(
                "{field} exceeds the public integer bound"
            )));
        }
    }
    Ok(())
}

async fn read_in_transaction(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    page: &RecoveryPageInput,
) -> Result<RecoveryStatusResult, RecoveryReadError> {
    if page.recovery_cursor.is_some() != page.after.is_some() {
        return Err(RecoveryReadError::InvalidInput(
            "recovery_cursor and after must both be null or both be present".to_owned(),
        ));
    }
    require_scope(transaction, workspace_id, path).await?;
    let mut records = read_git_recoveries(transaction, workspace_id, path).await?;
    records.extend(read_reconciliations(transaction, workspace_id, path).await?);
    records.sort_by(|left, right| {
        (left.sequence, left.kind, left.path.as_str()).cmp(&(
            right.sequence,
            right.kind,
            right.path.as_str(),
        ))
    });
    let recovery_cursor = recovery_cursor(&records)?;
    if let Some(expected) = page.recovery_cursor
        && expected != recovery_cursor
    {
        return Err(RecoveryReadError::StaleCursor {
            expected,
            observed: recovery_cursor,
        });
    }
    let start = page.after.map_or(0_usize, |after| {
        usize::try_from(after).unwrap_or(usize::MAX)
    });
    if start > records.len() {
        return Err(RecoveryReadError::InvalidInput(
            "after does not identify a position in the pinned recovery view".to_owned(),
        ));
    }
    if start > 0 && page.recovery_cursor.is_none() {
        return Err(RecoveryReadError::InvalidInput(
            "after requires recovery_cursor".to_owned(),
        ));
    }
    let end = start
        .saturating_add(usize::from(page.limit))
        .min(records.len());
    let items = records[start..end]
        .iter()
        .map(|record| match record.kind {
            "generation" => RecoveryRecordView::Generation {
                path: record.path.clone(),
                detail: record.detail.clone(),
            },
            "publication" => RecoveryRecordView::Publication {
                path: record.path.clone(),
                detail: record.detail.clone(),
            },
            "reconciliation" => RecoveryRecordView::Reconciliation {
                reconciliation: record
                    .reconciliation
                    .clone()
                    .expect("reconciliation recovery record carries its typed projection"),
            },
            _ => unreachable!("closed recovery kind"),
        })
        .collect::<Vec<_>>();
    let next = (end < records.len()).then(|| {
        RecoveryContinuationRequest::new(
            path.to_string(),
            RecoveryPageInput {
                recovery_cursor: Some(recovery_cursor),
                after: Some(u64::try_from(end).expect("bounded recovery index")),
                limit: page.limit,
            },
        )
    });
    Ok(RecoveryStatusResult {
        path: path.to_string(),
        recovery_cursor,
        items,
        next,
    })
}

async fn require_scope(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<(), RecoveryReadError> {
    let mut rows = transaction
        .sql_query(
            "SELECT COUNT(*) FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND archived = 0",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let count = rows
        .next()
        .await?
        .ok_or_else(|| RecoveryReadError::Corrupt("scope count returned no row".to_owned()))?
        .get::<i64>(0)?;
    if count == 1 {
        Ok(())
    } else {
        Err(RecoveryReadError::InvalidInput(format!(
            "scope '{path}' does not exist"
        )))
    }
}

async fn read_git_recoveries(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<Vec<OrderedRecoveryRecord>, RecoveryReadError> {
    let project = project_path(path);
    let mut rows = transaction
        .sql_query(
            "SELECT operation.operation_kind, operation.state,
                    operation.prepared_digest, operation.expected_head,
                    operation.resulting_commit, operation.snapshot_digest,
                    operation.target_json, operation.failure,
                    attestation.state,
                    COALESCE(MAX(event.sequence), 0)
             FROM coordination_git_operations operation
             LEFT JOIN coordination_publication_attestations attestation
               ON attestation.operation_id = operation.operation_id
             LEFT JOIN coordination_git_events event
               ON event.operation_id = operation.operation_id
             WHERE operation.workspace_id = ? AND operation.project_path = ?
               AND operation.state IN ('prepared', 'git_committed', 'external_applied')
             GROUP BY operation.operation_id
             ORDER BY COALESCE(MAX(event.sequence), 0), operation.operation_kind",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project.clone()),
            ],
        )
        .await?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await? {
        let kind = row.get::<String>(0)?;
        if !matches!(kind.as_str(), "generated_plans" | "publication") {
            return Err(RecoveryReadError::Corrupt(format!(
                "unknown recovery operation kind '{kind}'"
            )));
        }
        let sequence = public_sequence(row.get::<i64>(9)?, "Git recovery sequence")?;
        let target = if kind == "publication" {
            row.get::<Option<String>>(6)?
                .map(|value| serde_json::from_str::<serde_json::Value>(&value))
                .transpose()?
        } else {
            None
        };
        let detail = serde_json::to_string(&serde_json::json!({
            "state": row.get::<String>(1)?,
            "prepared_digest": row.get::<String>(2)?,
            "expected_head": row.get::<String>(3)?,
            "resulting_commit": row.get::<Option<String>>(4)?,
            "snapshot_digest": row.get::<String>(5)?,
            "target": target,
            "failure": row.get::<Option<String>>(7)?,
            "attestation_state": row.get::<Option<String>>(8)?,
        }))?;
        result.push(OrderedRecoveryRecord {
            sequence,
            kind: if kind == "generated_plans" {
                "generation"
            } else {
                "publication"
            },
            path: project.clone(),
            detail,
            reconciliation: None,
        });
    }
    Ok(result)
}

async fn read_reconciliations(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<Vec<OrderedRecoveryRecord>, RecoveryReadError> {
    let project = project_path(path);
    let Some(reconciliation) = direct_reopen_storage::current_reconciliation_in_transaction(
        transaction,
        workspace_id,
        &project,
    )
    .await
    .map_err(|error| match error {
        super::store::CoordinationStoreError::Backend(error) => RecoveryReadError::Backend(error),
        super::store::CoordinationStoreError::Serialize(error) => {
            RecoveryReadError::Serialize(error)
        }
        error => RecoveryReadError::Corrupt(error.to_string()),
    })?
    else {
        return Ok(Vec::new());
    };
    let mut rows = transaction
        .sql_query(
            "SELECT last_event_sequence
             FROM coordination_direct_reopen_currentness_projection
             WHERE workspace_id = ? AND project_path = ?
               AND selected_document_currentness = 'current' LIMIT 2",
            vec![Value::Text(workspace_id.to_string()), Value::Text(project)],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        RecoveryReadError::Corrupt(
            "current reconciliation disappeared inside one read transaction".to_owned(),
        )
    })?;
    let sequence = public_sequence(row.get::<i64>(0)?, "reconciliation recovery sequence")?;
    if rows.next().await?.is_some() {
        return Err(RecoveryReadError::Corrupt(
            "more than one reconciliation recovery is current for one project".to_owned(),
        ));
    }
    Ok(vec![OrderedRecoveryRecord {
        sequence,
        kind: "reconciliation",
        path: reconciliation.selected_path.clone(),
        detail: String::new(),
        reconciliation: Some(reconciliation),
    }])
}

fn recovery_cursor(records: &[OrderedRecoveryRecord]) -> Result<u64, RecoveryReadError> {
    let encoded = serde_json::to_vec(records)?;
    let digest = sha256::digest_hex(&encoded);
    let hexadecimal = digest
        .strip_prefix("sha256:")
        .ok_or_else(|| RecoveryReadError::Corrupt("recovery digest lost its prefix".to_owned()))?;
    u64::from_str_radix(&hexadecimal[..15], 16)
        .map_err(|error| RecoveryReadError::Corrupt(format!("invalid recovery digest: {error}")))
}

fn public_sequence(value: i64, field: &'static str) -> Result<u64, RecoveryReadError> {
    u64::try_from(value).map_err(|_| RecoveryReadError::Corrupt(format!("{field} is negative")))
}

fn project_path(path: &HierarchyPath) -> String {
    path.to_string()
        .split('/')
        .next()
        .expect("hierarchy path has a project")
        .to_owned()
}
