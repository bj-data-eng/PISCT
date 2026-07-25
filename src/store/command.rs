use std::collections::{HashMap, HashSet};

use turso::{Connection, Value};
use uuid::Uuid;

use crate::{
    history_import::{
        ImportOperation, ResolvedRepositoryHistoryImport, ResolvedRepositoryHistoryOperation,
    },
    history_import_store::resolve_repository_history_import,
    model::{
        CandidateDefinition, Command, CoordinationParticipantDefinition, CoordinationRunDefinition,
        CoordinationRunStatus, CoordinationRunTransition, CycleReviewInvalidationDefinition,
        EntityDefinition, EntityFields, EntityKind, EventPayload, GitCommitAttributionDefinition,
        HandoffDefinition, HandoffStatus, HandoffTransition, HolisticReviewVerdict,
        NormalizedTaskInput, ProjectDefinition, RevisionOwnerKind, SpecRevisionDefinition,
        TaskDefinition, TaskStatus, TaskTransition,
    },
    reference::EntityPath,
};

use super::{
    StoreError,
    read::{
        CycleContext, TaskStateRow, current_cycle_review, current_review_invalidation,
        current_review_invalidations_for_cycles, cycle_all_tasks_completed, cycle_is_complete,
        ensure_active, ensure_active_ancestors, ensure_unique_code_for_update,
        ensure_unique_entity, entity_path, require_active_entity_hierarchy, require_checked_out,
        require_cycle_context, require_entity, require_git_commit_attribution, require_handoff,
        require_project, require_project_for_entity, require_run, require_sequence_context,
        require_sequence_spec_revision, require_task_dependency, require_task_state,
        resolve_entity_path, resolve_revision_path, resolve_scope_ids, scalar_exists,
        select_ready_task, validate_checkout_filters, workspace_sequence_on,
    },
};

pub(super) async fn public_event_subject(
    connection: &Connection,
    command: &Command,
    payload: &EventPayload,
) -> Result<String, StoreError> {
    let workspace_id = command.header().workspace_id();
    let subject = match command {
        Command::CreateProject { path, .. }
        | Command::CreateInitiative { path, .. }
        | Command::CreateSequence { path, .. }
        | Command::CreateCycle { path, .. }
        | Command::SetEntityArchived { path, .. } => path.as_str().to_owned(),
        Command::PublishSpecRevision { revision_path, .. } => revision_path.as_str().to_owned(),
        Command::ApplyRepositoryHistoryImport { .. } => workspace_id.to_owned(),
        Command::AddTask { task, .. } => task.path.as_str().to_owned(),
        Command::UpdateEntity { path, new_path, .. } => new_path
            .as_ref()
            .map_or_else(|| path.as_str(), EntityPath::as_str)
            .to_owned(),
        Command::AdoptSpecRevision { sequence_path, .. } => sequence_path.as_str().to_owned(),
        Command::RebaseCycle { cycle_path, .. } => cycle_path.as_str().to_owned(),
        Command::ReopenTask { task_path, .. } => task_path.as_str().to_owned(),
        Command::RecordCycleReview { cycle_path, .. } | Command::CloseCycle { cycle_path, .. } => {
            cycle_path.as_str().to_owned()
        }
        Command::CheckInTask { task_path, .. } | Command::SetTaskState { task_path, .. } => {
            task_path.as_str().to_owned()
        }
        Command::RecordGitCommit { target_path, .. } => target_path.as_str().to_owned(),
        Command::CheckOutNextTask { .. } => {
            let EventPayload::TaskCheckedOut { task_id } = payload else {
                return Err(StoreError::CorruptProjection(
                    "checkout command produced an unexpected event payload".into(),
                ));
            };
            let entity =
                require_entity(connection, EntityKind::Task, task_id, workspace_id).await?;
            entity_path(connection, workspace_id, EntityKind::Task, &entity).await?
        }
        Command::SupersedeGitCommit { .. } => {
            let EventPayload::GitCommitSuperseded { previous, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "Git supersession command produced an unexpected event payload".into(),
                ));
            };
            let entity = require_entity(
                connection,
                previous.entity_kind,
                &previous.entity_id,
                workspace_id,
            )
            .await?;
            entity_path(connection, workspace_id, previous.entity_kind, &entity).await?
        }
        Command::CreateCoordinationRun { .. } => {
            let EventPayload::CoordinationRunCreated { run, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "coordination-run command produced an unexpected event payload".into(),
                ));
            };
            run.run_id.clone()
        }
        Command::SetCoordinationRunState { run_id, .. } => run_id.clone(),
        Command::IssueHandoff { .. } => {
            let EventPayload::HandoffIssued { handoff, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "handoff command produced an unexpected event payload".into(),
                ));
            };
            handoff.handoff_id.clone()
        }
        Command::PublishCandidate { .. } => {
            let EventPayload::CandidatePublished { candidate, .. } = payload else {
                return Err(StoreError::CorruptProjection(
                    "candidate command produced an unexpected event payload".into(),
                ));
            };
            candidate.candidate_id.clone()
        }
        Command::SetHandoffState { handoff_id, .. }
        | Command::SetHandoffBlocked { handoff_id, .. } => handoff_id.clone(),
    };
    Ok(subject)
}

pub(super) async fn prepare_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    match command {
        Command::CreateProject { .. } | Command::CreateInitiative { .. } => {
            prepare_hierarchy_root_payload(connection, command).await
        }
        Command::PublishSpecRevision { .. } | Command::ApplyRepositoryHistoryImport { .. } => {
            prepare_revision_publication_payload(connection, command).await
        }
        Command::CreateSequence { .. } => prepare_sequence_payload(connection, command).await,
        Command::CreateCycle { .. } | Command::AddTask { .. } => {
            prepare_cycle_task_payload(connection, command).await
        }
        Command::ReopenTask { .. }
        | Command::RecordCycleReview { .. }
        | Command::CloseCycle { .. } => prepare_cycle_lifecycle_payload(connection, command).await,
        Command::UpdateEntity { .. } | Command::SetEntityArchived { .. } => {
            prepare_entity_change_payload(connection, command).await
        }
        Command::AdoptSpecRevision { .. } | Command::RebaseCycle { .. } => {
            prepare_revision_binding_payload(connection, command).await
        }
        Command::CheckOutNextTask { .. }
        | Command::CheckInTask { .. }
        | Command::SetTaskState { .. } => prepare_task_state_payload(connection, command).await,
        Command::RecordGitCommit { .. } => prepare_git_record_payload(connection, command).await,
        Command::SupersedeGitCommit { .. } => {
            prepare_git_supersession_payload(connection, command).await
        }
        Command::CreateCoordinationRun { .. } => {
            prepare_coordination_run_payload(connection, command).await
        }
        Command::SetCoordinationRunState { .. } => {
            prepare_coordination_run_state_payload(connection, command).await
        }
        Command::IssueHandoff { .. } => prepare_handoff_payload(connection, command).await,
        Command::PublishCandidate { .. } => prepare_candidate_payload(connection, command).await,
        Command::SetHandoffState { .. } | Command::SetHandoffBlocked { .. } => {
            prepare_handoff_state_payload(connection, command).await
        }
    }
}

