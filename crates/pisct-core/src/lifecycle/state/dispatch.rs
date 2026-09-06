use super::machine::helpers::*;
use super::*;
use crate::lifecycle::{
    assignment::validate_exact_assignment_spans,
    context::{assignment_source_planes, validate_terminal_observation},
};

#[cfg(test)]
use crate::lifecycle::{
    context::validate_effect_observation, outcome::validate_effect_result_for_contract,
};

impl LifecycleState {
    pub(in crate::lifecycle) fn validate_context(&self, context: &LifecycleContext) -> Result<()> {
        if context.project() != self.project {
            return Err(invalid(
                Phase::Derive,
                "lifecycle context belongs to a different project",
            ));
        }
        Ok(())
    }

    pub(in crate::lifecycle) fn validate_next_role_attempt(
        &self,
        context: &LifecycleContext,
        attempt: RoleAttemptPath,
    ) -> Result<()> {
        let expected = self.next_role_attempt(context, attempt.revision(), attempt.role())?;
        if attempt.attempt() != expected {
            return Err(stale(
                Phase::Attempt,
                "role attempt is not the exact next role-local identity",
            ));
        }
        Ok(())
    }

    /// Shared allocator observation for checkout validation and read-only offers.
    pub(crate) fn next_role_attempt(
        &self,
        context: &LifecycleContext,
        revision: RevisionPath,
        role: RoleKind,
    ) -> Result<AttemptNumber> {
        self.validate_context(context)?;
        let last = self
            .role_attempts
            .keys()
            .copied()
            .chain(context.occupied_attempts().iter().copied())
            .filter(|candidate| candidate.revision() == revision && candidate.role() == role)
            .map(RoleAttemptPath::attempt)
            .max();
        match last {
            Some(last) => last.checked_next().ok_or_else(|| {
                CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Attempt,
                    "role-attempt number space is exhausted",
                )
            }),
            None => Ok(AttemptNumber::INITIAL),
        }
    }

    #[cfg(test)]
    pub(in crate::lifecycle) fn validate_next_effect_attempt(
        &self,
        checkout: EffectCheckout,
    ) -> Result<()> {
        let last = self
            .effects
            .keys()
            .copied()
            .filter(|candidate| {
                candidate.target() == checkout.target() && candidate.action() == checkout.action()
            })
            .map(EffectCheckout::attempt)
            .max();
        let expected = match last {
            Some(last) => last.checked_next().ok_or_else(|| {
                CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Effect,
                    "effect-attempt number space is exhausted",
                )
            })?,
            None => crate::EffectAttemptNumber::INITIAL,
        };
        if checkout.attempt() != expected {
            return Err(stale(
                Phase::Effect,
                "effect checkout is not the exact next effect identity",
            ));
        }
        Ok(())
    }

    pub(in crate::lifecycle) fn authority_from_machine(
        &self,
        _project: &crate::ProjectKey,
        facts: &LifecycleMachineFacts,
        machine: &crate::program::coordination::Machine,
        action: ActionKind,
        target: ActionTarget,
    ) -> Result<ActionAuthority> {
        let spec = action_spec(action).ok_or_else(|| {
            invalid_transition(Phase::Derive, "requested lifecycle action is not active")
        })?;
        validate_target(spec.target(), target)?;
        let instance = facts.current_instance(action, target).ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "requested target has no current declared action instance",
            )
        })?;
        let blockers = machine
            .query::<crate::program::coordination::action_blocker::Relation>(
                &crate::program::coordination::action_blocker::Pattern::default(),
            )
            .map_err(|error| machine_query_error("action-blocker", error))?
            .iter()
            .filter(|row| row.instance == *instance)
            .map(|row| lifecycle_blocker_from_key(&row.blocker.0))
            .collect::<Result<BTreeSet<_>>>()?;
        ActionAuthority::new(
            action,
            target,
            spec.executor(),
            spec.verification(),
            blockers.into_iter().collect::<Vec<_>>(),
        )
    }

    pub(crate) fn authority(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: ActionTarget,
    ) -> Result<ActionAuthority> {
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        if let Some(authority) = self
            .return_only_authorities(&facts, &machine)?
            .remove(&(action, target))
        {
            return Ok(authority);
        }
        self.authority_from_machine(project, &facts, &machine, action, target)
    }

    pub(crate) fn authorities(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
    ) -> Result<Vec<ActionAuthority>> {
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        let findings = self.actionable_findings()?;
        let mut authorities = Vec::new();
        let mut return_only = self.return_only_authorities(&facts, &machine)?;
        for spec in declaration() {
            let targets = match spec.target() {
                TargetKind::Candidate => context
                    .candidate()
                    .map(|candidate| vec![ActionTarget::Candidate(candidate.candidate())])
                    .unwrap_or_default(),
                TargetKind::Finding => findings
                    .keys()
                    .copied()
                    .map(ActionTarget::Finding)
                    .collect(),
                kind => context
                    .selected()
                    .iter()
                    .copied()
                    .filter(|revision| kind.matches(revision.path().kind()))
                    .map(ActionTarget::Revision)
                    .collect(),
            };
            for target in targets {
                if let Some(authority) = return_only.remove(&(spec.action(), target)) {
                    authorities.push(authority);
                } else {
                    authorities.push(self.authority_from_machine(
                        project,
                        &facts,
                        &machine,
                        spec.action(),
                        target,
                    )?);
                }
            }
        }
        authorities.extend(return_only.into_values());
        authorities.sort_by_key(ActionAuthority::canonical_sort_key);
        Ok(authorities)
    }

    fn return_only_authorities(
        &self,
        facts: &LifecycleMachineFacts,
        machine: &crate::program::coordination::Machine,
    ) -> Result<BTreeMap<(ActionKind, ActionTarget), ActionAuthority>> {
        let mut authorities = BTreeMap::new();
        for record in self
            .role_attempts
            .values()
            .filter(|record| record.is_live())
        {
            if record.assignment().contract_is_current() {
                continue;
            }
            let instance = facts
                .role_instances
                .get(&record.assignment().attempt())
                .ok_or_else(|| corrupt("live historical role lacks its derived instance"))?;
            require_return_only_blocker(machine, instance)?;
            let key = (record.assignment().action(), record.assignment().target());
            let authority = ActionAuthority::return_only(
                record.assignment().action(),
                record.assignment().target(),
                record.assignment().completion_contract(),
                record.assignment().target_kind(),
            )?;
            if authorities.insert(key, authority).is_some() {
                return Err(corrupt(
                    "multiple live historical executions own one action target",
                ));
            }
        }
        for record in self
            .effects
            .values()
            .filter(|record| record.is_live() && !record.assignment().contract_is_current())
        {
            let target = ActionTarget::Revision(record.assignment().checkout().target());
            let key = (record.assignment().action(), target);
            let instance = facts
                .effect_instances
                .get(&record.assignment().checkout())
                .ok_or_else(|| corrupt("live historical effect lacks its derived instance"))?;
            require_return_only_blocker(machine, instance)?;
            let authority = ActionAuthority::return_only(
                record.assignment().action(),
                target,
                record.assignment().completion_contract(),
                record.assignment().target_kind(),
            )?;
            if authorities.insert(key, authority).is_some() {
                return Err(corrupt(
                    "multiple live historical executions own one action target",
                ));
            }
        }
        Ok(authorities)
    }

    pub(in crate::lifecycle) fn derive_assignment_evidence(
        &self,
        facts: &LifecycleMachineFacts,
        context: &LifecycleContext,
        action: ActionKind,
        target: ActionTarget,
        limits: &CoreLimits,
    ) -> Result<AssignmentEvidence> {
        let spec = action_spec(action).ok_or_else(|| {
            invalid_transition(Phase::Attempt, "requested lifecycle action is not active")
        })?;
        let instance = facts.current_instance(action, target).ok_or_else(|| {
            invalid_transition(Phase::Attempt, "current action instance is unavailable")
        })?;
        match spec.assignment_basis() {
            AssignmentBasisMode::CandidatePackage => {
                let ActionTarget::Candidate(candidate) = target else {
                    return Err(corrupt(
                        "candidate-package declaration has a non-candidate target",
                    ));
                };
                let package = context
                    .candidate()
                    .filter(|current| current.candidate() == candidate)
                    .map(CandidateLifecycleContext::package)
                    .ok_or_else(|| {
                        invalid_transition(
                            Phase::Attempt,
                            "exact current planning-review package is unavailable",
                        )
                    })?;
                let rework_findings = facts
                    .rework_findings
                    .get(instance)
                    .map_or_else(Vec::new, |findings| findings.to_vec());
                Ok(AssignmentEvidence::Candidate(
                    CandidateAssignmentEvidence::new(package.clone(), rework_findings)?,
                ))
            }
            AssignmentBasisMode::Lifecycle => {
                let authority = self.basis().ok_or_else(|| {
                    invalid_transition(
                        Phase::Attempt,
                        "lifecycle basis must be established before this action",
                    )
                })?;
                let revisions = facts.required_revisions(instance).ok_or_else(|| {
                    invalid_transition(
                        Phase::Attempt,
                        "complete required revision evidence is unavailable",
                    )
                })?;
                let mut prerequisites = facts
                    .action_prerequisite
                    .iter()
                    .filter(|row| row.instance == *instance)
                    .map(|row| {
                        facts.owner(&row.predecessor).ok_or_else(|| {
                            invalid_transition(
                                Phase::Attempt,
                                "a required predecessor has no accepted exact owner",
                            )
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                prerequisites.sort_unstable();
                prerequisites.dedup();
                let reviewed_spans = self.implementation_attempt_closure(&prerequisites, limits)?;
                let mut target_scopes = Vec::new();
                for revision in revisions {
                    target_scopes.extend(
                        context
                            .git_scopes_for(revision.path())
                            .ok_or_else(|| {
                                invalid_transition(
                                    Phase::Attempt,
                                    "required authored Git scopes are unavailable",
                                )
                            })?
                            .iter()
                            .cloned(),
                    );
                }
                target_scopes.sort();
                let (implementation_authority, finalization_authority) =
                    assignment_source_planes(authority, context.current_source_basis());
                let implementation_source = implementation_authority
                    .subset(&target_scopes)
                    .map_err(|_| {
                        invalid_transition(
                            Phase::Attempt,
                            "current repository authority is incomplete for the target Git scopes",
                        )
                    })?;
                let finalization_source = finalization_authority
                    .map(|source| source.subset(&target_scopes))
                    .transpose()
                    .map_err(|_| {
                        invalid_transition(
                            Phase::Attempt,
                            "current finalization authority is incomplete for the target Git scopes",
                        )
                    })?;
                let basis = EvidenceBasis::new(
                    revisions.to_vec(),
                    context
                        .impact_generation(target.revision().path())
                        .ok_or_else(|| {
                            invalid_transition(
                                Phase::Attempt,
                                "target planning-impact generation is unavailable",
                            )
                        })?,
                    authority.check_policy().clone(),
                    authority.toolchain().clone(),
                    authority.configuration().clone(),
                    implementation_source,
                    finalization_source,
                )?;
                let rework_findings = facts
                    .rework_findings
                    .get(instance)
                    .map_or_else(Vec::new, |findings| findings.to_vec());
                let package = EvidencePackage::with_metadata(
                    basis,
                    prerequisites,
                    Vec::new(),
                    rework_findings,
                    Vec::new(),
                    reviewed_spans,
                )?;
                package.validate_limits(limits)?;
                Ok(AssignmentEvidence::Lifecycle(package))
            }
            AssignmentBasisMode::SourceReview => {
                let ActionTarget::Finding(finding) = target else {
                    return Err(corrupt(
                        "source-review declaration has a non-finding target",
                    ));
                };
                let source = self.role_attempts.get(&finding.review()).ok_or_else(|| {
                    invalid_transition(
                        Phase::Attempt,
                        "adjudication source review attempt is unavailable",
                    )
                })?;
                if !self.finding_is_actionable(finding)? {
                    return Err(invalid_transition(
                        Phase::Attempt,
                        "adjudication finding evidence is unavailable",
                    ));
                }
                let owner = PrerequisiteEvidence::from_role_assignment(source.assignment())?;
                let source_submission = source.submission().cloned().ok_or_else(|| {
                    invalid_transition(
                        Phase::Attempt,
                        "adjudication source review has not returned",
                    )
                })?;
                let source_contract = source
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("source-review completion contract is unsupported"))?;
                Ok(AssignmentEvidence::SourceReview(
                    SourceReviewAssignmentEvidence::from_frozen_completion(
                        owner,
                        source.assignment().evidence().clone(),
                        source_submission,
                        finding,
                        source_contract,
                    )?,
                ))
            }
        }
    }

    pub(crate) fn prepare_role_assignment(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: ActionTarget,
        expected_attempt: AttemptNumber,
        limits: &CoreLimits,
    ) -> Result<PreparedRoleAssignment> {
        self.validate_context(context)?;
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        let authority = self.authority_from_machine(project, &facts, &machine, action, target)?;
        if !authority.is_ready() {
            return Err(invalid_transition(
                Phase::Attempt,
                "compiled lifecycle rules do not grant this role assignment",
            ));
        }
        let role = action_spec(action)
            .and_then(|spec| spec.executor().role())
            .ok_or_else(|| invalid(Phase::Attempt, "requested action is not executed by a role"))?;
        let attempt = RoleAttemptPath::new(target.revision(), role, expected_attempt);
        self.validate_next_role_attempt(context, attempt)?;
        let evidence = self.derive_assignment_evidence(&facts, context, action, target, limits)?;
        Ok(PreparedRoleAssignment {
            attempt,
            action,
            target,
            evidence,
        })
    }

    pub(crate) fn checkout_role_with_spans(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        prepared: PreparedRoleAssignment,
        repository_spans: Vec<RepositorySpanBasis>,
        limits: &CoreLimits,
    ) -> Result<RoleAssignment> {
        let expected = self.prepare_role_assignment(
            project,
            context,
            prepared.action,
            prepared.target,
            prepared.attempt.attempt(),
            limits,
        )?;
        if expected != prepared {
            return Err(invalid_transition(
                Phase::Attempt,
                "prepared role assignment is no longer the machine-authorized next attempt",
            ));
        }
        validate_exact_assignment_spans(
            context,
            prepared.target.revision(),
            prepared.action,
            match &prepared.evidence {
                AssignmentEvidence::Lifecycle(package) => Some(package),
                AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => None,
            },
            &repository_spans,
        )?;
        let evidence = match prepared.evidence {
            AssignmentEvidence::Lifecycle(package) => {
                AssignmentEvidence::Lifecycle(package.with_repository_spans(repository_spans)?)
            }
            evidence @ (AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_))
                if repository_spans.is_empty() =>
            {
                evidence
            }
            AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => {
                return Err(invalid(
                    Phase::Attempt,
                    "candidate and source-review assignments cannot carry physical span bases",
                ));
            }
        };
        let assignment = RoleAssignment::for_action(
            prepared.attempt,
            prepared.action,
            prepared.target,
            evidence,
        )?;
        let mut proposed = self.clone();
        proposed.role_attempts.insert(
            assignment.attempt(),
            RoleAttemptRecord::new(assignment.clone(), None, None)?,
        );
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(assignment)
    }

    #[cfg(test)]
    pub(crate) fn prepare_effect_assignment(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: RevisionPath,
        expected_attempt: crate::EffectAttemptNumber,
        limits: &CoreLimits,
    ) -> Result<PreparedEffectAssignment> {
        self.validate_context(context)?;
        let action_target = ActionTarget::Revision(target);
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        let authority =
            self.authority_from_machine(project, &facts, &machine, action, action_target)?;
        if !authority.is_ready() {
            return Err(invalid_transition(
                Phase::Effect,
                "compiled lifecycle rules do not grant this effect checkout",
            ));
        }
        let checkout = EffectCheckout::new(target, action, expected_attempt)?;
        self.validate_next_effect_attempt(checkout)?;
        let AssignmentEvidence::Lifecycle(evidence) =
            self.derive_assignment_evidence(&facts, context, action, action_target, limits)?
        else {
            return Err(corrupt(
                "external effect declaration cannot use candidate-package evidence",
            ));
        };
        Ok(PreparedEffectAssignment {
            checkout,
            action,
            evidence,
        })
    }

    pub(crate) fn prepare_attestation_assignment(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: ActionTarget,
        limits: &CoreLimits,
    ) -> Result<AttestationAssignment> {
        self.validate_context(context)?;
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        let authority = self.authority_from_machine(project, &facts, &machine, action, target)?;
        if !authority.is_ready() {
            return Err(invalid_transition(
                Phase::Attempt,
                "compiled lifecycle rules do not grant this attestation",
            ));
        }
        let prompt = authority.attestation_prompt().cloned().ok_or_else(|| {
            invalid(
                Phase::Attempt,
                "requested action is not completed by attestation",
            )
        })?;
        let AssignmentEvidence::Lifecycle(evidence) =
            self.derive_assignment_evidence(&facts, context, action, target, limits)?
        else {
            return Err(corrupt(
                "attestation declaration cannot use non-lifecycle evidence",
            ));
        };
        let spec = action_spec(action).ok_or_else(|| {
            invalid_transition(Phase::Attempt, "attestation action is no longer active")
        })?;
        let declared_scopes = context
            .git_scopes_for(target.revision().path())
            .ok_or_else(|| {
                invalid_transition(
                    Phase::Attempt,
                    "attestation target authored Git scopes are unavailable",
                )
            })?
            .to_vec();
        AttestationAssignment::new(
            prompt,
            evidence,
            declared_scopes,
            spec.completion_contract(),
            spec.target(),
        )
    }

    pub(crate) fn submit_attestation(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        reference: ExecutionReference,
        record: AttestationRecord,
        limits: &CoreLimits,
    ) -> Result<AttestationReceipt> {
        let expected = self.prepare_attestation_assignment(
            project,
            context,
            record.assignment().prompt().action(),
            record.assignment().prompt().target(),
            limits,
        )?;
        if expected != *record.assignment()
            || record.receipt().attested_at() != reference.opened_at()
        {
            return Err(invalid_transition(
                Phase::Attempt,
                "attestation no longer matches the exact ready prompt",
            ));
        }
        let receipt = record.receipt().clone();
        let basis_after = record.basis_after().cloned();
        let mut proposed = self.clone();
        proposed.insert_attestation(reference, record)?;
        proposed.apply_terminal_observation(basis_after);
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(receipt)
    }

    #[cfg(test)]
    pub(crate) fn checkout_effect_with_spans(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        prepared: PreparedEffectAssignment,
        repository_spans: Vec<RepositorySpanBasis>,
        limits: &CoreLimits,
    ) -> Result<EffectAssignment> {
        let expected = self.prepare_effect_assignment(
            project,
            context,
            prepared.action,
            prepared.checkout.target(),
            prepared.checkout.attempt(),
            limits,
        )?;
        if expected != prepared {
            return Err(invalid_transition(
                Phase::Effect,
                "prepared effect is no longer the machine-authorized next checkout",
            ));
        }
        validate_exact_assignment_spans(
            context,
            prepared.checkout.target(),
            prepared.action,
            Some(&prepared.evidence),
            &repository_spans,
        )?;
        let assignment = EffectAssignment::new(
            prepared.checkout,
            prepared.evidence.with_repository_spans(repository_spans)?,
        )?;
        let mut proposed = self.clone();
        proposed.effects.insert(
            assignment.checkout(),
            EffectRecord::new(assignment.clone(), None, None)?,
        );
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(assignment)
    }

    pub(in crate::lifecycle) fn validate_role_owner_current(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        record: &RoleAttemptRecord,
    ) -> Result<()> {
        if action_spec(record.assignment().action()).is_none() {
            return Ok(());
        }
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        let instance = facts
            .role_instances
            .get(&record.assignment().attempt())
            .ok_or_else(|| corrupt("live role attempt has no machine instance"))?;
        if facts.current_instance(record.assignment().action(), record.assignment().target())
            != Some(instance)
            || !facts
                .action_checked_out
                .iter()
                .any(|row| row.instance == *instance)
            || !machine_attempt_is_current(&machine, project, record.assignment().attempt())?
        {
            return Err(stale(
                Phase::Attempt,
                "role assignment is no longer the current checked-out instance",
            ));
        }
        Ok(())
    }

    pub(crate) fn submit_role(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        submission: RoleSubmission,
        basis_after: Option<BasisObservation>,
        limits: &CoreLimits,
    ) -> Result<RoleSubmission> {
        self.validate_context(context)?;
        let attempt = submission.attempt();
        let record = self
            .role_attempts
            .get(&attempt)
            .cloned()
            .ok_or_else(|| invalid(Phase::Attempt, "role assignment was not found"))?;
        if !record.is_live() {
            return Err(conflict(
                Phase::Attempt,
                "role assignment already has a terminal return",
            ));
        }
        if !self.role_assignment_is_actionable(record.assignment())?
            && !matches!(submission, RoleSubmission::Returned(_))
        {
            return Err(invalid_transition(
                Phase::Attempt,
                "an action removed from the declaration is return-only",
            ));
        }
        validate_role_submission(record.assignment(), &submission)?;
        let return_only = !role_submission_semantically_accepted(
            record.assignment().completion_contract(),
            Some(&submission),
        )?;
        if return_only {
            if matches!(
                record.assignment().evidence(),
                AssignmentEvidence::Lifecycle(_)
            ) {
                self.validate_recovery_observation(basis_after.as_ref())?;
            }
        } else {
            self.validate_role_owner_current(project, context, &record)?;
        }
        validate_submission_findings(&submission, record.assignment(), context, limits)?;
        validate_terminal_observation(
            record.assignment(),
            Some(&submission),
            basis_after.as_ref(),
        )?;

        let mut proposed = self.clone();
        proposed.role_attempts.insert(
            attempt,
            RoleAttemptRecord::from_completion_contract(
                record.assignment().clone(),
                Some(submission.clone()),
                basis_after.clone(),
                record
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("role completion contract is unsupported"))?,
            )?,
        );
        proposed.apply_terminal_observation(basis_after);
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(submission)
    }

    pub(in crate::lifecycle) fn prerequisite_effect_result(
        &self,
        evidence: PrerequisiteEvidence,
    ) -> Option<&EffectResult> {
        let checkout = evidence.effect_checkout()?;
        self.effects
            .get(&checkout)
            .and_then(EffectRecord::submission)
            .and_then(EffectSubmission::result)
    }

    pub(in crate::lifecycle) fn validate_effect_artifact_chain(
        &self,
        assignment: &EffectAssignment,
        submission: &EffectSubmission,
    ) -> Result<()> {
        assignment
            .completion_contract()
            .resolve()
            .ok_or_else(|| corrupt("effect completion contract is unsupported"))?
            .validate_artifact_chain(
                submission,
                assignment
                    .evidence()
                    .prerequisites()
                    .iter()
                    .filter_map(|evidence| self.prerequisite_effect_result(evidence.clone())),
            )
    }

    #[cfg(test)]
    pub(crate) fn submit_effect(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        submission: EffectSubmission,
        basis_after: BasisObservation,
        limits: &CoreLimits,
    ) -> Result<EffectSubmission> {
        self.validate_context(context)?;
        let checkout = submission.outcome().checkout();
        let record = self
            .effects
            .get(&checkout)
            .cloned()
            .ok_or_else(|| invalid(Phase::Effect, "effect checkout was not found"))?;
        if !record.is_live() {
            return Err(conflict(
                Phase::Effect,
                "effect checkout already has a terminal return",
            ));
        }
        let submission = submission.canonicalize_for_assignment(record.assignment())?;
        if !self.effect_assignment_is_actionable(record.assignment())?
            && effect_submission_semantically_accepted(
                record.assignment().completion_contract(),
                Some(&submission),
            )?
        {
            return Err(invalid_transition(
                Phase::Effect,
                "an action removed from the declaration is return-only",
            ));
        }
        let return_only = !effect_submission_semantically_accepted(
            record.assignment().completion_contract(),
            Some(&submission),
        )?;
        if return_only {
            self.validate_recovery_observation(Some(&basis_after))?;
        } else if self.effect_assignment_is_actionable(record.assignment())? {
            let facts = self.machine_facts(project, context)?;
            let machine = facts.machine()?;
            let instance = facts
                .effect_instances
                .get(&checkout)
                .ok_or_else(|| corrupt("live effect has no machine instance"))?;
            if facts.current_instance(
                record.assignment().action(),
                ActionTarget::Revision(checkout.target()),
            ) != Some(instance)
                || !facts
                    .action_checked_out
                    .iter()
                    .any(|row| row.instance == *instance)
                || machine
                    .query::<crate::program::coordination::action_stale::Relation>(
                        &crate::program::coordination::action_stale::Pattern::default(),
                    )
                    .map_err(|error| machine_query_error("effect-currentness", error))?
                    .iter()
                    .any(|row| row.instance == *instance)
            {
                return Err(stale(
                    Phase::Effect,
                    "effect checkout is no longer the current checked-out instance",
                ));
            }
        }
        if submission.outcome().status() == EffectStatus::Succeeded {
            validate_effect_result_for_contract(
                record
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("effect completion contract is unsupported"))?,
                submission.result().ok_or_else(|| {
                    invalid(Phase::Effect, "successful effect requires typed evidence")
                })?,
            )?;
        } else if submission.result().is_some() {
            return Err(invalid(
                Phase::Effect,
                "an unsuccessful effect cannot carry success evidence",
            ));
        }
        self.validate_effect_artifact_chain(record.assignment(), &submission)?;
        validate_effect_observation(record.assignment(), Some(&submission), Some(&basis_after))?;

        let mut proposed = self.clone();
        proposed.effects.insert(
            checkout,
            EffectRecord::from_completion_contract(
                record.assignment().clone(),
                Some(submission.clone()),
                Some(basis_after.clone()),
                record
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("effect completion contract is unsupported"))?,
            )?,
        );
        proposed.apply_terminal_observation(Some(basis_after));
        proposed.validate_history(limits)?;
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(submission)
    }

    pub(crate) fn resolve_finding(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        resolution: FindingResolution,
        limits: &CoreLimits,
    ) -> Result<FindingResolution> {
        self.validate_context(context)?;
        if project.project() != self.project {
            return Err(invalid(
                Phase::Review,
                "resolution project does not match lifecycle authority",
            ));
        }
        let findings = self.findings()?;
        let finding = findings.get(&resolution.finding()).ok_or_else(|| {
            invalid(
                Phase::Review,
                "finding resolution references missing evidence",
            )
        })?;
        if !self.finding_is_actionable(resolution.finding())? {
            return Err(invalid_transition(
                Phase::Review,
                "retired completion-provider findings are history-only",
            ));
        }
        if finding.severity() != crate::FindingSeverity::Blocking {
            return Err(invalid(
                Phase::Review,
                "advisory findings do not accept blocking resolutions",
            ));
        }
        if self.resolutions.contains_key(&resolution.finding()) {
            return Err(conflict(
                Phase::Review,
                "finding already has an immutable resolution",
            ));
        }
        for record in self.role_attempts.values().filter(|record| {
            record.assignment().target() == ActionTarget::Finding(resolution.finding())
        }) {
            let dismissed = record.assignment().contract_is_current()
                && role_record_claims(record)?.is_some_and(|claims| {
                    matches!(
                        claims.finding_disposition(),
                        Some(CompletionFindingDisposition::Dismiss(finding))
                            if finding == resolution.finding()
                    )
                });
            if record.is_live() || dismissed {
                return Err(conflict(
                    Phase::Review,
                    "a live or dismissing adjudication owns this finding",
                ));
            }
        }
        let origin = self
            .role_attempts
            .get(&resolution.finding().review())
            .ok_or_else(|| corrupt("finding origin attempt is missing"))?;
        let candidate_retry = match origin.assignment().target() {
            ActionTarget::Candidate(candidate)
                if resolution.kind() == ResolutionKind::SameVersionRetry =>
            {
                if !context
                    .candidate()
                    .is_some_and(|current| current.candidate() == candidate)
                {
                    return Err(invalid_transition(
                        Phase::Review,
                        "same-version planning retry requires the exact current candidate",
                    ));
                }
                true
            }
            ActionTarget::Candidate(_) | ActionTarget::Revision(_) | ActionTarget::Finding(_) => {
                false
            }
        };
        if resolution.targets().len() > limits.max_remediation_targets()
            || (!candidate_retry
                && resolution
                    .targets()
                    .iter()
                    .any(|target| context.selected_revision(target.path()) != Some(*target)))
        {
            return Err(invalid(
                Phase::Review,
                "resolution targets must be exact current selected revisions",
            ));
        }
        let claims = role_record_claims(origin)?
            .ok_or_else(|| corrupt("finding origin has no completion claims"))?;
        if !claims
            .findings()
            .iter()
            .any(|claim| claim.reference() == resolution.finding())
        {
            return Err(invalid(
                Phase::Review,
                "resolution is not owned by its frozen completion provider",
            ));
        }
        let ResolutionPolicy::Findings {
            allow_same_version,
            closure,
            ..
        } = known_action_spec(origin.assignment().action())
            .map(|spec| spec.resolution())
            .unwrap_or(ResolutionPolicy::None)
        else {
            return Err(invalid(
                Phase::Review,
                "finding source has no declared resolution policy",
            ));
        };
        if !allow_same_version && resolution.kind() == ResolutionKind::SameVersionRetry {
            return Err(invalid(
                Phase::Review,
                "finding policy requires confirmed replacement or remediation paths",
            ));
        }
        let finding_subject_is_current =
            context.selected_revision(finding.subject().path()) == Some(finding.subject());
        for target in resolution.targets() {
            let target_closure = closure.closure_for(target.path().kind()).ok_or_else(|| {
                invalid(
                    Phase::Review,
                    "resolution target kind is unsupported by its declaration",
                )
            })?;
            let closure_targets = resolution_closure_targets(context, *target, target_closure)?;
            if resolution.kind() != ResolutionKind::SameVersionRetry
                && finding_subject_is_current
                && closure_targets.iter().any(|closure_target| {
                    closure_target == &finding.subject()
                        || finding
                            .subject()
                            .path()
                            .is_descendant_of(closure_target.path())
                })
            {
                return Err(invalid(
                    Phase::Review,
                    "resolution closure cannot depend on its own unresolved finding source",
                ));
            }
        }
        if resolution.kind() == ResolutionKind::SameVersionRetry
            && resolution.targets() != [finding.subject()]
        {
            return Err(invalid(
                Phase::Review,
                "same-version retry must target the exact finding subject revision",
            ));
        }
        if resolution.kind() == ResolutionKind::SameVersionRetry && !candidate_retry {
            declaration_rework_entry(origin.assignment().action(), finding.subject())?;
        }
        if resolution.kind() != ResolutionKind::SameVersionRetry {
            let source_project_revision = match origin.assignment().evidence() {
                AssignmentEvidence::Candidate(package) => package.candidate().revision(),
                AssignmentEvidence::Lifecycle(package) => {
                    let projects = package
                        .basis()
                        .revisions()
                        .iter()
                        .filter(|revision| revision.path().kind() == EntityKind::Project)
                        .collect::<Vec<_>>();
                    let [project_revision] = projects.as_slice() else {
                        return Err(corrupt(
                            "finding origin evidence lacks one exact project revision",
                        ));
                    };
                    crate::ProjectRevision::new(project_revision.version().get())?
                }
                AssignmentEvidence::SourceReview(_) => {
                    return Err(corrupt(
                        "an adjudication outcome cannot originate a planning resolution",
                    ));
                }
            };
            let current_project_revision = context
                .selected()
                .iter()
                .find(|revision| revision.path().kind() == EntityKind::Project)
                .map(|revision| crate::ProjectRevision::new(revision.version().get()))
                .transpose()?
                .ok_or_else(|| corrupt("accepted lifecycle context lacks project revision"))?;
            for target in resolution.targets() {
                if !context.lineage().iter().any(|edge| {
                    edge.source() == finding.subject()
                        && edge.target() == *target
                        && edge.established_in() > source_project_revision
                        && edge.established_in() <= current_project_revision
                        && match resolution.kind() {
                            ResolutionKind::Remediation => {
                                edge.kind() == crate::LineageKind::Remediates
                            }
                            ResolutionKind::ConfirmedReplacement => {
                                edge.kind() != crate::LineageKind::Remediates
                            }
                            ResolutionKind::SameVersionRetry => false,
                        }
                }) {
                    return Err(invalid(
                        Phase::Review,
                        "resolution target lacks exact accepted generation-ordered lineage",
                    ));
                }
            }
        }
        let mut edges = BTreeSet::new();
        for prior in self.resolutions.values() {
            if prior.kind() == ResolutionKind::SameVersionRetry {
                continue;
            }
            let Some(prior_finding) = findings.get(&prior.finding()) else {
                return Err(corrupt(
                    "retained resolution references missing finding evidence",
                ));
            };
            edges.extend(
                prior
                    .targets()
                    .iter()
                    .map(|target| (prior_finding.subject(), *target)),
            );
        }
        if resolution.kind() != ResolutionKind::SameVersionRetry {
            for target in resolution.targets() {
                edges.insert((finding.subject(), *target));
            }
        }
        for (source, target) in &edges {
            let mut frontier = vec![*target];
            let mut seen = BTreeSet::new();
            while let Some(current) = frontier.pop() {
                if current == *source {
                    return Err(invalid(Phase::Review, "resolution links must be acyclic"));
                }
                if seen.insert(current) {
                    frontier.extend(
                        edges
                            .iter()
                            .filter(|(candidate, _)| *candidate == current)
                            .map(|(_, next)| *next),
                    );
                }
            }
        }

        let mut proposed = self.clone();
        let bound_in = current_project_revision(context)?;
        proposed.resolutions.insert(
            resolution.finding(),
            ResolutionRecord::bound(resolution.clone(), bound_in),
        );
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(resolution)
    }

    /// Validates resolution continuity against a proposed accepted planning
    /// context. This is deliberately separate from committed-state rebuild:
    /// an authored candidate that strands a current resolution is an invalid
    /// transition, while the same shape in persisted authority is corruption.
    pub(crate) fn validate_resolution_continuity(&self, context: &LifecycleContext) -> Result<()> {
        self.validate_context(context)?;
        for record in self.resolutions.values() {
            if record.kind() == ResolutionKind::SameVersionRetry
                || !self.finding_is_actionable(record.finding())?
            {
                continue;
            }
            let origin = self
                .role_attempts
                .get(&record.finding().review())
                .ok_or_else(|| corrupt("resolution origin role attempt is missing"))?;
            let ResolutionPolicy::Findings { closure, .. } =
                action_spec(origin.assignment().action())
                    .map(|spec| spec.resolution())
                    .unwrap_or(ResolutionPolicy::None)
            else {
                return Err(corrupt(
                    "actionable finding origin lacks its resolution policy",
                ));
            };
            let bound_in = record
                .bound_in()
                .ok_or_else(|| corrupt("finding resolution lacks its planning binding"))?;
            for frozen in record.targets() {
                let selected =
                    selected_resolution_targets(context, *frozen, bound_in).map_err(|_| {
                        invalid_transition(
                            Phase::Derive,
                            "candidate would strand an unresolved finding target",
                        )
                    })?;
                for target in selected {
                    let target_closure =
                        closure.closure_for(target.path().kind()).ok_or_else(|| {
                            invalid_transition(
                                Phase::Derive,
                                "candidate selects an unsupported finding-resolution target",
                            )
                        })?;
                    resolution_closure_targets(context, target, target_closure).map_err(|_| {
                        invalid_transition(
                            Phase::Derive,
                            "candidate would strand a finding-resolution closure",
                        )
                    })?;
                }
            }
        }
        Ok(())
    }
}

