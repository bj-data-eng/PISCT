use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use turso::{Connection, Value};

use super::{
    domain::{DocumentRevisionId, EventId, PlanningSnapshotId, WorkspaceId},
    lifecycle::{
        LifecycleError,
        sequence::{SequenceEditedEvent, SequenceReopenDeclaration, SequenceReopenedEvent},
        sequence_availability::SequenceMaterializationBasis,
    },
    path::{HierarchyPath, RevisionPath},
    reopen_contracts::StoredReopenReceipt,
    role::SequenceEditResult,
    sequence::{
        FrozenSequenceCandidate, StoredSequenceDeclaration, StoredSequenceEdge,
        validate_stored_graph,
    },
    store::CoordinationStoreError,
    transaction_boundary::StoreSql as _,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct DeclarationProjection {
    sequence_path: String,
    declaration: StoredSequenceDeclaration,
    status: &'static str,
    sequence_generation: u64,
    sequence_digest: String,
    materialized_cycle_generation: Option<u64>,
    publication_basis_json: Option<String>,
    last_event_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct GraphProjection {
    generation: u64,
    sequence_digest: String,
    declarations: Vec<StoredSequenceDeclaration>,
    edges: Vec<StoredSequenceEdge>,
    last_event_sequence: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct ReducedSequenceState {
    graphs: BTreeMap<String, GraphProjection>,
    declarations: BTreeMap<String, DeclarationProjection>,
}

pub(super) struct ValidatedSequenceGraph {
    pub(super) generation: u64,
    pub(super) sequence_digest: String,
    pub(super) declarations: Vec<StoredSequenceDeclaration>,
    pub(super) edges: Vec<StoredSequenceEdge>,
}

#[derive(Debug, Clone)]
struct StoredSequenceEvent {
    sequence: u64,
    event_id: String,
    workspace_sequence: u64,
    workspace_id: String,
    kind: String,
    sequence_path: String,
    generation: u64,
    sequence_digest: String,
    fact_json: String,
}

pub(super) fn canonical_sequence_edit_result(
    edit: &SequenceEditedEvent,
) -> Result<(SequenceEditResult, String), LifecycleError> {
    let result = SequenceEditResult {
        operation: "sequence_edited".to_owned(),
        path: edit.sequence_path.to_string(),
        generation: edit.generation,
        workspace_cursor: edit.workspace_cursor.get(),
        allocated_paths: edit
            .allocated_paths
            .iter()
            .map(ToString::to_string)
            .collect(),
        sequence_digest: edit.sequence_digest.clone(),
    };
    let result_json = serde_json::to_string(&result)?;
    Ok((result, result_json))
}

pub(super) async fn apply_sequence_edit(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
    edit: &SequenceEditedEvent,
) -> Result<(), LifecycleError> {
    let fact_json = serde_json::to_string(edit)?;
    let command_digest = role_command_digest(connection, event_id, "sequence_edited").await?;
    let (_, result_json) = canonical_sequence_edit_result(edit)?;

    let inserted = connection
        .sql_execute(
            "INSERT INTO coordination_sequence_events (
                sequence, event_id, workspace_sequence, workspace_id, kind,
                sequence_path, generation, sequence_digest, fact_json
             ) VALUES (?, ?, ?, ?, 'edited', ?, ?, ?, ?)
             ON CONFLICT (sequence) DO NOTHING",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(edit.sequence_path.to_string()),
                Value::Integer(to_i64(edit.generation)?),
                Value::Text(edit.sequence_digest.clone()),
                Value::Text(fact_json.clone()),
            ],
        )
        .await?;
    if inserted == 0 {
        validate_existing_event(
            connection,
            workspace_id,
            event_id,
            event_sequence,
            workspace_sequence,
            edit,
            &fact_json,
        )
        .await?;
    }

    let receipt_inserted = connection
        .sql_execute(
            "INSERT INTO coordination_sequence_receipts (
                workspace_id, event_id, workspace_sequence, sequence_path,
                generation, command_digest, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (workspace_id, workspace_sequence) DO NOTHING",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(edit.sequence_path.to_string()),
                Value::Integer(to_i64(edit.generation)?),
                Value::Text(command_digest.clone()),
                Value::Text(result_json.clone()),
            ],
        )
        .await?;
    if receipt_inserted == 0 {
        validate_existing_receipt(
            connection,
            workspace_id,
            event_id,
            workspace_sequence,
            edit,
            &command_digest,
            &result_json,
        )
        .await?;
    }

    let events = read_events(connection, Some(workspace_id), Some(event_sequence)).await?;
    let state = reduce_events(&events)?;
    rewrite_workspace_projection(connection, workspace_id, &state).await
}

pub(super) async fn apply_sequence_reopen(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
    reopen: &SequenceReopenedEvent,
    receipt: &StoredReopenReceipt,
) -> Result<(), LifecycleError> {
    if reopen.sequence_path != *receipt.command().path()
        || reopen.from_generation != receipt.result().from_generation
        || reopen.to_generation != receipt.result().to_generation
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen fact diverges from its direct receipt".into(),
        ));
    }
    let fact_json = serde_json::to_string(reopen)?;
    let command_digest = role_command_digest(connection, event_id, "direct_reopened").await?;
    let result_json = serde_json::to_string(receipt.result())?;
    let inserted = connection
        .sql_execute(
            "INSERT INTO coordination_sequence_events (
                sequence, event_id, workspace_sequence, workspace_id, kind,
                sequence_path, generation, sequence_digest, fact_json
             ) VALUES (?, ?, ?, ?, 'reopened', ?, ?, ?, ?)
             ON CONFLICT (sequence) DO NOTHING",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(reopen.sequence_path.to_string()),
                Value::Integer(to_i64(reopen.to_generation)?),
                Value::Text(reopen.sequence_digest.clone()),
                Value::Text(fact_json.clone()),
            ],
        )
        .await?;
    if inserted == 0 {
        validate_existing_reopen_event(
            connection,
            workspace_id,
            event_id,
            event_sequence,
            workspace_sequence,
            reopen,
            &fact_json,
        )
        .await?;
    }
    let receipt_inserted = connection
        .sql_execute(
            "INSERT INTO coordination_sequence_receipts (
                workspace_id, event_id, workspace_sequence, sequence_path,
                generation, command_digest, result_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (workspace_id, workspace_sequence) DO NOTHING",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(reopen.sequence_path.to_string()),
                Value::Integer(to_i64(reopen.to_generation)?),
                Value::Text(command_digest.clone()),
                Value::Text(result_json.clone()),
            ],
        )
        .await?;
    if receipt_inserted == 0 {
        validate_existing_reopen_receipt(
            connection,
            workspace_id,
            event_id,
            workspace_sequence,
            reopen,
            &command_digest,
            &result_json,
        )
        .await?;
    }
    restore_reopen_candidate_status(connection, workspace_id, reopen).await?;
    let events = read_events(connection, Some(workspace_id), Some(event_sequence)).await?;
    let state = reduce_events(&events)?;
    rewrite_workspace_projection(connection, workspace_id, &state).await
}

pub(super) async fn validate_sequence_ledger_read_only(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    validate_role_event_links(connection).await?;
    let events = read_events(connection, None, None)
        .await
        .map_err(as_corrupt)?;
    let scopes = events
        .iter()
        .map(|event| (event.workspace_id.clone(), event.sequence_path.clone()))
        .collect::<BTreeSet<_>>();
    for (workspace, sequence) in scopes {
        let scoped = events
            .iter()
            .filter(|event| event.workspace_id == workspace && event.sequence_path == sequence)
            .cloned()
            .collect::<Vec<_>>();
        let state = reduce_events(&scoped).map_err(as_corrupt)?;
        let expected = projection_bytes_from_state(&state).map_err(as_corrupt)?;
        let workspace_id = WorkspaceId::parse(workspace)
            .map_err(LifecycleError::from)
            .map_err(as_corrupt)?;
        let sequence_path = HierarchyPath::parse(&sequence)
            .map_err(LifecycleError::from)
            .map_err(as_corrupt)?;
        let actual = projection_bytes_for_authority(
            connection,
            Some((&workspace_id, &sequence_path)),
            &state,
        )
        .await
        .map_err(as_corrupt)?;
        if expected != actual {
            return Err(corrupt(0, "sequence authority and projection differ"));
        }
    }
    validate_candidate_projection(connection).await?;
    validate_receipts(connection).await
}

pub(super) async fn validated_current_graph(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    expected_generation: u64,
) -> Result<ValidatedSequenceGraph, LifecycleError> {
    let events = read_sequence_events(connection, workspace_id, sequence_path).await?;
    let state = reduce_events(&events)?;
    let expected = projection_bytes_from_state(&state)?;
    let actual =
        projection_bytes_for_authority(connection, Some((workspace_id, sequence_path)), &state)
            .await?;
    if expected != actual {
        return Err(LifecycleError::Corrupt(
            "sequence authority and projection differ".into(),
        ));
    }

    let graph_key = format!("{}\u{0}{}", workspace_id, sequence_path);
    let Some(graph) = state.graphs.get(&graph_key) else {
        return Ok(ValidatedSequenceGraph {
            generation: 0,
            sequence_digest: String::new(),
            declarations: Vec::new(),
            edges: Vec::new(),
        });
    };
    if graph.generation > expected_generation {
        return Err(LifecycleError::Corrupt(
            "sequence authority is newer than the document generation".into(),
        ));
    }
    Ok(ValidatedSequenceGraph {
        generation: graph.generation,
        sequence_digest: graph.sequence_digest.clone(),
        declarations: graph.declarations.clone(),
        edges: graph.edges.clone(),
    })
}

