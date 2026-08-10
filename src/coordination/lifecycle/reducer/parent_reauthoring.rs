use turso::{Connection, Value};

use super::super::{
    LifecycleError, ParentReauthoringOpening, StoredActionKind, StoredAssignmentState,
    insert_lifecycle_advance, next_action_generation, project_stage, role_cursor, upsert_action,
    workspace_runtime_by_id,
};
use crate::coordination::{
    domain::{CoordinationRole, EventId, LifecycleStage, WorkspaceId},
    parent_reauthoring::{ParentCompletionBasis, ParentReauthoringGenerationCursor},
    parent_reauthoring_storage,
    path::{EntityKind, HierarchyPath},
    transaction_boundary::StoreSql as _,
};

pub(in crate::coordination::lifecycle) async fn apply_opened(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    opening: &ParentReauthoringOpening,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &opening.command;
    let session = &opening.session;
    let project_path = command.scope().project();
    if command.actor_workspace_id() != workspace_id
        || session.workspace_id() != workspace_id
        || session.scope().parent() != command.scope().parent()
        || session.reason() != command.reason()
        || session.opened_sequence().get() != workspace_sequence
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring actor, scope, reason, or sequence disagrees".into(),
        ));
    }
    let expected_workspace_sequence = role_cursor(connection, workspace_id)
        .await?
        .checked_add(1)
        .ok_or_else(|| LifecycleError::Corrupt("role cursor overflow".into()))?;
    if workspace_sequence != expected_workspace_sequence {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring workspace sequence is not contiguous".into(),
        ));
    }
    let runtime = workspace_runtime_by_id(connection, workspace_id).await?;
    if runtime.incarnation_id() != command.actor_incarnation() {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring actor incarnation disagrees with its workspace".into(),
        ));
    }
    let entity = super::super::parent_reauthoring_mutation::resolve_parent_entity(
        connection,
        workspace_id,
        command,
    )
    .await?;
    let project_entity_id = super::super::parent_reauthoring_mutation::resolve_project_entity(
        connection,
        workspace_id,
        &project_path,
    )
    .await?;
    if entity.archived
        || &entity.id != session.parent_entity_id()
        || &project_entity_id != session.project_entity_id()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring entity identity or archive state disagrees".into(),
        ));
    }
    validate_recorded_completion_basis(
        connection,
        workspace_id,
        command.scope().parent(),
        &project_path,
        session.completion_basis(),
    )
    .await?;
    let observed_stage = project_stage(connection, workspace_id, &project_path)
        .await?
        .ok_or_else(|| LifecycleError::Corrupt("reopened project is not started".into()))?;
    if session.interrupted_stage().get() != observed_stage
        || (command.scope().parent().kind() == EntityKind::Project
            && observed_stage != LifecycleStage::Complete)
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring interrupted stage drifted".into(),
        ));
    }
    let current_generation = parent_reauthoring_storage::current_generation(
        connection,
        workspace_id,
        entity.id.as_str(),
    )
    .await?;
    if current_generation != command.expected_generation().get()
        || ParentReauthoringGenerationCursor::new(current_generation)?.advance()?
            != session.generation()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring generation is not contiguous".into(),
        ));
    }
    if parent_reauthoring_storage::active_project_session(
        connection,
        workspace_id,
        project_entity_id.as_str(),
    )
    .await?
    .is_some()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring open overlaps an active project session".into(),
        ));
    }
    super::super::parent_reauthoring_mutation::require_no_active_project_assignment(
        connection,
        workspace_id,
        &project_path,
    )
    .await
    .map_err(|_| {
        LifecycleError::Corrupt(
            "parent reauthoring open overlaps a checked-out or blocked action".into(),
        )
    })?;

    let action = &opening.author_action;
    let expected_action_generation = next_action_generation(
        connection,
        workspace_id,
        command.scope().parent(),
        StoredActionKind::Author,
    )
    .await?;
    if action.action_id != session.author_action_id().to_string()
        || action.workspace_id != *workspace_id
        || action.project_path != project_path
        || action.target_path != *command.scope().parent()
        || action.generation != expected_action_generation
        || action.generation != session.author_action_generation().get()
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Pending
        || action.precedence != 1
        || action.assignment_id.is_some()
        || action.planning_snapshot_id.as_ref() != Some(session.completion_basis().snapshot_id())
        || action.planning_snapshot_digest.as_ref()
            != Some(session.completion_basis().snapshot_digest())
        || !action.dependencies.is_empty()
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring author action contract drifted".into(),
        ));
    }
    let advance = &opening.lifecycle_advance;
    if advance.from != observed_stage
        || advance.to != LifecycleStage::Reauthoring
        || advance.basis_digest
            != super::super::parent_reauthoring_mutation::opening_basis_digest(command, session)?
    {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring lifecycle transition drifted".into(),
        ));
    }

    upsert_action(connection, action, event_sequence).await?;
    insert_lifecycle_advance(
        connection,
        workspace_id,
        &project_path,
        advance,
        event_sequence,
    )
    .await?;
    let result_json = serde_json::to_string(&session.result())?;
    parent_reauthoring_storage::insert_opened(
        connection,
        command,
        session,
        event_id,
        event_sequence,
        workspace_sequence,
        &result_json,
    )
    .await?;
    Ok(())
}

