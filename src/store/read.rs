use std::collections::{HashMap, HashSet};

use turso::{Connection, Database, Value};

use crate::{
    model::{
        CandidateSnapshot, CoordinationParticipantSnapshot, CoordinationRunSnapshot,
        CoordinationRunStatus, CoordinationRunsResult, CycleClosureSnapshot, CyclePhase,
        CycleReviewInvalidationDefinition, CycleReviewSnapshot, CycleSnapshot, EntityKind,
        EventPayload, EventRecord, GitCommitAttributionDefinition, GitCommitDefinition,
        GitCommitSnapshot, HandoffSnapshot, HandoffStatus, HolisticReviewVerdict,
        InitiativeSnapshot, NormalizedReviewCommitsRequest, NormalizedTimelineRequest,
        ProjectSnapshot, ReviewCommitsResult, RevisionOwnerKind, SequenceSnapshot,
        SpecRevisionSnapshot, TaskSnapshot, TaskStatus, WorkQueue, WorkspaceCursor,
        WorkspaceSummary,
    },
    reference::{EntityPath, RevisionPath, SubjectPath},
    workflow::finalize_work_queue,
};

use super::{EVENT_COLUMNS, StoreError};

pub(super) async fn timeline(
    database: &Database,
    request: &NormalizedTimelineRequest,
) -> Result<Vec<EventRecord>, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let subject_id = match request.subject_path() {
        Some(path) => Some(resolve_subject_path(&transaction, request.workspace_id(), path).await?),
        None => None,
    };
    let events = read_timeline_on(
        &transaction,
        request.workspace_id(),
        subject_id.as_deref(),
        request.limit(),
    )
    .await?;
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(events)
}

pub(super) async fn review_commits(
    database: &Database,
    request: &NormalizedReviewCommitsRequest,
) -> Result<ReviewCommitsResult, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let target =
        resolve_entity_path(&transaction, request.workspace_id(), request.target_path()).await?;
    let result = build_review_commits(
        &transaction,
        request.workspace_id(),
        request.target_path().kind(),
        &target.entity_id,
    )
    .await?;
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(result)
}

pub(super) async fn recent_events(
    database: &Database,
    limit: u32,
) -> Result<Vec<EventRecord>, StoreError> {
    let connection = database.connect().map_err(StoreError::Backend)?;
    let sql =
        format!("SELECT {EVENT_COLUMNS} FROM coordination_events ORDER BY sequence DESC LIMIT ?");
    let mut rows = connection
        .query(sql, vec![Value::Integer(i64::from(limit))])
        .await
        .map_err(StoreError::Backend)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        events.push(decode_stored_event(&row)?.event);
    }
    Ok(events)
}

pub(super) async fn workspace_summaries(
    database: &Database,
    limit: u32,
) -> Result<Vec<WorkspaceSummary>, StoreError> {
    let connection = database.connect().map_err(StoreError::Backend)?;
    let mut rows = connection
        .query(
            "SELECT workspace_id, MAX(sequence) AS last_sequence FROM coordination_events GROUP BY workspace_id ORDER BY last_sequence DESC, workspace_id LIMIT ?",
            vec![Value::Integer(i64::from(limit))],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut identities = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        identities.push((
            row.get::<String>(0).map_err(StoreError::Backend)?,
            row.get::<i64>(1).map_err(StoreError::Backend)?,
        ));
    }
    drop(rows);

    let mut workspaces = Vec::with_capacity(identities.len());
    for (workspace_id, as_of_sequence) in identities {
        let mut project_rows = connection
            .query(
                "SELECT code FROM coordination_projects WHERE workspace_id = ? ORDER BY ordinal, code",
                vec![Value::Text(workspace_id.clone())],
            )
            .await
            .map_err(StoreError::Backend)?;
        let mut project_paths = Vec::new();
        while let Some(row) = project_rows.next().await.map_err(StoreError::Backend)? {
            project_paths.push(row.get::<String>(0).map_err(StoreError::Backend)?);
        }
        let project_count = u32::try_from(project_paths.len()).unwrap_or(u32::MAX);
        workspaces.push(WorkspaceSummary {
            workspace_id,
            as_of_sequence,
            project_count,
            project_paths,
        });
    }
    Ok(workspaces)
}

pub(super) async fn workspace_cursor(
    database: &Database,
    workspace_id: &str,
) -> Result<WorkspaceCursor, StoreError> {
    let connection = database.connect().map_err(StoreError::Backend)?;
    let mut rows = connection
        .query(
            "SELECT event_id FROM coordination_events WHERE workspace_id = ? ORDER BY sequence LIMIT 1",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let Some(first_event) = rows.next().await.map_err(StoreError::Backend)? else {
        return Err(StoreError::UnknownWorkspace(workspace_id.to_owned()));
    };
    let workspace_incarnation = first_event.get::<String>(0).map_err(StoreError::Backend)?;
    drop(rows);
    Ok(WorkspaceCursor {
        workspace_id: workspace_id.to_owned(),
        workspace_incarnation,
        as_of_sequence: workspace_sequence_on(&connection, workspace_id).await?,
    })
}

pub(super) async fn build_work_queue(
    database: &Database,
    workspace_id: &str,
    scope: Option<&EntityPath>,
    include_archived: bool,
) -> Result<WorkQueue, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let as_of_sequence = workspace_sequence_on(&transaction, workspace_id).await?;
    let filters = resolve_scope_ids(&transaction, workspace_id, scope).await?;
    let mut assembly =
        WorkQueueAssembly::load(&transaction, workspace_id, filters, include_archived).await?;
    let projects = assembly.assemble_projects(load_projects(&transaction, workspace_id).await?)?;
    transaction.commit().await.map_err(StoreError::Backend)?;

    Ok(finalize_work_queue(WorkQueue {
        workspace_id: workspace_id.to_owned(),
        as_of_sequence,
        projects,
        current: Vec::new(),
        ready: Vec::new(),
        blocked: Vec::new(),
        next: None,
    }))
}

struct WorkQueueAssembly {
    filters: ScopeIds,
    include_archived: bool,
    revisions: HashMap<String, RevisionRow>,
    git_commits: HashMap<String, Vec<GitCommitSnapshot>>,
    dependencies: HashMap<String, Vec<String>>,
    statuses: HashMap<String, TaskStatus>,
    tasks_by_cycle: HashMap<String, Vec<TaskRow>>,
    cycles_by_sequence: HashMap<String, Vec<CycleRow>>,
    sequences_by_initiative: HashMap<String, Vec<SequenceRow>>,
    initiatives_by_project: HashMap<String, Vec<InitiativeRow>>,
    revisions_by_owner: HashMap<String, Vec<SpecRevisionSnapshot>>,
}

impl WorkQueueAssembly {
    async fn load(
        connection: &Connection,
        workspace_id: &str,
        filters: ScopeIds,
        include_archived: bool,
    ) -> Result<Self, StoreError> {
        let revisions = load_revisions(connection, workspace_id).await?;
        let git_commits = load_git_commits(connection, workspace_id).await?;
        let dependencies = load_dependencies(connection, workspace_id).await?;
        let task_rows = load_tasks(connection, workspace_id).await?;
        let statuses = task_rows
            .iter()
            .map(|task| (task.entity_id.clone(), task.status))
            .collect();
        let mut tasks_by_cycle: HashMap<String, Vec<TaskRow>> = HashMap::new();
        for task in task_rows {
            tasks_by_cycle
                .entry(task.cycle_id.clone())
                .or_default()
                .push(task);
        }
        let mut cycles_by_sequence: HashMap<String, Vec<CycleRow>> = HashMap::new();
        for cycle in load_cycles(connection, workspace_id).await? {
            cycles_by_sequence
                .entry(cycle.sequence_id.clone())
                .or_default()
                .push(cycle);
        }
        let mut sequences_by_initiative: HashMap<String, Vec<SequenceRow>> = HashMap::new();
        for sequence in load_sequences(connection, workspace_id).await? {
            sequences_by_initiative
                .entry(sequence.initiative_id.clone())
                .or_default()
                .push(sequence);
        }
        let mut initiatives_by_project: HashMap<String, Vec<InitiativeRow>> = HashMap::new();
        for initiative in load_initiatives(connection, workspace_id).await? {
            initiatives_by_project
                .entry(initiative.project_id.clone())
                .or_default()
                .push(initiative);
        }
        let mut revisions_by_owner: HashMap<String, Vec<SpecRevisionSnapshot>> = HashMap::new();
        for revision in revisions.values() {
            revisions_by_owner
                .entry(revision.snapshot.owner_id.clone())
                .or_default()
                .push(revision.snapshot.clone());
        }
        for values in revisions_by_owner.values_mut() {
            values.sort_by_key(|revision| revision.published_sequence);
        }
        Ok(Self {
            filters,
            include_archived,
            revisions,
            git_commits,
            dependencies,
            statuses,
            tasks_by_cycle,
            cycles_by_sequence,
            sequences_by_initiative,
            initiatives_by_project,
            revisions_by_owner,
        })
    }

