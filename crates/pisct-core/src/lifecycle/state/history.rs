use super::dispatch::validate_submission_findings;
use super::*;
use crate::lifecycle::assignment::validate_exact_assignment_spans_for_contract;

impl LifecycleState {
    #[must_use]
    pub(crate) const fn new(project: ProjectPath) -> Self {
        Self {
            project,
            basis: LifecycleBasisState::Unestablished,
            role_attempts: BTreeMap::new(),
            effects: BTreeMap::new(),
            attestations: BTreeMap::new(),
            resolutions: BTreeMap::new(),
            execution_references: BTreeMap::new(),
        }
    }

    #[must_use]
    pub(crate) fn role_attempts(&self) -> impl ExactSizeIterator<Item = &RoleAttemptRecord> {
        self.role_attempts.values()
    }

    #[must_use]
    pub(crate) fn effects(&self) -> impl ExactSizeIterator<Item = &EffectRecord> {
        self.effects.values()
    }

    #[must_use]
    pub(crate) fn attestations(
        &self,
    ) -> impl ExactSizeIterator<Item = (&ExecutionReference, &AttestationRecord)> {
        self.attestations.iter()
    }

    pub(crate) fn attestation(&self, reference: &ExecutionReference) -> Option<&AttestationRecord> {
        self.attestations.get(reference)
    }

    pub(crate) fn execution_references(
        &self,
    ) -> impl ExactSizeIterator<Item = &ExecutionReference> {
        self.execution_references.values()
    }

