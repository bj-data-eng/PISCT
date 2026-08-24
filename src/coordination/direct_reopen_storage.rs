use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use turso::{Connection, Rows, Value, transaction::Transaction};

use super::{
    domain::{ContentDigest, EventId, WorkspaceId, WorkspaceIncarnationId, WorkspaceProvenanceKey},
    lifecycle::{
        ActionRecord, LifecycleError, PlanningReopenAuthority, StoredAssignmentState,
        direct_reseed_action_id, sequence::SequenceReopenedEvent,
    },
    path::{EntityKind, HierarchyPath},
    reopen_contracts::{NormalizedReopenCommand, ReopenModelError, StoredReopenReceipt},
    role::direct_reopen_contract::{
        CoordinatorReopenResult, CurrentReconciliationView, DirectReopenOperation,
        MAX_REOPEN_CLOSURE_ROWS, MAX_REOPEN_PAYLOAD_BYTES, ReconciliationState,
        ReseededActionState,
    },
    sha256,
    store::CoordinationStoreError,
    transaction_boundary::StoreSql as _,
    workflow::{InvalidationClass, LifecycleStage, active_workflow},
};

const CURRENT_RECONCILIATION_SQL: &str = "SELECT receipt.result_json, receipt.result_digest,
            currentness.selected_path, currentness.to_generation,
            receipt.retained_sibling_receipt_count,
            currentness.last_event_sequence, currentness.reopen_receipt_id
       FROM coordination_direct_reopen_currentness_projection AS currentness
       JOIN coordination_direct_reopen_receipt_projection AS receipt
         ON receipt.workspace_id = currentness.workspace_id
        AND receipt.receipt_id = currentness.reopen_receipt_id
      WHERE currentness.workspace_id = ? AND currentness.project_path = ?
        AND currentness.selected_document_currentness = 'current'
      ORDER BY currentness.last_event_sequence DESC LIMIT 2";

const CURRENT_RECONCILIATION_ACTIONS_SQL: &str =
    "SELECT direct.action_id, direct.path, direct.action_generation
       FROM coordination_direct_reopen_action_projection AS direct
       JOIN coordination_action_projection AS current
         ON current.workspace_id = direct.workspace_id
        AND current.action_id = direct.action_id
      WHERE direct.workspace_id = ? AND direct.reopen_receipt_id = ?
        AND current.state = 'pending' AND current.invalidated_sequence IS NULL
      ORDER BY direct.ordinal LIMIT 4097";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DirectReopenReceiptLookup {
    actor_workspace: WorkspaceProvenanceKey,
    target_workspace: WorkspaceProvenanceKey,
    target_incarnation: WorkspaceIncarnationId,
    command: NormalizedReopenCommand,
}

impl DirectReopenReceiptLookup {
    pub(super) fn new(
        actor_workspace: WorkspaceProvenanceKey,
        target_workspace: WorkspaceProvenanceKey,
        target_incarnation: WorkspaceIncarnationId,
        command: NormalizedReopenCommand,
    ) -> Self {
        Self {
            actor_workspace,
            target_workspace,
            target_incarnation,
            command,
        }
    }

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

    pub(super) const fn actor_workspace(&self) -> &WorkspaceProvenanceKey {
        &self.actor_workspace
    }

    pub(super) const fn target_workspace(&self) -> &WorkspaceProvenanceKey {
        &self.target_workspace
    }

    pub(super) const fn target_incarnation(&self) -> &WorkspaceIncarnationId {
        &self.target_incarnation
    }
}