    fn assemble_projects(
        &mut self,
        projects: Vec<ProjectRow>,
    ) -> Result<Vec<ProjectSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for project in projects {
            if self
                .filters
                .project
                .as_deref()
                .is_some_and(|filter| filter != project.entity_id)
                || (!self.include_archived && project.archived)
            {
                continue;
            }
            let project_path = project.code.clone();
            let initiatives = self.assemble_initiatives(&project.entity_id, &project_path)?;
            snapshots.push(ProjectSnapshot {
                entity_id: project.entity_id.clone(),
                code: project.code,
                ordinal: project.ordinal,
                title: project.title,
                repository: project.repository,
                path: project_path,
                spec_revisions: self
                    .revisions_by_owner
                    .remove(&project.entity_id)
                    .unwrap_or_default(),
                direct_git_commits: self
                    .git_commits
                    .remove(&project.entity_id)
                    .unwrap_or_default(),
                initiatives,
                archived: project.archived,
                last_sequence: project.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_initiatives(
        &mut self,
        project_id: &str,
        project_path: &str,
    ) -> Result<Vec<InitiativeSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for initiative in self
            .initiatives_by_project
            .remove(project_id)
            .unwrap_or_default()
        {
            if self
                .filters
                .initiative
                .as_deref()
                .is_some_and(|filter| filter != initiative.entity_id)
                || (!self.include_archived && initiative.archived)
            {
                continue;
            }
            let path = format!("{project_path}/{}", initiative.code);
            let sequences = self.assemble_sequences(&initiative.entity_id, &path)?;
            snapshots.push(InitiativeSnapshot {
                entity_id: initiative.entity_id.clone(),
                code: initiative.code,
                ordinal: initiative.ordinal,
                title: initiative.title,
                path,
                spec_revisions: self
                    .revisions_by_owner
                    .remove(&initiative.entity_id)
                    .unwrap_or_default(),
                direct_git_commits: self
                    .git_commits
                    .remove(&initiative.entity_id)
                    .unwrap_or_default(),
                sequences,
                archived: initiative.archived,
                last_sequence: initiative.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_sequences(
        &mut self,
        initiative_id: &str,
        initiative_path: &str,
    ) -> Result<Vec<SequenceSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for sequence in self
            .sequences_by_initiative
            .remove(initiative_id)
            .unwrap_or_default()
        {
            if self
                .filters
                .sequence
                .as_deref()
                .is_some_and(|filter| filter != sequence.entity_id)
                || (!self.include_archived && sequence.archived)
            {
                continue;
            }
            let revision = revision_snapshot(&self.revisions, &sequence.spec_revision_id)?;
            let path = format!("{initiative_path}/{}", sequence.code);
            let cycles = self.assemble_cycles(&sequence.entity_id, &path)?;
            snapshots.push(SequenceSnapshot {
                entity_id: sequence.entity_id.clone(),
                code: sequence.code,
                ordinal: sequence.ordinal,
                title: sequence.title,
                path,
                adopted_spec_revision: revision,
                direct_git_commits: self
                    .git_commits
                    .remove(&sequence.entity_id)
                    .unwrap_or_default(),
                cycles,
                archived: sequence.archived,
                last_sequence: sequence.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_cycles(
        &mut self,
        sequence_id: &str,
        sequence_path: &str,
    ) -> Result<Vec<CycleSnapshot>, StoreError> {
        let mut snapshots = Vec::new();
        for cycle in self
            .cycles_by_sequence
            .remove(sequence_id)
            .unwrap_or_default()
        {
            if self
                .filters
                .cycle
                .as_deref()
                .is_some_and(|filter| filter != cycle.entity_id)
                || (!self.include_archived && cycle.archived)
            {
                continue;
            }
            let revision = revision_snapshot(&self.revisions, &cycle.spec_revision_id)?;
            let path = format!("{sequence_path}/{}", cycle.code);
            let tasks = self.assemble_tasks(&cycle.entity_id, &path)?;
            snapshots.push(CycleSnapshot {
                entity_id: cycle.entity_id.clone(),
                code: cycle.code,
                ordinal: cycle.ordinal,
                title: cycle.title,
                path,
                phase: CyclePhase::Planned,
                holistic_review: cycle.holistic_review,
                closure: cycle.closure,
                spec_revision: revision,
                direct_git_commits: self
                    .git_commits
                    .remove(&cycle.entity_id)
                    .unwrap_or_default(),
                tasks,
                archived: cycle.archived,
                last_sequence: cycle.last_sequence,
            });
        }
        Ok(snapshots)
    }

    fn assemble_tasks(
        &mut self,
        cycle_id: &str,
        cycle_path: &str,
    ) -> Result<Vec<TaskSnapshot>, StoreError> {
        let cycle_tasks = self.tasks_by_cycle.remove(cycle_id).unwrap_or_default();
        let task_paths = cycle_tasks
            .iter()
            .map(|task| {
                (
                    task.entity_id.clone(),
                    format!("{cycle_path}/{}", task.code),
                )
            })
            .collect::<HashMap<_, _>>();
        let mut snapshots = Vec::new();
        for task in cycle_tasks {
            if !self.include_archived && task.archived {
                continue;
            }
            let dependency_ids = self
                .dependencies
                .get(&task.entity_id)
                .cloned()
                .unwrap_or_default();
            let dependency_paths = dependency_ids
                .iter()
                .map(|dependency_id| {
                    task_paths.get(dependency_id).cloned().ok_or_else(|| {
                        StoreError::CorruptProjection(format!(
                            "task '{}' references dependency '{dependency_id}' outside its cycle",
                            task.entity_id
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut dependencies_satisfied = true;
            for dependency_id in &dependency_ids {
                let Some(status) = self.statuses.get(dependency_id) else {
                    return Err(StoreError::CorruptProjection(format!(
                        "task '{}' references missing dependency '{dependency_id}'",
                        task.entity_id
                    )));
                };
                dependencies_satisfied &= *status == TaskStatus::Completed;
            }
            snapshots.push(TaskSnapshot {
                entity_id: task.entity_id.clone(),
                code: task.code.clone(),
                ordinal: task.ordinal,
                title: task.title,
                path: format!("{cycle_path}/{}", task.code),
                status: task.status,
                checked_out_by_workspace_id: task.checked_out_by_workspace_id,
                blocked_reason: task.blocked_reason,
                depends_on: dependency_paths,
                dependencies_satisfied,
                direct_git_commits: self.git_commits.remove(&task.entity_id).unwrap_or_default(),
                archived: task.archived,
                last_sequence: task.last_sequence,
            });
        }
        Ok(snapshots)
    }
}

pub(super) async fn build_coordination_runs(
    database: &Database,
    workspace_filter: Option<&str>,
    owner_project_path: Option<&EntityPath>,
    include_terminal: bool,
) -> Result<CoordinationRunsResult, StoreError> {
    let mut connection = database.connect().map_err(StoreError::Backend)?;
    let transaction = connection
        .transaction()
        .await
        .map_err(StoreError::Backend)?;
    let as_of_sequence = scalar_i64(
        &transaction,
        "SELECT last_sequence FROM coordination_projection_meta WHERE singleton = 1",
        Vec::new(),
    )
    .await?;
    let run_rows = load_coordination_run_rows(
        &transaction,
        workspace_filter,
        owner_project_path,
        include_terminal,
    )
    .await?;
    let mut runs = Vec::with_capacity(run_rows.len());
    for row in run_rows {
        let participants =
            load_coordination_participants(&transaction, &row.run_id, &row.workspace_id).await?;
        let handoffs = load_handoffs(&transaction, &row.run_id, &row.workspace_id).await?;
        runs.push(CoordinationRunSnapshot {
            run_id: row.run_id,
            workspace_id: row.workspace_id,
            owner_project_path: row.owner_project_path,
            code: row.code,
            ordinal: row.ordinal,
            title: row.title,
            kind: row.kind,
            status: row.status,
            note: row.note,
            participants,
            handoffs,
            last_sequence: row.last_sequence,
        });
    }
    transaction.commit().await.map_err(StoreError::Backend)?;
    Ok(CoordinationRunsResult {
        as_of_sequence,
        runs,
    })
}

struct CoordinationRunRow {
    run_id: String,
    workspace_id: String,
    owner_project_path: String,
    code: String,
    ordinal: u32,
    title: String,
    kind: String,
    status: CoordinationRunStatus,
    note: Option<String>,
    last_sequence: i64,
}

async fn load_coordination_run_rows(
    connection: &Connection,
    workspace_filter: Option<&str>,
    owner_project_path: Option<&EntityPath>,
    include_terminal: bool,
) -> Result<Vec<CoordinationRunRow>, StoreError> {
    let owner_project_filter = match (workspace_filter, owner_project_path) {
        (Some(workspace_id), Some(path)) => Some(
            resolve_entity_path(connection, workspace_id, path)
                .await?
                .entity_id,
        ),
        (None, Some(_)) => {
            return Err(StoreError::InvalidFilter(
                "workspace_id is required with owner_project_path".into(),
            ));
        }
        (_, None) => None,
    };
    let mut sql = String::from(
        "SELECT r.run_id, r.workspace_id, p.code, r.code, r.ordinal, r.title, r.kind, r.status, COALESCE(r.note, ''), r.last_sequence FROM coordination_runs r JOIN coordination_projects p ON p.entity_id = r.owner_project_id AND p.workspace_id = r.workspace_id WHERE 1 = 1",
    );
    let mut parameters = Vec::new();
    if let Some(workspace_id) = workspace_filter {
        sql.push_str(" AND r.workspace_id = ?");
        parameters.push(Value::Text(workspace_id.to_owned()));
    }
    if let Some(project_id) = owner_project_filter {
        sql.push_str(" AND r.owner_project_id = ?");
        parameters.push(Value::Text(project_id));
    }
    if !include_terminal {
        sql.push_str(" AND r.status NOT IN ('completed', 'superseded')");
    }
    sql.push_str(
        " ORDER BY r.workspace_id, p.ordinal, p.code, p.entity_id, r.ordinal, r.code, r.run_id",
    );
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let mut run_rows = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let run_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(7).map_err(StoreError::Backend)?;
        let status = CoordinationRunStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "coordination run '{run_id}' has unknown status '{status_text}'"
            ))
        })?;
        let note = row.get::<String>(8).map_err(StoreError::Backend)?;
        run_rows.push(CoordinationRunRow {
            run_id,
            workspace_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            owner_project_path: row.get::<String>(2).map_err(StoreError::Backend)?,
            code: row.get::<String>(3).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 4)?,
            title: row.get::<String>(5).map_err(StoreError::Backend)?,
            kind: row.get::<String>(6).map_err(StoreError::Backend)?,
            status,
            note: (!note.is_empty()).then_some(note),
            last_sequence: row.get::<i64>(9).map_err(StoreError::Backend)?,
        });
    }
    Ok(run_rows)
}

async fn load_coordination_participants(
    connection: &Connection,
    run_id: &str,
    workspace_id: &str,
) -> Result<Vec<CoordinationParticipantSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT p.entity_id, p.workspace_id, p.code, p.title, p.repository, rp.ordinal, rp.role FROM coordination_run_participants rp JOIN coordination_runs r ON r.run_id = rp.run_id JOIN coordination_projects p ON p.entity_id = rp.project_id AND p.workspace_id = r.workspace_id WHERE rp.run_id = ? AND r.workspace_id = ? ORDER BY rp.ordinal, p.code, p.entity_id",
            vec![
                Value::Text(run_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut participants = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        participants.push(CoordinationParticipantSnapshot {
            project_path: row.get::<String>(2).map_err(StoreError::Backend)?,
            workspace_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            title: row.get::<String>(3).map_err(StoreError::Backend)?,
            repository: row.get::<String>(4).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 5)?,
            role: row.get::<String>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(participants)
}

async fn load_handoffs(
    connection: &Connection,
    run_id: &str,
    workspace_id: &str,
) -> Result<Vec<HandoffSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT h.handoff_id, h.workspace_id, h.code, h.ordinal, h.objective, issuer.code, recipient.code, h.status, COALESCE(h.blocked_reason, ''), h.last_sequence FROM coordination_handoffs h JOIN coordination_runs r ON r.run_id = h.run_id AND r.workspace_id = h.workspace_id JOIN coordination_projects issuer ON issuer.entity_id = h.issuer_project_id AND issuer.workspace_id = h.workspace_id JOIN coordination_projects recipient ON recipient.entity_id = h.recipient_project_id AND recipient.workspace_id = h.workspace_id WHERE h.run_id = ? AND h.workspace_id = ? ORDER BY h.ordinal, h.code, h.handoff_id",
            vec![
                Value::Text(run_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut handoff_rows = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let handoff_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(7).map_err(StoreError::Backend)?;
        let status = HandoffStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "handoff '{handoff_id}' has unknown status '{status_text}'"
            ))
        })?;
        let blocked = row.get::<String>(8).map_err(StoreError::Backend)?;
        handoff_rows.push((
            handoff_id,
            row.get::<String>(2).map_err(StoreError::Backend)?,
            decode_ordinal(&row, 3)?,
            row.get::<String>(4).map_err(StoreError::Backend)?,
            row.get::<String>(5).map_err(StoreError::Backend)?,
            row.get::<String>(6).map_err(StoreError::Backend)?,
            status,
            (!blocked.is_empty()).then_some(blocked),
            row.get::<i64>(9).map_err(StoreError::Backend)?,
        ));
    }
    drop(rows);
    let mut handoffs = Vec::with_capacity(handoff_rows.len());
    for (
        handoff_id,
        code,
        ordinal,
        objective,
        issuer_project_path,
        recipient_project_path,
        status,
        blocked_reason,
        last_sequence,
    ) in handoff_rows
    {
        let candidates = load_candidates(connection, &handoff_id, workspace_id).await?;
        handoffs.push(HandoffSnapshot {
            handoff_id,
            run_id: run_id.to_owned(),
            code,
            ordinal,
            objective,
            issuer_project_path,
            recipient_project_path,
            status,
            blocked_reason,
            candidates,
            last_sequence,
        });
    }
    Ok(handoffs)
}

async fn load_candidates(
    connection: &Connection,
    handoff_id: &str,
    workspace_id: &str,
) -> Result<Vec<CandidateSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT c.candidate_id, p.code, c.repository, c.commit_sha, c.report_uri, c.report_digest, c.published_sequence FROM coordination_candidates c JOIN coordination_handoffs h ON h.handoff_id = c.handoff_id AND h.workspace_id = c.workspace_id JOIN coordination_projects p ON p.entity_id = c.project_id AND p.workspace_id = c.workspace_id WHERE c.handoff_id = ? AND c.workspace_id = ? ORDER BY c.published_sequence, c.candidate_id",
            vec![
                Value::Text(handoff_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        candidates.push(CandidateSnapshot {
            candidate_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            project_path: row.get::<String>(1).map_err(StoreError::Backend)?,
            repository: row.get::<String>(2).map_err(StoreError::Backend)?,
            commit_sha: row.get::<String>(3).map_err(StoreError::Backend)?,
            report_uri: row.get::<String>(4).map_err(StoreError::Backend)?,
            report_digest: row.get::<String>(5).map_err(StoreError::Backend)?,
            published_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(candidates)
}

pub(super) async fn build_review_commits(
    connection: &Connection,
    workspace_id: &str,
    entity_kind: EntityKind,
    entity_id: &str,
) -> Result<ReviewCommitsResult, StoreError> {
    let entity = require_entity(connection, entity_kind, entity_id, workspace_id).await?;
    let as_of_sequence = workspace_sequence_on(connection, workspace_id).await?;
    let path = entity_path(connection, workspace_id, entity_kind, &entity).await?;
    let (sql, parameters) = match entity_kind {
        EntityKind::Project => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_initiatives WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_sequences WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND project_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND project_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Initiative => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_sequences WHERE workspace_id = ? AND initiative_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND initiative_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND initiative_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Sequence => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_cycles WHERE workspace_id = ? AND sequence_id = ?) OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND sequence_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Cycle => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND (entity_id = ? OR entity_id IN (SELECT entity_id FROM coordination_tasks WHERE workspace_id = ? AND cycle_id = ?)) ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
        EntityKind::Task => (
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? AND entity_id = ? ORDER BY recorded_sequence, repository, commit_sha",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(entity_id.to_owned()),
            ],
        ),
    };
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let mut commits = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        commits.push(decode_git_commit(&row)?);
    }
    drop(rows);
    populate_git_commit_paths(connection, workspace_id, &mut commits).await?;
    Ok(ReviewCommitsResult {
        workspace_id: workspace_id.to_owned(),
        as_of_sequence,
        entity_kind,
        code: entity.code,
        title: entity.title,
        path,
        recursive_git_commits: commits,
    })
}

pub(super) async fn entity_path(
    connection: &Connection,
    workspace_id: &str,
    entity_kind: EntityKind,
    entity: &EntityState,
) -> Result<String, StoreError> {
    match entity_kind {
        EntityKind::Project => Ok(entity.code.clone()),
        EntityKind::Initiative => {
            let project = require_entity(
                connection,
                EntityKind::Project,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!("{}/{}", project.code, entity.code))
        }
        EntityKind::Sequence => {
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!(
                "{}/{}/{}",
                project.code, initiative.code, entity.code
            ))
        }
        EntityKind::Cycle => {
            let sequence = require_entity(
                connection,
                EntityKind::Sequence,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                &sequence.parent_id,
                workspace_id,
            )
            .await?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!(
                "{}/{}/{}/{}",
                project.code, initiative.code, sequence.code, entity.code
            ))
        }
        EntityKind::Task => {
            let cycle = require_entity(
                connection,
                EntityKind::Cycle,
                &entity.parent_id,
                workspace_id,
            )
            .await?;
            let sequence = require_entity(
                connection,
                EntityKind::Sequence,
                &cycle.parent_id,
                workspace_id,
            )
            .await?;
            let initiative = require_entity(
                connection,
                EntityKind::Initiative,
                &sequence.parent_id,
                workspace_id,
            )
            .await?;
            let project = require_entity(
                connection,
                EntityKind::Project,
                &initiative.parent_id,
                workspace_id,
            )
            .await?;
            Ok(format!(
                "{}/{}/{}/{}/{}",
                project.code, initiative.code, sequence.code, cycle.code, entity.code
            ))
        }
    }
}

pub(super) async fn read_timeline_on(
    connection: &Connection,
    workspace_id: &str,
    subject_id: Option<&str>,
    limit: u32,
) -> Result<Vec<EventRecord>, StoreError> {
    let (sql, parameters) = if let Some(subject_id) = subject_id {
        (
            format!(
                "SELECT {EVENT_COLUMNS} FROM coordination_events WHERE workspace_id = ? AND subject_id = ? ORDER BY sequence DESC LIMIT ?"
            ),
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(subject_id.to_owned()),
                Value::Integer(i64::from(limit)),
            ],
        )
    } else {
        (
            format!(
                "SELECT {EVENT_COLUMNS} FROM coordination_events WHERE workspace_id = ? ORDER BY sequence DESC LIMIT ?"
            ),
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Integer(i64::from(limit)),
            ],
        )
    };
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        events.push(decode_stored_event(&row)?.event);
    }
    events.reverse();
    Ok(events)
}

#[derive(Debug)]
pub(super) struct StoredEvent {
    pub(super) event: EventRecord,
    pub(super) command_json: String,
}

pub(super) fn decode_stored_event(row: &turso::Row) -> Result<StoredEvent, StoreError> {
    let sequence = row.get::<i64>(0).map_err(StoreError::Backend)?;
    let stored_kind = row.get::<String>(8).map_err(StoreError::Backend)?;
    let payload_json = row.get::<String>(9).map_err(StoreError::Backend)?;
    let payload: EventPayload =
        serde_json::from_str(&payload_json).map_err(|error| StoreError::CorruptRecord {
            sequence,
            reason: error.to_string(),
        })?;
    let kind = payload.kind();
    if kind.as_str() != stored_kind {
        return Err(StoreError::CorruptRecord {
            sequence,
            reason: format!(
                "stored kind '{stored_kind}' does not match payload kind '{}'",
                kind.as_str()
            ),
        });
    }
    Ok(StoredEvent {
        event: EventRecord {
            sequence,
            event_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            command_id: row.get::<String>(2).map_err(StoreError::Backend)?,
            observed_at_ms: row.get::<i64>(3).map_err(StoreError::Backend)?,
            workspace_id: row.get::<String>(4).map_err(StoreError::Backend)?,
            actor_workspace_id: row.get::<String>(5).map_err(StoreError::Backend)?,
            subject: row.get::<String>(7).map_err(StoreError::Backend)?,
            subject_id: row.get::<String>(6).map_err(StoreError::Backend)?,
            kind,
            payload,
        },
        command_json: row.get::<String>(10).map_err(StoreError::Backend)?,
    })
}

pub(super) async fn command_event_on(
    connection: &Connection,
    workspace_id: &str,
    command_id: &str,
) -> Result<Option<StoredEvent>, StoreError> {
    let sql = format!(
        "SELECT {EVENT_COLUMNS} FROM coordination_events WHERE workspace_id = ? AND command_id = ? LIMIT 1"
    );
    let mut rows = connection
        .query(
            sql,
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(command_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next()
        .await
        .map_err(StoreError::Backend)?
        .map(|row| decode_stored_event(&row))
        .transpose()
}

pub(super) async fn workspace_sequence_on(
    connection: &Connection,
    workspace_id: &str,
) -> Result<i64, StoreError> {
    scalar_i64(
        connection,
        "SELECT COALESCE(MAX(sequence), 0) FROM coordination_events WHERE workspace_id = ?",
        vec![Value::Text(workspace_id.to_owned())],
    )
    .await
}

pub(super) async fn scalar_i64(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<i64, StoreError> {
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("scalar query returned no row".into()))?;
    row.get::<i64>(0).map_err(StoreError::Backend)
}

pub(super) async fn scalar_text(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<String, StoreError> {
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CorruptProjection("text query returned no row".into()))?;
    row.get::<String>(0).map_err(StoreError::Backend)
}

pub(super) async fn scalar_exists(
    connection: &Connection,
    sql: &str,
    parameters: Vec<Value>,
) -> Result<bool, StoreError> {
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    Ok(rows.next().await.map_err(StoreError::Backend)?.is_some())
}

pub(super) async fn require_git_commit_attribution(
    connection: &Connection,
    workspace_id: &str,
    commit: &GitCommitDefinition,
) -> Result<GitCommitAttributionDefinition, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_kind, entity_id FROM coordination_git_commits WHERE workspace_id = ? AND repository = ? AND commit_sha = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(commit.repository.clone()),
                Value::Text(commit.commit_sha.clone()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Err(StoreError::InvalidTransition(format!(
            "Git commit '{}' has no current attribution in repository '{}' for this workspace",
            commit.commit_sha, commit.repository
        )));
    };
    let entity_kind_text = row.get::<String>(0).map_err(StoreError::Backend)?;
    let entity_kind = EntityKind::parse(&entity_kind_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "Git commit '{}' has unknown entity kind '{entity_kind_text}'",
            commit.commit_sha
        ))
    })?;
    Ok(GitCommitAttributionDefinition {
        entity_kind,
        entity_id: row.get::<String>(1).map_err(StoreError::Backend)?,
        commit: commit.clone(),
    })
}

