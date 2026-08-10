use turso::{Connection, Value};

use super::{
    ActionRecord, LifecycleAdvance, LifecycleError, ParentReauthoringOpening, RoleEventPayload,
    SnapshotBasis, StoredActionKind, StoredAssignmentState, WorkspaceId, apply_role_payload,
    next_action_generation, planning_projection_state, project_stage, read_actions_bounded,
    role_cursor, scalar_u64, to_i64, workspace_runtime_by_id,
};
use crate::coordination::{
    domain::{
        AssignmentId, ContextDigest, CoordinationRole, EntityId, EventId, LifecycleDecisionId,
        LifecycleStage,
    },
    parent_reauthoring::{
        AcceptedParentSnapshot, CompletionActionEvidence, ParentCompletionEntity,
        ParentCompletionEvaluator, ParentInterruptedStage, ParentReauthoringActionGeneration,
        ParentReauthoringOpenCommand, ParentReauthoringOpenResult, ParentReauthoringSequence,
        ParentReauthoringSession, ParentReauthoringSessionId,
    },
    parent_reauthoring_storage,
    path::{EntityKind, HierarchyPath},
    sha256,
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure, StoreSql as _},
};

impl CoordinationStore {
    pub(in crate::coordination) async fn open_parent_reauthoring(
        &self,
        command: ParentReauthoringOpenCommand,
    ) -> Result<ParentReauthoringOpenResult, LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = crate::coordination::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::OpenParentReauthoring,
            MutationClassification::LifecycleParentReauthoringOpened,
        )
        .await?;

        if let Some(receipt) =
            parent_reauthoring_storage::find_receipt(&transaction, &command).await?
        {
            transaction.commit().await?;
            return Ok(receipt);
        }

        let runtime = workspace_runtime_by_id(&transaction, command.actor_workspace_id()).await?;
        if runtime.incarnation_id() != command.actor_incarnation() {
            return Err(LifecycleError::AuthorizationDenied(
                "parent reauthoring actor incarnation is stale".into(),
            ));
        }
        let entity =
            resolve_parent_entity(&transaction, command.actor_workspace_id(), &command).await?;
        let project_path = command.scope().project();
        let project_entity_id =
            resolve_project_entity(&transaction, command.actor_workspace_id(), &project_path)
                .await?;
        let accepted =
            accepted_snapshot(&transaction, command.actor_workspace_id(), &project_path).await?;
        let observed_stage =
            project_stage(&transaction, command.actor_workspace_id(), &project_path)
                .await?
                .ok_or_else(|| LifecycleError::NotStarted(project_path.clone()))?;
        let actions =
            completion_actions(&transaction, command.actor_workspace_id(), &project_path).await?;
        let completion_basis = ParentCompletionEvaluator::evaluate(
            command.actor_workspace_id(),
            command.scope().parent(),
            Some(&ParentCompletionEntity::new(
                command.actor_workspace_id().clone(),
                command.scope().parent().clone(),
                entity.archived,
            )),
            Some(&accepted),
            Some(observed_stage),
            &actions,
        )
        .map_err(|reason| LifecycleError::ParentIncomplete {
            path: command.scope().parent().clone(),
            reason,
        })?;
        let current_generation = parent_reauthoring_storage::current_generation(
            &transaction,
            command.actor_workspace_id(),
            entity.id.as_str(),
        )
        .await?;
        if current_generation != command.expected_generation().get() {
            return Err(LifecycleError::StaleGeneration {
                expected: current_generation,
                observed: command.expected_generation().get(),
            });
        }
        if parent_reauthoring_storage::active_project_session(
            &transaction,
            command.actor_workspace_id(),
            project_entity_id.as_str(),
        )
        .await?
        .is_some()
        {
            return Err(LifecycleError::ParentReauthoringActive(
                command.scope().parent().clone(),
            ));
        }
        require_no_active_project_assignment(
            &transaction,
            command.actor_workspace_id(),
            &project_path,
        )
        .await?;

        let author_generation = next_action_generation(
            &transaction,
            command.actor_workspace_id(),
            command.scope().parent(),
            StoredActionKind::Author,
        )
        .await?;
        let author_action_id = AssignmentId::generate();
        let workspace_sequence = role_cursor(&transaction, command.actor_workspace_id())
            .await?
            .checked_add(1)
            .ok_or_else(|| LifecycleError::Corrupt("role cursor overflow".into()))?;
        let interrupted_stage = ParentInterruptedStage::new(observed_stage)?;
        let session = ParentReauthoringSession::open(
            ParentReauthoringSessionId::generate(),
            &command,
            project_entity_id,
            entity.id,
            completion_basis,
            interrupted_stage,
            author_action_id.clone(),
            ParentReauthoringActionGeneration::new(author_generation)?,
            ParentReauthoringSequence::new(workspace_sequence)?,
        )?;
        let action = ActionRecord {
            action_id: author_action_id.to_string(),
            workspace_id: command.actor_workspace_id().clone(),
            project_path: project_path.clone(),
            target_path: command.scope().parent().clone(),
            generation: author_generation,
            role: CoordinationRole::Coordinator,
            action: StoredActionKind::Author,
            stage: LifecycleStage::Reauthoring,
            state: StoredAssignmentState::Pending,
            precedence: 1,
            assignment_id: None,
            planning_snapshot_id: Some(session.completion_basis().snapshot_id().clone()),
            planning_snapshot_digest: Some(session.completion_basis().snapshot_digest().clone()),
            dependencies: Vec::new(),
        };
        let lifecycle_advance = LifecycleAdvance {
            decision_id: LifecycleDecisionId::generate().to_string(),
            from: observed_stage,
            to: LifecycleStage::Reauthoring,
            basis_digest: opening_basis_digest(&command, &session)?,
        };
        let opening = ParentReauthoringOpening {
            command,
            session,
            author_action: action,
            lifecycle_advance,
        };
        let result = opening.session.result();
        append_opened(&transaction, &opening).await?;
        transaction.commit().await?;
        Ok(result)
    }
}

