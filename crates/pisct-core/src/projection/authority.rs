use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ProjectKey, ProjectPlanning, Result,
    lifecycle::LifecycleState,
    persistence::{Persistence, StateMutation},
    state::{DomainState, referenced_documents_in_facts},
};

use super::{
    common::{conflict, corrupt},
    lifecycle::{decode_lifecycle_rows, desired_lifecycle, lifecycle_facts, rebuild_lifecycle},
    planning::{decode_rows, desired_project, project_facts, rebuild, rebuild_with_epoch_policy},
};

pub(crate) struct PreparedAuthorityProjection {
    mutation: StateMutation,
    projects: BTreeMap<ProjectKey, ProjectPlanning>,
    lifecycles: BTreeMap<ProjectKey, LifecycleState>,
}

impl PreparedAuthorityProjection {
    pub(crate) fn into_parts(
        self,
    ) -> (
        StateMutation,
        BTreeMap<ProjectKey, ProjectPlanning>,
        BTreeMap<ProjectKey, LifecycleState>,
    ) {
        (self.mutation, self.projects, self.lifecycles)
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
    let rebuilt_projects = rebuild_with_epoch_policy(&proposed, false)?;
    let rebuilt_lifecycles = rebuild_lifecycle(&proposed, &rebuilt_projects)?;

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
    if rebuilt_projects != expected_projects || rebuilt_lifecycles != expected_lifecycles {
        return Err(corrupt(
            "normalized planning+lifecycle rows do not rebuild proposed authority exactly",
        ));
    }
    Ok(PreparedAuthorityProjection {
        mutation,
        projects: expected_projects,
        lifecycles: expected_lifecycles,
    })
}
