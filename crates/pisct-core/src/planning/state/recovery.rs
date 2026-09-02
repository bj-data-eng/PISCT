use crate::planning::*;

impl ProjectPlanning {
    pub(crate) fn to_projection(&self) -> PlanningProjection {
        PlanningProjection::new(PlanningProjectionParts {
            project: self.project,
            accepted_revision: self.accepted_revision,
            accepted: self.accepted.clone(),
            accepted_dependencies: self.accepted_dependencies.clone(),
            accepted_references: self.accepted_references.clone(),
            lineage: self.lineage.clone(),
            documents: self.documents.clone(),
            draft: self.draft.clone(),
            draft_history: self.draft_history.clone(),
            candidate: self.candidate.clone(),
            candidate_history: self.history.clone(),
            locked_prefixes: BTreeSet::new(),
            archived: self.archived,
            purge_baseline: self.purge_baseline.clone(),
        })
    }

    pub(crate) fn from_projection(
        projection: PlanningProjection,
        limits: CoreLimits,
    ) -> Result<Self> {
        if !projection.locked_prefixes.is_empty() {
            return Err(corrupt(
                "planning projection cannot persist lifecycle-derived identity locks",
            ));
        }
        let retained_project_revision = projection
            .candidate
            .as_ref()
            .map(PlanningCandidate::reference)
            .or_else(|| {
                projection
                    .candidate_history
                    .last()
                    .map(CandidateHistory::reference)
            })
            .map(CandidateReference::revision);
        let baseline_project_revision = projection
            .purge_baseline
            .as_deref()
            .and_then(PlanningPurgeBaseline::last_project_revision);
        let last_project_revision = retained_project_revision.max(baseline_project_revision);
        let retained_draft_revision = projection
            .draft
            .as_ref()
            .map(ProjectDraft::revision)
            .or_else(|| {
                projection
                    .draft_history
                    .last()
                    .map(|entry| entry.draft.revision)
            });
        let baseline_draft_revision = projection
            .purge_baseline
            .as_deref()
            .and_then(PlanningPurgeBaseline::last_draft_revision);
        let last_draft_revision = retained_draft_revision.max(baseline_draft_revision);
        let mut last_path_versions = projection
            .purge_baseline
            .as_deref()
            .into_iter()
            .flat_map(PlanningPurgeBaseline::path_versions)
            .collect::<BTreeMap<_, _>>();
        for revision in projection.documents.keys() {
            last_path_versions
                .entry(revision.path())
                .and_modify(|version: &mut PathVersion| {
                    *version = (*version).max(revision.version());
                })
                .or_insert(revision.version());
        }
        let planning = Self {
            project: projection.project,
            limits,
            accepted_revision: projection.accepted_revision,
            accepted: projection.accepted,
            accepted_dependencies: projection.accepted_dependencies,
            accepted_references: projection.accepted_references,
            lineage: projection.lineage,
            documents: projection.documents,
            last_project_revision,
            last_draft_revision,
            last_path_versions,
            draft: projection.draft,
            draft_history: projection.draft_history,
            candidate: projection.candidate,
            history: projection.candidate_history,
            locked_prefixes: BTreeSet::new(),
            archived: projection.archived,
            purge_baseline: projection.purge_baseline,
            ever_published: last_project_revision.is_some(),
        };
        planning.validate_authoritative_state()?;
        Ok(planning)
    }
}
