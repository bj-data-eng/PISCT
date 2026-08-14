use serde::{Deserialize, Serialize};
use turso::{Builder, Connection, Value};

use super::{
    domain::{EventId, WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey},
    reopen_contracts::{NormalizedReopenCommand, ReopenModelError, StoredReopenReceipt},
    role::direct_reopen_contract::{
        DirectReopenOperation, ReconciliationState, ReseededActionState,
    },
    schema::install_current_schema,
    sha256,
    store::CoordinationStoreError,
    transaction_boundary::StoreSql as _,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DirectReopenReceiptLookup {
    actor_workspace: WorkspaceProvenanceKey,
    target_workspace: WorkspaceProvenanceKey,
    target_incarnation: WorkspaceIncarnationId,
    command: NormalizedReopenCommand,
}

impl DirectReopenReceiptLookup {
    pub(super) fn for_receipt(receipt: &StoredReopenReceipt) -> Self {
        Self {
            actor_workspace: receipt.actor_workspace().clone(),
            target_workspace: receipt.target_workspace().clone(),
            target_incarnation: receipt.workspace_incarnation().clone(),
            command: receipt.command().clone(),
        }
    }

    pub(super) fn digest(&self) -> Result<String, CoordinationStoreError> {
        Ok(sha256::digest_hex(serde_json::to_string(self)?.as_bytes()))
    }
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the exact persisted retry seam is consumed by the T03 live direct-reopen transition"
    )
)]
pub(super) async fn exact_receipt(
    connection: &Connection,
    lookup: &DirectReopenReceiptLookup,
) -> Result<Option<StoredReopenReceipt>, CoordinationStoreError> {
    let command_json = serde_json::to_string(lookup)?;
    let command_digest = lookup.digest()?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, workspace_id, command_json, command_digest,
                    subject_path, payload_json
             FROM coordination_role_events
             WHERE command_kind = 'direct_reopened' AND command_digest = ?
             LIMIT 2",
            vec![Value::Text(command_digest.clone())],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let sequence = from_i64(row.get::<i64>(0)?, 0)?;
    if rows.next().await?.is_some()
        || row.get::<String>(2)? != command_json
        || row.get::<String>(3)? != command_digest
    {
        return Err(corrupt(
            sequence,
            "direct reopen retry identity is ambiguous or divergent",
        ));
    }
    let envelope = serde_json::from_str::<DirectReopenEnvelope>(&row.get::<String>(5)?)
        .map_err(|error| corrupt(sequence, format!("invalid direct reopen event: {error}")))?;
    let DirectReopenEnvelope::DirectReopened { receipt } = envelope;
    validate_receipt(&receipt, sequence)?;
    if DirectReopenReceiptLookup::for_receipt(&receipt) != *lookup
        || row.get::<String>(4)? != receipt.result().path
    {
        return Err(corrupt(
            sequence,
            "direct reopen historical receipt basis differs from its lookup",
        ));
    }
    validate_read_only(connection).await?;
    Ok(Some(*receipt))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum DirectReopenEnvelope {
    DirectReopened { receipt: Box<StoredReopenReceipt> },
}

#[derive(Debug, Clone)]
struct DirectReopenLedgerEvent {
    sequence: u64,
    event_id: EventId,
    workspace_sequence: u64,
    workspace_id: WorkspaceId,
    receipt: StoredReopenReceipt,
}

pub(super) async fn apply(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    validate_receipt(receipt, event_sequence)?;
    validate_current_authority(connection, workspace_id, receipt, event_sequence).await?;
    let command_json = serde_json::to_string(receipt.command())?;
    let result_json = serde_json::to_string(receipt.result())?;
    let inserted = connection
        .sql_execute(
            "INSERT INTO coordination_direct_reopen_receipt_projection (
                workspace_id, receipt_id, actor_workspace, target_workspace,
                target_incarnation, command_digest, command_json, result_digest,
                result_json, event_id, event_sequence, workspace_sequence,
                retained_sibling_receipt_count
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (workspace_id, receipt_id) DO NOTHING",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt.receipt_id().to_owned()),
                Value::Text(receipt.actor_workspace().to_string()),
                Value::Text(receipt.target_workspace().to_string()),
                Value::Text(receipt.workspace_incarnation().to_string()),
                Value::Text(receipt.command().command_digest().to_owned()),
                Value::Text(command_json.clone()),
                Value::Text(receipt.result_digest().to_owned()),
                Value::Text(result_json.clone()),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(event_sequence)?),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Integer(to_i64(receipt.result().retained_sibling_receipt_count)?),
            ],
        )
        .await?;
    if inserted == 0 {
        validate_existing_receipt_projection(
            connection,
            workspace_id,
            receipt,
            event_id,
            event_sequence,
            workspace_sequence,
            &command_json,
            &result_json,
        )
        .await?;
        return Ok(());
    }

    let result = receipt.result();
    connection
        .sql_execute(
            "INSERT INTO coordination_direct_reopen_document_projection (
                workspace_id, receipt_id, ordinal, path, from_generation,
                document_generation, state, last_event_sequence
             ) VALUES (?, ?, 0, ?, ?, ?, 'authoring', ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt.receipt_id().to_owned()),
                Value::Text(result.path.clone()),
                Value::Integer(to_i64(result.from_generation)?),
                Value::Integer(to_i64(result.to_generation)?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    for (index, row) in result.opened_reconciliation.iter().enumerate() {
        if row.state != ReconciliationState::OpenReconciliation {
            return Err(corrupt(
                event_sequence,
                "reconciliation row has the wrong state",
            ));
        }
        connection
            .sql_execute(
                "INSERT INTO coordination_direct_reopen_document_projection (
                    workspace_id, receipt_id, ordinal, path, from_generation,
                    document_generation, state, last_event_sequence
                 ) VALUES (?, ?, ?, ?, NULL, ?, 'open_reconciliation', ?)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(receipt.receipt_id().to_owned()),
                    Value::Integer(to_i64(ordinal(index))?),
                    Value::Text(row.path.clone()),
                    Value::Integer(to_i64(row.document_generation)?),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
    }
    for (index, row) in result.invalidated_reviews.iter().enumerate() {
        connection
            .sql_execute(
                "INSERT INTO coordination_direct_reopen_review_projection (
                    workspace_id, reopen_receipt_id, ordinal, path,
                    action_generation, action_id, review_receipt_id, prior_state,
                    currentness, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'invalidated', ?)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(receipt.receipt_id().to_owned()),
                    Value::Integer(to_i64(ordinal(index))?),
                    Value::Text(row.path.clone()),
                    Value::Integer(to_i64(row.action_generation)?),
                    Value::Text(row.action_id.clone()),
                    row.receipt_id.clone().map_or(Value::Null, Value::Text),
                    Value::Text(enum_text(&row.prior_state)?),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
    }
    for (index, row) in result.reseeded_actions.iter().enumerate() {
        if row.state != ReseededActionState::Pending {
            return Err(corrupt(
                event_sequence,
                "reseeded action has the wrong state",
            ));
        }
        let action_ordinal = ordinal(index);
        connection
            .sql_execute(
                "INSERT INTO coordination_direct_reopen_action_projection (
                    workspace_id, reopen_receipt_id, ordinal, path,
                    action_generation, action_id, state, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, 'pending', ?)",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(receipt.receipt_id().to_owned()),
                    Value::Integer(to_i64(action_ordinal)?),
                    Value::Text(row.path.clone()),
                    Value::Integer(to_i64(row.action_generation)?),
                    Value::Text(row.action_id.clone()),
                    Value::Integer(to_i64(event_sequence)?),
                ],
            )
            .await?;
        for (prerequisite_index, prerequisite) in row.waits_for.iter().enumerate() {
            connection
                .sql_execute(
                    "INSERT INTO coordination_direct_reopen_action_prerequisite_projection (
                        workspace_id, reopen_receipt_id, action_ordinal,
                        prerequisite_ordinal, prerequisite_receipt_id
                     ) VALUES (?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(workspace_id.to_string()),
                        Value::Text(receipt.receipt_id().to_owned()),
                        Value::Integer(to_i64(action_ordinal)?),
                        Value::Integer(to_i64(ordinal(prerequisite_index))?),
                        Value::Text(prerequisite.clone()),
                    ],
                )
                .await?;
        }
    }
    connection
        .sql_execute(
            "INSERT INTO coordination_direct_reopen_currentness_projection (
                workspace_id, reopen_receipt_id, project_path, selected_path,
                from_generation, to_generation, selected_document_currentness,
                affected_review_currentness, retained_sibling_currentness,
                project_generation_currentness, publication_currentness,
                last_event_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, 'current', 'invalidated', 'current',
                       'invalidated', 'invalidated', ?)",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt.receipt_id().to_owned()),
                Value::Text(result.project_path.clone()),
                Value::Text(result.path.clone()),
                Value::Integer(to_i64(result.from_generation)?),
                Value::Integer(to_i64(result.to_generation)?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

pub(super) async fn validate_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let events = read_events(connection).await?;
    let scratch = Builder::new_local(":memory:").build().await?;
    let scratch_connection = scratch.connect()?;
    install_current_schema(&scratch_connection).await?;
    copy_workspace_authority(connection, &scratch_connection).await?;
    for event in &events {
        apply(
            &scratch_connection,
            &event.workspace_id,
            &event.receipt,
            &event.event_id,
            event.sequence,
            event.workspace_sequence,
        )
        .await?;
    }
    let expected = projection_bytes(&scratch_connection).await?;
    let actual = projection_bytes(connection).await?;
    if expected != actual {
        return Err(corrupt(0, "direct reopen authority and projection differ"));
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn clear_for_rebuild(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    for table in projection_tables_in_dependency_order() {
        connection
            .sql_execute(format!("DELETE FROM {table}"), Vec::<Value>::new())
            .await?;
    }
    Ok(())
}

pub(super) async fn purge_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), CoordinationStoreError> {
    for table in projection_tables_in_dependency_order() {
        connection
            .sql_execute(
                format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace_id.to_string())],
            )
            .await?;
    }
    Ok(())
}

