use super::*;

pub(super) enum SelectedPlan<'a> {
    Empty,
    Accepted(&'a ProjectPlanning, crate::ProjectRevision),
    Draft(&'a crate::ProjectDraft),
    Candidate(&'a ProjectPlanning, &'a crate::PlanningCandidate),
}

pub(super) fn select_plan(
    planning: &ProjectPlanning,
    source: PlanningSource,
) -> Result<SelectedPlan<'_>> {
    match source {
        PlanningSource::Current => Ok(planning
            .accepted_revision()
            .map_or(SelectedPlan::Empty, |revision| {
                SelectedPlan::Accepted(planning, revision)
            })),
        PlanningSource::Accepted => planning
            .accepted_revision()
            .map(|revision| SelectedPlan::Accepted(planning, revision))
            .ok_or_else(|| not_found("project has no accepted planning")),
        PlanningSource::Draft => planning
            .draft()
            .map(SelectedPlan::Draft)
            .ok_or_else(|| not_found("project has no mutable draft")),
        PlanningSource::Candidate(expected) => planning
            .candidate()
            .filter(|candidate| candidate.reference() == expected)
            .map(|candidate| SelectedPlan::Candidate(planning, candidate))
            .ok_or_else(|| stale("candidate reference changed")),
    }
}

impl<'a> SelectedPlan<'a> {
    pub(super) fn source(&self) -> ResolvedPlanningSource {
        match self {
            Self::Empty => ResolvedPlanningSource::Empty,
            Self::Accepted(_, revision) => ResolvedPlanningSource::Accepted(*revision),
            Self::Draft(draft) => ResolvedPlanningSource::Draft(draft.revision()),
            Self::Candidate(_, candidate) => {
                ResolvedPlanningSource::Candidate(candidate.reference())
            }
        }
    }

    pub(super) fn documents(
        &self,
    ) -> Vec<(
        crate::PlanningPath,
        Option<crate::RevisionPath>,
        &'a crate::PlanningDocument,
    )> {
        match self {
            Self::Empty => Vec::new(),
            Self::Accepted(planning, _) => planning
                .accepted_selection()
                .filter_map(|(path, revision)| {
                    planning
                        .document(revision)
                        .map(|document| (path, Some(revision), document))
                })
                .collect(),
            Self::Draft(draft) => draft
                .plan()
                .entities()
                .map(|(path, document)| (path, None, document))
                .collect(),
            Self::Candidate(planning, candidate) => candidate
                .selection()
                .filter_map(|(path, revision)| {
                    planning
                        .document(revision)
                        .map(|document| (path, Some(revision), document))
                })
                .collect(),
        }
    }

    pub(super) fn document(
        &self,
        selected: crate::PlanningPath,
    ) -> Option<(Option<crate::RevisionPath>, &'a crate::PlanningDocument)> {
        self.documents()
            .into_iter()
            .find_map(|(path, revision, document)| {
                (path == selected).then_some((revision, document))
            })
    }

    pub(super) fn relationships(&self, scope: crate::PlanningPath) -> Vec<PlanningRelationship> {
        let all = matches!(scope, crate::PlanningPath::Project(_));
        let mut entries = Vec::new();
        match self {
            Self::Empty => {}
            Self::Draft(draft) => {
                let plan = draft.plan();
                entries.extend(
                    plan.dependencies()
                        .filter(|edge| {
                            all || edge.predecessor() == scope || edge.dependent() == scope
                        })
                        .map(PlanningRelationship::DraftDependency),
                );
                entries.extend(
                    plan.lineage()
                        .filter(|edge| all || edge.source() == scope || edge.target() == scope)
                        .map(PlanningRelationship::DraftLineage),
                );
                entries.extend(
                    plan.references()
                        .iter()
                        .filter(|reference| all || reference.target() == scope)
                        .cloned()
                        .map(PlanningRelationship::DraftReference),
                );
                for (path, _) in plan.entities() {
                    if all || path == scope {
                        entries.extend(
                            plan.git_scopes_for(path)
                                .unwrap_or_default()
                                .iter()
                                .cloned()
                                .map(|git| {
                                    PlanningRelationship::GitScope(ScopedPlanningGit::new(
                                        path, git,
                                    ))
                                }),
                        );
                    }
                }
            }
            Self::Accepted(planning, _) => {
                entries.extend(
                    planning
                        .accepted_dependencies()
                        .filter(|edge| {
                            all || edge.predecessor().path() == scope
                                || edge.dependent().path() == scope
                        })
                        .map(PlanningRelationship::Dependency),
                );
                entries.extend(
                    planning
                        .lineage()
                        .filter(|edge| {
                            all || edge.source().path() == scope || edge.target().path() == scope
                        })
                        .map(PlanningRelationship::Lineage),
                );
                entries.extend(
                    planning
                        .accepted_references()
                        .as_slice()
                        .iter()
                        .filter(|reference| all || reference.target().revision().path() == scope)
                        .cloned()
                        .map(PlanningRelationship::Reference),
                );
                for (path, _) in planning.accepted_selection() {
                    if all || path == scope {
                        entries.extend(
                            planning
                                .accepted_git_scopes_for(path)
                                .unwrap_or_default()
                                .iter()
                                .cloned()
                                .map(|git| {
                                    PlanningRelationship::GitScope(ScopedPlanningGit::new(
                                        path, git,
                                    ))
                                }),
                        );
                    }
                }
            }
            Self::Candidate(_, candidate) => {
                entries.extend(
                    candidate
                        .dependencies()
                        .filter(|edge| {
                            all || edge.predecessor().path() == scope
                                || edge.dependent().path() == scope
                        })
                        .map(PlanningRelationship::Dependency),
                );
                entries.extend(
                    candidate
                        .lineage()
                        .filter(|edge| {
                            all || edge.source().path() == scope || edge.target().path() == scope
                        })
                        .map(PlanningRelationship::Lineage),
                );
                entries.extend(
                    candidate
                        .references()
                        .as_slice()
                        .iter()
                        .filter(|reference| all || reference.target().revision().path() == scope)
                        .cloned()
                        .map(PlanningRelationship::Reference),
                );
                for (path, _) in candidate.selection() {
                    if all || path == scope {
                        entries.extend(
                            candidate
                                .git_scopes_for(path)
                                .unwrap_or_default()
                                .iter()
                                .cloned()
                                .map(|git| {
                                    PlanningRelationship::GitScope(ScopedPlanningGit::new(
                                        path, git,
                                    ))
                                }),
                        );
                    }
                }
            }
        }
        entries
    }
}
