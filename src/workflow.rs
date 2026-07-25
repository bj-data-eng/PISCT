use crate::model::{CyclePhase, TaskSnapshot, TaskStatus, WorkItemSnapshot, WorkQueue};

/// Finish the read model after backend rows have been assembled in hierarchy order.
pub(crate) fn finalize_work_queue(mut queue: WorkQueue) -> WorkQueue {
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
                    cycle.phase = derive_cycle_phase(
                        &cycle.tasks,
                        inherited_archive,
                        cycle.closure.is_some(),
                    );

                    for task in &cycle.tasks {
                        if inherited_archive
                            || cycle.closure.is_some()
                            || task.archived
                            || task.status == TaskStatus::Completed
                        {
                            continue;
                        }

                        let item = WorkItemSnapshot {
                            path: task.path.clone(),
                            title: task.title.clone(),
                            status: task.status,
                            project_path: project.path.clone(),
                            initiative_path: initiative.path.clone(),
                            sequence_path: sequence.path.clone(),
                            cycle_path: cycle.path.clone(),
                            spec_revision_path: cycle.spec_revision.path.clone(),
                            spec_revision: cycle.spec_revision.revision.clone(),
                            artifact_uri: cycle.spec_revision.artifact_uri.clone(),
                            direct_git_commits: task.direct_git_commits.clone(),
                            checked_out_by_workspace_id: task.checked_out_by_workspace_id.clone(),
                            blocked_reason: task.blocked_reason.clone(),
                        };

                        match task.status {
                            TaskStatus::Blocked => {
                                current.push(item.clone());
                                blocked.push(item);
                            }
                            TaskStatus::CheckedOut => {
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

fn derive_cycle_phase(tasks: &[TaskSnapshot], archived: bool, closed: bool) -> CyclePhase {
    if archived {
        return CyclePhase::Archived;
    }
    if closed {
        return CyclePhase::Closed;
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
        .any(|task| task.status == TaskStatus::Completed || task.status == TaskStatus::CheckedOut)
    {
        return CyclePhase::InProgress;
    }
    CyclePhase::Planned
}

#[cfg(test)]
mod tests {
    use crate::model::{
        CycleClosureSnapshot, CycleSnapshot, InitiativeSnapshot, ProjectSnapshot,
        RevisionOwnerKind, SequenceSnapshot, SpecRevisionSnapshot, TaskSnapshot, WorkQueue,
    };

    use super::*;

    fn revision() -> SpecRevisionSnapshot {
        SpecRevisionSnapshot {
            path: "P01/I01/V01".into(),
            spec_revision_id: "revision-id".into(),
            owner_kind: RevisionOwnerKind::Initiative,
            owner_path: "P01/I01".into(),
            owner_id: "initiative-id".into(),
            revision: "V01".into(),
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
            checked_out_by_workspace_id: None,
            blocked_reason: None,
            depends_on: Vec::new(),
            dependencies_satisfied: true,
            direct_git_commits: Vec::new(),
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
                direct_git_commits: Vec::new(),
                initiatives: vec![InitiativeSnapshot {
                    entity_id: "initiative-id".into(),
                    code: "I01".into(),
                    ordinal: 1,
                    title: "Initiative".into(),
                    path: "P01/I01".into(),
                    spec_revisions: vec![revision()],
                    direct_git_commits: Vec::new(),
                    sequences: vec![SequenceSnapshot {
                        entity_id: "sequence-id".into(),
                        code: "S01".into(),
                        ordinal: 1,
                        title: "Sequence".into(),
                        path: "P01/I01/S01".into(),
                        adopted_spec_revision: revision(),
                        direct_git_commits: Vec::new(),
                        cycles: vec![CycleSnapshot {
                            entity_id: "cycle-id".into(),
                            code: "C01".into(),
                            ordinal: 1,
                            title: "Cycle".into(),
                            path: "P01/I01/S01/C01".into(),
                            phase: CyclePhase::Planned,
                            holistic_review: None,
                            closure: None,
                            spec_revision: revision(),
                            direct_git_commits: Vec::new(),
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
        let result = finalize_work_queue(queue(vec![
            task("T01", 1, TaskStatus::Pending),
            task("T02", 2, TaskStatus::Pending),
        ]));

        assert_eq!(result.next.expect("next").path, "P01/I01/S01/C01/T01");
    }

    #[test]
    fn checkout_semantics_checked_out_task_remains_current_until_checkin() {
        let mut checked_out = task("T01", 1, TaskStatus::CheckedOut);
        checked_out.checked_out_by_workspace_id = Some("/workspace-a".into());

        let result = finalize_work_queue(queue(vec![checked_out]));

        assert!(result.ready.is_empty());
        assert_eq!(result.current.len(), 1);
        assert_eq!(result.current[0].status, TaskStatus::CheckedOut);
        assert_eq!(
            result.current[0].checked_out_by_workspace_id.as_deref(),
            Some("/workspace-a")
        );
        assert_eq!(
            result.projects[0].initiatives[0].sequences[0].cycles[0].phase,
            CyclePhase::InProgress
        );
    }

    #[test]
    fn closed_phase_is_terminal_but_archive_presentation_takes_precedence() {
        let mut input = queue(vec![task("T01", 1, TaskStatus::Completed)]);
        input.projects[0].initiatives[0].sequences[0].cycles[0].closure =
            Some(CycleClosureSnapshot {
                published_commit_sha: "a".repeat(40),
                publication_attestation_uri: "attestations/main.json".into(),
                publication_attestation_digest: format!("sha256:{}", "b".repeat(64)),
                review_sequence: 5,
                closed_sequence: 6,
            });
        let closed = finalize_work_queue(input.clone());
        assert_eq!(
            closed.projects[0].initiatives[0].sequences[0].cycles[0].phase,
            CyclePhase::Closed
        );

        input.projects[0].initiatives[0].sequences[0].cycles[0].archived = true;
        let archived = finalize_work_queue(input);
        assert_eq!(
            archived.projects[0].initiatives[0].sequences[0].cycles[0].phase,
            CyclePhase::Archived
        );
    }
}
