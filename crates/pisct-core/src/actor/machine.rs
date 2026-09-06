use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MachineInputs {
    basis: MachineSourceBasis,
    candidates: BTreeSet<crate::program::coordination::candidate_declared::Row>,
    candidate_bases: BTreeSet<crate::program::coordination::candidate_basis::Row>,
    candidate_basis_complete: BTreeSet<crate::program::coordination::candidate_basis_complete::Row>,
    candidate_effects: BTreeSet<crate::program::coordination::candidate_affects::Row>,
    lifecycle_facts: BTreeMap<ProjectKey, crate::lifecycle::LifecycleMachineFacts>,
}

#[cfg(test)]
pub(super) fn validate_repository_span_bijection(
    domain: &DomainState,
    lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
) -> Result<()> {
    validate_repository_spans(
        &projection::DecodedLifecycle::new(domain)?,
        lifecycles,
        repositories,
    )
}

fn validate_repository_spans(
    decoded: &projection::DecodedLifecycle<'_>,
    lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
) -> Result<()> {
    let mut claimed = BTreeSet::<(RepositoryKey, RepositoryRevision)>::new();
    let completion_references = decoded.completion_references()?;

    for (project, lifecycle) in lifecycles {
        for record in lifecycle.role_attempts() {
            for assignment in record.assignment().repository_spans() {
                if assignment.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "worker repository assignment belongs to another workspace",
                    ));
                }
                repositories
                    .get(assignment.repository())
                    .ok_or_else(|| {
                        corrupt("worker repository assignment references a missing ledger")
                    })?
                    .validate_assignment_span(assignment)?;
            }
            let Some(submission) = record.submission() else {
                continue;
            };
            let claims = crate::lifecycle::role_record_claims(record)?
                .ok_or_else(|| corrupt("terminal role record projects no completion claims"))?;
            let implementation = match submission {
                RoleSubmission::Implementation(outcome) => Some(outcome),
                RoleSubmission::Review(_)
                | RoleSubmission::ArchitecturalReview(_)
                | RoleSubmission::Adjudication(_)
                | RoleSubmission::Returned(_) => None,
            };
            if claims.source_transition()
                != crate::workflow::BasisTransitionPolicy::ImplementationSource
            {
                if implementation.is_some_and(|outcome| !outcome.repository_spans().is_empty()) {
                    return Err(corrupt(
                        "read-only role completion claims adopted repository spans",
                    ));
                }
                continue;
            }
            let Some(outcome) = implementation else {
                return Err(corrupt(
                    "source-transition claim belongs to a non-implementation completion",
                ));
            };
            if outcome.status() != ImplementationStatus::Completed {
                if !outcome.repository_spans().is_empty() {
                    return Err(corrupt(
                        "a non-completed worker outcome claims adopted repository spans",
                    ));
                }
                continue;
            }
            let AssignmentEvidence::Lifecycle(package) = record.assignment().evidence() else {
                if outcome.repository_spans().is_empty() {
                    continue;
                }
                return Err(corrupt(
                    "completed worker repository spans lack lifecycle assignment evidence",
                ));
            };
            let completion = completion_references
                .role(project, record.assignment().attempt())
                .ok_or_else(|| corrupt("worker repository evidence has no frozen execution"))?;
            for evidence in outcome.repository_spans() {
                if evidence.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "worker repository span belongs to another workspace",
                    ));
                }
                let assignment = package
                    .repository_spans()
                    .iter()
                    .find(|basis| basis.repository() == evidence.repository())
                    .ok_or_else(|| {
                        corrupt("worker repository evidence has no matching frozen assignment span")
                    })?;
                let ledger = repositories.get(evidence.repository()).ok_or_else(|| {
                    corrupt("worker repository evidence references a missing repository ledger")
                })?;
                let adopted = ledger
                    .history()
                    .iter()
                    .filter(|basis| {
                        basis
                            .provenance()
                            .is_some_and(|provenance| provenance.completion() == completion)
                    })
                    .collect::<Vec<_>>();
                let [adopted] = adopted.as_slice() else {
                    return Err(corrupt(
                        "worker repository evidence must claim exactly one adopted basis",
                    ));
                };
                ledger.validate_completion_span(assignment, evidence, completion)?;
                if !claimed.insert((evidence.repository().clone(), adopted.revision())) {
                    return Err(corrupt(
                        "an adopted repository basis is claimed by multiple worker spans",
                    ));
                }
            }
        }
        for record in lifecycle.effects() {
            for assignment in record.assignment().repository_spans() {
                if assignment.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "effect repository assignment belongs to another workspace",
                    ));
                }
                repositories
                    .get(assignment.repository())
                    .ok_or_else(|| {
                        corrupt("effect repository assignment references a missing ledger")
                    })?
                    .validate_assignment_span(assignment)?;
            }
            let Some(submission) = record.submission() else {
                continue;
            };
            let completion = completion_references
                .effect(project, record.assignment().checkout())
                .ok_or_else(|| corrupt("effect repository evidence has no frozen execution"))?;
            for evidence in submission.repository_spans() {
                if evidence.repository().workspace() != project.workspace() {
                    return Err(corrupt(
                        "effect repository span belongs to another workspace",
                    ));
                }
                let assignment = record
                    .assignment()
                    .evidence()
                    .repository_spans()
                    .iter()
                    .find(|basis| basis.repository() == evidence.repository())
                    .ok_or_else(|| {
                        corrupt("effect repository evidence has no frozen assignment span")
                    })?;
                let ledger = repositories.get(evidence.repository()).ok_or_else(|| {
                    corrupt("effect repository evidence references a missing ledger")
                })?;
                let adopted = ledger
                    .history()
                    .iter()
                    .filter(|basis| {
                        basis
                            .provenance()
                            .is_some_and(|provenance| provenance.completion() == completion)
                    })
                    .collect::<Vec<_>>();
                let [adopted] = adopted.as_slice() else {
                    return Err(corrupt(
                        "effect repository evidence must claim exactly one adopted basis",
                    ));
                };
                ledger.validate_completion_span(assignment, evidence, completion)?;
                if !claimed.insert((evidence.repository().clone(), adopted.revision())) {
                    return Err(corrupt(
                        "an adopted repository basis is claimed by multiple spans",
                    ));
                }
            }
        }
        for (reference, record) in lifecycle.attestations() {
            let assignment = record.assignment();
            let contract = assignment.completion_contract().resolve().ok_or_else(|| {
                corrupt("attestation repository evidence has an unsupported frozen contract")
            })?;
            if contract.basis_transition() != crate::workflow::BasisTransitionPolicy::ExternalSource
            {
                continue;
            }
            if assignment.prompt().observation_policy()
                != crate::AttestationObservationPolicy::ReconcileDeclaredScopes
            {
                return Err(corrupt(
                    "source-transition attestation has a non-reconciling observation policy",
                ));
            }
            let before = assignment
                .evidence()
                .basis()
                .finalization_source()
                .unwrap_or_else(|| assignment.evidence().basis().implementation_source());
            let Some(BasisObservation::Known(after)) = record.basis_after() else {
                return Err(corrupt(
                    "source-transition attestation lacks known post-source authority",
                ));
            };
            crate::lifecycle::validate_authorized_basis_transition_for_contract(
                contract,
                assignment.evidence().basis(),
                after,
            )
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Decode,
                    "attestation post-source authority contradicts its frozen completion contract",
                    error,
                )
            })?;
            let after = after
                .finalization_source()
                .unwrap_or_else(|| after.implementation_source());
            let completion = CompletionReference::new(reference.clone());
            for (repository, ledger) in repositories
                .iter()
                .filter(|(key, _)| key.workspace() == project.workspace())
            {
                let Some(revision) = ledger.validate_attestation_completion(
                    before,
                    after,
                    assignment.declared_scopes(),
                    &completion,
                )?
                else {
                    continue;
                };
                if !claimed.insert((repository.clone(), revision)) {
                    return Err(corrupt(
                        "an adopted repository basis is claimed by multiple completion spans",
                    ));
                }
            }
        }
    }

    for (repository, ledger) in repositories {
        for basis in ledger.history() {
            if basis.provenance().is_some()
                && !claimed.contains(&(repository.clone(), basis.revision()))
            {
                return Err(corrupt(
                    "an owner-provenanced repository basis has no matching lifecycle span",
                ));
            }
        }
    }
    Ok(())
}