pub(super) async fn exact_receipt(
    connection: &Connection,
    lookup: &DirectReopenReceiptLookup,
) -> Result<Option<StoredReopenReceipt>, CoordinationStoreError> {
    let command_json = serde_json::to_string(lookup)?;
    let command_digest = lookup.digest()?;
    let mut rows = connection
        .sql_query(
            "SELECT event_sequence, event_id, workspace_id
             FROM coordination_direct_reopen_receipt_projection
             WHERE actor_workspace = ? AND target_workspace = ?
               AND target_incarnation = ? AND command_digest = ?
             LIMIT 2",
            vec![
                Value::Text(lookup.actor_workspace.to_string()),
                Value::Text(lookup.target_workspace.to_string()),
                Value::Text(lookup.target_incarnation.to_string()),
                Value::Text(command_digest.clone()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let sequence = from_i64(row.get::<i64>(0)?, 0)?;
    let event_id = row.get::<String>(1)?;
    let workspace_id = row.get::<String>(2)?;
    if rows.next().await?.is_some() {
        return Err(corrupt(
            sequence,
            "direct reopen retry identity is ambiguous or divergent",
        ));
    }
    let mut authority = connection
        .sql_query(
            "SELECT command_json, command_digest, subject_path, payload_json
             FROM coordination_role_events
             WHERE sequence = ? AND event_id = ? AND workspace_id = ?
               AND command_kind = 'direct_reopened'
             LIMIT 2",
            vec![
                Value::Integer(to_i64(sequence)?),
                Value::Text(event_id),
                Value::Text(workspace_id.clone()),
            ],
        )
        .await?;
    let authority_row = authority.next().await?.ok_or_else(|| {
        corrupt(
            sequence,
            "direct reopen receipt projection has no authoritative ledger event",
        )
    })?;
    if authority.next().await?.is_some()
        || authority_row.get::<String>(0)? != command_json
        || authority_row.get::<String>(1)? != command_digest
    {
        return Err(corrupt(
            sequence,
            "direct reopen retry identity is ambiguous or divergent",
        ));
    }
    let envelope =
        serde_json::from_str::<DirectReopenEnvelope>(&authority_row.get::<String>(3)?)
            .map_err(|error| corrupt(sequence, format!("invalid direct reopen event: {error}")))?;
    let DirectReopenEnvelope::DirectReopened {
        receipt,
        replacement_actions,
        apply_lifecycle,
        opened_stage: _,
        sequence_reopen,
    } = envelope;
    validate_receipt(&receipt, sequence)?;
    validate_sequence_reopen_presence(&receipt, sequence_reopen.as_deref(), sequence)?;
    if DirectReopenReceiptLookup::for_receipt(&receipt) != *lookup
        || authority_row.get::<String>(2)? != receipt.result().path
    {
        return Err(corrupt(
            sequence,
            "direct reopen historical receipt basis differs from its lookup",
        ));
    }
    validate_stored_closure_authority(
        connection,
        &WorkspaceId::parse(workspace_id)?,
        &receipt,
        &replacement_actions,
        apply_lifecycle,
        sequence,
    )
    .await?;
    validate_read_only(connection).await?;
    Ok(Some(*receipt))
}

pub(super) async fn current_reconciliation_in_transaction(
    transaction: &Transaction<'_>,
    workspace_id: &WorkspaceId,
    project_path: &str,
) -> Result<Option<CurrentReconciliationView>, CoordinationStoreError> {
    let rows = transaction
        .sql_query(
            CURRENT_RECONCILIATION_SQL,
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_owned()),
            ],
        )
        .await?;
    let Some((receipt_id, result, _result_digest, sequence)) =
        parse_current_reconciliation(rows, project_path).await?
    else {
        return Ok(None);
    };
    let action_rows = transaction
        .sql_query(
            CURRENT_RECONCILIATION_ACTIONS_SQL,
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(receipt_id),
            ],
        )
        .await?;
    current_reconciliation_view(
        result,
        parse_current_actions(action_rows, sequence).await?,
        sequence,
    )
    .map(Some)
}