async fn prepare_hierarchy_root_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateProject {
            path,
            title,
            repository,
            ..
        } => {
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_projects",
                "workspace_id",
                workspace_id,
                code,
                ordinal,
            )
            .await?;
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_projects WHERE workspace_id = ? AND repository = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_owned()),
                    Value::Text(repository.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::DuplicateRepository(repository.clone()));
            }
            Ok(EventPayload::ProjectCreated {
                project: ProjectDefinition {
                    entity: new_entity(code, ordinal, title),
                    repository: repository.clone(),
                },
            })
        }
        Command::CreateInitiative { path, title, .. } => {
            let project_path = path.parent().expect("initiative path has a project parent");
            let project = resolve_entity_path(connection, workspace_id, &project_path).await?;
            ensure_active(&project).map_err(|error| error.with_hierarchy_path(&project_path))?;
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_initiatives",
                "project_id",
                &project.entity_id,
                code,
                ordinal,
            )
            .await?;
            Ok(EventPayload::InitiativeCreated {
                project_id: project.entity_id,
                initiative: new_entity(code, ordinal, title),
            })
        }
        _ => unreachable!("hierarchy root commands are routed by prepare_payload"),
    }
}

async fn prepare_revision_publication_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::PublishSpecRevision {
            revision_path,
            artifact_uri,
            artifact_digest,
            ..
        } => {
            let owner_kind = revision_path.owner_kind();
            let owner_path = revision_path.owner();
            let owner = resolve_entity_path(connection, workspace_id, &owner_path).await?;
            ensure_active(&owner).map_err(|error| error.with_hierarchy_path(&owner_path))?;
            let project_id = match owner_kind {
                RevisionOwnerKind::Project => owner.entity_id.clone(),
                RevisionOwnerKind::Initiative => owner.parent_id.clone(),
            };
            let project =
                require_entity(connection, EntityKind::Project, &project_id, workspace_id).await?;
            ensure_active(&project).map_err(|error| error.with_hierarchy_path(&owner_path))?;
            let revision = revision_path.revision();
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_spec_revisions WHERE owner_id = ? AND revision = ? LIMIT 1",
                vec![
                    Value::Text(owner.entity_id.clone()),
                    Value::Text(revision.to_owned()),
                ],
            )
            .await?
            {
                return Err(StoreError::DuplicateRevision {
                    owner_id: owner.entity_id.clone(),
                    revision: revision.to_owned(),
                });
            }
            Ok(EventPayload::SpecRevisionPublished {
                owner_kind,
                owner_id: owner.entity_id,
                spec_revision: SpecRevisionDefinition {
                    spec_revision_id: Uuid::now_v7().to_string(),
                    revision: revision.to_owned(),
                    artifact_uri: artifact_uri.clone(),
                    artifact_digest: artifact_digest.clone(),
                },
            })
        }
        Command::ApplyRepositoryHistoryImport {
            header,
            preview_digest,
            manifest,
        } => {
            let workspace_sequence =
                workspace_sequence_on(connection, header.workspace_id()).await?;
            let preview = resolve_repository_history_import(
                connection,
                header.workspace_id(),
                workspace_sequence,
                manifest,
            )
            .await?;
            if !preview.applicable {
                return Err(StoreError::RepositoryHistoryImportRejected(preview.issues));
            }
            let resolved_digest = preview.preview_digest.ok_or_else(|| {
                StoreError::CorruptProjection(
                    "applicable import preview did not contain a digest".into(),
                )
            })?;
            if *preview_digest != resolved_digest {
                return Err(StoreError::PreviewDigestMismatch {
                    supplied: preview_digest.clone(),
                    resolved: resolved_digest,
                });
            }
            let import = preview.resolved.ok_or_else(|| {
                StoreError::CorruptProjection(
                    "applicable import preview did not contain a resolved plan".into(),
                )
            })?;
            let review_invalidations =
                review_invalidations_for_import(connection, header.workspace_id(), &import).await?;
            Ok(EventPayload::RepositoryHistoryImported {
                workspace_id: header.workspace_id().to_owned(),
                preview_digest: preview_digest.clone(),
                review_invalidations,
                import,
            })
        }
        _ => unreachable!("revision publication commands are routed by prepare_payload"),
    }
}

async fn prepare_sequence_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateSequence {
            path,
            spec_revision_path,
            title,
            ..
        } => {
            let initiative_path = path
                .parent()
                .expect("sequence path has an initiative parent");
            let initiative =
                resolve_entity_path(connection, workspace_id, &initiative_path).await?;
            ensure_active(&initiative)
                .map_err(|error| error.with_hierarchy_path(&initiative_path))?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            ensure_active(&project).map_err(|error| error.with_hierarchy_path(&initiative_path))?;
            let spec_revision_id =
                resolve_revision_path(connection, workspace_id, spec_revision_path).await?;
            require_sequence_spec_revision(
                connection,
                &spec_revision_id,
                &project.entity_id,
                &initiative.entity_id,
                workspace_id,
            )
            .await?;
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_sequences",
                "initiative_id",
                &initiative.entity_id,
                code,
                ordinal,
            )
            .await?;
            Ok(EventPayload::SequenceCreated {
                initiative_id: initiative.entity_id,
                spec_revision_id,
                sequence: new_entity(code, ordinal, title),
            })
        }
        _ => unreachable!("sequence commands are routed by prepare_payload"),
    }
}