async fn validated_graph_at_generation(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    generation: u64,
) -> Result<ValidatedSequenceGraph, LifecycleError> {
    let events = read_sequence_events_unvalidated(connection, workspace_id, sequence_path).await?;
    if events.is_empty() {
        return Ok(ValidatedSequenceGraph {
            generation: 0,
            sequence_digest: String::new(),
            declarations: Vec::new(),
            edges: Vec::new(),
        });
    }
    let event_index = events
        .iter()
        .position(|event| event.generation == generation)
        .ok_or_else(|| {
            LifecycleError::Corrupt(
                "frozen sequence candidate has no typed draft authority generation".into(),
            )
        })?;
    let state = reduce_events(&events[..=event_index])?;
    let graph_key = format!("{}\u{0}{}", workspace_id, sequence_path);
    let graph = state.graphs.get(&graph_key).ok_or_else(|| {
        LifecycleError::Corrupt(
            "frozen sequence candidate has no typed draft authority at publication".into(),
        )
    })?;
    Ok(ValidatedSequenceGraph {
        generation: graph.generation,
        sequence_digest: graph.sequence_digest.clone(),
        declarations: graph.declarations.clone(),
        edges: graph.edges.clone(),
    })
}

pub(super) async fn require_editable_targets(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    edits: &crate::coordination::sequence::NormalizedSequenceEdits,
) -> Result<(), LifecycleError> {
    for target in edits.edit_targets() {
        let mut rows = connection
            .sql_query(
                "SELECT status FROM coordination_sequence_declaration_projection
                 WHERE workspace_id = ? AND sequence_path = ? AND cycle_path = ? LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence_path.to_string()),
                    Value::Text(target.clone()),
                ],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            continue;
        };
        if rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "sequence edit target status is ambiguous".into(),
            ));
        }
        let status = row.get::<String>(0)?;
        let status = match status.as_str() {
            "declared" => crate::coordination::sequence::DeclarationStatus::Declared,
            "materialized" => crate::coordination::sequence::DeclarationStatus::Materialized,
            "removed" => crate::coordination::sequence::DeclarationStatus::Removed,
            _ => {
                return Err(LifecycleError::Corrupt(
                    "sequence edit target has an unknown declaration status".into(),
                ));
            }
        };
        if status != crate::coordination::sequence::DeclarationStatus::Declared {
            return Err(
                crate::coordination::sequence::SequenceModelError::IllegalEditTarget {
                    path: target,
                    status,
                }
                .into(),
            );
        }
    }
    Ok(())
}

pub(super) async fn prepare_sequence_reopen(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    expected_generation: u64,
) -> Result<SequenceReopenedEvent, LifecycleError> {
    let graph =
        validated_current_graph(connection, workspace_id, sequence_path, expected_generation)
            .await?;
    if graph.generation != expected_generation || graph.declarations.is_empty() {
        return Err(super::reopen_contracts::ReopenModelError::ReopenUnavailable.into());
    }
    let mut candidate_rows = connection
        .sql_query(
            "SELECT candidate.candidate_json, revision.revision_path
             FROM coordination_sequence_candidate_projection candidate
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = candidate.workspace_id
              AND revision.revision_id = candidate.revision_id
             WHERE candidate.workspace_id = ? AND candidate.sequence_path = ?
               AND candidate.generation = ? AND candidate.sequence_digest = ?
               AND candidate.review_status = 'accepted' LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
                Value::Integer(to_i64(expected_generation)?),
                Value::Text(graph.sequence_digest.clone()),
            ],
        )
        .await?;
    let row = candidate_rows
        .next()
        .await?
        .ok_or(super::reopen_contracts::ReopenModelError::ReopenUnavailable)?;
    if candidate_rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "accepted sequence reopen candidate is ambiguous".into(),
        ));
    }
    let candidate = serde_json::from_str::<FrozenSequenceCandidate>(&row.get::<String>(0)?)?;
    let revision_path = RevisionPath::parse(&row.get::<String>(1)?)?;
    let expected_markdown = crate::coordination::renderer::render_sequence_candidate_markdown(
        &candidate.sequence_path,
        candidate.generation,
        &candidate.revision_path,
        &candidate.sequence_digest,
        &candidate.declarations,
        &candidate.edges,
    );
    candidate
        .validate(&expected_markdown)
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    if candidate.sequence_path != *sequence_path
        || candidate.generation != expected_generation
        || candidate.revision_path != revision_path
        || candidate.sequence_digest != graph.sequence_digest
        || candidate.declarations != graph.declarations
        || candidate.edges != graph.edges
        || !graph
            .declarations
            .iter()
            .zip(&candidate.declarations)
            .all(|(draft, frozen)| {
                draft.specification_sections == frozen.specification_sections
                    && draft.specification_sections.iter().all(
                        crate::coordination::role::FrozenSpecificationSectionTarget::has_binding,
                    )
                    && frozen
                        .specification_sections
                        .iter()
                        .all(|target| !target.has_any_binding())
            })
    {
        return Err(LifecycleError::Corrupt(
            "accepted sequence reopen candidate and graph diverge".into(),
        ));
    }

    let mut states = Vec::with_capacity(candidate.declarations.len());
    for declaration in &candidate.declarations {
        let mut rows = connection
            .sql_query(
                "SELECT declaration_json, status, sequence_generation, sequence_digest,
                        materialized_cycle_generation, publication_basis_json,
                        last_event_sequence
                 FROM coordination_sequence_declaration_projection
                 WHERE workspace_id = ? AND sequence_path = ? AND cycle_path = ? LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence_path.to_string()),
                    Value::Text(declaration.path.clone()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::Corrupt(
                "accepted sequence declaration has no currentness projection".into(),
            )
        })?;
        if rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "accepted sequence declaration currentness is ambiguous".into(),
            ));
        }
        let stored_declaration =
            serde_json::from_str::<StoredSequenceDeclaration>(&row.get::<String>(0)?)?;
        let status = row.get::<String>(1)?;
        let sequence_generation = from_i64(row.get::<i64>(2)?)?;
        let sequence_digest = row.get::<String>(3)?;
        let materialized_cycle_generation = row.get::<Option<i64>>(4)?.map(from_i64).transpose()?;
        let publication_basis_json = row.get::<Option<String>>(5)?;
        let last_event_sequence = from_i64(row.get::<i64>(6)?)?;
        if stored_declaration != *declaration {
            return Err(LifecycleError::Corrupt(
                "accepted sequence declaration content diverges from currentness".into(),
            ));
        }
        match status.as_str() {
            "declared" => {
                if sequence_generation != expected_generation
                    || sequence_digest != candidate.sequence_digest
                    || materialized_cycle_generation.is_some()
                    || publication_basis_json.is_some()
                {
                    return Err(LifecycleError::Corrupt(
                        "future sequence declaration currentness diverges".into(),
                    ));
                }
            }
            "materialized" => {
                let generation = materialized_cycle_generation.ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "materialized sequence declaration has no cycle generation".into(),
                    )
                })?;
                let basis_json = publication_basis_json.as_deref().ok_or_else(|| {
                    LifecycleError::Corrupt(
                        "materialized sequence declaration has no publication basis".into(),
                    )
                })?;
                let basis = serde_json::from_str::<SequenceMaterializationBasis>(basis_json)
                    .map_err(|_| {
                        LifecycleError::Corrupt(
                            "materialized sequence declaration publication basis is malformed"
                                .into(),
                        )
                    })?;
                super::lifecycle::sequence_materialization::validate_historical_materialization_authority(
                    connection,
                    workspace_id,
                    &HierarchyPath::parse(&declaration.path)?,
                    generation,
                    &basis,
                )
                .await?;
            }
            _ => {
                return Err(LifecycleError::Corrupt(
                    "accepted sequence graph contains a removed declaration".into(),
                ));
            }
        }
        states.push(SequenceReopenDeclaration {
            declaration: stored_declaration,
            status,
            sequence_generation,
            sequence_digest,
            materialized_cycle_generation,
            publication_basis_json,
            last_event_sequence,
        });
    }
    Ok(SequenceReopenedEvent {
        sequence_path: sequence_path.clone(),
        from_generation: expected_generation,
        to_generation: expected_generation
            .checked_add(1)
            .ok_or(super::reopen_contracts::ReopenModelError::GenerationOverflow)?,
        accepted_revision_path: candidate.revision_path,
        sequence_digest: candidate.sequence_digest,
        declarations: graph.declarations,
        edges: candidate.edges,
        declaration_states: states,
    })
}