fn lifecycle_blocker_from_key(key: &str) -> Result<LifecycleBlocker> {
    match key {
        "accepted_terminal" => Ok(LifecycleBlocker::AcceptedTerminal),
        "live_attempt" => Ok(LifecycleBlocker::LiveAttempt),
        "stale_evidence" => Ok(LifecycleBlocker::StaleEvidence),
        "missing_lifecycle_basis" => Ok(LifecycleBlocker::MissingLifecycleBasis),
        "missing_prerequisite" => Ok(LifecycleBlocker::MissingPrerequisite),
        "unresolved_finding" => Ok(LifecycleBlocker::UnresolvedFinding),
        "unresolved_escalation" => Ok(LifecycleBlocker::UnresolvedArchitecturalEscalation),
        "sparse_descendants" => Ok(LifecycleBlocker::SparseDescendants),
        "action_removed" => Ok(LifecycleBlocker::ActionRemoved),
        _ => Err(corrupt(
            "compiled lifecycle rules produced an unknown blocker",
        )),
    }
}

fn require_return_only_blocker(
    machine: &crate::program::coordination::Machine,
    instance: &crate::program::coordination::InstanceKey,
) -> Result<()> {
    let blockers = machine
        .query::<crate::program::coordination::action_blocker::Relation>(
            &crate::program::coordination::action_blocker::Pattern::default(),
        )
        .map_err(|error| machine_query_error("return-only blocker", error))?
        .iter()
        .filter(|row| row.instance == *instance)
        .map(|row| lifecycle_blocker_from_key(&row.blocker.0))
        .collect::<Result<Vec<_>>>()?;
    if blockers.as_slice() != [LifecycleBlocker::ActionRemoved] {
        return Err(corrupt(
            "live historical execution lacks its exact declaration-derived return-only blocker",
        ));
    }
    Ok(())
}