    pub(crate) fn completion_references(&self) -> impl Iterator<Item = CompletionReference> + '_ {
        self.execution_references
            .iter()
            .filter_map(|(identity, reference)| {
                let completed = match identity {
                    CompatibilityExecutionIdentity::Role(attempt) => self
                        .role_attempts
                        .get(attempt)
                        .is_some_and(|record| !record.is_live()),
                    CompatibilityExecutionIdentity::ManagedEffect(checkout) => self
                        .effects
                        .get(checkout)
                        .is_some_and(|record| !record.is_live()),
                    CompatibilityExecutionIdentity::Attestation(_) => true,
                };
                completed.then(|| CompletionReference::new(reference.clone()))
            })
    }

    #[must_use]
    pub(crate) fn resolutions(&self) -> impl ExactSizeIterator<Item = &FindingResolution> {
        self.resolutions.values().map(ResolutionRecord::resolution)
    }

    pub(crate) fn resolution_binding_generations(&self) -> Result<BTreeSet<ProjectRevision>> {
        self.resolutions
            .values()
            .map(|record| {
                record
                    .bound_in()
                    .ok_or_else(|| corrupt("finding resolution lacks its planning binding"))
            })
            .collect()
    }

    /// Returns every exact frozen revision and planning-impact generation
    /// still named by a retained lifecycle assignment. The caller admits an
    /// alias only when that exact revision remains currently selected.
    pub(crate) fn demanded_impact_targets(&self) -> BTreeSet<(RevisionPath, ProjectRevision)> {
        let mut demanded = BTreeSet::new();
        for record in self.role_attempts.values() {
            let ActionTarget::Revision(target) = record.assignment().target() else {
                continue;
            };
            if let Some(basis) = record.assignment().evidence().basis() {
                demanded.insert((target, basis.target_impact_generation()));
            }
        }
        for record in self.effects.values() {
            let target = record.assignment().checkout().target();
            demanded.insert((
                target,
                record
                    .assignment()
                    .evidence()
                    .basis()
                    .target_impact_generation(),
            ));
        }
        for record in self.attestations.values() {
            let ActionTarget::Revision(target) = record.assignment().prompt().target() else {
                continue;
            };
            demanded.insert((
                target,
                record
                    .assignment()
                    .evidence()
                    .basis()
                    .target_impact_generation(),
            ));
        }
        demanded
    }

    pub(crate) fn resolution_record(&self, finding: FindingReference) -> Option<&ResolutionRecord> {
        self.resolutions.get(&finding)
    }

    #[cfg(test)]
    pub(crate) fn from_projection(
        projection: &LifecycleProjection,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let state = Self::from_projection_unchecked(projection)?;
        state.validate_history(limits)?;
        if state.to_projection(limits)? != *projection {
            return Err(corrupt("lifecycle projection is not canonical"));
        }
        Ok(state)
    }

    pub(crate) fn from_projection_unchecked(projection: &LifecycleProjection) -> Result<Self> {
        let role_attempts = projection
            .role_attempts()
            .iter()
            .cloned()
            .map(|record| (record.assignment().attempt(), record))
            .collect();
        let effects = projection
            .effects()
            .iter()
            .cloned()
            .map(|record| (record.assignment().checkout(), record))
            .collect();
        let resolutions = projection
            .resolutions()
            .iter()
            .cloned()
            .map(|resolution| (resolution.finding(), ResolutionRecord::unbound(resolution)))
            .collect();
        Ok(Self {
            project: projection.project(),
            basis: projection.basis().clone(),
            role_attempts,
            effects,
            attestations: BTreeMap::new(),
            resolutions,
            execution_references: BTreeMap::new(),
        })
    }

    pub(crate) fn bind_execution_reference(
        &mut self,
        identity: CompatibilityExecutionIdentity,
        reference: ExecutionReference,
    ) -> Result<()> {
        if reference.project().project() != self.project {
            return Err(corrupt(
                "lifecycle execution reference crosses project boundaries",
            ));
        }
        let identity_exists = match identity {
            CompatibilityExecutionIdentity::Role(attempt) => {
                self.role_attempts.contains_key(&attempt)
            }
            CompatibilityExecutionIdentity::ManagedEffect(checkout) => {
                self.effects.contains_key(&checkout)
            }
            CompatibilityExecutionIdentity::Attestation(ref reference) => {
                self.attestations.contains_key(reference)
            }
        };
        if !identity_exists {
            return Err(corrupt(
                "lifecycle execution reference has no compatibility record",
            ));
        }
        if self
            .execution_references
            .iter()
            .any(|(existing_identity, existing)| {
                existing_identity != &identity && existing == &reference
            })
        {
            return Err(corrupt(
                "multiple compatibility records claim one execution reference",
            ));
        }
        match self
            .execution_references
            .insert(identity, reference.clone())
        {
            Some(existing) if existing != reference => Err(corrupt(
                "one compatibility record names multiple execution references",
            )),
            Some(_) | None => Ok(()),
        }
    }

    pub(crate) fn bind_resolution_revision(
        &mut self,
        finding: FindingReference,
        bound_in: ProjectRevision,
    ) -> Result<()> {
        let record = self
            .resolutions
            .get_mut(&finding)
            .ok_or_else(|| corrupt("resolution binding has no compatibility record"))?;
        match record.bound_in {
            Some(existing) if existing != bound_in => Err(corrupt(
                "one finding resolution names multiple planning-revision bindings",
            )),
            Some(_) => Ok(()),
            None => {
                record.bound_in = Some(bound_in);
                Ok(())
            }
        }
    }

    pub(crate) fn execution_reference(
        &self,
        identity: CompatibilityExecutionIdentity,
    ) -> Option<&ExecutionReference> {
        self.execution_references.get(&identity)
    }

    pub(crate) fn insert_attestation(
        &mut self,
        reference: ExecutionReference,
        record: AttestationRecord,
    ) -> Result<()> {
        if reference.project().project() != self.project
            || record.assignment().prompt().target().project() != self.project
        {
            return Err(corrupt("attestation record crosses project boundaries"));
        }
        match self.attestations.insert(reference.clone(), record) {
            Some(_) => Err(corrupt("duplicate attestation execution reference")),
            None => self.bind_execution_reference(
                CompatibilityExecutionIdentity::Attestation(reference.clone()),
                reference,
            ),
        }
    }

    pub(crate) fn to_projection(&self, limits: &CoreLimits) -> Result<LifecycleProjection> {
        LifecycleProjection::new(
            self.project,
            self.basis.clone(),
            self.role_attempts.values().cloned().collect::<Vec<_>>(),
            self.effects.values().cloned().collect::<Vec<_>>(),
            self.resolutions
                .values()
                .map(ResolutionRecord::resolution)
                .cloned()
                .collect::<Vec<_>>(),
            limits,
        )
    }

    #[must_use]
    pub(crate) const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub(crate) const fn basis(&self) -> Option<&LifecycleBasisAuthority> {
        match &self.basis {
            LifecycleBasisState::Current(basis) => Some(basis),
            LifecycleBasisState::Unestablished | LifecycleBasisState::Unknown => None,
        }
    }

    #[must_use]
    pub(crate) const fn basis_state(&self) -> &LifecycleBasisState {
        &self.basis
    }

    /// All source-revision-bearing fields retained by lifecycle authority.
    /// Used only for cross-projection reload validation against repository
    /// history; derived currentness remains outside persistence.
    pub(crate) fn persisted_source_bases(&self) -> Vec<&SourceBasis> {
        let mut bases = Vec::new();
        if let LifecycleBasisState::Current(authority) = &self.basis {
            collect_authority_source_bases(authority, &mut bases);
        }
        for record in self.role_attempts.values() {
            collect_assignment_source_bases(record.assignment().evidence(), &mut bases);
            if let Some(submission) = record.submission() {
                collect_role_submission_source_bases(submission, &mut bases);
            }
            if let Some(BasisObservation::Known(authority)) = record.basis_after() {
                collect_authority_source_bases(authority, &mut bases);
            }
        }
        for record in self.effects.values() {
            collect_evidence_basis_source_bases(record.assignment().evidence().basis(), &mut bases);
            for span in record.assignment().repository_spans() {
                bases.push(span.source_basis());
            }
            if let Some(submission) = record.submission() {
                if let Some(result) = submission.result() {
                    collect_effect_result_source_bases(result, &mut bases);
                }
                for span in submission.repository_spans() {
                    bases.push(span.before_basis());
                    bases.push(span.after_basis());
                }
            }
            if let Some(BasisObservation::Known(authority)) = record.basis_after() {
                collect_authority_source_bases(authority, &mut bases);
            }
        }
        for record in self.attestations.values() {
            collect_evidence_basis_source_bases(record.assignment().evidence().basis(), &mut bases);
            for span in record.assignment().evidence().repository_spans() {
                bases.push(span.source_basis());
            }
            if let Some(BasisObservation::Known(authority)) = record.basis_after() {
                collect_authority_source_bases(authority, &mut bases);
            }
        }
        bases
    }

    pub(crate) fn establish_basis(
        &mut self,
        basis: LifecycleBasisAuthority,
    ) -> Result<LifecycleBasisAuthority> {
        if basis.finalization_source().is_some() {
            return Err(invalid(
                Phase::Normalize,
                "initial lifecycle basis cannot contain finalization source authority",
            ));
        }
        if !self.live_owners().is_empty() {
            return Err(invalid_transition(
                Phase::Derive,
                "evidence basis cannot change while lifecycle work is checked out",
            ));
        }
        match &self.basis {
            LifecycleBasisState::Unestablished => {
                self.basis = LifecycleBasisState::Current(basis.clone());
            }
            LifecycleBasisState::Current(current) if current == &basis => {}
            LifecycleBasisState::Current(_) => {
                return Err(conflict(
                    Phase::Derive,
                    "lifecycle basis is already established with different meaning",
                ));
            }
            LifecycleBasisState::Unknown => {
                return Err(invalid_transition(
                    Phase::Derive,
                    "unknown lifecycle basis requires explicit reconciliation",
                ));
            }
        }
        Ok(basis)
    }

    /// Reconciles source authority after an accepted planning candidate
    /// replaces the project's exact authored Git-scope selection.
    ///
    /// Planning confirmation is not lifecycle work and therefore supplies no
    /// terminal owner observation. Unestablished/unknown lifecycle state is
    /// retained. For current authority, identical source selection is a
    /// no-op; a changed selection installs the candidate's already-observed
    /// source authority and invalidates the finalization source plane. Exact
    /// unaffected scope revisions remain reusable through `covers` checks.
    pub(crate) fn reconcile_confirmed_source(&mut self, source: SourceBasis) {
        let LifecycleBasisState::Current(current) = &self.basis else {
            return;
        };
        if current.implementation_source() == &source {
            return;
        }
        self.basis = LifecycleBasisState::Current(LifecycleBasisAuthority::new(
            current.check_policy().clone(),
            current.toolchain().clone(),
            current.configuration().clone(),
            source,
            None,
        ));
    }

    pub(in crate::lifecycle) fn apply_terminal_observation(
        &mut self,
        observation: Option<BasisObservation>,
    ) {
        match observation {
            Some(BasisObservation::Known(basis)) => {
                self.basis = LifecycleBasisState::Current(basis);
            }
            Some(BasisObservation::Unknown) | None => {}
        }
    }

    pub(in crate::lifecycle) fn validate_recovery_observation(
        &self,
        observation: Option<&BasisObservation>,
    ) -> Result<()> {
        let exact = match (&self.basis, observation) {
            (LifecycleBasisState::Current(current), Some(BasisObservation::Known(observed))) => {
                current == observed
            }
            (LifecycleBasisState::Unknown, Some(BasisObservation::Unknown)) => true,
            (LifecycleBasisState::Current(_), Some(BasisObservation::Unknown)) => true,
            (
                LifecycleBasisState::Unestablished
                | LifecycleBasisState::Current(_)
                | LifecycleBasisState::Unknown,
                _,
            ) => false,
        };
        if exact {
            Ok(())
        } else {
            Err(stale(
                Phase::Derive,
                "return-only recovery must preserve known authority or explicitly mark it unknown",
            ))
        }
    }

    pub(crate) fn live_owners(&self) -> Vec<LiveLifecycleOwner> {
        let mut owners = self
            .role_attempts
            .values()
            .filter(|record| record.is_live())
            .map(|record| LiveLifecycleOwner::Role(record.assignment().attempt()))
            .chain(
                self.effects
                    .values()
                    .filter(|record| record.is_live())
                    .map(|record| LiveLifecycleOwner::Effect(record.assignment().checkout())),
            )
            .collect::<Vec<_>>();
        owners.sort_unstable();
        owners
    }

    pub(crate) fn live_execution_references(&self) -> Result<Vec<ExecutionReference>> {
        let mut references = Vec::new();
        for record in self
            .role_attempts
            .values()
            .filter(|record| record.is_live())
        {
            let identity = CompatibilityExecutionIdentity::Role(record.assignment().attempt());
            references.push(
                self.execution_references
                    .get(&identity)
                    .cloned()
                    .ok_or_else(|| corrupt("live role has no provider-neutral execution"))?,
            );
        }
        for record in self.effects.values().filter(|record| record.is_live()) {
            let identity =
                CompatibilityExecutionIdentity::ManagedEffect(record.assignment().checkout());
            references.push(
                self.execution_references
                    .get(&identity)
                    .cloned()
                    .ok_or_else(|| {
                        corrupt("live managed effect has no provider-neutral execution")
                    })?,
            );
        }
        references.sort_unstable();
        if references.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(corrupt(
                "multiple live owners share one execution reference",
            ));
        }
        Ok(references)
    }

    pub(crate) fn purge_subtree(
        &self,
        root: PlanningPath,
        retained_candidates: &BTreeSet<CandidateReference>,
    ) -> LifecyclePurgeChange {
        let in_subtree = |path: PlanningPath| crate::api::in_subtree(path, root);
        let mut removed = self
            .role_attempts
            .iter()
            .filter_map(|(attempt, record)| match record.assignment().target() {
                ActionTarget::Candidate(candidate) if !retained_candidates.contains(&candidate) => {
                    Some(*attempt)
                }
                ActionTarget::Candidate(_) => None,
                ActionTarget::Revision(revision) if in_subtree(revision.path()) => Some(*attempt),
                ActionTarget::Finding(finding)
                    if in_subtree(finding.review().revision().path()) =>
                {
                    Some(*attempt)
                }
                ActionTarget::Finding(_) | ActionTarget::Revision(_) => None,
            })
            .collect::<BTreeSet<_>>();
        let mut removed_effects = self
            .effects
            .keys()
            .copied()
            .filter(|checkout| in_subtree(checkout.target().path()))
            .collect::<BTreeSet<_>>();
        let mut removed_attestations = self
            .attestations
            .iter()
            .filter_map(|(reference, record)| {
                let target = record.assignment().prompt().target();
                match target {
                    ActionTarget::Candidate(candidate)
                        if !retained_candidates.contains(&candidate) =>
                    {
                        Some(reference.clone())
                    }
                    ActionTarget::Candidate(_) => None,
                    ActionTarget::Revision(revision) if in_subtree(revision.path()) => {
                        Some(reference.clone())
                    }
                    ActionTarget::Finding(finding)
                        if in_subtree(finding.review().revision().path()) =>
                    {
                        Some(reference.clone())
                    }
                    ActionTarget::Finding(_) | ActionTarget::Revision(_) => None,
                }
            })
            .collect::<BTreeSet<_>>();
        let mut removed_resolutions = self
            .resolutions
            .iter()
            .filter(|(finding, resolution)| {
                removed.contains(&finding.review())
                    || resolution
                        .targets()
                        .iter()
                        .any(|target| in_subtree(target.path()))
            })
            .map(|(finding, _)| *finding)
            .collect::<BTreeSet<_>>();
        loop {
            let before = (
                removed.len(),
                removed_effects.len(),
                removed_attestations.len(),
                removed_resolutions.len(),
            );
            for finding in self.resolutions.keys() {
                if removed.contains(&finding.review()) {
                    removed_resolutions.insert(*finding);
                }
            }
            for (attempt, record) in &self.role_attempts {
                if let ActionTarget::Finding(finding) = record.assignment().target()
                    && removed.contains(&finding.review())
                {
                    removed.insert(*attempt);
                    continue;
                }
                if evidence_references_removed_owner(
                    record.assignment().evidence(),
                    &removed,
                    &removed_effects,
                    &removed_attestations,
                ) || evidence_references_removed_resolution(
                    record.assignment().evidence(),
                    &removed_resolutions,
                ) {
                    removed.insert(*attempt);
                }
            }
            for (checkout, record) in &self.effects {
                if evidence_basis_references_removed_owner(
                    record.assignment().evidence(),
                    &removed,
                    &removed_effects,
                    &removed_attestations,
                ) || record
                    .assignment()
                    .evidence()
                    .rework_findings()
                    .iter()
                    .any(|finding| removed_resolutions.contains(finding))
                {
                    removed_effects.insert(*checkout);
                }
            }
            for (reference, record) in &self.attestations {
                if evidence_basis_references_removed_owner(
                    record.assignment().evidence(),
                    &removed,
                    &removed_effects,
                    &removed_attestations,
                ) || record
                    .assignment()
                    .evidence()
                    .rework_findings()
                    .iter()
                    .any(|finding| removed_resolutions.contains(finding))
                {
                    removed_attestations.insert(reference.clone());
                }
            }
            if before
                == (
                    removed.len(),
                    removed_effects.len(),
                    removed_attestations.len(),
                    removed_resolutions.len(),
                )
            {
                break;
            }
        }
        let identity_was_removed = |identity: &CompatibilityExecutionIdentity| match identity {
            CompatibilityExecutionIdentity::Role(attempt) => removed.contains(attempt),
            CompatibilityExecutionIdentity::ManagedEffect(checkout) => {
                removed_effects.contains(checkout)
            }
            CompatibilityExecutionIdentity::Attestation(reference) => {
                removed_attestations.contains(reference)
            }
        };
        let removed_executions = self
            .execution_references
            .iter()
            .filter(|(identity, _)| identity_was_removed(identity))
            .map(|(_, reference)| reference.clone())
            .collect::<Vec<_>>();
        let removed_completions = self
            .execution_references
            .iter()
            .filter(|(identity, _)| {
                identity_was_removed(identity)
                    && match identity {
                        CompatibilityExecutionIdentity::Role(attempt) => self
                            .role_attempts
                            .get(attempt)
                            .is_some_and(|record| !record.is_live()),
                        CompatibilityExecutionIdentity::ManagedEffect(checkout) => self
                            .effects
                            .get(checkout)
                            .is_some_and(|record| !record.is_live()),
                        CompatibilityExecutionIdentity::Attestation(_) => true,
                    }
            })
            .map(|(_, reference)| CompletionReference::new(reference.clone()))
            .collect::<Vec<_>>();
        LifecyclePurgeChange {
            lifecycle: LifecycleState {
                project: self.project,
                basis: self.basis.clone(),
                role_attempts: self
                    .role_attempts
                    .iter()
                    .filter(|(attempt, _)| !removed.contains(attempt))
                    .map(|(attempt, record)| (*attempt, record.clone()))
                    .collect(),
                effects: self
                    .effects
                    .iter()
                    .filter(|(checkout, _)| !removed_effects.contains(checkout))
                    .map(|(checkout, record)| (*checkout, record.clone()))
                    .collect(),
                attestations: self
                    .attestations
                    .iter()
                    .filter(|(reference, _)| !removed_attestations.contains(*reference))
                    .map(|(reference, record)| (reference.clone(), record.clone()))
                    .collect(),
                resolutions: self
                    .resolutions
                    .iter()
                    .filter(|(finding, _)| !removed_resolutions.contains(finding))
                    .map(|(finding, resolution)| (*finding, resolution.clone()))
                    .collect(),
                execution_references: self
                    .execution_references
                    .iter()
                    .filter(|(identity, _)| !identity_was_removed(identity))
                    .map(|(identity, reference)| (identity.clone(), reference.clone()))
                    .collect(),
            },
            removed_executions,
            removed_completions,
            removed_resolutions: removed_resolutions.into_iter().collect(),
        }
    }

    pub(crate) fn has_live_candidate_owner(&self, candidate: CandidateReference) -> bool {
        self.role_attempts.values().any(|record| {
            record.is_live() && record.assignment().evidence().candidate() == Some(candidate)
        })
    }

    pub(crate) fn locked_prefixes(&self) -> BTreeSet<PlanningPath> {
        let mut locked = BTreeSet::new();
        for attempt in self.role_attempts.keys() {
            let mut path = Some(attempt.revision().path());
            while let Some(current) = path {
                locked.insert(current);
                path = current.parent();
            }
        }
        locked
    }

    pub(crate) fn validate_history(&self, limits: &CoreLimits) -> Result<()> {
        if self.role_attempts.len()
            + self.effects.len()
            + self.attestations.len()
            + self.resolutions.len()
            > max_lifecycle_records(limits)
        {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Decode,
                "lifecycle history exceeds its persisted bound",
            ));
        }
        let mut execution_references = BTreeSet::new();
        for (identity, reference) in &self.execution_references {
            let identity_exists = match identity {
                CompatibilityExecutionIdentity::Role(attempt) => {
                    self.role_attempts.contains_key(attempt)
                }
                CompatibilityExecutionIdentity::ManagedEffect(checkout) => {
                    self.effects.contains_key(checkout)
                }
                CompatibilityExecutionIdentity::Attestation(attestation) => {
                    self.attestations.contains_key(attestation)
                }
            };
            if !identity_exists
                || reference.project().project() != self.project
                || !execution_references.insert(reference)
            {
                return Err(corrupt(
                    "lifecycle execution-reference index is dangling or nonunique",
                ));
            }
        }
        for record in self.role_attempts.values() {
            RoleAttemptRecord::from_completion_contract(
                record.assignment().clone(),
                record.submission().cloned(),
                record.basis_after().cloned(),
                record
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("role completion contract is unsupported"))?,
            )?;
        }
        for record in self.effects.values() {
            EffectRecord::from_completion_contract(
                record.assignment().clone(),
                record.submission().cloned(),
                record.basis_after().cloned(),
                record
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("effect completion contract is unsupported"))?,
            )?;
        }
        for (reference, record) in &self.attestations {
            if record.receipt().attested_at() != reference.opened_at() {
                return Err(corrupt(
                    "attestation receipt epoch contradicts its execution reference",
                ));
            }
            let prompt = record.assignment().prompt();
            let contract = record.assignment().completion_contract();
            let resolved = contract
                .resolve()
                .ok_or_else(|| corrupt("attestation completion contract is unsupported"))?;
            let definition = resolved.attestation().ok_or_else(|| {
                corrupt("attestation record does not name an attestation provider")
            })?;
            if definition.prompt(prompt.action(), prompt.target())? != *prompt {
                return Err(corrupt("attestation prompt contradicts its provider"));
            }
            AttestationRecord::new(
                record.assignment().clone(),
                record.receipt().clone(),
                record.basis_after().cloned(),
            )?;
        }
        let mut version_anchors =
            BTreeMap::<RevisionPath, (Option<SemanticVersion>, &SourceBasis)>::new();
        for record in self.effects.values() {
            let Some(claims) = effect_record_claims(record)? else {
                continue;
            };
            let _source_transition = claims.source_transition();
            let Some(result) = record.submission().and_then(EffectSubmission::result) else {
                continue;
            };
            if claims.artifact() != ArtifactClassification::Finalization {
                if claims.classifies_version() {
                    return Err(corrupt(
                        "completion classifies a version without a finalization artifact",
                    ));
                }
                continue;
            }
            if !claims.classifies_version() {
                return Err(corrupt(
                    "finalization artifact omits its version-classification claim",
                ));
            }
            let EffectResult::Finalization(decision) = result else {
                return Err(corrupt(
                    "finalization completion projected a different artifact payload",
                ));
            };
            let target = record.assignment().checkout().target();
            let decision = decision.version();
            let candidate = (decision.anchor_version(), decision.source_basis());
            if version_anchors
                .get(&target)
                .is_some_and(|anchor| *anchor != candidate)
            {
                return Err(corrupt(
                    "same-revision project finalization rework changes its SemVer/source anchor",
                ));
            }
            version_anchors.insert(target, candidate);
        }
        let findings = self.findings()?;
        for record in self.role_attempts.values() {
            match record.assignment().target() {
                ActionTarget::Finding(finding) => {
                    let Some(evidence) = record.assignment().evidence().source_review() else {
                        return Err(corrupt(
                            "adjudication assignment lacks its exact source-review provenance",
                        ));
                    };
                    let source_owner = evidence.source();
                    let source_attempt = source_owner.role_attempt().ok_or_else(|| {
                        corrupt("adjudication source-review owner is not a role attempt")
                    })?;
                    let source = self.role_attempts.get(&source_attempt).ok_or_else(|| {
                        corrupt("adjudication provenance references a missing role attempt")
                    })?;
                    let source_outcome = match source.submission() {
                        Some(RoleSubmission::Review(decision)) => {
                            Some(SourceReviewOutcome::Review(decision.verdict()))
                        }
                        Some(RoleSubmission::ArchitecturalReview(decision)) => {
                            Some(SourceReviewOutcome::ArchitecturalReview(decision.verdict()))
                        }
                        Some(RoleSubmission::Implementation(_))
                        | Some(RoleSubmission::Adjudication(_))
                        | Some(RoleSubmission::Returned(_))
                        | None => None,
                    };
                    if source_attempt != finding.review()
                        || source_owner.action() != source.assignment().action()
                        || source_owner.target() != source.assignment().target()
                        || source_owner.completion_contract()
                            != source.assignment().completion_contract()
                        || evidence.frozen() != source.assignment().evidence()
                        || Some(evidence.source_submission()) != source.submission()
                        || source_outcome != Some(evidence.source_outcome())
                        || evidence.finding_reference() != finding
                        || findings.get(&finding) != Some(evidence.finding())
                    {
                        return Err(corrupt(
                            "adjudication provenance contradicts its exact finding source",
                        ));
                    }
                }
                ActionTarget::Candidate(_) | ActionTarget::Revision(_) => {
                    if record.assignment().evidence().source_review().is_some()
                        || matches!(record.assignment().evidence(), AssignmentEvidence::Lifecycle(package) if !package.provenance().is_empty())
                    {
                        return Err(corrupt(
                            "non-adjudication assignment contains role-review provenance",
                        ));
                    }
                }
            }
        }
        for (target, evidence, completion_contract, target_kind) in self
            .role_attempts
            .values()
            .map(|record| {
                (
                    record.assignment().target(),
                    record.assignment().evidence().rework_findings(),
                    record.assignment().completion_contract(),
                    record.assignment().target_kind(),
                )
            })
            .chain(self.effects.values().map(|record| {
                (
                    ActionTarget::Revision(record.assignment().checkout().target()),
                    record.assignment().evidence().rework_findings(),
                    record.assignment().completion_contract(),
                    record.assignment().target_kind(),
                )
            }))
        {
            let contract = completion_contract
                .resolve()
                .ok_or_else(|| corrupt("assignment completion contract is unsupported"))?;
            for reference in evidence {
                let resolution = self
                    .resolutions
                    .get(reference)
                    .ok_or_else(|| corrupt("assignment consumes a missing rework resolution"))?;
                let finding = findings
                    .get(reference)
                    .ok_or_else(|| corrupt("assignment consumes missing finding evidence"))?;
                let exact_activation = match target {
                    ActionTarget::Candidate(candidate) => {
                        let Some(origin) = self.role_attempts.get(&reference.review()) else {
                            return Err(corrupt(
                                "candidate rework references a missing finding origin",
                            ));
                        };
                        let claims = role_record_claims(origin)?;
                        contract.assignment_basis() == AssignmentBasisMode::CandidatePackage
                            && origin.assignment().target() == ActionTarget::Candidate(candidate)
                            && claims.is_some_and(|claims| {
                                !claims.accepted()
                                    && claims.candidate_review().is_some()
                                    && claims
                                        .findings()
                                        .iter()
                                        .any(|claim| claim.reference() == *reference)
                            })
                    }
                    ActionTarget::Revision(revision) => {
                        contract.assignment_basis() == AssignmentBasisMode::Lifecycle
                            && target_kind.matches(revision.path().kind())
                            && revision == finding.subject()
                    }
                    ActionTarget::Finding(_) => false,
                };
                if resolution.kind() != ResolutionKind::SameVersionRetry || !exact_activation {
                    return Err(corrupt(
                        "assignment rework activation is not the exact finding binding",
                    ));
                }
            }
        }
        for record in self.resolutions.values() {
            let resolution = record.resolution();
            let Some(finding) = findings.get(&resolution.finding()) else {
                return Err(corrupt(
                    "a lifecycle resolution references a missing finding",
                ));
            };
            if finding.severity() != crate::FindingSeverity::Blocking {
                return Err(corrupt(
                    "an advisory finding cannot have a blocking resolution",
                ));
            }
            if resolution.kind() == ResolutionKind::SameVersionRetry {
                let origin = self
                    .role_attempts
                    .get(&resolution.finding().review())
                    .ok_or_else(|| corrupt("same-version resolution origin is missing"))?;
                let expected_target = match origin.assignment().target() {
                    ActionTarget::Candidate(candidate) => ActionTarget::Candidate(candidate),
                    ActionTarget::Revision(_) | ActionTarget::Finding(_) => {
                        ActionTarget::Revision(finding.subject())
                    }
                };
                let mut chains = BTreeMap::<
                    CompletionContractReference,
                    Vec<(CompatibilityExecutionIdentity, ActionTarget, bool)>,
                >::new();
                for record in self.role_attempts.values().filter(|record| {
                    record
                        .assignment()
                        .evidence()
                        .rework_findings()
                        .contains(&resolution.finding())
                }) {
                    chains
                        .entry(record.assignment().completion_contract())
                        .or_default()
                        .push((
                            CompatibilityExecutionIdentity::Role(record.assignment().attempt()),
                            record.assignment().target(),
                            role_submission_semantically_accepted(
                                record.assignment().completion_contract(),
                                record.submission(),
                            )?,
                        ));
                }
                for record in self.effects.values().filter(|record| {
                    record
                        .assignment()
                        .evidence()
                        .rework_findings()
                        .contains(&resolution.finding())
                }) {
                    chains
                        .entry(record.assignment().completion_contract())
                        .or_default()
                        .push((
                            CompatibilityExecutionIdentity::ManagedEffect(
                                record.assignment().checkout(),
                            ),
                            ActionTarget::Revision(record.assignment().checkout().target()),
                            effect_submission_semantically_accepted(
                                record.assignment().completion_contract(),
                                record.submission(),
                            )?,
                        ));
                }
                for chain in chains.values_mut() {
                    chain.sort_by(|(left, _, _), (right, _, _)| {
                        match (
                            self.execution_reference(left.clone()),
                            self.execution_reference(right.clone()),
                        ) {
                            (Some(left), Some(right)) => left.opened_at().cmp(&right.opened_at()),
                            (Some(_), None) => std::cmp::Ordering::Less,
                            (None, Some(_)) => std::cmp::Ordering::Greater,
                            (None, None) => left.cmp(right),
                        }
                    });
                    let mut accepted = false;
                    for (_, target, terminal_accepted) in chain {
                        if *target != expected_target {
                            return Err(corrupt(
                                "same-version retry carrier targets the wrong frozen revision",
                            ));
                        }
                        if accepted {
                            return Err(corrupt(
                                "same-version finding is reused after an accepted retry",
                            ));
                        }
                        accepted = *terminal_accepted;
                    }
                }
            }
        }
        Ok(())
    }

    /// Cross-validates normalized lifecycle history against the complete
    /// authoritative planning context and every immutable candidate package.
    /// This is required after projection rebuild; local record decoding alone
    /// cannot prove package equality or cross-record artifact lineage.
    pub(crate) fn validate_against_context(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        candidate_packages: &BTreeMap<CandidateReference, crate::PlanningReviewPackage>,
        immutable_revisions: &BTreeSet<RevisionPath>,
        limits: &CoreLimits,
    ) -> Result<()> {
        self.validate_history(limits)?;
        self.validate_context(context)?;
        let require_revision = |revision: RevisionPath| {
            if immutable_revisions.contains(&revision) {
                Ok(())
            } else {
                Err(corrupt(
                    "lifecycle history references a missing immutable planning document",
                ))
            }
        };
        for record in self.role_attempts.values() {
            require_revision(record.assignment().attempt().revision())?;
            match record.assignment().evidence() {
                AssignmentEvidence::Candidate(evidence) => {
                    let expected =
                        candidate_packages
                            .get(&evidence.candidate())
                            .ok_or_else(|| {
                                corrupt(
                                    "candidate assignment lacks its authoritative planning package",
                                )
                            })?;
                    if evidence.package() != expected {
                        return Err(corrupt(
                            "candidate assignment package differs from authoritative planning",
                        ));
                    }
                }
                AssignmentEvidence::Lifecycle(package) => {
                    package.validate_limits(limits)?;
                    validate_exact_assignment_spans_for_contract(
                        context,
                        record.assignment().target().revision(),
                        Some(package),
                        package.repository_spans(),
                        record
                            .assignment()
                            .completion_contract()
                            .resolve()
                            .ok_or_else(|| corrupt("role completion contract is unsupported"))?,
                    )?;
                    self.validate_reviewed_spans(package, limits)?;
                    for revision in package.basis().revisions() {
                        require_revision(*revision)?;
                    }
                    for owner in package.prerequisites().iter().chain(package.provenance()) {
                        require_revision(owner.target().revision())?;
                    }
                }
                AssignmentEvidence::SourceReview(evidence) => match evidence.frozen() {
                    AssignmentEvidence::Candidate(candidate) => {
                        let expected = candidate_packages.get(&candidate.candidate()).ok_or_else(
                            || {
                                corrupt(
                                    "adjudication source lacks its authoritative candidate package",
                                )
                            },
                        )?;
                        if candidate.package() != expected {
                            return Err(corrupt(
                                "adjudication source candidate package differs from authoritative planning",
                            ));
                        }
                    }
                    AssignmentEvidence::Lifecycle(package) => {
                        package.validate_limits(limits)?;
                        self.validate_reviewed_spans(package, limits)?;
                        for revision in package.basis().revisions() {
                            require_revision(*revision)?;
                        }
                        for owner in package.prerequisites().iter().chain(package.provenance()) {
                            require_revision(owner.target().revision())?;
                        }
                    }
                    AssignmentEvidence::SourceReview(_) => {
                        return Err(corrupt("source-review evidence cannot nest"));
                    }
                },
            }
            if let Some(submission) = record.submission() {
                validate_role_submission(record.assignment(), submission)?;
                validate_submission_findings(submission, record.assignment(), context, limits)?;
            }
        }
        for record in self.effects.values() {
            require_revision(record.assignment().checkout().target())?;
            record.assignment().evidence().validate_limits(limits)?;
            validate_exact_assignment_spans_for_contract(
                context,
                record.assignment().checkout().target(),
                Some(record.assignment().evidence()),
                record.assignment().evidence().repository_spans(),
                record
                    .assignment()
                    .completion_contract()
                    .resolve()
                    .ok_or_else(|| corrupt("effect completion contract is unsupported"))?,
            )?;
            self.validate_reviewed_spans(record.assignment().evidence(), limits)?;
            for revision in record.assignment().evidence().basis().revisions() {
                require_revision(*revision)?;
            }
            for owner in record
                .assignment()
                .evidence()
                .prerequisites()
                .iter()
                .chain(record.assignment().evidence().provenance())
            {
                require_revision(owner.target().revision())?;
            }
            if let Some(submission) = record.submission() {
                self.validate_effect_artifact_chain(record.assignment(), submission)?;
            }
        }
        for finding in self.findings()?.values() {
            require_revision(finding.subject())?;
        }
        for record in self.resolutions.values() {
            let resolution = record.resolution();
            for target in resolution.targets() {
                require_revision(*target)?;
            }
        }
        self.machine_facts(project, context)?.machine()?;
        Ok(())
    }

    pub(in crate::lifecycle) fn validate_reviewed_spans(
        &self,
        package: &EvidencePackage,
        limits: &CoreLimits,
    ) -> Result<()> {
        let expected = self.implementation_attempt_closure(package.prerequisites(), limits)?;
        if expected.as_slice() != package.reviewed_spans() {
            return Err(corrupt(
                "assignment package does not freeze the exact implementation-attempt closure",
            ));
        }
        Ok(())
    }

    pub(in crate::lifecycle) fn implementation_attempt_closure(
        &self,
        roots: &[PrerequisiteEvidence],
        limits: &CoreLimits,
    ) -> Result<Vec<ImplementationSpanEvidence>> {
        let mut pending = roots.iter().cloned().collect::<BTreeSet<_>>();
        let limit = limits.max_mutations_per_transition();
        if pending.len() > limit {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "transitive prerequisite owner closure exceeds its configured limit",
            ));
        }
        let mut visited = BTreeSet::new();
        let mut implementations = BTreeSet::new();
        while let Some(owner) = pending.pop_first() {
            if !visited.insert(owner.clone()) {
                continue;
            }
            if visited.len() > limit {
                return Err(CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Normalize,
                    "transitive prerequisite owner closure exceeds its configured limit",
                ));
            }
            if let Some(attempt) = owner.role_attempt() {
                let record = self.role_attempts.get(&attempt).ok_or_else(|| {
                    corrupt("implementation closure references a missing role attempt")
                })?;
                if record.assignment().action() != owner.action()
                    || record.assignment().target() != owner.target()
                    || record.assignment().completion_contract() != owner.completion_contract()
                {
                    return Err(corrupt(
                        "implementation closure prerequisite contradicts its frozen role execution",
                    ));
                }
                if !role_submission_semantically_accepted(
                    record.assignment().completion_contract(),
                    record.submission(),
                )? {
                    return Err(corrupt(
                        "implementation closure crosses a nonaccepted role outcome",
                    ));
                }
                if matches!(
                    record.submission(),
                    Some(RoleSubmission::Implementation(outcome))
                        if outcome.status() == ImplementationStatus::Completed
                ) {
                    implementations.insert(ImplementationSpanEvidence::new(attempt)?);
                }
                for prerequisite in record.assignment().evidence().prerequisites() {
                    if !visited.contains(prerequisite)
                        && pending.insert(prerequisite.clone())
                        && visited.len() + pending.len() > limit
                    {
                        return Err(CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Normalize,
                            "transitive prerequisite owner closure exceeds its configured limit",
                        ));
                    }
                }
            } else if let Some(checkout) = owner.effect_checkout() {
                let record = self.effects.get(&checkout).ok_or_else(|| {
                    corrupt("implementation closure references a missing external effect")
                })?;
                if record.assignment().action() != owner.action()
                    || ActionTarget::Revision(record.assignment().checkout().target())
                        != owner.target()
                    || record.assignment().completion_contract() != owner.completion_contract()
                {
                    return Err(corrupt(
                        "implementation closure prerequisite contradicts its frozen effect execution",
                    ));
                }
                if !effect_submission_semantically_accepted(
                    record.assignment().completion_contract(),
                    record.submission(),
                )? {
                    return Err(corrupt(
                        "implementation closure crosses a nonaccepted external effect",
                    ));
                }
                for prerequisite in record.assignment().evidence().prerequisites() {
                    if !visited.contains(prerequisite)
                        && pending.insert(prerequisite.clone())
                        && visited.len() + pending.len() > limit
                    {
                        return Err(CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Normalize,
                            "transitive prerequisite owner closure exceeds its configured limit",
                        ));
                    }
                }
            } else if let Some(completion) = owner.completion_reference() {
                let record = self
                    .attestations
                    .get(completion.execution())
                    .ok_or_else(|| {
                        corrupt("implementation closure references a missing attestation")
                    })?;
                if record.assignment().prompt().action() != owner.action()
                    || record.assignment().prompt().target() != owner.target()
                    || record.assignment().completion_contract() != owner.completion_contract()
                    || !record
                        .assignment()
                        .completion_contract()
                        .project(crate::workflow::CompletionSubmission::Attestation(
                            record.receipt(),
                        ))?
                        .accepted()
                {
                    return Err(corrupt(
                        "implementation closure prerequisite contradicts its frozen attestation",
                    ));
                }
                for prerequisite in record.assignment().evidence().prerequisites() {
                    if !visited.contains(prerequisite)
                        && pending.insert(prerequisite.clone())
                        && visited.len() + pending.len() > limit
                    {
                        return Err(CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Normalize,
                            "transitive prerequisite owner closure exceeds its configured limit",
                        ));
                    }
                }
            } else {
                return Err(corrupt(
                    "implementation closure contains an ownerless prerequisite receipt",
                ));
            }
        }
        if implementations.len() > limit {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "implementation-attempt closure exceeds its configured limit",
            ));
        }
        Ok(implementations.into_iter().collect())
    }

    pub(in crate::lifecycle) fn findings(&self) -> Result<BTreeMap<FindingReference, Finding>> {
        let mut findings = BTreeMap::new();
        for record in self.role_attempts.values() {
            let Some(claims) = role_record_claims(record)? else {
                continue;
            };
            for claim in claims.findings() {
                let _classification = claim.architectural_change_kind();
                if findings
                    .insert(claim.reference(), claim.finding().clone())
                    .is_some()
                {
                    return Err(corrupt("completion providers projected duplicate findings"));
                }
            }
        }
        Ok(findings)
    }

    /// Whether one retained finding still belongs to the exact completion
    /// contract selected by the active workflow declaration. Retired provider
    /// findings remain immutable history but cannot grant new authority.
    pub(in crate::lifecycle) fn finding_is_actionable(
        &self,
        finding: FindingReference,
    ) -> Result<bool> {
        let Some(origin) = self.role_attempts.get(&finding.review()) else {
            return Ok(false);
        };
        if !origin.assignment().contract_is_current() {
            return Ok(false);
        }
        Ok(role_record_claims(origin)?.is_some_and(|claims| {
            claims
                .findings()
                .iter()
                .any(|claim| claim.reference() == finding)
        }))
    }

    pub(in crate::lifecycle) fn actionable_findings(
        &self,
    ) -> Result<BTreeMap<FindingReference, Finding>> {
        let mut actionable = BTreeMap::new();
        for (reference, finding) in self.findings()? {
            if self.finding_is_actionable(reference)? {
                actionable.insert(reference, finding);
            }
        }
        Ok(actionable)
    }

    pub(crate) fn role_assignment_is_actionable(
        &self,
        assignment: &RoleAssignment,
    ) -> Result<bool> {
        if !assignment.contract_is_current()
            || !self.rework_findings_are_actionable(assignment.evidence().rework_findings())?
        {
            return Ok(false);
        }
        match assignment.target() {
            ActionTarget::Finding(finding) => self.finding_is_actionable(finding),
            ActionTarget::Candidate(_) | ActionTarget::Revision(_) => Ok(true),
        }
    }

    pub(crate) fn effect_assignment_is_actionable(
        &self,
        assignment: &EffectAssignment,
    ) -> Result<bool> {
        Ok(assignment.contract_is_current()
            && self.rework_findings_are_actionable(assignment.evidence().rework_findings())?)
    }

    fn rework_findings_are_actionable(&self, findings: &[FindingReference]) -> Result<bool> {
        for finding in findings {
            if !self.finding_is_actionable(*finding)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn prerequisite_owner_removed(
    prerequisite: &PrerequisiteEvidence,
    roles: &BTreeSet<RoleAttemptPath>,
    effects: &BTreeSet<EffectCheckout>,
    attestations: &BTreeSet<ExecutionReference>,
) -> bool {
    prerequisite
        .role_attempt()
        .is_some_and(|attempt| roles.contains(&attempt))
        || prerequisite
            .effect_checkout()
            .is_some_and(|checkout| effects.contains(&checkout))
        || prerequisite
            .completion_reference()
            .is_some_and(|completion| attestations.contains(completion.execution()))
}

fn evidence_basis_references_removed_owner(
    evidence: &EvidencePackage,
    roles: &BTreeSet<RoleAttemptPath>,
    effects: &BTreeSet<EffectCheckout>,
    attestations: &BTreeSet<ExecutionReference>,
) -> bool {
    evidence
        .prerequisites()
        .iter()
        .chain(evidence.provenance())
        .any(|owner| prerequisite_owner_removed(owner, roles, effects, attestations))
        || evidence
            .rework_findings()
            .iter()
            .any(|finding| roles.contains(&finding.review()))
        || evidence
            .reviewed_spans()
            .iter()
            .any(|span| roles.contains(&span.attempt()))
}

fn evidence_references_removed_owner(
    evidence: &AssignmentEvidence,
    roles: &BTreeSet<RoleAttemptPath>,
    effects: &BTreeSet<EffectCheckout>,
    attestations: &BTreeSet<ExecutionReference>,
) -> bool {
    match evidence {
        AssignmentEvidence::Candidate(candidate) => candidate
            .rework_findings()
            .iter()
            .any(|finding| roles.contains(&finding.review())),
        AssignmentEvidence::Lifecycle(evidence) => {
            evidence_basis_references_removed_owner(evidence, roles, effects, attestations)
        }
        AssignmentEvidence::SourceReview(evidence) => {
            prerequisite_owner_removed(&evidence.source(), roles, effects, attestations)
                || roles.contains(&evidence.finding_reference().review())
                || evidence_references_removed_owner(
                    evidence.frozen(),
                    roles,
                    effects,
                    attestations,
                )
        }
    }
}

fn evidence_references_removed_resolution(
    evidence: &AssignmentEvidence,
    resolutions: &BTreeSet<FindingReference>,
) -> bool {
    evidence
        .rework_findings()
        .iter()
        .any(|finding| resolutions.contains(finding))
        || evidence.source_review().is_some_and(|source| {
            evidence_references_removed_resolution(source.frozen(), resolutions)
        })
}

pub(in crate::lifecycle) fn collect_authority_source_bases<'a>(
    authority: &'a LifecycleBasisAuthority,
    bases: &mut Vec<&'a SourceBasis>,
) {
    bases.push(authority.implementation_source());
    if let Some(source) = authority.finalization_source() {
        bases.push(source);
    }
}

pub(in crate::lifecycle) fn collect_evidence_basis_source_bases<'a>(
    basis: &'a EvidenceBasis,
    bases: &mut Vec<&'a SourceBasis>,
) {
    bases.push(basis.implementation_source());
    if let Some(source) = basis.finalization_source() {
        bases.push(source);
    }
}

