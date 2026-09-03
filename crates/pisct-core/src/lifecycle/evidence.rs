use super::*;

/// Frozen evidence package delivered with an assignment or checkout.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EvidencePackage {
    basis: EvidenceBasis,
    prerequisites: Box<[PrerequisiteEvidence]>,
    provenance: Box<[PrerequisiteEvidence]>,
    rework_findings: Box<[FindingReference]>,
    #[serde(skip_serializing)]
    repository_spans: Box<[RepositorySpanBasis]>,
    reviewed_spans: Box<[ImplementationSpanEvidence]>,
}

/// Frozen assignment evidence. Candidate planning review is bootstrapped from
/// the exact core-owned review package and never fabricates lifecycle basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AssignmentEvidence {
    Candidate(CandidateAssignmentEvidence),
    Lifecycle(EvidencePackage),
    SourceReview(SourceReviewAssignmentEvidence),
}

/// Closed terminal review disposition frozen for adjudication provenance.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum SourceReviewOutcome {
    Review(ReviewVerdict),
    ArchitecturalReview(ArchitecturalReviewVerdict),
}

/// Exact source review owner, disposition, finding, and frozen evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "json-schema", schemars(deny_unknown_fields))]
pub struct SourceReviewAssignmentEvidence {
    source: PrerequisiteEvidence,
    frozen: Box<AssignmentEvidence>,
    source_submission: Box<RoleSubmission>,
    source_outcome: SourceReviewOutcome,
    finding_reference: FindingReference,
    finding: Finding,
    #[serde(skip_serializing_if = "Option::is_none")]
    architectural_change_kind: Option<ArchitecturalChangeKind>,
}

impl SourceReviewAssignmentEvidence {
    pub fn new(
        source: PrerequisiteEvidence,
        frozen: AssignmentEvidence,
        source_submission: RoleSubmission,
        finding_reference: FindingReference,
    ) -> Result<Self> {
        let contract = source.completion_contract().resolve().ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "source-review evidence references an unsupported completion contract",
            )
        })?;
        Self::from_parts(
            source,
            frozen,
            source_submission,
            finding_reference,
            contract,
        )
    }

    pub(in crate::lifecycle) fn from_frozen_completion(
        source: PrerequisiteEvidence,
        frozen: AssignmentEvidence,
        source_submission: RoleSubmission,
        finding_reference: FindingReference,
        source_contract: CompletionContract,
    ) -> Result<Self> {
        Self::from_parts(
            source,
            frozen,
            source_submission,
            finding_reference,
            source_contract,
        )
        .map_err(|error| corrupt(format!("frozen source-review evidence is invalid: {error}")))
    }

    fn from_parts(
        source: PrerequisiteEvidence,
        frozen: AssignmentEvidence,
        source_submission: RoleSubmission,
        finding_reference: FindingReference,
        source_contract: CompletionContract,
    ) -> Result<Self> {
        if source.completion_contract().resolve() != Some(source_contract) {
            return Err(invalid(
                Phase::Normalize,
                "source-review evidence contradicts its frozen completion contract",
            ));
        }
        let source_attempt = source.role_attempt().ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "source-review evidence owner is not a role attempt",
            )
        })?;
        let claims = source
            .completion_contract()
            .project(CompletionSubmission::Role(&source_submission))?;
        let claim = claims
            .findings()
            .iter()
            .find(|claim| claim.reference() == finding_reference)
            .ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "source-review evidence does not contain the disputed provider finding",
                )
            })?;
        let source_outcome = match &source_submission {
            RoleSubmission::Review(decision) if decision.attempt() == source_attempt => {
                SourceReviewOutcome::Review(decision.verdict())
            }
            RoleSubmission::ArchitecturalReview(decision)
                if decision.attempt() == source_attempt =>
            {
                SourceReviewOutcome::ArchitecturalReview(decision.verdict())
            }
            RoleSubmission::Implementation(_)
            | RoleSubmission::Review(_)
            | RoleSubmission::ArchitecturalReview(_)
            | RoleSubmission::Adjudication(_)
            | RoleSubmission::Returned(_) => {
                return Err(invalid(
                    Phase::Normalize,
                    "source-review evidence requires the exact terminal review submission",
                ));
            }
        };
        if finding_reference.review() != source_attempt
            || !matches!(
                source_contract.finding_capability(),
                FindingCapability::Review | FindingCapability::ArchitecturalReview
            )
            || matches!(frozen, AssignmentEvidence::SourceReview(_))
        {
            return Err(invalid(
                Phase::Normalize,
                "source-review evidence must freeze one exact review assignment",
            ));
        }
        Ok(Self {
            source,
            frozen: Box::new(frozen),
            source_submission: Box::new(source_submission),
            source_outcome,
            finding_reference,
            finding: claim.finding().clone(),
            architectural_change_kind: claim.architectural_change_kind(),
        })
    }

    #[must_use]
    pub fn source(&self) -> PrerequisiteEvidence {
        self.source.clone()
    }

    #[must_use]
    pub const fn frozen(&self) -> &AssignmentEvidence {
        &self.frozen
    }

    #[must_use]
    pub const fn source_outcome(&self) -> SourceReviewOutcome {
        self.source_outcome
    }

    pub(in crate::lifecycle) const fn source_submission(&self) -> &RoleSubmission {
        &self.source_submission
    }

    #[must_use]
    pub const fn finding_reference(&self) -> FindingReference {
        self.finding_reference
    }

    #[must_use]
    pub const fn finding(&self) -> &Finding {
        &self.finding
    }

    #[must_use]
    pub const fn architectural_change_kind(&self) -> Option<ArchitecturalChangeKind> {
        self.architectural_change_kind
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceReviewAssignmentEvidenceWire {
    source: PrerequisiteEvidence,
    frozen: Box<AssignmentEvidence>,
    source_submission: Box<RoleSubmission>,
    source_outcome: SourceReviewOutcome,
    finding_reference: FindingReference,
    finding: Finding,
    architectural_change_kind: Option<ArchitecturalChangeKind>,
}

impl<'de> Deserialize<'de> for SourceReviewAssignmentEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = SourceReviewAssignmentEvidenceWire::deserialize(deserializer)?;
        let source_contract = wire.source.completion_contract().resolve().ok_or_else(|| {
            de::Error::custom("source-review completion contract is not registered")
        })?;
        let value = Self::from_frozen_completion(
            wire.source,
            *wire.frozen,
            *wire.source_submission,
            wire.finding_reference,
            source_contract,
        )
        .map_err(de::Error::custom)?;
        if value.source_outcome != wire.source_outcome
            || value.finding != wire.finding
            || value.architectural_change_kind != wire.architectural_change_kind
        {
            return Err(de::Error::custom(
                "source-review finding content is not canonical",
            ));
        }
        Ok(value)
    }
}