pub(in crate::lifecycle) fn resolution_closure_targets(
    context: &LifecycleContext,
    target: RevisionPath,
    closure: crate::workflow::ResolutionClosure,
) -> Result<Vec<RevisionPath>> {
    match closure {
        crate::workflow::ResolutionClosure::Target => Ok(vec![target]),
        crate::workflow::ResolutionClosure::Ancestor(kind) => {
            target_revision_of_kind(context, target, kind)
                .map(|target| vec![target])
                .ok_or_else(|| {
                    invalid(
                        Phase::Review,
                        "resolution target lacks its declaration-required closure ancestor",
                    )
                })
        }
        crate::workflow::ResolutionClosure::Descendants(kind) => {
            let targets = context
                .selected()
                .iter()
                .copied()
                .filter(|candidate| {
                    kind.matches(candidate.path().kind())
                        && candidate.path().is_descendant_of(target.path())
                })
                .collect::<Vec<_>>();
            if targets.is_empty() {
                Err(invalid(
                    Phase::Review,
                    "resolution target has no declared closure descendants",
                ))
            } else {
                Ok(targets)
            }
        }
    }
}

pub(in crate::lifecycle) fn selected_resolution_targets(
    context: &LifecycleContext,
    frozen: RevisionPath,
    bound_in: ProjectRevision,
) -> Result<Vec<RevisionPath>> {
    let mut selected = Vec::new();
    let mut frontier = vec![frozen];
    let mut visited = BTreeSet::new();
    while let Some(current) = frontier.pop() {
        if !visited.insert(current) {
            continue;
        }
        if context.selected_revision(current.path()) == Some(current) {
            selected.push(current);
        }
        for edge in context
            .lineage()
            .iter()
            .filter(|edge| edge.source() == current && edge.established_in() > bound_in)
        {
            frontier.push(edge.target());
        }
    }
    selected.sort();
    selected.dedup();
    if selected.is_empty() {
        Err(invalid(
            Phase::Review,
            "resolution target has no current selected lineage successor",
        ))
    } else {
        Ok(selected)
    }
}