async fn prepare_cycle_task_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateCycle {
            path, title, tasks, ..
        } => {
            let sequence_path = path.parent().expect("cycle path has a sequence parent");
            let sequence = resolve_entity_path(connection, workspace_id, &sequence_path).await?;
            let context =
                require_sequence_context(connection, &sequence.entity_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(&sequence_path));
            }
            let code = path.code();
            let ordinal = path.ordinal();
            ensure_unique_entity(
                connection,
                "coordination_cycles",
                "sequence_id",
                &sequence.entity_id,
                code,
                ordinal,
            )
            .await?;
            let cycle = new_entity(code, ordinal, title);
            let task_definitions =
                resolve_new_tasks(connection, workspace_id, &cycle.entity_id, tasks).await?;
            Ok(EventPayload::CycleCreated {
                initiative_id: context.initiative_id,
                sequence_id: sequence.entity_id,
                spec_revision_id: context.spec_revision_id,
                cycle,
                tasks: task_definitions,
            })
        }
        Command::AddTask { task, .. } => {
            let cycle_path = task.path.parent().expect("task path has a cycle parent");
            let cycle = resolve_entity_path(connection, workspace_id, &cycle_path).await?;
            let cycle_id = &cycle.entity_id;
            let context = require_cycle_context(connection, cycle_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(&cycle_path));
            }
            require_open_cycle(&context, &cycle_path)?;
            ensure_unique_entity(
                connection,
                "coordination_tasks",
                "cycle_id",
                cycle_id,
                task.path.code(),
                task.path.ordinal(),
            )
            .await?;
            let mut resolved = resolve_new_tasks(
                connection,
                workspace_id,
                cycle_id,
                std::slice::from_ref(task),
            )
            .await?;
            Ok(EventPayload::TaskAdded {
                initiative_id: context.initiative_id,
                sequence_id: context.sequence_id,
                cycle_id: cycle_id.clone(),
                task: resolved
                    .pop()
                    .expect("one normalized task produces one definition"),
                review_invalidations: current_review_invalidation(connection, cycle_id).await?,
            })
        }
        _ => unreachable!("cycle and task commands are routed by prepare_payload"),
    }
}

async fn prepare_cycle_lifecycle_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    match command {
        Command::ReopenTask { .. } => prepare_reopen_payload(connection, command).await,
        Command::RecordCycleReview { .. } => prepare_review_payload(connection, command).await,
        Command::CloseCycle { .. } => prepare_close_payload(connection, command).await,
        _ => unreachable!("cycle lifecycle commands are routed by prepare_payload"),
    }
}

async fn prepare_reopen_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let Command::ReopenTask {
        task_path, reason, ..
    } = command
    else {
        unreachable!("reopen preparation receives a reopen command");
    };
    let workspace_id = command.header().workspace_id();
    let task_entity = resolve_entity_path(connection, workspace_id, task_path).await?;
    let task = require_task_state(connection, &task_entity.entity_id, workspace_id).await?;
    if let Some(archived) = task.archived_entity {
        return Err(archived.into_error().with_hierarchy_path(task_path));
    }
    let cycle_path = task_path.parent().expect("task path has a cycle parent");
    let cycle = require_cycle_context(connection, &task.cycle_id, workspace_id).await?;
    require_open_cycle(&cycle, &cycle_path)?;
    if task.status != TaskStatus::Completed {
        return Err(StoreError::invalid_hierarchy_transition(
            task_path,
            "must be completed before it can be reopened",
        ));
    }
    let dependent_task_ids =
        resolve_reopened_dependents(connection, &task_entity.entity_id, task_path, &cycle_path)
            .await?;
    Ok(EventPayload::TaskReopened {
        task_id: task_entity.entity_id,
        previous: TaskStatus::Completed,
        dependent_task_ids,
        reason: reason.clone(),
        review_invalidations: current_review_invalidation(connection, &task.cycle_id).await?,
    })
}

async fn resolve_reopened_dependents(
    connection: &Connection,
    task_id: &str,
    task_path: &EntityPath,
    cycle_path: &EntityPath,
) -> Result<Vec<String>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT t.entity_id, t.code, t.status
             FROM coordination_task_dependency_closure closure
             JOIN coordination_tasks t ON t.entity_id = closure.task_id
             WHERE closure.depends_on_task_id = ? AND t.archived = 0
             ORDER BY t.ordinal, t.code, t.entity_id",
            vec![Value::Text(task_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut completed = Vec::new();
    let mut conflicts = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let entity_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let code = row.get::<String>(1).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(2).map_err(StoreError::Backend)?;
        let status = TaskStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "dependent task '{entity_id}' has status '{status_text}'"
            ))
        })?;
        match status {
            TaskStatus::Completed => completed.push(entity_id),
            TaskStatus::CheckedOut | TaskStatus::Blocked => {
                conflicts.push(format!("{}/{}", cycle_path.as_str(), code));
            }
            TaskStatus::Pending => {}
        }
    }
    if conflicts.is_empty() {
        Ok(completed)
    } else {
        Err(StoreError::invalid_hierarchy_dependency(
            task_path,
            None,
            format!(
                "cannot reopen while active dependents are checked out or blocked: {}",
                conflicts.join(", ")
            ),
        ))
    }
}

async fn prepare_review_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let Command::RecordCycleReview {
        cycle_path, review, ..
    } = command
    else {
        unreachable!("review preparation receives a review command");
    };
    let workspace_id = command.header().workspace_id();
    let cycle = resolve_entity_path(connection, workspace_id, cycle_path).await?;
    let context = require_cycle_context(connection, &cycle.entity_id, workspace_id).await?;
    if let Some(archived) = context.archived_entity {
        return Err(archived.into_error().with_hierarchy_path(cycle_path));
    }
    require_open_cycle(&context, cycle_path)?;
    if !cycle_is_complete(connection, &cycle.entity_id).await? {
        return Err(StoreError::invalid_hierarchy_transition(
            cycle_path,
            "requires a nonempty active roster with every active task completed",
        ));
    }
    Ok(EventPayload::CycleReviewRecorded {
        cycle_id: cycle.entity_id,
        review: review.clone(),
    })
}

async fn prepare_close_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let Command::CloseCycle {
        cycle_path,
        published_commit_sha,
        publication_attestation_uri,
        publication_attestation_digest,
        ..
    } = command
    else {
        unreachable!("close preparation receives a close command");
    };
    let workspace_id = command.header().workspace_id();
    let cycle = resolve_entity_path(connection, workspace_id, cycle_path).await?;
    let context = require_cycle_context(connection, &cycle.entity_id, workspace_id).await?;
    if let Some(archived) = context.archived_entity {
        return Err(archived.into_error().with_hierarchy_path(cycle_path));
    }
    require_open_cycle(&context, cycle_path)?;
    validate_closure_tasks(connection, &cycle.entity_id, cycle_path).await?;
    let review = current_cycle_review(connection, &cycle.entity_id)
        .await?
        .filter(|review| review.valid && review.verdict == HolisticReviewVerdict::Clean)
        .ok_or_else(|| {
            StoreError::invalid_hierarchy_transition(
                cycle_path,
                "requires one current valid clean holistic review",
            )
        })?;
    if review.reviewed_commit_sha != *published_commit_sha {
        return Err(StoreError::invalid_hierarchy_transition(
            cycle_path,
            format!(
                "published commit '{}' must equal reviewed commit '{}'",
                published_commit_sha, review.reviewed_commit_sha
            ),
        ));
    }
    Ok(EventPayload::CycleClosed {
        cycle_id: cycle.entity_id,
        review_sequence: review.recorded_sequence,
        published_commit_sha: published_commit_sha.clone(),
        publication_attestation_uri: publication_attestation_uri.clone(),
        publication_attestation_digest: publication_attestation_digest.clone(),
    })
}

