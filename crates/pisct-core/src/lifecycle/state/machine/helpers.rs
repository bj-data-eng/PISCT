use super::*;
use super::{facts::*, keys::*};
use crate::lifecycle::{
    context::effective_source_planes,
    state::dispatch::{resolution_closure_targets, selected_resolution_targets},
};

pub(in crate::lifecycle) fn machine_impact_key(
    project: &crate::ProjectKey,
    path: PlanningPath,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!("{}/planning-impact/{path}", project.workspace()))
}

pub(in crate::lifecycle) fn insert_selected_authority_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    basis: &LifecycleBasisAuthority,
    current_source: &SourceBasis,
) {
    use crate::program::coordination as c;
    for (kind, value) in [
        ("check", basis.check_policy().as_str()),
        ("toolchain", basis.toolchain().as_str()),
        ("configuration", basis.configuration().as_str()),
    ] {
        facts.selected_revision.insert(c::selected_revision::Row {
            path: machine_basis_key(project, kind, value),
            revision: 1,
        });
    }
    let (implementation_source, finalization_source) =
        effective_source_planes(basis, current_source);
    for source in implementation_source.revisions() {
        facts.selected_revision.insert(c::selected_revision::Row {
            path: machine_source_scope_key(project, "implementation", source.scope()),
            revision: source.repository_revision().get(),
        });
    }
    if let Some(finalization_source) = finalization_source {
        for source in finalization_source.revisions() {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_source_scope_key(project, "finalization", source.scope()),
                revision: source.repository_revision().get(),
            });
        }
    }
}

pub(in crate::lifecycle) fn evidence_basis_rows(
    project: &crate::ProjectKey,
    target: ActionTarget,
    basis: &EvidenceBasis,
    include_source: bool,
) -> Vec<(crate::program::coordination::PathKey, u64)> {
    // Contextual ancestor and prerequisite revisions remain frozen in the
    // assignment package so reviewers can address them, but they are not all
    // staleness joins. Currentness is owned by the exact target revision plus
    // its path-scoped planning-impact generation. This preserves an unrelated
    // sibling through affected-only replanning while invalidating every
    // aggregate whose scope overlaps the change.
    let target_revision = target.revision();
    let mut rows = vec![(
        machine_revision_key(project, target_revision, false),
        u64::from(target_revision.version().get()),
    )];
    rows.push((
        machine_impact_key(project, target.revision().path()),
        u64::from(basis.target_impact_generation().get()),
    ));
    rows.extend([
        (
            machine_basis_key(project, "check", basis.check_policy().as_str()),
            1,
        ),
        (
            machine_basis_key(project, "toolchain", basis.toolchain().as_str()),
            1,
        ),
        (
            machine_basis_key(project, "configuration", basis.configuration().as_str()),
            1,
        ),
    ]);
    if include_source {
        rows.extend(
            basis
                .implementation_source()
                .revisions()
                .iter()
                .map(|source| {
                    (
                        machine_source_scope_key(project, "implementation", source.scope()),
                        source.repository_revision().get(),
                    )
                }),
        );
        if let Some(source) = basis.finalization_source() {
            rows.extend(source.revisions().iter().map(|source| {
                (
                    machine_source_scope_key(project, "finalization", source.scope()),
                    source.repository_revision().get(),
                )
            }));
        }
    }
    rows.sort();
    rows.dedup();
    rows
}

pub(in crate::lifecycle) fn insert_action_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    instance: &crate::program::coordination::InstanceKey,
    target: ActionTarget,
    basis: &EvidenceBasis,
    include_source: bool,
) {
    use crate::program::coordination as c;
    for (path, revision) in evidence_basis_rows(project, target, basis, include_source) {
        facts.action_basis.insert(c::action_basis::Row {
            instance: instance.clone(),
            path,
            revision,
        });
    }
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
}

pub(in crate::lifecycle) fn insert_attempt_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    attempt: &crate::program::coordination::AttemptKey,
    target: ActionTarget,
    basis: &EvidenceBasis,
) {
    use crate::program::coordination as c;
    for (path, revision) in evidence_basis_rows(project, target, basis, true) {
        facts.attempt_basis.insert(c::attempt_basis::Row {
            attempt: attempt.clone(),
            path,
            revision,
        });
    }
    facts
        .attempt_basis_complete
        .insert(c::attempt_basis_complete::Row {
            attempt: attempt.clone(),
        });
}

pub(in crate::lifecycle) fn target_matches_spec(kind: TargetKind, target: ActionTarget) -> bool {
    match target {
        ActionTarget::Candidate(_) => kind == TargetKind::Candidate,
        ActionTarget::Finding(_) => kind == TargetKind::Finding,
        ActionTarget::Revision(revision) => kind.matches(revision.path().kind()),
    }
}

