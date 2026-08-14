use turso::{Connection, Value};

use super::{
    ActionRecord, LifecycleAdvance, LifecycleError, ParentReauthoringOpening,
    ParentReauthoringReturn, RoleEventPayload, SnapshotBasis, StoredActionKind,
    StoredAssignmentState, WorkspaceId, action_for_request, append_role_event_in_transaction,
    apply_role_payload, next_action_generation, planning_projection_state, project_stage,
    read_actions_bounded, role_cursor, scalar_u64, to_i64, workspace_runtime_by_id,
};
use crate::coordination::{
    domain::{
        AssignmentId, ContextDigest, CoordinationRole, EntityId, EventId, LifecycleDecisionId,
        LifecycleStage,
    },
    git_store::{ReservationRelease, release_git_reservation_in_transaction},
    parent_reauthoring::{
        AcceptedParentSnapshot, CompletionActionEvidence, ParentCompletionEntity,
        ParentCompletionEvaluator, ParentInterruptedStage, ParentReauthoringActionGeneration,
        ParentReauthoringCreatedEntity, ParentReauthoringGeneration, ParentReauthoringOpenCommand,
        ParentReauthoringOpenResult, ParentReauthoringReturnCommand, ParentReauthoringSequence,
        ParentReauthoringSession, ParentReauthoringSessionId,
    },
    parent_reauthoring_storage,
    path::{EntityKind, HierarchyPath},
    sha256,
    store::CoordinationStore,
    transaction_boundary::{MutationClassification, MutationProcedure, StoreSql as _},
};

impl CoordinationStore {
    #[expect(
        dead_code,
        reason = "P08 parent-session opener is no longer executable"
    )]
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
            accepted.as_ref(),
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
        require_no_active_project_assignment(
            &transaction,
            command.actor_workspace_id(),
            &project_path,
        )
        .await?;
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
        let allocation_cursor =
            super::workspace_allocation_cursor(&transaction, command.actor_workspace_id()).await?;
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
            allocation_cursor,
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

    pub(in crate::coordination) async fn retry_parent_reauthoring_return(
        &self,
        workspace_id: &WorkspaceId,
        path: &HierarchyPath,
        generation: u64,
        context_digest: &ContextDigest,
    ) -> Result<Option<(ActionRecord, super::FrozenAssignmentContext, u64)>, LifecycleError> {
        let command = ParentReauthoringReturnCommand::new(
            workspace_id.clone(),
            path.clone(),
            generation,
            context_digest.clone(),
        )?;
        let connection = self.database.connect()?;
        let Some((action, cursor)) = find_return_retry(&connection, &command).await? else {
            return Ok(None);
        };
        let assignment_id = action.assignment_id.as_ref().ok_or_else(|| {
            LifecycleError::Corrupt("returned parent action has no assignment".into())
        })?;
        let context = super::read_frozen_context(&connection, assignment_id).await?;
        Ok(Some((action, context, cursor)))
    }

    pub(in crate::coordination) async fn return_parent_reauthoring(
        &self,
        command: ParentReauthoringReturnCommand,
    ) -> Result<(ActionRecord, u64), LifecycleError> {
        let _writer = self.writer.lock().await;
        let mut connection = self.database.connect()?;
        let transaction = crate::coordination::transaction_boundary::begin_mutation(
            &mut connection,
            MutationProcedure::ReturnParentReauthoring,
            MutationClassification::LifecycleParentReauthoringReturned,
        )
        .await?;
        if let Some(retry) = find_return_retry(&transaction, &command).await? {
            transaction.commit().await?;
            return Ok(retry);
        }

        let action = action_for_request(
            &transaction,
            command.workspace_id(),
            command.parent_path(),
            command.generation().get(),
            command.context_digest(),
        )
        .await?;
        let returning = prepare_parent_reauthoring_return(&transaction, action, command).await?;
        let returned_action = returning.action.clone();
        let assignment_id = returning.released_assignment_id.clone();
        release_git_reservation_in_transaction(
            &transaction,
            &assignment_id,
            ReservationRelease::CheckIn,
        )
        .await?;
        let payload = RoleEventPayload::ParentReauthoringReturned {
            returning: Box::new(returning),
        };
        let cursor = append_role_event_in_transaction(
            &transaction,
            &returned_action.workspace_id,
            "parent_reauthoring_returned",
            &returned_action.target_path,
            match &payload {
                RoleEventPayload::ParentReauthoringReturned { returning } => &returning.command,
                _ => unreachable!("constructed parent return payload"),
            },
            &payload,
        )
        .await?;
        transaction.commit().await?;
        Ok((returned_action, cursor))
    }
}