#[derive(Debug)]
pub(super) struct ProjectIdentity {
    pub(super) repository: String,
    pub(super) archived: bool,
}

pub(super) async fn require_project(
    connection: &Connection,
    project_id: &str,
    workspace_id: &str,
) -> Result<ProjectIdentity, StoreError> {
    let mut rows = connection
        .query(
            "SELECT repository, archived FROM coordination_projects WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            vec![
                Value::Text(project_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Project,
            entity_id: project_id.to_owned(),
        })?;
    Ok(ProjectIdentity {
        repository: row.get::<String>(0).map_err(StoreError::Backend)?,
        archived: row.get::<i64>(1).map_err(StoreError::Backend)? != 0,
    })
}

pub(super) async fn require_project_for_entity(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    workspace_id: &str,
) -> Result<ProjectIdentity, StoreError> {
    let entity = require_entity(connection, kind, entity_id, workspace_id).await?;
    let project_id = match kind {
        EntityKind::Project => entity_id.to_owned(),
        EntityKind::Initiative => entity.parent_id,
        EntityKind::Sequence => {
            scalar_text(
                connection,
                "SELECT project_id FROM coordination_sequences WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
                vec![
                    Value::Text(entity_id.to_owned()),
                    Value::Text(workspace_id.to_owned()),
                ],
            )
            .await?
        }
        EntityKind::Cycle => {
            scalar_text(
                connection,
                "SELECT project_id FROM coordination_cycles WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
                vec![
                    Value::Text(entity_id.to_owned()),
                    Value::Text(workspace_id.to_owned()),
                ],
            )
            .await?
        }
        EntityKind::Task => {
            scalar_text(
                connection,
                "SELECT project_id FROM coordination_tasks WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
                vec![
                    Value::Text(entity_id.to_owned()),
                    Value::Text(workspace_id.to_owned()),
                ],
            )
            .await?
        }
    };
    require_project(connection, &project_id, workspace_id).await
}

