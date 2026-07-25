use turso::{Connection, Database, Value, transaction::TransactionBehavior};

use crate::{
    history_import_store::apply_repository_history_import_projection,
    model::{
        EntityFields, EntityKind, EventPayload, RevisionOwnerKind, TaskDefinition, TaskStatus,
    },
};

use super::{
    EVENT_COLUMNS, StoreError, decode_stored_event, dependency_graph_has_cycle, entity_table,
    scalar_exists, scalar_i64, scalar_text,
};

pub(crate) async fn apply_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    apply_event_projection(
        connection,
        workspace_id,
        actor_workspace_id,
        payload,
        sequence,
    )
    .await?;
    connection
        .execute(
            "UPDATE coordination_projection_meta SET last_sequence = ? WHERE singleton = 1",
            vec![Value::Integer(sequence)],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn apply_event_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::ProjectCreated { .. } | EventPayload::InitiativeCreated { .. } => {
            apply_hierarchy_root_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::SpecRevisionPublished { .. }
        | EventPayload::RepositoryHistoryImported { .. } => {
            apply_revision_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                payload,
                sequence,
            )
            .await
        }
        EventPayload::SequenceCreated { .. } => {
            apply_sequence_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::CycleCreated { .. } => {
            apply_cycle_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::TaskAdded { .. } => {
            apply_task_addition_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::EntityUpdated { .. }
        | EventPayload::EntityArchiveChanged { .. }
        | EventPayload::SequenceSpecRevisionAdopted { .. }
        | EventPayload::CycleRebased { .. } => {
            apply_entity_change_projection(connection, payload, sequence).await
        }
        EventPayload::TaskCheckedOut { .. }
        | EventPayload::TaskCheckedIn { .. }
        | EventPayload::TaskStateChanged { .. } => {
            apply_task_state_projection(connection, actor_workspace_id, payload, sequence).await
        }
        EventPayload::GitCommitRecorded { .. } => {
            apply_git_record_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                payload,
                sequence,
            )
            .await
        }
        EventPayload::GitCommitSuperseded { .. } => {
            apply_git_supersession_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                payload,
                sequence,
            )
            .await
        }
        EventPayload::CoordinationRunCreated { .. }
        | EventPayload::CoordinationRunStateChanged { .. } => {
            apply_coordination_run_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::HandoffIssued { .. } => {
            apply_handoff_issue_projection(connection, workspace_id, payload, sequence).await
        }
        EventPayload::HandoffStateChanged { .. } | EventPayload::HandoffBlockChanged { .. } => {
            apply_handoff_state_projection(connection, payload, sequence).await
        }
        EventPayload::CandidatePublished { .. } => {
            apply_candidate_projection(connection, workspace_id, payload, sequence).await
        }
    }
}

async fn apply_hierarchy_root_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::ProjectCreated { project } => {
            connection
                .execute(
                    "INSERT INTO coordination_projects (entity_id, workspace_id, code, ordinal, title, repository, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(project.entity.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project.entity.code.clone()),
                        Value::Integer(i64::from(project.entity.ordinal)),
                        Value::Text(project.entity.title.clone()),
                        Value::Text(project.repository.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::InitiativeCreated {
            project_id,
            initiative,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_initiatives (entity_id, workspace_id, project_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(initiative.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id.clone()),
                        Value::Text(initiative.code.clone()),
                        Value::Integer(i64::from(initiative.ordinal)),
                        Value::Text(initiative.title.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("hierarchy root events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_revision_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::SpecRevisionPublished {
            owner_kind,
            owner_id,
            spec_revision,
        } => {
            let project_id = match owner_kind {
                RevisionOwnerKind::Project => owner_id.clone(),
                RevisionOwnerKind::Initiative => scalar_text(
                    connection,
                    "SELECT project_id FROM coordination_initiatives WHERE entity_id = ? LIMIT 1",
                    vec![Value::Text(owner_id.clone())],
                )
                .await?,
            };
            connection
                .execute(
                    "INSERT INTO coordination_spec_revisions (spec_revision_id, workspace_id, project_id, owner_kind, owner_id, revision, artifact_uri, artifact_digest, published_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(spec_revision.spec_revision_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id),
                        Value::Text(owner_kind.as_str().to_owned()),
                        Value::Text(owner_id.clone()),
                        Value::Text(spec_revision.revision.clone()),
                        Value::Text(spec_revision.artifact_uri.clone()),
                        Value::Text(spec_revision.artifact_digest.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::RepositoryHistoryImported { import, .. } => {
            apply_repository_history_import_projection(
                connection,
                workspace_id,
                actor_workspace_id,
                import,
                sequence,
            )
            .await?;
        }
        _ => unreachable!("revision events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_sequence_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::SequenceCreated {
            initiative_id,
            spec_revision_id,
            sequence: entity,
        } => {
            let project_id = scalar_text(
                connection,
                "SELECT project_id FROM coordination_initiatives WHERE entity_id = ? LIMIT 1",
                vec![Value::Text(initiative_id.clone())],
            )
            .await?;
            connection
                .execute(
                    "INSERT INTO coordination_sequences (entity_id, workspace_id, project_id, initiative_id, spec_revision_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(entity.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id),
                        Value::Text(initiative_id.clone()),
                        Value::Text(spec_revision_id.clone()),
                        Value::Text(entity.code.clone()),
                        Value::Integer(i64::from(entity.ordinal)),
                        Value::Text(entity.title.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("sequence events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_cycle_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::CycleCreated {
            initiative_id,
            sequence_id,
            spec_revision_id,
            cycle,
            tasks,
        } => {
            let project_id = scalar_text(
                connection,
                "SELECT project_id FROM coordination_sequences WHERE entity_id = ? LIMIT 1",
                vec![Value::Text(sequence_id.clone())],
            )
            .await?;
            connection
                .execute(
                    "INSERT INTO coordination_cycles (entity_id, workspace_id, project_id, initiative_id, sequence_id, spec_revision_id, code, ordinal, title, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
                    vec![
                        Value::Text(cycle.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(project_id.clone()),
                        Value::Text(initiative_id.clone()),
                        Value::Text(sequence_id.clone()),
                        Value::Text(spec_revision_id.clone()),
                        Value::Text(cycle.code.clone()),
                        Value::Integer(i64::from(cycle.ordinal)),
                        Value::Text(cycle.title.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            let location = TaskLocation {
                workspace: workspace_id,
                project: &project_id,
                initiative: initiative_id,
                sequence: sequence_id,
                cycle: &cycle.entity_id,
            };
            for task in tasks {
                insert_task_row(connection, &location, task, sequence).await?;
            }
            for task in tasks {
                insert_task_dependencies(connection, task).await?;
            }
        }
        _ => unreachable!("cycle events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_task_addition_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::TaskAdded {
            initiative_id,
            sequence_id,
            cycle_id,
            task,
        } => {
            let project_id = scalar_text(
                connection,
                "SELECT project_id FROM coordination_cycles WHERE entity_id = ? LIMIT 1",
                vec![Value::Text(cycle_id.clone())],
            )
            .await?;
            let location = TaskLocation {
                workspace: workspace_id,
                project: &project_id,
                initiative: initiative_id,
                sequence: sequence_id,
                cycle: cycle_id,
            };
            insert_task_row(connection, &location, task, sequence).await?;
            insert_task_dependencies(connection, task).await?;
        }
        _ => unreachable!("task addition events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_entity_change_projection(
    connection: &Connection,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::EntityUpdated {
            entity_kind,
            entity_id,
            parent_id: _,
            previous: _,
            current,
        } => {
            apply_entity_update(connection, *entity_kind, entity_id, current, sequence).await?;
        }
        EventPayload::EntityArchiveChanged {
            entity_kind,
            entity_id,
            archived,
            ..
        } => {
            let table = entity_table(*entity_kind);
            let sql =
                format!("UPDATE {table} SET archived = ?, last_sequence = ? WHERE entity_id = ?");
            connection
                .execute(
                    sql,
                    vec![
                        Value::Integer(i64::from(*archived)),
                        Value::Integer(sequence),
                        Value::Text(entity_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::SequenceSpecRevisionAdopted {
            sequence_id,
            spec_revision_id,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_sequences SET spec_revision_id = ?, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(spec_revision_id.clone()),
                        Value::Integer(sequence),
                        Value::Text(sequence_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        EventPayload::CycleRebased {
            cycle_id,
            spec_revision_id,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_cycles SET spec_revision_id = ?, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(spec_revision_id.clone()),
                        Value::Integer(sequence),
                        Value::Text(cycle_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("entity change events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_task_state_projection(
    connection: &Connection,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::TaskCheckedOut { task_id } => {
            execute_task_update(
                connection,
                "UPDATE coordination_tasks SET status = 'checked_out', checked_out_by_workspace_id = ?, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                vec![
                    Value::Text(actor_workspace_id.to_owned()),
                    Value::Integer(sequence),
                    Value::Text(task_id.clone()),
                ],
                task_id,
            )
            .await?;
        }
        EventPayload::TaskCheckedIn { task_id, .. } => {
            execute_task_update(
                connection,
                "UPDATE coordination_tasks SET status = 'pending', checked_out_by_workspace_id = NULL, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                vec![Value::Integer(sequence), Value::Text(task_id.clone())],
                task_id,
            )
            .await?;
        }
        EventPayload::TaskStateChanged {
            task_id,
            current,
            note,
            ..
        } => {
            if *current == TaskStatus::Blocked {
                execute_task_update(
                    connection,
                    "UPDATE coordination_tasks SET status = 'blocked', blocked_reason = ?, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        note.clone().map_or(Value::Null, Value::Text),
                        Value::Integer(sequence),
                        Value::Text(task_id.clone()),
                    ],
                    task_id,
                )
                .await?;
            } else {
                execute_task_update(
                    connection,
                    "UPDATE coordination_tasks SET status = ?, checked_out_by_workspace_id = NULL, blocked_reason = NULL, last_sequence = ? WHERE entity_id = ?",
                    vec![
                        Value::Text(current.as_str().to_owned()),
                        Value::Integer(sequence),
                        Value::Text(task_id.clone()),
                    ],
                    task_id,
                )
                .await?;
            }
        }
        _ => unreachable!("task state events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn execute_task_update(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
    task_id: &str,
) -> Result<(), StoreError> {
    let changed = connection
        .execute(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    if changed == 1 {
        Ok(())
    } else {
        Err(StoreError::CorruptProjection(format!(
            "task state event references missing task '{task_id}'"
        )))
    }
}

async fn apply_git_record_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::GitCommitRecorded {
            entity_kind,
            entity_id,
            commit,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(entity_kind.as_str().to_owned()),
                        Value::Text(commit.repository.clone()),
                        Value::Text(commit.commit_sha.clone()),
                        Value::Text(actor_workspace_id.to_owned()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            let table = entity_table(*entity_kind);
            connection
                .execute(
                    format!("UPDATE {table} SET last_sequence = ? WHERE entity_id = ?"),
                    vec![Value::Integer(sequence), Value::Text(entity_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("Git record events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_git_supersession_projection(
    connection: &Connection,
    workspace_id: &str,
    actor_workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::GitCommitSuperseded {
            previous,
            replacement,
            ..
        } => {
            let deleted = connection
                .execute(
                    "DELETE FROM coordination_git_commits WHERE entity_id = ? AND workspace_id = ? AND entity_kind = ? AND repository = ? AND commit_sha = ?",
                    vec![
                        Value::Text(previous.entity_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(previous.entity_kind.as_str().to_owned()),
                        Value::Text(previous.commit.repository.clone()),
                        Value::Text(previous.commit.commit_sha.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            if deleted != 1 {
                return Err(StoreError::CorruptProjection(format!(
                    "superseded Git commit '{}' is not the current attribution in repository '{}'",
                    previous.commit.commit_sha, previous.commit.repository
                )));
            }
            let previous_table = entity_table(previous.entity_kind);
            connection
                .execute(
                    format!("UPDATE {previous_table} SET last_sequence = ? WHERE entity_id = ?"),
                    vec![
                        Value::Integer(sequence),
                        Value::Text(previous.entity_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;

            if let Some(replacement) = replacement {
                connection
                    .execute(
                        "INSERT INTO coordination_git_commits (entity_id, workspace_id, entity_kind, repository, commit_sha, recorded_by_workspace_id, recorded_sequence) VALUES (?, ?, ?, ?, ?, ?, ?)",
                        vec![
                            Value::Text(replacement.entity_id.clone()),
                            Value::Text(workspace_id.to_owned()),
                            Value::Text(replacement.entity_kind.as_str().to_owned()),
                            Value::Text(replacement.commit.repository.clone()),
                            Value::Text(replacement.commit.commit_sha.clone()),
                            Value::Text(actor_workspace_id.to_owned()),
                            Value::Integer(sequence),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
                let replacement_table = entity_table(replacement.entity_kind);
                connection
                    .execute(
                        format!(
                            "UPDATE {replacement_table} SET last_sequence = ? WHERE entity_id = ?"
                        ),
                        vec![
                            Value::Integer(sequence),
                            Value::Text(replacement.entity_id.clone()),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
            }
        }
        _ => unreachable!("Git supersession events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_coordination_run_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::CoordinationRunCreated {
            owner_project_id,
            run,
            participants,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_runs (run_id, workspace_id, owner_project_id, code, ordinal, title, kind, status, note, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, 'planned', NULL, ?)",
                    vec![
                        Value::Text(run.run_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(owner_project_id.clone()),
                        Value::Text(run.code.clone()),
                        Value::Integer(i64::from(run.ordinal)),
                        Value::Text(run.title.clone()),
                        Value::Text(run.kind.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            for participant in participants {
                connection
                    .execute(
                        "INSERT INTO coordination_run_participants (run_id, project_id, ordinal, role) VALUES (?, ?, ?, ?)",
                        vec![
                            Value::Text(run.run_id.clone()),
                            Value::Text(participant.project_id.clone()),
                            Value::Integer(i64::from(participant.ordinal)),
                            Value::Text(participant.role.clone()),
                        ],
                    )
                    .await
                    .map_err(StoreError::Backend)?;
            }
        }
        EventPayload::CoordinationRunStateChanged {
            run_id,
            current,
            note,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_runs SET status = ?, note = ?, last_sequence = ? WHERE run_id = ?",
                    vec![
                        Value::Text(current.as_str().to_owned()),
                        note.clone().map_or(Value::Null, Value::Text),
                        Value::Integer(sequence),
                        Value::Text(run_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("coordination run events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_handoff_issue_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::HandoffIssued { run_id, handoff } => {
            connection
                .execute(
                    "INSERT INTO coordination_handoffs (handoff_id, workspace_id, run_id, issuer_project_id, recipient_project_id, code, ordinal, objective, status, blocked_reason, note, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'issued', NULL, NULL, ?)",
                    vec![
                        Value::Text(handoff.handoff_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(run_id.clone()),
                        Value::Text(handoff.issuer_project_id.clone()),
                        Value::Text(handoff.recipient_project_id.clone()),
                        Value::Text(handoff.code.clone()),
                        Value::Integer(i64::from(handoff.ordinal)),
                        Value::Text(handoff.objective.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            connection
                .execute(
                    "UPDATE coordination_runs SET last_sequence = ? WHERE run_id = ?",
                    vec![Value::Integer(sequence), Value::Text(run_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
        }
        _ => unreachable!("handoff issue events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_candidate_projection(
    connection: &Connection,
    workspace_id: &str,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::CandidatePublished {
            handoff_id,
            candidate,
        } => {
            connection
                .execute(
                    "INSERT INTO coordination_candidates (candidate_id, workspace_id, handoff_id, project_id, repository, commit_sha, report_uri, report_digest, published_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    vec![
                        Value::Text(candidate.candidate_id.clone()),
                        Value::Text(workspace_id.to_owned()),
                        Value::Text(handoff_id.clone()),
                        Value::Text(candidate.project_id.clone()),
                        Value::Text(candidate.repository.clone()),
                        Value::Text(candidate.commit_sha.clone()),
                        Value::Text(candidate.report_uri.clone()),
                        Value::Text(candidate.report_digest.clone()),
                        Value::Integer(sequence),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            connection
                .execute(
                    "UPDATE coordination_handoffs SET status = 'candidate_published', note = NULL, last_sequence = ? WHERE handoff_id = ?",
                    vec![Value::Integer(sequence), Value::Text(handoff_id.clone())],
                )
                .await
                .map_err(StoreError::Backend)?;
            touch_run_for_handoff(connection, handoff_id, sequence).await?;
        }
        _ => unreachable!("candidate events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn apply_handoff_state_projection(
    connection: &Connection,
    payload: &EventPayload,
    sequence: i64,
) -> Result<(), StoreError> {
    match payload {
        EventPayload::HandoffStateChanged {
            handoff_id,
            current,
            note,
            ..
        } => {
            connection
                .execute(
                    "UPDATE coordination_handoffs SET status = ?, note = ?, last_sequence = ? WHERE handoff_id = ?",
                    vec![
                        Value::Text(current.as_str().to_owned()),
                        note.clone().map_or(Value::Null, Value::Text),
                        Value::Integer(sequence),
                        Value::Text(handoff_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            touch_run_for_handoff(connection, handoff_id, sequence).await?;
        }
        EventPayload::HandoffBlockChanged {
            handoff_id,
            blocked,
            reason,
        } => {
            connection
                .execute(
                    "UPDATE coordination_handoffs SET blocked_reason = ?, last_sequence = ? WHERE handoff_id = ?",
                    vec![
                        if *blocked {
                            Value::Text(reason.clone())
                        } else {
                            Value::Null
                        },
                        Value::Integer(sequence),
                        Value::Text(handoff_id.clone()),
                    ],
                )
                .await
                .map_err(StoreError::Backend)?;
            touch_run_for_handoff(connection, handoff_id, sequence).await?;
        }
        _ => unreachable!("handoff state events are routed by apply_event_projection"),
    }
    Ok(())
}

async fn touch_run_for_handoff(
    connection: &Connection,
    handoff_id: &str,
    sequence: i64,
) -> Result<(), StoreError> {
    connection
        .execute(
            "UPDATE coordination_runs SET last_sequence = ? WHERE run_id = (SELECT run_id FROM coordination_handoffs WHERE handoff_id = ?)",
            vec![Value::Integer(sequence), Value::Text(handoff_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

struct TaskLocation<'a> {
    workspace: &'a str,
    project: &'a str,
    initiative: &'a str,
    sequence: &'a str,
    cycle: &'a str,
}

async fn insert_task_row(
    connection: &Connection,
    location: &TaskLocation<'_>,
    task: &TaskDefinition,
    sequence: i64,
) -> Result<(), StoreError> {
    connection
        .execute(
            "INSERT INTO coordination_tasks (entity_id, workspace_id, project_id, initiative_id, sequence_id, cycle_id, code, ordinal, title, status, archived, last_sequence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', 0, ?)",
            vec![
                Value::Text(task.entity.entity_id.clone()),
                Value::Text(location.workspace.to_owned()),
                Value::Text(location.project.to_owned()),
                Value::Text(location.initiative.to_owned()),
                Value::Text(location.sequence.to_owned()),
                Value::Text(location.cycle.to_owned()),
                Value::Text(task.entity.code.clone()),
                Value::Integer(i64::from(task.entity.ordinal)),
                Value::Text(task.entity.title.clone()),
                Value::Integer(sequence),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

async fn insert_task_dependencies(
    connection: &Connection,
    task: &TaskDefinition,
) -> Result<(), StoreError> {
    for dependency_id in &task.depends_on_task_ids {
        connection
            .execute(
                "INSERT INTO coordination_task_dependencies (task_id, depends_on_task_id) VALUES (?, ?)",
                vec![
                    Value::Text(task.entity.entity_id.clone()),
                    Value::Text(dependency_id.clone()),
                ],
            )
            .await
            .map_err(StoreError::Backend)?;
    }
    Ok(())
}

async fn apply_entity_update(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    current: &EntityFields,
    sequence: i64,
) -> Result<(), StoreError> {
    let table = entity_table(kind);
    let sql = format!(
        "UPDATE {table} SET code = ?, ordinal = ?, title = ?, last_sequence = ? WHERE entity_id = ?"
    );
    connection
        .execute(
            sql,
            vec![
                Value::Text(current.code.clone()),
                Value::Integer(i64::from(current.ordinal)),
                Value::Text(current.title.clone()),
                Value::Integer(sequence),
                Value::Text(entity_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    Ok(())
}

pub(super) async fn rebuild_projection_if_needed(database: &Database) -> Result<(), StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(StoreError::Backend)?;
    let event_sequence = scalar_i64(
        &transaction,
        "SELECT COALESCE(MAX(sequence), 0) FROM coordination_events",
        Vec::new(),
    )
    .await?;
    let projection_sequence = scalar_i64(
        &transaction,
        "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
        Vec::new(),
    )
    .await?;
    audit_dependency_projection(&transaction).await?;
    if event_sequence == projection_sequence {
        transaction.commit().await.map_err(StoreError::Backend)?;
        return Ok(());
    }

    transaction
        .execute_batch(
            "DELETE FROM coordination_candidates;
             DELETE FROM coordination_handoffs;
             DELETE FROM coordination_run_participants;
             DELETE FROM coordination_runs;
             DELETE FROM coordination_git_commits;
             DELETE FROM coordination_task_dependency_closure;
             DELETE FROM coordination_task_dependencies;
             DELETE FROM coordination_tasks;
             DELETE FROM coordination_cycles;
             DELETE FROM coordination_sequences;
             DELETE FROM coordination_spec_revisions;
             DELETE FROM coordination_initiatives;
             DELETE FROM coordination_projects;
             UPDATE coordination_projection_meta SET last_sequence = 0 WHERE singleton = 1;",
        )
        .await
        .map_err(StoreError::Backend)?;

    let sql = format!("SELECT {EVENT_COLUMNS} FROM coordination_events ORDER BY sequence ASC");
    let mut rows = transaction
        .query(sql, Vec::<Value>::new())
        .await
        .map_err(StoreError::Backend)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        events.push(decode_stored_event(&row)?.event);
    }
    drop(rows);
    for event in events {
        apply_projection(
            &transaction,
            &event.workspace_id,
            &event.actor_workspace_id,
            &event.payload,
            event.sequence,
        )
        .await?;
    }
    audit_dependency_projection(&transaction).await?;
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(())
}

pub(crate) async fn audit_dependency_projection(connection: &Connection) -> Result<(), StoreError> {
    let mut rows = connection
        .query(
            "SELECT d.task_id, d.depends_on_task_id
             FROM coordination_task_dependencies d
             LEFT JOIN coordination_tasks task ON task.entity_id = d.task_id
             LEFT JOIN coordination_tasks dependency ON dependency.entity_id = d.depends_on_task_id
             WHERE task.entity_id IS NULL
                OR dependency.entity_id IS NULL
                OR task.workspace_id <> dependency.workspace_id
                OR task.cycle_id <> dependency.cycle_id
             LIMIT 1",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    if rows.next().await.map_err(StoreError::Backend)?.is_some() {
        return Err(StoreError::CorruptProjection(
            "task dependency crosses a workspace or cycle boundary".into(),
        ));
    }
    drop(rows);

    let mut rows = connection
        .query(
            "SELECT task_id, depends_on_task_id
             FROM coordination_task_dependencies
             ORDER BY task_id, depends_on_task_id",
            Vec::<Value>::new(),
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut edges = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        edges.push((
            row.get::<String>(0).map_err(StoreError::Backend)?,
            row.get::<String>(1).map_err(StoreError::Backend)?,
        ));
    }
    if dependency_graph_has_cycle(
        edges
            .iter()
            .map(|(task_id, dependency_id)| (task_id.as_str(), dependency_id.as_str())),
    ) {
        return Err(StoreError::CorruptProjection(
            "task dependency graph contains a cycle".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn rebuild_dependency_closure(connection: &Connection) -> Result<(), StoreError> {
    connection
        .execute_batch(
            "DELETE FROM coordination_task_dependency_closure;
             INSERT INTO coordination_task_dependency_closure (task_id, depends_on_task_id)
             SELECT task_id, depends_on_task_id
             FROM coordination_task_dependencies;",
        )
        .await
        .map_err(StoreError::Backend)?;

    loop {
        let inserted = connection
            .execute(
                "INSERT OR IGNORE INTO coordination_task_dependency_closure (task_id, depends_on_task_id)
                 SELECT path.task_id, edge.depends_on_task_id
                 FROM coordination_task_dependency_closure path
                 JOIN coordination_task_dependencies edge
                   ON edge.task_id = path.depends_on_task_id",
                Vec::<Value>::new(),
            )
            .await
            .map_err(StoreError::Backend)?;
        if inserted == 0 {
            break;
        }
    }

    if scalar_exists(
        connection,
        "SELECT 1
         FROM coordination_task_dependency_closure
         WHERE task_id = depends_on_task_id
         LIMIT 1",
        Vec::new(),
    )
    .await?
    {
        return Err(StoreError::CorruptProjection(
            "task dependency graph contains a cycle".into(),
        ));
    }
    Ok(())
}