pub(in crate::coordination::lifecycle) async fn prepare_parent_reauthoring_return(
    connection: &Connection,
    action: ActionRecord,
    command: ParentReauthoringReturnCommand,
) -> Result<ParentReauthoringReturn, LifecycleError> {
    if action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || !matches!(
            action.state,
            StoredAssignmentState::CheckedOut | StoredAssignmentState::Blocked
        )
    {
        return Err(LifecycleError::InvalidTransition {
            from: action.state.into(),
            to: crate::coordination::role::SubmissionOutcome::Returned,
        });
    }
    let assignment_id = action
        .assignment_id
        .clone()
        .ok_or_else(|| LifecycleError::Corrupt("reauthoring return has no reservation".into()))?;
    let reservation_count = scalar_u64(
        connection,
        "SELECT COUNT(*)
             FROM coordination_assignments assignment
             JOIN coordination_role_assignment_context context
               ON context.assignment_id = assignment.assignment_id
             JOIN coordination_git_bases basis
               ON basis.assignment_id = assignment.assignment_id
             JOIN coordination_git_worktrees worktree
               ON worktree.worktree_id = basis.worktree_id
              AND worktree.active_assignment_id = assignment.assignment_id
             WHERE assignment.assignment_id = ? AND assignment.workspace_id = ?
               AND assignment.target_path = ? AND assignment.generation = ?
               AND assignment.role = 'coordinator' AND assignment.action_kind = 'author'
               AND assignment.state IN ('checked_out', 'blocked')
               AND assignment.context_digest = ? AND context.context_digest = ?",
        vec![
            Value::Text(assignment_id.to_string()),
            Value::Text(command.workspace_id().to_string()),
            Value::Text(command.parent_path().to_string()),
            Value::Integer(to_i64(command.generation().get())?),
            Value::Text(command.context_digest().as_str().to_owned()),
            Value::Text(command.context_digest().as_str().to_owned()),
        ],
    )
    .await?;
    if reservation_count != 1 {
        return Err(LifecycleError::Corrupt(
            "reauthoring return reservation or context is not active".into(),
        ));
    }
    let session = load_return_session(connection, &action).await?;
    let created_entities =
        load_created_entities(connection, command.workspace_id(), &session.session_id).await?;
    let mut returned_action = action;
    returned_action.state = StoredAssignmentState::Returned;
    let lifecycle_resume = LifecycleAdvance {
        decision_id: LifecycleDecisionId::generate().to_string(),
        from: LifecycleStage::Reauthoring,
        to: session.interrupted_stage.get(),
        basis_digest: return_basis_digest(&command, &session.session_id, &created_entities)?,
    };
    Ok(ParentReauthoringReturn {
        command,
        session_id: session.session_id,
        project_entity_id: session.project_entity_id,
        parent_entity_id: session.parent_entity_id,
        session_generation: session.generation,
        opened_sequence: session.opened_sequence,
        interrupted_stage: session.interrupted_stage,
        action: returned_action.clone(),
        released_assignment_id: assignment_id.clone(),
        created_entities,
        lifecycle_resume,
    })
}

struct ReturnSession {
    session_id: ParentReauthoringSessionId,
    project_entity_id: EntityId,
    parent_entity_id: EntityId,
    generation: ParentReauthoringGeneration,
    opened_sequence: ParentReauthoringSequence,
    interrupted_stage: ParentInterruptedStage,
}

async fn load_return_session(
    connection: &Connection,
    action: &ActionRecord,
) -> Result<ReturnSession, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT session_id, project_entity_id, parent_entity_id, generation,
                    opened_sequence, interrupted_stage
             FROM coordination_parent_reauthoring_projection
             WHERE workspace_id = ? AND author_action_id = ? AND parent_path = ?
               AND state = 'authoring' LIMIT 2",
            vec![
                Value::Text(action.workspace_id.to_string()),
                Value::Text(action.action_id.clone()),
                Value::Text(action.target_path.to_string()),
            ],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("reauthoring return has no active session".into())
    })?;
    let session = ReturnSession {
        session_id: ParentReauthoringSessionId::parse(row.get::<String>(0)?)?,
        project_entity_id: EntityId::parse(row.get::<String>(1)?)?,
        parent_entity_id: EntityId::parse(row.get::<String>(2)?)?,
        generation: ParentReauthoringGeneration::new(
            u64::try_from(row.get::<i64>(3)?).map_err(|_| {
                LifecycleError::Corrupt("negative parent session generation".into())
            })?,
        )?,
        opened_sequence: ParentReauthoringSequence::new(
            u64::try_from(row.get::<i64>(4)?)
                .map_err(|_| LifecycleError::Corrupt("negative parent session sequence".into()))?,
        )?,
        interrupted_stage: ParentInterruptedStage::new(super::parse_stage(
            &row.get::<String>(5)?,
        )?)?,
    };
    if rows.next().await?.is_some() {
        return Err(LifecycleError::Corrupt(
            "reauthoring return session is ambiguous".into(),
        ));
    }
    Ok(session)
}