#[derive(Debug)]
pub(super) struct RunStateRow {
    pub(super) status: CoordinationRunStatus,
}

pub(super) async fn require_run(
    connection: &Connection,
    run_id: &str,
    workspace_id: &str,
) -> Result<RunStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT status FROM coordination_runs WHERE run_id = ? AND workspace_id = ? LIMIT 1",
            vec![
                Value::Text(run_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::CoordinationRunNotFound(run_id.to_owned()))?;
    let status_text = row.get::<String>(0).map_err(StoreError::Backend)?;
    let status = CoordinationRunStatus::parse(&status_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "coordination run '{run_id}' has unknown status '{status_text}'"
        ))
    })?;
    Ok(RunStateRow { status })
}

#[derive(Debug)]
pub(super) struct HandoffStateRow {
    pub(super) run_id: String,
    pub(super) recipient_project_id: String,
    pub(super) status: HandoffStatus,
    pub(super) blocked_reason: Option<String>,
}

pub(super) async fn require_handoff(
    connection: &Connection,
    handoff_id: &str,
    workspace_id: &str,
) -> Result<HandoffStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT run_id, recipient_project_id, status, COALESCE(blocked_reason, '') FROM coordination_handoffs WHERE handoff_id = ? AND workspace_id = ? LIMIT 1",
            vec![
                Value::Text(handoff_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::HandoffNotFound(handoff_id.to_owned()))?;
    let status_text = row.get::<String>(2).map_err(StoreError::Backend)?;
    let status = HandoffStatus::parse(&status_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "handoff '{handoff_id}' has unknown status '{status_text}'"
        ))
    })?;
    let blocked = row.get::<String>(3).map_err(StoreError::Backend)?;
    Ok(HandoffStateRow {
        run_id: row.get::<String>(0).map_err(StoreError::Backend)?,
        recipient_project_id: row.get::<String>(1).map_err(StoreError::Backend)?,
        status,
        blocked_reason: (!blocked.is_empty()).then_some(blocked),
    })
}

pub(super) async fn ensure_unique_entity(
    connection: &Connection,
    table: &str,
    scope_column: &str,
    scope_id: &str,
    code: &str,
    ordinal: u32,
) -> Result<(), StoreError> {
    let sql = format!(
        "SELECT code, ordinal FROM {table} WHERE {scope_column} = ? AND (code = ? OR ordinal = ?) LIMIT 1"
    );
    let mut rows = connection
        .query(
            sql,
            vec![
                Value::Text(scope_id.to_owned()),
                Value::Text(code.to_owned()),
                Value::Integer(i64::from(ordinal)),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    if let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let existing_code = row.get::<String>(0).map_err(StoreError::Backend)?;
        let existing_ordinal = row.get::<i64>(1).map_err(StoreError::Backend)?;
        if existing_code == code {
            return Err(StoreError::DuplicateCode {
                parent_id: scope_id.to_owned(),
                code: code.to_owned(),
            });
        }
        return Err(StoreError::DuplicateOrdinal {
            parent_id: scope_id.to_owned(),
            ordinal: existing_ordinal,
        });
    }
    Ok(())
}

pub(super) async fn ensure_unique_code_for_update(
    connection: &Connection,
    kind: EntityKind,
    parent_id: &str,
    entity_id: &str,
    code: &str,
) -> Result<(), StoreError> {
    let table = entity_table(kind);
    let scope_column = entity_scope_column(kind);
    let sql = format!(
        "SELECT 1 FROM {table} WHERE {scope_column} = ? AND code = ? AND entity_id <> ? LIMIT 1"
    );
    if scalar_exists(
        connection,
        &sql,
        vec![
            Value::Text(parent_id.to_owned()),
            Value::Text(code.to_owned()),
            Value::Text(entity_id.to_owned()),
        ],
    )
    .await?
    {
        return Err(StoreError::DuplicateCode {
            parent_id: parent_id.to_owned(),
            code: code.to_owned(),
        });
    }
    Ok(())
}

pub(super) fn entity_table(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "coordination_projects",
        EntityKind::Initiative => "coordination_initiatives",
        EntityKind::Sequence => "coordination_sequences",
        EntityKind::Cycle => "coordination_cycles",
        EntityKind::Task => "coordination_tasks",
    }
}