impl MachineInputs {
    pub(super) fn from_authority(
        domain: &DomainState,
        projects: &BTreeMap<ProjectKey, ProjectPlanning>,
        lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
        repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
        limits: &crate::CoreLimits,
    ) -> Result<Self> {
        Self::from_decoded_authority(
            &projection::DecodedLifecycle::new(domain)?,
            projects,
            lifecycles,
            repositories,
            limits,
        )
    }

    pub(super) fn from_decoded_authority(
        decoded: &projection::DecodedLifecycle<'_>,
        projects: &BTreeMap<ProjectKey, ProjectPlanning>,
        lifecycles: &BTreeMap<ProjectKey, LifecycleState>,
        repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
        limits: &crate::CoreLimits,
    ) -> Result<Self> {
        use crate::program::coordination;

        if projects.keys().ne(lifecycles.keys()) {
            return Err(corrupt(
                "planning and lifecycle projections have different project identities",
            ));
        }
        decoded.validate_basis_history_sources(repositories)?;
        validate_repository_spans(decoded, lifecycles, repositories)?;
        let mut inputs = Self {
            basis: MachineSourceBasis::from_bytes(&[]),
            candidates: BTreeSet::new(),
            candidate_bases: BTreeSet::new(),
            candidate_basis_complete: BTreeSet::new(),
            candidate_effects: BTreeSet::new(),
            lifecycle_facts: BTreeMap::new(),
        };
        for (key, planning) in projects {
            for basis in planning.persisted_source_bases() {
                validate_historical_source_basis(repositories, key.workspace(), basis)?;
            }
            let accepted_selection = planning.accepted_selection().collect::<Vec<_>>();
            if let Some(candidate) = planning.candidate() {
                let candidate_key = candidate_key(key, candidate.reference());
                inputs
                    .candidates
                    .insert(coordination::candidate_declared::Row {
                        candidate: candidate_key.clone(),
                        project: machine_project_key(key),
                    });
                inputs.candidate_basis_complete.insert(
                    coordination::candidate_basis_complete::Row {
                        candidate: candidate_key.clone(),
                    },
                );
                if let Some(basis) = candidate.basis() {
                    inputs
                        .candidate_bases
                        .insert(coordination::candidate_basis::Row {
                            candidate: candidate_key.clone(),
                            path: crate::lifecycle::machine_planning_revision_key(key),
                            revision: u64::from(basis.get()),
                        });
                }
                let impact_universe = accepted_selection
                    .iter()
                    .map(|(path, _)| *path)
                    .chain(candidate.selection().map(|(path, _)| path))
                    .collect::<BTreeSet<_>>();
                let affected = planning
                    .candidate_semantic_impact()?
                    .expect("candidate impact exists while candidate is present");
                let affected = affected.into_iter().collect::<Vec<_>>();
                for overlap in expanded_candidate_impact(&affected, &impact_universe) {
                    inputs
                        .candidate_effects
                        .insert(coordination::candidate_affects::Row {
                            candidate: candidate_key.clone(),
                            path: crate::lifecycle::machine_selected_path_key(key, overlap),
                        });
                }
            }
            let lifecycle = lifecycles
                .get(key)
                .expect("matching lifecycle key was checked above");
            for basis in lifecycle.persisted_source_bases() {
                validate_historical_source_basis(repositories, key.workspace(), basis)?;
            }
            validate_current_lifecycle_scopes(planning, lifecycle)?;
            let mut candidate_packages = planning
                .candidate()
                .into_iter()
                .chain(
                    planning
                        .history()
                        .iter()
                        .map(crate::CandidateHistory::candidate),
                )
                .map(|candidate| (candidate.reference(), candidate.review_package().clone()))
                .collect::<BTreeMap<_, _>>();
            if let Some(baseline) = planning.purge_baseline() {
                for (revision, attempt) in baseline
                    .replay_roots()
                    .iter()
                    .chain(std::iter::once(baseline))
                    .flat_map(crate::planning::PlanningPurgeBaseline::planning_reviews)
                {
                    let record = lifecycle
                        .role_attempts()
                        .find(|record| record.assignment().attempt() == *attempt)
                        .ok_or_else(|| {
                            corrupt("purge-baseline planning review lacks its retained execution")
                        })?;
                    let crate::AssignmentEvidence::Candidate(evidence) =
                        record.assignment().evidence()
                    else {
                        return Err(corrupt(
                            "purge-baseline planning review lacks candidate evidence",
                        ));
                    };
                    let candidate = crate::CandidateReference::new(key.project(), *revision);
                    if evidence.candidate() != candidate
                        || record.assignment().target() != crate::ActionTarget::Candidate(candidate)
                    {
                        return Err(corrupt(
                            "purge-baseline planning review identity and assignment disagree",
                        ));
                    }
                    if candidate_packages
                        .insert(candidate, evidence.package().clone())
                        .is_some_and(|existing| existing != *evidence.package())
                    {
                        return Err(corrupt("purge-baseline planning review packages disagree"));
                    }
                }
            }
            let immutable_revisions = planning
                .immutable_document_revisions()
                .collect::<BTreeSet<_>>();
            match lifecycle_context_for(key, planning, lifecycle, repositories, limits)? {
                Some(context) => {
                    lifecycle.validate_against_context(
                        key,
                        &context,
                        &candidate_packages,
                        &immutable_revisions,
                        limits,
                    )?;
                    inputs
                        .lifecycle_facts
                        .insert(key.clone(), lifecycle.machine_facts(key, &context)?);
                }
                None if lifecycle == &LifecycleState::new(key.project()) => {}
                None => {
                    let context =
                        LifecycleContext::history_only(key.project(), Vec::new(), limits)?;
                    lifecycle.validate_against_context(
                        key,
                        &context,
                        &candidate_packages,
                        &immutable_revisions,
                        limits,
                    )?;
                    inputs
                        .lifecycle_facts
                        .insert(key.clone(), lifecycle.machine_facts(key, &context)?);
                }
            }
        }
        let mut basis = Vec::new();
        frame_machine_relation::<coordination::candidate_declared::Relation>(
            &mut basis,
            &inputs.candidates,
        );
        frame_machine_relation::<coordination::candidate_basis::Relation>(
            &mut basis,
            &inputs.candidate_bases,
        );
        frame_machine_relation::<coordination::candidate_basis_complete::Relation>(
            &mut basis,
            &inputs.candidate_basis_complete,
        );
        frame_machine_relation::<coordination::candidate_affects::Relation>(
            &mut basis,
            &inputs.candidate_effects,
        );
        for facts in inputs.lifecycle_facts.values() {
            facts.append_canonical_frame(&mut basis);
        }
        inputs.basis = MachineSourceBasis::from_bytes(&basis);
        Ok(inputs)
    }