pub(super) async fn current_planning_reopen_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<PlanningReopenAuthority>, LifecycleError> {
    let rows = connection
        .sql_query(
            CURRENT_RECONCILIATION_SQL,
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let Some((receipt_id, result, result_digest, _sequence)) =
        parse_current_reconciliation(rows, &project_path.to_string()).await?
    else {
        return Ok(None);
    };
    let selected_path = HierarchyPath::parse(&result.path)?;
    let mut closure_paths = Vec::with_capacity(result.opened_reconciliation.len() + 1);
    closure_paths.push(selected_path.clone());
    closure_paths.extend(
        result
            .opened_reconciliation
            .iter()
            .map(|row| HierarchyPath::parse(&row.path))
            .collect::<Result<Vec<_>, _>>()?,
    );
    PlanningReopenAuthority::new(
        receipt_id,
        ContentDigest::parse(result_digest)?,
        selected_path,
        result.to_generation,
        closure_paths,
    )
    .map(Some)
}

async fn parse_current_reconciliation(
    mut rows: Rows,
    project_path: &str,
) -> Result<Option<(String, CoordinatorReopenResult, String, u64)>, CoordinationStoreError> {
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let sequence = from_i64(row.get::<i64>(5)?, 0)?;
    if rows.next().await?.is_some() {
        return Err(corrupt(
            sequence,
            "more than one direct reconciliation is current for one project",
        ));
    }
    let result_json = row.get::<String>(0)?;
    if result_json.len() > MAX_REOPEN_PAYLOAD_BYTES {
        return Err(corrupt(
            sequence,
            "current direct reconciliation result exceeds one MiB",
        ));
    }
    let result =
        serde_json::from_str::<CoordinatorReopenResult>(&result_json).map_err(|error| {
            corrupt(
                sequence,
                format!("current direct reconciliation result is malformed: {error}"),
            )
        })?;
    let canonical = serde_json::to_string(&result)?;
    if canonical != result_json
        || sha256::digest_hex(canonical.as_bytes()) != row.get::<String>(1)?
        || result.project_path != project_path
        || result.path != row.get::<String>(2)?
        || result.to_generation != from_i64(row.get::<i64>(3)?, sequence)?
        || result.retained_sibling_receipt_count != from_i64(row.get::<i64>(4)?, sequence)?
        || result.opened_reconciliation.len() > MAX_REOPEN_CLOSURE_ROWS
        || result.reseeded_actions.len() > MAX_REOPEN_CLOSURE_ROWS
    {
        return Err(corrupt(
            sequence,
            "current direct reconciliation disagrees with its receipt projection",
        ));
    }
    Ok(Some((
        row.get::<String>(6)?,
        result,
        row.get::<String>(1)?,
        sequence,
    )))
}

async fn parse_current_actions(
    mut rows: Rows,
    sequence: u64,
) -> Result<Vec<(String, String, u64)>, CoordinationStoreError> {
    let mut current = Vec::new();
    while let Some(row) = rows.next().await? {
        if current.len() == MAX_REOPEN_CLOSURE_ROWS {
            return Err(corrupt(
                sequence,
                "current direct reconciliation action collection exceeds its bound",
            ));
        }
        current.push((
            row.get::<String>(0)?,
            row.get::<String>(1)?,
            from_i64(row.get::<i64>(2)?, sequence)?,
        ));
    }
    Ok(current)
}

fn current_reconciliation_view(
    result: CoordinatorReopenResult,
    current_actions: Vec<(String, String, u64)>,
    sequence: u64,
) -> Result<CurrentReconciliationView, CoordinationStoreError> {
    let mut affected_pending_actions = Vec::with_capacity(current_actions.len());
    for (action_id, path, action_generation) in current_actions {
        let row = result
            .reseeded_actions
            .iter()
            .find(|row| row.action_id == action_id)
            .ok_or_else(|| {
                corrupt(
                    sequence,
                    "current direct reconciliation action is absent from its receipt",
                )
            })?;
        if row.path != path || row.action_generation != action_generation {
            return Err(corrupt(
                sequence,
                "current direct reconciliation action disagrees with its receipt",
            ));
        }
        affected_pending_actions.push(row.clone());
    }
    Ok(CurrentReconciliationView {
        selected_path: result.path,
        selected_generation: result.to_generation,
        opened_reconciliation: result.opened_reconciliation,
        affected_pending_actions,
        retained_sibling_receipt_count: result.retained_sibling_receipt_count,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum DirectReopenEnvelope {
    DirectReopened {
        receipt: Box<StoredReopenReceipt>,
        #[serde(default)]
        replacement_actions: Vec<ActionRecord>,
        #[serde(default)]
        apply_lifecycle: bool,
        #[serde(default)]
        opened_stage: Option<LifecycleStage>,
        #[serde(default)]
        sequence_reopen: Option<Box<SequenceReopenedEvent>>,
    },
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
                Value::Text(DirectReopenReceiptLookup::for_receipt(receipt).digest()?),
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
    if receipt.command().path().kind() != EntityKind::Sequence {
        super::planning_store::advance_reopened_document_generation(
            connection,
            workspace_id,
            receipt.command().path(),
            result.to_generation,
            event_sequence,
        )
        .await?;
    }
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
    for event in &events {
        validate_event_projection(connection, event).await?;
    }
    let projected = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_direct_reopen_receipt_projection",
        Vec::new(),
    )
    .await?;
    if projected
        != u64::try_from(events.len())
            .map_err(|_| corrupt(0, "direct reopen authority event count exceeds u64"))?
    {
        return Err(corrupt(0, "direct reopen authority and projection differ"));
    }
    super::sequence_storage::validate_sequence_ledger_read_only(connection).await?;
    Ok(())
}

async fn validate_event_projection(
    connection: &Connection,
    event: &DirectReopenLedgerEvent,
) -> Result<(), CoordinationStoreError> {
    let command_json = serde_json::to_string(event.receipt.command())?;
    let result_json = serde_json::to_string(event.receipt.result())?;
    validate_existing_receipt_projection(
        connection,
        &event.workspace_id,
        &event.receipt,
        &event.event_id,
        event.sequence,
        event.workspace_sequence,
        &command_json,
        &result_json,
    )
    .await?;
    let workspace = Value::Text(event.workspace_id.to_string());
    let receipt_id = Value::Text(event.receipt.receipt_id().to_owned());
    for (table, expected) in [
        (
            "coordination_direct_reopen_document_projection",
            event.receipt.result().opened_reconciliation.len() + 1,
        ),
        (
            "coordination_direct_reopen_review_projection",
            event.receipt.result().invalidated_reviews.len(),
        ),
        (
            "coordination_direct_reopen_action_projection",
            event.receipt.result().reseeded_actions.len(),
        ),
        (
            "coordination_direct_reopen_action_prerequisite_projection",
            event
                .receipt
                .result()
                .reseeded_actions
                .iter()
                .map(|row| row.waits_for.len())
                .sum(),
        ),
        ("coordination_direct_reopen_currentness_projection", 1),
    ] {
        let count = scalar_u64(
            connection,
            &format!(
                "SELECT COUNT(*) FROM {table}
                 WHERE workspace_id = ? AND {} = ?",
                if table == "coordination_direct_reopen_document_projection" {
                    "receipt_id"
                } else {
                    "reopen_receipt_id"
                }
            ),
            vec![workspace.clone(), receipt_id.clone()],
        )
        .await?;
        if count
            != u64::try_from(expected)
                .map_err(|_| corrupt(event.sequence, "direct reopen projection count overflow"))?
        {
            return Err(corrupt(
                event.sequence,
                "direct reopen authority and projection differ",
            ));
        }
    }
    let selected_count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_direct_reopen_document_projection
         WHERE workspace_id = ? AND receipt_id = ? AND ordinal = 0
           AND path = ? AND from_generation = ? AND document_generation = ?
           AND state = 'authoring' AND last_event_sequence = ?",
        vec![
            workspace.clone(),
            receipt_id.clone(),
            Value::Text(event.receipt.result().path.clone()),
            Value::Integer(to_i64(event.receipt.result().from_generation)?),
            Value::Integer(to_i64(event.receipt.result().to_generation)?),
            Value::Integer(to_i64(event.sequence)?),
        ],
    )
    .await?;
    if selected_count != 1 {
        return Err(corrupt(
            event.sequence,
            "direct reopen authority and projection differ",
        ));
    }
    let canonical_selected_count = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_document_projection AS document
         JOIN coordination_entity_projection AS entity
           ON entity.entity_id = document.entity_id
          AND entity.workspace_id = document.workspace_id
         WHERE document.workspace_id = ? AND entity.canonical_path = ?
           AND entity.archived = 0 AND document.generation >= ?",
        vec![
            workspace.clone(),
            Value::Text(event.receipt.result().path.clone()),
            Value::Integer(to_i64(event.receipt.result().to_generation)?),
        ],
    )
    .await?;
    if canonical_selected_count != 1 {
        return Err(corrupt(
            event.sequence,
            "direct reopen canonical document generation is stale",
        ));
    }
    for (index, row) in event
        .receipt
        .result()
        .opened_reconciliation
        .iter()
        .enumerate()
    {
        let count = scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_direct_reopen_document_projection
             WHERE workspace_id = ? AND receipt_id = ? AND ordinal = ?
               AND path = ? AND from_generation IS NULL AND document_generation = ?
               AND state = 'open_reconciliation' AND last_event_sequence = ?",
            vec![
                workspace.clone(),
                receipt_id.clone(),
                Value::Integer(to_i64(ordinal(index))?),
                Value::Text(row.path.clone()),
                Value::Integer(to_i64(row.document_generation)?),
                Value::Integer(to_i64(event.sequence)?),
            ],
        )
        .await?;
        if count != 1 {
            return Err(corrupt(
                event.sequence,
                "direct reopen authority and projection differ",
            ));
        }
    }
    for (index, row) in event
        .receipt
        .result()
        .invalidated_reviews
        .iter()
        .enumerate()
    {
        let count = scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_direct_reopen_review_projection
             WHERE workspace_id = ? AND reopen_receipt_id = ? AND ordinal = ?
               AND path = ? AND action_generation = ? AND action_id = ?
               AND review_receipt_id IS ? AND prior_state = ?
               AND currentness = 'invalidated' AND last_event_sequence = ?",
            vec![
                workspace.clone(),
                receipt_id.clone(),
                Value::Integer(to_i64(ordinal(index))?),
                Value::Text(row.path.clone()),
                Value::Integer(to_i64(row.action_generation)?),
                Value::Text(row.action_id.clone()),
                row.receipt_id.clone().map_or(Value::Null, Value::Text),
                Value::Text(enum_text(&row.prior_state)?),
                Value::Integer(to_i64(event.sequence)?),
            ],
        )
        .await?;
        if count != 1 {
            return Err(corrupt(
                event.sequence,
                "direct reopen authority and projection differ",
            ));
        }
    }
    for (index, row) in event.receipt.result().reseeded_actions.iter().enumerate() {
        let action_ordinal = ordinal(index);
        let count = scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_direct_reopen_action_projection
             WHERE workspace_id = ? AND reopen_receipt_id = ? AND ordinal = ?
               AND path = ? AND action_generation = ? AND action_id = ?
               AND state = 'pending' AND last_event_sequence = ?",
            vec![
                workspace.clone(),
                receipt_id.clone(),
                Value::Integer(to_i64(action_ordinal)?),
                Value::Text(row.path.clone()),
                Value::Integer(to_i64(row.action_generation)?),
                Value::Text(row.action_id.clone()),
                Value::Integer(to_i64(event.sequence)?),
            ],
        )
        .await?;
        if count != 1 {
            return Err(corrupt(
                event.sequence,
                "direct reopen authority and projection differ",
            ));
        }
        for (prerequisite_index, prerequisite) in row.waits_for.iter().enumerate() {
            let count = scalar_u64(
                connection,
                "SELECT COUNT(*) FROM coordination_direct_reopen_action_prerequisite_projection
                 WHERE workspace_id = ? AND reopen_receipt_id = ? AND action_ordinal = ?
                   AND prerequisite_ordinal = ? AND prerequisite_receipt_id = ?",
                vec![
                    workspace.clone(),
                    receipt_id.clone(),
                    Value::Integer(to_i64(action_ordinal)?),
                    Value::Integer(to_i64(ordinal(prerequisite_index))?),
                    Value::Text(prerequisite.clone()),
                ],
            )
            .await?;
            if count != 1 {
                return Err(corrupt(
                    event.sequence,
                    "direct reopen authority and projection differ",
                ));
            }
        }
    }
    let currentness = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_direct_reopen_currentness_projection AS currentness
         WHERE currentness.workspace_id = ? AND currentness.reopen_receipt_id = ?
           AND currentness.project_path = ? AND currentness.selected_path = ?
           AND currentness.from_generation = ? AND currentness.to_generation = ?
           AND currentness.affected_review_currentness = 'invalidated'
           AND currentness.retained_sibling_currentness = 'current'
           AND currentness.project_generation_currentness = 'invalidated'
           AND currentness.publication_currentness = 'invalidated'
           AND (
               (
                   currentness.selected_document_currentness = 'current'
                   AND currentness.last_event_sequence = ?
               )
               OR (
                   currentness.selected_document_currentness = 'closed'
                   AND currentness.last_event_sequence > ?
                   AND EXISTS (
                       SELECT 1 FROM coordination_lifecycle_decisions AS lifecycle
                       WHERE lifecycle.workspace_id = currentness.workspace_id
                         AND lifecycle.project_path = currentness.project_path
                         AND lifecycle.from_stage = 'authorized_publication'
                         AND lifecycle.to_stage = 'complete'
                         AND lifecycle.recorded_sequence = currentness.last_event_sequence
                   )
               )
           )",
        vec![
            workspace,
            receipt_id,
            Value::Text(event.receipt.result().project_path.clone()),
            Value::Text(event.receipt.result().path.clone()),
            Value::Integer(to_i64(event.receipt.result().from_generation)?),
            Value::Integer(to_i64(event.receipt.result().to_generation)?),
            Value::Integer(to_i64(event.sequence)?),
            Value::Integer(to_i64(event.sequence)?),
        ],
    )
    .await?;
    if currentness != 1 {
        return Err(corrupt(
            event.sequence,
            "direct reopen authority and projection differ",
        ));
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
        let DirectReopenEnvelope::DirectReopened {
            receipt,
            replacement_actions,
            apply_lifecycle,
            opened_stage: _,
            sequence_reopen,
        } = envelope;
        validate_receipt(&receipt, sequence)?;
        validate_sequence_reopen_presence(&receipt, sequence_reopen.as_deref(), sequence)?;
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
        validate_stored_closure_authority(
            connection,
            &workspace_id,
            &receipt,
            &replacement_actions,
            apply_lifecycle,
            sequence,
        )
        .await?;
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

fn validate_sequence_reopen_presence(
    receipt: &StoredReopenReceipt,
    sequence_reopen: Option<&SequenceReopenedEvent>,
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    match (receipt.command().path().kind(), sequence_reopen) {
        (EntityKind::Sequence, Some(reopen))
            if reopen.sequence_path == *receipt.command().path()
                && reopen.from_generation == receipt.result().from_generation
                && reopen.to_generation == receipt.result().to_generation =>
        {
            Ok(())
        }
        (EntityKind::Sequence, _) => Err(corrupt(
            sequence,
            "sequence direct reopen lost its linked sequence authority",
        )),
        (_, None) => Ok(()),
        (_, Some(_)) => Err(corrupt(
            sequence,
            "non-sequence direct reopen carries sequence authority",
        )),
    }
}

pub(super) async fn validate_for_append(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
) -> Result<(), CoordinationStoreError> {
    let next_sequence = scalar_u64(
        connection,
        "SELECT COALESCE(MAX(sequence), 0) + 1 FROM coordination_role_events",
        Vec::new(),
    )
    .await?;
    validate_receipt(receipt, next_sequence)?;
    validate_current_authority(connection, workspace_id, receipt, next_sequence).await?;
    validate_historical_closure_authority(connection, workspace_id, receipt, next_sequence).await
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct HistoricalActionBasis {
    path: String,
    generation: u64,
    action_id: String,
    state: String,
    lifecycle_stage: String,
    action_kind: String,
    receipt_id: Option<String>,
}

async fn validate_historical_closure_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    validate_current_authority(connection, workspace_id, receipt, event_sequence).await?;
    validate_historical_workspace_cursor(connection, workspace_id, receipt, event_sequence).await?;
    validate_historical_document_generations(connection, workspace_id, receipt, event_sequence)
        .await?;

    let expected_actions = historical_affected_actions(connection, workspace_id, receipt).await?;
    if expected_actions.len() != receipt.result().invalidated_reviews.len()
        || expected_actions.len() != receipt.result().reseeded_actions.len()
    {
        return Err(corrupt(
            event_sequence,
            "direct reopen historical closure authority has missing or extra actions",
        ));
    }

    let mut observed_invalidated = receipt
        .result()
        .invalidated_reviews
        .iter()
        .map(|row| {
            Ok((
                row.path.clone(),
                row.action_generation,
                row.action_id.clone(),
                enum_text(&row.prior_state)?,
                row.receipt_id.clone(),
            ))
        })
        .collect::<Result<Vec<_>, CoordinationStoreError>>()?;
    observed_invalidated.sort();
    let mut expected_invalidated = expected_actions
        .iter()
        .map(|action| {
            (
                action.path.clone(),
                action.generation,
                action.action_id.clone(),
                action.state.clone(),
                action.receipt_id.clone(),
            )
        })
        .collect::<Vec<_>>();
    expected_invalidated.sort();
    if observed_invalidated != expected_invalidated {
        return Err(corrupt(
            event_sequence,
            "direct reopen historical closure authority differs from invalidated actions",
        ));
    }

    let mut reserved_generations = BTreeMap::<(String, String), u64>::new();
    let mut expected_reseeded = Vec::with_capacity(expected_actions.len());
    for action in &expected_actions {
        let key = (action.path.clone(), action.action_kind.clone());
        let generation = if let Some(previous) = reserved_generations.get(&key) {
            previous.checked_add(1).ok_or_else(|| {
                corrupt(event_sequence, "direct reopen action generation overflow")
            })?
        } else {
            let current = scalar_u64(
                connection,
                "SELECT COALESCE(MAX(generation), 0)
                 FROM coordination_action_projection
                 WHERE workspace_id = ? AND target_path = ? AND action_kind = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(action.path.clone()),
                    Value::Text(action.action_kind.clone()),
                ],
            )
            .await?;
            current.checked_add(1).ok_or_else(|| {
                corrupt(event_sequence, "direct reopen action generation overflow")
            })?
        };
        reserved_generations.insert(key, generation);
        expected_reseeded.push((action.path.clone(), generation, Vec::<String>::new()));
    }
    expected_reseeded.sort();
    let mut observed_reseeded = receipt
        .result()
        .reseeded_actions
        .iter()
        .map(|row| {
            (
                row.path.clone(),
                row.action_generation,
                row.waits_for.clone(),
            )
        })
        .collect::<Vec<_>>();
    observed_reseeded.sort();
    if observed_reseeded != expected_reseeded {
        return Err(corrupt(
            event_sequence,
            "direct reopen historical closure authority differs from reseeded prerequisites",
        ));
    }
    for row in &receipt.result().reseeded_actions {
        let collisions = scalar_u64(
            connection,
            "SELECT (
                 SELECT COUNT(*) FROM coordination_action_projection WHERE action_id = ?
             ) + (
                 SELECT COUNT(*) FROM coordination_direct_reopen_action_projection
                 WHERE action_id = ? AND reopen_receipt_id <> ?
             )",
            vec![
                Value::Text(row.action_id.clone()),
                Value::Text(row.action_id.clone()),
                Value::Text(receipt.receipt_id().to_owned()),
            ],
        )
        .await?;
        if collisions != 0 {
            return Err(corrupt(
                event_sequence,
                format!(
                    "direct reopen reseeded action identity '{}' collides with historical authority ({collisions})",
                    row.action_id
                ),
            ));
        }
    }

    validate_project_generation_publication_basis(
        connection,
        workspace_id,
        receipt,
        &expected_actions,
        event_sequence,
    )
    .await?;
    validate_retained_siblings(connection, workspace_id, receipt, event_sequence).await
}