async fn validate_closure_tasks(
    connection: &Connection,
    cycle_id: &str,
    cycle_path: &EntityPath,
) -> Result<(), StoreError> {
    if !cycle_is_complete(connection, cycle_id).await? {
        return Err(StoreError::invalid_hierarchy_transition(
            cycle_path,
            "requires a nonempty active roster with every active task completed",
        ));
    }
    if !cycle_all_tasks_completed(connection, cycle_id).await? {
        return Err(StoreError::invalid_hierarchy_transition(
            cycle_path,
            "requires every active and archived task to be completed",
        ));
    }
    Ok(())
}

async fn prepare_entity_change_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::UpdateEntity {
            path,
            new_path,
            title,
            ..
        } => {
            let entity = resolve_entity_path(connection, workspace_id, path).await?;
            ensure_active(&entity).map_err(|error| error.with_hierarchy_path(path))?;
            ensure_active_ancestors(connection, &entity, workspace_id)
                .await
                .map_err(|error| error.with_hierarchy_path(path))?;
            let entity_kind = path.kind();
            let entity_id = &entity.entity_id;
            let current = EntityFields {
                code: new_path
                    .as_ref()
                    .map_or_else(|| entity.code.clone(), |path| path.code().to_owned()),
                ordinal: new_path
                    .as_ref()
                    .map_or(entity.ordinal, EntityPath::ordinal),
                title: title.clone().unwrap_or_else(|| entity.title.clone()),
            };
            let previous = EntityFields {
                code: entity.code,
                ordinal: entity.ordinal,
                title: entity.title,
            };
            if previous == current {
                return Err(StoreError::invalid_hierarchy_transition(
                    path,
                    "update does not change current state",
                ));
            }
            ensure_unique_code_for_update(
                connection,
                entity_kind,
                &entity.parent_id,
                entity_id,
                &current.code,
            )
            .await?;
            let review_invalidations =
                review_invalidations_for_entity(connection, entity_kind, entity_id).await?;
            Ok(EventPayload::EntityUpdated {
                entity_kind,
                entity_id: entity_id.clone(),
                parent_id: Some(entity.parent_id),
                previous,
                current,
                review_invalidations,
            })
        }
        Command::SetEntityArchived {
            path,
            archived,
            reason,
            ..
        } => {
            // Restoration is the only hierarchy mutation allowed to load an archived target.
            // Its ancestors must already be active, so restoration proceeds parent-first.
            let entity = resolve_entity_path(connection, workspace_id, path).await?;
            let entity_kind = path.kind();
            let entity_id = &entity.entity_id;
            if entity.archived == *archived {
                return Err(StoreError::invalid_hierarchy_transition(
                    path,
                    format!(
                        "is already {}",
                        if *archived { "archived" } else { "active" }
                    ),
                ));
            }
            ensure_active_ancestors(connection, &entity, workspace_id)
                .await
                .map_err(|error| error.with_hierarchy_path(path))?;
            let review_invalidations =
                review_invalidations_for_entity(connection, entity_kind, entity_id).await?;
            Ok(EventPayload::EntityArchiveChanged {
                entity_kind,
                entity_id: entity_id.clone(),
                archived: *archived,
                reason: reason.clone(),
                review_invalidations,
            })
        }
        _ => unreachable!("entity change commands are routed by prepare_payload"),
    }
}

async fn prepare_revision_binding_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::AdoptSpecRevision {
            sequence_path,
            spec_revision_path,
            ..
        } => {
            let sequence = resolve_entity_path(connection, workspace_id, sequence_path).await?;
            let sequence_id = &sequence.entity_id;
            let spec_revision_id =
                resolve_revision_path(connection, workspace_id, spec_revision_path).await?;
            let context = require_sequence_context(connection, sequence_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(sequence_path));
            }
            require_sequence_spec_revision(
                connection,
                &spec_revision_id,
                &context.project_id,
                &context.initiative_id,
                workspace_id,
            )
            .await?;
            if context.spec_revision_id == spec_revision_id {
                return Err(StoreError::invalid_hierarchy_transition(
                    sequence_path,
                    format!(
                        "already adopts specification revision '{}'",
                        spec_revision_path.as_str()
                    ),
                ));
            }
            Ok(EventPayload::SequenceSpecRevisionAdopted {
                sequence_id: sequence_id.clone(),
                previous_spec_revision_id: context.spec_revision_id,
                spec_revision_id,
            })
        }
        Command::RebaseCycle {
            cycle_path,
            spec_revision_path,
            reason,
            ..
        } => {
            let cycle = resolve_entity_path(connection, workspace_id, cycle_path).await?;
            let cycle_id = &cycle.entity_id;
            let spec_revision_id =
                resolve_revision_path(connection, workspace_id, spec_revision_path).await?;
            let context = require_cycle_context(connection, cycle_id, workspace_id).await?;
            if let Some(archived) = context.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(cycle_path));
            }
            require_open_cycle(&context, cycle_path)?;
            require_sequence_spec_revision(
                connection,
                &spec_revision_id,
                &context.project_id,
                &context.initiative_id,
                workspace_id,
            )
            .await?;
            if context.spec_revision_id == spec_revision_id {
                return Err(StoreError::invalid_hierarchy_transition(
                    cycle_path,
                    format!(
                        "already uses specification revision '{}'",
                        spec_revision_path.as_str()
                    ),
                ));
            }
            Ok(EventPayload::CycleRebased {
                cycle_id: cycle_id.clone(),
                previous_spec_revision_id: context.spec_revision_id,
                spec_revision_id,
                reason: reason.clone(),
                review_invalidations: current_review_invalidation(connection, cycle_id).await?,
            })
        }
        _ => unreachable!("revision binding commands are routed by prepare_payload"),
    }
}