async fn load_created_entities(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    session_id: &ParentReauthoringSessionId,
) -> Result<Vec<ParentReauthoringCreatedEntity>, LifecycleError> {
    let mut rows = connection
        .sql_query(
            "SELECT entity_id, canonical_path, creation_sequence
             FROM coordination_parent_reauthoring_entities
             WHERE workspace_id = ? AND session_id = ?
             ORDER BY creation_sequence, entity_id",
            vec![
                Value::Text(workspace_id.to_string()),
                Value::Text(session_id.as_str().to_owned()),
            ],
        )
        .await?;
    let mut entities = Vec::new();
    while let Some(row) = rows.next().await? {
        entities.push(ParentReauthoringCreatedEntity::new(
            EntityId::parse(row.get::<String>(0)?)?,
            HierarchyPath::parse(&row.get::<String>(1)?)?,
            ParentReauthoringSequence::new(u64::try_from(row.get::<i64>(2)?).map_err(|_| {
                LifecycleError::Corrupt("negative reauthoring entity sequence".into())
            })?)?,
        ));
    }
    Ok(entities)
}

async fn find_return_retry(
    connection: &Connection,
    command: &ParentReauthoringReturnCommand,
) -> Result<Option<(ActionRecord, u64)>, LifecycleError> {
    let command_json = serde_json::to_string(command)?;
    let digest = sha256::digest_hex(command_json.as_bytes());
    let mut rows = connection
        .sql_query(
            "SELECT payload_json, workspace_sequence FROM coordination_role_events
             WHERE workspace_id = ? AND command_kind = 'parent_reauthoring_returned'
               AND command_digest = ? LIMIT 2",
            vec![
                Value::Text(command.workspace_id().to_string()),
                Value::Text(digest),
            ],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let payload: RoleEventPayload = serde_json::from_str(&row.get::<String>(0)?)?;
    let RoleEventPayload::ParentReauthoringReturned { returning } = payload else {
        return Err(LifecycleError::Corrupt(
            "parent return retry resolved a different event".into(),
        ));
    };
    if returning.command != *command || rows.next().await?.is_some() {
        return Err(LifecycleError::ReplayConflict);
    }
    let cursor = u64::try_from(row.get::<i64>(1)?)
        .map_err(|_| LifecycleError::Corrupt("negative parent return cursor".into()))?;
    Ok(Some((returning.action, cursor)))
}

pub(in crate::coordination::lifecycle) fn return_basis_digest(
    command: &ParentReauthoringReturnCommand,
    session_id: &ParentReauthoringSessionId,
    entities: &[ParentReauthoringCreatedEntity],
) -> Result<ContextDigest, LifecycleError> {
    ContextDigest::parse(sha256::digest_hex(&serde_json::to_vec(&(
        "surgeist.parent-reauthoring.return.v1",
        command,
        session_id,
        entities,
    ))?))
    .map_err(LifecycleError::Model)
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

#[expect(
    dead_code,
    reason = "P08 opener no longer prepares an accepted snapshot"
)]
pub(in crate::coordination::lifecycle) async fn accepted_snapshot(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    project_path: &HierarchyPath,
) -> Result<Option<AcceptedParentSnapshot>, LifecycleError> {
    let planning = planning_projection_state(connection, workspace_id, project_path).await?;
    let Some(SnapshotBasis { id, digest }) = planning.accepted else {
        return Ok(None);
    };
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
        .map(Some)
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

#[expect(
    dead_code,
    reason = "P08 parent-session opened events can no longer be appended"
)]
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
    let historical_allocation = super::current_historical_allocation_authority(
        connection,
        workspace_id,
        event_sequence,
        None,
    )
    .await?;
    let payload = RoleEventPayload::ParentReauthoringOpened {
        opening: Box::new(opening.clone()),
    };
    connection
        .sql_execute(
            "INSERT INTO coordination_role_events (
                sequence, event_id, workspace_sequence, workspace_id,
                historical_allocation_cursor, historical_allocation_source,
                historical_allocation_event_sequence, command_digest, command_kind,
                subject_path, command_json, payload_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'parent_reauthoring_opened', ?, ?, ?)",
            vec![
                Value::Integer(to_i64(event_sequence)?),
                Value::Text(event_id.to_string()),
                Value::Integer(to_i64(workspace_sequence)?),
                Value::Text(workspace_id.to_string()),
                Value::Integer(historical_allocation.cursor().as_sql()),
                Value::Text(historical_allocation.source().to_owned()),
                Value::Integer(to_i64(historical_allocation.event_sequence())?),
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