async fn validate_sequence_reopen_authority(
    connection: &Connection,
    stored: &StoredSequenceEvent,
) -> Result<(), LifecycleError> {
    let reopen = serde_json::from_str::<SequenceReopenedEvent>(&stored.fact_json)?;
    let workspace_id = WorkspaceId::parse(&stored.workspace_id)?;
    let sequence_path = HierarchyPath::parse(&stored.sequence_path)?;
    let mut candidate_rows = connection
        .sql_query(
            "SELECT payload_json FROM coordination_events
             WHERE workspace_id = ? AND kind = 'revision_published'
               AND subject_path = ? ORDER BY sequence",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
            ],
        )
        .await?;
    let mut historical_candidate = None;
    while let Some(row) = candidate_rows.next().await? {
        let payload = serde_json::from_str::<super::planning_store::PlanningEventPayload>(
            &row.get::<String>(0)?,
        )?;
        let super::planning_store::PlanningEventPayload::RevisionPublished(event) = payload else {
            return Err(LifecycleError::Corrupt(
                "sequence candidate row decoded a different planning event".into(),
            ));
        };
        let Some(candidate) = event.sequence_candidate else {
            continue;
        };
        if candidate.revision_path != reopen.accepted_revision_path {
            continue;
        }
        if historical_candidate.is_some() {
            return Err(LifecycleError::Corrupt(
                "sequence reopen accepted candidate revision is ambiguous".into(),
            ));
        }
        if event.workspace_id != workspace_id
            || event.revision.entity_path != sequence_path
            || event.revision.revision_path != candidate.revision_path
        {
            return Err(LifecycleError::Corrupt(
                "sequence reopen candidate publication authority diverges".into(),
            ));
        }
        historical_candidate = Some((event.revision.revision_id, candidate));
    }
    let (candidate_revision_id, candidate) = historical_candidate.ok_or_else(|| {
        LifecycleError::Corrupt(
            "sequence reopen has no exact immutable candidate revision authority".into(),
        )
    })?;
    let acceptance = Box::pin(super::lifecycle::historical_sequence_acceptance_before(
        connection,
        &workspace_id,
        &sequence_path,
        stored.sequence,
    ))
    .await?
    .ok_or_else(|| {
        LifecycleError::Corrupt(
            "sequence reopen has no historical accepted review authority".into(),
        )
    })?;
    if acceptance.revision_id != candidate_revision_id
        || acceptance
            .bound_generation
            .is_some_and(|generation| generation != reopen.from_generation)
        || acceptance
            .bound_revision_path
            .as_ref()
            .is_some_and(|revision| revision != &reopen.accepted_revision_path)
        || acceptance
            .bound_sequence_digest
            .as_deref()
            .is_some_and(|digest| digest != reopen.sequence_digest)
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen historical acceptance authority diverges".into(),
        ));
    }
    let expected_markdown = crate::coordination::renderer::render_sequence_candidate_markdown(
        &candidate.sequence_path,
        candidate.generation,
        &candidate.revision_path,
        &candidate.sequence_digest,
        &candidate.declarations,
        &candidate.edges,
    );
    candidate
        .validate(&expected_markdown)
        .map_err(|error| LifecycleError::Corrupt(error.to_string()))?;
    if candidate.sequence_path != sequence_path
        || candidate.generation != reopen.from_generation
        || candidate.revision_path != reopen.accepted_revision_path
        || candidate.sequence_digest != reopen.sequence_digest
        || candidate.declarations != reopen.declarations
        || candidate.edges != reopen.edges
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen accepted candidate authority diverges".into(),
        ));
    }

    for declaration in &reopen.declaration_states {
        if declaration.status != "materialized" {
            continue;
        }
        let generation = declaration.materialized_cycle_generation.ok_or_else(|| {
            LifecycleError::Corrupt(
                "sequence reopen materialized declaration has no cycle generation".into(),
            )
        })?;
        let basis_json = declaration
            .publication_basis_json
            .as_deref()
            .ok_or_else(|| {
                LifecycleError::Corrupt(
                    "sequence reopen materialized declaration has no publication basis".into(),
                )
            })?;
        let basis =
            serde_json::from_str::<SequenceMaterializationBasis>(basis_json).map_err(|_| {
                LifecycleError::Corrupt(
                    "sequence reopen materialized declaration basis is malformed".into(),
                )
            })?;
        if declaration.sequence_generation != basis.sequence_generation
            || declaration.sequence_digest != basis.sequence_digest
        {
            return Err(LifecycleError::Corrupt(
                "sequence reopen materialized declaration sequence basis diverges".into(),
            ));
        }
        super::lifecycle::sequence_materialization::validate_sequence_reopen_materialization_authority(
            connection,
            &workspace_id,
            &HierarchyPath::parse(&declaration.declaration.path)?,
            generation,
            &basis,
            declaration.last_event_sequence,
        )
        .await?;
    }
    Ok(())
}

async fn restore_reopen_candidate_status(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    reopen: &SequenceReopenedEvent,
) -> Result<(), LifecycleError> {
    connection
        .sql_execute(
            "UPDATE coordination_sequence_candidate_projection
             SET review_status = 'accepted'
             WHERE workspace_id = ? AND sequence_path = ? AND generation = ?
               AND sequence_digest = ? AND review_status = 'candidate'
               AND revision_id IN (
                   SELECT selection.revision_id
                   FROM coordination_project_planning_projection planning
                   JOIN coordination_snapshot_revisions selection
                     ON selection.snapshot_id = planning.accepted_snapshot_id
                   WHERE planning.workspace_id = ?
               )",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(reopen.sequence_path.to_string()),
                Value::Integer(to_i64(reopen.from_generation)?),
                Value::Text(reopen.sequence_digest.clone()),
                Value::Text(workspace_id.to_string()),
            ],
        )
        .await?;
    Ok(())
}

async fn validate_reopen_events(
    connection: &Connection,
    events: &[StoredSequenceEvent],
) -> Result<(), LifecycleError> {
    for event in events.iter().filter(|event| event.kind == "reopened") {
        Box::pin(validate_sequence_reopen_authority(connection, event)).await?;
    }
    Ok(())
}

pub(super) async fn validated_graph_for_candidate(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    document_generation: u64,
) -> Result<Option<ValidatedSequenceGraph>, LifecycleError> {
    let events = read_sequence_events(connection, workspace_id, sequence_path).await?;
    let state = reduce_events(&events)?;
    let expected = projection_bytes_from_state(&state)?;
    let actual =
        projection_bytes_for_authority(connection, Some((workspace_id, sequence_path)), &state)
            .await?;
    if expected != actual {
        return Err(LifecycleError::Corrupt(
            "sequence authority and projection differ".into(),
        ));
    }
    let graph_key = format!("{}\u{0}{}", workspace_id, sequence_path);
    let Some(graph) = state.graphs.get(&graph_key) else {
        return Ok(None);
    };
    if graph.generation > document_generation {
        return Err(LifecycleError::Corrupt(
            "sequence graph generation is newer than its document".into(),
        ));
    }
    Ok(Some(ValidatedSequenceGraph {
        generation: graph.generation,
        sequence_digest: graph.sequence_digest.clone(),
        declarations: graph.declarations.clone(),
        edges: graph.edges.clone(),
    }))
}

pub(super) async fn seed_candidate_graph_for_core_replay(
    authority: &Connection,
    projection: &Connection,
    workspace_id: &WorkspaceId,
    candidate: &FrozenSequenceCandidate,
) -> Result<(), LifecycleError> {
    let events = read_sequence_events(authority, workspace_id, &candidate.sequence_path).await?;
    let event_index = events
        .iter()
        .position(|event| {
            event.generation == candidate.generation
                && event.sequence_digest == candidate.sequence_digest
        })
        .ok_or_else(|| {
            LifecycleError::Corrupt(
                "frozen sequence candidate has no exact sequence event authority".into(),
            )
        })?;
    let state = reduce_events(&events[..=event_index])?;
    let graph_key = format!("{}\u{0}{}", workspace_id, candidate.sequence_path);
    let graph = state.graphs.get(&graph_key).ok_or_else(|| {
        LifecycleError::Corrupt(
            "frozen sequence candidate has no reduced sequence graph authority".into(),
        )
    })?;
    if graph.generation != candidate.generation
        || graph.sequence_digest != candidate.sequence_digest
        || graph.declarations != candidate.declarations
        || graph.edges != candidate.edges
    {
        return Err(LifecycleError::Corrupt(
            "frozen sequence candidate differs from its reduced sequence authority".into(),
        ));
    }
    for event in &events[..=event_index] {
        let inserted = projection
            .sql_execute(
                "INSERT OR IGNORE INTO coordination_sequence_events (
                    sequence, event_id, workspace_sequence, workspace_id, kind,
                    sequence_path, generation, sequence_digest, fact_json
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Integer(to_i64(event.sequence)?),
                    Value::Text(event.event_id.clone()),
                    Value::Integer(to_i64(event.workspace_sequence)?),
                    Value::Text(event.workspace_id.clone()),
                    Value::Text(event.kind.clone()),
                    Value::Text(event.sequence_path.clone()),
                    Value::Integer(to_i64(event.generation)?),
                    Value::Text(event.sequence_digest.clone()),
                    Value::Text(event.fact_json.clone()),
                ],
            )
            .await?;
        if inserted == 0 {
            let mut rows = projection
                .sql_query(
                    "SELECT event_id, workspace_sequence, workspace_id, kind,
                            sequence_path, generation, sequence_digest, fact_json
                     FROM coordination_sequence_events WHERE sequence = ? LIMIT 2",
                    vec![Value::Integer(to_i64(event.sequence)?)],
                )
                .await?;
            let row = rows.next().await?.ok_or_else(|| {
                LifecycleError::Corrupt(
                    "sequence replay seed conflicted without its exact event".into(),
                )
            })?;
            if row.get::<String>(0)? != event.event_id
                || from_i64(row.get::<i64>(1)?)? != event.workspace_sequence
                || row.get::<String>(2)? != event.workspace_id
                || row.get::<String>(3)? != event.kind
                || row.get::<String>(4)? != event.sequence_path
                || from_i64(row.get::<i64>(5)?)? != event.generation
                || row.get::<String>(6)? != event.sequence_digest
                || row.get::<String>(7)? != event.fact_json
                || rows.next().await?.is_some()
            {
                return Err(LifecycleError::Corrupt(
                    "sequence replay seed differs from immutable authority".into(),
                ));
            }
        }
    }
    rewrite_workspace_projection(projection, workspace_id, &state).await
}

pub(super) async fn require_new_candidate_semantics(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
    sequence_digest: &str,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT 1 FROM coordination_sequence_candidate_projection
             WHERE workspace_id = ? AND sequence_path = ?
               AND sequence_digest = ? AND review_status = 'rejected'
             LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
                Value::Text(sequence_digest.to_owned()),
            ],
        )
        .await?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::InvalidPlanningReview(
            "a rejected sequence candidate requires a semantic graph edit and new digest".into(),
        ));
    }
    Ok(())
}

