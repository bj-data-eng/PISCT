use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::{LifecycleError, RoleEventPayload, append_role_event_with_id_in_transaction};
use crate::coordination::{
    domain::{EntityId, EventId, NormalizedCommand, WorkspaceAllocationCursor, WorkspaceId},
    path::{EntityKind, HierarchyPath, RevisionPath},
    planning_store::advance_sequence_document_generation,
    reopen_contracts::StoredReopenReceipt,
    role::SequenceEditResult,
    sequence::{
        NormalizedSequenceEdits, StoredSequenceDeclaration, StoredSequenceEdge,
        apply_authoring_edits,
    },
    store::{
        AllocationDisposition, AllocationHistoryRecord, CoordinationStore, execute_in_transaction,
        insert_allocation_history,
    },
    transaction_boundary::{
        MutationClassification, MutationProcedure, StoreSql as _, begin_mutation,
    },
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct SequenceReopenDeclaration {
    pub(in crate::coordination) declaration: StoredSequenceDeclaration,
    pub(in crate::coordination) status: String,
    pub(in crate::coordination) sequence_generation: u64,
    pub(in crate::coordination) sequence_digest: String,
    pub(in crate::coordination) materialized_cycle_generation: Option<u64>,
    pub(in crate::coordination) publication_basis_json: Option<String>,
    pub(in crate::coordination) last_event_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct SequenceReopenedEvent {
    pub(in crate::coordination) sequence_path: HierarchyPath,
    pub(in crate::coordination) from_generation: u64,
    pub(in crate::coordination) to_generation: u64,
    pub(in crate::coordination) accepted_revision_path: RevisionPath,
    pub(in crate::coordination) sequence_digest: String,
    pub(in crate::coordination) declarations: Vec<StoredSequenceDeclaration>,
    pub(in crate::coordination) edges: Vec<StoredSequenceEdge>,
    pub(in crate::coordination) declaration_states: Vec<SequenceReopenDeclaration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::coordination) struct SequenceEditedEvent {
    pub(in crate::coordination) sequence_path: HierarchyPath,
    pub(in crate::coordination) generation: u64,
    pub(in crate::coordination) workspace_cursor: WorkspaceAllocationCursor,
    pub(in crate::coordination) allocated_paths: Vec<HierarchyPath>,
    pub(in crate::coordination) allocated_entity_ids: Vec<EntityId>,
    pub(in crate::coordination) tombstoned_paths: Vec<HierarchyPath>,
    pub(in crate::coordination) declarations: Vec<StoredSequenceDeclaration>,
    pub(in crate::coordination) edges: Vec<StoredSequenceEdge>,
    pub(in crate::coordination) sequence_digest: String,
    pub(in crate::coordination) document_was_edited: bool,
}

#[derive(Debug, Serialize)]
#[serde(deny_unknown_fields)]
struct SequenceEditCommand<'a> {
    path: &'a HierarchyPath,
    expected_generation: u64,
    expected_workspace_cursor: Option<WorkspaceAllocationCursor>,
    operations: &'a NormalizedSequenceEdits,
    document_command: Option<&'a NormalizedCommand>,
}

impl CoordinationStore {
    #[expect(
        clippy::too_many_arguments,
        reason = "the atomic edit boundary retains each closed operation family"
    )]
    pub(in crate::coordination) async fn edit_sequence(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        expected_generation: u64,
        expected_workspace_cursor: Option<u64>,
        edits: NormalizedSequenceEdits,
        document_command: Option<&NormalizedCommand>,
        dependency_additions: Vec<HierarchyPath>,
        dependency_removals: Vec<HierarchyPath>,
    ) -> Result<SequenceEditResult, LifecycleError> {
        let _planning_transition = self.planning_transition_guard().await;
        self.edit_sequence_under_planning_transition(
            workspace_id,
            path,
            expected_generation,
            expected_workspace_cursor,
            edits,
            document_command,
            dependency_additions,
            dependency_removals,
        )
        .await
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the atomic edit boundary retains each closed operation family"
    )]
    pub(in crate::coordination) async fn edit_sequence_under_planning_transition(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        expected_generation: u64,
        expected_workspace_cursor: Option<u64>,
        edits: NormalizedSequenceEdits,
        document_command: Option<&NormalizedCommand>,
        dependency_additions: Vec<HierarchyPath>,
        dependency_removals: Vec<HierarchyPath>,
    ) -> Result<SequenceEditResult, LifecycleError> {
        if !dependency_additions.is_empty() || !dependency_removals.is_empty() {
            return Err(LifecycleError::InvalidDependencyEdit(
                "dependency operations are inapplicable when sequence operations are present"
                    .into(),
            ));
        }
        if path.kind() != EntityKind::Sequence {
            return Err(
                crate::coordination::sequence::SequenceModelError::InvalidSequencePath {
                    path: path.to_string(),
                }
                .into(),
            );
        }
        let declaration_count = edits.declaration_count();
        let expected_workspace_cursor = expected_workspace_cursor
            .map(WorkspaceAllocationCursor::new)
            .transpose()?;
        if (declaration_count > 0) != expected_workspace_cursor.is_some() {
            return Err(if declaration_count > 0 {
                crate::coordination::sequence::SequenceModelError::MissingExpectedWorkspaceCursor
            } else {
                crate::coordination::sequence::SequenceModelError::UnexpectedExpectedWorkspaceCursor
            }
            .into());
        }

        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = begin_mutation(
            &mut connection,
            MutationProcedure::AppendRoleEvent,
            MutationClassification::LifecycleSequenceEdited,
        )
        .await?;
        let attempt = edit_sequence_in_transaction(
            &transaction,
            workspace_id,
            path,
            expected_generation,
            expected_workspace_cursor,
            &edits,
            document_command,
        )
        .await;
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

async fn edit_sequence_in_transaction(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    expected_generation: u64,
    expected_workspace_cursor: Option<WorkspaceAllocationCursor>,
    edits: &NormalizedSequenceEdits,
    document_command: Option<&NormalizedCommand>,
) -> Result<SequenceEditResult, LifecycleError> {
    let (document_generation, sequence_entity_id) =
        sequence_document_state(connection, workspace_id, path).await?;
    if document_generation != expected_generation {
        return Err(LifecycleError::StaleGeneration {
            expected: document_generation,
            observed: expected_generation,
        });
    }
    let (incarnation, cursor) = allocation_cursor(connection, workspace_id).await?;
    if let Some(expected) = expected_workspace_cursor
        && expected != cursor
    {
        return Err(LifecycleError::StaleSequenceCursor {
            expected: expected.get(),
            observed: cursor.get(),
        });
    }

    let current = crate::coordination::sequence_storage::validated_current_graph(
        connection,
        workspace_id,
        path,
        expected_generation,
    )
    .await?;
    crate::coordination::sequence_storage::require_editable_targets(
        connection,
        workspace_id,
        path,
        edits,
    )
    .await?;
    let allocated_paths = allocate_paths(
        connection,
        workspace_id,
        &incarnation,
        path,
        &sequence_entity_id,
        edits.declaration_count(),
    )
    .await?;
    let application = apply_authoring_edits(
        path,
        current.declarations,
        current.edges,
        edits,
        &allocated_paths,
    )?;
    let generation = expected_generation
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("sequence generation overflow".into()))?;
    let final_cursor = advance_cursor(cursor, edits.declaration_count())?;
    let allocated_entity_ids = allocated_paths
        .iter()
        .map(|_| EntityId::generate())
        .collect::<Vec<_>>();
    let event = SequenceEditedEvent {
        sequence_path: path.clone(),
        generation,
        workspace_cursor: final_cursor,
        allocated_paths,
        allocated_entity_ids,
        tombstoned_paths: application.tombstoned_paths,
        declarations: application.declarations,
        edges: application.edges,
        sequence_digest: application.digest.as_str().to_owned(),
        document_was_edited: document_command.is_some(),
    };
    let (result, result_json) =
        crate::coordination::sequence_storage::canonical_sequence_edit_result(&event)?;
    if result_json.len() > 1_048_576 {
        return Err(
            crate::coordination::sequence::SequenceModelError::ResponseTooLarge {
                maximum: 1_048_576,
                observed: result_json.len(),
            }
            .into(),
        );
    }

    if let Some(command) = document_command {
        execute_in_transaction(connection, command).await?;
    }

    let event_id = EventId::generate();
    let mut allocation_cursor = cursor;
    for (allocated_path, entity_id) in event
        .allocated_paths
        .iter()
        .zip(&event.allocated_entity_ids)
    {
        allocation_cursor = allocation_cursor.checked_next()?;
        insert_allocation_history(
            connection,
            &AllocationHistoryRecord {
                workspace_id,
                incarnation: &incarnation,
                entity_id,
                parent_entity_id: Some(&sequence_entity_id),
                path: allocated_path,
                disposition: AllocationDisposition::Active,
                event_id: &event_id,
                cursor: allocation_cursor,
            },
        )
        .await?;
    }
    if final_cursor != cursor {
        let affected = connection
            .sql_execute(
                "UPDATE coordination_workspace_cursor
                 SET cursor = ?, last_event_id = ?
                 WHERE workspace_id = ? AND incarnation = ? AND cursor = ?",
                vec![
                    Value::Integer(final_cursor.as_sql()),
                    Value::Text(event_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(incarnation.to_string()),
                    Value::Integer(cursor.as_sql()),
                ],
            )
            .await?;
        if affected != 1 {
            return Err(LifecycleError::Corrupt(
                "sequence allocation cursor did not advance atomically".into(),
            ));
        }
    }
    let payload = RoleEventPayload::SequenceEdited {
        edit: Box::new(event),
    };
    append_role_event_with_id_in_transaction(
        connection,
        workspace_id,
        "sequence_edited",
        path,
        &SequenceEditCommand {
            path,
            expected_generation,
            expected_workspace_cursor,
            operations: edits,
            document_command,
        },
        &payload,
        &event_id,
    )
    .await?;
    Ok(result)
}

pub(super) async fn apply_sequence_edited(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &SequenceEditedEvent,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let (generation, sequence_entity_id) =
        sequence_document_state(connection, workspace_id, &event.sequence_path).await?;
    if event.document_was_edited {
        if generation != event.generation {
            return Err(LifecycleError::Corrupt(
                "document and sequence edit generations diverged".into(),
            ));
        }
    } else {
        let expected = generation
            .checked_add(1)
            .ok_or_else(|| LifecycleError::Corrupt("sequence generation overflow".into()))?;
        if expected != event.generation {
            return Err(LifecycleError::Corrupt(
                "sequence event generation is not the next document generation".into(),
            ));
        }
        advance_sequence_document_generation(
            connection,
            workspace_id,
            &event.sequence_path,
            generation,
            event.generation,
            event_sequence,
        )
        .await?;
    }
    restore_sequence_allocations(
        connection,
        workspace_id,
        &sequence_entity_id,
        event_id,
        event,
    )
    .await?;
    crate::coordination::sequence_storage::apply_sequence_edit(
        connection,
        workspace_id,
        event_id,
        event_sequence,
        workspace_sequence,
        event,
    )
    .await?;
    Ok(())
}

async fn restore_sequence_allocations(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_entity_id: &EntityId,
    event_id: &EventId,
    event: &SequenceEditedEvent,
) -> Result<(), LifecycleError> {
    if event.allocated_paths.len() != event.allocated_entity_ids.len() {
        return Err(LifecycleError::Corrupt(
            "sequence allocation paths and identities diverge".into(),
        ));
    }
    if event.allocated_paths.is_empty() {
        return Ok(());
    }
    let allocation_count = u64::try_from(event.allocated_paths.len())
        .map_err(|_| LifecycleError::Corrupt("sequence allocation count overflow".into()))?;
    let prior_cursor = WorkspaceAllocationCursor::new(
        event
            .workspace_cursor
            .get()
            .checked_sub(allocation_count)
            .ok_or_else(|| {
                LifecycleError::Corrupt("sequence allocation cursor underflow".into())
            })?,
    )?;
    let mut rows = connection
        .sql_query(
            "SELECT incarnation, cursor, last_event_id
             FROM coordination_workspace_cursor
             WHERE workspace_id = ? LIMIT 2",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("sequence allocation workspace cursor is missing".into())
    })?;
    let incarnation =
        crate::coordination::domain::WorkspaceIncarnationId::parse(row.get::<String>(0)?)?;
    let current_cursor = WorkspaceAllocationCursor::from_sql(row.get::<i64>(1)?)?;
    let last_event_id = row.get::<String>(2)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "sequence allocation workspace cursor is ambiguous".into(),
        ));
    }

    if current_cursor == prior_cursor {
        let mut allocation_cursor = prior_cursor;
        for (path, entity_id) in event
            .allocated_paths
            .iter()
            .zip(&event.allocated_entity_ids)
        {
            allocation_cursor = allocation_cursor.checked_next()?;
            insert_allocation_history(
                connection,
                &AllocationHistoryRecord {
                    workspace_id,
                    incarnation: &incarnation,
                    entity_id,
                    parent_entity_id: Some(sequence_entity_id),
                    path,
                    disposition: AllocationDisposition::Active,
                    event_id,
                    cursor: allocation_cursor,
                },
            )
            .await?;
        }
        let affected = connection
            .sql_execute(
                "UPDATE coordination_workspace_cursor
                 SET cursor = ?, last_event_id = ?
                 WHERE workspace_id = ? AND incarnation = ? AND cursor = ?",
                vec![
                    Value::Integer(event.workspace_cursor.as_sql()),
                    Value::Text(event_id.to_string()),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(incarnation.to_string()),
                    Value::Integer(prior_cursor.as_sql()),
                ],
            )
            .await?;
        if affected != 1 {
            return Err(LifecycleError::Corrupt(
                "sequence allocation cursor did not rebuild atomically".into(),
            ));
        }
    } else if current_cursor != event.workspace_cursor || last_event_id != event_id.to_string() {
        return Err(LifecycleError::Corrupt(
            "sequence allocation cursor diverges from its event".into(),
        ));
    }

    let mut expected_cursor = prior_cursor;
    for (path, entity_id) in event
        .allocated_paths
        .iter()
        .zip(&event.allocated_entity_ids)
    {
        expected_cursor = expected_cursor.checked_next()?;
        let mut rows = connection
            .sql_query(
                "SELECT owner_entity_id, entity_id, kind, numeric_code, disposition, cursor
                 FROM coordination_allocation_history
                 WHERE workspace_id = ? AND incarnation = ? AND event_id = ?
                   AND canonical_path = ? LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(incarnation.to_string()),
                    Value::Text(event_id.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::Corrupt("sequence allocation history is missing".into())
        })?;
        if row.get::<Option<String>>(0)?.as_deref() != Some(&sequence_entity_id.to_string())
            || row.get::<String>(1)? != entity_id.to_string()
            || row.get::<String>(2)? != "cycle"
            || row.get::<i64>(3)? != i64::from(path.numeric_code().get())
            || row.get::<String>(4)? != "active"
            || WorkspaceAllocationCursor::from_sql(row.get::<i64>(5)?)? != expected_cursor
            || rows.next().await?.is_some()
        {
            return Err(LifecycleError::Corrupt(
                "sequence allocation history diverges from its event".into(),
            ));
        }
    }
    Ok(())
}

