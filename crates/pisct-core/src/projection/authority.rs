use std::collections::{BTreeMap, BTreeSet};

use crate::{
    EffectCheckout, ProjectKey, ProjectPlanning, RepositoryKey, Result, RoleAttemptPath,
    lifecycle::LifecycleState,
    persistence::{Persistence, StateMutation},
    repository::RepositoryLedger,
    state::{DomainState, referenced_documents_in_facts},
};

use super::{
    common::{conflict, corrupt},
    lifecycle::{
        decode_lifecycle_rows, desired_lifecycle, lifecycle_facts, rebuild_lifecycle,
        rebuild_lifecycle_for_proposal,
    },
    planning::{decode_rows, desired_project, project_facts, rebuild, rebuild_with_epoch_policy},
};

pub(crate) struct PreparedAuthorityProjection {
    mutation: StateMutation,
    projects: BTreeMap<ProjectKey, ProjectPlanning>,
    lifecycles: BTreeMap<ProjectKey, LifecycleState>,
    repositories: Option<BTreeMap<RepositoryKey, RepositoryLedger>>,
}

pub(crate) struct PreparedAuthorityParts {
    pub(crate) mutation: StateMutation,
    pub(crate) projects: BTreeMap<ProjectKey, ProjectPlanning>,
    pub(crate) lifecycles: BTreeMap<ProjectKey, LifecycleState>,
    pub(crate) repositories: Option<BTreeMap<RepositoryKey, RepositoryLedger>>,
}

impl PreparedAuthorityProjection {
    pub(crate) fn purge_blast_radius(
        &self,
        domain: &DomainState,
        project: &ProjectKey,
    ) -> Result<(u64, u64)> {
        self.mutation.purge_blast_radius(domain, project)
    }

    pub(crate) fn into_parts(self) -> PreparedAuthorityParts {
        PreparedAuthorityParts {
            mutation: self.mutation,
            projects: self.projects,
            lifecycles: self.lifecycles,
            repositories: self.repositories,
        }
    }

    pub(crate) fn retire_repository_owners(
        &mut self,
        domain: &DomainState,
        project: &ProjectKey,
        removed_roles: &BTreeSet<RoleAttemptPath>,
        removed_effects: &BTreeSet<EffectCheckout>,
    ) -> Result<()> {
        let removed_completions =
            super::lifecycle::completion_references_for_compatibility_identities(
                domain,
                project,
                removed_roles,
                removed_effects,
            )?;
        let prepared =
            super::repository::prepare_repository_owner_purge(domain, &removed_completions)?;
        let (mutation, repositories) = prepared.into_parts();
        self.mutation.merge(mutation)?;
        self.repositories = Some(repositories);
        Ok(())
    }
}

/// Prepares and cross-validates one atomic planning+lifecycle project delta.
pub(crate) fn prepare_authority_project(
    persistence: &Persistence,
    domain: &DomainState,
    key: &ProjectKey,
    planning: Option<&ProjectPlanning>,
    lifecycle: Option<&LifecycleState>,
) -> Result<PreparedAuthorityProjection> {
    prepare_authority_project_with_transition(persistence, domain, key, planning, lifecycle, None)
}

pub(crate) fn prepare_authority_project_for_purge(
    persistence: &Persistence,
    domain: &DomainState,
    key: &ProjectKey,
    planning: Option<&ProjectPlanning>,
    lifecycle: Option<&LifecycleState>,
    target: crate::PlanningPath,
) -> Result<PreparedAuthorityProjection> {
    prepare_authority_project_with_transition(
        persistence,
        domain,
        key,
        planning,
        lifecycle,
        Some(target),
    )
}