/// Exact immutable planning-review package and the finding bindings which
/// authorize one retry of that same candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CandidateAssignmentEvidence {
    package: Box<crate::PlanningReviewPackage>,
    rework_findings: Box<[FindingReference]>,
}

impl CandidateAssignmentEvidence {
    pub fn new(
        package: crate::PlanningReviewPackage,
        rework_findings: impl Into<Box<[FindingReference]>>,
    ) -> Result<Self> {
        let rework_findings = rework_findings.into();
        if rework_findings.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Normalize,
                "candidate rework findings must be strictly sorted and unique",
            ));
        }
        let candidate_revision = RevisionPath::new(
            PlanningPath::Project(package.candidate().project()),
            PathVersion::new(package.candidate().revision().get())
                .expect("candidate revisions are positive path versions"),
        );
        if rework_findings
            .iter()
            .any(|finding| finding.review().revision() != candidate_revision)
        {
            return Err(invalid(
                Phase::Normalize,
                "candidate rework findings must originate from the same candidate revision",
            ));
        }
        Ok(Self {
            package: Box::new(package),
            rework_findings,
        })
    }

    #[must_use]
    pub const fn package(&self) -> &crate::PlanningReviewPackage {
        &self.package
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.package.candidate()
    }

    #[must_use]
    pub fn rework_findings(&self) -> &[FindingReference] {
        &self.rework_findings
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct CandidateAssignmentEvidenceWire {
    package: crate::PlanningReviewPackage,
    rework_findings: Box<[FindingReference]>,
}

impl<'de> Deserialize<'de> for CandidateAssignmentEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = CandidateAssignmentEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.package, wire.rework_findings).map_err(de::Error::custom)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    CandidateAssignmentEvidence,
    CandidateAssignmentEvidenceWire,
    "CandidateAssignmentEvidence"
);

impl AssignmentEvidence {
    #[must_use]
    pub const fn basis(&self) -> Option<&EvidenceBasis> {
        match self {
            Self::Candidate(_) => None,
            Self::Lifecycle(package) => Some(package.basis()),
            Self::SourceReview(evidence) => evidence.frozen().basis(),
        }
    }

    #[must_use]
    pub fn prerequisites(&self) -> &[PrerequisiteEvidence] {
        match self {
            Self::Candidate(_) | Self::SourceReview(_) => &[],
            Self::Lifecycle(package) => package.prerequisites(),
        }
    }

    #[must_use]
    pub const fn candidate(&self) -> Option<CandidateReference> {
        match self {
            Self::Candidate(evidence) => Some(evidence.candidate()),
            Self::Lifecycle(_) => None,
            Self::SourceReview(evidence) => evidence.frozen().candidate(),
        }
    }

    #[must_use]
    pub fn rework_findings(&self) -> &[FindingReference] {
        match self {
            Self::Candidate(evidence) => evidence.rework_findings(),
            Self::Lifecycle(package) => package.rework_findings(),
            Self::SourceReview(_) => &[],
        }
    }

    #[must_use]
    pub const fn source_review(&self) -> Option<&SourceReviewAssignmentEvidence> {
        match self {
            Self::SourceReview(evidence) => Some(evidence),
            Self::Candidate(_) | Self::Lifecycle(_) => None,
        }
    }
}