pub(super) async fn apply_sequence_reopened(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event: &SequenceReopenedEvent,
    receipt: &StoredReopenReceipt,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let (generation, _) =
        sequence_document_state(connection, workspace_id, &event.sequence_path).await?;
    if generation != event.from_generation || event.to_generation != receipt.result().to_generation
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen document generation diverges from its receipt".into(),
        ));
    }
    advance_sequence_document_generation(
        connection,
        workspace_id,
        &event.sequence_path,
        event.from_generation,
        event.to_generation,
        event_sequence,
    )
    .await?;
    crate::coordination::sequence_storage::apply_sequence_reopen(
        connection,
        workspace_id,
        event_id,
        event_sequence,
        workspace_sequence,
        event,
        receipt,
    )
    .await
}

async fn sequence_document_state(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<(u64, EntityId), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT document.generation, entity.entity_id
             FROM coordination_document_projection document
             JOIN coordination_entity_projection entity
               ON entity.workspace_id = document.workspace_id
              AND entity.entity_id = document.entity_id
             WHERE document.workspace_id = ? AND entity.canonical_path = ? AND entity.archived = 0
             LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::UnknownScope(path.clone()))?;
    let generation = u64::try_from(row.get::<i64>(0)?)
        .map_err(|_| LifecycleError::Corrupt("negative sequence generation".into()))?;
    let entity_id = EntityId::parse(row.get::<String>(1)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "sequence document identity is ambiguous".into(),
        ));
    }
    Ok((generation, entity_id))
}