pub(in crate::lifecycle) fn current_project_revision(
    context: &LifecycleContext,
) -> Result<ProjectRevision> {
    if let Some(revision) = context
        .selected()
        .iter()
        .find(|revision| revision.path().kind() == EntityKind::Project)
        .map(|revision| ProjectRevision::new(revision.version().get()))
        .transpose()?
    {
        return Ok(revision);
    }
    context
        .candidate()
        .map(|candidate| candidate.candidate().revision())
        .ok_or_else(|| corrupt("lifecycle context lacks a project revision"))
}

pub(in crate::lifecycle) fn target_revision_of_kind(
    context: &LifecycleContext,
    revision: RevisionPath,
    kind: TargetKind,
) -> Option<RevisionPath> {
    context.selected().iter().copied().find(|candidate| {
        kind.matches(candidate.path().kind())
            && (candidate.path() == revision.path()
                || revision.path().is_descendant_of(candidate.path()))
    })
}

pub(in crate::lifecycle) fn validate_target(
    expected: TargetKind,
    target: ActionTarget,
) -> Result<()> {
    let valid = match (expected, target) {
        (TargetKind::Candidate, ActionTarget::Candidate(_))
        | (TargetKind::Finding, ActionTarget::Finding(_)) => true,
        (expected, ActionTarget::Revision(revision)) => expected.matches(revision.path().kind()),
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(invalid(
            Phase::Normalize,
            "action target does not match the compiled target policy",
        ))
    }
}

