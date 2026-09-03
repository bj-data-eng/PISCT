use serde::{Deserialize, Serialize};

use super::*;

/// Natural identity of one admitted lifecycle execution.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExecutionReference {
    project: ProjectKey,
    opened_at: ProjectEpoch,
}

impl ExecutionReference {
    #[must_use]
    pub const fn new(project: ProjectKey, opened_at: ProjectEpoch) -> Self {
        Self { project, opened_at }
    }

    #[must_use]
    pub const fn project(&self) -> &ProjectKey {
        &self.project
    }

    #[must_use]
    pub const fn opened_at(&self) -> ProjectEpoch {
        self.opened_at
    }
}

/// Exact execution completed by one immutable terminal outcome.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CompletionReference {
    execution: ExecutionReference,
}

impl CompletionReference {
    #[must_use]
    pub const fn new(execution: ExecutionReference) -> Self {
        Self { execution }
    }

    #[must_use]
    pub const fn execution(&self) -> &ExecutionReference {
        &self.execution
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ExecutionAssignment {
    Role(RoleAssignment),
    ManagedEffect(EffectAssignment),
    Attestation(AttestationAssignment),
}

impl ExecutionAssignment {
    pub(crate) fn target(&self) -> ActionTarget {
        match self {
            Self::Role(value) => value.target(),
            Self::ManagedEffect(value) => ActionTarget::Revision(value.checkout().target()),
            Self::Attestation(value) => value.prompt().target(),
        }
    }

    pub(crate) fn role(&self) -> Option<&RoleAssignment> {
        match self {
            Self::Role(value) => Some(value),
            Self::ManagedEffect(_) => None,
            Self::Attestation(_) => None,
        }
    }

    pub(crate) fn effect(&self) -> Option<&EffectAssignment> {
        match self {
            Self::Role(_) => None,
            Self::ManagedEffect(value) => Some(value),
            Self::Attestation(_) => None,
        }
    }

    pub(crate) fn action(&self) -> ActionKind {
        match self {
            Self::Role(value) => value.action(),
            Self::ManagedEffect(value) => value.action(),
            Self::Attestation(value) => value.prompt().action(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ExecutionRecord {
    reference: ExecutionReference,
    contract: CompletionContractReference,
    target_kind: TargetKind,
    assignment: ExecutionAssignment,
}

impl ExecutionRecord {
    pub(crate) fn new(
        reference: ExecutionReference,
        contract: CompletionContractReference,
        target_kind: TargetKind,
        assignment: ExecutionAssignment,
    ) -> Result<Self> {
        let resolved = contract.resolve().ok_or_else(|| {
            corrupt("execution names an unsupported completion contract revision")
        })?;
        if resolved.target() != target_kind {
            return Err(corrupt(
                "execution target kind contradicts its completion contract",
            ));
        }
        if assignment.target().project() != reference.project().project() {
            return Err(corrupt("execution assignment crosses project boundaries"));
        }
        validate_target(target_kind, assignment.target())
            .map_err(|error| corrupt(format!("execution target is invalid: {error}")))?;
        let correct_provider = match &assignment {
            ExecutionAssignment::Role(value) => {
                resolved.executor().role() == Some(value.attempt().role())
                    && value.completion_contract() == contract
                    && value.target_kind() == target_kind
            }
            ExecutionAssignment::ManagedEffect(value) => {
                resolved.executor() == crate::ExecutorKind::ExternalEffect
                    && value.completion_contract() == contract
                    && value.target_kind() == target_kind
            }
            ExecutionAssignment::Attestation(value) => match resolved.attestation() {
                Some(definition) => {
                    value.completion_contract() == contract
                        && value.target_kind() == target_kind
                        && definition.prompt(value.prompt().action(), value.prompt().target())?
                            == *value.prompt()
                }
                None => false,
            },
        };
        if !correct_provider {
            return Err(corrupt(
                "execution assignment contradicts its completion provider",
            ));
        }
        Ok(Self {
            reference,
            contract,
            target_kind,
            assignment,
        })
    }

    pub(crate) const fn reference(&self) -> &ExecutionReference {
        &self.reference
    }

    pub(crate) const fn contract(&self) -> CompletionContractReference {
        self.contract
    }

    pub(crate) const fn target_kind(&self) -> TargetKind {
        self.target_kind
    }

    pub(crate) const fn assignment(&self) -> &ExecutionAssignment {
        &self.assignment
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CompletionPayload {
    Role(RoleSubmission),
    ManagedEffect(Box<EffectSubmission>),
    Attestation(AttestationReceipt),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompletionRecord {
    reference: CompletionReference,
    completed_at: ProjectEpoch,
    payload: CompletionPayload,
    basis_after: Option<BasisObservation>,
}

impl CompletionRecord {
    pub(crate) fn new(
        reference: CompletionReference,
        completed_at: ProjectEpoch,
        payload: CompletionPayload,
        basis_after: Option<BasisObservation>,
        execution: &ExecutionRecord,
    ) -> Result<Self> {
        if reference.execution() != execution.reference() {
            return Err(corrupt("completion references a different execution"));
        }
        let atomic_attestation = matches!(
            (execution.assignment(), &payload),
            (
                ExecutionAssignment::Attestation(_),
                CompletionPayload::Attestation(_)
            )
        );
        if completed_at < execution.reference().opened_at()
            || (completed_at == execution.reference().opened_at() && !atomic_attestation)
        {
            return Err(corrupt("completion epoch must follow its execution epoch"));
        }
        let contract = execution.contract().resolve().ok_or_else(|| {
            corrupt("completion names an unsupported completion contract revision")
        })?;
        match (execution.assignment(), &payload) {
            (ExecutionAssignment::Role(assignment), CompletionPayload::Role(submission)) => {
                RoleAttemptRecord::from_completion_contract(
                    assignment.clone(),
                    Some(submission.clone()),
                    basis_after.clone(),
                    contract,
                )?;
            }
            (
                ExecutionAssignment::ManagedEffect(assignment),
                CompletionPayload::ManagedEffect(submission),
            ) => {
                EffectRecord::from_completion_contract(
                    assignment.clone(),
                    Some((**submission).clone()),
                    basis_after.clone(),
                    contract,
                )?;
            }
            (
                ExecutionAssignment::Attestation(assignment),
                CompletionPayload::Attestation(receipt),
            ) => {
                AttestationRecord::new(assignment.clone(), receipt.clone(), basis_after.clone())?;
                execution
                    .contract()
                    .project(CompletionSubmission::Attestation(receipt))?;
            }
            _ => {
                return Err(corrupt(
                    "completion payload contradicts its execution provider",
                ));
            }
        }
        Ok(Self {
            reference,
            completed_at,
            payload,
            basis_after,
        })
    }

    pub(crate) const fn reference(&self) -> &CompletionReference {
        &self.reference
    }

    pub(crate) const fn completed_at(&self) -> ProjectEpoch {
        self.completed_at
    }

    pub(crate) const fn payload(&self) -> &CompletionPayload {
        &self.payload
    }

    pub(crate) const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn for_basis_test(
        reference: CompletionReference,
        completed_at: ProjectEpoch,
        payload: CompletionPayload,
        basis_after: Option<BasisObservation>,
    ) -> Self {
        Self {
            reference,
            completed_at,
            payload,
            basis_after,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum PersistedAssignmentEvidence {
    Candidate(CandidateAssignmentEvidence),
    Lifecycle(PersistedEvidencePackage),
    SourceReview(Box<PersistedSourceReviewEvidence>),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedEvidencePackage {
    basis: EvidenceBasis,
    prerequisites: Box<[CompletionReference]>,
    provenance: Box<[CompletionReference]>,
    rework_findings: Box<[FindingReference]>,
    repository_spans: Box<[RepositorySpanBasis]>,
    reviewed_spans: Box<[ImplementationSpanEvidence]>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedSourceReviewEvidence {
    source: CompletionReference,
    frozen: PersistedAssignmentEvidence,
    source_outcome: SourceReviewOutcome,
    finding_reference: FindingReference,
    finding: Finding,
    architectural_change_kind: Option<ArchitecturalChangeKind>,
}

impl PersistedAssignmentEvidence {
    fn from_evidence<Resolve>(evidence: &AssignmentEvidence, resolve: &Resolve) -> Result<Self>
    where
        Resolve: Fn(PrerequisiteEvidence) -> Result<CompletionReference>,
    {
        Ok(match evidence {
            AssignmentEvidence::Candidate(value) => Self::Candidate(value.clone()),
            AssignmentEvidence::Lifecycle(value) => {
                Self::Lifecycle(PersistedEvidencePackage::from_evidence(value, resolve)?)
            }
            AssignmentEvidence::SourceReview(value) => {
                Self::SourceReview(Box::new(PersistedSourceReviewEvidence {
                    source: resolve(value.source())?,
                    frozen: Self::from_evidence(value.frozen(), resolve)?,
                    source_outcome: value.source_outcome(),
                    finding_reference: value.finding_reference(),
                    finding: value.finding().clone(),
                    architectural_change_kind: value.architectural_change_kind(),
                }))
            }
        })
    }

    fn into_evidence<'a, Resolve>(self, resolve: &Resolve) -> Result<AssignmentEvidence>
    where
        Resolve: Fn(&CompletionReference) -> Result<(&'a ExecutionRecord, &'a CompletionRecord)>,
    {
        Ok(match self {
            Self::Candidate(value) => AssignmentEvidence::Candidate(value),
            Self::Lifecycle(value) => AssignmentEvidence::Lifecycle(value.into_evidence(resolve)?),
            Self::SourceReview(value) => {
                let PersistedSourceReviewEvidence {
                    source,
                    frozen,
                    source_outcome,
                    finding_reference,
                    finding,
                    architectural_change_kind,
                } = *value;
                let (execution, completion) = resolve(&source)?;
                let source_assignment = execution.assignment().role().ok_or_else(|| {
                    corrupt("source-review evidence references a non-role completion")
                })?;
                let CompletionPayload::Role(source_submission) = completion.payload() else {
                    return Err(corrupt(
                        "source-review evidence references a non-role completion",
                    ));
                };
                let source_prerequisite =
                    PrerequisiteEvidence::from_role_assignment(source_assignment)?;
                let frozen = frozen.into_evidence(resolve)?;
                if &frozen != source_assignment.evidence() {
                    return Err(corrupt(
                        "source-review evidence does not freeze its exact source assignment",
                    ));
                }
                let source_contract = execution.contract().resolve().ok_or_else(|| {
                    corrupt("source-review evidence names an unsupported completion contract")
                })?;
                let rebuilt = SourceReviewAssignmentEvidence::from_frozen_completion(
                    source_prerequisite,
                    frozen,
                    source_submission.clone(),
                    finding_reference,
                    source_contract,
                )?;
                if rebuilt.source_outcome() != source_outcome
                    || rebuilt.finding() != &finding
                    || rebuilt.architectural_change_kind() != architectural_change_kind
                {
                    return Err(corrupt(
                        "source-review evidence contradicts its exact source completion",
                    ));
                }
                AssignmentEvidence::SourceReview(rebuilt)
            }
        })
    }
}

impl PersistedEvidencePackage {
    fn from_evidence<Resolve>(evidence: &EvidencePackage, resolve: &Resolve) -> Result<Self>
    where
        Resolve: Fn(PrerequisiteEvidence) -> Result<CompletionReference>,
    {
        fn references<Resolve>(
            evidence: &[PrerequisiteEvidence],
            resolve: &Resolve,
        ) -> Result<Box<[CompletionReference]>>
        where
            Resolve: Fn(PrerequisiteEvidence) -> Result<CompletionReference>,
        {
            let mut references = evidence
                .iter()
                .cloned()
                .map(resolve)
                .collect::<Result<Vec<_>>>()?;
            references.sort();
            if references.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(corrupt(
                    "multiple evidence owners resolve to one completion",
                ));
            }
            Ok(references.into_boxed_slice())
        }

        Ok(Self {
            basis: evidence.basis().clone(),
            prerequisites: references(evidence.prerequisites(), resolve)?,
            provenance: references(evidence.provenance(), resolve)?,
            rework_findings: evidence.rework_findings().into(),
            repository_spans: evidence.repository_spans().into(),
            reviewed_spans: evidence.reviewed_spans().into(),
        })
    }

    fn into_evidence<'a, Resolve>(self, resolve: &Resolve) -> Result<EvidencePackage>
    where
        Resolve: Fn(&CompletionReference) -> Result<(&'a ExecutionRecord, &'a CompletionRecord)>,
    {
        fn evidence<'a, Resolve>(
            references: &[CompletionReference],
            resolve: &Resolve,
        ) -> Result<Vec<PrerequisiteEvidence>>
        where
            Resolve:
                Fn(&CompletionReference) -> Result<(&'a ExecutionRecord, &'a CompletionRecord)>,
        {
            if references.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err(corrupt(
                    "persisted completion references must be strictly sorted and unique",
                ));
            }
            let mut evidence = references
                .iter()
                .map(|reference| {
                    let (execution, _) = resolve(reference)?;
                    match execution.assignment() {
                        ExecutionAssignment::Role(value) => {
                            PrerequisiteEvidence::from_role_assignment(value)
                        }
                        ExecutionAssignment::ManagedEffect(value) => {
                            PrerequisiteEvidence::from_effect_assignment(value)
                        }
                        ExecutionAssignment::Attestation(value) => {
                            PrerequisiteEvidence::from_attestation_assignment(
                                value,
                                reference.clone(),
                                execution.contract(),
                            )
                        }
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            evidence.sort();
            if evidence.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(corrupt(
                    "persisted completions reconstruct duplicate evidence owners",
                ));
            }
            Ok(evidence)
        }

        let Self {
            basis,
            prerequisites,
            provenance,
            rework_findings,
            repository_spans,
            reviewed_spans,
        } = self;
        EvidencePackage::with_metadata(
            basis,
            evidence(&prerequisites, resolve)?,
            evidence(&provenance, resolve)?,
            rework_findings,
            repository_spans,
            reviewed_spans,
        )
        .map_err(|error| corrupt(format!("persisted evidence package is invalid: {error}")))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum PersistedExecutionAssignment {
    Role {
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        profile: RoleProfile,
        evidence: PersistedAssignmentEvidence,
        return_contract: ReturnContract,
        repository_spans: Box<[RepositorySpanBasis]>,
    },
    ManagedEffect {
        target: RevisionPath,
        action: ActionKind,
        attempt: EffectAttemptNumber,
        evidence: PersistedEvidencePackage,
        outcome: EffectOutcomeKind,
        repository_spans: Box<[RepositorySpanBasis]>,
    },
    Attestation {
        prompt: PersistedAttestationPrompt,
        evidence: PersistedEvidencePackage,
        declared_scopes: Box<[GitScope]>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedAttestationPrompt {
    action: ActionKind,
    target: ActionTarget,
    guidance: GuidanceId,
    question: Box<str>,
    contract_revision: AttestationContractRevision,
    observation_policy: AttestationObservationPolicy,
}

impl PersistedAttestationPrompt {
    fn from_prompt(prompt: &AttestationPrompt) -> Self {
        Self {
            action: prompt.action(),
            target: prompt.target(),
            guidance: prompt.guidance(),
            question: prompt.question().into(),
            contract_revision: prompt.contract_revision(),
            observation_policy: prompt.observation_policy(),
        }
    }

    fn into_prompt(self) -> Result<AttestationPrompt> {
        AttestationPrompt::new(
            self.action,
            self.target,
            self.guidance,
            self.question,
            self.contract_revision,
            self.observation_policy,
        )
    }
}

/// Canonical immutable payload of an execution fact.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersistedExecution {
    contract: CompletionContractReference,
    target_kind: TargetKind,
    assignment: PersistedExecutionAssignment,
}

impl PersistedExecution {
    pub(crate) fn from_record<Resolve>(record: &ExecutionRecord, resolve: &Resolve) -> Result<Self>
    where
        Resolve: Fn(PrerequisiteEvidence) -> Result<CompletionReference>,
    {
        let assignment = match record.assignment() {
            ExecutionAssignment::Role(value) => PersistedExecutionAssignment::Role {
                attempt: value.attempt(),
                action: value.action(),
                target: value.target(),
                profile: value.profile().clone(),
                evidence: PersistedAssignmentEvidence::from_evidence(value.evidence(), resolve)?,
                return_contract: value.return_contract(),
                repository_spans: value.repository_spans().into(),
            },
            ExecutionAssignment::ManagedEffect(value) => {
                PersistedExecutionAssignment::ManagedEffect {
                    target: value.checkout().target(),
                    action: value.action(),
                    attempt: value.checkout().attempt(),
                    evidence: PersistedEvidencePackage::from_evidence(value.evidence(), resolve)?,
                    outcome: value.outcome(),
                    repository_spans: value.repository_spans().into(),
                }
            }
            ExecutionAssignment::Attestation(value) => PersistedExecutionAssignment::Attestation {
                prompt: PersistedAttestationPrompt::from_prompt(value.prompt()),
                evidence: PersistedEvidencePackage::from_evidence(value.evidence(), resolve)?,
                declared_scopes: value.declared_scopes().into(),
            },
        };
        Ok(Self {
            contract: record.contract(),
            target_kind: record.target_kind(),
            assignment,
        })
    }

    pub(crate) fn into_record<'a, Resolve>(
        self,
        reference: ExecutionReference,
        resolve: &Resolve,
    ) -> Result<ExecutionRecord>
    where
        Resolve: Fn(&CompletionReference) -> Result<(&'a ExecutionRecord, &'a CompletionRecord)>,
    {
        let assignment = match self.assignment {
            PersistedExecutionAssignment::Role {
                attempt,
                action,
                target,
                profile,
                evidence,
                return_contract,
                repository_spans,
            } => {
                let assignment = RoleAssignment::from_completion_contract(
                    attempt,
                    action,
                    target,
                    profile,
                    evidence.into_evidence(resolve)?,
                    self.contract,
                    self.target_kind,
                )?
                .with_repository_spans_for_contract(
                    repository_spans.into_vec(),
                    self.contract,
                    self.target_kind,
                )?;
                if assignment.return_contract() != return_contract {
                    return Err(corrupt("noncanonical role return contract"));
                }
                ExecutionAssignment::Role(assignment)
            }
            PersistedExecutionAssignment::ManagedEffect {
                target,
                action,
                attempt,
                evidence,
                outcome,
                repository_spans,
            } => {
                let checkout = EffectCheckout::from_frozen_contract(
                    target,
                    action,
                    attempt,
                    self.contract,
                    self.target_kind,
                )?;
                let assignment = EffectAssignment::from_completion_contract(
                    checkout,
                    action,
                    evidence.into_evidence(resolve)?,
                    self.contract,
                    self.target_kind,
                )?
                .with_repository_spans_for_contract(
                    repository_spans.into_vec(),
                    self.contract,
                    self.target_kind,
                )?;
                if assignment.outcome() != outcome {
                    return Err(corrupt("noncanonical managed-effect outcome contract"));
                }
                ExecutionAssignment::ManagedEffect(assignment)
            }
            PersistedExecutionAssignment::Attestation {
                prompt,
                evidence,
                declared_scopes,
            } => ExecutionAssignment::Attestation(AttestationAssignment::new(
                prompt.into_prompt()?,
                evidence.into_evidence(resolve)?,
                declared_scopes.into_vec(),
                self.contract,
                self.target_kind,
            )?),
        };
        ExecutionRecord::new(reference, self.contract, self.target_kind, assignment)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum PersistedCompletionPayload {
    Role(RoleSubmission),
    ManagedEffect(Box<PersistedManagedEffectCompletion>),
    Attestation(PersistedAttestationReceipt),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedAttestationReceipt {
    attested_at: ProjectEpoch,
    action: ActionKind,
    target: ActionTarget,
    contract_revision: AttestationContractRevision,
}

impl PersistedAttestationReceipt {
    fn from_receipt(receipt: &AttestationReceipt) -> Self {
        Self {
            attested_at: receipt.attested_at(),
            action: receipt.action(),
            target: receipt.target(),
            contract_revision: receipt.contract_revision(),
        }
    }

    fn into_receipt(self) -> AttestationReceipt {
        AttestationReceipt::new(
            self.attested_at,
            self.action,
            self.target,
            self.contract_revision,
        )
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedManagedEffectCompletion {
    target: RevisionPath,
    action: ActionKind,
    attempt: EffectAttemptNumber,
    status: EffectStatus,
    result: Option<EffectResult>,
    proposal: Option<SourceEffectProposal>,
    repository_spans: Box<[RepositorySpanEvidence]>,
}

/// Canonical immutable payload of a completion fact.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersistedCompletion {
    payload: PersistedCompletionPayload,
    basis_after: Option<BasisObservation>,
}

impl PersistedCompletion {
    pub(crate) fn from_role(
        submission: &RoleSubmission,
        basis_after: Option<&BasisObservation>,
    ) -> Self {
        Self {
            payload: PersistedCompletionPayload::Role(submission.clone()),
            basis_after: basis_after.cloned(),
        }
    }

    pub(crate) fn from_effect(
        submission: &EffectSubmission,
        basis_after: &BasisObservation,
    ) -> Self {
        let checkout = submission.outcome().checkout();
        Self {
            payload: PersistedCompletionPayload::ManagedEffect(Box::new(
                PersistedManagedEffectCompletion {
                    target: checkout.target(),
                    action: checkout.action(),
                    attempt: checkout.attempt(),
                    status: submission.outcome().status(),
                    result: submission.result().cloned(),
                    proposal: submission.proposal().cloned(),
                    repository_spans: submission.repository_spans().into(),
                },
            )),
            basis_after: Some(basis_after.clone()),
        }
    }

    pub(crate) fn from_attestation(
        receipt: &AttestationReceipt,
        basis_after: Option<&BasisObservation>,
    ) -> Self {
        Self {
            payload: PersistedCompletionPayload::Attestation(
                PersistedAttestationReceipt::from_receipt(receipt),
            ),
            basis_after: basis_after.cloned(),
        }
    }

    pub(crate) fn into_record(
        self,
        reference: CompletionReference,
        completed_at: ProjectEpoch,
        execution: &ExecutionRecord,
    ) -> Result<CompletionRecord> {
        let contract = execution.contract().resolve().ok_or_else(|| {
            corrupt("completion names an unsupported completion contract revision")
        })?;
        let payload = match self.payload {
            PersistedCompletionPayload::Role(submission) => CompletionPayload::Role(submission),
            PersistedCompletionPayload::ManagedEffect(value) => {
                let PersistedManagedEffectCompletion {
                    target,
                    action,
                    attempt,
                    status,
                    result,
                    proposal,
                    repository_spans,
                } = *value;
                let checkout = EffectCheckout::from_frozen_contract(
                    target,
                    action,
                    attempt,
                    execution.contract(),
                    execution.target_kind(),
                )?;
                CompletionPayload::ManagedEffect(Box::new(
                    EffectSubmission::from_parts_for_contract(
                        EffectOutcome::new(checkout, status),
                        result,
                        proposal,
                        repository_spans.into_vec(),
                        contract,
                    )?,
                ))
            }
            PersistedCompletionPayload::Attestation(receipt) => {
                CompletionPayload::Attestation(receipt.into_receipt())
            }
        };
        CompletionRecord::new(
            reference,
            completed_at,
            payload,
            self.basis_after,
            execution,
        )
    }
}
