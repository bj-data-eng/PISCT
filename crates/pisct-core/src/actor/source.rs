use super::*;

impl CoreReader {
    pub(super) fn source_basis_for<'a>(
        &self,
        workspace: &crate::WorkspaceName,
        scopes: impl IntoIterator<Item = &'a crate::GitScope>,
    ) -> Result<crate::SourceBasis> {
        source_basis_from_repositories(&self.repositories, workspace, scopes)
    }

    pub(super) async fn observed_source_basis_for(
        &self,
        workspace: &crate::WorkspaceName,
        scopes: &[crate::GitScope],
    ) -> Result<crate::SourceBasis> {
        let repository_names = scopes
            .iter()
            .map(crate::GitScope::repository)
            .cloned()
            .collect::<BTreeSet<_>>();
        for repository in repository_names {
            let key = RepositoryKey::new(workspace.clone(), repository);
            let ledger = self.repository(&key)?;
            self.observe_repository_basis(ledger.current_basis())
                .await?;
        }
        self.source_basis_for(workspace, scopes)
    }

    pub(super) async fn observe_exact_source_basis(
        &self,
        workspace: &crate::WorkspaceName,
        expected: &SourceBasis,
    ) -> Result<()> {
        let scopes = expected.scopes().cloned().collect::<Vec<_>>();
        let observed = self.observed_source_basis_for(workspace, &scopes).await?;
        if &observed != expected {
            return Err(repository_stale(
                "frozen source authority no longer matches attached repositories",
            ));
        }
        Ok(())
    }

    pub(super) async fn observe_current_lifecycle_authority(
        &self,
        project: &ProjectKey,
    ) -> Result<LifecycleBasisAuthority> {
        let current = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current.clone(),
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "accepted lifecycle return requires established current source authority",
                ));
            }
        };
        self.observe_exact_source_basis(
            project.workspace(),
            current
                .finalization_source()
                .unwrap_or_else(|| current.implementation_source()),
        )
        .await?;
        Ok(current)
    }

    /// Performs the passive source observation declared by one exact
    /// attestation provider. This function prepares authority only; its caller
    /// must persist the returned lifecycle observation and repository updates
    /// in the same project/workspace transaction as the attestation receipt.
    pub(super) async fn prepare_attestation_observation(
        &self,
        project: &ProjectKey,
        assignment: &crate::lifecycle::AttestationAssignment,
        completion: &crate::CompletionReference,
    ) -> Result<PreparedAttestationObservation> {
        if assignment.prompt().target().project() != project.project()
            || completion.execution().project() != project
        {
            return Err(corrupt(
                "attestation source observation crosses its project authority boundary",
            ));
        }

        match assignment.prompt().observation_policy() {
            crate::AttestationObservationPolicy::None => Ok(PreparedAttestationObservation {
                basis_after: None,
                repository_updates: Vec::new(),
            }),
            crate::AttestationObservationPolicy::RequireUnchanged => {
                let current = self.observe_current_lifecycle_authority(project).await?;
                validate_attestation_evidence_basis(&current, assignment.evidence().basis())?;
                Ok(PreparedAttestationObservation {
                    basis_after: Some(BasisObservation::Known(current)),
                    repository_updates: Vec::new(),
                })
            }
            crate::AttestationObservationPolicy::ReconcileDeclaredScopes => {
                self.reconcile_attestation_scopes(project, assignment, completion)
                    .await
            }
        }
    }

    async fn reconcile_attestation_scopes(
        &self,
        project: &ProjectKey,
        assignment: &crate::lifecycle::AttestationAssignment,
        completion: &crate::CompletionReference,
    ) -> Result<PreparedAttestationObservation> {
        let package = assignment.evidence();
        let current = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current.clone(),
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "source-reconciling attestation requires established current source authority",
                ));
            }
        };
        validate_attestation_evidence_basis(&current, package.basis())?;

        let frozen_source = package
            .basis()
            .finalization_source()
            .unwrap_or_else(|| package.basis().implementation_source());
        let current_source = current
            .finalization_source()
            .unwrap_or_else(|| current.implementation_source());
        if !current_source.covers(frozen_source) {
            return Err(repository_stale(
                "attestation source authority changed before reconciliation",
            ));
        }

        let mut by_repository = BTreeMap::<crate::RepositoryName, Vec<SourceRevision>>::new();
        for revision in current_source.revisions() {
            by_repository
                .entry(revision.scope().repository().clone())
                .or_default()
                .push(revision.clone());
        }

        let result_workspace_epoch = self.workspace_guard(project.workspace())?.result_epoch()?;
        let mut repository_updates = Vec::new();
        let mut target_updates = Vec::new();
        let mut expected_observations = Vec::with_capacity(by_repository.len());

        for (repository, revisions) in by_repository {
            let key = RepositoryKey::new(project.workspace().clone(), repository);
            let source_basis = SourceBasis::new(revisions)?;
            let declared_scopes = assignment
                .declared_scopes()
                .iter()
                .filter(|scope| scope.repository() == key.repository())
                .collect::<Vec<_>>();
            let ledger = self.repository(&key)?;
            for revision in source_basis.revisions() {
                if ledger.effective_revision(revision.scope())? != revision.repository_revision() {
                    return Err(repository_stale(
                        "attestation source authority changed before reconciliation",
                    ));
                }
            }

            // Reconcile against the complete persisted repository observation,
            // not a scope-filtered basis. That makes an otherwise valid
            // descendant span reveal every out-of-scope path before adoption.
            let basis = ledger.current_basis().native_span_basis()?;
            let observation = self
                .git
                .inspect_worktree(basis.identity().worktree_root())
                .await
                .map_err(map_git_error)?;
            if &observation == basis.observation() {
                target_updates.extend(source_basis.revisions().iter().cloned());
                expected_observations
                    .push((basis.identity().worktree_root().to_path_buf(), observation));
                continue;
            }

            let evidence = self.git.derive_span(&basis).await.map_err(map_git_error)?;
            let paths = span_changed_paths(&evidence)?;
            if !observation_matches_span(&observation, &basis, &evidence) {
                return Err(repository_stale(
                    "repository changed after its attestation span was derived",
                ));
            }
            if paths.paths().iter().any(|path| {
                !declared_scopes
                    .iter()
                    .any(|scope| scope.contains_path(key.repository(), path))
            }) {
                return Err(repository_stale(
                    "attested source change escapes the action's declared Git scopes",
                ));
            }

            let next = ledger
                .attachment()
                .current_revision()
                .checked_next()
                .ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Repository,
                        "repository revision is exhausted",
                    )
                })?;
            let impact = RepositoryImpact::Paths(paths);
            target_updates.extend(
                advance_source_basis_for_impact(&source_basis, next, &impact)?
                    .revisions()
                    .iter()
                    .cloned(),
            );
            repository_updates.push(RepositoryBasis::new_with_span_proof(
                RepositoryBasisParts {
                    repository: key,
                    revision: next,
                    predecessor: Some(ledger.attachment().current_revision()),
                    established_workspace_epoch: result_workspace_epoch,
                    kind: RepositoryChangeKind::Adopt,
                    observation: observation.clone(),
                    impact,
                    provenance: Some(RepositoryChangeProvenance::new(completion.clone())),
                },
                Some(evidence),
            )?);
            expected_observations
                .push((basis.identity().worktree_root().to_path_buf(), observation));
        }

        for (path, expected) in expected_observations {
            let observed = self
                .git
                .inspect_worktree(&path)
                .await
                .map_err(map_git_error)?;
            if observed != expected {
                return Err(repository_stale(
                    "repository changed during multi-repository attestation reconciliation",
                ));
            }
        }

        let finalization_source = Some(if repository_updates.is_empty() {
            current_source.clone()
        } else {
            current_source.replacing(&SourceBasis::new(target_updates)?)?
        });
        let after = LifecycleBasisAuthority::new(
            current.check_policy().clone(),
            current.toolchain().clone(),
            current.configuration().clone(),
            current.implementation_source().clone(),
            finalization_source,
        );
        Ok(PreparedAttestationObservation {
            basis_after: Some(BasisObservation::Known(after)),
            repository_updates,
        })
    }

    #[cfg(test)]
    pub(super) async fn observe_evidence_package(
        &self,
        workspace: &crate::WorkspaceName,
        package: &crate::EvidencePackage,
    ) -> Result<()> {
        let expected = merge_source_bases(
            package.basis().finalization_source(),
            package.basis().implementation_source(),
        )?;
        self.observe_exact_source_basis(workspace, &expected).await
    }

    pub(super) async fn observe_assignment_evidence(
        &self,
        workspace: &crate::WorkspaceName,
        evidence: &AssignmentEvidence,
    ) -> Result<()> {
        let expected = match evidence {
            AssignmentEvidence::Lifecycle(package) => merge_source_bases(
                package.basis().finalization_source(),
                package.basis().implementation_source(),
            )?,
            AssignmentEvidence::Candidate(candidate) => merge_source_bases(
                Some(candidate.package().source_basis()),
                candidate.package().before_source_basis(),
            )?,
            AssignmentEvidence::SourceReview(source) => {
                return Box::pin(self.observe_assignment_evidence(workspace, source.frozen()))
                    .await;
            }
        };
        self.observe_exact_source_basis(workspace, &expected).await
    }

    pub(super) async fn capture_role_assignment_spans(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        assignment: &PreparedRoleAssignment,
    ) -> Result<Vec<RepositorySpanBasis>> {
        if assignment.attempt().revision().path().project() != project.project()
            || assignment.target().project() != project.project()
        {
            return Err(corrupt(
                "prepared assignment crosses its project authority boundary",
            ));
        }
        let Some(transition) = source_mutation_transition(assignment.action()) else {
            return Ok(Vec::new());
        };
        let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
            return Err(corrupt(
                "source-mutating role assignment lacks lifecycle evidence",
            ));
        };
        self.capture_repository_spans(
            project,
            context,
            assignment.target().revision(),
            package,
            transition,
        )
        .await
    }

    #[cfg(test)]
    pub(super) async fn capture_effect_assignment_spans(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        assignment: &PreparedEffectAssignment,
    ) -> Result<Vec<RepositorySpanBasis>> {
        let Some(transition) = source_mutation_transition(assignment.action()) else {
            return Ok(Vec::new());
        };
        self.capture_repository_spans(
            project,
            context,
            assignment.target(),
            assignment.evidence(),
            transition,
        )
        .await
    }

    pub(super) async fn capture_repository_spans(
        &self,
        project: &ProjectKey,
        context: &LifecycleContext,
        target: crate::RevisionPath,
        package: &crate::EvidencePackage,
        transition: crate::workflow::BasisTransitionPolicy,
    ) -> Result<Vec<RepositorySpanBasis>> {
        let scopes = context.git_scopes_for(target.path()).ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "source-mutating target has no authored Git-scope allocation",
            )
        })?;
        let source = match transition {
            crate::workflow::BasisTransitionPolicy::ImplementationSource => {
                package.basis().implementation_source()
            }
            crate::workflow::BasisTransitionPolicy::ExternalSource => package
                .basis()
                .finalization_source()
                .unwrap_or_else(|| package.basis().implementation_source()),
            crate::workflow::BasisTransitionPolicy::ReadOnly => return Ok(Vec::new()),
        };
        let target_source = source.subset(scopes)?;
        let mut by_repository = BTreeMap::<crate::RepositoryName, Vec<SourceRevision>>::new();
        for revision in target_source.revisions() {
            by_repository
                .entry(revision.scope().repository().clone())
                .or_default()
                .push(revision.clone());
        }

        let mut spans = Vec::with_capacity(by_repository.len());
        for (repository, revisions) in by_repository {
            let key = RepositoryKey::new(project.workspace().clone(), repository);
            let source_basis = SourceBasis::new(revisions)?;
            let ledger = self.repository(&key)?;
            for revision in source_basis.revisions() {
                if ledger.effective_revision(revision.scope())? != revision.repository_revision() {
                    return Err(repository_stale(
                        "assignment source authority changed before span capture",
                    ));
                }
            }
            let observation = self
                .observe_repository_basis(ledger.current_basis())
                .await?;
            let scope = crate::repository::change_scope(
                &source_basis.scopes().cloned().collect::<Vec<_>>(),
            )?;
            let basis =
                pisct_git::SpanBasis::capture(&observation, scope).map_err(map_git_error)?;
            spans.push(RepositorySpanBasis::new(key, source_basis, basis)?);
        }
        for span in &spans {
            let basis = span.native_basis()?;
            let observation = self
                .git
                .inspect_worktree(basis.identity().worktree_root())
                .await
                .map_err(map_git_error)?;
            if &observation != basis.observation() {
                return Err(repository_stale(
                    "repository changed while the multi-repository assignment basis was captured",
                ));
            }
        }
        Ok(spans)
    }

    pub(super) async fn derive_implementation_return(
        &self,
        project: &ProjectKey,
        assignment: &RoleAssignment,
        submission: &RoleSubmission,
        completion: &crate::CompletionReference,
    ) -> Result<PreparedRoleReturn> {
        if !assignment_owns_source_mutation(assignment) {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "completed implementation was not assigned source-mutation authority",
            ));
        }
        let RoleSubmission::Implementation(caller_outcome) = submission else {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "source-mutating worker return must contain an implementation outcome",
            ));
        };
        reject_caller_repository_spans(submission)?;
        let AssignmentEvidence::Lifecycle(package) = assignment.evidence() else {
            return Err(corrupt(
                "source-mutating assignment lacks lifecycle evidence",
            ));
        };
        let caller_verification = caller_outcome.verification().ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "completed source-mutating worker return lacks verification evidence",
            )
        })?;
        if caller_verification.basis() != package.basis() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "worker verification must use the exact frozen pre-span assignment basis",
            ));
        }

        let transition = self
            .derive_repository_transition(project, package.repository_spans(), completion)
            .await?;
        if transition.repository_updates.is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidTransition,
                Phase::Repository,
                "completed source-mutating worker return changed no assigned source",
            ));
        }
        let target_updates = transition.after_source;
        let after_target_source = package
            .basis()
            .implementation_source()
            .replacing(&target_updates)?;
        let current_authority = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current,
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "source-mutating worker return requires current lifecycle authority",
                ));
            }
        };
        let after_authority = LifecycleBasisAuthority::new(
            current_authority.check_policy().clone(),
            current_authority.toolchain().clone(),
            current_authority.configuration().clone(),
            current_authority
                .implementation_source()
                .replacing(&target_updates)?,
            current_authority.finalization_source().cloned(),
        );
        let before = caller_verification.basis();
        let verification_basis = EvidenceBasis::new(
            before.revisions().to_vec(),
            before.target_impact_generation(),
            before.check_policy().clone(),
            before.toolchain().clone(),
            before.configuration().clone(),
            after_target_source,
            before.finalization_source().cloned(),
        )?;
        let verification = VerificationEvidence::new(
            caller_verification.profile(),
            verification_basis,
            caller_verification.identity().clone(),
        )?;
        let outcome = ImplementationOutcome::with_repository_spans(
            caller_outcome.attempt(),
            caller_outcome.status(),
            Some(verification),
            transition.span_evidence,
        )?;
        Ok(PreparedRoleReturn {
            submission: RoleSubmission::Implementation(outcome),
            basis_after: Some(BasisObservation::Known(after_authority)),
            repository_updates: transition.repository_updates,
        })
    }

    pub(super) async fn derive_repository_transition(
        &self,
        project: &ProjectKey,
        assignment_spans: &[RepositorySpanBasis],
        completion: &crate::CompletionReference,
    ) -> Result<DerivedRepositoryTransition> {
        let result_workspace_epoch = self.workspace_guard(project.workspace())?.result_epoch()?;
        let mut repository_updates = Vec::new();
        let mut span_evidence = Vec::new();
        let mut target_updates = Vec::new();
        let mut expected_observations = Vec::new();

        for assigned in assignment_spans {
            if assigned.repository().workspace() != project.workspace() {
                return Err(corrupt(
                    "source-mutating assignment span belongs to another workspace",
                ));
            }
            let ledger = self.repository(assigned.repository())?;
            for revision in assigned.source_basis().revisions() {
                if ledger.effective_revision(revision.scope())? != revision.repository_revision() {
                    return Err(repository_stale(
                        "repository source authority changed after checkout",
                    ));
                }
            }
            let basis = assigned.native_basis()?;
            let observation = self
                .git
                .inspect_worktree(basis.identity().worktree_root())
                .await
                .map_err(map_git_error)?;
            if &observation == basis.observation() {
                target_updates.extend(assigned.source_basis().revisions().iter().cloned());
                expected_observations
                    .push((basis.identity().worktree_root().to_path_buf(), observation));
                continue;
            }
            let evidence = self.git.derive_span(&basis).await.map_err(map_git_error)?;
            let paths = span_changed_paths(&evidence)?;
            if !observation_matches_span(&observation, &basis, &evidence) {
                return Err(repository_stale(
                    "repository changed after its source span was derived",
                ));
            }
            let next = ledger
                .attachment()
                .current_revision()
                .checked_next()
                .ok_or_else(|| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Repository,
                        "repository revision is exhausted",
                    )
                })?;
            let impact = RepositoryImpact::Paths(paths);
            let after_source =
                advance_source_basis_for_impact(assigned.source_basis(), next, &impact)?;
            target_updates.extend(after_source.revisions().iter().cloned());
            span_evidence.push(RepositorySpanEvidence::new(
                assigned.repository().clone(),
                assigned.source_basis().clone(),
                after_source,
                evidence,
            )?);
            repository_updates.push(RepositoryBasis::new(RepositoryBasisParts {
                repository: assigned.repository().clone(),
                revision: next,
                predecessor: Some(ledger.attachment().current_revision()),
                established_workspace_epoch: result_workspace_epoch,
                kind: RepositoryChangeKind::Adopt,
                observation: observation.clone(),
                impact,
                provenance: Some(RepositoryChangeProvenance::new(completion.clone())),
            })?);
            expected_observations
                .push((basis.identity().worktree_root().to_path_buf(), observation));
        }

        for (path, expected) in expected_observations {
            let observed = self
                .git
                .inspect_worktree(&path)
                .await
                .map_err(map_git_error)?;
            if observed != expected {
                return Err(repository_stale(
                    "repository changed during multi-repository span derivation",
                ));
            }
        }
        Ok(DerivedRepositoryTransition {
            repository_updates,
            span_evidence,
            after_source: SourceBasis::new(target_updates)?,
        })
    }

    #[cfg(test)]
    pub(super) async fn derive_effect_return(
        &self,
        project: &ProjectKey,
        assignment: &crate::EffectAssignment,
        submission: &crate::EffectSubmission,
        completion: &crate::CompletionReference,
    ) -> Result<PreparedEffectReturn> {
        if !submission.repository_spans().is_empty() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "repository span evidence is derived by the core and cannot be caller-authored",
            ));
        }
        if submission.result().is_some() {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "source-mutating effect return requires a pre-source proposal, not derived evidence",
            ));
        }
        let proposal = submission.proposal().ok_or_else(|| {
            CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "successful source-mutating effect requires a typed pre-source proposal",
            )
        })?;
        let before = assignment.evidence().basis();
        if proposal.basis() != before {
            return Err(CoreError::message(
                ErrorKind::InvalidInput,
                Phase::Repository,
                "source-mutating effect proposal must retain the exact frozen pre-effect basis",
            ));
        }
        let transition = self
            .derive_repository_transition(
                project,
                assignment.evidence().repository_spans(),
                completion,
            )
            .await?;
        let current = match self.lifecycle(project)?.basis_state() {
            LifecycleBasisState::Current(current) => current,
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => {
                return Err(CoreError::message(
                    ErrorKind::InvalidTransition,
                    Phase::Repository,
                    "source-mutating effect return requires current lifecycle authority",
                ));
            }
        };
        let prior_finalization = current
            .finalization_source()
            .unwrap_or_else(|| current.implementation_source());
        let source_unchanged = transition.repository_updates.is_empty();
        let finalization_source = if source_unchanged {
            current.finalization_source().cloned()
        } else {
            Some(prior_finalization.replacing(&transition.after_source)?)
        };
        let after_authority = LifecycleBasisAuthority::new(
            current.check_policy().clone(),
            current.toolchain().clone(),
            current.configuration().clone(),
            current.implementation_source().clone(),
            finalization_source.clone(),
        );
        let result_basis = EvidenceBasis::new(
            before.revisions().to_vec(),
            before.target_impact_generation(),
            before.check_policy().clone(),
            before.toolchain().clone(),
            before.configuration().clone(),
            before.implementation_source().clone(),
            finalization_source,
        )?;
        let rebuilt = rebuild_source_effect_result(proposal, result_basis, source_unchanged)?;
        let derived_submission = crate::EffectSubmission::with_repository_spans(
            submission.outcome(),
            Some(rebuilt),
            transition.span_evidence,
        )?;
        Ok(PreparedEffectReturn {
            submission: derived_submission,
            basis_after: BasisObservation::Known(after_authority),
            repository_updates: transition.repository_updates,
        })
    }

    pub(super) async fn observed_accepted_source_basis(
        &self,
        key: &ProjectKey,
    ) -> Result<crate::SourceBasis> {
        let scopes = self
            .project(key)?
            .accepted_source_basis()
            .into_iter()
            .flat_map(crate::SourceBasis::scopes)
            .cloned()
            .collect::<Vec<_>>();
        self.observed_source_basis_for(key.workspace(), &scopes)
            .await
    }
}

