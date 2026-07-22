use crate::model::{CyclePhase, TaskSnapshot, TaskStatus, WorkItemSnapshot, WorkQueue};

/// Finish the read model after backend rows have been assembled in hierarchy order.
pub(crate) fn finalize_work_queue(mut queue: WorkQueue, _now_ms: i64) -> WorkQueue {
    let mut current = Vec::new();
    let mut ready = Vec::new();
    let mut blocked = Vec::new();

    for project in &mut queue.projects {
        for initiative in &mut project.initiatives {
            for sequence in &mut initiative.sequences {
                for cycle in &mut sequence.cycles {
                    let inherited_archive = project.archived
                        || initiative.archived
                        || sequence.archived
                        || cycle.archived;
                    cycle.phase = derive_cycle_phase(&cycle.tasks, inherited_archive);

                    for task in &cycle.tasks {
                        if inherited_archive
                            || task.archived
                            || task.status == TaskStatus::Completed
                        {
                            continue;
                        }

                        let item = WorkItemSnapshot {
                            task_id: task.entity_id.clone(),
                            path: task.path.clone(),
                            title: task.title.clone(),
                            status: task.status,
                            project_id: project.entity_id.clone(),
                            initiative_id: initiative.entity_id.clone(),
                            sequence_id: sequence.entity_id.clone(),
                            cycle_id: cycle.entity_id.clone(),
                            spec_revision_id: cycle.spec_revision.spec_revision_id.clone(),
                            spec_revision: cycle.spec_revision.revision.clone(),
                            artifact_uri: cycle.spec_revision.artifact_uri.clone(),
                            git_commits: task.git_commits.clone(),
                            claimed_by: task.claimed_by.clone(),
                            lease_until_ms: task.lease_until_ms,
                            blocked_reason: task.blocked_reason.clone(),
                        };

                        match task.status {
                            TaskStatus::Blocked => {
                                current.push(item.clone());
                                blocked.push(item);
                            }
                            TaskStatus::Claimed => {
                                current.push(item);
                            }
                            TaskStatus::Pending if task.dependencies_satisfied => {
                                ready.push(item);
                            }
                            TaskStatus::Pending | TaskStatus::Completed => {}
                        }
                    }
                }
            }
        }
    }

    queue.next = ready.first().cloned();
    queue.current = current;
    queue.ready = ready;
    queue.blocked = blocked;
    queue
}

fn derive_cycle_phase(tasks: &[TaskSnapshot], archived: bool) -> CyclePhase {
    if archived {
        return CyclePhase::Archived;
    }
    if !tasks.is_empty()
        && tasks
            .iter()
            .all(|task| task.status == TaskStatus::Completed)
    {
        return CyclePhase::Complete;
    }
    if tasks.iter().any(|task| task.status == TaskStatus::Blocked) {
        return CyclePhase::Blocked;
    }
    if tasks
        .iter()
        .any(|task| task.status == TaskStatus::Completed || task.status == TaskStatus::Claimed)
    {
        return CyclePhase::InProgress;
    }
    CyclePhase::Planned
}

#[cfg(test)]
mod tests {
    use crate::model::{
        CycleSnapshot, InitiativeSnapshot, ProjectSnapshot, RevisionOwnerKind, SequenceSnapshot,
        SpecRevisionSnapshot, TaskSnapshot, WorkQueue,
    };

    use super::*;

    fn revision() -> SpecRevisionSnapshot {
        SpecRevisionSnapshot {
            spec_revision_id: "revision-id".into(),
            owner_kind: RevisionOwnerKind::Initiative,
            owner_id: "initiative-id".into(),
            revision: "R01".into(),
            artifact_uri: "plans/specs/I01.md".into(),
            artifact_digest: format!("sha256:{}", "a".repeat(64)),
            published_sequence: 2,
        }
    }

    fn task(code: &str, ordinal: u32, status: TaskStatus) -> TaskSnapshot {
        TaskSnapshot {
            entity_id: format!("{code}-id"),
            code: code.into(),
            ordinal,
            title: code.into(),
            path: format!("P01/I01/S01/C01/{code}"),
            status,
            claimed_by: None,
            lease_until_ms: None,
            blocked_reason: None,
            depends_on_task_ids: Vec::new(),
            dependencies_satisfied: true,
            git_commits: Vec::new(),
            archived: false,
            last_sequence: 4,
        }
    }

    fn queue(tasks: Vec<TaskSnapshot>) -> WorkQueue {
        WorkQueue {
            workspace_id: "/repo".into(),
            as_of_sequence: 4,
            projects: vec![ProjectSnapshot {
                entity_id: "project-id".into(),
                code: "P01".into(),
                ordinal: 1,
                title: "Project".into(),
                repository: "/repo".into(),
                path: "P01".into(),
                spec_revisions: Vec::new(),
                git_commits: Vec::new(),
                initiatives: vec![InitiativeSnapshot {
                    entity_id: "initiative-id".into(),
                    code: "I01".into(),
                    ordinal: 1,
                    title: "Initiative".into(),
                    path: "P01/I01".into(),
                    spec_revisions: vec![revision()],
                    git_commits: Vec::new(),
                    sequences: vec![SequenceSnapshot {
                        entity_id: "sequence-id".into(),
                        code: "S01".into(),
                        ordinal: 1,
                        title: "Sequence".into(),
                        path: "P01/I01/S01".into(),
                        adopted_spec_revision: revision(),
                        git_commits: Vec::new(),
                        cycles: vec![CycleSnapshot {
                            entity_id: "cycle-id".into(),
                            code: "C01".into(),
                            ordinal: 1,
                            title: "Cycle".into(),
                            path: "P01/I01/S01/C01".into(),
                            phase: CyclePhase::Planned,
                            spec_revision: revision(),
                            git_commits: Vec::new(),
                            tasks,
                            archived: false,
                            last_sequence: 4,
                        }],
                        archived: false,
                        last_sequence: 3,
                    }],
                    archived: false,
                    last_sequence: 2,
                }],
                archived: false,
                last_sequence: 1,
            }],
            current: Vec::new(),
            ready: Vec::new(),
            blocked: Vec::new(),
            next: None,
        }
    }

    #[test]
    fn next_task_uses_hierarchy_order() {
        let result = finalize_work_queue(
            queue(vec![
                task("T01", 1, TaskStatus::Pending),
                task("T02", 2, TaskStatus::Pending),
            ]),
            100,
        );

        assert_eq!(result.next.expect("next").path, "P01/I01/S01/C01/T01");
    }

    #[test]
    fn expired_claim_remains_current_and_owned() {
        let mut expired = task("T01", 1, TaskStatus::Claimed);
        expired.claimed_by = Some("agent-a".into());
        expired.lease_until_ms = Some(99);

        let result = finalize_work_queue(queue(vec![expired]), 100);

        assert!(result.ready.is_empty());
        assert_eq!(result.current.len(), 1);
        assert_eq!(result.current[0].status, TaskStatus::Claimed);
        assert_eq!(result.current[0].claimed_by.as_deref(), Some("agent-a"));
        assert_eq!(result.current[0].lease_until_ms, Some(99));
        assert_eq!(
            result.projects[0].initiatives[0].sequences[0].cycles[0].phase,
            CyclePhase::InProgress
        );
    }
}
