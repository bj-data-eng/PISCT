use serde::{Deserialize, Serialize};
use turso::{Connection, Value};

use super::{
    LifecycleError, RoleEventPayload, append_role_event_with_id_in_transaction,
    edit_action_dependencies_in_transaction,
};
use crate::coordination::{
    domain::{EntityId, EventId, NormalizedCommand, WorkspaceAllocationCursor, WorkspaceId},
    path::{EntityKind, HierarchyPath},
    planning_store::advance_sequence_document_generation,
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
pub(super) struct SequenceEditedEvent {
    sequence_path: HierarchyPath,
    generation: u64,
    workspace_cursor: WorkspaceAllocationCursor,
    allocated_paths: Vec<HierarchyPath>,
    tombstoned_paths: Vec<HierarchyPath>,
    declarations: Vec<StoredSequenceDeclaration>,
    edges: Vec<StoredSequenceEdge>,
    sequence_digest: String,
    document_was_edited: bool,
}

#[derive(Debug, Serialize)]
#[serde(deny_unknown_fields)]
struct SequenceEditCommand<'a> {
    path: &'a HierarchyPath,
    expected_generation: u64,
    expected_workspace_cursor: Option<WorkspaceAllocationCursor>,
    operations: &'a NormalizedSequenceEdits,
    document_command: Option<&'a NormalizedCommand>,
    dependency_additions: &'a [HierarchyPath],
    dependency_removals: &'a [HierarchyPath],
}

struct CurrentSequenceState {
    declarations: Vec<StoredSequenceDeclaration>,
    edges: Vec<StoredSequenceEdge>,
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

        let _planning_transition = self.planning_transition_guard().await;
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
            dependency_additions,
            dependency_removals,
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

#[expect(
    clippy::too_many_arguments,
    reason = "preflight receives the complete closed edit command"
)]
async fn edit_sequence_in_transaction(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
    expected_generation: u64,
    expected_workspace_cursor: Option<WorkspaceAllocationCursor>,
    edits: &NormalizedSequenceEdits,
    document_command: Option<&NormalizedCommand>,
    dependency_additions: Vec<HierarchyPath>,
    dependency_removals: Vec<HierarchyPath>,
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

    let allocated_paths = allocate_paths(
        connection,
        workspace_id,
        &incarnation,
        path,
        &sequence_entity_id,
        edits.declaration_count(),
    )
    .await?;
    let current = current_sequence_state(connection, workspace_id, path).await?;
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
    let result = SequenceEditResult {
        operation: "sequence_edited".into(),
        path: path.to_string(),
        generation,
        workspace_cursor: final_cursor.get(),
        allocated_paths: allocated_paths.iter().map(ToString::to_string).collect(),
        sequence_digest: application.digest.as_str().to_owned(),
    };
    let result_bytes = serde_json::to_vec(&result)?;
    if result_bytes.len() > 1_048_576 {
        return Err(
            crate::coordination::sequence::SequenceModelError::ResponseTooLarge {
                maximum: 1_048_576,
                observed: result_bytes.len(),
            }
            .into(),
        );
    }

    if let Some(command) = document_command {
        execute_in_transaction(connection, command).await?;
    }
    if !dependency_additions.is_empty() || !dependency_removals.is_empty() {
        edit_action_dependencies_in_transaction(
            connection,
            workspace_id,
            path,
            expected_generation,
            dependency_additions.clone(),
            dependency_removals.clone(),
        )
        .await?;
    }

    let event_id = EventId::generate();
    let mut allocation_cursor = cursor;
    for allocated_path in &allocated_paths {
        allocation_cursor = allocation_cursor.checked_next()?;
        insert_allocation_history(
            connection,
            &AllocationHistoryRecord {
                workspace_id,
                incarnation: &incarnation,
                entity_id: &EntityId::generate(),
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
    let event = SequenceEditedEvent {
        sequence_path: path.clone(),
        generation,
        workspace_cursor: final_cursor,
        allocated_paths,
        tombstoned_paths: application.tombstoned_paths,
        declarations: application.declarations,
        edges: application.edges,
        sequence_digest: application.digest.as_str().to_owned(),
        document_was_edited: document_command.is_some(),
    };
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
            dependency_additions: &dependency_additions,
            dependency_removals: &dependency_removals,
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
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let (generation, _) =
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
    Ok(())
}

async fn current_sequence_state(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    path: &HierarchyPath,
) -> Result<CurrentSequenceState, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'sequence_edited' AND subject_path = ?
             ORDER BY sequence DESC LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(CurrentSequenceState {
            declarations: Vec::new(),
            edges: Vec::new(),
        });
    };
    let payload = serde_json::from_str::<RoleEventPayload>(&row.get::<String>(0)?)?;
    let RoleEventPayload::SequenceEdited { edit } = payload else {
        return Err(LifecycleError::Corrupt(
            "sequence ledger row contains another role event".into(),
        ));
    };
    if edit.sequence_path != *path {
        return Err(LifecycleError::Corrupt(
            "sequence event subject and payload paths diverge".into(),
        ));
    }
    Ok(CurrentSequenceState {
        declarations: edit.declarations,
        edges: edit.edges,
    })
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
        domain::CanonicalRepositoryRoot,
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
            "repository": "surgeist-agent",
            "specification_sections": ["P09-S09.2"],
            "entry_conditions": ["Reviewed plan"],
            "exit_evidence": ["Focused tests"],
            "handoff": "Candidate"
        }))
    }

    fn edit(value: serde_json::Value) -> SequenceEditInput {
        serde_json::from_value(value).unwrap()
    }

    async fn mutation_census(
        store: &CoordinationStore,
        workspace_id: &crate::coordination::domain::WorkspaceId,
        sequence: &HierarchyPath,
    ) -> (u64, u64, u64, u64) {
        let connection = store.database.connect().unwrap();
        (
            scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_role_events WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            scalar(
                &connection,
                "SELECT COUNT(*) FROM coordination_allocation_history WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            scalar(
                &connection,
                "SELECT cursor FROM coordination_workspace_cursor WHERE workspace_id = ?",
                workspace_id,
            )
            .await,
            scalar_with_path(
                &connection,
                "SELECT document.generation FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity ON entity.entity_id = document.entity_id
                 WHERE document.workspace_id = ? AND entity.canonical_path = ?",
                workspace_id,
                sequence,
            )
            .await,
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
}