pub(in crate::coordination::lifecycle) async fn validate_persisted_opened(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    opening: &ParentReauthoringOpening,
    event_id: &EventId,
    event_sequence: u64,
    workspace_sequence: u64,
) -> Result<(), LifecycleError> {
    let command = &opening.command;
    let session = &opening.session;
    let project_path = command.scope().project();
    let runtime = workspace_runtime_by_id(connection, workspace_id).await?;
    let entity = super::super::parent_reauthoring_mutation::resolve_parent_entity(
        connection,
        workspace_id,
        command,
    )
    .await?;
    let project_entity_id = super::super::parent_reauthoring_mutation::resolve_project_entity(
        connection,
        workspace_id,
        &project_path,
    )
    .await?;
    validate_recorded_completion_basis(
        connection,
        workspace_id,
        command.scope().parent(),
        &project_path,
        session.completion_basis(),
    )
    .await?;
    let action = &opening.author_action;
    let advance = &opening.lifecycle_advance;
    if command.actor_workspace_id() != workspace_id
        || session.workspace_id() != workspace_id
        || runtime.incarnation_id() != command.actor_incarnation()
        || session.scope().parent() != command.scope().parent()
        || session.reason() != command.reason()
        || session.opened_sequence().get() != workspace_sequence
        || entity.archived
        || &entity.id != session.parent_entity_id()
        || &project_entity_id != session.project_entity_id()
        || (command.scope().parent().kind() == EntityKind::Project
            && session.interrupted_stage().get() != LifecycleStage::Complete)
        || command.expected_generation().advance()? != session.generation()
        || action.action_id != session.author_action_id().to_string()
        || action.workspace_id != *workspace_id
        || action.project_path != project_path
        || action.target_path != *command.scope().parent()
        || action.generation != session.author_action_generation().get()
        || action.role != CoordinationRole::Coordinator
        || action.action != StoredActionKind::Author
        || action.stage != LifecycleStage::Reauthoring
        || action.state != StoredAssignmentState::Pending
        || action.precedence != 1
        || action.assignment_id.is_some()
        || action.planning_snapshot_id.as_ref() != Some(session.completion_basis().snapshot_id())
        || action.planning_snapshot_digest.as_ref()
            != Some(session.completion_basis().snapshot_digest())
        || !action.dependencies.is_empty()
        || advance.from != session.interrupted_stage().get()
        || advance.to != LifecycleStage::Reauthoring
        || advance.basis_digest
            != super::super::parent_reauthoring_mutation::opening_basis_digest(command, session)?
    {
        return Err(LifecycleError::Corrupt(
            "persisted parent reauthoring opened event is internally inconsistent".into(),
        ));
    }
    parent_reauthoring_storage::validate_persisted_opened(
        connection,
        command,
        session,
        action,
        advance,
        event_id,
        event_sequence,
        workspace_sequence,
    )
    .await
}