pub(super) async fn insert_frozen_candidate(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    revision_id: &DocumentRevisionId,
    candidate: &FrozenSequenceCandidate,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let expected = crate::coordination::renderer::render_sequence_candidate_markdown(
        &candidate.sequence_path,
        candidate.generation,
        &candidate.revision_path,
        &candidate.sequence_digest,
        &candidate.declarations,
        &candidate.edges,
    );
    candidate.validate(&expected)?;
    let graph = validated_graph_at_generation(
        connection,
        workspace_id,
        &candidate.sequence_path,
        candidate.generation,
    )
    .await?;
    if !graph_is_absent(&graph) && !candidate_matches_graph(&graph, candidate) {
        return Err(LifecycleError::Corrupt(
            "frozen sequence candidate diverges from typed draft authority".into(),
        ));
    }
    let candidate_json = serde_json::to_string(candidate)?;
    let inserted = connection
        .sql_execute(
            "INSERT INTO coordination_sequence_candidate_projection (
                workspace_id, sequence_path, generation, revision_id,
                sequence_digest, candidate_json, review_status, last_event_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, 'candidate', ?)
             ON CONFLICT (workspace_id, sequence_path, generation, sequence_digest)
             DO NOTHING",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(candidate.sequence_path.to_string()),
                Value::Integer(to_i64(candidate.generation)?),
                Value::Text(revision_id.to_string()),
                Value::Text(candidate.sequence_digest.clone()),
                Value::Text(candidate_json.clone()),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    if inserted == 0 {
        let mut rows = connection
            .sql_query(
                "SELECT revision_id, candidate_json, review_status
                 FROM coordination_sequence_candidate_projection
                 WHERE workspace_id = ? AND sequence_path = ?
                   AND generation = ? AND sequence_digest = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(candidate.sequence_path.to_string()),
                    Value::Integer(to_i64(candidate.generation)?),
                    Value::Text(candidate.sequence_digest.clone()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::Corrupt("sequence candidate conflict lost its row".into())
        })?;
        if row.get::<String>(0)? != revision_id.to_string()
            || row.get::<String>(1)? != candidate_json
            || row.get::<String>(2)? != "candidate"
        {
            return Err(LifecycleError::Corrupt(
                "immutable sequence candidate identity was reused".into(),
            ));
        }
    }
    Ok(())
}

fn graph_is_absent(graph: &ValidatedSequenceGraph) -> bool {
    graph.generation == 0
        && graph.sequence_digest.is_empty()
        && graph.declarations.is_empty()
        && graph.edges.is_empty()
}

fn candidate_matches_graph(
    graph: &ValidatedSequenceGraph,
    candidate: &FrozenSequenceCandidate,
) -> bool {
    let targets_match =
        graph
            .declarations
            .iter()
            .zip(&candidate.declarations)
            .all(|(draft, frozen)| {
                draft.specification_sections == frozen.specification_sections
                    && draft.specification_sections.iter().all(
                        crate::coordination::role::FrozenSpecificationSectionTarget::has_binding,
                    )
                    && frozen
                        .specification_sections
                        .iter()
                        .all(|target| !target.has_binding())
            });
    graph.generation == candidate.generation
        && graph.sequence_digest == candidate.sequence_digest
        && graph.declarations.len() == candidate.declarations.len()
        && graph.declarations == candidate.declarations
        && graph.edges == candidate.edges
        && targets_match
}

pub(super) async fn snapshot_candidates(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
) -> Result<Vec<(DocumentRevisionId, FrozenSequenceCandidate, String)>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT candidate.revision_id, candidate.candidate_json, candidate.review_status
             FROM coordination_sequence_candidate_projection candidate
             JOIN coordination_snapshot_revisions selection
               ON selection.revision_id = candidate.revision_id
             WHERE candidate.workspace_id = ? AND selection.snapshot_id = ?
             ORDER BY candidate.sequence_path, candidate.generation, candidate.sequence_digest",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(snapshot_id.to_string()),
            ],
        )
        .await?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next().await? {
        candidates.push((
            DocumentRevisionId::parse(row.get::<String>(0)?)?,
            serde_json::from_str(&row.get::<String>(1)?)?,
            row.get::<String>(2)?,
        ));
    }
    Ok(candidates)
}

pub(super) async fn snapshot_candidate_views(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
) -> Result<Vec<crate::coordination::role::SequenceReviewCandidateView>, LifecycleError> {
    snapshot_candidates(connection, workspace_id, snapshot_id)
        .await
        .map(|candidates| {
            candidates
                .into_iter()
                .map(
                    |(_, candidate, _)| crate::coordination::role::SequenceReviewCandidateView {
                        sequence_path: candidate.sequence_path.to_string(),
                        generation: candidate.generation,
                        revision_path: candidate.revision_path.to_string(),
                        sequence_digest: candidate.sequence_digest,
                        markdown: candidate.markdown,
                    },
                )
                .collect()
        })
}

pub(super) async fn revision_candidate_view(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    revision_path: &crate::coordination::path::RevisionPath,
) -> Result<Option<crate::coordination::role::SequenceReviewCandidateView>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT candidate.candidate_json
             FROM coordination_sequence_candidate_projection candidate
             JOIN coordination_document_revisions revision
               ON revision.workspace_id = candidate.workspace_id
              AND revision.revision_id = candidate.revision_id
             WHERE candidate.workspace_id = ? AND revision.revision_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(revision_path.to_string()),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let candidate = serde_json::from_str::<FrozenSequenceCandidate>(&row.get::<String>(0)?)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "revision has ambiguous sequence candidates".into(),
        ));
    }
    Ok(Some(
        crate::coordination::role::SequenceReviewCandidateView {
            sequence_path: candidate.sequence_path.to_string(),
            generation: candidate.generation,
            revision_path: candidate.revision_path.to_string(),
            sequence_digest: candidate.sequence_digest,
            markdown: candidate.markdown,
        },
    ))
}

pub(super) async fn require_snapshot_candidates_current(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
) -> Result<(), LifecycleError> {
    for (_, candidate, status) in snapshot_candidates(connection, workspace_id, snapshot_id).await?
    {
        if !matches!(status.as_str(), "candidate" | "accepted") {
            return Err(LifecycleError::StaleContext);
        }
        let mut rows = connection
            .sql_query(
                "SELECT document.generation, graph.sequence_digest
                 FROM coordination_document_projection document
                 JOIN coordination_entity_projection entity
                   ON entity.workspace_id = document.workspace_id
                  AND entity.entity_id = document.entity_id
                 JOIN coordination_sequence_projection graph
                   ON graph.workspace_id = entity.workspace_id
                  AND graph.sequence_path = entity.canonical_path
                 WHERE document.workspace_id = ? AND entity.canonical_path = ?
                   AND entity.archived = 0 LIMIT 2",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(candidate.sequence_path.to_string()),
                ],
            )
            .await?;
        let row = rows.next().await?.ok_or(LifecycleError::StaleContext)?;
        if rows.next().await?.is_some()
            || from_i64(row.get::<i64>(0)?)? != candidate.generation
            || row.get::<String>(1)? != candidate.sequence_digest
        {
            return Err(LifecycleError::StaleContext);
        }
    }
    Ok(())
}

pub(super) async fn transition_snapshot_candidates(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    snapshot_id: &PlanningSnapshotId,
    accepted: bool,
    event_sequence: u64,
) -> Result<(), LifecycleError> {
    let candidates = snapshot_candidates(connection, workspace_id, snapshot_id).await?;
    for (revision_id, candidate, status) in candidates {
        if status == "accepted" {
            continue;
        }
        if status != "candidate" {
            return Err(LifecycleError::StaleContext);
        }
        if accepted {
            connection
                .sql_execute(
                    "UPDATE coordination_sequence_candidate_projection
                     SET review_status = 'superseded', last_event_sequence = ?
                     WHERE workspace_id = ? AND sequence_path = ?
                       AND review_status = 'accepted' AND revision_id <> ?",
                    vec![
                        Value::Integer(to_i64(event_sequence)?),
                        Value::Text(workspace_id.to_string()),
                        Value::Text(candidate.sequence_path.to_string()),
                        Value::Text(revision_id.to_string()),
                    ],
                )
                .await?;
        }
        let next = if accepted { "accepted" } else { "rejected" };
        let affected = connection
            .sql_execute(
                "UPDATE coordination_sequence_candidate_projection
                 SET review_status = ?, last_event_sequence = ?
                 WHERE workspace_id = ? AND revision_id = ?
                   AND sequence_digest = ? AND review_status = 'candidate'",
                vec![
                    Value::Text(next.to_owned()),
                    Value::Integer(to_i64(event_sequence)?),
                    Value::Text(workspace_id.to_string()),
                    Value::Text(revision_id.to_string()),
                    Value::Text(candidate.sequence_digest),
                ],
            )
            .await?;
        if affected != 1 {
            return Err(LifecycleError::StaleContext);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn clear_for_rebuild(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute_batch("DELETE FROM coordination_sequence_candidate_projection;")
        .await?;
    clear_graph_projection_for_replay(connection).await?;
    Ok(())
}

#[cfg(test)]
pub(super) async fn clear_graph_projection_for_replay(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    connection
        .sql_execute_batch(
            "DELETE FROM coordination_sequence_edge_projection;
             DELETE FROM coordination_sequence_declaration_projection;
             DELETE FROM coordination_sequence_projection;",
        )
        .await?;
    Ok(())
}

pub(super) async fn purge_workspace(
    connection: &Connection,
    workspace_id: &WorkspaceId,
) -> Result<(), LifecycleError> {
    let workspace = Value::Text(workspace_id.to_string());
    for table in [
        "coordination_sequence_candidate_projection",
        "coordination_sequence_edge_projection",
        "coordination_sequence_declaration_projection",
        "coordination_sequence_projection",
        "coordination_sequence_receipts",
        "coordination_sequence_events",
    ] {
        connection
            .sql_execute(
                &format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![workspace.clone()],
            )
            .await?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) async fn projection_snapshot_bytes(
    connection: &Connection,
) -> Result<Vec<u8>, LifecycleError> {
    projection_bytes(connection).await
}

async fn role_command_digest(
    connection: &Connection,
    event_id: &EventId,
    command_kind: &str,
) -> Result<String, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT command_digest FROM coordination_role_events
             WHERE event_id = ? AND command_kind = ? LIMIT 2",
            vec![
                Value::Text(event_id.to_string()),
                Value::Text(command_kind.to_owned()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("sequence fact has no role-event envelope".into())
    })?;
    let digest = row.get::<String>(0)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "sequence fact has ambiguous role-event envelopes".into(),
        ));
    }
    Ok(digest)
}