pub(crate) fn validate_role_submission(
    assignment: &RoleAssignment,
    submission: &RoleSubmission,
) -> Result<()> {
    validate_role_submission_shape(assignment, submission)?;
    if let RoleSubmission::Implementation(outcome) = submission {
        let _ = validate_implementation_spans(assignment, outcome)?;
    }
    Ok(())
}

pub(crate) fn validate_role_submission_shape(
    assignment: &RoleAssignment,
    submission: &RoleSubmission,
) -> Result<()> {
    if assignment.attempt() != submission.attempt() {
        return Err(invalid(
            Phase::Normalize,
            "role submission belongs to a different attempt",
        ));
    }
    let valid = matches!(
        (assignment.return_contract(), submission),
        (
            ReturnContract::Implementation,
            RoleSubmission::Implementation(_)
        ) | (ReturnContract::Review, RoleSubmission::Review(_))
            | (
                ReturnContract::ArchitecturalReview,
                RoleSubmission::ArchitecturalReview(_)
            )
            | (
                ReturnContract::Adjudication,
                RoleSubmission::Adjudication(_)
            )
            | (_, RoleSubmission::Returned(_))
    );
    if !valid {
        return Err(invalid(
            Phase::Normalize,
            "role submission contradicts its frozen return contract",
        ));
    }
    if let (ActionTarget::Finding(finding), RoleSubmission::Adjudication(decision)) =
        (assignment.target(), submission)
        && decision.finding() != finding
    {
        return Err(invalid(
            Phase::Normalize,
            "adjudication submission addresses a different finding",
        ));
    }
    Ok(())
}