pub(in crate::coordination::lifecycle) struct ResolvedEntity {
    pub(in crate::coordination::lifecycle) id: EntityId,
    pub(in crate::coordination::lifecycle) archived: bool,
}

pub(in crate::coordination::lifecycle) async fn resolve_parent_entity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    command: &ParentReauthoringOpenCommand,
) -> Result<ResolvedEntity, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, kind, archived FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(command.scope().parent().to_string()),
            ],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::UnknownScope(command.scope().parent().clone()))?;
    let id = EntityId::parse(row.get::<String>(0)?)?;
    let kind = parse_entity_kind(&row.get::<String>(1)?)?;
    let archived = row.get::<i64>(2)? != 0;
    if rows.next().await?.is_some() || kind != command.scope().parent().kind() {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring target identity is ambiguous".into(),
        ));
    }
    Ok(ResolvedEntity { id, archived })
}

pub(in crate::coordination::lifecycle) async fn resolve_project_entity(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<EntityId, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id FROM coordination_entity_projection
             WHERE workspace_id = ? AND canonical_path = ? AND kind = 'project'
               AND archived = 0 LIMIT 2",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(project_path.to_string()),
            ],
        )
        .await?;
    let id = rows
        .next()
        .await?
        .ok_or_else(|| LifecycleError::UnknownScope(project_path.clone()))?
        .get::<String>(0)?;
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "project identity is ambiguous".into(),
        ));
    }
    EntityId::parse(id).map_err(LifecycleError::Model)
}