async fn validate_existing_event(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
    edit: &SequenceEditedEvent,
    fact_json: &str,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT event_id, workspace_sequence, workspace_id, kind, sequence_path,
                    generation, sequence_digest, fact_json
             FROM coordination_sequence_events WHERE sequence = ? LIMIT 1",
            vec![Value::Integer(to_i64(event_sequence)?)],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("sequence event conflict lost its existing row".into())
    })?;
    if row.get::<String>(0)? != event_id.to_string()
        || from_i64(row.get::<i64>(1)?)? != workspace_sequence
        || row.get::<String>(2)? != workspace_id.to_string()
        || row.get::<String>(3)? != "edited"
        || row.get::<String>(4)? != edit.sequence_path.to_string()
        || from_i64(row.get::<i64>(5)?)? != edit.generation
        || row.get::<String>(6)? != edit.sequence_digest
        || row.get::<String>(7)? != fact_json
    {
        return Err(LifecycleError::Corrupt(
            "sequence event diverges from its role-event envelope".into(),
        ));
    }
    Ok(())
}

async fn validate_existing_reopen_event(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
    reopen: &SequenceReopenedEvent,
    fact_json: &str,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT event_id, workspace_sequence, workspace_id, kind, sequence_path,
                    generation, sequence_digest, fact_json
             FROM coordination_sequence_events WHERE sequence = ? LIMIT 1",
            vec![Value::Integer(to_i64(event_sequence)?)],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("sequence reopen conflict lost its existing row".into())
    })?;
    if row.get::<String>(0)? != event_id.to_string()
        || from_i64(row.get::<i64>(1)?)? != workspace_sequence
        || row.get::<String>(2)? != workspace_id.to_string()
        || row.get::<String>(3)? != "reopened"
        || row.get::<String>(4)? != reopen.sequence_path.to_string()
        || from_i64(row.get::<i64>(5)?)? != reopen.to_generation
        || row.get::<String>(6)? != reopen.sequence_digest
        || row.get::<String>(7)? != fact_json
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen event diverges from its role-event envelope".into(),
        ));
    }
    Ok(())
}

async fn validate_existing_receipt(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event_id: &EventId,
    workspace_sequence: u64,
    edit: &SequenceEditedEvent,
    command_digest: &str,
    result_json: &str,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT event_id, sequence_path, generation, command_digest, result_json
             FROM coordination_sequence_receipts
             WHERE workspace_id = ? AND workspace_sequence = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("sequence receipt conflict lost its existing row".into())
    })?;
    if row.get::<String>(0)? != event_id.to_string()
        || row.get::<String>(1)? != edit.sequence_path.to_string()
        || from_i64(row.get::<i64>(2)?)? != edit.generation
        || row.get::<String>(3)? != command_digest
        || row.get::<String>(4)? != result_json
    {
        return Err(LifecycleError::Corrupt(
            "sequence receipt diverges from its event and result".into(),
        ));
    }
    Ok(())
}

async fn validate_existing_reopen_receipt(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    event_id: &EventId,
    workspace_sequence: u64,
    reopen: &SequenceReopenedEvent,
    command_digest: &str,
    result_json: &str,
) -> Result<(), LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT event_id, sequence_path, generation, command_digest, result_json
             FROM coordination_sequence_receipts
             WHERE workspace_id = ? AND workspace_sequence = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("sequence reopen receipt conflict lost its row".into())
    })?;
    if row.get::<String>(0)? != event_id.to_string()
        || row.get::<String>(1)? != reopen.sequence_path.to_string()
        || from_i64(row.get::<i64>(2)?)? != reopen.to_generation
        || row.get::<String>(3)? != command_digest
        || row.get::<String>(4)? != result_json
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen receipt diverges from its event and result".into(),
        ));
    }
    Ok(())
}

async fn read_events(
    connection: &Connection,
    workspace: Option<&WorkspaceId>,
    through_sequence: Option<u64>,
) -> Result<Vec<StoredSequenceEvent>, LifecycleError> {
    let (sql, values) = match (workspace, through_sequence) {
        (Some(workspace), Some(through)) => (
            "SELECT sequence, event_id, workspace_sequence, workspace_id, kind,
                    sequence_path, generation, sequence_digest, fact_json
             FROM coordination_sequence_events
             WHERE workspace_id = ? AND sequence <= ? ORDER BY sequence",
            vec![
                Value::Text(workspace.to_string()),
                Value::Integer(to_i64(through)?),
            ],
        ),
        (Some(workspace), None) => (
            "SELECT sequence, event_id, workspace_sequence, workspace_id, kind,
                    sequence_path, generation, sequence_digest, fact_json
             FROM coordination_sequence_events
             WHERE workspace_id = ? ORDER BY sequence",
            vec![Value::Text(workspace.to_string())],
        ),
        (None, None) => (
            "SELECT sequence, event_id, workspace_sequence, workspace_id, kind,
                    sequence_path, generation, sequence_digest, fact_json
             FROM coordination_sequence_events ORDER BY sequence",
            Vec::<Value>::new(),
        ),
        _ => {
            return Err(LifecycleError::Corrupt(
                "invalid sequence-ledger read scope".into(),
            ));
        }
    };
    let mut rows = connection.sql_query(sql, values).await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        events.push(StoredSequenceEvent {
            sequence: from_i64(row.get::<i64>(0)?)?,
            event_id: row.get::<String>(1)?,
            workspace_sequence: from_i64(row.get::<i64>(2)?)?,
            workspace_id: row.get::<String>(3)?,
            kind: row.get::<String>(4)?,
            sequence_path: row.get::<String>(5)?,
            generation: from_i64(row.get::<i64>(6)?)?,
            sequence_digest: row.get::<String>(7)?,
            fact_json: row.get::<String>(8)?,
        });
    }
    Box::pin(validate_reopen_events(connection, &events)).await?;
    Ok(events)
}

async fn read_sequence_events(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
) -> Result<Vec<StoredSequenceEvent>, LifecycleError> {
    let events = read_sequence_events_unvalidated(connection, workspace_id, sequence_path).await?;
    Box::pin(validate_reopen_events(connection, &events)).await?;
    Ok(events)
}

async fn read_sequence_events_unvalidated(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    sequence_path: &HierarchyPath,
) -> Result<Vec<StoredSequenceEvent>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT sequence, event_id, workspace_sequence, workspace_id, kind,
                    sequence_path, generation, sequence_digest, fact_json
             FROM coordination_sequence_events
             WHERE workspace_id = ? AND sequence_path = ? ORDER BY sequence",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(sequence_path.to_string()),
            ],
        )
        .await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        events.push(StoredSequenceEvent {
            sequence: from_i64(row.get::<i64>(0)?)?,
            event_id: row.get::<String>(1)?,
            workspace_sequence: from_i64(row.get::<i64>(2)?)?,
            workspace_id: row.get::<String>(3)?,
            kind: row.get::<String>(4)?,
            sequence_path: row.get::<String>(5)?,
            generation: from_i64(row.get::<i64>(6)?)?,
            sequence_digest: row.get::<String>(7)?,
            fact_json: row.get::<String>(8)?,
        });
    }
    Ok(events)
}