async fn prepare_task_state_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CheckOutNextTask { scope, .. } => {
            let ids = resolve_scope_ids(connection, workspace_id, scope.as_ref()).await?;
            validate_checkout_filters(
                connection,
                workspace_id,
                scope.as_ref(),
                ids.project.as_deref(),
                ids.initiative.as_deref(),
                ids.sequence.as_deref(),
                ids.cycle.as_deref(),
            )
            .await?;
            let candidate = select_ready_task(
                connection,
                workspace_id,
                ids.project.as_deref(),
                ids.initiative.as_deref(),
                ids.sequence.as_deref(),
                ids.cycle.as_deref(),
            )
            .await?
            .ok_or(StoreError::NoReadyTask)?;
            Ok(EventPayload::TaskCheckedOut {
                task_id: candidate.task_id,
            })
        }
        Command::CheckInTask {
            task_path, note, ..
        } => {
            let task_entity = resolve_entity_path(connection, workspace_id, task_path).await?;
            let task_id = &task_entity.entity_id;
            let task = require_task_state(connection, task_id, workspace_id).await?;
            if let Some(archived) = task.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(task_path));
            }
            require_task_cycle_open(&task, task_path)?;
            if !matches!(task.status, TaskStatus::CheckedOut | TaskStatus::Blocked) {
                return Err(StoreError::invalid_hierarchy_transition(
                    task_path,
                    "must be checked out or blocked before it can be checked in",
                ));
            }
            Ok(EventPayload::TaskCheckedIn {
                task_id: task_id.clone(),
                previous: task.status,
                checked_out_by_workspace_id: task.checked_out_by_workspace_id.ok_or_else(|| {
                    StoreError::CorruptProjection(format!(
                        "task '{task_id}' is checked out without a workspace owner"
                    ))
                })?,
                note: note.clone(),
            })
        }
        Command::SetTaskState {
            task_path,
            transition,
            note,
            ..
        } => {
            let task_entity = resolve_entity_path(connection, workspace_id, task_path).await?;
            let task_id = &task_entity.entity_id;
            let task = require_task_state(connection, task_id, workspace_id).await?;
            if let Some(archived) = task.archived_entity {
                return Err(archived.into_error().with_hierarchy_path(task_path));
            }
            require_task_cycle_open(&task, task_path)?;
            let current = match transition {
                TaskTransition::Complete => {
                    require_checked_out(&task, task_path)?;
                    TaskStatus::Completed
                }
                TaskTransition::Block => {
                    require_checked_out(&task, task_path)?;
                    TaskStatus::Blocked
                }
            };
            Ok(EventPayload::TaskStateChanged {
                task_id: task_id.clone(),
                previous: task.status,
                current,
                note: note.clone(),
            })
        }
        _ => unreachable!("task state commands are routed by prepare_payload"),
    }
}

async fn prepare_git_record_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::RecordGitCommit {
            target_path,
            commit,
            ..
        } => {
            let entity = resolve_entity_path(connection, workspace_id, target_path).await?;
            let entity_kind = target_path.kind();
            let entity_id = &entity.entity_id;
            require_active_entity_hierarchy(connection, entity_kind, entity_id, workspace_id)
                .await
                .map_err(|error| error.with_hierarchy_path(target_path))?;
            require_entity_cycle_open(connection, entity_kind, entity_id, target_path).await?;
            let project =
                require_project_for_entity(connection, entity_kind, entity_id, workspace_id)
                    .await?;
            if project.repository != commit.repository {
                return Err(StoreError::RepositoryMismatch {
                    expected: project.repository,
                    actual: commit.repository.clone(),
                });
            }
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_git_commits WHERE workspace_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_owned()),
                    Value::Text(commit.repository.clone()),
                    Value::Text(commit.commit_sha.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::invalid_hierarchy_transition(
                    target_path,
                    format!(
                        "already has Git commit '{}' attributed in repository '{}'",
                        commit.commit_sha, commit.repository
                    ),
                ));
            }
            Ok(EventPayload::GitCommitRecorded {
                entity_kind,
                entity_id: entity_id.clone(),
                commit: commit.clone(),
                review_invalidations: review_invalidations_for_entity(
                    connection,
                    entity_kind,
                    entity_id,
                )
                .await?,
            })
        }
        _ => unreachable!("Git record commands are routed by prepare_payload"),
    }
}

async fn prepare_git_supersession_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::SupersedeGitCommit {
            commit,
            replacement,
            reason,
            ..
        } => {
            let previous = require_git_commit_attribution(connection, workspace_id, commit).await?;
            let resolved_replacement = if let Some(replacement) = replacement {
                let replacement_path = replacement.target_path.clone();
                let entity =
                    resolve_entity_path(connection, workspace_id, &replacement_path).await?;
                let entity_kind = replacement_path.kind();
                require_active_entity_hierarchy(
                    connection,
                    entity_kind,
                    &entity.entity_id,
                    workspace_id,
                )
                .await
                .map_err(|error| error.with_hierarchy_path(&replacement_path))?;
                let project = require_project_for_entity(
                    connection,
                    entity_kind,
                    &entity.entity_id,
                    workspace_id,
                )
                .await?;
                if project.repository != commit.repository {
                    return Err(StoreError::RepositoryMismatch {
                        expected: project.repository,
                        actual: commit.repository.clone(),
                    });
                }
                let replacement = GitCommitAttributionDefinition {
                    entity_kind,
                    entity_id: entity.entity_id,
                    commit: replacement.commit.clone(),
                };
                if previous == replacement {
                    return Err(StoreError::invalid_hierarchy_transition(
                        &replacement_path,
                        "replacement must change the Git SHA or hierarchy target",
                    ));
                }
                if replacement.commit.commit_sha != commit.commit_sha
                    && scalar_exists(
                        connection,
                        "SELECT 1 FROM coordination_git_commits WHERE workspace_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
                        vec![
                            Value::Text(workspace_id.to_owned()),
                            Value::Text(commit.repository.clone()),
                            Value::Text(replacement.commit.commit_sha.clone()),
                        ],
                    )
                    .await?
                {
                    return Err(StoreError::invalid_hierarchy_transition(
                        &replacement_path,
                        format!(
                            "already has replacement Git commit '{}' attributed in repository '{}'",
                            replacement.commit.commit_sha, replacement.commit.repository
                        ),
                    ));
                }
                Some(replacement)
            } else {
                None
            };
            let review_invalidations = review_invalidations_for_git_supersession(
                connection,
                workspace_id,
                &previous,
                resolved_replacement.as_ref(),
            )
            .await?;
            Ok(EventPayload::GitCommitSuperseded {
                previous,
                replacement: resolved_replacement,
                reason: reason.clone(),
                review_invalidations,
            })
        }
        _ => unreachable!("Git supersession commands are routed by prepare_payload"),
    }
}