async fn validate_stored_closure_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    replacement_actions: &[ActionRecord],
    apply_lifecycle: bool,
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let committed_invalidations = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_action_projection AS action
         JOIN coordination_direct_reopen_review_projection AS invalidated
           ON invalidated.workspace_id = action.workspace_id
          AND invalidated.action_id = action.action_id
         WHERE invalidated.workspace_id = ?
           AND invalidated.reopen_receipt_id = ?
           AND action.invalidated_sequence IS NOT NULL",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(receipt.receipt_id().to_owned()),
        ],
    )
    .await?;
    if committed_invalidations == 0 {
        if apply_lifecycle || !replacement_actions.is_empty() {
            return Err(corrupt(
                event_sequence,
                "direct reopen event carries unapplied replacement action authority",
            ));
        }
        validate_historical_closure_authority(connection, workspace_id, receipt, event_sequence)
            .await
    } else if committed_invalidations
        == u64::try_from(receipt.result().invalidated_reviews.len())
            .map_err(|_| corrupt(event_sequence, "direct reopen closure count overflow"))?
    {
        if !apply_lifecycle {
            return Err(corrupt(
                event_sequence,
                "direct reopen committed lifecycle lacks event-point authority",
            ));
        }
        validate_committed_historical_closure_authority(
            connection,
            workspace_id,
            receipt,
            replacement_actions,
            event_sequence,
        )
        .await
    } else {
        Err(corrupt(
            event_sequence,
            "direct reopen lifecycle invalidation is partial",
        ))
    }
}