async fn read_events(
    connection: &Connection,
) -> Result<Vec<DirectReopenLedgerEvent>, CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_sequence, workspace_id,
                    command_json, command_digest, subject_path, payload_json
             FROM coordination_role_events
             WHERE command_kind = 'direct_reopened'
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        let sequence = from_i64(row.get::<i64>(0)?, 0)?;
        let event_id = EventId::parse(row.get::<String>(1)?)?;
        let workspace_sequence = from_i64(row.get::<i64>(2)?, sequence)?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(3)?)?;
        let command_json = row.get::<String>(4)?;
        let command_digest = row.get::<String>(5)?;
        let subject_path = row.get::<String>(6)?;
        let envelope = serde_json::from_str::<DirectReopenEnvelope>(&row.get::<String>(7)?)
            .map_err(|error| corrupt(sequence, format!("invalid direct reopen event: {error}")))?;
        let DirectReopenEnvelope::DirectReopened { receipt } = envelope;
        validate_receipt(&receipt, sequence)?;
        let lookup = DirectReopenReceiptLookup::for_receipt(&receipt);
        let canonical_command = serde_json::to_string(&lookup)?;
        if command_json != canonical_command
            || command_digest != lookup.digest()?
            || subject_path != receipt.result().path
        {
            return Err(corrupt(
                sequence,
                "direct reopen event command and receipt authority differ",
            ));
        }
        events.push(DirectReopenLedgerEvent {
            sequence,
            event_id,
            workspace_sequence,
            workspace_id,
            receipt: *receipt,
        });
    }
    Ok(events)
}