fn entity_scope_column(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Project => "workspace_id",
        EntityKind::Initiative => "project_id",
        EntityKind::Sequence => "initiative_id",
        EntityKind::Cycle => "sequence_id",
        EntityKind::Task => "cycle_id",
    }
}

#[derive(Debug)]
pub(super) struct EntityState {
    pub(super) entity_kind: EntityKind,
    pub(super) entity_id: String,
    pub(super) parent_id: String,
    pub(super) code: String,
    pub(super) ordinal: u32,
    pub(super) title: String,
    pub(super) archived: bool,
}

pub(super) async fn resolve_entity_path(
    connection: &Connection,
    workspace_id: &str,
    path: &EntityPath,
) -> Result<EntityState, StoreError> {
    let kinds = [
        EntityKind::Project,
        EntityKind::Initiative,
        EntityKind::Sequence,
        EntityKind::Cycle,
        EntityKind::Task,
    ];
    let mut scope_id = workspace_id.to_owned();
    let mut entity_id = None;
    for (kind, code) in kinds.into_iter().zip(path.components()) {
        let sql = format!(
            "SELECT entity_id FROM {} WHERE {} = ? AND code = ? LIMIT 1",
            entity_table(kind),
            entity_scope_column(kind)
        );
        let mut rows = connection
            .query(
                sql,
                vec![Value::Text(scope_id), Value::Text(code.to_owned())],
            )
            .await
            .map_err(StoreError::Backend)?;
        let id = rows
            .next()
            .await
            .map_err(StoreError::Backend)?
            .ok_or_else(|| StoreError::EntityPathNotFound {
                entity_kind: path.kind(),
                path: path.as_str().to_owned(),
            })?
            .get::<String>(0)
            .map_err(StoreError::Backend)?;
        entity_id = Some(id.clone());
        scope_id = id;
        if kind == path.kind() {
            break;
        }
    }
    require_entity(
        connection,
        path.kind(),
        entity_id
            .as_deref()
            .expect("validated path contains at least one component"),
        workspace_id,
    )
    .await
}

pub(super) async fn resolve_revision_path(
    connection: &Connection,
    workspace_id: &str,
    path: &RevisionPath,
) -> Result<String, StoreError> {
    let owner = resolve_entity_path(connection, workspace_id, &path.owner()).await?;
    let mut rows = connection
        .query(
            "SELECT spec_revision_id FROM coordination_spec_revisions WHERE workspace_id = ? AND owner_id = ? AND owner_kind = ? AND revision = ? LIMIT 1",
            vec![
                Value::Text(workspace_id.to_owned()),
                Value::Text(owner.entity_id),
                Value::Text(path.owner_kind().as_str().to_owned()),
                Value::Text(path.revision().to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::RevisionPathNotFound(path.as_str().to_owned()))?
        .get::<String>(0)
        .map_err(StoreError::Backend)
}

async fn resolve_subject_path(
    connection: &Connection,
    workspace_id: &str,
    path: &SubjectPath,
) -> Result<String, StoreError> {
    match path {
        SubjectPath::Entity(path) => Ok(resolve_entity_path(connection, workspace_id, path)
            .await?
            .entity_id),
        SubjectPath::Revision(path) => resolve_revision_path(connection, workspace_id, path).await,
    }
}

#[derive(Default)]
pub(super) struct ScopeIds {
    pub(super) project: Option<String>,
    pub(super) initiative: Option<String>,
    pub(super) sequence: Option<String>,
    pub(super) cycle: Option<String>,
}

pub(super) async fn resolve_scope_ids(
    connection: &Connection,
    workspace_id: &str,
    scope: Option<&EntityPath>,
) -> Result<ScopeIds, StoreError> {
    let Some(scope) = scope else {
        return Ok(ScopeIds::default());
    };
    let entity = resolve_entity_path(connection, workspace_id, scope).await?;
    let mut ids = ScopeIds::default();
    match scope.kind() {
        EntityKind::Project => ids.project = Some(entity.entity_id),
        EntityKind::Initiative => ids.initiative = Some(entity.entity_id),
        EntityKind::Sequence => ids.sequence = Some(entity.entity_id),
        EntityKind::Cycle => ids.cycle = Some(entity.entity_id),
        EntityKind::Task => {
            return Err(StoreError::InvalidFilter(
                "task paths cannot be used as hierarchy scopes".into(),
            ));
        }
    }
    Ok(ids)
}

pub(super) async fn require_entity(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    workspace_id: &str,
) -> Result<EntityState, StoreError> {
    let (sql, parent_index) = match kind {
        EntityKind::Project => (
            "SELECT workspace_id, code, ordinal, title, archived FROM coordination_projects WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Initiative => (
            "SELECT project_id, code, ordinal, title, archived FROM coordination_initiatives WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Sequence => (
            "SELECT initiative_id, code, ordinal, title, archived FROM coordination_sequences WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Cycle => (
            "SELECT sequence_id, code, ordinal, title, archived FROM coordination_cycles WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
        EntityKind::Task => (
            "SELECT cycle_id, code, ordinal, title, archived FROM coordination_tasks WHERE entity_id = ? AND workspace_id = ? LIMIT 1",
            0,
        ),
    };
    let mut rows = connection
        .query(
            sql,
            vec![
                Value::Text(entity_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: kind,
            entity_id: entity_id.to_owned(),
        })?;
    Ok(EntityState {
        entity_kind: kind,
        entity_id: entity_id.to_owned(),
        parent_id: row
            .get::<String>(parent_index)
            .map_err(StoreError::Backend)?,
        code: row.get::<String>(1).map_err(StoreError::Backend)?,
        ordinal: decode_ordinal(&row, 2)?,
        title: row.get::<String>(3).map_err(StoreError::Backend)?,
        archived: row.get::<i64>(4).map_err(StoreError::Backend)? != 0,
    })
}

pub(super) fn ensure_active(entity: &EntityState) -> Result<(), StoreError> {
    if entity.archived {
        Err(StoreError::ArchivedEntity {
            entity_kind: entity.entity_kind,
            entity_id: entity.entity_id.clone(),
        })
    } else {
        Ok(())
    }
}

fn parent_entity_kind(kind: EntityKind) -> Option<EntityKind> {
    match kind {
        EntityKind::Project => None,
        EntityKind::Initiative => Some(EntityKind::Project),
        EntityKind::Sequence => Some(EntityKind::Initiative),
        EntityKind::Cycle => Some(EntityKind::Sequence),
        EntityKind::Task => Some(EntityKind::Cycle),
    }
}

pub(super) async fn ensure_active_ancestors(
    connection: &Connection,
    entity: &EntityState,
    workspace_id: &str,
) -> Result<(), StoreError> {
    let mut ancestor_kind = parent_entity_kind(entity.entity_kind);
    let mut ancestor_id = entity.parent_id.clone();
    while let Some(kind) = ancestor_kind {
        let ancestor = require_entity(connection, kind, &ancestor_id, workspace_id).await?;
        ensure_active(&ancestor)?;
        ancestor_kind = parent_entity_kind(kind);
        ancestor_id = ancestor.parent_id;
    }
    Ok(())
}

pub(super) async fn require_active_entity_hierarchy(
    connection: &Connection,
    kind: EntityKind,
    entity_id: &str,
    workspace_id: &str,
) -> Result<EntityState, StoreError> {
    let entity = require_entity(connection, kind, entity_id, workspace_id).await?;
    ensure_active(&entity)?;
    ensure_active_ancestors(connection, &entity, workspace_id).await?;
    Ok(entity)
}

#[derive(Debug)]
pub(super) struct ArchivedEntity {
    entity_kind: EntityKind,
    entity_id: String,
}

impl ArchivedEntity {
    pub(super) fn into_error(self) -> StoreError {
        StoreError::ArchivedEntity {
            entity_kind: self.entity_kind,
            entity_id: self.entity_id,
        }
    }
}

pub(super) async fn require_sequence_spec_revision(
    connection: &Connection,
    spec_revision_id: &str,
    project_id: &str,
    initiative_id: &str,
    workspace_id: &str,
) -> Result<(), StoreError> {
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_spec_revisions WHERE spec_revision_id = ? AND project_id = ? AND workspace_id = ? AND ((owner_kind = 'initiative' AND owner_id = ?) OR (owner_kind = 'project' AND owner_id = ?)) LIMIT 1",
        vec![
            Value::Text(spec_revision_id.to_owned()),
            Value::Text(project_id.to_owned()),
            Value::Text(workspace_id.to_owned()),
            Value::Text(initiative_id.to_owned()),
            Value::Text(project_id.to_owned()),
        ],
    )
    .await?
    {
        Ok(())
    } else {
        Err(StoreError::SpecRevisionNotFound {
            spec_revision_id: spec_revision_id.to_owned(),
            owner_id: initiative_id.to_owned(),
        })
    }
}

#[derive(Debug)]
pub(super) struct SequenceContext {
    pub(super) project_id: String,
    pub(super) initiative_id: String,
    pub(super) spec_revision_id: String,
    pub(super) archived_entity: Option<ArchivedEntity>,
}

pub(super) async fn require_sequence_context(
    connection: &Connection,
    sequence_id: &str,
    workspace_id: &str,
) -> Result<SequenceContext, StoreError> {
    let mut rows = connection
        .query(
            "SELECT s.project_id, s.initiative_id, s.spec_revision_id, s.archived, i.archived, p.archived FROM coordination_sequences s JOIN coordination_initiatives i ON i.entity_id = s.initiative_id AND i.workspace_id = s.workspace_id JOIN coordination_projects p ON p.entity_id = s.project_id AND p.workspace_id = s.workspace_id WHERE s.entity_id = ? AND s.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(sequence_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Sequence,
            entity_id: sequence_id.to_owned(),
        })?;
    let project_id = row.get::<String>(0).map_err(StoreError::Backend)?;
    let initiative_id = row.get::<String>(1).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(3).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: sequence_id.to_owned(),
        })
    } else if row.get::<i64>(4).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: initiative_id.clone(),
        })
    } else if row.get::<i64>(5).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: project_id.clone(),
        })
    } else {
        None
    };
    Ok(SequenceContext {
        project_id,
        initiative_id,
        spec_revision_id: row.get::<String>(2).map_err(StoreError::Backend)?,
        archived_entity,
    })
}