pub(in crate::lifecycle) fn target_is_nonvacuous(
    context: &LifecycleContext,
    revision: RevisionPath,
) -> bool {
    let child_kind = match revision.path().kind() {
        EntityKind::Project => EntityKind::Initiative,
        EntityKind::Initiative => EntityKind::Sequence,
        EntityKind::Sequence => EntityKind::Cycle,
        EntityKind::Cycle => EntityKind::Task,
        EntityKind::Task => return true,
    };
    let children = context
        .selected()
        .iter()
        .copied()
        .filter(|candidate| {
            candidate.path().kind() == child_kind
                && candidate.path().parent() == Some(revision.path())
        })
        .collect::<Vec<_>>();
    !children.is_empty()
        && children
            .into_iter()
            .all(|child| target_is_nonvacuous(context, child))
}

pub(in crate::lifecycle) fn effect_record_basis(record: &EffectRecord) -> &EvidenceBasis {
    record
        .submission()
        .and_then(EffectSubmission::result)
        .map_or(record.assignment().evidence().basis(), EffectResult::basis)
}

pub(in crate::lifecycle) fn role_record_basis(
    record: &RoleAttemptRecord,
) -> Option<&EvidenceBasis> {
    match record.submission() {
        Some(RoleSubmission::Implementation(outcome))
            if outcome.status() == ImplementationStatus::Completed =>
        {
            outcome.verification().map(VerificationEvidence::basis)
        }
        Some(
            RoleSubmission::Implementation(_)
            | RoleSubmission::Review(_)
            | RoleSubmission::ArchitecturalReview(_)
            | RoleSubmission::Adjudication(_)
            | RoleSubmission::Returned(_),
        )
        | None => record.assignment().evidence().basis(),
    }
}

pub(in crate::lifecycle) fn lifecycle_source_matches_current(
    authority: &LifecycleBasisAuthority,
    current: &SourceBasis,
) -> bool {
    authority.finalization_source().map_or_else(
        || authority.implementation_source() == current,
        |finalization| finalization == current,
    )
}

pub(in crate::lifecycle) fn evidence_source_matches_current(
    authority: &LifecycleBasisAuthority,
    current: &SourceBasis,
    evidence: &EvidenceBasis,
) -> bool {
    let (implementation, finalization) = effective_source_planes(authority, current);
    implementation.covers(evidence.implementation_source())
        && evidence
            .finalization_source()
            .is_none_or(|required| finalization.is_some_and(|selected| selected.covers(required)))
}

pub(in crate::lifecycle) fn source_currentness_required(
    lifecycle_source_is_current: bool,
    consumed_instances: &BTreeSet<crate::program::coordination::InstanceKey>,
    instance: &crate::program::coordination::InstanceKey,
) -> bool {
    !lifecycle_source_is_current || !consumed_instances.contains(instance)
}

pub(in crate::lifecycle) fn action_instance_is_current(
    current_instances: &BTreeMap<
        (ActionKind, ActionTarget),
        crate::program::coordination::InstanceKey,
    >,
    pair: &(ActionKind, ActionTarget),
    instance: &crate::program::coordination::InstanceKey,
) -> bool {
    current_instances.get(pair) == Some(instance)
}

pub(crate) fn role_submission_claims(
    contract: CompletionContractReference,
    submission: Option<&RoleSubmission>,
) -> Result<Option<CompletionClaims>> {
    submission
        .map(|submission| contract.project(CompletionSubmission::Role(submission)))
        .transpose()
}

pub(crate) fn effect_submission_claims(
    contract: CompletionContractReference,
    submission: Option<&EffectSubmission>,
) -> Result<Option<CompletionClaims>> {
    submission
        .map(|submission| contract.project(CompletionSubmission::ManagedEffect(submission)))
        .transpose()
}

pub(crate) fn role_record_claims(record: &RoleAttemptRecord) -> Result<Option<CompletionClaims>> {
    role_submission_claims(
        record.assignment().completion_contract(),
        record.submission(),
    )
}

pub(crate) fn effect_record_claims(record: &EffectRecord) -> Result<Option<CompletionClaims>> {
    effect_submission_claims(
        record.assignment().completion_contract(),
        record.submission(),
    )
}

pub(crate) fn role_submission_semantically_accepted(
    contract: CompletionContractReference,
    submission: Option<&RoleSubmission>,
) -> Result<bool> {
    Ok(role_submission_claims(contract, submission)?.is_some_and(|claims| claims.accepted()))
}

pub(crate) fn effect_submission_semantically_accepted(
    contract: CompletionContractReference,
    submission: Option<&EffectSubmission>,
) -> Result<bool> {
    Ok(effect_submission_claims(contract, submission)?.is_some_and(|claims| claims.accepted()))
}

pub(in crate::lifecycle) fn declaration_rework_entry(
    review_action: ActionKind,
    subject: RevisionPath,
) -> Result<ActionKind> {
    let source = action_spec(review_action)
        .ok_or_else(|| invalid_transition(Phase::Derive, "finding source action is not active"))?;
    let action = source
        .rework_action_for(subject.path().kind())
        .ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "finding source action has no declared same-version route for the subject kind",
            )
        })?;
    let rework = action_spec(action).ok_or_else(|| {
        invalid_transition(
            Phase::Derive,
            "declared same-version rework action is not active",
        )
    })?;
    if rework.assignment_basis() != AssignmentBasisMode::Lifecycle
        || !rework.target().matches(subject.path().kind())
    {
        return Err(invalid_transition(
            Phase::Derive,
            "finding subject is incompatible with its declared rework action",
        ));
    }
    Ok(action)
}

