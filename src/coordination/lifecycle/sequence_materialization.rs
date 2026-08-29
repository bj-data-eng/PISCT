use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::{
    LifecycleError, RoleEventPayload, append_role_event_with_id_in_transaction,
    sequence_availability::{
        PredecessorPublicationReceipt, SequenceAvailability, SequenceMaterializationBasis,
        derive_sequence_availability,
    },
};
use crate::coordination::{
    domain::{
        DocumentId, EntityId, EventId, FrozenWorkspaceAuthority, WorkspaceAllocationCursor,
        WorkspaceId, WorkspaceProvenanceKey,
    },
    path::{EntityKind, HierarchyPath},
    planning_store::insert_entity_document,
    review_graph::{
        CycleMaterializationFact, MaterializationPredecessor, ReviewGraphFact, ReviewGraphMutation,
    },
    review_graph_storage,
    role::{
        CoordinatorCreateReference,
        control_contract::{
            CoordinatorCreateRequest, CycleMaterializedKind, CycleMaterializedOperation,
            CycleMaterializedReceipt, MAX_PUBLIC_PAYLOAD_BYTES, PredecessorPublicationInput,
        },
    },
    sha256,
    store::CoordinationStore,
    transaction_boundary::{
        MutationClassification, MutationProcedure, StoreSql as _, begin_mutation,
    },
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct AuthoredCycleMaterialization {
    pub(in crate::coordination) actor_workspace: WorkspaceProvenanceKey,
    pub(in crate::coordination) path: HierarchyPath,
    pub(in crate::coordination) expected_workspace_cursor: WorkspaceAllocationCursor,
    pub(in crate::coordination) authorization: CoordinatorCreateReference,
    pub(in crate::coordination) sequence_path: HierarchyPath,
    pub(in crate::coordination) sequence_generation: u64,
    pub(in crate::coordination) sequence_digest: String,
    pub(in crate::coordination) predecessor_publications: Vec<PredecessorPublicationInput>,
    pub(in crate::coordination) availability_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct CycleMaterializedEvent {
    pub(in crate::coordination) command: AuthoredCycleMaterialization,
    actor: FrozenWorkspaceAuthority,
    target: FrozenWorkspaceAuthority,
    parent_entity_id: EntityId,
    entity_id: EntityId,
    document_id: DocumentId,
    title: crate::coordination::domain::Title,
    result: CycleMaterializedReceipt,
}

impl CycleMaterializedEvent {
    pub(super) const fn workspace_cursor(&self) -> u64 {
        self.result.workspace_cursor
    }
}

impl CoordinationStore {
    pub(in crate::coordination) async fn materialize_cycle(
        &self,
        command: AuthoredCycleMaterialization,
        actor: FrozenWorkspaceAuthority,
        target: FrozenWorkspaceAuthority,
    ) -> Result<CycleMaterializedReceipt, LifecycleError> {
        let prepared_result = preflight_materialization(&command, &actor, &target)?;
        let _planning_transition = self.planning_transition_guard().await;
        let _writer = self.writer.lock().await;

        let mut connection = self.database.connect()?;
        let transaction = begin_mutation(
            &mut connection,
            MutationProcedure::MaterializeCycle,
            MutationClassification::LifecycleCycleMaterialized,
        )
        .await?;
        let attempt =
            materialize_in_transaction(&transaction, command, actor, target, prepared_result).await;
        match attempt {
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
}

async fn exact_receipt(
    connection: &Connection,
    command: &AuthoredCycleMaterialization,
    actor: &FrozenWorkspaceAuthority,
    target: &FrozenWorkspaceAuthority,
) -> Result<Option<CycleMaterializedReceipt>, LifecycleError> {
    super::decode_role_events_in_transaction(connection).await?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_sequence, workspace_id,
                    historical_allocation_cursor, historical_allocation_source,
                    historical_allocation_event_sequence,
                    command_digest, command_json, payload_json
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
               AND subject_path = ?
             ORDER BY sequence",
            vec![
                Value::Text(target.workspace_id.to_string()),
                Value::Text(command.path.to_string()),
            ],
        )
        .await?;
    let mut receipt = None;
    while let Some(row) = rows.next().await? {
        let event_sequence = u64::try_from(row.get::<i64>(0)?)
            .map_err(|_| LifecycleError::Corrupt("negative role event sequence".into()))?;
        let event_id = EventId::parse(row.get::<String>(1)?)?;
        let workspace_sequence = u64::try_from(row.get::<i64>(2)?)
            .map_err(|_| LifecycleError::Corrupt("negative role workspace sequence".into()))?;
        let workspace_id = WorkspaceId::parse(row.get::<String>(3)?)?;
        let historical_allocation_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(4)?)?;
        let historical_allocation_source = row.get::<String>(5)?;
        let historical_allocation_event_sequence = super::from_i64(row.get::<i64>(6)?)?;
        let command_digest = row.get::<String>(7)?;
        let command_json = row.get::<String>(8)?;
        let payload_json = row.get::<String>(9)?;
        let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
        let RoleEventPayload::CycleMaterialized { materialization } = payload else {
            return Err(LifecycleError::Corrupt(
                "cycle materialization ledger kind has the wrong payload".into(),
            ));
        };
        let canonical_command = serde_json::to_string(&materialization.command)?;
        if canonical_command != command_json
            || sha256::digest_hex(command_json.as_bytes()) != command_digest
            || serde_json::to_string(&RoleEventPayload::CycleMaterialized {
                materialization: materialization.clone(),
            })? != payload_json
        {
            return Err(LifecycleError::Corrupt(
                "cycle materialization role event is not canonical".into(),
            ));
        }
        validate_materialization_event(&workspace_id, &materialization)?;
        validate_causal_allocation_authority(
            connection,
            &workspace_id,
            event_sequence,
            historical_allocation_cursor,
            &historical_allocation_source,
            historical_allocation_event_sequence,
            &materialization,
        )
        .await?;
        validate_current_materialization_projection(
            connection,
            &workspace_id,
            &materialization,
            &event_id,
            event_sequence,
            workspace_sequence,
        )
        .await?;
        if materialization.command == *command
            && materialization.actor == *actor
            && materialization.target == *target
            && receipt.replace(materialization.result.clone()).is_some()
        {
            return Err(LifecycleError::Corrupt(
                "cycle materialization has duplicate exact receipts".into(),
            ));
        }
    }
    Ok(receipt)
}

pub(in crate::coordination) async fn validate_historical_materialization_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    cycle_path: &HierarchyPath,
    cycle_generation: u64,
    expected_basis: &SequenceMaterializationBasis,
) -> Result<(), LifecycleError> {
    validate_historical_materialization_authority_with_scope(
        connection,
        workspace_id,
        cycle_path,
        cycle_generation,
        expected_basis,
        MaterializationValidationScope::LedgerAndProjection,
    )
    .await
}

pub(in crate::coordination) async fn validate_sequence_reopen_materialization_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    cycle_path: &HierarchyPath,
    cycle_generation: u64,
    expected_basis: &SequenceMaterializationBasis,
    expected_event_sequence: u64,
) -> Result<(), LifecycleError> {
    validate_historical_materialization_authority(
        connection,
        workspace_id,
        cycle_path,
        cycle_generation,
        expected_basis,
    )
    .await?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
               AND subject_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(cycle_path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt(
            "sequence reopen materialization has no immutable event sequence".into(),
        )
    })?;
    let event_sequence = u64::try_from(row.get::<i64>(0)?)
        .map_err(|_| LifecycleError::Corrupt("negative role event sequence".into()))?;
    if rows.next().await?.is_some() || event_sequence != expected_event_sequence {
        return Err(LifecycleError::Corrupt(
            "sequence reopen materialization event sequence diverges".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MaterializationValidationScope {
    #[cfg(test)]
    LedgerOnly,
    LedgerAndProjection,
}

async fn validate_historical_materialization_authority_with_scope(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    cycle_path: &HierarchyPath,
    cycle_generation: u64,
    expected_basis: &SequenceMaterializationBasis,
    scope: MaterializationValidationScope,
) -> Result<(), LifecycleError> {
    super::decode_role_events_in_transaction(connection).await?;
    let mut rows = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_sequence, workspace_id,
                    historical_allocation_cursor, historical_allocation_source,
                    historical_allocation_event_sequence,
                    command_digest, command_json, payload_json
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
               AND subject_path = ?
             ORDER BY sequence LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(cycle_path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt(
            "materialized predecessor has no immutable materialization event".into(),
        )
    })?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "materialized predecessor has duplicate materialization events".into(),
        ));
    }
    let event_sequence = u64::try_from(row.get::<i64>(0)?)
        .map_err(|_| LifecycleError::Corrupt("negative role event sequence".into()))?;
    let event_id = EventId::parse(row.get::<String>(1)?)?;
    let workspace_sequence = u64::try_from(row.get::<i64>(2)?)
        .map_err(|_| LifecycleError::Corrupt("negative role workspace sequence".into()))?;
    let stored_workspace_id = WorkspaceId::parse(row.get::<String>(3)?)?;
    let historical_allocation_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(4)?)?;
    let historical_allocation_source = row.get::<String>(5)?;
    let historical_allocation_event_sequence = super::from_i64(row.get::<i64>(6)?)?;
    let command_digest = row.get::<String>(7)?;
    let command_json = row.get::<String>(8)?;
    let payload_json = row.get::<String>(9)?;
    let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
    let RoleEventPayload::CycleMaterialized { materialization } = payload else {
        return Err(LifecycleError::Corrupt(
            "cycle materialization ledger kind has the wrong payload".into(),
        ));
    };
    let canonical_command = serde_json::to_string(&materialization.command)?;
    let canonical_payload = serde_json::to_string(&RoleEventPayload::CycleMaterialized {
        materialization: materialization.clone(),
    })?;
    if stored_workspace_id != *workspace_id
        || canonical_command != command_json
        || sha256::digest_hex(command_json.as_bytes()) != command_digest
        || canonical_payload != payload_json
        || materialization.command.path != *cycle_path
        || materialization.result.generation != cycle_generation
        || materialization_basis(&materialization.command) != *expected_basis
    {
        return Err(LifecycleError::Corrupt(
            "historical cycle materialization event authority diverges".into(),
        ));
    }
    validate_materialization_event(workspace_id, &materialization)?;
    validate_causal_allocation_authority(
        connection,
        workspace_id,
        event_sequence,
        historical_allocation_cursor,
        &historical_allocation_source,
        historical_allocation_event_sequence,
        &materialization,
    )
    .await?;
    if scope == MaterializationValidationScope::LedgerAndProjection {
        validate_historical_materialization_projection(
            connection,
            workspace_id,
            &materialization,
            &event_id,
            event_sequence,
            workspace_sequence,
        )
        .await?;
    }
    Ok(())
}