pub(super) fn source_basis_from_repositories<'a>(
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    workspace: &crate::WorkspaceName,
    scopes: impl IntoIterator<Item = &'a crate::GitScope>,
) -> Result<crate::SourceBasis> {
    let revisions = scopes
        .into_iter()
        .map(|scope| {
            let key = RepositoryKey::new(workspace.clone(), scope.repository().clone());
            let ledger = repositories.get(&key).ok_or_else(|| {
                CoreError::message(
                    ErrorKind::Unavailable,
                    Phase::Repository,
                    format!(
                        "repository `{}` is required by planning but is not attached",
                        scope.repository()
                    ),
                )
            })?;
            Ok(crate::SourceRevision::new(
                scope.clone(),
                ledger.effective_revision(scope)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    crate::SourceBasis::new(revisions)
}

pub(super) fn validate_historical_source_basis(
    repositories: &BTreeMap<RepositoryKey, RepositoryLedger>,
    workspace: &crate::WorkspaceName,
    basis: &SourceBasis,
) -> Result<()> {
    for source in basis.revisions() {
        let key = RepositoryKey::new(workspace.clone(), source.scope().repository().clone());
        repositories
            .get(&key)
            .ok_or_else(|| {
                corrupt("persisted source authority references an unattached repository")
            })?
            .validate_historical_source_revision(source)?;
    }
    Ok(())
}

pub(super) fn validate_current_lifecycle_scopes(
    planning: &ProjectPlanning,
    lifecycle: &LifecycleState,
) -> Result<()> {
    let Some(accepted) = planning.accepted_source_basis() else {
        return if matches!(lifecycle.basis_state(), LifecycleBasisState::Unestablished) {
            Ok(())
        } else {
            Err(corrupt(
                "lifecycle source authority exists without accepted planning scopes",
            ))
        };
    };
    let accepted_scopes = accepted.scopes().cloned().collect::<Vec<_>>();
    let LifecycleBasisState::Current(authority) = lifecycle.basis_state() else {
        return Ok(());
    };
    if !authority
        .implementation_source()
        .scopes()
        .eq(accepted_scopes.iter())
        || authority
            .finalization_source()
            .is_some_and(|source| !source.scopes().eq(accepted_scopes.iter()))
    {
        return Err(corrupt(
            "current lifecycle source scopes differ from accepted planning scopes",
        ));
    }
    // A repository attachment can advance while retained lifecycle evidence
    // intentionally stays on its prior authority. Historical-source
    // validation proves that every cited revision existed and was effective;
    // the state machine compares that retained authority with the repository
    // projection to derive staleness. Reload must therefore validate the
    // accepted scope set here, not require the retained revision values to be
    // the latest ones.
    Ok(())
}

pub(super) fn advance_source_basis_for_impact(
    before: &SourceBasis,
    next: RepositoryRevision,
    impact: &RepositoryImpact,
) -> Result<SourceBasis> {
    SourceBasis::new(
        before
            .revisions()
            .iter()
            .map(|revision| {
                SourceRevision::new(
                    revision.scope().clone(),
                    if impact.intersects(revision.scope()) {
                        next
                    } else {
                        revision.repository_revision()
                    },
                )
            })
            .collect(),
    )
}

pub(super) fn merge_source_bases(
    preferred: Option<&SourceBasis>,
    fallback: &SourceBasis,
) -> Result<SourceBasis> {
    let mut revisions = fallback
        .revisions()
        .iter()
        .map(|revision| (revision.scope().clone(), revision.clone()))
        .collect::<BTreeMap<_, _>>();
    if let Some(preferred) = preferred {
        for revision in preferred.revisions() {
            revisions.insert(revision.scope().clone(), revision.clone());
        }
    }
    SourceBasis::new(revisions.into_values().collect())
}

fn validate_attestation_evidence_basis(
    current: &LifecycleBasisAuthority,
    frozen: &EvidenceBasis,
) -> Result<()> {
    let current_source = current
        .finalization_source()
        .unwrap_or_else(|| current.implementation_source());
    let frozen_source = frozen
        .finalization_source()
        .unwrap_or_else(|| frozen.implementation_source());
    if current.check_policy() != frozen.check_policy()
        || current.toolchain() != frozen.toolchain()
        || current.configuration() != frozen.configuration()
        || !current
            .implementation_source()
            .covers(frozen.implementation_source())
        || !current_source.covers(frozen_source)
    {
        return Err(repository_stale(
            "attestation evidence no longer matches current lifecycle authority",
        ));
    }
    Ok(())
}

pub(super) struct PreparedRoleReturn {
    pub(super) submission: RoleSubmission,
    pub(super) basis_after: Option<BasisObservation>,
    pub(super) repository_updates: Vec<RepositoryBasis>,
}

#[cfg(test)]
pub(super) struct PreparedEffectReturn {
    pub(super) submission: crate::EffectSubmission,
    pub(super) basis_after: BasisObservation,
    pub(super) repository_updates: Vec<RepositoryBasis>,
}

pub(super) struct PreparedAttestationObservation {
    pub(super) basis_after: Option<BasisObservation>,
    pub(super) repository_updates: Vec<RepositoryBasis>,
}

pub(super) struct DerivedRepositoryTransition {
    pub(super) repository_updates: Vec<RepositoryBasis>,
    pub(super) span_evidence: Vec<RepositorySpanEvidence>,
    pub(super) after_source: SourceBasis,
}

#[allow(dead_code)]
pub(super) enum ProviderSourceProposal<'a> {
    Verification(&'a VerificationEvidence),
    Publication(&'a crate::PublicationEvidence),
    Cleanup(&'a crate::CleanupEvidence),
    Finalization(&'a crate::FinalizationProposal),
    Generation(&'a crate::GenerationProposal),
}

impl<'a> From<&'a crate::SourceEffectProposal> for ProviderSourceProposal<'a> {
    fn from(value: &'a crate::SourceEffectProposal) -> Self {
        match value {
            crate::SourceEffectProposal::Finalization(value) => Self::Finalization(value),
            crate::SourceEffectProposal::Generation(value) => Self::Generation(value),
        }
    }
}

#[cfg(test)]
pub(super) fn rebuild_source_effect_result(
    proposal: &crate::SourceEffectProposal,
    derived_basis: EvidenceBasis,
    source_unchanged: bool,
) -> Result<crate::EffectResult> {
    rebuild_provider_source_effect_result(proposal.into(), derived_basis, source_unchanged)
}

#[cfg(test)]
pub(super) fn rebuild_provider_source_effect_result(
    proposal: ProviderSourceProposal<'_>,
    derived_basis: EvidenceBasis,
    source_unchanged: bool,
) -> Result<crate::EffectResult> {
    match proposal {
        ProviderSourceProposal::Verification(verification) => Ok(
            crate::EffectResult::Verification(VerificationEvidence::new(
                verification.profile(),
                derived_basis,
                verification.identity().clone(),
            )?),
        ),
        ProviderSourceProposal::Publication(publication) => Ok(crate::EffectResult::Publication(
            crate::PublicationEvidence::new(
                derived_basis,
                publication.artifact().clone(),
                publication.readback().clone(),
            ),
        )),
        ProviderSourceProposal::Cleanup(cleanup) => {
            Ok(crate::EffectResult::Cleanup(crate::CleanupEvidence::new(
                derived_basis,
                cleanup.publication().clone(),
                cleanup.process_cleanup().clone(),
                cleanup.cargo_clean().clone(),
            )))
        }
        ProviderSourceProposal::Finalization(finalization) => {
            if finalization.version().is_none() {
                if !source_unchanged {
                    return Err(CoreError::message(
                        ErrorKind::InvalidInput,
                        Phase::Repository,
                        "SemVer none contradicts derived finalization source changes",
                    ));
                }
            } else {
                if source_unchanged {
                    return Err(CoreError::message(
                        ErrorKind::InvalidInput,
                        Phase::Repository,
                        "SemVer transition lacks a derived finalization source change",
                    ));
                }
            }
            let verification = VerificationEvidence::new(
                finalization.verification().profile(),
                derived_basis,
                finalization.verification().identity().clone(),
            )?;
            Ok(crate::EffectResult::Finalization(
                crate::FinalizationEvidence::from_provider(
                    verification,
                    finalization.version().clone(),
                    finalization.manifests().clone(),
                )?,
            ))
        }
        ProviderSourceProposal::Generation(generation) => Ok(crate::EffectResult::Generation(
            crate::GenerationEvidence::new(derived_basis, generation.snapshot().clone()),
        )),
    }
}

pub(super) fn assignment_owns_source_mutation(assignment: &RoleAssignment) -> bool {
    assignment
        .completion_contract()
        .resolve()
        .is_some_and(|contract| {
            contract.executor() == crate::ExecutorKind::Worker
                && contract.basis_transition()
                    == crate::workflow::BasisTransitionPolicy::ImplementationSource
        })
}

pub(super) fn source_mutation_transition(
    action: crate::ActionKind,
) -> Option<crate::workflow::BasisTransitionPolicy> {
    crate::workflow::known_action_spec(action)
        .map(|spec| spec.basis_transition())
        .filter(|transition| *transition != crate::workflow::BasisTransitionPolicy::ReadOnly)
}

pub(super) fn assignment_physically_owns_repository(
    assignment: &RoleAssignment,
    repository: &RepositoryKey,
) -> bool {
    if !assignment_owns_source_mutation(assignment) {
        return false;
    }
    matches!(
        assignment.evidence(),
        AssignmentEvidence::Lifecycle(package)
            if package
                .repository_spans()
                .iter()
                .any(|span| span.repository() == repository)
    )
}

pub(super) fn effect_physically_owns_repository(
    assignment: &crate::EffectAssignment,
    repository: &RepositoryKey,
) -> bool {
    assignment
        .completion_contract()
        .resolve()
        .is_some_and(|contract| {
            contract.basis_transition() != crate::workflow::BasisTransitionPolicy::ReadOnly
                && assignment
                    .evidence()
                    .repository_spans()
                    .iter()
                    .any(|span| span.repository() == repository)
        })
}

pub(super) fn assignment_evidence_intersects(
    evidence: &AssignmentEvidence,
    repository: &RepositoryKey,
    impact: &RepositoryImpact,
) -> bool {
    match evidence {
        AssignmentEvidence::Candidate(candidate) => {
            source_basis_intersects(
                candidate.package().before_source_basis(),
                repository,
                impact,
            ) || source_basis_intersects(candidate.package().source_basis(), repository, impact)
        }
        AssignmentEvidence::Lifecycle(package) => {
            evidence_basis_intersects(package.basis(), repository, impact)
        }
        AssignmentEvidence::SourceReview(review) => {
            assignment_evidence_intersects(review.frozen(), repository, impact)
        }
    }
}

pub(super) fn evidence_basis_intersects(
    evidence: &EvidenceBasis,
    repository: &RepositoryKey,
    impact: &RepositoryImpact,
) -> bool {
    source_basis_intersects(evidence.implementation_source(), repository, impact)
        || evidence
            .finalization_source()
            .is_some_and(|basis| source_basis_intersects(basis, repository, impact))
}

pub(super) fn source_basis_intersects(
    basis: &SourceBasis,
    repository: &RepositoryKey,
    impact: &RepositoryImpact,
) -> bool {
    basis.revisions().iter().any(|revision| {
        revision.scope().repository() == repository.repository()
            && impact.intersects(revision.scope())
    })
}

pub(super) fn reject_caller_repository_spans(submission: &RoleSubmission) -> Result<()> {
    if matches!(
        submission,
        RoleSubmission::Implementation(outcome) if !outcome.repository_spans().is_empty()
    ) {
        Err(CoreError::message(
            ErrorKind::InvalidInput,
            Phase::Repository,
            "repository span evidence is derived by the core and cannot be caller-authored",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn role_submission_retry_matches(
    record: &crate::RoleAttemptRecord,
    caller: &RoleSubmission,
) -> bool {
    if reject_caller_repository_spans(caller).is_err() {
        return false;
    }
    if record.submission() == Some(caller) {
        return true;
    }
    let Some(stored_submission) = record.submission() else {
        return false;
    };
    if !role_submission_semantically_accepted(
        record.assignment().completion_contract(),
        Some(caller),
    )
    .is_ok_and(|accepted| accepted)
    {
        return stored_submission == caller
            && match record.assignment().evidence() {
                AssignmentEvidence::Lifecycle(_) => {
                    record.basis_after() == Some(&BasisObservation::Unknown)
                }
                AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => {
                    record.basis_after().is_none()
                }
            };
    }
    let (
        RoleSubmission::Implementation(stored),
        RoleSubmission::Implementation(caller),
        AssignmentEvidence::Lifecycle(package),
    ) = (stored_submission, caller, record.assignment().evidence())
    else {
        return false;
    };
    if !assignment_owns_source_mutation(record.assignment())
        || caller.status() != ImplementationStatus::Completed
        || stored.status() != caller.status()
        || stored.attempt() != caller.attempt()
    {
        return false;
    }
    let (Some(stored_verification), Some(caller_verification)) =
        (stored.verification(), caller.verification())
    else {
        return false;
    };
    caller_verification.basis() == package.basis()
        && stored_verification.profile() == caller_verification.profile()
        && stored_verification.identity() == caller_verification.identity()
        && evidence_basis_static_parts_match(
            stored_verification.basis(),
            caller_verification.basis(),
        )
}

#[cfg(test)]
pub(super) fn effect_submission_retry_matches(
    record: &crate::EffectRecord,
    caller: &crate::EffectSubmission,
) -> bool {
    let Some(stored) = record.submission() else {
        return false;
    };
    if !effect_submission_semantically_accepted(
        record.assignment().completion_contract(),
        Some(caller),
    )
    .is_ok_and(|accepted| accepted)
    {
        return stored == caller && record.basis_after() == Some(&BasisObservation::Unknown);
    }
    if record
        .assignment()
        .completion_contract()
        .resolve()
        .is_none_or(|contract| {
            contract.basis_transition() == crate::workflow::BasisTransitionPolicy::ReadOnly
        })
    {
        return stored == caller;
    }
    if !caller.repository_spans().is_empty() || stored.outcome() != caller.outcome() {
        return false;
    }
    if !effect_proposal_matches_frozen_basis(
        record.assignment().evidence().basis(),
        caller.proposal(),
    ) {
        return false;
    }
    match (stored.result(), caller.proposal()) {
        (Some(stored), Some(caller)) => effect_proposal_matches_result(stored, caller),
        _ => false,
    }
}

#[cfg(test)]
pub(super) fn effect_proposal_matches_frozen_basis(
    frozen: &EvidenceBasis,
    proposal: Option<&crate::SourceEffectProposal>,
) -> bool {
    proposal.is_some_and(|proposal| proposal.basis() == frozen)
}

#[cfg(test)]
pub(super) fn effect_proposal_matches_result(
    stored: &crate::EffectResult,
    caller: &crate::SourceEffectProposal,
) -> bool {
    match (stored, caller) {
        (
            crate::EffectResult::Finalization(stored),
            crate::SourceEffectProposal::Finalization(caller),
        ) => {
            stored.version() == caller.version()
                && stored.manifests() == caller.manifests()
                && stored.verification().profile() == caller.verification().profile()
                && stored.verification().identity() == caller.verification().identity()
                && evidence_basis_non_source_parts_match(
                    stored.verification().basis(),
                    caller.verification().basis(),
                )
                && stored.verification().basis().implementation_source()
                    == caller.verification().basis().implementation_source()
        }
        (
            crate::EffectResult::Generation(stored),
            crate::SourceEffectProposal::Generation(caller),
        ) => {
            stored.snapshot() == caller.snapshot()
                && evidence_basis_non_source_parts_match(stored.basis(), caller.basis())
                && stored.basis().implementation_source() == caller.basis().implementation_source()
        }
        _ => false,
    }
}

pub(super) fn evidence_basis_static_parts_match(
    left: &EvidenceBasis,
    right: &EvidenceBasis,
) -> bool {
    left.revisions() == right.revisions()
        && left.target_impact_generation() == right.target_impact_generation()
        && left.check_policy() == right.check_policy()
        && left.toolchain() == right.toolchain()
        && left.configuration() == right.configuration()
        && left.finalization_source() == right.finalization_source()
}

#[cfg(test)]
pub(super) fn evidence_basis_non_source_parts_match(
    left: &EvidenceBasis,
    right: &EvidenceBasis,
) -> bool {
    left.revisions() == right.revisions()
        && left.target_impact_generation() == right.target_impact_generation()
        && left.check_policy() == right.check_policy()
        && left.toolchain() == right.toolchain()
        && left.configuration() == right.configuration()
}

pub(super) fn observation_matches_span(
    observation: &pisct_git::RepositoryObservation,
    basis: &pisct_git::SpanBasis,
    evidence: &pisct_git::SpanEvidence,
) -> bool {
    observation.identity() == evidence.identity()
        && evidence.identity() == basis.identity()
        && observation.head().reference() == evidence.reference()
        && observation.head().commit() == evidence.head()
        && observation.head().tree() == evidence.head_tree()
        && observation.status() == basis.baseline_status()
        && evidence.scope() == basis.scope()
}

pub(super) fn span_changed_paths(
    evidence: &pisct_git::SpanEvidence,
) -> Result<crate::RepositoryPaths> {
    let paths = evidence
        .commits()
        .iter()
        .flat_map(|commit| commit.parent_diffs())
        .flat_map(|diff| diff.changes())
        .map(|change| change.path().clone())
        .collect::<BTreeSet<_>>();
    if paths.is_empty() {
        return Err(CoreError::message(
            ErrorKind::InvalidTransition,
            Phase::Repository,
            "completed source-mutating span contains no changed repository paths",
        ));
    }
    crate::RepositoryPaths::new(paths.into_iter().collect())
}