async fn allocation_cursor(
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
             WHERE workspace_id = ? LIMIT 1",
            vec![Value::Text(workspace_id.to_string())],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("workspace has no allocation cursor".into()))?;
    Ok((
        crate::coordination::domain::WorkspaceIncarnationId::parse(row.get::<String>(0)?)?,
        WorkspaceAllocationCursor::from_sql(row.get::<i64>(1)?)?,
    ))
}

async fn allocate_paths(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    incarnation: &crate::coordination::domain::WorkspaceIncarnationId,
    sequence: &HierarchyPath,
    sequence_entity_id: &EntityId,
    count: usize,
) -> Result<Vec<HierarchyPath>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT COALESCE(MAX(numeric_code), 0) FROM coordination_allocation_history
             WHERE workspace_id = ? AND incarnation = ? AND owner_key = ? AND kind = 'cycle'",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(incarnation.to_string()),
                Value::Text(sequence_entity_id.to_string()),
            ],
        )
        .await?;
    let maximum = u64::try_from(rows.next().await?.unwrap().get::<i64>(0)?)
        .map_err(|_| LifecycleError::Corrupt("negative cycle allocation code".into()))?;
    (1..=count)
        .map(|offset| {
            let offset = u64::try_from(offset)
                .map_err(|_| LifecycleError::Corrupt("allocation offset overflow".into()))?;
            let code = maximum
                .checked_add(offset)
                .ok_or_else(|| LifecycleError::Corrupt("cycle allocation code overflow".into()))?;
            sequence.child_with_code(code).map_err(LifecycleError::from)
        })
        .collect()
}