pub(in crate::coordination) async fn validate_relational_materialization_ledger_read_only(
    connection: &Connection,
) -> Result<(), crate::coordination::store::CoordinationStoreError> {
    validate_materialization_ledger_read_only(
        connection,
        MaterializationValidationScope::LedgerAndProjection,
    )
    .await
}

#[cfg(test)]
pub(in crate::coordination) async fn validate_rebuild_materialization_ledger_read_only(
    connection: &Connection,
) -> Result<(), crate::coordination::store::CoordinationStoreError> {
    validate_materialization_ledger_read_only(
        connection,
        MaterializationValidationScope::LedgerOnly,
    )
    .await
}

async fn validate_materialization_ledger_read_only(
    connection: &Connection,
    scope: MaterializationValidationScope,
) -> Result<(), crate::coordination::store::CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, workspace_id, subject_path, payload_json
             FROM coordination_role_events
             WHERE command_kind = 'cycle_materialized'
             ORDER BY sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?).unwrap_or(0);
        let validation = async {
            let workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
            let cycle_path = HierarchyPath::parse(&row.get::<String>(2)?)?;
            let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(3)?)?;
            let RoleEventPayload::CycleMaterialized { materialization } = payload else {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization ledger kind has the wrong payload".into(),
                ));
            };
            validate_historical_materialization_authority_with_scope(
                connection,
                &workspace_id,
                &cycle_path,
                materialization.result.generation,
                &materialization_basis(&materialization.command),
                scope,
            )
            .await
        }
        .await;
        if let Err(error) = validation {
            return Err(
                crate::coordination::store::CoordinationStoreError::CorruptLedger {
                    sequence,
                    reason: error.to_string(),
                },
            );
        }
    }
    Ok(())
}