pub(in crate::lifecycle) fn validate_implementation_spans(
    assignment: &RoleAssignment,
    outcome: &ImplementationOutcome,
) -> Result<SourceBasis> {
    let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
        return Err(invalid(
            Phase::Normalize,
            "implementation submission lacks lifecycle assignment evidence",
        ));
    };
    let assignment_spans = package.repository_spans();
    if outcome.status() == ImplementationStatus::Completed
        && !assignment_spans.is_empty()
        && outcome.repository_spans().is_empty()
    {
        return Err(invalid(
            Phase::Normalize,
            "completed implementation must retain derived evidence for changed source",
        ));
    }
    let mut after = package.basis().implementation_source().clone();
    for evidence in outcome.repository_spans() {
        let basis = assignment_spans
            .iter()
            .find(|basis| basis.repository() == evidence.repository())
            .ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "implementation span evidence references an unassigned repository",
                )
            })?;
        if basis.source_basis() != evidence.before_basis() {
            return Err(invalid(
                Phase::Normalize,
                "implementation span evidence does not start at its frozen assignment basis",
            ));
        }
        after = after.replacing(evidence.after_basis())?;
    }
    if let Some(verification) = outcome.verification()
        && &after != verification.basis().implementation_source()
    {
        return Err(invalid(
            Phase::Normalize,
            "implementation verification source differs from its exact derived repository spans",
        ));
    }
    Ok(after)
}