impl EvidencePackage {
    pub fn new(
        basis: EvidenceBasis,
        prerequisites: impl Into<Box<[PrerequisiteEvidence]>>,
    ) -> Result<Self> {
        Self::with_metadata(
            basis,
            prerequisites,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    pub(in crate::lifecycle) fn with_metadata(
        basis: EvidenceBasis,
        prerequisites: impl Into<Box<[PrerequisiteEvidence]>>,
        provenance: impl Into<Box<[PrerequisiteEvidence]>>,
        rework_findings: impl Into<Box<[FindingReference]>>,
        repository_spans: impl Into<Box<[RepositorySpanBasis]>>,
        reviewed_spans: impl Into<Box<[ImplementationSpanEvidence]>>,
    ) -> Result<Self> {
        let prerequisites = prerequisites.into();
        if prerequisites.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Normalize,
                "prerequisite receipts must be strictly sorted and unique",
            ));
        }
        let provenance = provenance.into();
        if provenance.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Normalize,
                "provenance owners must be strictly sorted and unique",
            ));
        }
        let rework_findings = rework_findings.into();
        if rework_findings.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Normalize,
                "rework findings must be strictly sorted and unique",
            ));
        }
        let repository_spans = repository_spans.into();
        if repository_spans
            .windows(2)
            .any(|pair| pair[0].repository() >= pair[1].repository())
        {
            return Err(invalid(
                Phase::Normalize,
                "repository span bases must be strictly repository-sorted and unique",
            ));
        }
        let reviewed_spans = reviewed_spans.into();
        if reviewed_spans
            .windows(2)
            .any(|pair| pair[0].attempt() >= pair[1].attempt())
        {
            return Err(invalid(
                Phase::Normalize,
                "reviewed implementation spans must be strictly attempt-sorted and unique",
            ));
        }
        Ok(Self {
            basis,
            prerequisites,
            provenance,
            rework_findings,
            repository_spans,
            reviewed_spans,
        })
    }

    pub(in crate::lifecycle) fn validate_limits(&self, limits: &CoreLimits) -> Result<()> {
        if self.prerequisites.len()
            + self.provenance.len()
            + self.repository_spans.len()
            + self.reviewed_spans.len()
            > limits.max_mutations_per_transition()
            || self.rework_findings.len() > limits.max_findings_per_review()
        {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "assignment evidence count exceeds its configured limit",
            ));
        }
        let encoded = serde_json::to_vec(self).map_err(|error| {
            CoreError::with_source(
                ErrorKind::CorruptState,
                Phase::Normalize,
                "assignment evidence could not be canonically measured",
                error,
            )
        })?;
        if encoded.len() > limits.max_review_package_bytes() {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Normalize,
                "assignment evidence exceeds the evidence-package byte limit",
            ));
        }
        Ok(())
    }

    #[must_use]
    pub const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    #[must_use]
    pub fn prerequisites(&self) -> &[PrerequisiteEvidence] {
        &self.prerequisites
    }

    /// Immutable source owners supplied for read-only provenance only.
    #[must_use]
    pub fn provenance(&self) -> &[PrerequisiteEvidence] {
        &self.provenance
    }

    /// Exact accepted resolution bindings which opened this rework instance.
    #[must_use]
    pub fn rework_findings(&self) -> &[FindingReference] {
        &self.rework_findings
    }

    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanBasis] {
        &self.repository_spans
    }

    #[must_use]
    pub fn reviewed_spans(&self) -> &[ImplementationSpanEvidence] {
        &self.reviewed_spans
    }

    pub(crate) fn with_repository_spans(
        mut self,
        repository_spans: Vec<RepositorySpanBasis>,
    ) -> Result<Self> {
        if repository_spans
            .windows(2)
            .any(|pair| pair[0].repository() >= pair[1].repository())
        {
            return Err(invalid(
                Phase::Normalize,
                "repository span bases must be strictly repository-sorted and unique",
            ));
        }
        let _ = SourceBasis::new(
            repository_spans
                .iter()
                .flat_map(|span| span.source_basis().revisions().iter().cloned())
                .collect(),
        )?;
        self.repository_spans = repository_spans.into_boxed_slice();
        Ok(self)
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
struct EvidencePackageWire {
    basis: EvidenceBasis,
    prerequisites: Box<[PrerequisiteEvidence]>,
    provenance: Box<[PrerequisiteEvidence]>,
    rework_findings: Box<[FindingReference]>,
    reviewed_spans: Box<[ImplementationSpanEvidence]>,
}

impl<'de> Deserialize<'de> for EvidencePackage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EvidencePackageWire::deserialize(deserializer)?;
        Self::with_metadata(
            wire.basis,
            wire.prerequisites,
            wire.provenance,
            wire.rework_findings,
            Vec::new(),
            wire.reviewed_spans,
        )
        .map_err(de::Error::custom)
    }
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(EvidencePackage, EvidencePackageWire, "EvidencePackage");