async fn validate_causal_allocation_authority(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    role_event_sequence: u64,
    cached_cursor: WorkspaceAllocationCursor,
    source: &str,
    allocation_event_sequence: u64,
    event: &CycleMaterializedEvent,
) -> Result<(), LifecycleError> {
    let source = super::HistoricalAllocationSource::parse(source)?;
    let sequence_value = Value::Integer(super::to_i64(allocation_event_sequence)?);
    let workspace_value = Value::Text(workspace_id.to_string());
    let derived_cursor = match source {
        super::HistoricalAllocationSource::Core => {
            let mut rows = connection
                .sql_query(
                    "SELECT event_id, incarnation, allocation_cursor
                     FROM coordination_events
                     WHERE sequence = ? AND workspace_id = ?
                       AND allocation_cursor IS NOT NULL LIMIT 2",
                    vec![sequence_value, workspace_value],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "cycle materialization core allocation authority is missing".into(),
                )
            })?;
            let event_id = row.get::<String>(0)?;
            let incarnation = row.get::<String>(1)?;
            let cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(2)?)?;
            if rows.next().await?.is_some() || incarnation != event.target.incarnation.to_string() {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization core allocation authority diverges".into(),
                ));
            }
            super::allocation_history_cursor_for_event(
                connection,
                workspace_id,
                &incarnation,
                &event_id,
                cursor,
            )
            .await?;
            cursor
        }
        super::HistoricalAllocationSource::Sequence => {
            if allocation_event_sequence > role_event_sequence {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization sequence allocation occurs after its role event".into(),
                ));
            }
            let mut rows = connection
                .sql_query(
                    "SELECT event_id, json_extract(fact_json, '$.workspace_cursor')
                     FROM coordination_sequence_events
                     WHERE sequence = ? AND workspace_id = ? AND kind = 'edited'
                       AND json_array_length(fact_json, '$.allocated_paths') > 0
                     LIMIT 2",
                    vec![sequence_value, workspace_value],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "cycle materialization sequence allocation authority is missing".into(),
                )
            })?;
            let event_id = row.get::<String>(0)?;
            let cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(1)?)?;
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization sequence allocation authority is ambiguous".into(),
                ));
            }
            super::allocation_history_cursor_for_event(
                connection,
                workspace_id,
                &event.target.incarnation.to_string(),
                &event_id,
                cursor,
            )
            .await?;
            cursor
        }
        super::HistoricalAllocationSource::Materialization => {
            if allocation_event_sequence >= role_event_sequence {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization allocation does not precede its role event".into(),
                ));
            }
            let mut rows = connection
                .sql_query(
                    "SELECT payload_json FROM coordination_role_events
                     WHERE sequence = ? AND workspace_id = ?
                       AND command_kind = 'cycle_materialized' LIMIT 2",
                    vec![sequence_value, workspace_value],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "cycle materialization predecessor allocation authority is missing".into(),
                )
            })?;
            let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(0)?)?;
            let RoleEventPayload::CycleMaterialized { materialization } = payload else {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization predecessor allocation has the wrong payload".into(),
                ));
            };
            if rows.next().await?.is_some() {
                return Err(LifecycleError::Corrupt(
                    "cycle materialization predecessor allocation authority is ambiguous".into(),
                ));
            }
            WorkspaceAllocationCursor::new(materialization.workspace_cursor())?
        }
    };
    if cached_cursor != derived_cursor || event.command.expected_workspace_cursor != derived_cursor
    {
        return Err(LifecycleError::Corrupt(
            "cycle materialization causal allocation authority diverges".into(),
        ));
    }
    Ok(())
}

fn canonical_materialization_receipt(
    event: &CycleMaterializedEvent,
) -> Result<CycleMaterializedReceipt, LifecycleError> {
    materialization_result(&event.command, &event.actor, &event.target)
}

fn materialization_basis(command: &AuthoredCycleMaterialization) -> SequenceMaterializationBasis {
    SequenceMaterializationBasis {
        sequence_path: command.sequence_path.to_string(),
        sequence_generation: command.sequence_generation,
        sequence_digest: command.sequence_digest.clone(),
        predecessor_publications: command
            .predecessor_publications
            .iter()
            .map(|receipt| PredecessorPublicationReceipt {
                cycle_path: receipt.cycle_path.clone(),
                cycle_generation: receipt.cycle_generation,
                publication_receipt_id: receipt.publication_receipt_id.clone(),
                remote: receipt.remote.clone(),
                remote_main_commit: receipt.remote_main_commit.clone(),
            })
            .collect(),
        availability_digest: command.availability_digest.clone(),
    }
}