async fn validate_committed_historical_closure_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    replacement_actions: &[ActionRecord],
    event_sequence: u64,
) -> Result<(), CoordinationStoreError> {
    validate_current_authority(connection, workspace_id, receipt, event_sequence).await?;
    validate_historical_workspace_cursor(connection, workspace_id, receipt, event_sequence).await?;

    let selected = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_direct_reopen_document_projection
         WHERE workspace_id = ? AND receipt_id = ? AND ordinal = 0
           AND path = ? AND from_generation = ? AND document_generation = ?
           AND state = 'authoring' AND last_event_sequence = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(receipt.receipt_id().to_owned()),
            Value::Text(receipt.result().path.clone()),
            Value::Integer(to_i64(receipt.result().from_generation)?),
            Value::Integer(to_i64(receipt.result().to_generation)?),
            Value::Integer(to_i64(event_sequence)?),
        ],
    )
    .await?;
    if selected != 1 {
        return Err(corrupt(
            event_sequence,
            "direct reopen committed document authority is missing",
        ));
    }

    for invalidated in &receipt.result().invalidated_reviews {
        let action_count = scalar_u64(
            connection,
            "SELECT COUNT(*) FROM coordination_action_projection
             WHERE workspace_id = ? AND action_id = ? AND target_path = ?
               AND generation = ? AND invalidated_sequence IS NOT NULL",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(invalidated.action_id.clone()),
                Value::Text(invalidated.path.clone()),
                Value::Integer(to_i64(invalidated.action_generation)?),
            ],
        )
        .await?;
        if action_count != 1 {
            return Err(corrupt(
                event_sequence,
                "direct reopen committed invalidation authority is missing",
            ));
        }
        if let Some(receipt_id) = &invalidated.receipt_id {
            let review_count = scalar_u64(
                connection,
                "SELECT COUNT(*) FROM coordination_review_receipt_projection
                 WHERE workspace_id = ? AND receipt_id = ? AND action_id = ?
                   AND review_path = ? AND current = 0",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(receipt_id.clone()),
                    Value::Text(invalidated.action_id.clone()),
                    Value::Text(invalidated.path.clone()),
                ],
            )
            .await?;
            if review_count != 1 {
                return Err(corrupt(
                    event_sequence,
                    "direct reopen committed review invalidation authority is missing",
                ));
            }
        }
    }
    if replacement_actions.len() != receipt.result().reseeded_actions.len() {
        return Err(corrupt(
            event_sequence,
            "direct reopen event-point replacement action census differs",
        ));
    }
    let replacement_ids = replacement_actions
        .iter()
        .map(|action| action.action_id.as_str())
        .collect::<BTreeSet<_>>();
    if replacement_ids.len() != replacement_actions.len() {
        return Err(corrupt(
            event_sequence,
            "direct reopen event-point replacement action identity repeats",
        ));
    }
    for invalidated in &receipt.result().invalidated_reviews {
        let reseeded_id = direct_reseed_action_id(receipt.command(), &invalidated.action_id);
        let reseeded = receipt
            .result()
            .reseeded_actions
            .iter()
            .find(|row| row.action_id == reseeded_id)
            .ok_or_else(|| {
                corrupt(
                    event_sequence,
                    "direct reopen receipt omits deterministic reseed lineage",
                )
            })?;
        if !reseeded.waits_for.is_empty() {
            return Err(corrupt(
                event_sequence,
                "direct reopen event-point reseed freezes later prerequisites",
            ));
        }
        let replacement = replacement_actions
            .iter()
            .find(|action| action.action_id == reseeded.action_id)
            .ok_or_else(|| {
                corrupt(
                    event_sequence,
                    "direct reopen event-point replacement action is missing",
                )
            })?;
        let original = super::lifecycle::read_action(connection, &invalidated.action_id)
            .await
            .map_err(|error| {
                corrupt(
                    event_sequence,
                    format!("direct reopen original action authority is invalid: {error}"),
                )
            })?;
        let mut expected = original;
        expected.action_id.clone_from(&reseeded.action_id);
        expected.generation = reseeded.action_generation;
        expected.state = StoredAssignmentState::Pending;
        expected.assignment_id = None;
        if replacement != &expected || replacement.target_path.to_string() != reseeded.path {
            return Err(corrupt(
                event_sequence,
                "direct reopen event-point replacement differs from immutable lineage",
            ));
        }
        let current = super::lifecycle::read_action(connection, &reseeded.action_id)
            .await
            .map_err(|error| {
                corrupt(
                    event_sequence,
                    format!("direct reopen replacement action authority is invalid: {error}"),
                )
            })?;
        if !same_reseed_lineage(replacement, &current) {
            return Err(corrupt(
                event_sequence,
                "direct reopen replacement action lineage was substituted",
            ));
        }
    }
    Ok(())
}