    pub(super) fn machine(&self) -> Result<crate::program::coordination::Machine> {
        use crate::program::coordination;

        let mut snapshot = coordination::Snapshot::new(self.basis);
        for row in &self.candidates {
            snapshot.insert::<coordination::candidate_declared::Relation>(row.clone());
        }
        for row in &self.candidate_bases {
            snapshot.insert::<coordination::candidate_basis::Relation>(row.clone());
        }
        for row in &self.candidate_basis_complete {
            snapshot.insert::<coordination::candidate_basis_complete::Relation>(row.clone());
        }
        for row in &self.candidate_effects {
            snapshot.insert::<coordination::candidate_affects::Relation>(row.clone());
        }
        for facts in self.lifecycle_facts.values() {
            facts.insert_into(&mut snapshot);
        }
        let machine = coordination::Machine::from_snapshot(snapshot).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Derive,
                "compiled coordination rules rejected authoritative planning",
                error,
            )
        })?;
        validate_machine(&machine)?;
        Ok(machine)
    }

    pub(super) fn delta_from(&self, previous: &Self) -> crate::program::coordination::Delta {
        use crate::program::coordination;

        let mut delta = coordination::Delta::between(previous.basis, self.basis);
        apply_set_delta::<coordination::candidate_declared::Relation>(
            &mut delta,
            &previous.candidates,
            &self.candidates,
        );
        apply_set_delta::<coordination::candidate_basis::Relation>(
            &mut delta,
            &previous.candidate_bases,
            &self.candidate_bases,
        );
        apply_set_delta::<coordination::candidate_basis_complete::Relation>(
            &mut delta,
            &previous.candidate_basis_complete,
            &self.candidate_basis_complete,
        );
        apply_set_delta::<coordination::candidate_affects::Relation>(
            &mut delta,
            &previous.candidate_effects,
            &self.candidate_effects,
        );
        for key in previous
            .lifecycle_facts
            .keys()
            .chain(self.lifecycle_facts.keys())
            .collect::<BTreeSet<_>>()
        {
            crate::lifecycle::LifecycleMachineFacts::apply_optional_delta(
                previous.lifecycle_facts.get(key),
                self.lifecycle_facts.get(key),
                &mut delta,
            );
        }
        delta
    }
}