fn materialization_request(command: &AuthoredCycleMaterialization) -> CoordinatorCreateRequest {
    CoordinatorCreateRequest::MaterializeCycle {
        path: command.path.to_string(),
        expected_workspace_cursor: command.expected_workspace_cursor.get(),
        authorization: command.authorization.clone(),
        sequence_path: command.sequence_path.to_string(),
        sequence_generation: command.sequence_generation,
        sequence_digest: command.sequence_digest.clone(),
        predecessor_publications: command.predecessor_publications.clone(),
        availability_digest: command.availability_digest.clone(),
    }
}

pub(in crate::coordination) fn canonical_request_bytes(
    command: &AuthoredCycleMaterialization,
) -> Result<usize, LifecycleError> {
    Ok(serde_json::to_vec(&materialization_request(command))?.len())
}

pub(in crate::coordination) fn preflight_request(
    command: &AuthoredCycleMaterialization,
) -> Result<(), LifecycleError> {
    let observed = canonical_request_bytes(command)?;
    if observed > MAX_PUBLIC_PAYLOAD_BYTES {
        return Err(LifecycleError::MaterializationRequestTooLarge {
            maximum: MAX_PUBLIC_PAYLOAD_BYTES,
            observed,
        });
    }
    Ok(())
}

fn materialization_result(
    command: &AuthoredCycleMaterialization,
    actor: &FrozenWorkspaceAuthority,
    target: &FrozenWorkspaceAuthority,
) -> Result<CycleMaterializedReceipt, LifecycleError> {
    Ok(CycleMaterializedReceipt {
        operation: CycleMaterializedOperation::CycleMaterialized,
        kind: CycleMaterializedKind::Cycle,
        path: command.path.to_string(),
        generation: 1,
        workspace_cursor: command.expected_workspace_cursor.checked_next()?.get(),
        actor_workspace: actor.provenance_key.clone(),
        target_workspace: target.provenance_key.clone(),
        sequence_path: command.sequence_path.to_string(),
        sequence_generation: command.sequence_generation,
        sequence_digest: command.sequence_digest.clone(),
        predecessor_publications: command.predecessor_publications.clone(),
        availability_digest: command.availability_digest.clone(),
    })
}

#[cfg(test)]
pub(in crate::coordination) fn materialization_result_for_test(
    command: &AuthoredCycleMaterialization,
    actor: &FrozenWorkspaceAuthority,
    target: &FrozenWorkspaceAuthority,
) -> Result<CycleMaterializedReceipt, LifecycleError> {
    materialization_result(command, actor, target)
}

#[cfg(test)]
pub(in crate::coordination) fn canonical_result_bytes(
    command: &AuthoredCycleMaterialization,
    actor: &FrozenWorkspaceAuthority,
    target: &FrozenWorkspaceAuthority,
) -> Result<usize, LifecycleError> {
    Ok(serde_json::to_vec(&materialization_result(command, actor, target)?)?.len())
}

fn preflight_materialization(
    command: &AuthoredCycleMaterialization,
    actor: &FrozenWorkspaceAuthority,
    target: &FrozenWorkspaceAuthority,
) -> Result<CycleMaterializedReceipt, LifecycleError> {
    preflight_request(command)?;
    let result = materialization_result(command, actor, target)?;
    preflight_result(&result)?;
    Ok(result)
}

pub(in crate::coordination) fn preflight_result(
    result: &CycleMaterializedReceipt,
) -> Result<(), LifecycleError> {
    let observed = serde_json::to_vec(result)?.len();
    if observed > MAX_PUBLIC_PAYLOAD_BYTES {
        return Err(LifecycleError::MaterializationResponseTooLarge {
            maximum: MAX_PUBLIC_PAYLOAD_BYTES,
            observed,
        });
    }
    Ok(())
}

async fn validate_current_materialization_authority(
    connection: &Connection,
    command: &AuthoredCycleMaterialization,
    actor: &FrozenWorkspaceAuthority,
    target: &FrozenWorkspaceAuthority,
) -> Result<(), LifecycleError> {
    validate_command_shape(command)?;
    if command.actor_workspace != actor.provenance_key {
        return Err(LifecycleError::AuthorizationDenied(
            "cycle materialization actor does not match the submitted affordance".into(),
        ));
    }
    let current_actor = super::workspace_runtime_for_provenance(connection, &actor.provenance_key)
        .await?
        .ok_or_else(|| {
            LifecycleError::AuthorizationDenied(
                "materialization actor workspace incarnation is stale".into(),
            )
        })?;
    if super::frozen_workspace(&current_actor) != *actor {
        return Err(LifecycleError::AuthorizationDenied(
            "materialization actor workspace incarnation is stale".into(),
        ));
    }
    let current_target =
        super::workspace_runtime_for_provenance(connection, &target.provenance_key)
            .await?
            .ok_or_else(|| {
                LifecycleError::AuthorizationDenied(
                    "materialization target workspace incarnation is stale".into(),
                )
            })?;
    if super::frozen_workspace(&current_target) != *target {
        return Err(LifecycleError::AuthorizationDenied(
            "materialization target workspace incarnation is stale".into(),
        ));
    }
    let project = super::project_of(&command.sequence_path);
    let binding =
        super::read_project_execution_binding(connection, &target.workspace_id, &project).await?;
    if binding.workspace_id != actor.workspace_id
        || binding.incarnation != actor.incarnation
        || binding.provenance_key != actor.provenance_key
    {
        return Err(LifecycleError::AuthorizationDenied(
            "materialization sequence project execution binding is stale or revoked".into(),
        ));
    }
    Ok(())
}