async fn validate_current_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT provenance_key, incarnation
             FROM coordination_workspace_runtime WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| corrupt(sequence, "direct reopen target workspace is missing"))?;
    if rows.next().await?.is_some()
        || row.get::<String>(0)? != receipt.target_workspace().to_string()
        || row.get::<String>(1)? != receipt.workspace_incarnation().to_string()
    {
        return Err(corrupt(
            sequence,
            "direct reopen target authority is stale or ambiguous",
        ));
    }
    let actor_count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_workspace_runtime WHERE provenance_key = ?",
        vec![Value::Text(receipt.actor_workspace().to_string())],
    )
    .await?;
    if actor_count != 1 {
        return Err(corrupt(
            sequence,
            "direct reopen actor authority is stale or ambiguous",
        ));
    }
    Ok(())
}

fn validate_receipt(
    receipt: &StoredReopenReceipt,
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    receipt
        .validate()
        .map_err(|error| invalid_receipt(sequence, error))?;
    if receipt.result().operation != DirectReopenOperation::Reopened {
        return Err(corrupt(
            sequence,
            "direct reopen receipt operation is invalid",
        ));
    }
    let result_json = serde_json::to_string(receipt.result())?;
    if sha256::digest_hex(result_json.as_bytes()) != receipt.result_digest() {
        return Err(corrupt(
            sequence,
            "direct reopen command or result bytes are not canonical",
        ));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "compares one persisted receipt row"
)]
async fn validate_existing_receipt_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
    command_json: &str,
    result_json: &str,
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT actor_workspace, target_workspace, target_incarnation,
                    command_digest, command_json, result_digest, result_json,
                    event_id, event_sequence, workspace_sequence,
                    retained_sibling_receipt_count
             FROM coordination_direct_reopen_receipt_projection
             WHERE workspace_id = ? AND receipt_id = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt.receipt_id().to_owned()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        corrupt(
            event_sequence,
            "direct reopen receipt conflict lost its row",
        )
    })?;
    if rows.next().await?.is_some()
        || row.get::<String>(0)? != receipt.actor_workspace().to_string()
        || row.get::<String>(1)? != receipt.target_workspace().to_string()
        || row.get::<String>(2)? != receipt.workspace_incarnation().to_string()
        || row.get::<String>(3)? != receipt.command().command_digest()
        || row.get::<String>(4)? != command_json
        || row.get::<String>(5)? != receipt.result_digest()
        || row.get::<String>(6)? != result_json
        || row.get::<String>(7)? != event_id.to_string()
        || from_i64(row.get::<i64>(8)?, event_sequence)? != event_sequence
        || from_i64(row.get::<i64>(9)?, event_sequence)? != workspace_sequence
        || from_i64(row.get::<i64>(10)?, event_sequence)?
            != receipt.result().retained_sibling_receipt_count
    {
        return Err(corrupt(
            event_sequence,
            "direct reopen event and receipt projection differ",
        ));
    }
    Ok(())
}