pub(in crate::lifecycle) fn validate_submission_findings(
    submission: &RoleSubmission,
    assignment: &RoleAssignment,
    context: &LifecycleContext,
    limits: &CoreLimits,
) -> Result<()> {
    let invalid_findings = match submission {
        RoleSubmission::Review(decision) => {
            decision.findings().len() > limits.max_findings_per_review()
                || decision.findings().iter().any(|finding| {
                    !assignment_evidence_contains_subject(
                        assignment.evidence(),
                        context,
                        finding.subject(),
                    )
                })
        }
        RoleSubmission::ArchitecturalReview(decision) => {
            decision.findings().len() > limits.max_findings_per_review()
                || decision.findings().iter().any(|finding| {
                    !assignment_evidence_contains_subject(
                        assignment.evidence(),
                        context,
                        finding.subject(),
                    )
                })
        }
        RoleSubmission::Implementation(_)
        | RoleSubmission::Adjudication(_)
        | RoleSubmission::Returned(_) => return Ok(()),
    };
    if invalid_findings {
        return Err(invalid(
            Phase::Review,
            "review findings must address exact revisions in the frozen evidence package",
        ));
    }
    Ok(())
}

pub(in crate::lifecycle) fn assignment_evidence_contains_subject(
    evidence: &AssignmentEvidence,
    _context: &LifecycleContext,
    subject: RevisionPath,
) -> bool {
    match evidence {
        AssignmentEvidence::Lifecycle(package) => package.basis().revisions().contains(&subject),
        AssignmentEvidence::Candidate(evidence) => evidence
            .package()
            .documents()
            .iter()
            .chain(evidence.package().before_documents())
            .any(|(revision, _)| *revision == subject),
        AssignmentEvidence::SourceReview(evidence) => {
            assignment_evidence_contains_subject(evidence.frozen(), _context, subject)
        }
    }
}