async fn prepare_coordination_run_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::CreateCoordinationRun {
            owner_project_path,
            code,
            ordinal,
            title,
            kind,
            participants,
            ..
        } => {
            let owner_entity =
                resolve_entity_path(connection, workspace_id, owner_project_path).await?;
            let owner_project_id = &owner_entity.entity_id;
            let owner = require_project(connection, owner_project_id, workspace_id).await?;
            if owner.archived {
                return Err(StoreError::ArchivedHierarchyEntity {
                    entity_kind: EntityKind::Project,
                    path: owner_project_path.as_str().to_owned(),
                });
            }
            ensure_unique_entity(
                connection,
                "coordination_runs",
                "owner_project_id",
                owner_project_id,
                code,
                *ordinal,
            )
            .await?;
            let mut definitions = Vec::with_capacity(participants.len());
            for participant in participants {
                let participant_entity =
                    resolve_entity_path(connection, workspace_id, &participant.project_path)
                        .await?;
                let project =
                    require_project(connection, &participant_entity.entity_id, workspace_id)
                        .await?;
                if project.archived {
                    return Err(StoreError::ArchivedHierarchyEntity {
                        entity_kind: EntityKind::Project,
                        path: participant.project_path.as_str().to_owned(),
                    });
                }
                definitions.push(CoordinationParticipantDefinition {
                    project_id: participant_entity.entity_id,
                    ordinal: participant.ordinal,
                    role: participant.role.clone(),
                });
            }
            Ok(EventPayload::CoordinationRunCreated {
                owner_project_id: owner_project_id.clone(),
                run: CoordinationRunDefinition {
                    run_id: Uuid::now_v7().to_string(),
                    code: code.clone(),
                    ordinal: *ordinal,
                    title: title.clone(),
                    kind: kind.clone(),
                },
                participants: definitions,
            })
        }
        _ => unreachable!("coordination run commands are routed by prepare_payload"),
    }
}

async fn prepare_coordination_run_state_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::SetCoordinationRunState {
            run_id,
            transition,
            note,
            ..
        } => {
            let run = require_run(connection, run_id, workspace_id).await?;
            let current = match (run.status, transition) {
                (CoordinationRunStatus::Planned, CoordinationRunTransition::Activate)
                | (CoordinationRunStatus::Blocked, CoordinationRunTransition::Resume) => {
                    CoordinationRunStatus::Active
                }
                (CoordinationRunStatus::Active, CoordinationRunTransition::Block) => {
                    CoordinationRunStatus::Blocked
                }
                (CoordinationRunStatus::Active, CoordinationRunTransition::Complete) => {
                    if scalar_exists(
                        connection,
                        "SELECT 1 FROM coordination_handoffs WHERE run_id = ? AND status NOT IN ('integrated', 'superseded') LIMIT 1",
                        vec![Value::Text(run_id.clone())],
                    )
                    .await?
                    {
                        return Err(StoreError::InvalidTransition(
                            "a coordination run can complete only after every handoff is integrated or superseded".into(),
                        ));
                    }
                    CoordinationRunStatus::Completed
                }
                (status, CoordinationRunTransition::Supersede) if !status.is_terminal() => {
                    CoordinationRunStatus::Superseded
                }
                _ => {
                    return Err(StoreError::InvalidTransition(format!(
                        "coordination run '{run_id}' cannot apply {transition:?} while {}",
                        run.status.as_str()
                    )));
                }
            };
            Ok(EventPayload::CoordinationRunStateChanged {
                run_id: run_id.clone(),
                previous: run.status,
                current,
                note: note.clone(),
            })
        }
        _ => unreachable!("coordination run state commands are routed by prepare_payload"),
    }
}

async fn prepare_handoff_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::IssueHandoff {
            run_id,
            issuer_project_path,
            recipient_project_path,
            code,
            ordinal,
            objective,
            ..
        } => {
            let run = require_run(connection, run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active {
                return Err(StoreError::InvalidTransition(
                    "handoffs can be issued only while their coordination run is active".into(),
                ));
            }
            let issuer_project_id =
                resolve_entity_path(connection, workspace_id, issuer_project_path)
                    .await?
                    .entity_id;
            let recipient_project_id =
                resolve_entity_path(connection, workspace_id, recipient_project_path)
                    .await?
                    .entity_id;
            for (project_path, project_id) in [
                (issuer_project_path, &issuer_project_id),
                (recipient_project_path, &recipient_project_id),
            ] {
                if !scalar_exists(
                    connection,
                    "SELECT 1 FROM coordination_run_participants WHERE run_id = ? AND project_id = ? LIMIT 1",
                    vec![Value::Text(run_id.clone()), Value::Text(project_id.clone())],
                )
                .await?
                {
                    return Err(StoreError::invalid_hierarchy_filter(
                        project_path,
                        format!("is not a participant in coordination run '{run_id}'"),
                    ));
                }
            }
            ensure_unique_entity(
                connection,
                "coordination_handoffs",
                "run_id",
                run_id,
                code,
                *ordinal,
            )
            .await?;
            Ok(EventPayload::HandoffIssued {
                run_id: run_id.clone(),
                handoff: HandoffDefinition {
                    handoff_id: Uuid::now_v7().to_string(),
                    code: code.clone(),
                    ordinal: *ordinal,
                    objective: objective.clone(),
                    issuer_project_id,
                    recipient_project_id,
                },
            })
        }
        _ => unreachable!("handoff commands are routed by prepare_payload"),
    }
}

async fn prepare_candidate_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::PublishCandidate {
            handoff_id,
            repository,
            commit_sha,
            report_uri,
            report_digest,
            ..
        } => {
            let handoff = require_handoff(connection, handoff_id, workspace_id).await?;
            let run = require_run(connection, &handoff.run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active {
                return Err(StoreError::InvalidTransition(
                    "candidates can be published only while their coordination run is active"
                        .into(),
                ));
            }
            if handoff.blocked_reason.is_some() {
                return Err(StoreError::InvalidTransition(
                    "blocked handoffs cannot publish candidates".into(),
                ));
            }
            if !matches!(
                handoff.status,
                HandoffStatus::Issued | HandoffStatus::Rejected
            ) {
                return Err(StoreError::InvalidTransition(format!(
                    "handoff '{handoff_id}' cannot publish a candidate while {}",
                    handoff.status.as_str()
                )));
            }
            let project =
                require_project(connection, &handoff.recipient_project_id, workspace_id).await?;
            if project.repository != *repository {
                return Err(StoreError::RepositoryMismatch {
                    expected: project.repository,
                    actual: repository.clone(),
                });
            }
            if scalar_exists(
                connection,
                "SELECT 1 FROM coordination_candidates WHERE workspace_id = ? AND handoff_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
                vec![
                    Value::Text(workspace_id.to_owned()),
                    Value::Text(handoff_id.clone()),
                    Value::Text(repository.clone()),
                    Value::Text(commit_sha.clone()),
                ],
            )
            .await?
            {
                return Err(StoreError::InvalidTransition(
                    "this immutable candidate has already been published".into(),
                ));
            }
            Ok(EventPayload::CandidatePublished {
                handoff_id: handoff_id.clone(),
                candidate: CandidateDefinition {
                    candidate_id: Uuid::now_v7().to_string(),
                    project_id: handoff.recipient_project_id,
                    repository: repository.clone(),
                    commit_sha: commit_sha.clone(),
                    report_uri: report_uri.clone(),
                    report_digest: report_digest.clone(),
                },
            })
        }
        _ => unreachable!("candidate commands are routed by prepare_payload"),
    }
}