fn same_reseed_lineage(event_point: &ActionRecord, current: &ActionRecord) -> bool {
    event_point.action_id == current.action_id
        && event_point.workspace_id == current.workspace_id
        && event_point.project_path == current.project_path
        && event_point.target_path == current.target_path
        && event_point.generation == current.generation
        && event_point.role == current.role
        && event_point.action == current.action
        && event_point.stage == current.stage
        && event_point.precedence == current.precedence
        && event_point.planning_snapshot_id == current.planning_snapshot_id
        && event_point.planning_snapshot_digest == current.planning_snapshot_digest
}

async fn validate_historical_workspace_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let mut historical = connection
        .sql_query(
            "SELECT historical_allocation_cursor
             FROM coordination_role_events
             WHERE sequence = ? AND workspace_id = ?
               AND command_kind = 'direct_reopened'
             LIMIT 2",
            vec![
                Value::Integer(to_i64(sequence)?),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    let cursor = if let Some(row) = historical.next().await? {
        let cursor = from_i64(row.get::<i64>(0)?, sequence)?;
        if historical.next().await?.is_some() {
            return Err(corrupt(
                sequence,
                "direct reopen historical allocation authority is ambiguous",
            ));
        }
        cursor
    } else {
        scalar_u64(
            connection,
            "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?
    };
    if cursor != receipt.result().workspace_cursor {
        return Err(corrupt(
            sequence,
            "direct reopen historical closure authority has a stale workspace cursor",
        ));
    }
    Ok(())
}

async fn validate_historical_document_generations(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let mut documents = receipt
        .result()
        .opened_reconciliation
        .iter()
        .map(|row| (row.path.clone(), row.document_generation))
        .collect::<Vec<_>>();
    documents.push((
        receipt.result().path.clone(),
        receipt.result().from_generation,
    ));
    for (path, generation) in documents {
        let document_count = scalar_u64(
            connection,
            "SELECT COUNT(*)
             FROM coordination_document_projection AS document
             JOIN coordination_entity_projection AS entity
               ON entity.entity_id = document.entity_id
              AND entity.workspace_id = document.workspace_id
             WHERE document.workspace_id = ? AND entity.canonical_path = ?
               AND entity.archived = 0",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.clone()),
            ],
        )
        .await?;
        if document_count != 1 {
            return Err(corrupt(
                sequence,
                "direct reopen historical closure authority has a missing document",
            ));
        }
        let prior_reclosed_generation = scalar_u64(
            connection,
            "SELECT COUNT(*)
             FROM coordination_direct_reopen_currentness_projection
             WHERE workspace_id = ? AND selected_path = ? AND to_generation = ?
               AND selected_document_currentness = 'closed'
               AND last_event_sequence < ?",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.clone()),
                Value::Integer(to_i64(generation)?),
                Value::Integer(to_i64(sequence)?),
            ],
        )
        .await?;
        let review_generation = scalar_u64(
            connection,
            "SELECT COUNT(*)
             FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND review_path = ? AND review_generation = ?
               AND disposition = 'accepted'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.clone()),
                Value::Integer(to_i64(generation)?),
            ],
        )
        .await?;
        let sequence_generation = if review_generation == 0 && prior_reclosed_generation == 0 {
            scalar_u64(
                connection,
                "SELECT COUNT(*)
                 FROM coordination_sequence_candidate_projection
                 WHERE workspace_id = ? AND sequence_path = ? AND generation = ?
                   AND review_status = 'accepted'",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path),
                    Value::Integer(to_i64(generation)?),
                ],
            )
            .await?
        } else {
            0
        };
        if prior_reclosed_generation + review_generation + sequence_generation != 1 {
            return Err(corrupt(
                sequence,
                "direct reopen historical closure authority has a substituted document generation",
            ));
        }
    }
    Ok(())
}