#[derive(Debug)]
pub(super) struct CycleContext {
    pub(super) project_id: String,
    pub(super) initiative_id: String,
    pub(super) sequence_id: String,
    pub(super) spec_revision_id: String,
    pub(super) closed: bool,
    pub(super) archived_entity: Option<ArchivedEntity>,
}

pub(super) async fn require_cycle_context(
    connection: &Connection,
    cycle_id: &str,
    workspace_id: &str,
) -> Result<CycleContext, StoreError> {
    let mut rows = connection
        .query(
            "SELECT c.project_id, c.initiative_id, c.sequence_id, c.spec_revision_id, c.closed, c.archived, s.archived, i.archived, p.archived FROM coordination_cycles c JOIN coordination_sequences s ON s.entity_id = c.sequence_id AND s.workspace_id = c.workspace_id JOIN coordination_initiatives i ON i.entity_id = c.initiative_id AND i.workspace_id = c.workspace_id JOIN coordination_projects p ON p.entity_id = c.project_id AND p.workspace_id = c.workspace_id WHERE c.entity_id = ? AND c.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(cycle_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Cycle,
            entity_id: cycle_id.to_owned(),
        })?;
    let project_id = row.get::<String>(0).map_err(StoreError::Backend)?;
    let initiative_id = row.get::<String>(1).map_err(StoreError::Backend)?;
    let sequence_id = row.get::<String>(2).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(5).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Cycle,
            entity_id: cycle_id.to_owned(),
        })
    } else if row.get::<i64>(6).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: sequence_id.clone(),
        })
    } else if row.get::<i64>(7).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: initiative_id.clone(),
        })
    } else if row.get::<i64>(8).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: project_id.clone(),
        })
    } else {
        None
    };
    Ok(CycleContext {
        project_id,
        initiative_id,
        sequence_id,
        spec_revision_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        closed: row.get::<i64>(4).map_err(StoreError::Backend)? != 0,
        archived_entity,
    })
}

pub(super) async fn cycle_is_complete(
    connection: &Connection,
    cycle_id: &str,
) -> Result<bool, StoreError> {
    let total = scalar_i64(
        connection,
        "SELECT COUNT(*) FROM coordination_tasks WHERE cycle_id = ? AND archived = 0",
        vec![Value::Text(cycle_id.to_owned())],
    )
    .await?;
    if total == 0 {
        return Ok(false);
    }
    let completed = scalar_i64(
        connection,
        "SELECT COUNT(*) FROM coordination_tasks WHERE cycle_id = ? AND archived = 0 AND status = 'completed'",
        vec![Value::Text(cycle_id.to_owned())],
    )
    .await?;
    Ok(total == completed)
}

pub(super) async fn cycle_all_tasks_completed(
    connection: &Connection,
    cycle_id: &str,
) -> Result<bool, StoreError> {
    let total = scalar_i64(
        connection,
        "SELECT COUNT(*) FROM coordination_tasks WHERE cycle_id = ?",
        vec![Value::Text(cycle_id.to_owned())],
    )
    .await?;
    if total == 0 {
        return Ok(false);
    }
    let incomplete = scalar_i64(
        connection,
        "SELECT COUNT(*) FROM coordination_tasks WHERE cycle_id = ? AND status <> 'completed'",
        vec![Value::Text(cycle_id.to_owned())],
    )
    .await?;
    Ok(incomplete == 0)
}

pub(super) async fn current_review_invalidation(
    connection: &Connection,
    cycle_id: &str,
) -> Result<Vec<CycleReviewInvalidationDefinition>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT recorded_sequence FROM coordination_cycle_reviews
             WHERE cycle_id = ? AND valid = 1 LIMIT 1",
            vec![Value::Text(cycle_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Ok(Vec::new());
    };
    Ok(vec![CycleReviewInvalidationDefinition {
        cycle_id: cycle_id.to_owned(),
        review_sequence: row.get::<i64>(0).map_err(StoreError::Backend)?,
    }])
}

pub(super) async fn current_review_invalidations_for_cycles(
    connection: &Connection,
    workspace_id: &str,
    cycle_ids: &HashSet<String>,
) -> Result<Vec<CycleReviewInvalidationDefinition>, StoreError> {
    if cycle_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = connection
        .query(
            "SELECT c.entity_id, r.recorded_sequence
             FROM coordination_cycles c
             JOIN coordination_sequences s ON s.entity_id = c.sequence_id
             JOIN coordination_initiatives i ON i.entity_id = c.initiative_id
             JOIN coordination_projects p ON p.entity_id = c.project_id
             JOIN coordination_cycle_reviews r ON r.cycle_id = c.entity_id
             WHERE c.workspace_id = ? AND c.closed = 0 AND r.valid = 1
             ORDER BY p.ordinal, p.code, p.entity_id,
                      i.ordinal, i.code, i.entity_id,
                      s.ordinal, s.code, s.entity_id,
                      c.ordinal, c.code, c.entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut invalidations = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let cycle_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        if cycle_ids.contains(&cycle_id) {
            invalidations.push(CycleReviewInvalidationDefinition {
                cycle_id,
                review_sequence: row.get::<i64>(1).map_err(StoreError::Backend)?,
            });
        }
    }
    Ok(invalidations)
}

pub(super) async fn current_cycle_review(
    connection: &Connection,
    cycle_id: &str,
) -> Result<Option<CycleReviewSnapshot>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT verdict, reviewed_commit_sha, artifact_uri, artifact_digest,
                    recorded_sequence, valid, invalidated_sequence
             FROM coordination_cycle_reviews WHERE cycle_id = ? LIMIT 1",
            vec![Value::Text(cycle_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    rows.next()
        .await
        .map_err(StoreError::Backend)?
        .map_or(Ok(None), |row| decode_cycle_review(&row, 0).map(Some))
}

pub(super) async fn require_task_dependency(
    connection: &Connection,
    task_id: &str,
    cycle_id: &str,
    workspace_id: &str,
    dependent_path: &EntityPath,
    dependency_path: &EntityPath,
) -> Result<(), StoreError> {
    if scalar_exists(
        connection,
        "SELECT 1 FROM coordination_tasks WHERE entity_id = ? AND cycle_id = ? AND workspace_id = ? LIMIT 1",
        vec![
            Value::Text(task_id.to_owned()),
            Value::Text(cycle_id.to_owned()),
            Value::Text(workspace_id.to_owned()),
        ],
    )
    .await?
    {
        Ok(())
    } else {
        Err(StoreError::invalid_hierarchy_dependency(
            dependent_path,
            Some(dependency_path),
            "requires every dependency to belong to the same cycle",
        ))
    }
}

#[derive(Debug)]
pub(super) struct TaskStateRow {
    pub(super) status: TaskStatus,
    pub(super) checked_out_by_workspace_id: Option<String>,
    pub(super) cycle_id: String,
    pub(super) cycle_closed: bool,
    pub(super) archived_entity: Option<ArchivedEntity>,
}

pub(super) async fn require_task_state(
    connection: &Connection,
    task_id: &str,
    workspace_id: &str,
) -> Result<TaskStateRow, StoreError> {
    let mut rows = connection
        .query(
            "SELECT t.status, COALESCE(t.checked_out_by_workspace_id, ''), t.archived, t.cycle_id, c.closed, c.archived, t.sequence_id, s.archived, t.initiative_id, i.archived, t.project_id, p.archived FROM coordination_tasks t JOIN coordination_cycles c ON c.entity_id = t.cycle_id AND c.workspace_id = t.workspace_id JOIN coordination_sequences s ON s.entity_id = t.sequence_id AND s.workspace_id = t.workspace_id JOIN coordination_initiatives i ON i.entity_id = t.initiative_id AND i.workspace_id = t.workspace_id JOIN coordination_projects p ON p.entity_id = t.project_id AND p.workspace_id = t.workspace_id WHERE t.entity_id = ? AND t.workspace_id = ? LIMIT 1",
            vec![
                Value::Text(task_id.to_owned()),
                Value::Text(workspace_id.to_owned()),
            ],
        )
        .await
        .map_err(StoreError::Backend)?;
    let row = rows
        .next()
        .await
        .map_err(StoreError::Backend)?
        .ok_or_else(|| StoreError::NotFound {
            entity_kind: EntityKind::Task,
            entity_id: task_id.to_owned(),
        })?;
    let status_text = row.get::<String>(0).map_err(StoreError::Backend)?;
    let status = TaskStatus::parse(&status_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!("task '{task_id}' has status '{status_text}'"))
    })?;
    let checked_out_by_workspace_id = row.get::<String>(1).map_err(StoreError::Backend)?;
    let archived_entity = if row.get::<i64>(2).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Task,
            entity_id: task_id.to_owned(),
        })
    } else if row.get::<i64>(5).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Cycle,
            entity_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(7).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Sequence,
            entity_id: row.get::<String>(6).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(9).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Initiative,
            entity_id: row.get::<String>(8).map_err(StoreError::Backend)?,
        })
    } else if row.get::<i64>(11).map_err(StoreError::Backend)? != 0 {
        Some(ArchivedEntity {
            entity_kind: EntityKind::Project,
            entity_id: row.get::<String>(10).map_err(StoreError::Backend)?,
        })
    } else {
        None
    };
    Ok(TaskStateRow {
        status,
        checked_out_by_workspace_id: (!checked_out_by_workspace_id.is_empty())
            .then_some(checked_out_by_workspace_id),
        cycle_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        cycle_closed: row.get::<i64>(4).map_err(StoreError::Backend)? != 0,
        archived_entity,
    })
}