pub(super) fn expanded_candidate_impact(
    affected: &[crate::PlanningPath],
    selected_paths: &BTreeSet<crate::PlanningPath>,
) -> BTreeSet<crate::PlanningPath> {
    selected_paths
        .iter()
        .copied()
        .filter(|selected| {
            affected.iter().copied().any(|changed| {
                *selected == changed
                    || selected.is_descendant_of(changed)
                    || changed.is_descendant_of(*selected)
            })
        })
        .collect()
}

pub(super) fn frame_machine_relation<R>(basis: &mut Vec<u8>, rows: &BTreeSet<R::Row>)
where
    R: pisct_state_machine::InputRelation<Program = crate::program::coordination::Program>,
    R::Row: Clone + Ord,
{
    use pisct_state_machine::{StateRow, Value};

    basis.extend_from_slice(&R::ID.value().to_be_bytes());
    basis.extend_from_slice(&(rows.len() as u64).to_be_bytes());
    for row in rows {
        let encoded = Value::Tuple(row.clone().into_values()).encode();
        basis.extend_from_slice(&(encoded.len() as u64).to_be_bytes());
        basis.extend_from_slice(&encoded);
    }
}

pub(super) fn apply_set_delta<R>(
    delta: &mut crate::program::coordination::Delta,
    previous: &BTreeSet<R::Row>,
    next: &BTreeSet<R::Row>,
) where
    R: pisct_state_machine::InputRelation<Program = crate::program::coordination::Program>,
    R::Row: Clone + Ord,
{
    for row in previous.difference(next) {
        delta.retract::<R>(row.clone());
    }
    for row in next.difference(previous) {
        delta.insert::<R>(row.clone());
    }
}

pub(super) fn validate_machine(machine: &crate::program::coordination::Machine) -> Result<()> {
    use crate::program::coordination;
    if !machine
        .query::<coordination::invalid_action_cycle::Relation>(
            &coordination::invalid_action_cycle::Pattern::default(),
        )
        .map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Derive,
                "compiled workflow-cycle query failed",
                error,
            )
        })?
        .is_empty()
    {
        return Err(CoreError::message(
            ErrorKind::InvalidTransition,
            Phase::Derive,
            "proposed coordination state contains a workflow cycle",
        ));
    }
    Ok(())
}

pub(super) fn machine_project_key(key: &ProjectKey) -> crate::program::coordination::ProjectKey {
    crate::program::coordination::ProjectKey(format!("{}/{}", key.workspace(), key.project()))
}

pub(super) fn candidate_key(
    key: &ProjectKey,
    candidate: CandidateReference,
) -> crate::program::coordination::CandidateKey {
    crate::program::coordination::CandidateKey(format!(
        "{}/{}/V{:02}",
        key.workspace(),
        candidate.project(),
        candidate.revision().get()
    ))
}