fn validate_materialization_event(
    workspace_id: &WorkspaceId,
    event: &CycleMaterializedEvent,
) -> Result<(), LifecycleError> {
    validate_command_shape(&event.command)?;
    if &event.target.workspace_id != workspace_id
        || event.actor.provenance_key != event.command.actor_workspace
        || event.actor.provenance_key
            != WorkspaceProvenanceKey::for_repository(&event.actor.canonical_repository)
        || event.target.provenance_key
            != WorkspaceProvenanceKey::for_repository(&event.target.canonical_repository)
        || event.result != canonical_materialization_receipt(event)?
    {
        return Err(LifecycleError::Corrupt(
            "cycle materialization event envelope is inconsistent".into(),
        ));
    }
    Ok(())
}

async fn materialized_entity_document_is_present(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &CycleMaterializedEvent,
) -> Result<bool, LifecycleError> {
    let mut entity_rows = connection
        .sql_query(
            "SELECT entity_id, workspace_id, kind, parent_entity_id, owner_key,
                    canonical_path, numeric_code, title
             FROM coordination_entity_projection
             WHERE entity_id = ? OR (workspace_id = ? AND canonical_path = ?)
             ORDER BY entity_id LIMIT 3",
            vec![
                Value::Text(event.entity_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(event.command.path.to_string()),
            ],
        )
        .await?;
    let Some(entity) = entity_rows.next().await? else {
        let mut document_rows = connection
            .sql_query(
                "SELECT document_id FROM coordination_document_projection
                 WHERE document_id = ? OR (workspace_id = ? AND entity_id = ?)
                 LIMIT 1",
                vec![
                    Value::Text(event.document_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(event.entity_id.to_string()),
                ],
            )
            .await?;
        if document_rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "materialized cycle document exists without its exact entity".into(),
            ));
        }
        return Ok(false);
    };
    if entity.get::<String>(0)? != event.entity_id.to_string()
        || entity.get::<String>(1)? != workspace_id.to_string()
        || entity.get::<String>(2)? != "cycle"
        || entity.get::<Option<String>>(3)? != Some(event.parent_entity_id.to_string())
        || entity.get::<String>(4)? != event.parent_entity_id.to_string()
        || entity.get::<String>(5)? != event.command.path.to_string()
        || entity.get::<i64>(6)? != i64::from(event.command.path.numeric_code().get())
        || entity.get::<String>(7)? != event.title.as_str()
        || entity_rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "materialized cycle entity identity diverges".into(),
        ));
    }

    let mut document_rows = connection
        .sql_query(
            "SELECT document_id, workspace_id, entity_id, title
             FROM coordination_document_projection
             WHERE document_id = ? OR (workspace_id = ? AND entity_id = ?)
             ORDER BY document_id LIMIT 3",
            vec![
                Value::Text(event.document_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(event.entity_id.to_string()),
            ],
        )
        .await?;
    let document = document_rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("materialized cycle entity has no document".into())
    })?;
    if document.get::<String>(0)? != event.document_id.to_string()
        || document.get::<String>(1)? != workspace_id.to_string()
        || document.get::<String>(2)? != event.entity_id.to_string()
        || document.get::<String>(3)? != event.title.as_str()
        || document_rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "materialized cycle document identity diverges".into(),
        ));
    }
    Ok(true)
}

async fn projection_rebuild_is_active(connection: &Connection) -> Result<bool, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_purge_guard
             WHERE workspace_id = 'pisct-projection-rebuild' LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

pub(in crate::coordination) async fn seed_materialized_document_for_core_replay(
    authority: &Connection,
    projection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    causal_authority_prevalidated: bool,
) -> Result<(), LifecycleError> {
    if path.kind() != EntityKind::Cycle {
        return Ok(());
    }
    let mut rows = authority
        .sql_query(
            "SELECT sequence, workspace_id, historical_allocation_cursor,
                    historical_allocation_source, historical_allocation_event_sequence,
                    command_digest, command_json, payload_json
             FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'cycle_materialized'
               AND subject_path = ?
             ORDER BY sequence LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(());
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "cycle has duplicate materialization replay authority".into(),
        ));
    }
    let event_sequence = super::from_i64(row.get::<i64>(0)?)?;
    let stored_workspace_id = WorkspaceId::parse(row.get::<String>(1)?)?;
    let historical_allocation_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(2)?)?;
    let historical_allocation_source = row.get::<String>(3)?;
    let historical_allocation_event_sequence = super::from_i64(row.get::<i64>(4)?)?;
    let command_digest = row.get::<String>(5)?;
    let command_json = row.get::<String>(6)?;
    let payload_json = row.get::<String>(7)?;
    let payload = serde_json::from_str::<RoleEventPayload>(&payload_json)?;
    let RoleEventPayload::CycleMaterialized { materialization } = payload else {
        return Err(LifecycleError::Corrupt(
            "cycle materialization replay authority has the wrong payload".into(),
        ));
    };
    let canonical_command = serde_json::to_string(&materialization.command)?;
    let canonical_payload = serde_json::to_string(&RoleEventPayload::CycleMaterialized {
        materialization: materialization.clone(),
    })?;
    if stored_workspace_id != *workspace_id
        || materialization.command.path != *path
        || canonical_command != command_json
        || sha256::digest_hex(command_json.as_bytes()) != command_digest
        || canonical_payload != payload_json
    {
        return Err(LifecycleError::Corrupt(
            "cycle materialization replay authority diverges".into(),
        ));
    }
    validate_materialization_event(workspace_id, &materialization)?;
    if !causal_authority_prevalidated {
        validate_causal_allocation_authority(
            authority,
            workspace_id,
            event_sequence,
            historical_allocation_cursor,
            &historical_allocation_source,
            historical_allocation_event_sequence,
            &materialization,
        )
        .await?;
    }
    if materialized_entity_document_is_present(projection, workspace_id, &materialization).await? {
        return Ok(());
    }
    insert_entity_document(
        projection,
        workspace_id,
        &materialization.entity_id,
        Some(&materialization.parent_entity_id),
        &materialization.document_id,
        path,
        &materialization.title,
        0,
        event_sequence,
    )
    .await?;
    Ok(())
}