pub(super) fn require_checked_out(
    task: &TaskStateRow,
    task_path: &EntityPath,
) -> Result<(), StoreError> {
    if task.status != TaskStatus::CheckedOut {
        return Err(StoreError::invalid_hierarchy_transition(
            task_path,
            "must be checked out before it can be completed or blocked",
        ));
    }
    Ok(())
}

pub(super) async fn validate_checkout_filters(
    connection: &Connection,
    workspace_id: &str,
    scope: Option<&EntityPath>,
    project_id: Option<&str>,
    initiative_id: Option<&str>,
    sequence_id: Option<&str>,
    cycle_id: Option<&str>,
) -> Result<(), StoreError> {
    let scope = (project_id.is_some()
        || initiative_id.is_some()
        || sequence_id.is_some()
        || cycle_id.is_some())
    .then(|| scope.expect("resolved checkout filters require a canonical scope"));
    if let Some(project_id) = project_id {
        let project =
            require_entity(connection, EntityKind::Project, project_id, workspace_id).await?;
        ensure_active(&project)
            .map_err(|error| error.with_hierarchy_path(scope.expect("project scope")))?;
    }
    if let Some(initiative_id) = initiative_id {
        let initiative = require_active_entity_hierarchy(
            connection,
            EntityKind::Initiative,
            initiative_id,
            workspace_id,
        )
        .await
        .map_err(|error| error.with_hierarchy_path(scope.expect("initiative scope")))?;
        if project_id.is_some_and(|id| id != initiative.parent_id) {
            return Err(StoreError::CorruptProjection(
                "resolved initiative scope does not belong to its project path".into(),
            ));
        }
    }
    if let Some(sequence_id) = sequence_id {
        let sequence = require_sequence_context(connection, sequence_id, workspace_id).await?;
        if let Some(archived) = sequence.archived_entity {
            return Err(archived
                .into_error()
                .with_hierarchy_path(scope.expect("sequence scope")));
        }
        if project_id.is_some_and(|id| id != sequence.project_id)
            || initiative_id.is_some_and(|id| id != sequence.initiative_id)
        {
            return Err(StoreError::CorruptProjection(
                "resolved sequence scope does not belong to its canonical path".into(),
            ));
        }
    }
    if let Some(cycle_id) = cycle_id {
        let cycle = require_cycle_context(connection, cycle_id, workspace_id).await?;
        if let Some(archived) = cycle.archived_entity {
            return Err(archived
                .into_error()
                .with_hierarchy_path(scope.expect("cycle scope")));
        }
        if project_id.is_some_and(|id| id != cycle.project_id)
            || initiative_id.is_some_and(|id| id != cycle.initiative_id)
            || sequence_id.is_some_and(|id| id != cycle.sequence_id)
        {
            return Err(StoreError::CorruptProjection(
                "resolved cycle scope does not belong to its canonical path".into(),
            ));
        }
    }
    Ok(())
}

#[derive(Debug)]
pub(super) struct ReadyTask {
    pub(super) task_id: String,
}

pub(super) async fn select_ready_task(
    connection: &Connection,
    workspace_id: &str,
    project_id: Option<&str>,
    initiative_id: Option<&str>,
    sequence_id: Option<&str>,
    cycle_id: Option<&str>,
) -> Result<Option<ReadyTask>, StoreError> {
    let mut sql = String::from(
        "SELECT t.entity_id
         FROM coordination_tasks t
         JOIN coordination_cycles c ON c.entity_id = t.cycle_id AND c.workspace_id = t.workspace_id
         JOIN coordination_sequences s ON s.entity_id = t.sequence_id AND s.workspace_id = t.workspace_id
         JOIN coordination_initiatives i ON i.entity_id = t.initiative_id AND i.workspace_id = t.workspace_id
         JOIN coordination_projects p ON p.entity_id = t.project_id AND p.workspace_id = t.workspace_id
         WHERE t.workspace_id = ?
           AND t.archived = 0 AND c.archived = 0 AND c.closed = 0
           AND s.archived = 0 AND i.archived = 0 AND p.archived = 0
           AND t.status = 'pending'
           AND NOT EXISTS (
               SELECT 1 FROM coordination_task_dependencies d
               JOIN coordination_tasks dependency ON dependency.entity_id = d.depends_on_task_id
               WHERE d.task_id = t.entity_id AND dependency.status <> 'completed'
           )",
    );
    let mut parameters = vec![Value::Text(workspace_id.to_owned())];
    if let Some(id) = project_id {
        sql.push_str(" AND p.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    if let Some(id) = initiative_id {
        sql.push_str(" AND i.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    if let Some(id) = sequence_id {
        sql.push_str(" AND s.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    if let Some(id) = cycle_id {
        sql.push_str(" AND c.entity_id = ?");
        parameters.push(Value::Text(id.to_owned()));
    }
    sql.push_str(
        " ORDER BY p.ordinal, p.code, p.entity_id, i.ordinal, i.code, i.entity_id, s.ordinal, s.code, s.entity_id, c.ordinal, c.code, c.entity_id, t.ordinal, t.code, t.entity_id LIMIT 1",
    );
    let mut rows = connection
        .query(sql, parameters)
        .await
        .map_err(StoreError::Backend)?;
    let Some(row) = rows.next().await.map_err(StoreError::Backend)? else {
        return Ok(None);
    };
    Ok(Some(ReadyTask {
        task_id: row.get::<String>(0).map_err(StoreError::Backend)?,
    }))
}

#[derive(Debug, Clone)]
struct RevisionRow {
    snapshot: SpecRevisionSnapshot,
}

async fn load_git_commits(
    connection: &Connection,
    workspace_id: &str,
) -> Result<HashMap<String, Vec<GitCommitSnapshot>>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT repository, commit_sha, entity_kind, entity_id, recorded_by_workspace_id, recorded_sequence FROM coordination_git_commits WHERE workspace_id = ? ORDER BY recorded_sequence, repository, commit_sha",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut commits: HashMap<String, Vec<GitCommitSnapshot>> = HashMap::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let commit = decode_git_commit(&row)?;
        commits
            .entry(commit.attributed_entity_id.clone())
            .or_default()
            .push(commit);
    }
    drop(rows);
    for values in commits.values_mut() {
        populate_git_commit_paths(connection, workspace_id, values).await?;
    }
    Ok(commits)
}

async fn populate_git_commit_paths(
    connection: &Connection,
    workspace_id: &str,
    commits: &mut [GitCommitSnapshot],
) -> Result<(), StoreError> {
    let mut paths = HashMap::new();
    for commit in commits {
        let key = commit.attributed_entity_id.clone();
        if let Some(path) = paths.get(&key) {
            commit.attributed_entity_path.clone_from(path);
            continue;
        }
        let entity = require_entity(
            connection,
            commit.attributed_entity_kind,
            &key,
            workspace_id,
        )
        .await?;
        let path = entity_path(
            connection,
            workspace_id,
            commit.attributed_entity_kind,
            &entity,
        )
        .await?;
        commit.attributed_entity_path.clone_from(&path);
        paths.insert(key, path);
    }
    Ok(())
}

fn decode_git_commit(row: &turso::Row) -> Result<GitCommitSnapshot, StoreError> {
    let entity_kind_text = row.get::<String>(2).map_err(StoreError::Backend)?;
    let attributed_entity_kind = EntityKind::parse(&entity_kind_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!(
            "Git commit has unknown entity kind '{entity_kind_text}'"
        ))
    })?;
    Ok(GitCommitSnapshot {
        repository: row.get::<String>(0).map_err(StoreError::Backend)?,
        commit_sha: row.get::<String>(1).map_err(StoreError::Backend)?,
        attributed_entity_kind,
        attributed_entity_path: String::new(),
        attributed_entity_id: row.get::<String>(3).map_err(StoreError::Backend)?,
        recorded_by_workspace_id: row.get::<String>(4).map_err(StoreError::Backend)?,
        recorded_sequence: row.get::<i64>(5).map_err(StoreError::Backend)?,
    })
}