async fn validate_recorded_completion_basis(
    connection: &Connection,
    workspace_id: &WorkspaceId,
    parent_path: &HierarchyPath,
    project_path: &HierarchyPath,
    basis: &ParentCompletionBasis,
) -> Result<(), LifecycleError> {
    if basis.workspace_id() != workspace_id || basis.parent_path() != parent_path {
        return Err(LifecycleError::Corrupt(
            "parent reauthoring completion basis scope disagrees".into(),
        ));
    }
    let mut rows = connection
        .sql_query(
            "SELECT workspace_id, scope_path, content_digest
             FROM coordination_planning_snapshots WHERE snapshot_id = ? LIMIT 2",
            vec![Value::Text(basis.snapshot_id().to_string())],
        )
        .await?;
    let row = rows.next().await?.ok_or_else(|| {
        LifecycleError::Corrupt("recorded parent completion snapshot is missing".into())
    })?;
    let snapshot_matches = row.get::<String>(0)? == workspace_id.to_string()
        && row.get::<String>(1)? == project_path.to_string()
        && row.get::<String>(2)? == basis.snapshot_digest().as_str()
        && rows.next().await?.is_none();
    if !snapshot_matches {
        return Err(LifecycleError::Corrupt(
            "recorded parent completion snapshot identity disagrees".into(),
        ));
    }

    let mut rows = connection
        .sql_query(
            "SELECT entity_path FROM coordination_snapshot_revisions
             WHERE snapshot_id = ? ORDER BY entity_path",
            vec![Value::Text(basis.snapshot_id().to_string())],
        )
        .await?;
    let mut members = Vec::new();
    while let Some(row) = rows.next().await? {
        members.push(HierarchyPath::parse(&row.get::<String>(0)?)?);
    }
    if !members.contains(parent_path) {
        return Err(LifecycleError::Corrupt(
            "recorded parent is absent from its completion snapshot".into(),
        ));
    }
    let tasks = members
        .iter()
        .filter(|member| member.kind() == EntityKind::Task && member.is_descendant_of(parent_path))
        .cloned()
        .collect::<Vec<_>>();
    let cycles = members
        .iter()
        .filter(|member| {
            member.kind() == EntityKind::Cycle
                && (*member == parent_path || member.is_descendant_of(parent_path))
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut expected_members = tasks.clone();
    if matches!(
        parent_path.kind(),
        EntityKind::Initiative | EntityKind::Sequence | EntityKind::Cycle
    ) {
        expected_members.extend(cycles.clone());
    }
    expected_members.sort();
    expected_members.dedup();
    if tasks.is_empty()
        || (matches!(parent_path.kind(), EntityKind::Sequence | EntityKind::Cycle)
            && !cycles.iter().any(|cycle| {
                tasks
                    .iter()
                    .any(|task| task.parent().as_ref() == Some(cycle))
            }))
        || expected_members != basis.required_member_paths()
    {
        return Err(LifecycleError::Corrupt(
            "recorded parent completion members disagree".into(),
        ));
    }

    let mut expected_actions = Vec::new();
    match parent_path.kind() {
        EntityKind::Project => {
            expected_actions.push((
                parent_path.clone(),
                StoredActionKind::Publish,
                LifecycleStage::AuthorizedPublication,
            ));
        }
        EntityKind::Initiative | EntityKind::Sequence | EntityKind::Cycle => {
            for task in tasks {
                expected_actions.push((
                    task.clone(),
                    StoredActionKind::Implement,
                    LifecycleStage::Implementation,
                ));
                expected_actions.push((task, StoredActionKind::Review, LifecycleStage::TaskReview));
            }
            for cycle in cycles {
                expected_actions.push((
                    cycle,
                    StoredActionKind::Review,
                    LifecycleStage::HolisticCycleReview,
                ));
            }
            if parent_path.kind() == EntityKind::Initiative {
                expected_actions.push((
                    parent_path.clone(),
                    StoredActionKind::Review,
                    LifecycleStage::InitiativeSprawlReview,
                ));
                expected_actions.push((
                    parent_path.clone(),
                    StoredActionKind::Verify,
                    LifecycleStage::SemverClassification,
                ));
            }
        }
        EntityKind::Task => {
            return Err(LifecycleError::Corrupt(
                "task cannot have a parent reauthoring completion basis".into(),
            ));
        }
    }
    for action_id in basis.required_action_ids() {
        let mut rows = connection
            .sql_query(
                "SELECT workspace_id, target_path, action_kind, lifecycle_stage
                 FROM coordination_action_projection WHERE action_id = ? LIMIT 2",
                vec![Value::Text(action_id.clone())],
            )
            .await?;
        let row = rows.next().await?.ok_or_else(|| {
            LifecycleError::Corrupt("recorded parent completion action is missing".into())
        })?;
        if row.get::<String>(0)? != workspace_id.to_string() || rows.next().await?.is_some() {
            return Err(LifecycleError::Corrupt(
                "recorded parent completion action workspace disagrees".into(),
            ));
        }
        let observed = (
            HierarchyPath::parse(&row.get::<String>(1)?)?,
            action_kind(&row.get::<String>(2)?)?,
            lifecycle_stage(&row.get::<String>(3)?)?,
        );
        let Some(index) = expected_actions
            .iter()
            .position(|expected| expected == &observed)
        else {
            return Err(LifecycleError::Corrupt(
                "recorded parent completion action identity disagrees".into(),
            ));
        };
        expected_actions.remove(index);
    }
    if !expected_actions.is_empty() {
        return Err(LifecycleError::Corrupt(
            "recorded parent completion action set is incomplete".into(),
        ));
    }
    Ok(())
}

fn action_kind(value: &str) -> Result<StoredActionKind, LifecycleError> {
    match value {
        "author" => Ok(StoredActionKind::Author),
        "implement" => Ok(StoredActionKind::Implement),
        "review" => Ok(StoredActionKind::Review),
        "verify" => Ok(StoredActionKind::Verify),
        "generate" => Ok(StoredActionKind::Generate),
        "publish" => Ok(StoredActionKind::Publish),
        "complete" => Ok(StoredActionKind::Complete),
        _ => Err(LifecycleError::Corrupt(format!(
            "unknown recorded completion action kind '{value}'"
        ))),
    }
}

fn lifecycle_stage(value: &str) -> Result<LifecycleStage, LifecycleError> {
    super::super::parse_stage(value)
}