async fn historical_affected_actions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
) -> Result<Vec<HistoricalActionBasis>, CoordinationStoreError> {
    let paths = receipt
        .result()
        .invalidated_reviews
        .iter()
        .map(|row| row.path.clone())
        .collect::<BTreeSet<_>>();
    let affected_stages = active_workflow()
        .expect("store startup validates the active workflow")
        .stages()
        .iter()
        .filter(|stage| {
            !matches!(
                stage.invalidation_class,
                InvalidationClass::None | InvalidationClass::Planning
            )
        })
        .map(|stage| stage.stage().as_str())
        .collect::<BTreeSet<_>>();
    let mut rows = connection
        .sql_query(
            "SELECT action.target_path, action.generation, action.action_id,
                    action.state, action.lifecycle_stage, action.action_kind,
                    receipt.receipt_id
             FROM coordination_action_projection AS action
             LEFT JOIN coordination_review_receipt_projection AS receipt
               ON receipt.workspace_id = action.workspace_id
              AND receipt.action_id = action.action_id
              AND receipt.disposition = 'accepted' AND receipt.current = 1
             WHERE action.workspace_id = ? AND action.invalidated_sequence IS NULL
             ORDER BY action.target_path, action.generation, action.action_id",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut actions = Vec::new();
    while let Some(row) = rows.next().await? {
        let path = row.get::<String>(0)?;
        if !paths.contains(&path) {
            continue;
        }
        let lifecycle_stage = row.get::<String>(4)?;
        if !affected_stages.contains(lifecycle_stage.as_str()) {
            continue;
        }
        let action_id = row.get::<String>(2)?;
        let generation = from_i64(row.get::<i64>(1)?, 0)?;
        actions.push(HistoricalActionBasis {
            path,
            generation,
            action_id,
            state: row.get::<String>(3)?,
            lifecycle_stage,
            action_kind: row.get::<String>(5)?,
            receipt_id: row.get::<Option<String>>(6)?,
        });
    }
    Ok(actions)
}

async fn validate_project_generation_publication_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    actions: &[HistoricalActionBasis],
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    for (stage, kind) in [
        ("generated_planning_snapshot", "generate"),
        ("authorized_publication", "publish"),
    ] {
        let matching = actions
            .iter()
            .filter(|action| {
                action.path == receipt.result().project_path
                    && action.lifecycle_stage == stage
                    && action.action_kind == kind
                    && action.state == "accepted"
            })
            .count();
        if matching != 1 {
            return Err(corrupt(
                sequence,
                "direct reopen historical closure authority lacks exact project generation/publication authority",
            ));
        }
    }
    let git_basis_count = scalar_u64(
        connection,
        "SELECT COUNT(*)
         FROM coordination_boundary_review_basis_projection AS basis
         JOIN coordination_review_receipt_projection AS receipt
           ON receipt.workspace_id = basis.workspace_id
          AND receipt.review_path = basis.review_path
          AND receipt.review_generation = basis.review_generation
          AND receipt.action_id = basis.action_id
         WHERE basis.workspace_id = ? AND basis.review_path = ?
           AND receipt.disposition = 'accepted' AND receipt.current = 1
           AND length(basis.git_evidence_digest) = 71",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(receipt.result().project_path.clone()),
        ],
    )
    .await?;
    if git_basis_count != 1 {
        return Err(corrupt(
            sequence,
            "direct reopen historical closure authority lacks exact Git/publication basis",
        ));
    }
    Ok(())
}

async fn validate_retained_siblings(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    receipt: &StoredReopenReceipt,
    sequence: u64,
) -> Result<(), CoordinationStoreError> {
    let paths = receipt
        .result()
        .invalidated_reviews
        .iter()
        .map(|row| row.path.clone())
        .collect::<BTreeSet<_>>();
    let mut rows = connection
        .sql_query(
            "SELECT review_path FROM coordination_review_receipt_projection
             WHERE workspace_id = ? AND disposition = 'accepted' AND current = 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let mut retained = 0_u64;
    while let Some(row) = rows.next().await? {
        if !paths.contains(&row.get::<String>(0)?) {
            retained = retained
                .checked_add(1)
                .ok_or_else(|| corrupt(sequence, "retained sibling count overflow"))?;
        }
    }
    if retained != receipt.result().retained_sibling_receipt_count {
        return Err(corrupt(
            sequence,
            "direct reopen historical closure authority has a substituted retained-sibling count",
        ));
    }
    Ok(())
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
        || row.get::<String>(3)? != DirectReopenReceiptLookup::for_receipt(receipt).digest()?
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

#[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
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