async fn load_revisions(
    connection: &Connection,
    workspace_id: &str,
) -> Result<HashMap<String, RevisionRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT spec_revision_id, owner_kind, owner_id, revision, artifact_uri, artifact_digest, published_sequence FROM coordination_spec_revisions WHERE workspace_id = ? ORDER BY published_sequence",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut raw_revisions = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let spec_revision_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let owner_kind_text = row.get::<String>(1).map_err(StoreError::Backend)?;
        let owner_kind = RevisionOwnerKind::parse(&owner_kind_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "specification revision '{spec_revision_id}' has unknown owner kind '{owner_kind_text}'"
            ))
        })?;
        raw_revisions.push((
            spec_revision_id,
            owner_kind,
            row.get::<String>(2).map_err(StoreError::Backend)?,
            row.get::<String>(3).map_err(StoreError::Backend)?,
            row.get::<String>(4).map_err(StoreError::Backend)?,
            row.get::<String>(5).map_err(StoreError::Backend)?,
            row.get::<i64>(6).map_err(StoreError::Backend)?,
        ));
    }
    drop(rows);
    let mut revisions = HashMap::new();
    for (
        spec_revision_id,
        owner_kind,
        owner_id,
        revision,
        artifact_uri,
        artifact_digest,
        published_sequence,
    ) in raw_revisions
    {
        let entity_kind = match owner_kind {
            RevisionOwnerKind::Project => EntityKind::Project,
            RevisionOwnerKind::Initiative => EntityKind::Initiative,
        };
        let owner = require_entity(connection, entity_kind, &owner_id, workspace_id).await?;
        let owner_path = entity_path(connection, workspace_id, entity_kind, &owner).await?;
        revisions.insert(
            spec_revision_id.clone(),
            RevisionRow {
                snapshot: SpecRevisionSnapshot {
                    path: format!("{owner_path}/{revision}"),
                    owner_kind,
                    owner_path,
                    revision,
                    artifact_uri,
                    artifact_digest,
                    published_sequence,
                    spec_revision_id,
                    owner_id,
                },
            },
        );
    }
    Ok(revisions)
}

fn revision_snapshot(
    revisions: &HashMap<String, RevisionRow>,
    revision_id: &str,
) -> Result<SpecRevisionSnapshot, StoreError> {
    revisions
        .get(revision_id)
        .map(|revision| revision.snapshot.clone())
        .ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "projection references missing specification revision '{revision_id}'"
            ))
        })
}

async fn load_dependencies(
    connection: &Connection,
    workspace_id: &str,
) -> Result<HashMap<String, Vec<String>>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT d.task_id, d.depends_on_task_id FROM coordination_task_dependencies d JOIN coordination_tasks t ON t.entity_id = d.task_id WHERE t.workspace_id = ? ORDER BY d.task_id, d.depends_on_task_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut dependencies: HashMap<String, Vec<String>> = HashMap::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        dependencies
            .entry(row.get::<String>(0).map_err(StoreError::Backend)?)
            .or_default()
            .push(row.get::<String>(1).map_err(StoreError::Backend)?);
    }
    Ok(dependencies)
}

#[derive(Debug)]
struct ProjectRow {
    entity_id: String,
    code: String,
    ordinal: u32,
    title: String,
    repository: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_projects(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<ProjectRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, code, ordinal, title, repository, archived, last_sequence FROM coordination_projects WHERE workspace_id = ? ORDER BY ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(ProjectRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            code: row.get::<String>(1).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 2)?,
            title: row.get::<String>(3).map_err(StoreError::Backend)?,
            repository: row.get::<String>(4).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(5).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct InitiativeRow {
    entity_id: String,
    project_id: String,
    code: String,
    ordinal: u32,
    title: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_initiatives(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<InitiativeRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, project_id, code, ordinal, title, archived, last_sequence FROM coordination_initiatives WHERE workspace_id = ? ORDER BY project_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(InitiativeRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            project_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 3)?,
            title: row.get::<String>(4).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(5).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(6).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct SequenceRow {
    entity_id: String,
    initiative_id: String,
    spec_revision_id: String,
    code: String,
    ordinal: u32,
    title: String,
    archived: bool,
    last_sequence: i64,
}

async fn load_sequences(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<SequenceRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, initiative_id, spec_revision_id, code, ordinal, title, archived, last_sequence FROM coordination_sequences WHERE workspace_id = ? ORDER BY initiative_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        result.push(SequenceRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            initiative_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            spec_revision_id: row.get::<String>(2).map_err(StoreError::Backend)?,
            code: row.get::<String>(3).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 4)?,
            title: row.get::<String>(5).map_err(StoreError::Backend)?,
            archived: row.get::<i64>(6).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(7).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

#[derive(Debug)]
struct CycleRow {
    entity_id: String,
    sequence_id: String,
    spec_revision_id: String,
    code: String,
    ordinal: u32,
    title: String,
    holistic_review: Option<CycleReviewSnapshot>,
    closure: Option<CycleClosureSnapshot>,
    archived: bool,
    last_sequence: i64,
}

async fn load_cycles(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<CycleRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT c.entity_id, c.sequence_id, c.spec_revision_id, c.code, c.ordinal, c.title,
                    c.archived, c.closed, c.close_sequence, c.close_review_sequence,
                    c.published_commit_sha,
                    c.publication_attestation_uri, c.publication_attestation_digest,
                    c.last_sequence, r.verdict, r.reviewed_commit_sha, r.artifact_uri,
                    r.artifact_digest, r.recorded_sequence, r.valid, r.invalidated_sequence
             FROM coordination_cycles c
             LEFT JOIN coordination_cycle_reviews r ON r.cycle_id = c.entity_id
             WHERE c.workspace_id = ?
             ORDER BY c.sequence_id, c.ordinal, c.code, c.entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let closed = row.get::<i64>(7).map_err(StoreError::Backend)? != 0;
        let holistic_review = if row
            .get::<Option<String>>(14)
            .map_err(StoreError::Backend)?
            .is_none()
        {
            None
        } else {
            Some(decode_cycle_review(&row, 14)?)
        };
        let closure = if closed {
            Some(CycleClosureSnapshot {
                closed_sequence: row.get::<i64>(8).map_err(StoreError::Backend)?,
                review_sequence: row.get::<i64>(9).map_err(StoreError::Backend)?,
                published_commit_sha: row.get::<String>(10).map_err(StoreError::Backend)?,
                publication_attestation_uri: row.get::<String>(11).map_err(StoreError::Backend)?,
                publication_attestation_digest: row
                    .get::<String>(12)
                    .map_err(StoreError::Backend)?,
            })
        } else {
            None
        };
        result.push(CycleRow {
            entity_id: row.get::<String>(0).map_err(StoreError::Backend)?,
            sequence_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            spec_revision_id: row.get::<String>(2).map_err(StoreError::Backend)?,
            code: row.get::<String>(3).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 4)?,
            title: row.get::<String>(5).map_err(StoreError::Backend)?,
            holistic_review,
            closure,
            archived: row.get::<i64>(6).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(13).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

fn decode_cycle_review(row: &turso::Row, start: usize) -> Result<CycleReviewSnapshot, StoreError> {
    let verdict_text = row.get::<String>(start).map_err(StoreError::Backend)?;
    let verdict = HolisticReviewVerdict::parse(&verdict_text).ok_or_else(|| {
        StoreError::CorruptProjection(format!("cycle review has verdict '{verdict_text}'"))
    })?;
    let invalidated_sequence = row
        .get::<Option<i64>>(start + 6)
        .map_err(StoreError::Backend)?;
    Ok(CycleReviewSnapshot {
        verdict,
        reviewed_commit_sha: row.get::<String>(start + 1).map_err(StoreError::Backend)?,
        artifact_uri: row.get::<String>(start + 2).map_err(StoreError::Backend)?,
        artifact_digest: row.get::<String>(start + 3).map_err(StoreError::Backend)?,
        recorded_sequence: row.get::<i64>(start + 4).map_err(StoreError::Backend)?,
        valid: row.get::<i64>(start + 5).map_err(StoreError::Backend)? != 0,
        invalidated_sequence,
    })
}

#[derive(Debug)]
struct TaskRow {
    entity_id: String,
    cycle_id: String,
    code: String,
    ordinal: u32,
    title: String,
    status: TaskStatus,
    checked_out_by_workspace_id: Option<String>,
    blocked_reason: Option<String>,
    archived: bool,
    last_sequence: i64,
}

async fn load_tasks(
    connection: &Connection,
    workspace_id: &str,
) -> Result<Vec<TaskRow>, StoreError> {
    let mut rows = connection
        .query(
            "SELECT entity_id, cycle_id, code, ordinal, title, status, COALESCE(checked_out_by_workspace_id, ''), COALESCE(blocked_reason, ''), archived, last_sequence FROM coordination_tasks WHERE workspace_id = ? ORDER BY cycle_id, ordinal, code, entity_id",
            vec![Value::Text(workspace_id.to_owned())],
        )
        .await
        .map_err(StoreError::Backend)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.map_err(StoreError::Backend)? {
        let entity_id = row.get::<String>(0).map_err(StoreError::Backend)?;
        let status_text = row.get::<String>(5).map_err(StoreError::Backend)?;
        let status = TaskStatus::parse(&status_text).ok_or_else(|| {
            StoreError::CorruptProjection(format!(
                "task '{entity_id}' has unknown status '{status_text}'"
            ))
        })?;
        let checked_out_by_workspace_id = row.get::<String>(6).map_err(StoreError::Backend)?;
        let blocked = row.get::<String>(7).map_err(StoreError::Backend)?;
        result.push(TaskRow {
            entity_id,
            cycle_id: row.get::<String>(1).map_err(StoreError::Backend)?,
            code: row.get::<String>(2).map_err(StoreError::Backend)?,
            ordinal: decode_ordinal(&row, 3)?,
            title: row.get::<String>(4).map_err(StoreError::Backend)?,
            status,
            checked_out_by_workspace_id: (!checked_out_by_workspace_id.is_empty())
                .then_some(checked_out_by_workspace_id),
            blocked_reason: (!blocked.is_empty()).then_some(blocked),
            archived: row.get::<i64>(8).map_err(StoreError::Backend)? != 0,
            last_sequence: row.get::<i64>(9).map_err(StoreError::Backend)?,
        });
    }
    Ok(result)
}

fn decode_ordinal(row: &turso::Row, index: usize) -> Result<u32, StoreError> {
    let value = row.get::<i64>(index).map_err(StoreError::Backend)?;
    u32::try_from(value).map_err(|_| {
        StoreError::CorruptProjection(format!("ordinal {value} cannot be represented as u32"))
    })
}