async fn copy_workspace_authority(
    source: &Connection,
    target: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut rows = source
        .sql_query(
            "SELECT workspace_id, provenance_key, incarnation, canonical_repository,
                    display_label FROM coordination_workspace_runtime ORDER BY workspace_id",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = rows.next().await? {
        target
            .sql_execute(
                "INSERT INTO coordination_workspace_runtime (
                    workspace_id, provenance_key, incarnation, canonical_repository,
                    display_label
                 ) VALUES (?, ?, ?, ?, ?)",
                vec![
                    Value::Text(row.get::<String>(0)?),
                    Value::Text(row.get::<String>(1)?),
                    Value::Text(row.get::<String>(2)?),
                    Value::Text(row.get::<String>(3)?),
                    Value::Text(row.get::<String>(4)?),
                ],
            )
            .await?;
    }
    Ok(())
}

pub(super) async fn projection_bytes(
    connection: &Connection,
) -> Result<Vec<u8>, CoordinationStoreError> {
    let mut tables = Vec::new();
    for table in projection_tables_in_canonical_order() {
        let mut rows = connection
            .sql_query(projection_query(table), Vec::<Value>::new())
            .await?;
        let value = rows
            .next()
            .await?
            .map(|row| row.get::<Option<String>>(0))
            .transpose()?
            .flatten()
            .unwrap_or_else(|| "[]".to_owned());
        tables.push((table, value));
    }
    Ok(serde_json::to_vec(&tables)?)
}