async fn validate_current_materialization_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &CycleMaterializedEvent,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let mut runtime_rows = connection
        .sql_query(
            "SELECT incarnation, provenance_key, canonical_repository
             FROM coordination_workspace_runtime WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let runtime = runtime_rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("materialization workspace runtime is missing".into())
    })?;
    if runtime.get::<String>(0)? != event.target.incarnation.to_string()
        || runtime.get::<String>(1)? != event.target.provenance_key.to_string()
        || runtime.get::<String>(2)? != event.target.canonical_repository.as_str()
        || runtime_rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "materialization workspace authority diverges".into(),
        ));
    }
    let (incarnation, cursor) = current_cursor(connection, workspace_id).await?;
    if incarnation != event.target.incarnation || cursor.get() < event.result.workspace_cursor {
        return Err(LifecycleError::Corrupt(
            "materialization cursor or incarnation diverges".into(),
        ));
    }
    validate_historical_materialization_projection(
        connection,
        workspace_id,
        event,
        event_id,
        event_sequence,
        workspace_sequence,
    )
    .await
}

async fn validate_historical_materialization_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &CycleMaterializedEvent,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &event.command;
    if !materialized_entity_document_is_present(connection, workspace_id, event).await? {
        return Err(LifecycleError::Corrupt(
            "materialized cycle entity is missing".into(),
        ));
    }

    let mut allocation_rows = connection
        .sql_query(
            "SELECT owner_entity_id, entity_id, kind, numeric_code, disposition
             FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ? AND canonical_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(event.target.incarnation.to_string()),
                Value::Text(command.path.to_string()),
            ],
        )
        .await?;
    let allocation = allocation_rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("materialized cycle allocation is missing".into())
    })?;
    if allocation.get::<Option<String>>(0)?.as_deref() != Some(&event.parent_entity_id.to_string())
        || allocation.get::<String>(1)? != event.entity_id.to_string()
        || allocation.get::<String>(2)? != "cycle"
        || allocation.get::<i64>(3)? != i64::from(command.path.numeric_code().get())
        || allocation.get::<String>(4)? != "active"
        || allocation_rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "materialized cycle allocation identity diverges".into(),
        ));
    }
    let mut declaration_rows = connection
        .sql_query(
            "SELECT declaration_json, status, sequence_generation, sequence_digest,
                    materialized_cycle_generation, publication_basis_json
             FROM coordination_sequence_declaration_projection
             WHERE workspace_id = ? AND sequence_path = ? AND cycle_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(command.sequence_path.to_string()),
                Value::Text(command.path.to_string()),
            ],
        )
        .await?;
    let declaration = declaration_rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("materialized sequence declaration is missing".into())
    })?;
    let declaration_json = declaration.get::<String>(0)?;
    let stored_declaration = serde_json::from_str::<
        crate::coordination::sequence::StoredSequenceDeclaration,
    >(&declaration_json)?;
    let basis = materialization_basis(command);
    let basis_json = serde_json::to_string(&basis)?;
    if serde_json::to_string(&stored_declaration)? != declaration_json
        || stored_declaration.path != command.path.to_string()
        || stored_declaration.title != event.title.as_str()
        || declaration.get::<String>(1)? != "materialized"
        || u64::try_from(declaration.get::<i64>(2)?).ok() != Some(command.sequence_generation)
        || declaration.get::<String>(3)? != command.sequence_digest
        || declaration.get::<Option<i64>>(4)? != Some(1)
        || declaration.get::<Option<String>>(5)?.as_deref() != Some(basis_json.as_str())
        || declaration_rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "materialized sequence declaration or consumption basis diverges".into(),
        ));
    }

    let predecessors = command
        .predecessor_publications
        .iter()
        .map(|receipt| {
            MaterializationPredecessor::new(
                receipt.cycle_path.clone(),
                receipt.cycle_generation,
                receipt.publication_receipt_id.clone(),
                receipt.remote.clone(),
                receipt.remote_main_commit.clone(),
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let fact = CycleMaterializationFact::new(
        event_id.to_string(),
        command.path.to_string(),
        1,
        command.sequence_path.to_string(),
        command.sequence_generation,
        command.sequence_digest.clone(),
        predecessors,
        command.availability_digest.clone(),
        event.result.workspace_cursor,
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let mutation = ReviewGraphMutation::new(
        workspace_id.clone(),
        sha256::digest_hex(serde_json::to_string(command)?.as_bytes()),
        ReviewGraphFact::CycleMaterialized(fact),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    review_graph_storage::validate_exact_receipt_read_only(connection, &mutation).await?;

    let mut metadata_rows = connection
        .sql_query(
            "SELECT last_workspace_sequence, last_event_sequence
             FROM coordination_role_projection_metadata WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let metadata = metadata_rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("materialization role projection metadata is missing".into())
    })?;
    if u64::try_from(metadata.get::<i64>(0)?)
        .ok()
        .is_none_or(|value| value < workspace_sequence)
        || u64::try_from(metadata.get::<i64>(1)?)
            .ok()
            .is_none_or(|value| value < event_sequence)
        || metadata_rows.next().await?.is_some()
    {
        return Err(LifecycleError::Corrupt(
            "materialization role projection metadata diverges".into(),
        ));
    }
    Ok(())
}

async fn materialize_in_transaction(
    connection: &Connection,
    command: AuthoredCycleMaterialization,
    actor: FrozenWorkspaceAuthority,
    target: FrozenWorkspaceAuthority,
    prepared_result: CycleMaterializedReceipt,
) -> Result<CycleMaterializedReceipt, LifecycleError> {
    validate_current_materialization_authority(connection, &command, &actor, &target).await?;
    if let Some(receipt) = exact_receipt(connection, &command, &actor, &target).await? {
        if receipt != prepared_result {
            return Err(LifecycleError::Corrupt(
                "materialization retry receipt differs from its complete preflight".into(),
            ));
        }
        return Ok(receipt);
    }
    let workspace_id = target.workspace_id.clone();
    let availability = current_exact_availability(connection, &workspace_id, &command).await?;
    let (incarnation, current_cursor) = current_cursor(connection, &workspace_id).await?;
    if incarnation != target.incarnation {
        return Err(LifecycleError::ExecutionWorkspaceStale(
            target.provenance_key,
        ));
    }
    if current_cursor != command.expected_workspace_cursor {
        return Err(LifecycleError::StaleSequenceCursor {
            expected: command.expected_workspace_cursor.get(),
            observed: current_cursor.get(),
        });
    }
    let next_cursor = current_cursor.checked_next()?;
    let (entity_id, parent_entity_id) = reserved_cycle_identity(
        connection,
        &workspace_id,
        &incarnation.to_string(),
        &command.path,
    )
    .await?;
    let document_id = DocumentId::generate();
    let event_id = EventId::generate();
    if prepared_result.workspace_cursor != next_cursor.get() {
        return Err(LifecycleError::Corrupt(
            "materialization preflight cursor differs from the live cursor".into(),
        ));
    }
    let result = prepared_result;
    let event = CycleMaterializedEvent {
        command: command.clone(),
        actor,
        target,
        parent_entity_id,
        entity_id,
        document_id,
        title: crate::coordination::domain::Title::normalize(availability.declaration.title)?,
        result: result.clone(),
    };
    let payload = RoleEventPayload::CycleMaterialized {
        materialization: Box::new(event),
    };
    append_role_event_with_id_in_transaction(
        connection,
        &workspace_id,
        "cycle_materialized",
        &command.path,
        &command,
        &payload,
        &event_id,
    )
    .await?;
    Ok(result)
}

fn validate_command_shape(command: &AuthoredCycleMaterialization) -> Result<(), LifecycleError> {
    if command.path.kind() != EntityKind::Cycle
        || command.sequence_path.kind() != EntityKind::Sequence
        || command.path.parent().as_ref() != Some(&command.sequence_path)
        || command.authorization.project_path != command.sequence_path.to_string()
        || command.authorization.generation != command.sequence_generation
        || command.authorization.context_digest != command.sequence_digest
    {
        return Err(LifecycleError::AuthorizationDenied(
            "cycle materialization request is not the exact reviewed sequence affordance".into(),
        ));
    }
    Ok(())
}

async fn current_exact_availability(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    command: &AuthoredCycleMaterialization,
) -> Result<SequenceAvailability, LifecycleError> {
    let available =
        derive_sequence_availability(connection, workspace_id, &command.sequence_path).await?;
    let Some(current) = available
        .into_iter()
        .find(|candidate| candidate.declaration.path == command.path.to_string())
    else {
        return Err(LifecycleError::AuthorizationDenied(
            "reviewed cycle availability is stale, changed, or already consumed".into(),
        ));
    };
    let predecessors = current
        .predecessor_publications
        .iter()
        .map(|receipt| PredecessorPublicationInput {
            cycle_path: receipt.cycle_path.clone(),
            cycle_generation: receipt.cycle_generation,
            publication_receipt_id: receipt.publication_receipt_id.clone(),
            remote: receipt.remote.clone(),
            remote_main_commit: receipt.remote_main_commit.clone(),
        })
        .collect::<Vec<_>>();
    if current.sequence_generation != command.sequence_generation
        || current.sequence_digest != command.sequence_digest
        || current.availability_digest != command.availability_digest
        || predecessors != command.predecessor_publications
    {
        return Err(LifecycleError::AuthorizationDenied(
            "reviewed cycle availability basis has changed".into(),
        ));
    }
    Ok(current)
}

async fn current_cursor(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<
    (
        crate::coordination::domain::WorkspaceIncarnationId,
        WorkspaceAllocationCursor,
    ),
    LifecycleError,
> {
    let mut rows = connection
        .sql_query(
            "SELECT incarnation, cursor FROM coordination_workspace_cursor
             WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("workspace cursor is missing".into()))?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "workspace cursor is ambiguous".into(),
        ));
    }
    Ok((
        crate::coordination::domain::WorkspaceIncarnationId::parse(row.get::<String>(0)?)?,
        WorkspaceAllocationCursor::new(
            u64::try_from(row.get::<i64>(1)?)
                .map_err(|_| LifecycleError::Corrupt("workspace cursor is negative".into()))?,
        )?,
    ))
}

async fn reserved_cycle_identity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &str,
    path: &HierarchyPath,
) -> Result<(EntityId, EntityId), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, owner_entity_id FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ? AND canonical_path = ?
               AND disposition = 'active' LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_owned()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("reviewed cycle has no reserved allocation identity".into())
    })?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "reviewed cycle reserved allocation identity is inconsistent".into(),
        ));
    }
    let entity_id = EntityId::parse(row.get::<String>(0)?)?;
    let parent_entity_id = EntityId::parse(row.get::<Option<String>>(1)?.ok_or_else(|| {
        LifecycleError::Corrupt("reviewed cycle reserved allocation has no sequence parent".into())
    })?)?;
    let sequence_path = path.parent().ok_or_else(|| {
        LifecycleError::Corrupt("reviewed cycle has no sequence parent path".into())
    })?;
    let mut parent_rows = connection
        .sql_query(
            "SELECT COUNT(*) FROM coordination_entity_projection
             WHERE workspace_id = ? AND entity_id = ? AND canonical_path = ?
               AND kind = 'sequence' AND archived = 0",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(parent_entity_id.to_string()),
                Value::Text(sequence_path.to_string()),
            ],
        )
        .await?;
    let parent_count = parent_rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("sequence parent count is missing".into()))?
        .get::<i64>(0)?;
    if parent_count != 1 || parent_rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "reviewed cycle reserved parent is not the active sequence".into(),
        ));
    }
    Ok((entity_id, parent_entity_id))
}