pub(in crate::coordination::lifecycle) async fn accepted_snapshot(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<AcceptedParentSnapshot, LifecycleError> {
    let planning = planning_projection_state(connection, workspace_id, project_path).await?;
    let SnapshotBasis { id, digest } = planning.accepted.ok_or_else(|| {
        LifecycleError::Corrupt("parent reauthoring has no accepted snapshot".into())
    })?;
    let mut rows = connection
        .sql_query(
            "SELECT entity_path FROM coordination_snapshot_revisions
             WHERE snapshot_id = ? ORDER BY entity_path",
            vec![Value::Text(id.to_string())],
        )
        .await?;
    let mut members = Vec::new();
    while let Some(row) = rows.next().await? {
        members.push(HierarchyPath::parse(&row.get::<String>(0)?)?);
    }
    AcceptedParentSnapshot::new(workspace_id.clone(), id, digest, members)
        .map_err(LifecycleError::ParentReauthoring)
}

pub(in crate::coordination::lifecycle) async fn completion_actions(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Vec<CompletionActionEvidence>, LifecycleError> {
    read_actions_bounded(connection, workspace_id, project_path)
        .await?
        .into_iter()
        .filter(|action| action.stage != LifecycleStage::Reauthoring)
        .map(|action| {
            CompletionActionEvidence::persisted(
                action.action_id,
                action.workspace_id,
                action.target_path,
                action.generation,
                action.action.git_action(),
                action.stage,
                action.state == StoredAssignmentState::Accepted,
                false,
                action.planning_snapshot_id,
                action.planning_snapshot_digest,
            )
            .map_err(LifecycleError::ParentReauthoring)
        })
        .collect()
}

pub(in crate::coordination::lifecycle) async fn require_no_active_project_assignment(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<(), LifecycleError> {
    let count = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_action_projection
         WHERE workspace_id = ? AND project_path = ?
           AND invalidated_sequence IS NULL AND state IN ('checked_out', 'blocked')",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(project_path.to_string()),
        ],
    )
    .await?;
    if count != 0 {
        return Err(LifecycleError::ParentReauthoringAssignmentActive(
            project_path.clone(),
        ));
    }
    Ok(())
}

pub(in crate::coordination::lifecycle) fn opening_basis_digest(
    command: &ParentReauthoringOpenCommand,
    session: &ParentReauthoringSession,
) -> Result<ContextDigest, LifecycleError> {
    let material = serde_json::to_vec(&(command, session.completion_basis()))?;
    ContextDigest::parse(sha256::digest_hex(&material)).map_err(LifecycleError::Model)
}

async fn append_opened(
    connection: &Connection,
    opening: &ParentReauthoringOpening,
) -> Result<(), LifecycleError> {
    let workspace_id = opening.command.actor_workspace_id();
    let command_json = serde_json::to_string(&opening.command)?;
    let command_digest = sha256::digest_hex(command_json.as_bytes());
    let prior = scalar_u64(
        connection,
        "SELECT COUNT(*) FROM coordination_role_events
         WHERE workspace_id = ? AND command_digest = ?",
        vec![
            Value::Text(workspace_id.to_string()),
            Value::Text(command_digest.clone()),
        ],
    )
    .await?;
    if prior != 0 {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring role event exists without its receipt".into(),
        ));
    }
    let workspace_sequence = opening.session.opened_sequence().get();
    let event_sequence = scalar_u64(
        connection,
        "SELECT COALESCE(MAX(sequence), 0) + 1 FROM coordination_role_events",
        Vec::new(),
    )
    .await?;
    let event_id = EventId::generate();
    let payload = RoleEventPayload::ParentReauthoringOpened {
        opening: Box::new(opening.clone()),
    };
    connection
        .sql_execute(
            "INSERT INTO coordination_role_events (
                sequence, event_id, workspace_sequence, workspace_id, command_digest,
                command_kind, subject_path, command_json, payload_json
             ) VALUES (?, ?, ?, ?, ?, 'parent_reauthoring_opened', ?, ?, ?)",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Text(command_digest),
                Value::Text(opening.command.scope().parent().to_string()),
                Value::Text(command_json),
                Value::Text(serde_json::to_string(&payload)?),
            ],
        )
        .await?;
    apply_role_payload(
        connection,
        workspace_id,
        &payload,
        &event_id,
        event_sequence,
        workspace_sequence,
    )
    .await?;
    connection
        .sql_execute(
            "INSERT INTO coordination_role_projection_metadata (
                workspace_id, last_workspace_sequence, last_event_sequence
             ) VALUES (?, ?, ?)
             ON CONFLICT (workspace_id) DO UPDATE SET
                last_workspace_sequence = excluded.last_workspace_sequence,
                last_event_sequence = excluded.last_event_sequence",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Integer(to_i64(event_sequence)?),
            ],
        )
        .await?;
    Ok(())
}

fn parse_entity_kind(value: &str) -> Result<EntityKind, LifecycleError> {
    match value {
        "project" => Ok(EntityKind::Project),
        "initiative" => Ok(EntityKind::Initiative),
        "sequence" => Ok(EntityKind::Sequence),
        "cycle" => Ok(EntityKind::Cycle),
        "task" => Ok(EntityKind::Task),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown entity kind '{value}'"
        ))),
    }
}
