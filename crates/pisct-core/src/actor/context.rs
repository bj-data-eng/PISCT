use super::*;

#[derive(Clone)]
pub(super) struct PreparedRepositoryChange {
    pub(super) preview: RepositoryChangePreview,
    pub(super) observation: pisct_git::RepositoryObservation,
    pub(super) span_proof: Option<pisct_git::SpanEvidence>,
}

pub(super) fn lifecycle_context_for(
    key: &ProjectKey,
    planning: &ProjectPlanning,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    limits: &crate::CoreLimits,
) -> Result<Option<LifecycleContext>> {
    if planning.accepted_revision().is_none() && planning.candidate().is_none() {
        return Ok(None);
    }
    let selected = planning
        .accepted_selection()
        .map(|(_, revision)| revision)
        .collect::<Vec<_>>();
    let impact_generations = planning
        .accepted_impact_generations()?
        .into_iter()
        .collect::<Vec<_>>();
    let git_scopes = planning
        .accepted_git_scope_allocations()
        .map(|(path, scopes)| (path, scopes.to_vec().into_boxed_slice()))
        .collect::<Vec<_>>();
    let current_source_basis = source_basis_from_repositories(
        repositories,
        key.workspace(),
        git_scopes.iter().flat_map(|(_, scopes)| scopes.iter()),
    )?;
    let dependencies = planning.accepted_dependencies().collect::<Vec<_>>();
    let lineage = planning.lineage().collect::<Vec<_>>();
    let planning_reviews = planning
        .accepted_planning_reviews()?
        .into_iter()
        .collect::<Vec<_>>();
    let candidate = planning
        .candidate()
        .map(|candidate| {
            CandidateLifecycleContext::new(
                candidate.reference(),
                candidate
                    .selection()
                    .map(|(_, revision)| revision)
                    .collect::<Vec<_>>(),
                candidate.review_package().clone(),
                limits,
            )
        })
        .transpose()?;
    let planning = crate::LifecyclePlanningContext::new(
        key.project(),
        selected,
        impact_generations,
        dependencies,
        lineage,
        planning_reviews,
        candidate,
    )
    .with_source(git_scopes, current_source_basis);
    LifecycleContext::new(planning, Vec::new(), limits).map(Some)
}