pub(in crate::coordination) async fn apply_cycle_materialized(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &CycleMaterializedEvent,
    event_id: &EventId,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &event.command;
    validate_materialization_event(workspace_id, event)?;
    let availability = current_exact_availability(connection, workspace_id, command).await?;
    if event.title.as_str() != availability.declaration.title {
        return Err(LifecycleError::Corrupt(
            "cycle materialization title differs from reviewed declaration".into(),
        ));
    }
    let (incarnation, cursor) = current_cursor(connection, workspace_id).await?;
    if incarnation != event.target.incarnation || cursor != command.expected_workspace_cursor {
        return Err(LifecycleError::Corrupt(
            "cycle materialization replay cursor or incarnation differs".into(),
        ));
    }
    let (reserved, parent_entity_id) = reserved_cycle_identity(
        connection,
        workspace_id,
        &incarnation.to_string(),
        &command.path,
    )
    .await?;
    if reserved != event.entity_id || parent_entity_id != event.parent_entity_id {
        return Err(LifecycleError::Corrupt(
            "cycle materialization event changed the reserved identity".into(),
        ));
    }
    if materialized_entity_document_is_present(connection, workspace_id, event).await? {
        if !projection_rebuild_is_active(connection).await? {
            return Err(LifecycleError::Corrupt(
                "cycle materialization encountered an existing projection outside replay".into(),
            ));
        }
    } else {
        insert_entity_document(
            connection,
            workspace_id,
            &event.entity_id,
            Some(&event.parent_entity_id),
            &event.document_id,
            &command.path,
            &event.title,
            0,
            event_sequence,
        )
        .await?;
    }
    let next = cursor.checked_next()?;
    let affected = connection
        .sql_execute(
            "UPDATE coordination_workspace_cursor SET cursor = ?, last_event_id = ?
             WHERE workspace_id = ? AND incarnation = ? AND cursor = ?",
            vec![
                Value::Integer(next.as_sql()),
                Value::Text(event_id.to_string()),
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_string()),
                Value::Integer(cursor.as_sql()),
            ],
        )
        .await?;
    if affected != 1 {
        return Err(LifecycleError::Corrupt(
            "cycle materialization cursor did not advance exactly once".into(),
        ));
    }
    let basis = materialization_basis(command);
    if basis.predecessor_publications != availability.predecessor_publications {
        return Err(LifecycleError::Corrupt(
            "cycle materialization publication basis changed during replay".into(),
        ));
    }
    let affected = connection
        .sql_execute(
            "UPDATE coordination_sequence_declaration_projection
             SET status = 'materialized', materialized_cycle_generation = 1,
                 publication_basis_json = ?, last_event_sequence = ?
             WHERE workspace_id = ? AND sequence_path = ? AND cycle_path = ?
               AND status = 'declared' AND sequence_generation = ? AND sequence_digest = ?",
            vec![
                Value::Text(serde_json::to_string(&basis)?),
                Value::Integer(
                    i64::try_from(event_sequence)
                        .map_err(|_| LifecycleError::Corrupt("event sequence overflow".into()))?,
                ),
                Value::Text(workspace_id.to_string()),
                Value::Text(command.sequence_path.to_string()),
                Value::Text(command.path.to_string()),
                Value::Integer(
                    i64::try_from(command.sequence_generation).map_err(|_| {
                        LifecycleError::Corrupt("sequence generation overflow".into())
                    })?,
                ),
                Value::Text(command.sequence_digest.clone()),
            ],
        )
        .await?;
    if affected != 1 {
        return Err(LifecycleError::Corrupt(
            "cycle materialization did not consume one exact declaration".into(),
        ));
    }

    let predecessors = command
        .predecessor_publications
        .iter()
        .map(|receipt| {
            MaterializationPredecessor::new(
                receipt.cycle_path.clone(),
                receipt.cycle_generation,
                receipt.publication_receipt_id.clone(),
                receipt.remote.clone(),
                receipt.remote_main_commit.clone(),
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let fact = CycleMaterializationFact::new(
        event_id.to_string(),
        command.path.to_string(),
        1,
        command.sequence_path.to_string(),
        command.sequence_generation,
        command.sequence_digest.clone(),
        predecessors,
        command.availability_digest.clone(),
        next.get(),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    let request_key = sha256::digest_hex(serde_json::to_string(command)?.as_bytes());
    let mutation = ReviewGraphMutation::new(
        workspace_id.clone(),
        request_key,
        ReviewGraphFact::CycleMaterialized(fact),
    )
    .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    review_graph_storage::persist_in_transaction(connection, &mutation).await?;
    Ok(())
}