pub(in crate::lifecycle) fn machine_finding_key(
    project: &crate::ProjectKey,
    finding: FindingReference,
) -> crate::program::coordination::FindingKey {
    crate::program::coordination::FindingKey(format!(
        "{}/finding/{}/F{:02}",
        project.workspace(),
        finding.review(),
        finding.number().get()
    ))
}

pub(in crate::lifecycle) fn project_resolutions(
    state: &LifecycleState,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    findings: &BTreeMap<FindingReference, Finding>,
    facts: &mut LifecycleMachineFacts,
) -> Result<()> {
    use crate::program::coordination as c;
    for resolution in state.resolutions.values() {
        if !findings.contains_key(&resolution.finding()) {
            return Err(corrupt("resolution references a missing lifecycle finding"));
        }
        let origin = state
            .role_attempts
            .get(&resolution.finding().review())
            .ok_or_else(|| corrupt("resolution origin role attempt is missing"))?;
        if !state.finding_is_actionable(resolution.finding())? {
            // Retired provider evidence and its resolution remain historical,
            // but cannot contribute current lifecycle authority.
            continue;
        }
        let spec = action_spec(origin.assignment().action())
            .expect("an actionable finding has an active origin action");
        let finding = machine_finding_key(project, resolution.finding());
        facts
            .resolution_declared
            .insert(c::resolution_declared::Row {
                finding: finding.clone(),
            });
        if resolution.kind() == ResolutionKind::SameVersionRetry {
            for retry in state.role_attempts.values().filter(|record| {
                record
                    .assignment()
                    .evidence()
                    .rework_findings()
                    .contains(&resolution.finding())
            }) {
                let instance = facts
                    .role_instances
                    .get(&retry.assignment().attempt())
                    .ok_or_else(|| corrupt("candidate retry action instance is missing"))?;
                facts
                    .resolution_retry_instance
                    .insert(c::resolution_retry_instance::Row {
                        finding: finding.clone(),
                        instance: instance.clone(),
                    });
            }
            for retry in state.effects.values().filter(|record| {
                record
                    .assignment()
                    .evidence()
                    .rework_findings()
                    .contains(&resolution.finding())
            }) {
                let instance = facts
                    .effect_instances
                    .get(&retry.assignment().checkout())
                    .ok_or_else(|| corrupt("effect retry action instance is missing"))?;
                facts
                    .resolution_retry_instance
                    .insert(c::resolution_retry_instance::Row {
                        finding: finding.clone(),
                        instance: instance.clone(),
                    });
            }
            continue;
        }
        facts
            .resolution_waits_for_target
            .insert(c::resolution_waits_for_target::Row {
                finding: finding.clone(),
            });
        let closure = match spec.resolution() {
            ResolutionPolicy::Findings { closure, .. } => Some(closure),
            ResolutionPolicy::None | ResolutionPolicy::Adjudication => None,
        }
        .ok_or_else(|| corrupt("finding origin lacks its frozen resolution policy"))?;
        let bound_in = resolution
            .bound_in()
            .ok_or_else(|| corrupt("finding resolution lacks its planning-revision binding"))?;
        for frozen_target in resolution.targets() {
            for target in
                selected_resolution_targets(context, *frozen_target, bound_in).map_err(|_| {
                    corrupt("resolution target lacks a current selected lineage successor")
                })?
            {
                let target_closure = closure
                    .closure_for(target.path().kind())
                    .ok_or_else(|| corrupt("resolution target kind is not declared"))?;
                for closure_target in resolution_closure_targets(context, target, target_closure)
                    .map_err(|_| {
                        corrupt("resolution target lacks its declaration-required closure target")
                    })?
                {
                    facts.resolution_target.insert(c::resolution_target::Row {
                        finding: finding.clone(),
                        target: machine_target_key(project, ActionTarget::Revision(closure_target)),
                    });
                }
            }
        }
    }
    Ok(())
}

pub(in crate::lifecycle) fn machine_query_error(
    operation: &'static str,
    error: impl std::error::Error + Send + Sync + 'static,
) -> CoreError {
    CoreError::with_source(
        ErrorKind::CorruptState,
        Phase::Derive,
        format!("compiled lifecycle {operation} query failed"),
        error,
    )
}

pub(in crate::lifecycle) fn machine_attempt_is_current(
    machine: &crate::program::coordination::Machine,
    project: &crate::ProjectKey,
    attempt: RoleAttemptPath,
) -> Result<bool> {
    let attempt_key =
        crate::program::coordination::AttemptKey(machine_attempt_key(project, attempt));
    Ok(machine
        .query::<crate::program::coordination::attempt_current::Relation>(
            &crate::program::coordination::attempt_current::Pattern::default(),
        )
        .map_err(|error| machine_query_error("attempt-currentness", error))?
        .iter()
        .any(|row| row.attempt == attempt_key))
}
