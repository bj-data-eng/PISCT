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
    lifecycle: &LifecycleState,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    limits: &crate::CoreLimits,
) -> Result<Option<LifecycleContext>> {
    if planning.accepted_revision().is_none() && planning.candidate().is_none() {
        return Ok(None);
    }
    let selected_by_path = planning.accepted_selection().collect::<BTreeMap<_, _>>();
    let selected = selected_by_path.values().copied().collect::<Vec<_>>();
    let impact_generations = planning
        .accepted_impact_generations()?
        .into_iter()
        .collect::<Vec<_>>();
    let confirmed_reviews = planning.confirmed_planning_reviews()?;
    let impact_aliases = lifecycle
        .demanded_impact_targets()
        .into_iter()
        .filter_map(|(target, generation)| {
            (selected_by_path.get(&target.path()) == Some(&target)).then_some((target, generation))
        })
        .filter_map(|(target, generation)| {
            impact_generations
                .binary_search_by_key(&target.path(), |(candidate, _)| *candidate)
                .ok()
                .filter(|index| generation > impact_generations[*index].1)
                .filter(|_| confirmed_reviews.contains_key(&generation))
                .map(|_| (target.path(), generation))
        })
        .collect::<BTreeSet<_>>();
    let required_reviews = impact_generations
        .iter()
        .map(|(_, generation)| *generation)
        .chain(impact_aliases.iter().map(|(_, generation)| *generation))
        .collect::<BTreeSet<_>>();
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
        .planning_reviews_for(&required_reviews)?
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
    .with_impact_aliases(impact_aliases.into_iter().collect::<Vec<_>>())
    .with_source(git_scopes, current_source_basis);
    LifecycleContext::new(planning, Vec::new(), limits).map(Some)
}