fn reduce_events(events: &[StoredSequenceEvent]) -> Result<ReducedSequenceState, LifecycleError> {
    let mut state = ReducedSequenceState::default();
    let mut prior_sequence = 0;
    let mut workspace_sequences = BTreeMap::<String, u64>::new();
    for stored in events {
        if stored.sequence <= prior_sequence {
            return Err(LifecycleError::Corrupt(
                "sequence ledger order is not strictly increasing".into(),
            ));
        }
        prior_sequence = stored.sequence;
        let prior_workspace = workspace_sequences
            .insert(stored.workspace_id.clone(), stored.workspace_sequence)
            .unwrap_or(0);
        if stored.workspace_sequence <= prior_workspace {
            return Err(LifecycleError::Corrupt(
                "sequence workspace order is not strictly increasing".into(),
            ));
        }
        if stored.kind == "reopened" {
            reduce_sequence_reopen(&mut state, stored)?;
            continue;
        }
        if stored.kind != "edited" {
            return Err(LifecycleError::Corrupt(format!(
                "unsupported sequence fact kind '{}'",
                stored.kind
            )));
        }
        let edit = serde_json::from_str::<SequenceEditedEvent>(&stored.fact_json)?;
        if edit.sequence_path.to_string() != stored.sequence_path
            || edit.generation != stored.generation
            || edit.sequence_digest != stored.sequence_digest
        {
            return Err(LifecycleError::Corrupt(
                "sequence fact identity fields diverge".into(),
            ));
        }
        let sequence = HierarchyPath::parse(&stored.sequence_path)?;
        let digest =
            validate_stored_graph(&sequence, edit.declarations.clone(), edit.edges.clone())
                .map_err(|error| {
                    LifecycleError::Corrupt(format!("invalid sequence graph: {error}"))
                })?;
        if digest.as_str() != stored.sequence_digest {
            return Err(LifecycleError::Corrupt(
                "sequence graph digest diverges from its fact".into(),
            ));
        }
        let graph_key = format!("{}\u{0}{}", stored.workspace_id, stored.sequence_path);
        let previous = state.graphs.get(&graph_key);
        if previous.is_some_and(|graph| stored.generation <= graph.generation)
            || previous.is_none() && stored.generation == 0
        {
            return Err(LifecycleError::Corrupt(
                "sequence edit generation is duplicated or out of order".into(),
            ));
        }

        let current_paths = edit
            .declarations
            .iter()
            .map(|declaration| declaration.path.clone())
            .collect::<BTreeSet<_>>();
        let previous_paths = previous
            .map(|graph| {
                graph
                    .declarations
                    .iter()
                    .map(|declaration| declaration.path.clone())
                    .collect::<BTreeSet<_>>()
            })
            .unwrap_or_default();
        let removed = previous_paths
            .difference(&current_paths)
            .cloned()
            .collect::<BTreeSet<_>>();
        let tombstones = edit
            .tombstoned_paths
            .iter()
            .map(ToString::to_string)
            .collect::<BTreeSet<_>>();
        if removed != tombstones || tombstones.len() != edit.tombstoned_paths.len() {
            return Err(LifecycleError::Corrupt(
                "sequence tombstones diverge from the graph transition".into(),
            ));
        }
        let allocated = edit
            .allocated_paths
            .iter()
            .map(ToString::to_string)
            .collect::<BTreeSet<_>>();
        let declared = current_paths
            .difference(&previous_paths)
            .cloned()
            .collect::<BTreeSet<_>>();
        if allocated != declared || allocated.len() != edit.allocated_paths.len() {
            return Err(LifecycleError::Corrupt(
                "sequence allocations diverge from the graph transition".into(),
            ));
        }
        for path in &declared {
            let key = format!("{}\u{0}{path}", stored.workspace_id);
            if state.declarations.contains_key(&key) {
                return Err(LifecycleError::Corrupt(
                    "removed sequence declaration path was reused".into(),
                ));
            }
        }

        for declaration in &edit.declarations {
            let key = format!("{}\u{0}{}", stored.workspace_id, declaration.path);
            if let Some(current) = state.declarations.get(&key)
                && current.status == "materialized"
            {
                if current.declaration != *declaration {
                    return Err(LifecycleError::Corrupt(
                        "materialized sequence declaration was revised".into(),
                    ));
                }
                continue;
            }
            state.declarations.insert(
                key,
                DeclarationProjection {
                    sequence_path: stored.sequence_path.clone(),
                    declaration: declaration.clone(),
                    status: "declared",
                    sequence_generation: stored.generation,
                    sequence_digest: stored.sequence_digest.clone(),
                    materialized_cycle_generation: None,
                    publication_basis_json: None,
                    last_event_sequence: stored.sequence,
                },
            );
        }
        for path in removed {
            let key = format!("{}\u{0}{path}", stored.workspace_id);
            let declaration = state.declarations.get_mut(&key).ok_or_else(|| {
                LifecycleError::Corrupt("sequence removal has no declaration history".into())
            })?;
            if declaration.status != "declared" {
                return Err(LifecycleError::Corrupt(
                    "sequence removal targets a non-declared status".into(),
                ));
            }
            declaration.status = "removed";
            declaration.sequence_generation = stored.generation;
            declaration.sequence_digest = stored.sequence_digest.clone();
            declaration.last_event_sequence = stored.sequence;
        }
        state.graphs.insert(
            graph_key,
            GraphProjection {
                generation: stored.generation,
                sequence_digest: stored.sequence_digest.clone(),
                declarations: edit.declarations,
                edges: edit.edges,
                last_event_sequence: stored.sequence,
            },
        );
    }
    Ok(state)
}

fn reduce_sequence_reopen(
    state: &mut ReducedSequenceState,
    stored: &StoredSequenceEvent,
) -> Result<(), LifecycleError> {
    let reopen = serde_json::from_str::<SequenceReopenedEvent>(&stored.fact_json)?;
    if reopen.sequence_path.to_string() != stored.sequence_path
        || reopen.to_generation != stored.generation
        || reopen.sequence_digest != stored.sequence_digest
        || reopen.from_generation.checked_add(1) != Some(reopen.to_generation)
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen fact identity fields diverge".into(),
        ));
    }
    let sequence = HierarchyPath::parse(&stored.sequence_path)?;
    let digest =
        validate_stored_graph(&sequence, reopen.declarations.clone(), reopen.edges.clone())
            .map_err(|error| {
                LifecycleError::Corrupt(format!("invalid reopened sequence graph: {error}"))
            })?;
    if digest.as_str() != reopen.sequence_digest {
        return Err(LifecycleError::Corrupt(
            "reopened sequence graph digest diverges".into(),
        ));
    }
    let graph_key = format!("{}\u{0}{}", stored.workspace_id, stored.sequence_path);
    let previous = state.graphs.get(&graph_key).ok_or_else(|| {
        LifecycleError::Corrupt("sequence reopen has no prior graph authority".into())
    })?;
    if previous.generation != reopen.from_generation
        || previous.sequence_digest != reopen.sequence_digest
        || previous.declarations != reopen.declarations
        || previous.edges != reopen.edges
    {
        return Err(LifecycleError::Corrupt(
            "sequence reopen did not copy its exact prior graph".into(),
        ));
    }
    if reopen.declaration_states.len() != reopen.declarations.len() {
        return Err(LifecycleError::Corrupt(
            "sequence reopen declaration currentness is incomplete".into(),
        ));
    }
    let mut seen = BTreeSet::new();
    for declaration in &reopen.declaration_states {
        if !seen.insert(declaration.declaration.path.clone()) {
            return Err(LifecycleError::Corrupt(
                "sequence reopen declaration currentness is duplicated".into(),
            ));
        }
        if !reopen
            .declarations
            .iter()
            .any(|expected| expected == &declaration.declaration)
        {
            return Err(LifecycleError::Corrupt(
                "sequence reopen currentness references a different graph".into(),
            ));
        }
        let key = format!(
            "{}\u{0}{}",
            stored.workspace_id, declaration.declaration.path
        );
        let prior = state.declarations.get(&key).ok_or_else(|| {
            LifecycleError::Corrupt("sequence reopen currentness has no declaration history".into())
        })?;
        if prior.declaration != declaration.declaration {
            return Err(LifecycleError::Corrupt(
                "sequence reopen changed immutable declaration content".into(),
            ));
        }
        let next = match declaration.status.as_str() {
            "declared" => {
                if declaration.sequence_generation != reopen.from_generation
                    || declaration.sequence_digest != reopen.sequence_digest
                    || declaration.materialized_cycle_generation.is_some()
                    || declaration.publication_basis_json.is_some()
                {
                    return Err(LifecycleError::Corrupt(
                        "sequence reopen future declaration basis diverges".into(),
                    ));
                }
                DeclarationProjection {
                    sequence_path: stored.sequence_path.clone(),
                    declaration: declaration.declaration.clone(),
                    status: "declared",
                    sequence_generation: reopen.to_generation,
                    sequence_digest: reopen.sequence_digest.clone(),
                    materialized_cycle_generation: None,
                    publication_basis_json: None,
                    last_event_sequence: stored.sequence,
                }
            }
            "materialized" => {
                if declaration.materialized_cycle_generation.is_none()
                    || declaration.publication_basis_json.is_none()
                {
                    return Err(LifecycleError::Corrupt(
                        "sequence reopen materialized declaration basis is incomplete".into(),
                    ));
                }
                DeclarationProjection {
                    sequence_path: stored.sequence_path.clone(),
                    declaration: declaration.declaration.clone(),
                    status: "materialized",
                    sequence_generation: declaration.sequence_generation,
                    sequence_digest: declaration.sequence_digest.clone(),
                    materialized_cycle_generation: declaration.materialized_cycle_generation,
                    publication_basis_json: declaration.publication_basis_json.clone(),
                    last_event_sequence: declaration.last_event_sequence,
                }
            }
            _ => {
                return Err(LifecycleError::Corrupt(
                    "sequence reopen graph contains non-current history".into(),
                ));
            }
        };
        state.declarations.insert(key, next);
    }
    state.graphs.insert(
        graph_key,
        GraphProjection {
            generation: reopen.to_generation,
            sequence_digest: reopen.sequence_digest,
            declarations: reopen.declarations,
            edges: reopen.edges,
            last_event_sequence: stored.sequence,
        },
    );
    Ok(())
}