pub(in crate::lifecycle) fn collect_assignment_source_bases<'a>(
    evidence: &'a AssignmentEvidence,
    bases: &mut Vec<&'a SourceBasis>,
) {
    match evidence {
        AssignmentEvidence::Candidate(candidate) => {
            bases.push(candidate.package().before_source_basis());
            bases.push(candidate.package().source_basis());
        }
        AssignmentEvidence::Lifecycle(package) => {
            collect_evidence_basis_source_bases(package.basis(), bases);
            for span in package.repository_spans() {
                bases.push(span.source_basis());
            }
        }
        AssignmentEvidence::SourceReview(source) => {
            collect_assignment_source_bases(source.frozen(), bases);
        }
    }
}

pub(in crate::lifecycle) fn collect_role_submission_source_bases<'a>(
    submission: &'a RoleSubmission,
    bases: &mut Vec<&'a SourceBasis>,
) {
    if let RoleSubmission::Implementation(outcome) = submission {
        if let Some(verification) = outcome.verification() {
            collect_evidence_basis_source_bases(verification.basis(), bases);
        }
        for span in outcome.repository_spans() {
            bases.push(span.before_basis());
            bases.push(span.after_basis());
        }
    }
}

pub(in crate::lifecycle) fn collect_effect_result_source_bases<'a>(
    result: &'a EffectResult,
    bases: &mut Vec<&'a SourceBasis>,
) {
    collect_evidence_basis_source_bases(result.basis(), bases);
    if let EffectResult::Finalization(finalization) = result {
        bases.push(finalization.version().source_basis());
    }
}