fn prepare_authority_project_with_transition(
    persistence: &Persistence,
    domain: &DomainState,
    key: &ProjectKey,
    planning: Option<&ProjectPlanning>,
    lifecycle: Option<&LifecycleState>,
    purge_target: Option<crate::PlanningPath>,
) -> Result<PreparedAuthorityProjection> {
    if planning.is_some() != lifecycle.is_some() {
        return Err(conflict(
            "planning and lifecycle authority must be created or removed together",
        ));
    }
    let current_projects = rebuild(domain)?;
    let current_lifecycles = rebuild_lifecycle(domain, &current_projects)?;
    let planning_rows = decode_rows(domain)?;
    let lifecycle_rows = decode_lifecycle_rows(domain)?;
    let current_facts = project_facts(domain, key)?
        .into_iter()
        .chain(lifecycle_facts(domain, key)?)
        .collect::<BTreeSet<_>>();
    let (mut desired_facts, mut documents) = match planning {
        Some(planning) => desired_project(persistence, domain, &planning_rows, key, planning)?,
        None => (BTreeSet::new(), Vec::new()),
    };
    if let Some(lifecycle) = lifecycle {
        let (lifecycle_facts, lifecycle_documents) = desired_lifecycle(
            persistence,
            domain,
            &lifecycle_rows,
            key,
            planning.expect("planning and lifecycle presence checked above"),
            lifecycle,
            purge_target,
        )?;
        desired_facts.extend(lifecycle_facts);
        documents.extend(lifecycle_documents);
    }

    let mut mutation = StateMutation::new();
    for fact in current_facts.difference(&desired_facts) {
        mutation.retract_fact(fact.clone())?;
    }
    for fact in desired_facts.difference(&current_facts) {
        mutation.assert_fact(fact.clone())?;
    }
    for document in documents.iter().cloned() {
        mutation.create_document(document)?;
    }

    let mut facts = domain.cloned_facts();
    for fact in current_facts.difference(&desired_facts) {
        facts.remove(fact);
    }
    facts.extend(desired_facts);
    let mut values = domain.cloned_documents();
    for document in &documents {
        if values
            .insert(document.reference(), document.value().clone())
            .is_some()
        {
            return Err(conflict(
                "one atomic authority transition prepared a duplicate document identity",
            ));
        }
    }
    let referenced = referenced_documents_in_facts(&facts)?;
    values.retain(|reference, _| referenced.contains(reference));
    let proposed = DomainState::from_parts(domain.limits().clone(), facts, values)?;
    let rebuilt_projects = rebuild_with_epoch_policy(&proposed, false, Some(key))?;
    let rebuilt_lifecycles = rebuild_lifecycle_for_proposal(&proposed, &rebuilt_projects, key)?;

    let mut expected_projects = current_projects;
    let mut expected_lifecycles = current_lifecycles;
    match (planning, lifecycle) {
        (Some(planning), Some(lifecycle)) => {
            expected_projects.insert(key.clone(), planning.clone());
            expected_lifecycles.insert(key.clone(), lifecycle.clone());
        }
        (None, None) => {
            expected_projects.remove(key);
            expected_lifecycles.remove(key);
        }
        _ => unreachable!("coupled authority checked above"),
    }
    let rebuilt_lifecycle_projections = rebuilt_lifecycles
        .iter()
        .map(|(key, state)| Ok((key, state.to_projection(domain.limits())?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let expected_lifecycle_projections = expected_lifecycles
        .iter()
        .map(|(key, state)| Ok((key, state.to_projection(domain.limits())?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    if rebuilt_projects != expected_projects
        || rebuilt_lifecycle_projections != expected_lifecycle_projections
    {
        return Err(corrupt(
            "normalized planning+lifecycle rows do not rebuild proposed authority exactly",
        ));
    }
    Ok(PreparedAuthorityProjection {
        mutation,
        projects: expected_projects,
        // Persisted execution epochs are private derivation metadata. Return
        // the normalized rebuild so subsequent mutations preserve their exact
        // provider-neutral history ordering.
        lifecycles: rebuilt_lifecycles,
        repositories: None,
    })
}