async fn prepare_handoff_state_payload(
    connection: &Connection,
    command: &Command,
) -> Result<EventPayload, StoreError> {
    let workspace_id = command.header().workspace_id();
    match command {
        Command::SetHandoffState {
            handoff_id,
            transition,
            note,
            ..
        } => {
            let handoff = require_handoff(connection, handoff_id, workspace_id).await?;
            let run = require_run(connection, &handoff.run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active
                && *transition != HandoffTransition::Supersede
            {
                return Err(StoreError::InvalidTransition(
                    "handoff state can advance only while its coordination run is active".into(),
                ));
            }
            if handoff.blocked_reason.is_some()
                && matches!(
                    transition,
                    HandoffTransition::Accept | HandoffTransition::Integrate
                )
            {
                return Err(StoreError::InvalidTransition(
                    "blocked handoffs cannot be accepted or integrated".into(),
                ));
            }
            let current = match (handoff.status, transition) {
                (HandoffStatus::CandidatePublished, HandoffTransition::Accept) => {
                    HandoffStatus::Accepted
                }
                (HandoffStatus::CandidatePublished, HandoffTransition::Reject) => {
                    HandoffStatus::Rejected
                }
                (HandoffStatus::Accepted, HandoffTransition::Integrate) => {
                    HandoffStatus::Integrated
                }
                (status, HandoffTransition::Supersede) if !status.is_terminal() => {
                    HandoffStatus::Superseded
                }
                _ => {
                    return Err(StoreError::InvalidTransition(format!(
                        "handoff '{handoff_id}' cannot apply {transition:?} while {}",
                        handoff.status.as_str()
                    )));
                }
            };
            Ok(EventPayload::HandoffStateChanged {
                handoff_id: handoff_id.clone(),
                previous: handoff.status,
                current,
                note: note.clone(),
            })
        }
        Command::SetHandoffBlocked {
            handoff_id,
            blocked,
            reason,
            ..
        } => {
            let handoff = require_handoff(connection, handoff_id, workspace_id).await?;
            let run = require_run(connection, &handoff.run_id, workspace_id).await?;
            if run.status != CoordinationRunStatus::Active {
                return Err(StoreError::InvalidTransition(
                    "handoff blockers can change only while their coordination run is active"
                        .into(),
                ));
            }
            if handoff.status.is_terminal() {
                return Err(StoreError::InvalidTransition(
                    "terminal handoffs cannot change blocker state".into(),
                ));
            }
            if *blocked == handoff.blocked_reason.is_some() {
                return Err(StoreError::InvalidTransition(format!(
                    "handoff '{handoff_id}' is already {}",
                    if *blocked { "blocked" } else { "unblocked" }
                )));
            }
            Ok(EventPayload::HandoffBlockChanged {
                handoff_id: handoff_id.clone(),
                blocked: *blocked,
                reason: reason.clone(),
            })
        }
        _ => unreachable!("handoff state commands are routed by prepare_payload"),
    }
}

fn require_open_cycle(cycle: &CycleContext, cycle_path: &EntityPath) -> Result<(), StoreError> {
    if cycle.closed {
        Err(StoreError::invalid_hierarchy_transition(
            cycle_path,
            "is closed and cannot change execution state",
        ))
    } else {
        Ok(())
    }
}

fn require_task_cycle_open(task: &TaskStateRow, task_path: &EntityPath) -> Result<(), StoreError> {
    if task.cycle_closed {
        let cycle_path = task_path.parent().expect("task path has a cycle parent");
        Err(StoreError::invalid_hierarchy_transition(
            &cycle_path,
            "is closed and cannot change task state",
        ))
    } else {
        Ok(())
    }
}

async fn entity_cycle_id(
    connection: &Connection,
    entity_kind: EntityKind,
    entity_id: &str,
) -> Result<Option<String>, StoreError> {
    match entity_kind {
        EntityKind::Cycle => Ok(Some(entity_id.to_owned())),
        EntityKind::Task => {
            let mut rows = connection
                .query(
                    "SELECT cycle_id FROM coordination_tasks WHERE entity_id = ? LIMIT 1",
                    vec![Value::Text(entity_id.to_owned())],
                )
                .await
                .map_err(StoreError::Backend)?;
            rows.next().await.map_err(StoreError::Backend)?.map_or(
                Err(StoreError::NotFound {
                    entity_kind,
                    entity_id: entity_id.to_owned(),
                }),
                |row| row.get::<String>(0).map(Some).map_err(StoreError::Backend),
            )
        }
        EntityKind::Project | EntityKind::Initiative | EntityKind::Sequence => Ok(None),
    }
}

async fn review_invalidations_for_import(
    connection: &Connection,
    workspace_id: &str,
    import: &ResolvedRepositoryHistoryImport,
) -> Result<Vec<CycleReviewInvalidationDefinition>, StoreError> {
    let task_cycles = import
        .operations
        .iter()
        .filter_map(|operation| match operation {
            ResolvedRepositoryHistoryOperation::Entity { entity, .. }
                if entity.entity_kind == EntityKind::Task =>
            {
                entity
                    .parent_id
                    .as_ref()
                    .map(|cycle_id| (entity.entity_id.clone(), cycle_id.clone()))
            }
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let mut cycle_ids = HashSet::new();
    for operation in &import.operations {
        match operation {
            ResolvedRepositoryHistoryOperation::Entity { operation, entity }
                if *operation != ImportOperation::Reuse =>
            {
                match entity.entity_kind {
                    EntityKind::Cycle => {
                        cycle_ids.insert(entity.entity_id.clone());
                    }
                    EntityKind::Task => {
                        cycle_ids.insert(entity.parent_id.clone().ok_or_else(|| {
                            StoreError::CorruptProjection(
                                "imported task operation has no cycle parent".into(),
                            )
                        })?);
                    }
                    EntityKind::Project | EntityKind::Initiative | EntityKind::Sequence => {}
                }
            }
            ResolvedRepositoryHistoryOperation::TaskDependencies {
                operation, task_id, ..
            } if *operation != ImportOperation::Reuse => {
                let cycle_id =
                    imported_or_projected_task_cycle(connection, &task_cycles, task_id).await?;
                cycle_ids.insert(cycle_id);
            }
            ResolvedRepositoryHistoryOperation::GitCommit {
                operation,
                attribution,
            } if *operation != ImportOperation::Reuse => {
                if let Some(cycle_id) = match attribution.entity_kind {
                    EntityKind::Cycle => Some(attribution.entity_id.clone()),
                    EntityKind::Task => Some(
                        imported_or_projected_task_cycle(
                            connection,
                            &task_cycles,
                            &attribution.entity_id,
                        )
                        .await?,
                    ),
                    EntityKind::Project | EntityKind::Initiative | EntityKind::Sequence => None,
                } {
                    cycle_ids.insert(cycle_id);
                }
            }
            _ => {}
        }
    }
    current_review_invalidations_for_cycles(connection, workspace_id, &cycle_ids).await
}

async fn imported_or_projected_task_cycle(
    connection: &Connection,
    task_cycles: &HashMap<String, String>,
    task_id: &str,
) -> Result<String, StoreError> {
    if let Some(cycle_id) = task_cycles.get(task_id) {
        return Ok(cycle_id.clone());
    }
    entity_cycle_id(connection, EntityKind::Task, task_id)
        .await?
        .ok_or_else(|| {
            StoreError::CorruptProjection(format!("task import operation '{task_id}' has no cycle"))
        })
}

async fn review_invalidations_for_git_supersession(
    connection: &Connection,
    workspace_id: &str,
    previous: &GitCommitAttributionDefinition,
    replacement: Option<&GitCommitAttributionDefinition>,
) -> Result<Vec<CycleReviewInvalidationDefinition>, StoreError> {
    let mut cycle_ids = HashSet::new();
    for attribution in [Some(previous), replacement].into_iter().flatten() {
        if let Some(cycle_id) =
            entity_cycle_id(connection, attribution.entity_kind, &attribution.entity_id).await?
        {
            cycle_ids.insert(cycle_id);
        }
    }
    current_review_invalidations_for_cycles(connection, workspace_id, &cycle_ids).await
}

async fn review_invalidations_for_entity(
    connection: &Connection,
    entity_kind: EntityKind,
    entity_id: &str,
) -> Result<Vec<CycleReviewInvalidationDefinition>, StoreError> {
    let Some(cycle_id) = entity_cycle_id(connection, entity_kind, entity_id).await? else {
        return Ok(Vec::new());
    };
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_cycles WHERE entity_id = ? AND closed = 1 LIMIT 1",
        vec![Value::Text(cycle_id.clone())],
    )
    .await?
    {
        return Ok(Vec::new());
    }
    current_review_invalidation(connection, &cycle_id).await
}

async fn require_entity_cycle_open(
    connection: &Connection,
    entity_kind: EntityKind,
    entity_id: &str,
    target_path: &EntityPath,
) -> Result<(), StoreError> {
    let Some(cycle_id) = entity_cycle_id(connection, entity_kind, entity_id).await? else {
        return Ok(());
    };
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_cycles WHERE entity_id = ? AND closed = 1 LIMIT 1",
        vec![Value::Text(cycle_id)],
    )
    .await?
    {
        let cycle_path = target_path
            .ancestor_or_self(EntityKind::Cycle)
            .expect("cycle-scoped entity has a cycle path");
        return Err(StoreError::invalid_hierarchy_transition(
            &cycle_path,
            "is closed and cannot receive new Git attribution",
        ));
    }
    Ok(())
}

fn new_entity(code: &str, ordinal: u32, title: &str) -> EntityDefinition {
    EntityDefinition {
        entity_id: Uuid::now_v7().to_string(),
        code: code.to_owned(),
        ordinal,
        title: title.to_owned(),
    }
}

async fn resolve_new_tasks(
    connection: &Connection,
    workspace_id: &str,
    cycle_id: &str,
    tasks: &[NormalizedTaskInput],
) -> Result<Vec<TaskDefinition>, StoreError> {
    let ids = tasks
        .iter()
        .map(|task| (task.path.as_str().to_owned(), Uuid::now_v7().to_string()))
        .collect::<HashMap<_, _>>();
    let mut definitions = Vec::with_capacity(tasks.len());

    for task in tasks {
        let entity_id = ids
            .get(task.path.as_str())
            .expect("every normalized task has a generated identity")
            .clone();
        let mut dependencies = Vec::with_capacity(task.depends_on.len());
        let mut seen = HashSet::with_capacity(task.depends_on.len());
        for authored in &task.depends_on {
            let dependency_id = if let Some(local_id) = ids.get(authored.as_str()) {
                local_id.clone()
            } else {
                let dependency = resolve_entity_path(connection, workspace_id, authored).await?;
                require_task_dependency(
                    connection,
                    &dependency.entity_id,
                    cycle_id,
                    workspace_id,
                    &task.path,
                    authored,
                )
                .await?;
                dependency.entity_id
            };
            if dependency_id == entity_id {
                return Err(StoreError::invalid_hierarchy_dependency(
                    &task.path,
                    Some(authored),
                    "cannot depend on itself",
                ));
            }
            if seen.insert(dependency_id.clone()) {
                dependencies.push(dependency_id);
            }
        }
        definitions.push(TaskDefinition {
            entity: EntityDefinition {
                entity_id,
                code: task.path.code().to_owned(),
                ordinal: task.path.ordinal(),
                title: task.title.clone(),
            },
            depends_on_task_ids: dependencies,
        });
    }
    ensure_acyclic_dependencies(&definitions, tasks)?;
    Ok(definitions)
}

fn ensure_acyclic_dependencies(
    definitions: &[TaskDefinition],
    authored_tasks: &[NormalizedTaskInput],
) -> Result<(), StoreError> {
    let local_ids = definitions
        .iter()
        .map(|task| task.entity.entity_id.as_str())
        .collect::<HashSet<_>>();
    let edges = definitions.iter().flat_map(|task| {
        task.depends_on_task_ids
            .iter()
            .filter(|dependency| local_ids.contains(dependency.as_str()))
            .map(|dependency| (task.entity.entity_id.as_str(), dependency.as_str()))
    });
    if dependency_graph_has_cycle(edges) {
        let cycle_path = authored_tasks
            .first()
            .and_then(|task| task.path.parent())
            .expect("a dependency cycle contains at least one task");
        return Err(StoreError::invalid_hierarchy_dependency(
            &cycle_path,
            None,
            "contains a cyclic task dependency graph",
        ));
    }
    Ok(())
}

pub(super) fn dependency_graph_has_cycle<'a>(
    edges: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> bool {
    let mut indegree = HashMap::<&str, usize>::new();
    let mut dependents = HashMap::<&str, Vec<&str>>::new();
    for (task_id, dependency_id) in edges {
        *indegree.entry(task_id).or_default() += 1;
        indegree.entry(dependency_id).or_default();
        dependents.entry(dependency_id).or_default().push(task_id);
    }

    let mut ready = indegree
        .iter()
        .filter_map(|(task_id, degree)| (*degree == 0).then_some(*task_id))
        .collect::<Vec<_>>();
    let mut visited = 0_usize;
    while let Some(task_id) = ready.pop() {
        visited += 1;
        for dependent in dependents.get(task_id).into_iter().flatten() {
            let degree = indegree
                .get_mut(dependent)
                .expect("every dependent is present in the graph");
            *degree -= 1;
            if *degree == 0 {
                ready.push(dependent);
            }
        }
    }
    visited != indegree.len()
}