fn advance_cursor(
    mut cursor: WorkspaceAllocationCursor,
    count: usize,
) -> Result<WorkspaceAllocationCursor, LifecycleError> {
    for _ in 0..count {
        cursor = cursor.checked_next()?;
    }
    Ok(cursor)
}

#[cfg(test)]
mod tests {
    use turso::Value;

    use crate::coordination::{
        bootstrap_tests::{child_entry, project_entry, strict_packet},
        document::{
            DocumentEditBatch, DocumentEditOperation, NormalizedEditDocument, SectionContent,
            SectionKind,
        },
        domain::{Body, CanonicalRepositoryRoot, CommandId, NormalizedCommand, SectionId, Title},
        lifecycle::LifecycleError,
        path::HierarchyPath,
        role::SequenceEditInput,
        sequence::{AuthoredSequenceEdits, SequenceModelError},
        store::CoordinationStore,
        transaction_boundary::StoreSql as _,
    };

    #[tokio::test]
    async fn sequence_edit_batch_is_atomic_and_allocates_in_order() {
        let (store, workspace_id, sequence) = sequence_fixture().await;
        let cursor = store.workspace_cursor(&workspace_id).await.unwrap();
        let edits = authored_edits(vec![
            declaration("First"),
            declaration("Second"),
            edit(serde_json::json!({
                "operation": "add_predecessor",
                "cycle_path": "P09/I01/S01/C02",
                "depends_on": "P09/I01/S01/C01"
            })),
        ]);

        let receipt = store
            .edit_sequence(
                &workspace_id,
                &sequence,
                0,
                Some(cursor),
                edits,
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("atomic sequence edit");

        assert_eq!(receipt.operation, "sequence_edited");
        assert_eq!(receipt.path, sequence.to_string());
        assert_eq!(receipt.generation, 1);
        assert_eq!(receipt.workspace_cursor, cursor + 2);
        assert_eq!(
            receipt.allocated_paths,
            ["P09/I01/S01/C01", "P09/I01/S01/C02"]
        );
        assert_eq!(receipt.sequence_digest.len(), 71);
        assert!(receipt.sequence_digest.starts_with("sha256:"));

        let removed = store
            .edit_sequence(
                &workspace_id,
                &sequence,
                1,
                None,
                authored_edits(vec![edit(serde_json::json!({
                    "operation": "remove_cycle",
                    "path": "P09/I01/S01/C01"
                }))]),
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("remove current declaration");
        assert_eq!(removed.generation, 2);
        assert_eq!(removed.workspace_cursor, cursor + 2);
        assert!(removed.allocated_paths.is_empty());

        let next = store
            .edit_sequence(
                &workspace_id,
                &sequence,
                2,
                Some(cursor + 2),
                authored_edits(vec![declaration("Third")]),
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("allocate after tombstone");
        assert_eq!(next.allocated_paths, ["P09/I01/S01/C03"]);
        assert_eq!(next.workspace_cursor, cursor + 3);
    }

    #[tokio::test]
    async fn sequence_edit_stale_or_invalid_graph_writes_nothing() {
        let (store, workspace_id, sequence) = sequence_fixture().await;
        let cursor = store.workspace_cursor(&workspace_id).await.unwrap();
        let before = mutation_census(&store, &workspace_id, &sequence).await;
        let stale = store
            .edit_sequence(
                &workspace_id,
                &sequence,
                0,
                Some(cursor + 1),
                authored_edits(vec![declaration("Stale")]),
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect_err("stale allocation cursor");
        assert!(matches!(stale, LifecycleError::StaleSequenceCursor { .. }));
        assert_eq!(
            mutation_census(&store, &workspace_id, &sequence).await,
            before
        );

        store
            .edit_sequence(
                &workspace_id,
                &sequence,
                0,
                Some(cursor),
                authored_edits(vec![declaration("First"), declaration("Second")]),
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("seed declarations");
        let current = mutation_census(&store, &workspace_id, &sequence).await;
        let invalid = store
            .edit_sequence(
                &workspace_id,
                &sequence,
                1,
                None,
                authored_edits(vec![
                    edit(serde_json::json!({
                        "operation": "add_predecessor",
                        "cycle_path": "P09/I01/S01/C01",
                        "depends_on": "P09/I01/S01/C02"
                    })),
                    edit(serde_json::json!({
                        "operation": "add_predecessor",
                        "cycle_path": "P09/I01/S01/C02",
                        "depends_on": "P09/I01/S01/C01"
                    })),
                ]),
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect_err("cyclic final graph");
        assert!(matches!(
            invalid,
            LifecycleError::Sequence(SequenceModelError::Cycle)
        ));
        assert_eq!(
            mutation_census(&store, &workspace_id, &sequence).await,
            current
        );
    }

    #[tokio::test]
    async fn live_sequence_edit_rejects_missing_or_extra_projection_rows_without_writes() {
        for corruption in [
            "edge_missing",
            "edge_extra",
            "declaration_missing",
            "declaration_extra",
        ] {
            let (store, workspace_id, sequence) = sequence_fixture().await;
            let cursor = store.workspace_cursor(&workspace_id).await.unwrap();
            store
                .edit_sequence(
                    &workspace_id,
                    &sequence,
                    0,
                    Some(cursor),
                    authored_edits(vec![
                        declaration("First"),
                        declaration("Second"),
                        edit(serde_json::json!({
                            "operation": "add_predecessor",
                            "cycle_path": "P09/I01/S01/C02",
                            "depends_on": "P09/I01/S01/C01"
                        })),
                    ]),
                    None,
                    Vec::new(),
                    Vec::new(),
                )
                .await
                .expect("seed authoritative graph");

            corrupt_live_sequence_projection(&store, &workspace_id, corruption).await;
            let before = mutation_census(&store, &workspace_id, &sequence).await;
            let (expected_cursor, edits) = if corruption.starts_with("edge_") {
                (
                    None,
                    authored_edits(vec![edit(serde_json::json!({
                        "operation": "revise_cycle",
                        "path": "P09/I01/S01/C01",
                        "title": "Unrelated revision",
                        "outcome": "Outcome",
                        "repository": "pisct",
                        "specification_sections": ["P09-S09.2"],
                        "entry_conditions": ["Reviewed plan"],
                        "exit_evidence": ["Focused tests"],
                        "handoff": "Candidate"
                    }))]),
                )
            } else {
                (Some(cursor + 2), authored_edits(vec![declaration("Third")]))
            };

            let error = store
                .edit_sequence(
                    &workspace_id,
                    &sequence,
                    1,
                    expected_cursor,
                    edits,
                    None,
                    Vec::new(),
                    Vec::new(),
                )
                .await
                .expect_err("divergent live projection must fail closed");

            assert!(
                matches!(
                    error,
                    LifecycleError::Corrupt(ref reason)
                        if reason.contains("sequence authority and projection differ")
                ),
                "unexpected {corruption} error: {error}"
            );
            assert_eq!(
                mutation_census(&store, &workspace_id, &sequence).await,
                before,
                "{corruption} was repaired or edited during failed live mutation"
            );
        }
    }

    #[tokio::test]
    async fn dependency_and_sequence_edit_batch_is_rejected_without_writes() {
        let (store, workspace_id, sequence) = sequence_fixture().await;
        let cursor = store.workspace_cursor(&workspace_id).await.unwrap();
        let document_command = sequence_document_edit(&store, &workspace_id, &sequence).await;
        let before = mutation_census(&store, &workspace_id, &sequence).await;

        let error = store
            .edit_sequence(
                &workspace_id,
                &sequence,
                0,
                Some(cursor),
                authored_edits(vec![declaration("Must not be declared")]),
                Some(&document_command),
                vec![HierarchyPath::parse("P09/I01/S01/C01/T01").unwrap()],
                Vec::new(),
            )
            .await
            .expect_err("dependency operations are inapplicable to sequence authoring");

        assert!(matches!(
            error,
            LifecycleError::InvalidDependencyEdit(reason)
                if reason == "dependency operations are inapplicable when sequence operations are present"
        ));
        assert_eq!(
            mutation_census(&store, &workspace_id, &sequence).await,
            before
        );
    }

    #[tokio::test]
    async fn sequence_declarations_never_create_cycle_work() {
        let (store, workspace_id, sequence) = sequence_fixture().await;
        let cursor = store.workspace_cursor(&workspace_id).await.unwrap();
        store
            .edit_sequence(
                &workspace_id,
                &sequence,
                0,
                Some(cursor),
                authored_edits(vec![declaration("Reserved only")]),
                None,
                Vec::new(),
                Vec::new(),
            )
            .await
            .expect("declaration edit");

        let connection = store.database.connect().unwrap();
        for (table, predicate) in [
            (
                "coordination_entity_projection",
                "canonical_path LIKE '%/C%'",
            ),
            ("coordination_action_projection", "target_path LIKE '%/C%'"),
            ("coordination_assignments", "target_path LIKE '%/C%'"),
        ] {
            let sql =
                format!("SELECT COUNT(*) FROM {table} WHERE workspace_id = ? AND {predicate}");
            assert_eq!(scalar(&connection, &sql, &workspace_id).await, 0, "{table}");
        }
        assert_eq!(
            scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ? AND entity.canonical_path LIKE '%/C%'",
                &workspace_id,
            )
            .await,
            0
        );
        assert_eq!(
            scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_git_operations WHERE workspace_id = ?",
                &workspace_id,
            )
            .await,
            0
        );
        assert_eq!(
            scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_git_events
                 WHERE event_kind = 'reservation_acquired'
                   AND json_extract(envelope_json, '$.workspace_id') = ?",
                &workspace_id,
            )
            .await,
            0
        );
    }

    async fn sequence_fixture() -> (
        CoordinationStore,
        crate::coordination::domain::WorkspaceId,
        HierarchyPath,
    ) {
        let store = CoordinationStore::open_memory_isolated().await.unwrap();
        let workspace_id = store
            .import_test_packet(
                strict_packet(
                    "P09",
                    vec![
                        project_entry("P09"),
                        child_entry("P09/I01", "Initiative"),
                        child_entry("P09/I01/S01", "Sequence"),
                    ],
                    vec![
                        ("P01", "archived"),
                        ("P02", "archived"),
                        ("P03", "archived"),
                        ("P04", "archived"),
                        ("P05", "archived"),
                        ("P06", "archived"),
                        ("P07", "archived"),
                        ("P08", "archived"),
                    ],
                ),
                CanonicalRepositoryRoot::normalize("/test/repositories/sequence-edit").unwrap(),
            )
            .await
            .unwrap();
        (
            store,
            workspace_id,
            HierarchyPath::parse("P09/I01/S01").unwrap(),
        )
    }

    async fn corrupt_live_sequence_projection(
        store: &CoordinationStore,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        corruption: &str,
    ) {
        let connection = store.database.connect().unwrap();
        let workspace = Value::Text(workspace_id.to_string());
        match corruption {
            "edge_missing" => {
                connection
                    .sql_execute(
                        "DELETE FROM coordination_sequence_edge_projection
                         WHERE workspace_id = ? AND cycle_path = 'P09/I01/S01/C02'",
                        vec![workspace],
                    )
                    .await
                    .unwrap();
            }
            "edge_extra" => {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_sequence_edge_projection (
                            workspace_id, sequence_path, cycle_path, depends_on,
                            sequence_generation, last_event_sequence
                         )
                         SELECT workspace_id, sequence_path, 'P09/I01/S01/C01',
                                'P09/I01/S01/C02', sequence_generation, last_event_sequence
                         FROM coordination_sequence_edge_projection
                         WHERE workspace_id = ? LIMIT 1",
                        vec![workspace],
                    )
                    .await
                    .unwrap();
            }
            "declaration_missing" => {
                connection
                    .sql_execute(
                        "DELETE FROM coordination_sequence_declaration_projection
                         WHERE workspace_id = ? AND cycle_path = 'P09/I01/S01/C01'",
                        vec![workspace],
                    )
                    .await
                    .unwrap();
            }
            "declaration_extra" => {
                connection
                    .sql_execute(
                        "INSERT INTO coordination_sequence_declaration_projection (
                            workspace_id, sequence_path, cycle_path, declaration_json,
                            status, sequence_generation, sequence_digest,
                            materialized_cycle_generation, publication_basis_json,
                            last_event_sequence
                         )
                         SELECT workspace_id, sequence_path, 'P09/I01/S01/C99',
                                declaration_json, status, sequence_generation,
                                sequence_digest, materialized_cycle_generation,
                                publication_basis_json, last_event_sequence
                         FROM coordination_sequence_declaration_projection
                         WHERE workspace_id = ? LIMIT 1",
                        vec![workspace],
                    )
                    .await
                    .unwrap();
            }
            _ => unreachable!(),
        }
    }

    fn authored_edits(
        operations: Vec<SequenceEditInput>,
    ) -> crate::coordination::sequence::NormalizedSequenceEdits {
        AuthoredSequenceEdits::new(operations)
            .unwrap()
            .normalize(&HierarchyPath::parse("P09/I01/S01").unwrap())
            .unwrap()
    }

    fn declaration(title: &str) -> SequenceEditInput {
        edit(serde_json::json!({
            "operation": "declare_cycle",
            "title": title,
            "outcome": "Outcome",
            "repository": "pisct",
            "specification_sections": ["P09-S09.2"],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests"],
            "handoff": "Candidate"
        }))
    }

    fn edit(value: serde_json::Value) -> SequenceEditInput {
        serde_json::from_value(value).unwrap()
    }

    async fn sequence_document_edit(
        store: &CoordinationStore,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        sequence: &HierarchyPath,
    ) -> NormalizedCommand {
        let connection = store.database.connect().unwrap();
        let mut rows = connection
            .sql_query(
                "SELECT section.section_id, section.heading
                 FROM coordination_document_sections section
                 JOIN coordination_document_projection document
                   ON document.document_id = section.document_id
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE section.workspace_id = ? AND entity.canonical_path = ?
                 ORDER BY section.ordinal LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence.to_string()),
                ],
            )
            .await
            .unwrap();
        let row = rows.next().await.unwrap().unwrap();
        let section_id = SectionId::parse(row.get::<String>(0).unwrap()).unwrap();
        let heading = Title::normalize(row.get::<String>(1).unwrap()).unwrap();
        let batch = DocumentEditBatch::new(
            0,
            vec![DocumentEditOperation::Replace {
                section_id,
                content: SectionContent::new(
                    heading,
                    Body::normalize("This document edit must not commit").unwrap(),
                    SectionKind::Objective,
                ),
            }],
        )
        .unwrap();
        NormalizedCommand::EditDocument(NormalizedEditDocument::new(
            CommandId::generate(),
            workspace_id.clone(),
            store.core_workspace_cursor(workspace_id).await.unwrap(),
            sequence.clone(),
            batch,
        ))
    }

    #[derive(Debug, PartialEq, Eq)]
    struct MutationCensus {
        document_generation: u64,
        document_last_sequence: u64,
        document_body: String,
        document_revisions: u64,
        role_events: u64,
        role_projection_last_sequence: u64,
        action_dependencies: u64,
        allocation_rows: u64,
        allocation_tombstones: u64,
        workspace_cursor: u64,
        sequence_events: u64,
        sequence_authority_events: u64,
        sequence_receipts: u64,
        sequence_declarations: u64,
        sequence_edges: u64,
        sequence_tombstones: u64,
        sequence_projection_bytes: Vec<u8>,
    }

    async fn mutation_census(
        store: &CoordinationStore,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        sequence: &HierarchyPath,
    ) -> MutationCensus {
        let connection = store.database.connect().unwrap();
        let (sequence_declarations, sequence_edges, sequence_tombstones) =
            latest_sequence_counts(&connection, workspace_id, sequence).await;
        MutationCensus {
            document_generation: scalar_with_path(
                &connection,
                "SELECT document.generation FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ? AND entity.canonical_path = ?",
                workspace_id,
                sequence,
            )
            .await,
            document_last_sequence: scalar_with_path(
                &connection,
                "SELECT document.last_sequence FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ? AND entity.canonical_path = ?",
                workspace_id,
                sequence,
            )
            .await,
            document_body: string_with_path(
                &connection,
                "SELECT section.body FROM coordination_document_sections section
                 JOIN coordination_document_projection document
                   ON document.document_id = section.document_id
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE section.workspace_id = ? AND entity.canonical_path = ?
                 ORDER BY section.ordinal LIMIT 1",
                workspace_id,
                sequence,
            )
            .await,
            document_revisions: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_document_revisions WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            role_events: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            role_projection_last_sequence: scalar(
                &connection,
                "SELECT COALESCE((SELECT last_event_sequence
                                  FROM coordination_role_projection_metadata
                                  WHERE workspace_id = ?), 0)",
                workspace_id,
            )
            .await,
            action_dependencies: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_action_dependencies dependency
                 JOIN coordination_action_projection action ON action.action_id = dependency.action_id
                 WHERE action.workspace_id = ?",
                workspace_id,
            )
            .await,
            allocation_rows: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_allocation_history WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            allocation_tombstones: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_allocation_history
                 WHERE workspace_id = ? AND disposition <> 'active'",
                workspace_id,
            )
            .await,
            workspace_cursor: scalar(
                &connection,
                "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            sequence_events: scalar_with_path(
                &connection,
                "SELECT COUNT(*) FROM coordination_role_events
                 WHERE workspace_id = ? AND subject_path = ? AND command_kind = 'sequence_edited'",
                workspace_id,
                sequence,
            )
            .await,
            sequence_authority_events: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_sequence_events WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            sequence_receipts: scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_sequence_receipts WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            sequence_declarations,
            sequence_edges,
            sequence_tombstones,
            sequence_projection_bytes:
                crate::coordination::sequence_storage::projection_snapshot_bytes(&connection)
                    .await
                    .unwrap(),
        }
    }

    async fn latest_sequence_counts(
        connection: &turso::Connection,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        sequence: &HierarchyPath,
    ) -> (u64, u64, u64) {
        let mut rows = connection
            .sql_query(
                "SELECT payload_json FROM coordination_role_events
                 WHERE workspace_id = ? AND subject_path = ? AND command_kind = 'sequence_edited'
                 ORDER BY sequence DESC LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence.to_string()),
                ],
            )
            .await
            .unwrap();
        let Some(row) = rows.next().await.unwrap() else {
            return (0, 0, 0);
        };
        let payload =
            serde_json::from_str::<serde_json::Value>(&row.get::<String>(0).unwrap()).unwrap();
        let count = |field: &str| {
            u64::try_from(
                payload["edit"][field]
                    .as_array()
                    .expect("sequence event list")
                    .len(),
            )
            .unwrap()
        };
        (
            count("declarations"),
            count("edges"),
            count("tombstoned_paths"),
        )
    }

    async fn scalar(
        connection: &turso::Connection,
        sql: &str,
        workspace_id: &crate::coordination::domain::WorkspaceId,
    ) -> u64 {
        let mut rows = connection
            .sql_query(sql, vec![Value::Text(workspace_id.to_string())])
            .await
            .unwrap();
        u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
    }

    async fn scalar_with_path(
        connection: &turso::Connection,
        sql: &str,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        path: &HierarchyPath,
    ) -> u64 {
        let mut rows = connection
            .sql_query(
                sql,
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await
            .unwrap();
        u64::try_from(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()).unwrap()
    }

    async fn string_with_path(
        connection: &turso::Connection,
        sql: &str,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        path: &HierarchyPath,
    ) -> String {
        let mut rows = connection
            .sql_query(
                sql,
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(path.to_string()),
                ],
            )
            .await
            .unwrap();
        rows.next()
            .await
            .unwrap()
            .unwrap()
            .get::<String>(0)
            .unwrap()
    }
}