async fn rewrite_workspace_projection(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    state: &ReducedSequenceState,
) -> Result<(), LifecycleError> {
    let workspace = workspace_id.to_string();
    for table in [
        "coordination_sequence_edge_projection",
        "coordination_sequence_declaration_projection",
        "coordination_sequence_projection",
    ] {
        connection
            .sql_execute(
                &format!("DELETE FROM {table} WHERE workspace_id = ?"),
                vec![Value::Text(workspace.clone())],
            )
            .await?;
    }
    for (key, graph) in &state.graphs {
        let Some((event_workspace, sequence_path)) = key.split_once('\0') else {
            return Err(LifecycleError::Corrupt(
                "sequence projection key is malformed".into(),
            ));
        };
        if event_workspace != workspace {
            continue;
        }
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_projection (
                    workspace_id, sequence_path, generation, sequence_digest,
                    declarations_json, edges_json, last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(sequence_path.to_owned()),
                    Value::Integer(to_i64(graph.generation)?),
                    Value::Text(graph.sequence_digest.clone()),
                    Value::Text(serde_json::to_string(&graph.declarations)?),
                    Value::Text(serde_json::to_string(&graph.edges)?),
                    Value::Integer(to_i64(graph.last_event_sequence)?),
                ],
            )
            .await?;
        for edge in &graph.edges {
            connection
                .sql_execute(
                    "INSERT INTO coordination_sequence_edge_projection (
                        workspace_id, sequence_path, cycle_path, depends_on,
                        sequence_generation, last_event_sequence
                     ) VALUES (?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(workspace.clone()),
                        Value::Text(sequence_path.to_owned()),
                        Value::Text(edge.cycle_path.clone()),
                        Value::Text(edge.depends_on.clone()),
                        Value::Integer(to_i64(graph.generation)?),
                        Value::Integer(to_i64(graph.last_event_sequence)?),
                    ],
                )
                .await?;
        }
    }
    for (key, declaration) in &state.declarations {
        let Some((event_workspace, cycle_path)) = key.split_once('\0') else {
            return Err(LifecycleError::Corrupt(
                "sequence declaration key is malformed".into(),
            ));
        };
        if event_workspace != workspace {
            continue;
        }
        connection
            .sql_execute(
                "INSERT INTO coordination_sequence_declaration_projection (
                    workspace_id, sequence_path, cycle_path, declaration_json,
                    status, sequence_generation, sequence_digest,
                    materialized_cycle_generation, publication_basis_json,
                    last_event_sequence
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                vec![
                    Value::Text(workspace.clone()),
                    Value::Text(declaration.sequence_path.clone()),
                    Value::Text(cycle_path.to_owned()),
                    Value::Text(serde_json::to_string(&declaration.declaration)?),
                    Value::Text(declaration.status.to_owned()),
                    Value::Integer(to_i64(declaration.sequence_generation)?),
                    Value::Text(declaration.sequence_digest.clone()),
                    declaration
                        .materialized_cycle_generation
                        .map(to_i64)
                        .transpose()?
                        .map_or(Value::Null, Value::Integer),
                    declaration
                        .publication_basis_json
                        .clone()
                        .map_or(Value::Null, Value::Text),
                    Value::Integer(to_i64(declaration.last_event_sequence)?),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn validate_role_event_links(connection: &Connection) -> Result<(), CoordinationStoreError> {
    let sequence_events = read_events(connection, None, None)
        .await
        .map_err(as_corrupt)?;
    for event in &sequence_events {
        let command_kind = if event.kind == "edited" {
            "sequence_edited"
        } else {
            "direct_reopened"
        };
        let mut rows = connection
            .sql_query(
                "SELECT event_id, workspace_sequence, workspace_id, subject_path, payload_json
                 FROM coordination_role_events
                 WHERE sequence = ? AND command_kind = ? LIMIT 2",
                vec![
                    Value::Integer(to_i64(event.sequence).map_err(as_corrupt)?),
                    Value::Text(command_kind.to_owned()),
                ],
            )
            .await?;
        let row = rows
            .next()
            .await?
            .ok_or_else(|| corrupt(event.sequence, "sequence event has no role-event envelope"))?;
        if rows.next().await?.is_some()
            || row.get::<String>(0)? != event.event_id
            || u64::try_from(row.get::<i64>(1)?).ok() != Some(event.workspace_sequence)
            || row.get::<String>(2)? != event.workspace_id
            || row.get::<String>(3)? != event.sequence_path
        {
            return Err(corrupt(
                event.sequence,
                "sequence event identity diverges from its role-event envelope",
            ));
        }
        let payload = serde_json::from_str::<serde_json::Value>(&row.get::<String>(4)?)
            .map_err(|error| corrupt(event.sequence, format!("invalid role payload: {error}")))?;
        let fact_field = if event.kind == "edited" {
            "edit"
        } else {
            "sequence_reopen"
        };
        let edit = payload.get(fact_field).ok_or_else(|| {
            corrupt(
                event.sequence,
                "sequence role-event envelope has no semantic fact",
            )
        })?;
        let authority = serde_json::from_str::<serde_json::Value>(&event.fact_json)
            .map_err(|error| corrupt(event.sequence, format!("invalid authority fact: {error}")))?;
        if edit != &authority {
            return Err(corrupt(
                event.sequence,
                "sequence event fact diverges from its role-event envelope",
            ));
        }
    }
    let mut rows = connection
        .sql_query(
            "SELECT role.sequence
             FROM coordination_role_events role
             LEFT JOIN coordination_sequence_events event ON event.sequence = role.sequence
             WHERE (role.command_kind = 'sequence_edited'
                    OR (role.command_kind = 'direct_reopened'
                        AND json_type(role.payload_json, '$.sequence_reopen') IS NOT NULL))
               AND event.sequence IS NULL
             ORDER BY role.sequence LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    if let Some(row) = rows.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?).unwrap_or(0);
        return Err(corrupt(
            sequence,
            "sequence role event has no semantic authority fact",
        ));
    }
    Ok(())
}

async fn validate_receipts(connection: &Connection) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT event.sequence
             FROM coordination_sequence_events event
             LEFT JOIN coordination_sequence_receipts receipt
               ON receipt.workspace_id = event.workspace_id
              AND receipt.event_id = event.event_id
              AND receipt.workspace_sequence = event.workspace_sequence
             LEFT JOIN coordination_role_events role ON role.sequence = event.sequence
             WHERE receipt.event_id IS NULL
                OR receipt.sequence_path <> event.sequence_path
                OR receipt.generation <> event.generation
                OR receipt.command_digest <> role.command_digest
             ORDER BY event.sequence LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    if let Some(row) = rows.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?).unwrap_or(0);
        return Err(corrupt(
            sequence,
            "sequence fact, role envelope, and receipt differ",
        ));
    }
    let mut results = connection
        .sql_query(
            "SELECT event.sequence, event.fact_json, receipt.result_json
             FROM coordination_sequence_events event
             JOIN coordination_sequence_receipts receipt
               ON receipt.workspace_id = event.workspace_id
              AND receipt.event_id = event.event_id
              AND receipt.workspace_sequence = event.workspace_sequence
             ORDER BY event.sequence",
            Vec::<Value>::new(),
        )
        .await?;
    while let Some(row) = results.next().await? {
        let sequence = u64::try_from(row.get::<i64>(0)?).unwrap_or(0);
        let fact_json = row.get::<String>(1)?;
        let event = serde_json::from_str::<serde_json::Value>(&fact_json)
            .map_err(|error| corrupt(sequence, format!("invalid sequence event fact: {error}")))?;
        let expected_result_json = if event.get("from_generation").is_some() {
            let mut role_rows = connection
                .sql_query(
                    "SELECT payload_json FROM coordination_role_events WHERE sequence = ?",
                    vec![Value::Integer(to_i64(sequence).map_err(as_corrupt)?)],
                )
                .await?;
            let role = role_rows.next().await?.ok_or_else(|| {
                corrupt(sequence, "sequence reopen has no direct receipt envelope")
            })?;
            let payload = serde_json::from_str::<serde_json::Value>(&role.get::<String>(0)?)
                .map_err(|error| corrupt(sequence, format!("invalid direct receipt: {error}")))?;
            let receipt = serde_json::from_value::<StoredReopenReceipt>(payload["receipt"].clone())
                .map_err(|error| {
                    corrupt(sequence, format!("invalid stored direct receipt: {error}"))
                })?;
            serde_json::to_string(receipt.result())
                .map_err(|error| corrupt(sequence, format!("invalid direct result: {error}")))?
        } else {
            let edit = serde_json::from_value::<SequenceEditedEvent>(event).map_err(|error| {
                corrupt(sequence, format!("invalid sequence event fact: {error}"))
            })?;
            canonical_sequence_edit_result(&edit)
                .map_err(|error| {
                    corrupt(
                        sequence,
                        format!("invalid sequence receipt result: {error}"),
                    )
                })?
                .1
        };
        if row.get::<String>(2)? != expected_result_json {
            return Err(corrupt(
                sequence,
                "sequence receipt result differs from its immutable event",
            ));
        }
    }
    let mut extra = connection
        .sql_query(
            "SELECT receipt.workspace_sequence
             FROM coordination_sequence_receipts receipt
             LEFT JOIN coordination_sequence_events event
               ON event.workspace_id = receipt.workspace_id
              AND event.event_id = receipt.event_id
             WHERE event.event_id IS NULL LIMIT 1",
            Vec::<Value>::new(),
        )
        .await?;
    if extra.next().await?.is_some() {
        return Err(corrupt(0, "sequence receipt has no authority fact"));
    }
    Ok(())
}

fn projection_bytes_from_state(state: &ReducedSequenceState) -> Result<Vec<u8>, LifecycleError> {
    let mut graphs = Vec::new();
    for (key, graph) in &state.graphs {
        let (workspace_id, sequence_path) = key
            .split_once('\0')
            .ok_or_else(|| LifecycleError::Corrupt("invalid sequence graph key".into()))?;
        graphs.push(serde_json::json!({
            "workspace_id": workspace_id,
            "sequence_path": sequence_path,
            "generation": graph.generation,
            "sequence_digest": graph.sequence_digest,
            "declarations_json": serde_json::to_string(&graph.declarations)?,
            "edges_json": serde_json::to_string(&graph.edges)?,
            "last_event_sequence": graph.last_event_sequence,
        }));
    }
    let mut declarations = Vec::new();
    for (key, declaration) in &state.declarations {
        let (workspace_id, cycle_path) = key
            .split_once('\0')
            .ok_or_else(|| LifecycleError::Corrupt("invalid sequence declaration key".into()))?;
        declarations.push(serde_json::json!({
            "workspace_id": workspace_id,
            "sequence_path": declaration.sequence_path,
            "cycle_path": cycle_path,
            "declaration_json": serde_json::to_string(&declaration.declaration)?,
            "status": declaration.status,
            "sequence_generation": declaration.sequence_generation,
            "sequence_digest": declaration.sequence_digest,
            "materialized_cycle_generation": declaration.materialized_cycle_generation,
            "publication_basis_json": declaration.publication_basis_json,
            "last_event_sequence": declaration.last_event_sequence,
        }));
    }
    let mut edges = Vec::new();
    for (key, graph) in &state.graphs {
        let (workspace_id, sequence_path) = key
            .split_once('\0')
            .ok_or_else(|| LifecycleError::Corrupt("invalid sequence edge key".into()))?;
        for edge in &graph.edges {
            edges.push(serde_json::json!({
                "workspace_id": workspace_id,
                "sequence_path": sequence_path,
                "cycle_path": edge.cycle_path,
                "depends_on": edge.depends_on,
                "sequence_generation": graph.generation,
                "last_event_sequence": graph.last_event_sequence,
            }));
        }
    }
    serde_json::to_vec(&serde_json::json!({
        "graphs": graphs,
        "declarations": declarations,
        "edges": edges,
        "candidates": [],
    }))
    .map_err(LifecycleError::Serialize)
}

