use super::*;

impl CoreOwner {
    pub(super) async fn execute(&mut self, command: Command) -> Result<CommandResult> {
        match command {
            Command::ConfirmRepository(request) => {
                self.confirm_repository(request.preview().clone()).await
            }
            Command::CreateProjectDraft(request) => {
                if let Some(planning) = self.reader.projects.get(request.project()) {
                    let current = self.reader.current_epoch(request.project())?;
                    let retry_epoch_matches = match request.guard() {
                        ProjectGuard::Absent => current == ProjectEpoch::INITIAL,
                        ProjectGuard::Exact(tombstone) => tombstone.checked_next() == Some(current),
                    };
                    if retry_epoch_matches {
                        if planning.retry_create(request.plan()) {
                            return Ok(CommandResult::DraftCurrent(DraftCurrent::new(
                                current,
                                crate::DraftRevision::INITIAL,
                            )));
                        }
                        return Err(conflict(
                            "project creation identity already has different meaning",
                        ));
                    }
                    return Err(match request.guard() {
                        ProjectGuard::Absent => conflict(
                            "an existing or reused project code is not a first-ever creation",
                        ),
                        ProjectGuard::Exact(_) => stale("project creation tombstone epoch changed"),
                    });
                }
                let retained_epoch = self.reader.project_epoch(request.project())?;
                match (request.guard(), retained_epoch) {
                    (ProjectGuard::Absent, None) => {}
                    (ProjectGuard::Absent, Some(_)) => {
                        return Err(conflict(
                            "a semantically deleted project code requires its exact tombstone epoch",
                        ));
                    }
                    (ProjectGuard::Exact(expected), Some(current)) if expected == current => {}
                    (ProjectGuard::Exact(_), Some(_)) => {
                        return Err(stale("project creation tombstone epoch changed"));
                    }
                    (ProjectGuard::Exact(_), None) => {
                        return Err(stale(
                            "project creation expected a tombstone that does not exist",
                        ));
                    }
                }
                if request.plan().project() != request.project().project() {
                    return Err(invalid("initial draft belongs to a different project"));
                }
                let planning = ProjectPlanning::new(
                    request.project().project(),
                    request.plan().clone(),
                    self.reader.domain.limits().clone(),
                )?;
                let key = request.project().clone();
                let epoch = self.insert_project(key, planning).await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(
                    epoch,
                    crate::DraftRevision::INITIAL,
                )))
            }
            Command::StartDraft(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self
                        .reader
                        .project(request.project())?
                        .retry_start(request.accepted())?
                    {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                let draft = planning.start_draft(request.accepted())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::ReplaceDraft(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self
                        .reader
                        .project(request.project())?
                        .retry_replace(request.draft(), request.plan())
                    {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                let draft = planning.replace_draft(request.draft(), request.plan().clone())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::PatchDraft(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self
                        .reader
                        .project(request.project())?
                        .retry_patch(request.draft(), request.edits())
                    {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                let draft = planning.patch_draft(request.draft(), request.edits())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::RebaseDraft(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self.reader.project(request.project())?.retry_rebase(
                        request.draft(),
                        request.accepted(),
                        request.plan(),
                    ) {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                let draft = planning.rebase_draft(
                    request.draft(),
                    request.accepted(),
                    request.plan().clone(),
                )?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::AbandonDraft(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if self
                        .reader
                        .project(request.project())?
                        .retry_abandon_draft(request.draft())
                    {
                        return Ok(CommandResult::DraftAbandoned(DraftAbandoned::new(epoch)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                planning.abandon_draft(request.draft())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftAbandoned(DraftAbandoned::new(epoch)))
            }
            Command::MoveDraftSubtree(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(draft) = self.reader.project(request.project())?.retry_move(
                        request.draft(),
                        request.source(),
                        request.destination(),
                    ) {
                        return Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                let draft = planning.move_draft_subtree(
                    request.draft(),
                    request.source(),
                    request.destination(),
                )?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::DraftCurrent(DraftCurrent::new(epoch, draft)))
            }
            Command::PublishDraft(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(candidate) = self.reader.project(request.project())?.retry_publish(
                        request.draft(),
                        request.accepted(),
                        request.supersedes(),
                    ) {
                        return Ok(CommandResult::CandidatePublished(CandidatePublished::new(
                            epoch,
                            candidate.reference(),
                            Box::new(candidate.review_package().clone()),
                        )?));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                if let Some(superseded) = request.supersedes() {
                    self.reader
                        .ensure_candidate_has_no_live_review(request.project(), superseded)?;
                }
                let live_owners = self.reader.authoritative_live_owners(request.project())?;
                let before_source = {
                    let planning = self.reader.project(request.project())?;
                    planning
                        .accepted_source_basis()
                        .into_iter()
                        .flat_map(crate::SourceBasis::scopes)
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let source = {
                    let planning = self.reader.project(request.project())?;
                    planning.draft_git_scopes().cloned().collect::<Vec<_>>()
                };
                let before_source = self
                    .reader
                    .observed_source_basis_for(request.project().workspace(), &before_source)
                    .await?;
                let source = self
                    .reader
                    .observed_source_basis_for(request.project().workspace(), &source)
                    .await?;
                let mut planning = self.reader.project(request.project())?.clone();
                let candidate = match request.supersedes() {
                    Some(superseded) => planning.publish_superseding_with_source(
                        superseded,
                        request.draft(),
                        request.accepted(),
                        &live_owners,
                        before_source,
                        source,
                    )?,
                    None => planning.publish_with_source(
                        request.draft(),
                        request.accepted(),
                        &live_owners,
                        before_source,
                        source,
                    )?,
                };
                let package = Box::new(
                    planning
                        .candidate()
                        .expect("publication installs the returned candidate")
                        .review_package()
                        .clone(),
                );
                let epoch = self
                    .replace_project_with_workspace(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::CandidatePublished(CandidatePublished::new(
                    epoch, candidate, package,
                )?))
            }
            Command::EstablishLifecycleBasis(request) => {
                if request.basis().finalization_source().is_some() {
                    return Err(CoreError::message(
                        ErrorKind::InvalidInput,
                        Phase::Normalize,
                        "initial lifecycle basis cannot contain finalization source authority",
                    ));
                }
                let stored =
                    projection::initial_lifecycle_basis(&self.reader.domain, request.project())?;
                if let Some(epoch) = self.reader.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored.as_ref().map(|(epoch, _)| *epoch),
                    stored.as_ref().is_some_and(|(_, state)| {
                        state == &LifecycleBasisState::Current(request.basis().clone())
                    }),
                )? {
                    return Ok(CommandResult::LifecycleBasisEstablished(
                        LifecycleBasisEstablished::new(epoch, request.basis().clone()),
                    ));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                if self
                    .reader
                    .project(request.project())?
                    .accepted_revision()
                    .is_none()
                {
                    return Err(CoreError::message(
                        ErrorKind::InvalidTransition,
                        Phase::Derive,
                        "lifecycle basis requires accepted planning",
                    ));
                }
                let current_source = self
                    .reader
                    .observed_accepted_source_basis(request.project())
                    .await?;
                if request.basis().implementation_source() != &current_source {
                    return Err(CoreError::message(
                        ErrorKind::Stale,
                        Phase::Repository,
                        "initial lifecycle basis does not match current attached repositories",
                    ));
                }
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                if lifecycle.basis_state() != &LifecycleBasisState::Unestablished
                    || !lifecycle.live_owners().is_empty()
                {
                    return Err(conflict(
                        "initial lifecycle basis is already established or lifecycle history exists",
                    ));
                }
                let basis = lifecycle.establish_basis(request.basis().clone())?;
                let epoch = self
                    .replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::LifecycleBasisEstablished(
                    LifecycleBasisEstablished::new(epoch, basis),
                ))
            }
            Command::CheckoutRole(request) => {
                let role = crate::workflow::known_action_spec(request.action())
                    .and_then(|spec| spec.executor().role())
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::InvalidInput,
                            Phase::Attempt,
                            "requested lifecycle action is not role-executed",
                        )
                    })?;
                let attempt = crate::RoleAttemptPath::new(
                    request.target().revision(),
                    role,
                    request.expected_attempt(),
                );
                let stored_epoch = projection::role_checkout_epoch(
                    &self.reader.domain,
                    request.project(),
                    attempt,
                )?;
                let stored = self.reader.role_record(request.project(), attempt)?;
                let same = stored.as_ref().is_some_and(|record| {
                    record.assignment().action() == request.action()
                        && record.assignment().target() == request.target()
                        && record.assignment().attempt() == attempt
                });
                if let Some(epoch) = self.reader.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::RoleCheckedOut(RoleCheckedOut::new(
                        epoch,
                        stored
                            .expect("an equal checkout retry has its persisted assignment")
                            .assignment()
                            .clone(),
                    )));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let context = self.reader.lifecycle_context(request.project())?;
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                let prepared = lifecycle.prepare_role_assignment(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                    request.expected_attempt(),
                    self.reader.domain.limits(),
                )?;
                self.reader
                    .observe_assignment_evidence(request.project().workspace(), prepared.evidence())
                    .await?;
                let repository_spans = self
                    .reader
                    .capture_role_assignment_spans(request.project(), &context, &prepared)
                    .await?;
                let assignment = lifecycle.checkout_role_with_spans(
                    request.project(),
                    &context,
                    prepared,
                    repository_spans,
                    self.reader.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::RoleCheckedOut(RoleCheckedOut::new(
                    epoch, assignment,
                )))
            }
            Command::SubmitRole(request) => {
                let attempt = request.submission().attempt();
                let stored_epoch = projection::role_outcome_epoch(
                    &self.reader.domain,
                    request.project(),
                    attempt,
                )?;
                let stored = self.reader.role_record(request.project(), attempt)?;
                let same = stored.as_ref().is_some_and(|record| {
                    role_submission_retry_matches(record, request.submission())
                });
                if let Some(epoch) = self.reader.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    let record = stored.expect("an equal role-return retry has a persisted record");
                    return Ok(CommandResult::RoleSubmitted(RoleSubmitted::new(
                        epoch,
                        record
                            .submission()
                            .expect("a persisted role-return epoch has its outcome")
                            .clone(),
                        record.basis_after().cloned(),
                    )));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let assignment = stored
                    .as_ref()
                    .ok_or_else(|| not_found("role assignment was not found"))?
                    .assignment()
                    .clone();
                if !self
                    .reader
                    .lifecycle(request.project())?
                    .role_assignment_is_actionable(&assignment)?
                    && !matches!(request.submission(), RoleSubmission::Returned(_))
                {
                    return Err(CoreError::message(
                        ErrorKind::InvalidTransition,
                        Phase::Attempt,
                        "an action removed or changed in the declaration is return-only",
                    ));
                }
                validate_role_submission_shape(&assignment, request.submission())?;
                let context = self.reader.lifecycle_context(request.project())?;
                let contract = assignment
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("role completion contract is unsupported"))?;
                let prepared = if contract.basis_transition()
                    == crate::workflow::BasisTransitionPolicy::ImplementationSource
                    && matches!(
                        request.submission(),
                        RoleSubmission::Implementation(outcome)
                            if outcome.status() == ImplementationStatus::Completed
                    ) {
                    let completion = projection::role_completion_reference(
                        &self.reader.domain,
                        request.project(),
                        assignment.attempt(),
                    )?
                    .ok_or_else(|| corrupt("role assignment has no frozen execution"))?;
                    self.reader
                        .derive_implementation_return(
                            request.project(),
                            &assignment,
                            request.submission(),
                            &completion,
                        )
                        .await?
                } else {
                    reject_caller_repository_spans(request.submission())?;
                    let semantically_accepted = role_submission_semantically_accepted(
                        assignment.completion_contract(),
                        Some(request.submission()),
                    )?;
                    if semantically_accepted
                        && !matches!(assignment.evidence(), AssignmentEvidence::Lifecycle(_))
                    {
                        self.reader
                            .observe_assignment_evidence(
                                request.project().workspace(),
                                assignment.evidence(),
                            )
                            .await?;
                    }
                    let basis_after = match assignment.evidence() {
                        AssignmentEvidence::Lifecycle(_) if !semantically_accepted => {
                            Some(BasisObservation::Unknown)
                        }
                        AssignmentEvidence::Lifecycle(_) => Some(BasisObservation::Known(
                            self.reader
                                .observe_current_lifecycle_authority(request.project())
                                .await?,
                        )),
                        AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => {
                            None
                        }
                    };
                    PreparedRoleReturn {
                        submission: request.submission().clone(),
                        basis_after,
                        repository_updates: Vec::new(),
                    }
                };
                let PreparedRoleReturn {
                    submission: prepared_submission,
                    basis_after,
                    repository_updates,
                } = prepared;
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                let submission = lifecycle.submit_role(
                    request.project(),
                    &context,
                    prepared_submission,
                    basis_after.clone(),
                    self.reader.domain.limits(),
                )?;
                let claims =
                    role_submission_claims(assignment.completion_contract(), Some(&submission))?
                        .ok_or_else(|| corrupt("submitted role completion projected no claims"))?;
                let epoch = if let Some(decision) = claims.candidate_review() {
                    let crate::ActionTarget::Candidate(candidate) = assignment.target() else {
                        return Err(corrupt(
                            "candidate-review claim belongs to a non-candidate assignment",
                        ));
                    };
                    let evidence = crate::PlanningReviewEvidence::new(candidate, decision.clone())?;
                    let mut planning = self.reader.project(request.project())?.clone();
                    planning.record_planning_review(evidence)?;
                    self.replace_authority_with_workspace(
                        request.project().clone(),
                        planning,
                        lifecycle,
                    )
                    .await?
                } else if repository_updates.is_empty() {
                    self.replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                        .await?
                } else {
                    self.replace_lifecycle_with_repositories(
                        request.project().clone(),
                        lifecycle,
                        &repository_updates,
                    )
                    .await?
                };
                Ok(CommandResult::RoleSubmitted(RoleSubmitted::new(
                    epoch,
                    submission,
                    basis_after,
                )))
            }
            Command::SubmitAttestation(request) => {
                if let Some(result_epoch) = self
                    .reader
                    .retry_epoch(request.project(), request.epoch())?
                {
                    let reference =
                        ExecutionReference::new(request.project().clone(), result_epoch);
                    let record = self
                        .reader
                        .lifecycle(request.project())?
                        .attestation(&reference)
                        .ok_or_else(retry_conflict)?;
                    let prompt = record.assignment().prompt();
                    let frozen_is_current = crate::workflow::action_spec(prompt.action())
                        .is_some_and(|spec| {
                            spec.completion_contract() == record.assignment().completion_contract()
                                && spec.target() == record.assignment().target_kind()
                                && spec
                                    .completion_contract()
                                    .resolve()
                                    .and_then(|contract| contract.attestation())
                                    .is_some_and(|definition| {
                                        definition.revision() == prompt.contract_revision()
                                    })
                        });
                    if !frozen_is_current
                        || prompt.action() != request.action()
                        || prompt.target() != request.target()
                        || prompt.contract_revision() != request.contract_revision()
                    {
                        return Err(stale(
                            "attestation retry identity or completion contract changed",
                        ));
                    }
                    if request.answer() != AttestationAnswer::Yes {
                        return Err(retry_conflict());
                    }
                    return Ok(CommandResult::AttestationSubmitted(
                        AttestationSubmitted::Accepted(record.receipt().clone()),
                    ));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let context = self.reader.lifecycle_context(request.project())?;
                let assignment = self
                    .reader
                    .lifecycle(request.project())?
                    .prepare_attestation_assignment(
                        request.project(),
                        &context,
                        request.action(),
                        request.target(),
                        self.reader.domain.limits(),
                    )?;
                let prompt = assignment.prompt();
                if prompt.contract_revision() != request.contract_revision() {
                    return Err(stale("attestation completion contract changed"));
                }
                if request.answer() == AttestationAnswer::No {
                    return Ok(CommandResult::AttestationSubmitted(
                        AttestationSubmitted::Pending(prompt.clone()),
                    ));
                }

                let result_epoch = request.epoch().checked_next().ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Attempt,
                        "project epoch is exhausted",
                    )
                })?;
                let execution = ExecutionReference::new(request.project().clone(), result_epoch);
                let completion = CompletionReference::new(execution.clone());
                let prepared = self
                    .reader
                    .prepare_attestation_observation(request.project(), &assignment, &completion)
                    .await?;
                let receipt = AttestationReceipt::new(
                    result_epoch,
                    request.action(),
                    request.target(),
                    request.contract_revision(),
                );
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                let record = AttestationRecord::new(assignment, receipt, prepared.basis_after)?;
                let receipt = lifecycle.submit_attestation(
                    request.project(),
                    &context,
                    execution,
                    record,
                    self.reader.domain.limits(),
                )?;
                let epoch = if prepared.repository_updates.is_empty() {
                    self.replace_lifecycle(request.project().clone(), lifecycle)
                        .await?
                } else {
                    self.replace_lifecycle_with_repositories(
                        request.project().clone(),
                        lifecycle,
                        &prepared.repository_updates,
                    )
                    .await?
                };
                if epoch != receipt.attested_at() {
                    return Err(corrupt(
                        "attestation receipt epoch contradicts committed project epoch",
                    ));
                }
                Ok(CommandResult::AttestationSubmitted(
                    AttestationSubmitted::Accepted(receipt),
                ))
            }
            #[cfg(test)]
            Command::CheckoutEffect(request) => {
                let checkout = crate::EffectCheckout::new(
                    request.target(),
                    request.action(),
                    request.expected_attempt(),
                )?;
                let stored_epoch = projection::effect_checkout_epoch(
                    &self.reader.domain,
                    request.project(),
                    checkout,
                )?;
                let stored = self.reader.effect_record(request.project(), checkout)?;
                let same = stored.as_ref().is_some_and(|record| {
                    record.assignment().action() == request.action()
                        && record.assignment().checkout() == checkout
                });
                if let Some(epoch) = self.reader.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::EffectCheckedOut(EffectCheckedOut::new(
                        epoch,
                        stored
                            .expect("an equal effect retry has its persisted assignment")
                            .assignment()
                            .clone(),
                    )));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let context = self.reader.lifecycle_context(request.project())?;
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                let prepared = lifecycle.prepare_effect_assignment(
                    request.project(),
                    &context,
                    request.action(),
                    request.target(),
                    request.expected_attempt(),
                    self.reader.domain.limits(),
                )?;
                self.reader
                    .observe_evidence_package(request.project().workspace(), prepared.evidence())
                    .await?;
                let repository_spans = self
                    .reader
                    .capture_effect_assignment_spans(request.project(), &context, &prepared)
                    .await?;
                let assignment = lifecycle.checkout_effect_with_spans(
                    request.project(),
                    &context,
                    prepared,
                    repository_spans,
                    self.reader.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::EffectCheckedOut(EffectCheckedOut::new(
                    epoch, assignment,
                )))
            }
            #[cfg(test)]
            Command::SubmitEffect(request) => {
                let checkout = request.submission().outcome().checkout();
                let stored_epoch = projection::effect_outcome_epoch(
                    &self.reader.domain,
                    request.project(),
                    checkout,
                )?;
                let stored = self.reader.effect_record(request.project(), checkout)?;
                let canonical_submission = stored
                    .as_ref()
                    .map(|record| {
                        request
                            .submission()
                            .canonicalize_for_assignment(record.assignment())
                    })
                    .transpose()?
                    .unwrap_or_else(|| request.submission().clone());
                let same = stored.as_ref().is_some_and(|record| {
                    effect_submission_retry_matches(record, &canonical_submission)
                });
                if let Some(epoch) = self.reader.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::EffectSubmitted(Box::new(
                        EffectSubmitted::new(
                            epoch,
                            stored
                                .as_ref()
                                .and_then(crate::EffectRecord::submission)
                                .expect("an equal effect-return retry has its persisted submission")
                                .clone(),
                            stored
                                .as_ref()
                                .and_then(crate::EffectRecord::basis_after)
                                .expect(
                                    "an equal effect-return retry has its persisted observation",
                                )
                                .clone(),
                        ),
                    )));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let context = self.reader.lifecycle_context(request.project())?;
                let assignment = stored
                    .as_ref()
                    .ok_or_else(|| not_found("external effect was not found"))?
                    .assignment()
                    .clone();
                let semantically_accepted = effect_submission_semantically_accepted(
                    assignment.completion_contract(),
                    Some(&canonical_submission),
                )?;
                if semantically_accepted
                    && !self
                        .reader
                        .lifecycle(request.project())?
                        .effect_assignment_is_actionable(&assignment)?
                {
                    return Err(CoreError::message(
                        ErrorKind::InvalidTransition,
                        Phase::Effect,
                        "an action removed or changed in the declaration is return-only",
                    ));
                }
                let prepared = if semantically_accepted
                    && source_mutation_transition(assignment.action()).is_some()
                {
                    let completion = projection::effect_completion_reference(
                        &self.reader.domain,
                        request.project(),
                        assignment.checkout(),
                    )?
                    .ok_or_else(|| corrupt("effect assignment has no frozen execution"))?;
                    self.reader
                        .derive_effect_return(
                            request.project(),
                            &assignment,
                            &canonical_submission,
                            &completion,
                        )
                        .await?
                } else {
                    if !canonical_submission.repository_spans().is_empty() {
                        return Err(CoreError::message(
                            ErrorKind::InvalidInput,
                            Phase::Repository,
                            "repository span evidence is derived by the core and cannot be caller-authored",
                        ));
                    }
                    PreparedEffectReturn {
                        submission: canonical_submission,
                        basis_after: if semantically_accepted {
                            BasisObservation::Known(
                                self.reader
                                    .observe_current_lifecycle_authority(request.project())
                                    .await?,
                            )
                        } else {
                            BasisObservation::Unknown
                        },
                        repository_updates: Vec::new(),
                    }
                };
                let PreparedEffectReturn {
                    submission: prepared_submission,
                    basis_after,
                    repository_updates,
                } = prepared;
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                let submission = lifecycle.submit_effect(
                    request.project(),
                    &context,
                    prepared_submission,
                    basis_after.clone(),
                    self.reader.domain.limits(),
                )?;
                let epoch = if repository_updates.is_empty() {
                    self.replace_lifecycle_with_workspace(request.project().clone(), lifecycle)
                        .await?
                } else {
                    self.replace_lifecycle_with_repositories(
                        request.project().clone(),
                        lifecycle,
                        &repository_updates,
                    )
                    .await?
                };
                Ok(CommandResult::EffectSubmitted(Box::new(
                    EffectSubmitted::new(epoch, submission, basis_after),
                )))
            }
            Command::ResolveFinding(request) => {
                let stored_epoch = projection::finding_resolution_epoch(
                    &self.reader.domain,
                    request.project(),
                    request.resolution().finding(),
                )?;
                let stored = self
                    .reader
                    .finding_resolution(request.project(), request.resolution().finding())?;
                let same = stored.as_ref() == Some(request.resolution());
                if let Some(epoch) = self.reader.lifecycle_retry_epoch(
                    request.project(),
                    request.epoch(),
                    stored_epoch,
                    same,
                )? {
                    return Ok(CommandResult::FindingResolved(FindingResolved::new(
                        epoch,
                        request.resolution().clone(),
                    )));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let context = self.reader.lifecycle_context(request.project())?;
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                let resolution = lifecycle.resolve_finding(
                    request.project(),
                    &context,
                    request.resolution().clone(),
                    self.reader.domain.limits(),
                )?;
                let epoch = self
                    .replace_lifecycle(request.project().clone(), lifecycle)
                    .await?;
                Ok(CommandResult::FindingResolved(FindingResolved::new(
                    epoch, resolution,
                )))
            }
            Command::ConfirmCandidate(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if let Some(accepted) = self
                        .reader
                        .project(request.project())?
                        .retry_confirm(request.candidate())
                    {
                        return Ok(CommandResult::CandidateConfirmed(CandidateConfirmed::new(
                            epoch, accepted,
                        )));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                if !self
                    .reader
                    .candidate_confirmable(request.project(), request.candidate())?
                {
                    return Err(CoreError::message(
                        ErrorKind::InvalidTransition,
                        Phase::Derive,
                        "compiled rules do not permit candidate confirmation",
                    ));
                }
                let frozen_source = {
                    let planning = self.reader.project(request.project())?;
                    let candidate = planning
                        .candidate()
                        .ok_or_else(|| not_found("project has no current candidate"))?;
                    merge_source_bases(
                        Some(candidate.source_basis()),
                        candidate.before_source_basis(),
                    )?
                };
                self.reader
                    .observe_exact_source_basis(request.project().workspace(), &frozen_source)
                    .await?;
                let mut planning = self.reader.project(request.project())?.clone();
                let live_owners = self.reader.authoritative_live_owners(request.project())?;
                let preview = planning.preview_confirmation(request.candidate(), &live_owners)?;
                let accepted = planning.confirm(&preview, &live_owners)?;
                let accepted_source = planning
                    .accepted_source_basis()
                    .cloned()
                    .ok_or_else(|| corrupt("confirmed planning lacks source authority"))?;
                let mut lifecycle = self.reader.lifecycle(request.project())?.clone();
                lifecycle.reconcile_confirmed_source(accepted_source);
                let proposed_context = lifecycle_context_for(
                    request.project(),
                    &planning,
                    &lifecycle,
                    &self.reader.repositories,
                    self.reader.domain.limits(),
                )?
                .ok_or_else(|| corrupt("confirmed planning lacks lifecycle context"))?;
                lifecycle.validate_resolution_continuity(&proposed_context)?;
                let epoch = self
                    .replace_authority_with_workspace(
                        request.project().clone(),
                        planning,
                        lifecycle,
                    )
                    .await?;
                Ok(CommandResult::CandidateConfirmed(CandidateConfirmed::new(
                    epoch, accepted,
                )))
            }
            Command::AbandonCandidate(request) => {
                if let Some((epoch, immediate)) = self
                    .reader
                    .retained_retry_epoch(request.project(), request.epoch())?
                {
                    if self
                        .reader
                        .project(request.project())?
                        .retry_abandon_candidate(request.candidate())
                    {
                        return Ok(CommandResult::CandidateAbandoned(CandidateAbandoned::new(
                            epoch,
                            request.candidate(),
                        )));
                    }
                    return Err(retry_miss(immediate));
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                self.reader
                    .ensure_candidate_has_no_live_review(request.project(), request.candidate())?;
                let mut planning = self.reader.project(request.project())?.clone();
                planning.abandon_candidate(request.candidate())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::CandidateAbandoned(CandidateAbandoned::new(
                    epoch,
                    request.candidate(),
                )))
            }
            Command::DeleteDraftProject(request) => {
                if !self.reader.projects.contains_key(request.project()) {
                    let current = self.reader.current_epoch(request.project())?;
                    if request.epoch().checked_next() == Some(current) {
                        return Ok(CommandResult::DraftProjectDeleted);
                    }
                    return Err(stale("project deletion identity is no longer current"));
                }
                if self
                    .reader
                    .retry_epoch(request.project(), request.epoch())?
                    .is_some()
                {
                    return Err(retry_conflict());
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                self.reader
                    .project(request.project())?
                    .clone()
                    .semantic_delete(request.draft())?;
                self.delete_project(request.project()).await?;
                Ok(CommandResult::DraftProjectDeleted)
            }
            Command::SetProjectArchived(request) => {
                if let Some(epoch) = self
                    .reader
                    .retry_epoch(request.project(), request.epoch())?
                {
                    if self
                        .reader
                        .project(request.project())?
                        .retry_archive(request.accepted(), request.archived())
                    {
                        return Ok(CommandResult::ArchiveChanged(ArchiveChanged::new(
                            epoch,
                            request.archived(),
                        )));
                    }
                    return Err(retry_conflict());
                }
                self.reader
                    .guard_epoch(request.project(), request.epoch())?;
                let mut planning = self.reader.project(request.project())?.clone();
                planning.set_archived(request.accepted(), request.archived())?;
                let epoch = self
                    .replace_project(request.project().clone(), planning)
                    .await?;
                Ok(CommandResult::ArchiveChanged(ArchiveChanged::new(
                    epoch,
                    request.archived(),
                )))
            }
            Command::PurgePlanningPath(request) => {
                let guard = request.guard();
                let current_project = self.reader.project_epoch(request.project())?;
                let current_workspace =
                    self.reader.workspace_epoch(request.project().workspace())?;
                if current_project != Some(guard.project_epoch())
                    || current_workspace != Some(guard.workspace_epoch())
                {
                    if let Some(recovered) = self.reader.recovered_planning_purge(&request)? {
                        return Ok(CommandResult::PlanningPathPurged(recovered));
                    }
                    return Err(stale("planning purge revision guard changed"));
                }
                let live_owners = self
                    .reader
                    .workspace_live_owners(request.project().workspace())?;
                if !live_owners.is_empty() {
                    return Err(conflict(
                        "workspace-wide role and effect ownership must be quiescent before purge",
                    ));
                }
                let prepared = self.reader.prepare_planning_purge_with(
                    &self.persistence,
                    request.project(),
                    request.target(),
                )?;
                if prepared.guard() != guard {
                    return Err(stale("planning purge preview changed"));
                }
                let marker = crate::state::PlanningPurgeMarker::new(
                    request.project().project(),
                    request.target(),
                    guard.project_epoch().get(),
                    guard.workspace_epoch().get(),
                );
                let project_root =
                    request.target() == crate::PlanningPath::from(request.project().project());
                Box::pin(self.persist_planning_purge(
                    request.project().clone(),
                    prepared.projection,
                    marker,
                    project_root,
                ))
                .await?;
                let project_epoch = self.reader.project_epoch(request.project())?;
                if project_root != project_epoch.is_none() {
                    return Err(corrupt(
                        "planning purge produced an inconsistent project epoch",
                    ));
                }
                let workspace_epoch = self
                    .reader
                    .workspace_epoch(request.project().workspace())?
                    .ok_or_else(|| corrupt("purge removed its workspace epoch"))?;
                Ok(CommandResult::PlanningPathPurged(PlanningPathPurged::new(
                    request.project().clone(),
                    request.target(),
                    guard,
                    project_epoch,
                    workspace_epoch,
                )?))
            }
        }
    }
}