fn projection_query(table: &str) -> &'static str {
    match table {
        "coordination_direct_reopen_receipt_projection" => {
            "SELECT COALESCE(json_group_array(json_array(
                workspace_id, receipt_id, actor_workspace, target_workspace,
                target_incarnation, command_digest, command_json, result_digest,
                result_json, event_id, event_sequence, workspace_sequence,
                retained_sibling_receipt_count
             )), '[]') FROM (
                SELECT * FROM coordination_direct_reopen_receipt_projection
                ORDER BY workspace_id, receipt_id
             )"
        }
        "coordination_direct_reopen_document_projection" => {
            "SELECT COALESCE(json_group_array(json_array(
                workspace_id, receipt_id, ordinal, path, from_generation,
                document_generation, state, last_event_sequence
             )), '[]') FROM (
                SELECT * FROM coordination_direct_reopen_document_projection
                ORDER BY workspace_id, receipt_id, ordinal
             )"
        }
        "coordination_direct_reopen_review_projection" => {
            "SELECT COALESCE(json_group_array(json_array(
                workspace_id, reopen_receipt_id, ordinal, path, action_generation,
                action_id, review_receipt_id, prior_state, currentness,
                last_event_sequence
             )), '[]') FROM (
                SELECT * FROM coordination_direct_reopen_review_projection
                ORDER BY workspace_id, reopen_receipt_id, ordinal
             )"
        }
        "coordination_direct_reopen_action_projection" => {
            "SELECT COALESCE(json_group_array(json_array(
                workspace_id, reopen_receipt_id, ordinal, path, action_generation,
                action_id, state, last_event_sequence
             )), '[]') FROM (
                SELECT * FROM coordination_direct_reopen_action_projection
                ORDER BY workspace_id, reopen_receipt_id, ordinal
             )"
        }
        "coordination_direct_reopen_action_prerequisite_projection" => {
            "SELECT COALESCE(json_group_array(json_array(
                workspace_id, reopen_receipt_id, action_ordinal,
                prerequisite_ordinal, prerequisite_receipt_id
             )), '[]') FROM (
                SELECT * FROM coordination_direct_reopen_action_prerequisite_projection
                ORDER BY workspace_id, reopen_receipt_id, action_ordinal,
                         prerequisite_ordinal
             )"
        }
        "coordination_direct_reopen_currentness_projection" => {
            "SELECT COALESCE(json_group_array(json_array(
                workspace_id, reopen_receipt_id, project_path, selected_path,
                from_generation, to_generation, selected_document_currentness,
                affected_review_currentness, retained_sibling_currentness,
                project_generation_currentness, publication_currentness,
                last_event_sequence
             )), '[]') FROM (
                SELECT * FROM coordination_direct_reopen_currentness_projection
                ORDER BY workspace_id, reopen_receipt_id
             )"
        }
        _ => unreachable!("direct reopen projection table inventory is closed"),
    }
}

fn projection_tables_in_dependency_order() -> &'static [&'static str] {
    &[
        "coordination_direct_reopen_action_prerequisite_projection",
        "coordination_direct_reopen_action_projection",
        "coordination_direct_reopen_review_projection",
        "coordination_direct_reopen_document_projection",
        "coordination_direct_reopen_currentness_projection",
        "coordination_direct_reopen_receipt_projection",
    ]
}

fn projection_tables_in_canonical_order() -> &'static [&'static str] {
    &[
        "coordination_direct_reopen_receipt_projection",
        "coordination_direct_reopen_document_projection",
        "coordination_direct_reopen_review_projection",
        "coordination_direct_reopen_action_projection",
        "coordination_direct_reopen_action_prerequisite_projection",
        "coordination_direct_reopen_currentness_projection",
    ]
}

fn enum_text(value: &impl Serialize) -> Result<String, CoordinationStoreError> {
    serde_json::to_value(value)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| corrupt(0, "direct reopen enum did not serialize as text"))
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
        .ok_or_else(|| corrupt(0, "direct reopen scalar query returned no row"))?;
    let value = from_i64(row.get::<i64>(0)?, 0)?;
    if rows.next().await?.is_some() {
        return Err(corrupt(
            0,
            "direct reopen scalar query returned multiple rows",
        ));
    }
    Ok(value)
}

fn ordinal(index: usize) -> u64 {
    u64::try_from(index)
        .expect("bounded direct reopen row index fits u64")
        .checked_add(1)
        .expect("bounded direct reopen ordinal cannot overflow")
}

fn to_i64(value: u64) -> Result<i64, CoordinationStoreError> {
    i64::try_from(value).map_err(|_| corrupt(0, "direct reopen value exceeds i64"))
}

fn from_i64(value: i64, sequence: u64) -> Result<u64, CoordinationStoreError> {
    u64::try_from(value).map_err(|_| corrupt(sequence, "negative direct reopen value"))
}

fn invalid_receipt(sequence: u64, error: ReopenModelError) -> CoordinationStoreError {
    corrupt(sequence, format!("invalid direct reopen receipt: {error}"))
}

fn corrupt(sequence: u64, reason: impl Into<String>) -> CoordinationStoreError {
    CoordinationStoreError::CorruptLedger {
        sequence,
        reason: reason.into(),
    }
}