#[cfg(test)]
async fn projection_bytes(connection: &Connection) -> Result<Vec<u8>, LifecycleError> {
    projection_bytes_scoped(connection, None).await
}

async fn projection_bytes_for_authority(
    connection: &Connection,
    scope: Option<(&WorkspaceId, &HierarchyPath)>,
    authority: &ReducedSequenceState,
) -> Result<Vec<u8>, LifecycleError> {
    projection_bytes_scoped_with_materialization_normalization(connection, scope, Some(authority))
        .await
}

#[cfg(test)]
async fn projection_bytes_scoped(
    connection: &Connection,
    scope: Option<(&WorkspaceId, &HierarchyPath)>,
) -> Result<Vec<u8>, LifecycleError> {
    projection_bytes_scoped_with_materialization_normalization(connection, scope, None).await
}

async fn projection_bytes_scoped_with_materialization_normalization(
    connection: &Connection,
    scope: Option<(&WorkspaceId, &HierarchyPath)>,
    authority: Option<&ReducedSequenceState>,
) -> Result<Vec<u8>, LifecycleError> {
    let mut graphs = Vec::new();
    let (sql, values) = projection_query(
        "SELECT workspace_id, sequence_path, generation, sequence_digest,
                declarations_json, edges_json, last_event_sequence
         FROM coordination_sequence_projection",
        "workspace_id, sequence_path",
        scope,
    );
    let mut rows = connection.sql_query(&sql, values).await?;
    while let Some(row) = rows.next().await? {
        graphs.push(serde_json::json!({
            "workspace_id": row.get::<String>(0)?,
            "sequence_path": row.get::<String>(1)?,
            "generation": row.get::<i64>(2)?,
            "sequence_digest": row.get::<String>(3)?,
            "declarations_json": row.get::<String>(4)?,
            "edges_json": row.get::<String>(5)?,
            "last_event_sequence": row.get::<i64>(6)?,
        }));
    }
    let mut declarations = Vec::new();
    let declaration_query = "SELECT workspace_id, sequence_path, cycle_path, declaration_json,
                status, sequence_generation, sequence_digest,
                materialized_cycle_generation, publication_basis_json,
                last_event_sequence
         FROM coordination_sequence_declaration_projection";
    let (sql, values) = projection_query(declaration_query, "workspace_id, cycle_path", scope);
    let mut rows = connection.sql_query(&sql, values).await?;
    while let Some(row) = rows.next().await? {
        let workspace_id = row.get::<String>(0)?;
        let cycle_path = row.get::<String>(2)?;
        let mut status = row.get::<String>(4)?;
        let mut materialized_cycle_generation = row.get::<Option<i64>>(7)?;
        let mut publication_basis_json = row.get::<Option<String>>(8)?;
        let mut last_event_sequence = row.get::<i64>(9)?;
        let key = format!("{workspace_id}\u{0}{cycle_path}");
        if status == "materialized"
            && let Some(expected) = authority.and_then(|state| state.declarations.get(&key))
            && expected.status == "declared"
        {
            status = "declared".into();
            materialized_cycle_generation = None;
            publication_basis_json = None;
            last_event_sequence = to_i64(expected.last_event_sequence)?;
        }
        declarations.push(serde_json::json!({
            "workspace_id": workspace_id,
            "sequence_path": row.get::<String>(1)?,
            "cycle_path": cycle_path,
            "declaration_json": row.get::<String>(3)?,
            "status": status,
            "sequence_generation": row.get::<i64>(5)?,
            "sequence_digest": row.get::<String>(6)?,
            "materialized_cycle_generation": materialized_cycle_generation,
            "publication_basis_json": publication_basis_json,
            "last_event_sequence": last_event_sequence,
        }));
    }
    let mut edges = Vec::new();
    let (sql, values) = projection_query(
        "SELECT workspace_id, sequence_path, cycle_path, depends_on,
                sequence_generation, last_event_sequence
         FROM coordination_sequence_edge_projection",
        "workspace_id, sequence_path, cycle_path, depends_on",
        scope,
    );
    let mut rows = connection.sql_query(&sql, values).await?;
    while let Some(row) = rows.next().await? {
        edges.push(serde_json::json!({
            "workspace_id": row.get::<String>(0)?,
            "sequence_path": row.get::<String>(1)?,
            "cycle_path": row.get::<String>(2)?,
            "depends_on": row.get::<String>(3)?,
            "sequence_generation": row.get::<i64>(4)?,
            "last_event_sequence": row.get::<i64>(5)?,
        }));
    }
    serde_json::to_vec(&serde_json::json!({
        "graphs": graphs,
        "declarations": declarations,
        "edges": edges,
        "candidates": [],
    }))
    .map_err(LifecycleError::Serialize)
}

async fn validate_candidate_projection(
    connection: &Connection,
) -> Result<(), CoordinationStoreError> {
    let mut rows = connection
        .sql_query(
            "SELECT candidate.workspace_id, candidate.sequence_path, candidate.generation,
                    candidate.revision_id, candidate.sequence_digest,
                    candidate.candidate_json, candidate.review_status,
                    revision.revision_path, revision.entity_path
             FROM coordination_sequence_candidate_projection candidate
             LEFT JOIN coordination_document_revisions revision
               ON revision.workspace_id = candidate.workspace_id
              AND revision.revision_id = candidate.revision_id
             ORDER BY candidate.workspace_id, candidate.sequence_path,
                      candidate.generation, candidate.sequence_digest",
            Vec::<Value>::new(),
        )
        .await?;
    let mut accepted = BTreeSet::new();
    let mut authority_checks = Vec::new();
    while let Some(row) = rows.next().await? {
        let sequence_path = row.get::<String>(1)?;
        let generation = from_i64(row.get::<i64>(2)?).map_err(as_corrupt)?;
        let revision_path = row
            .get::<Option<String>>(7)?
            .ok_or_else(|| corrupt(0, "sequence candidate has no immutable document revision"))?;
        let entity_path = row
            .get::<Option<String>>(8)?
            .ok_or_else(|| corrupt(0, "sequence candidate revision has no entity path"))?;
        let candidate = serde_json::from_str::<FrozenSequenceCandidate>(&row.get::<String>(5)?)
            .map_err(|error| corrupt(0, format!("invalid sequence candidate: {error}")))?;
        let expected = crate::coordination::renderer::render_sequence_candidate_markdown(
            &candidate.sequence_path,
            candidate.generation,
            &candidate.revision_path,
            &candidate.sequence_digest,
            &candidate.declarations,
            &candidate.edges,
        );
        candidate
            .validate(&expected)
            .map_err(|error| corrupt(0, error.to_string()))?;
        if candidate.sequence_path.to_string() != sequence_path
            || candidate.generation != generation
            || candidate.revision_path.to_string() != revision_path
            || candidate.sequence_digest != row.get::<String>(4)?
            || entity_path != sequence_path
        {
            return Err(corrupt(
                0,
                "sequence candidate identity diverges from its frozen revision",
            ));
        }
        if row.get::<String>(6)? == "accepted"
            && !accepted.insert((row.get::<String>(0)?, sequence_path))
        {
            return Err(corrupt(
                0,
                "sequence has more than one current accepted candidate",
            ));
        }
        authority_checks.push((row.get::<String>(0)?, candidate));
    }
    drop(rows);
    for (workspace_id, candidate) in authority_checks {
        let workspace_id = WorkspaceId::parse(workspace_id)
            .map_err(LifecycleError::from)
            .map_err(as_corrupt)?;
        let graph = validated_graph_at_generation(
            connection,
            &workspace_id,
            &candidate.sequence_path,
            candidate.generation,
        )
        .await
        .map_err(as_corrupt)?;
        if graph_is_absent(&graph) || !candidate_matches_graph(&graph, &candidate) {
            return Err(corrupt(
                0,
                "frozen sequence candidate diverges from typed draft authority",
            ));
        }
    }
    Ok(())
}

fn projection_query(
    selection: &str,
    order_by: &str,
    scope: Option<(&WorkspaceId, &HierarchyPath)>,
) -> (String, Vec<Value>) {
    let (filter, values) = scope.map_or_else(
        || ("", Vec::new()),
        |(workspace_id, sequence_path)| {
            (
                " WHERE workspace_id = ? AND sequence_path = ?",
                vec![
                    Value::Text(workspace_id.to_string()),
                    Value::Text(sequence_path.to_string()),
                ],
            )
        },
    );
    (format!("{selection}{filter} ORDER BY {order_by}"), values)
}

fn to_i64(value: u64) -> Result<i64, LifecycleError> {
    i64::try_from(value).map_err(|_| LifecycleError::Corrupt("sequence value overflow".into()))
}

fn from_i64(value: i64) -> Result<u64, LifecycleError> {
    u64::try_from(value).map_err(|_| LifecycleError::Corrupt("negative sequence value".into()))
}

fn as_corrupt(error: LifecycleError) -> CoordinationStoreError {
    corrupt(0, error.to_string())
}

fn corrupt(sequence: u64, reason: impl Into<String>) -> CoordinationStoreError {
    CoordinationStoreError::CorruptLedger {
        sequence,
        reason: reason.into(),
    }
}
