//! Pure authoritative lifecycle records and declaration-driven transitions.
//!
//! This module deliberately owns no transport, persistence, Git, process, or
//! check execution. Callers freeze external evidence into typed assignments
//! and terminal submissions; every readiness and closure result is derived.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    ArchitecturalChangeKind, ArchitecturalFinding, ArchitecturalReviewDecision,
    ArchitecturalReviewVerdict, CandidateReference, CoreError, CoreLimits, EffectCheckout,
    EffectOutcome, EffectStatus, EntityKind, ErrorKind, Finding, FindingReference,
    FindingResolution, Phase, PlanningPath, ProfileName, ProjectPath, ProjectRevision,
    ResolutionKind, Result, ReviewDecision, ReviewVerdict, RoleAttemptPath, RoleKind, RoleProfile,
    VerificationProfile,
    model::{
        ActionKind, AdjudicationDecision, AdjudicationVerdict, AttemptNumber,
        lineage_is_contextually_valid, revision_graph_is_acyclic,
    },
    path::{PathVersion, RevisionPath},
    repository::{
        GitScope, GitSelector, RepositorySpanBasis, RepositorySpanEvidence, SourceBasis,
        normalize_scopes,
    },
    workflow::{
        AssignmentBasisMode, BasisTransitionPolicy, OutcomePolicy, PrerequisiteScope, TargetKind,
        action_precedence_in, action_spec, candidate_package_action, declaration,
        declaration_specs, known_action_spec,
    },
};

const MAX_EVIDENCE_IDENTITY_BYTES: usize = 256;

fn invalid(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, phase, message)
}

fn conflict(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Conflict, phase, message)
}

fn stale(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::Stale, phase, message)
}

fn invalid_transition(phase: Phase, message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::InvalidTransition, phase, message)
}

fn corrupt(message: impl Into<String>) -> CoreError {
    CoreError::message(ErrorKind::CorruptState, Phase::Decode, message)
}

fn max_lifecycle_records(limits: &CoreLimits) -> usize {
    limits
        .max_selected_entities_per_project()
        .saturating_mul(limits.max_mutations_per_transition())
}

macro_rules! evidence_identity {
    ($name:ident, $label:literal, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(Box<str>);

        impl $name {
            pub fn new(value: impl Into<Box<str>>) -> Result<Self> {
                let value = value.into();
                if value.is_empty() || value.trim() != &*value {
                    return Err(invalid(
                        Phase::Normalize,
                        concat!($label, " must be nonempty without surrounding whitespace"),
                    ));
                }
                if value.len() > MAX_EVIDENCE_IDENTITY_BYTES {
                    return Err(CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Normalize,
                        concat!($label, " exceeds the evidence identity byte limit"),
                    ));
                }
                if value.contains(['\0', '\r', '\n']) || value.chars().any(char::is_control) {
                    return Err(invalid(
                        Phase::Normalize,
                        concat!($label, " cannot contain control characters"),
                    ));
                }
                Ok(Self(value))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                Self::new(Box::<str>::deserialize(deserializer)?).map_err(de::Error::custom)
            }
        }
    };
}

evidence_identity!(
    CheckPolicyBasis,
    "check-policy basis",
    "Exact identity of the configured check policy used by evidence."
);
evidence_identity!(
    ToolchainBasis,
    "toolchain basis",
    "Exact identity of the relevant toolchain used by evidence."
);
evidence_identity!(
    ConfigurationBasis,
    "configuration basis",
    "Exact identity of relevant non-policy configuration."
);
evidence_identity!(
    EvidenceIdentity,
    "evidence identity",
    "Exact identity of externally established verification evidence."
);
evidence_identity!(
    ArtifactIdentity,
    "artifact identity",
    "Exact identity of a generated or published artifact."
);
evidence_identity!(
    ReadbackIdentity,
    "readback identity",
    "Exact identity of an observed publication readback."
);
evidence_identity!(
    ProcessCleanupIdentity,
    "process-cleanup identity",
    "Exact evidence that known role-owned processes were closed and reaped."
);
evidence_identity!(
    WorkspaceCleanupIdentity,
    "workspace-cleanup identity",
    "Exact evidence that the required workspace cleanup completed."
);
evidence_identity!(
    ManifestBasis,
    "manifest basis",
    "Exact identity of finalized manifest and lockfile state."
);

/// Exact currentness basis frozen into an assignment or evidence receipt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EvidenceBasis {
    revisions: Box<[RevisionPath]>,
    target_impact_generation: ProjectRevision,
    check_policy: CheckPolicyBasis,
    toolchain: ToolchainBasis,
    configuration: ConfigurationBasis,
    implementation_source: SourceBasis,
    finalization_source: Option<SourceBasis>,
}

impl EvidenceBasis {
    pub fn new(
        revisions: impl Into<Box<[RevisionPath]>>,
        target_impact_generation: ProjectRevision,
        check_policy: CheckPolicyBasis,
        toolchain: ToolchainBasis,
        configuration: ConfigurationBasis,
        implementation_source: SourceBasis,
        finalization_source: Option<SourceBasis>,
    ) -> Result<Self> {
        let revisions = revisions.into();
        if revisions.is_empty() {
            return Err(invalid(
                Phase::Normalize,
                "an evidence basis requires at least one selected revision",
            ));
        }
        if revisions
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
        {
            return Err(invalid(
                Phase::Normalize,
                "evidence-basis revisions must be strictly sorted by path and unique",
            ));
        }
        let project = revisions[0].path().project();
        if revisions
            .iter()
            .any(|revision| revision.path().project() != project)
        {
            return Err(invalid(
                Phase::Normalize,
                "an evidence basis cannot cross project boundaries",
            ));
        }
        Ok(Self {
            revisions,
            target_impact_generation,
            check_policy,
            toolchain,
            configuration,
            implementation_source,
            finalization_source,
        })
    }

    #[must_use]
    pub fn revisions(&self) -> &[RevisionPath] {
        &self.revisions
    }

    #[must_use]
    pub const fn target_impact_generation(&self) -> ProjectRevision {
        self.target_impact_generation
    }

    #[must_use]
    pub const fn check_policy(&self) -> &CheckPolicyBasis {
        &self.check_policy
    }

    #[must_use]
    pub const fn toolchain(&self) -> &ToolchainBasis {
        &self.toolchain
    }

    #[must_use]
    pub const fn configuration(&self) -> &ConfigurationBasis {
        &self.configuration
    }

    #[must_use]
    pub const fn implementation_source(&self) -> &SourceBasis {
        &self.implementation_source
    }

    #[must_use]
    pub const fn finalization_source(&self) -> Option<&SourceBasis> {
        self.finalization_source.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceBasisWire {
    revisions: Box<[RevisionPath]>,
    target_impact_generation: ProjectRevision,
    check_policy: CheckPolicyBasis,
    toolchain: ToolchainBasis,
    configuration: ConfigurationBasis,
    implementation_source: SourceBasis,
    finalization_source: Option<SourceBasis>,
}

impl<'de> Deserialize<'de> for EvidenceBasis {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EvidenceBasisWire::deserialize(deserializer)?;
        Self::new(
            wire.revisions,
            wire.target_impact_generation,
            wire.check_policy,
            wire.toolchain,
            wire.configuration,
            wire.implementation_source,
            wire.finalization_source,
        )
        .map_err(de::Error::custom)
    }
}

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

/// Compact immutable reference to one accepted implementation attempt in the
/// assignment's transitive prerequisite closure. Full Git span evidence stays
/// in that originating worker outcome and is never copied into successors.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct ImplementationSpanEvidence {
    attempt: RoleAttemptPath,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImplementationSpanEvidenceWire {
    attempt: RoleAttemptPath,
}

impl<'de> Deserialize<'de> for ImplementationSpanEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ImplementationSpanEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.attempt).map_err(de::Error::custom)
    }
}

impl ImplementationSpanEvidence {
    pub fn new(attempt: RoleAttemptPath) -> Result<Self> {
        if attempt.role() != RoleKind::Worker {
            return Err(invalid(
                Phase::Normalize,
                "reviewed repository spans require a worker attempt",
            ));
        }
        Ok(Self { attempt })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }
}

/// Frozen assignment evidence. Candidate planning review is bootstrapped from
/// the exact core-owned review package and never fabricates lifecycle basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AssignmentEvidence {
    Candidate(CandidateAssignmentEvidence),
    Lifecycle(EvidencePackage),
    SourceReview(SourceReviewAssignmentEvidence),
}

/// Closed terminal review disposition frozen for adjudication provenance.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceReviewOutcome {
    Review(ReviewVerdict),
    ArchitecturalReview(ArchitecturalReviewVerdict),
}

/// Exact source review owner, disposition, finding, and frozen evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SourceReviewAssignmentEvidence {
    source: PrerequisiteEvidence,
    frozen: Box<AssignmentEvidence>,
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
        let spec = known_action_spec(source.action()).ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "source-review evidence references an unknown action",
            )
        })?;
        let source_attempt = source.role_attempt().ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "source-review evidence owner is not a role attempt",
            )
        })?;
        let (source_outcome, finding, architectural_change_kind) = match &source_submission {
            RoleSubmission::Review(decision) if decision.attempt() == source_attempt => {
                let finding = decision
                    .findings()
                    .iter()
                    .find(|finding| finding.number() == finding_reference.number())
                    .cloned();
                (
                    SourceReviewOutcome::Review(decision.verdict()),
                    finding,
                    None,
                )
            }
            RoleSubmission::ArchitecturalReview(decision)
                if decision.attempt() == source_attempt =>
            {
                let finding = decision
                    .findings()
                    .iter()
                    .find(|finding| finding.number() == finding_reference.number());
                (
                    SourceReviewOutcome::ArchitecturalReview(decision.verdict()),
                    finding.map(|finding| finding.finding().clone()),
                    finding.map(ArchitecturalFinding::change_kind),
                )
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
        let finding = finding.ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "source-review evidence does not contain the disputed finding",
            )
        })?;
        if finding_reference.review() != source_attempt
            || spec.executor() != crate::ExecutorKind::Reviewer
            || !matches!(
                spec.outcome(),
                OutcomePolicy::Review | OutcomePolicy::ArchitecturalReview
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
            source_outcome,
            finding_reference,
            finding,
            architectural_change_kind,
        })
    }

    #[must_use]
    pub const fn source(&self) -> PrerequisiteEvidence {
        self.source
    }

    #[must_use]
    pub const fn frozen(&self) -> &AssignmentEvidence {
        &self.frozen
    }

    #[must_use]
    pub const fn source_outcome(&self) -> SourceReviewOutcome {
        self.source_outcome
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
        let value = Self::new(
            wire.source,
            *wire.frozen,
            match wire.source_outcome {
                SourceReviewOutcome::Review(verdict) => RoleSubmission::Review(
                    ReviewDecision::new(
                        wire.finding_reference.review(),
                        verdict,
                        vec![wire.finding.clone()],
                        &CoreLimits::intrinsic_decode(),
                    )
                    .map_err(de::Error::custom)?,
                ),
                SourceReviewOutcome::ArchitecturalReview(verdict) => {
                    let change_kind = wire.architectural_change_kind.ok_or_else(|| {
                        de::Error::custom(
                            "architectural-review source evidence requires a change kind",
                        )
                    })?;
                    RoleSubmission::ArchitecturalReview(
                        ArchitecturalReviewDecision::new(
                            wire.finding_reference.review(),
                            verdict,
                            vec![ArchitecturalFinding::new(change_kind, wire.finding.clone())],
                            &CoreLimits::intrinsic_decode(),
                        )
                        .map_err(de::Error::custom)?,
                    )
                }
            },
            wire.finding_reference,
        )
        .map_err(de::Error::custom)?;
        if value.finding != wire.finding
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

    fn with_metadata(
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

    fn validate_limits(&self, limits: &CoreLimits) -> Result<()> {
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

/// Exact target of one declared lifecycle action.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionTarget {
    Candidate(CandidateReference),
    Revision(RevisionPath),
    Finding(FindingReference),
}

impl ActionTarget {
    #[must_use]
    pub fn revision(self) -> RevisionPath {
        match self {
            Self::Candidate(candidate) => RevisionPath::new(
                PlanningPath::Project(candidate.project()),
                PathVersion::new(candidate.revision().get())
                    .expect("candidate revisions are positive path versions"),
            ),
            Self::Revision(revision) => revision,
            Self::Finding(finding) => finding.review().revision(),
        }
    }

    #[must_use]
    pub fn project(self) -> ProjectPath {
        self.revision().path().project()
    }
}

/// Closed shape of a role assignment's accepted terminal return.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnContract {
    Implementation,
    Review,
    ArchitecturalReview,
    Adjudication,
}

impl ReturnContract {
    fn from_outcome(outcome: OutcomePolicy) -> Option<Self> {
        match outcome {
            OutcomePolicy::Implementation => Some(Self::Implementation),
            OutcomePolicy::Review => Some(Self::Review),
            OutcomePolicy::ArchitecturalReview => Some(Self::ArchitecturalReview),
            OutcomePolicy::Adjudication => Some(Self::Adjudication),
            OutcomePolicy::Verification
            | OutcomePolicy::Publication
            | OutcomePolicy::Cleanup
            | OutcomePolicy::Finalization
            | OutcomePolicy::Generation => None,
        }
    }
}

/// Exact accepted prerequisite outcome frozen into a later assignment.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrerequisiteEvidence {
    Role(RolePrerequisite),
    Effect(EffectPrerequisite),
}

/// Private-field payload identifying one exact role prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct RolePrerequisite {
    action: ActionKind,
    target: ActionTarget,
    attempt: RoleAttemptPath,
}

/// Private-field payload identifying one exact external-effect prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct EffectPrerequisite {
    action: ActionKind,
    target: RevisionPath,
    checkout: EffectCheckout,
}

impl PrerequisiteEvidence {
    pub fn planning_review(
        candidate: CandidateReference,
        attempt: RoleAttemptPath,
    ) -> Result<Self> {
        Self::role(
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            attempt,
        )
    }

    pub fn role(
        action: ActionKind,
        target: ActionTarget,
        attempt: RoleAttemptPath,
    ) -> Result<Self> {
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid(
                Phase::Normalize,
                "prerequisite action is not declared",
            ));
        };
        if spec.executor().role().is_none() || target.revision() != attempt.revision() {
            return Err(invalid(
                Phase::Normalize,
                "role prerequisite owner contradicts its action target",
            ));
        }
        validate_target(spec.target(), target)?;
        Ok(Self::Role(RolePrerequisite {
            action,
            target,
            attempt,
        }))
    }

    pub fn effect(
        action: ActionKind,
        target: RevisionPath,
        checkout: EffectCheckout,
    ) -> Result<Self> {
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid(
                Phase::Normalize,
                "prerequisite action is not declared",
            ));
        };
        if spec.executor() != crate::ExecutorKind::ExternalEffect
            || checkout.action() != action
            || checkout.target() != target
        {
            return Err(invalid(
                Phase::Normalize,
                "effect prerequisite owner contradicts its action target",
            ));
        }
        Ok(Self::Effect(EffectPrerequisite {
            action,
            target,
            checkout,
        }))
    }

    #[must_use]
    pub const fn action(self) -> ActionKind {
        match self {
            Self::Role(value) => value.action,
            Self::Effect(value) => value.action,
        }
    }

    #[must_use]
    pub const fn target(self) -> ActionTarget {
        match self {
            Self::Role(value) => value.target,
            Self::Effect(value) => ActionTarget::Revision(value.target),
        }
    }

    #[must_use]
    pub const fn role_attempt(self) -> Option<RoleAttemptPath> {
        match self {
            Self::Role(value) => Some(value.attempt),
            Self::Effect(_) => None,
        }
    }

    #[must_use]
    pub const fn effect_checkout(self) -> Option<EffectCheckout> {
        match self {
            Self::Role(_) => None,
            Self::Effect(value) => Some(value.checkout),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum PrerequisiteEvidenceWire {
    Role {
        action: ActionKind,
        target: ActionTarget,
        attempt: RoleAttemptPath,
    },
    Effect {
        action: ActionKind,
        target: RevisionPath,
        checkout: EffectCheckout,
    },
}

impl<'de> Deserialize<'de> for PrerequisiteEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match PrerequisiteEvidenceWire::deserialize(deserializer)? {
            PrerequisiteEvidenceWire::Role {
                action,
                target,
                attempt,
            } => Self::role(action, target, attempt),
            PrerequisiteEvidenceWire::Effect {
                action,
                target,
                checkout,
            } => Self::effect(action, target, checkout),
        }
        .map_err(de::Error::custom)
    }
}

/// Frozen role assignment. The path alone never supplies the action contract.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleAssignment {
    attempt: RoleAttemptPath,
    action: ActionKind,
    target: ActionTarget,
    profile: RoleProfile,
    evidence: AssignmentEvidence,
    return_contract: ReturnContract,
}

/// Transient machine-authorized assignment meaning before operational worker
/// spans are captured. It cannot be serialized or persisted; final checkout
/// reconstructs the strict public [`RoleAssignment`] with exact span bases.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparedRoleAssignment {
    attempt: RoleAttemptPath,
    action: ActionKind,
    target: ActionTarget,
    evidence: AssignmentEvidence,
}

impl PreparedRoleAssignment {
    #[must_use]
    pub(crate) const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub(crate) const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub(crate) const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub(crate) const fn evidence(&self) -> &AssignmentEvidence {
        &self.evidence
    }
}

/// Transient machine-authorized external effect before physical source spans
/// are captured. It cannot be serialized or persisted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparedEffectAssignment {
    checkout: EffectCheckout,
    action: ActionKind,
    evidence: EvidencePackage,
}

impl PreparedEffectAssignment {
    #[must_use]
    pub(crate) const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub(crate) const fn target(&self) -> RevisionPath {
        self.checkout.target()
    }

    #[must_use]
    pub(crate) const fn evidence(&self) -> &EvidencePackage {
        &self.evidence
    }
}

impl RoleAssignment {
    pub fn for_action(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        evidence: AssignmentEvidence,
    ) -> Result<Self> {
        let spec = action_spec(action).ok_or_else(|| {
            invalid_transition(
                Phase::Attempt,
                "the requested action is not active in the compiled workflow",
            )
        })?;
        let role = spec.executor().role().ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "an external-effect action cannot be assigned to a role",
            )
        })?;
        let profile = RoleProfile::new(ProfileName::new(spec.profile().canonical_name())?, role);
        Self::new(attempt, action, target, profile, evidence)
    }

    pub fn new(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        profile: RoleProfile,
        evidence: AssignmentEvidence,
    ) -> Result<Self> {
        Self::from_frozen(attempt, action, target, profile, evidence, true)
    }

    fn from_frozen(
        attempt: RoleAttemptPath,
        action: ActionKind,
        target: ActionTarget,
        profile: RoleProfile,
        evidence: AssignmentEvidence,
        require_active: bool,
    ) -> Result<Self> {
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid_transition(
                Phase::Attempt,
                "the requested action is not known to the compiled workflow",
            ));
        };
        if require_active && !spec.active() {
            return Err(invalid_transition(
                Phase::Attempt,
                "the requested action is not active in the compiled workflow",
            ));
        }
        if attempt.revision() != target.revision() {
            return Err(invalid(
                Phase::Normalize,
                "a role attempt must target its exact frozen revision",
            ));
        }
        if attempt.role() != profile.role() || spec.executor().role() != Some(attempt.role()) {
            return Err(invalid(
                Phase::Normalize,
                "the role attempt, profile, and declared executor disagree",
            ));
        }
        if profile.name().as_str() != spec.profile().canonical_name() {
            return Err(invalid(
                Phase::Normalize,
                "the role profile does not match the compiled action profile",
            ));
        }
        validate_target(spec.target(), target)?;
        let return_contract = ReturnContract::from_outcome(spec.outcome()).ok_or_else(|| {
            invalid(
                Phase::Normalize,
                "an external-effect action cannot be assigned to a role",
            )
        })?;
        match (spec.assignment_basis(), &evidence, target) {
            (
                AssignmentBasisMode::CandidatePackage,
                AssignmentEvidence::Candidate(evidence),
                ActionTarget::Candidate(candidate),
            ) if evidence.candidate() == candidate => {}
            (AssignmentBasisMode::Lifecycle, AssignmentEvidence::Lifecycle(package), _)
                if package.basis().revisions().contains(&target.revision())
                    && match target {
                        ActionTarget::Candidate(_) | ActionTarget::Finding(_) => false,
                        ActionTarget::Revision(_) => package.provenance().is_empty(),
                    } => {}
            (
                AssignmentBasisMode::SourceReview,
                AssignmentEvidence::SourceReview(evidence),
                ActionTarget::Finding(finding),
            ) if evidence.source().role_attempt() == Some(finding.review())
                && evidence.finding_reference() == finding => {}
            (AssignmentBasisMode::CandidatePackage, _, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "candidate-package action requires its exact candidate evidence",
                ));
            }
            (AssignmentBasisMode::Lifecycle, _, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "lifecycle assignment evidence must contain its exact target revision",
                ));
            }
            (AssignmentBasisMode::SourceReview, _, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "source-review action requires its exact frozen review evidence",
                ));
            }
        }
        if let AssignmentEvidence::Lifecycle(package) = &evidence {
            validate_repository_span_contract(package, spec.executor(), spec.basis_transition())?;
        }
        Ok(Self {
            attempt,
            action,
            target,
            profile,
            evidence,
            return_contract,
        })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub const fn profile(&self) -> &RoleProfile {
        &self.profile
    }

    #[must_use]
    pub const fn evidence(&self) -> &AssignmentEvidence {
        &self.evidence
    }

    #[must_use]
    pub const fn return_contract(&self) -> ReturnContract {
        self.return_contract
    }

    /// Operational Git bases are stored in a private persistence sidecar and
    /// deliberately omitted from the public assignment wire.
    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanBasis] {
        match &self.evidence {
            AssignmentEvidence::Lifecycle(package) => package.repository_spans(),
            AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => &[],
        }
    }

    pub(crate) fn with_repository_spans(
        self,
        repository_spans: Vec<RepositorySpanBasis>,
    ) -> Result<Self> {
        let evidence = match self.evidence {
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
                    Phase::Normalize,
                    "only lifecycle assignments may carry operational repository spans",
                ));
            }
        };
        Self::from_frozen(
            self.attempt,
            self.action,
            self.target,
            self.profile,
            evidence,
            false,
        )
    }
}

fn validate_repository_span_contract(
    package: &EvidencePackage,
    executor: crate::ExecutorKind,
    transition: BasisTransitionPolicy,
) -> Result<()> {
    let owns_source = matches!(
        (executor, transition),
        (
            crate::ExecutorKind::Worker,
            BasisTransitionPolicy::ImplementationSource
        ) | (
            crate::ExecutorKind::ExternalEffect,
            BasisTransitionPolicy::FinalizationSource
        )
    );
    if !owns_source {
        if !package.repository_spans().is_empty() {
            return Err(invalid(
                Phase::Normalize,
                "only a declared source-mutating assignment may carry physical span bases",
            ));
        }
        return Ok(());
    }
    let required = match transition {
        BasisTransitionPolicy::ImplementationSource => package.basis().implementation_source(),
        BasisTransitionPolicy::FinalizationSource => package
            .basis()
            .finalization_source()
            .unwrap_or_else(|| package.basis().implementation_source()),
        BasisTransitionPolicy::ReadOnly => unreachable!("read-only was rejected above"),
    };
    if package.repository_spans().is_empty() {
        return Ok(());
    }
    let workspace = package.repository_spans()[0].repository().workspace();
    if package
        .repository_spans()
        .iter()
        .any(|span| span.repository().workspace() != workspace)
    {
        return Err(invalid(
            Phase::Normalize,
            "source-mutation span bases cannot cross workspace boundaries",
        ));
    }
    let combined = SourceBasis::new(
        package
            .repository_spans()
            .iter()
            .flat_map(|span| span.source_basis().revisions().iter().cloned())
            .collect(),
    )?;
    if !required.contains_scopes(&combined)
        || combined.revisions().iter().any(|revision| {
            required.revision_for(revision.scope()) != Some(revision.repository_revision())
        })
    {
        return Err(invalid(
            Phase::Normalize,
            "source-mutation span bases are not an exact subset of frozen logical authority",
        ));
    }
    Ok(())
}

fn validate_exact_assignment_spans(
    context: &LifecycleContext,
    target: RevisionPath,
    action: ActionKind,
    package: Option<&EvidencePackage>,
    spans: &[RepositorySpanBasis],
) -> Result<()> {
    let spec = known_action_spec(action)
        .ok_or_else(|| invalid_transition(Phase::Derive, "assignment action is not declared"))?;
    let owns_source = matches!(
        (spec.executor(), spec.basis_transition()),
        (
            crate::ExecutorKind::Worker,
            BasisTransitionPolicy::ImplementationSource
        ) | (
            crate::ExecutorKind::ExternalEffect,
            BasisTransitionPolicy::FinalizationSource
        )
    );
    if !owns_source {
        return if spans.is_empty() {
            Ok(())
        } else {
            Err(invalid(
                Phase::Normalize,
                "read-only assignment cannot carry repository span bases",
            ))
        };
    }
    let package = package.ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "source-mutating assignment requires lifecycle evidence",
        )
    })?;
    let target_scopes = context.git_scopes_for(target.path()).ok_or_else(|| {
        invalid_transition(Phase::Derive, "target authored Git scopes are unavailable")
    })?;
    let source = match spec.basis_transition() {
        BasisTransitionPolicy::ImplementationSource => package.basis().implementation_source(),
        BasisTransitionPolicy::FinalizationSource => package
            .basis()
            .finalization_source()
            .unwrap_or_else(|| package.basis().implementation_source()),
        BasisTransitionPolicy::ReadOnly => unreachable!("read-only was rejected above"),
    };
    let expected = source.subset(target_scopes).map_err(|_| {
        invalid_transition(
            Phase::Derive,
            "target source authority is incomplete for its authored Git scopes",
        )
    })?;
    let actual = SourceBasis::new(
        spans
            .iter()
            .flat_map(|span| span.source_basis().revisions().iter().cloned())
            .collect(),
    )?;
    if actual != expected {
        return Err(invalid(
            Phase::Normalize,
            "physical span bases must exactly cover only the target's authored Git scopes",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleAssignmentWire {
    attempt: RoleAttemptPath,
    action: ActionKind,
    target: ActionTarget,
    profile: RoleProfile,
    evidence: AssignmentEvidence,
    return_contract: ReturnContract,
}

impl<'de> Deserialize<'de> for RoleAssignment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RoleAssignmentWire::deserialize(deserializer)?;
        let value = Self::from_frozen(
            wire.attempt,
            wire.action,
            wire.target,
            wire.profile,
            wire.evidence,
            false,
        )
        .map_err(de::Error::custom)?;
        if value.return_contract != wire.return_contract {
            return Err(de::Error::custom("noncanonical role return contract"));
        }
        Ok(value)
    }
}

/// Why a role attempt returned without an action result.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnReason {
    Returned,
    Interrupted,
    Blocked,
    ActionRemoved,
}

/// Terminal worker disposition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImplementationStatus {
    Completed,
    Blocked,
}

/// Successful verification evidence established outside the core.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VerificationEvidence {
    profile: VerificationProfile,
    basis: EvidenceBasis,
    identity: EvidenceIdentity,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerificationEvidenceWire {
    profile: VerificationProfile,
    basis: EvidenceBasis,
    identity: EvidenceIdentity,
}

impl<'de> Deserialize<'de> for VerificationEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = VerificationEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.profile, wire.basis, wire.identity).map_err(de::Error::custom)
    }
}

impl VerificationEvidence {
    pub fn new(
        profile: VerificationProfile,
        basis: EvidenceBasis,
        identity: EvidenceIdentity,
    ) -> Result<Self> {
        if profile == VerificationProfile::None {
            return Err(invalid(
                Phase::Normalize,
                "verification evidence requires a concrete gate profile",
            ));
        }
        Ok(Self {
            profile,
            basis,
            identity,
        })
    }

    #[must_use]
    pub const fn profile(&self) -> VerificationProfile {
        self.profile
    }

    #[must_use]
    pub const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    #[must_use]
    pub const fn identity(&self) -> &EvidenceIdentity {
        &self.identity
    }
}

/// Terminal implementation result for one worker attempt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImplementationOutcome {
    attempt: RoleAttemptPath,
    status: ImplementationStatus,
    verification: Option<VerificationEvidence>,
    #[serde(skip_serializing)]
    repository_spans: Box<[RepositorySpanEvidence]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImplementationOutcomeWire {
    attempt: RoleAttemptPath,
    status: ImplementationStatus,
    verification: Option<VerificationEvidence>,
}

impl<'de> Deserialize<'de> for ImplementationOutcome {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ImplementationOutcomeWire::deserialize(deserializer)?;
        Self::with_repository_spans(wire.attempt, wire.status, wire.verification, Vec::new())
            .map_err(de::Error::custom)
    }
}

impl ImplementationOutcome {
    pub fn new(
        attempt: RoleAttemptPath,
        status: ImplementationStatus,
        verification: Option<VerificationEvidence>,
    ) -> Result<Self> {
        Self::with_repository_spans(attempt, status, verification, Vec::new())
    }

    pub(crate) fn with_repository_spans(
        attempt: RoleAttemptPath,
        status: ImplementationStatus,
        verification: Option<VerificationEvidence>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        if attempt.role() != RoleKind::Worker {
            return Err(invalid(
                Phase::Normalize,
                "an implementation outcome requires a worker attempt",
            ));
        }
        match (status, verification.as_ref()) {
            (ImplementationStatus::Completed, Some(evidence))
                if evidence.profile() == VerificationProfile::Task => {}
            (ImplementationStatus::Completed, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "completed implementation requires task verification evidence",
                ));
            }
            (ImplementationStatus::Blocked, None) => {}
            (ImplementationStatus::Blocked, Some(_)) => {
                return Err(invalid(
                    Phase::Normalize,
                    "blocked implementation cannot claim successful verification",
                ));
            }
        }
        if repository_spans
            .windows(2)
            .any(|pair| pair[0].repository() >= pair[1].repository())
        {
            return Err(invalid(
                Phase::Normalize,
                "repository span evidence must be strictly repository-sorted and unique",
            ));
        }
        Ok(Self {
            attempt,
            status,
            verification,
            repository_spans: repository_spans.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub const fn status(&self) -> ImplementationStatus {
        self.status
    }

    #[must_use]
    pub const fn verification(&self) -> Option<&VerificationEvidence> {
        self.verification.as_ref()
    }

    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanEvidence] {
        &self.repository_spans
    }
}

/// Terminal return of one role assignment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RoleSubmission {
    Implementation(ImplementationOutcome),
    Review(ReviewDecision),
    ArchitecturalReview(ArchitecturalReviewDecision),
    Adjudication(AdjudicationDecision),
    Returned(ReturnedRole),
}

/// Private-field payload for a role that returned without a typed outcome.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnedRole {
    attempt: RoleAttemptPath,
    reason: ReturnReason,
}

impl RoleSubmission {
    #[must_use]
    pub const fn returned(attempt: RoleAttemptPath, reason: ReturnReason) -> Self {
        Self::Returned(ReturnedRole { attempt, reason })
    }

    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        match self {
            Self::Implementation(outcome) => outcome.attempt(),
            Self::Review(decision) => decision.attempt(),
            Self::ArchitecturalReview(decision) => decision.attempt(),
            Self::Adjudication(decision) => decision.attempt(),
            Self::Returned(value) => value.attempt,
        }
    }

    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanEvidence] {
        match self {
            Self::Implementation(outcome) => outcome.repository_spans(),
            Self::Review(_)
            | Self::ArchitecturalReview(_)
            | Self::Adjudication(_)
            | Self::Returned(_) => &[],
        }
    }

    pub(crate) fn with_repository_spans(
        self,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        match self {
            Self::Implementation(outcome) => Ok(Self::Implementation(
                ImplementationOutcome::with_repository_spans(
                    outcome.attempt(),
                    outcome.status(),
                    outcome.verification().cloned(),
                    repository_spans,
                )?,
            )),
            submission if repository_spans.is_empty() => Ok(submission),
            Self::Review(_)
            | Self::ArchitecturalReview(_)
            | Self::Adjudication(_)
            | Self::Returned(_) => Err(invalid(
                Phase::Normalize,
                "only implementation outcomes may carry operational repository spans",
            )),
        }
    }
}

impl ReturnedRole {
    #[must_use]
    pub const fn attempt(&self) -> RoleAttemptPath {
        self.attempt
    }

    #[must_use]
    pub const fn reason(&self) -> ReturnReason {
        self.reason
    }
}

/// Exact successful publication and remote-readback evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationEvidence {
    basis: EvidenceBasis,
    artifact: ArtifactIdentity,
    readback: ReadbackIdentity,
}

impl PublicationEvidence {
    #[must_use]
    pub const fn new(
        basis: EvidenceBasis,
        artifact: ArtifactIdentity,
        readback: ReadbackIdentity,
    ) -> Self {
        Self {
            basis,
            artifact,
            readback,
        }
    }

    #[must_use]
    pub const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    #[must_use]
    pub const fn artifact(&self) -> &ArtifactIdentity {
        &self.artifact
    }

    #[must_use]
    pub const fn readback(&self) -> &ReadbackIdentity {
        &self.readback
    }
}

/// Exact successful post-publication process and workspace cleanup evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CleanupEvidence {
    basis: EvidenceBasis,
    publication: ArtifactIdentity,
    process_cleanup: ProcessCleanupIdentity,
    cargo_clean: WorkspaceCleanupIdentity,
}

impl CleanupEvidence {
    #[must_use]
    pub const fn new(
        basis: EvidenceBasis,
        publication: ArtifactIdentity,
        process_cleanup: ProcessCleanupIdentity,
        cargo_clean: WorkspaceCleanupIdentity,
    ) -> Self {
        Self {
            basis,
            publication,
            process_cleanup,
            cargo_clean,
        }
    }

    #[must_use]
    pub const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    #[must_use]
    pub const fn publication(&self) -> &ArtifactIdentity {
        &self.publication
    }

    #[must_use]
    pub const fn process_cleanup(&self) -> &ProcessCleanupIdentity {
        &self.process_cleanup
    }

    #[must_use]
    pub const fn cargo_clean(&self) -> &WorkspaceCleanupIdentity {
        &self.cargo_clean
    }
}

/// A compile-checked semantic version value.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticVersion {
    major: u64,
    minor: u64,
    patch: u64,
}

impl SemanticVersion {
    #[must_use]
    pub const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    #[must_use]
    pub const fn major(self) -> u64 {
        self.major
    }

    #[must_use]
    pub const fn minor(self) -> u64 {
        self.minor
    }

    #[must_use]
    pub const fn patch(self) -> u64 {
        self.patch
    }
}

/// One authoritative project-finalization SemVer decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionDecision {
    /// Source-backed decision that no source version transition applies.
    None(VersionNoChange),
    /// Exact monotonic transition applied once at project scope.
    Transition(VersionTransition),
}

/// Private-field payload for a source-backed no-change SemVer decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VersionNoChange {
    current: Option<SemanticVersion>,
    source_basis: SourceBasis,
}

/// Private-field payload for one exact monotonic SemVer transition.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VersionTransition {
    from: Option<SemanticVersion>,
    to: SemanticVersion,
    source_basis: SourceBasis,
}

impl VersionNoChange {
    #[must_use]
    pub const fn current(&self) -> Option<SemanticVersion> {
        self.current
    }

    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }
}

impl VersionTransition {
    #[must_use]
    pub const fn from(&self) -> Option<SemanticVersion> {
        self.from
    }

    #[must_use]
    pub const fn to(&self) -> SemanticVersion {
        self.to
    }

    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        &self.source_basis
    }
}

impl VersionDecision {
    pub fn transition(
        from: Option<SemanticVersion>,
        to: SemanticVersion,
        source_basis: SourceBasis,
    ) -> Result<Self> {
        if from.is_some_and(|from| to <= from) {
            return Err(invalid(
                Phase::Normalize,
                "a semantic version transition must increase the version",
            ));
        }
        Ok(Self::Transition(VersionTransition {
            from,
            to,
            source_basis,
        }))
    }

    #[must_use]
    pub const fn none(current: Option<SemanticVersion>, source_basis: SourceBasis) -> Self {
        Self::None(VersionNoChange {
            current,
            source_basis,
        })
    }

    #[must_use]
    pub const fn source_basis(&self) -> &SourceBasis {
        match self {
            Self::None(value) => &value.source_basis,
            Self::Transition(value) => &value.source_basis,
        }
    }

    #[must_use]
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None(_))
    }

    #[must_use]
    pub const fn anchor_version(&self) -> Option<SemanticVersion> {
        match self {
            Self::None(value) => value.current,
            Self::Transition(value) => value.from,
        }
    }

    #[must_use]
    pub const fn resulting_version(&self) -> Option<SemanticVersion> {
        match self {
            Self::None(value) => value.current,
            Self::Transition(value) => Some(value.to),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum VersionDecisionWire {
    None {
        current: Option<SemanticVersion>,
        source_basis: SourceBasis,
    },
    Transition {
        from: Option<SemanticVersion>,
        to: SemanticVersion,
        source_basis: SourceBasis,
    },
}

impl<'de> Deserialize<'de> for VersionDecision {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match VersionDecisionWire::deserialize(deserializer)? {
            VersionDecisionWire::None {
                current,
                source_basis,
            } => Ok(Self::none(current, source_basis)),
            VersionDecisionWire::Transition {
                from,
                to,
                source_basis,
            } => Self::transition(from, to, source_basis),
        }
        .map_err(de::Error::custom)
    }
}

/// Successful project-finalization result, including its sole version choice.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FinalizationEvidence {
    verification: VerificationEvidence,
    version: VersionDecision,
    manifests: ManifestBasis,
}

/// Caller-authored semantic proposal for project finalization.
///
/// Its verification basis is the exact frozen pre-effect basis. The proposal
/// deliberately has no post-finalization source field; the core derives that
/// authority from passive Git evidence before persisting a
/// [`FinalizationEvidence`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FinalizationProposal {
    verification: VerificationEvidence,
    version: VersionDecision,
    manifests: ManifestBasis,
}

impl FinalizationProposal {
    pub fn new(
        verification: VerificationEvidence,
        version: VersionDecision,
        manifests: ManifestBasis,
    ) -> Result<Self> {
        if verification.profile() != VerificationProfile::Project {
            return Err(invalid(
                Phase::Normalize,
                "project finalization proposal requires project verification evidence",
            ));
        }
        let effective_source = verification
            .basis()
            .finalization_source()
            .unwrap_or_else(|| verification.basis().implementation_source());
        if version.source_basis() != effective_source {
            return Err(invalid(
                Phase::Normalize,
                "SemVer proposal must use the exact frozen effective source basis",
            ));
        }
        Ok(Self {
            verification,
            version,
            manifests,
        })
    }

    #[must_use]
    pub const fn verification(&self) -> &VerificationEvidence {
        &self.verification
    }

    #[must_use]
    pub const fn version(&self) -> &VersionDecision {
        &self.version
    }

    #[must_use]
    pub const fn manifests(&self) -> &ManifestBasis {
        &self.manifests
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalizationProposalWire {
    verification: VerificationEvidence,
    version: VersionDecision,
    manifests: ManifestBasis,
}

impl<'de> Deserialize<'de> for FinalizationProposal {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = FinalizationProposalWire::deserialize(deserializer)?;
        Self::new(wire.verification, wire.version, wire.manifests).map_err(de::Error::custom)
    }
}

impl FinalizationEvidence {
    pub fn new(
        verification: VerificationEvidence,
        version: VersionDecision,
        manifests: ManifestBasis,
    ) -> Result<Self> {
        if verification.profile() != VerificationProfile::Project {
            return Err(invalid(
                Phase::Normalize,
                "project finalization requires project verification evidence",
            ));
        }
        let after = verification
            .basis()
            .finalization_source()
            .unwrap_or_else(|| verification.basis().implementation_source());
        match version.is_none() {
            true if version.source_basis() == after => {}
            true => {
                return Err(invalid(
                    Phase::Normalize,
                    "SemVer none must preserve the exact frozen effective source",
                ));
            }
            false if verification.basis().finalization_source().is_none() => {
                return Err(invalid(
                    Phase::Normalize,
                    "a SemVer transition requires a post-finalization source basis",
                ));
            }
            false
                if version.source_basis() == after
                    || !after.contains_scopes(version.source_basis()) =>
            {
                return Err(invalid(
                    Phase::Normalize,
                    "a SemVer transition must advance the exact prior source scopes",
                ));
            }
            false => {}
        }
        Ok(Self {
            verification,
            version,
            manifests,
        })
    }

    #[must_use]
    pub const fn verification(&self) -> &VerificationEvidence {
        &self.verification
    }

    #[must_use]
    pub const fn version(&self) -> &VersionDecision {
        &self.version
    }

    #[must_use]
    pub const fn manifests(&self) -> &ManifestBasis {
        &self.manifests
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalizationEvidenceWire {
    verification: VerificationEvidence,
    version: VersionDecision,
    manifests: ManifestBasis,
}

impl<'de> Deserialize<'de> for FinalizationEvidence {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = FinalizationEvidenceWire::deserialize(deserializer)?;
        Self::new(wire.verification, wire.version, wire.manifests).map_err(de::Error::custom)
    }
}

/// Successful deterministic plan-generation evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationEvidence {
    basis: EvidenceBasis,
    snapshot: ArtifactIdentity,
}

/// Caller-authored deterministic-generation proposal at the exact frozen
/// pre-effect source basis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationProposal {
    basis: EvidenceBasis,
    snapshot: ArtifactIdentity,
}

impl GenerationProposal {
    #[must_use]
    pub const fn new(basis: EvidenceBasis, snapshot: ArtifactIdentity) -> Self {
        Self { basis, snapshot }
    }

    #[must_use]
    pub const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    #[must_use]
    pub const fn snapshot(&self) -> &ArtifactIdentity {
        &self.snapshot
    }
}

/// Provisional return for a declaration-owned source-mutating effect.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceEffectProposal {
    Finalization(FinalizationProposal),
    Generation(GenerationProposal),
}

impl SourceEffectProposal {
    pub(crate) const fn basis(&self) -> &EvidenceBasis {
        match self {
            Self::Finalization(value) => value.verification().basis(),
            Self::Generation(value) => value.basis(),
        }
    }
}

impl GenerationEvidence {
    #[must_use]
    pub const fn new(basis: EvidenceBasis, snapshot: ArtifactIdentity) -> Self {
        Self { basis, snapshot }
    }

    #[must_use]
    pub const fn basis(&self) -> &EvidenceBasis {
        &self.basis
    }

    #[must_use]
    pub const fn snapshot(&self) -> &ArtifactIdentity {
        &self.snapshot
    }
}

/// Typed successful payload for an external effect.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectResult {
    Verification(VerificationEvidence),
    Publication(PublicationEvidence),
    Cleanup(CleanupEvidence),
    Finalization(FinalizationEvidence),
    Generation(GenerationEvidence),
}

impl EffectResult {
    pub(crate) fn basis(&self) -> &EvidenceBasis {
        match self {
            Self::Verification(value) => value.basis(),
            Self::Publication(value) => value.basis(),
            Self::Cleanup(value) => value.basis(),
            Self::Finalization(value) => value.verification().basis(),
            Self::Generation(value) => value.basis(),
        }
    }
}

/// Terminal submission for an exact effect checkout.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EffectSubmission {
    outcome: EffectOutcome,
    result: Option<EffectResult>,
    proposal: Option<SourceEffectProposal>,
    #[serde(skip_serializing)]
    repository_spans: Box<[RepositorySpanEvidence]>,
}

impl EffectSubmission {
    pub fn new(outcome: EffectOutcome, result: Option<EffectResult>) -> Result<Self> {
        Self::from_parts(outcome, result, None, Vec::new())
    }

    pub fn propose(outcome: EffectOutcome, proposal: SourceEffectProposal) -> Result<Self> {
        Self::from_parts(outcome, None, Some(proposal), Vec::new())
    }

    pub(crate) fn with_repository_spans(
        outcome: EffectOutcome,
        result: Option<EffectResult>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        Self::from_parts(outcome, result, None, repository_spans)
    }

    fn from_parts(
        outcome: EffectOutcome,
        result: Option<EffectResult>,
        proposal: Option<SourceEffectProposal>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        match (outcome.status(), result.as_ref(), proposal.as_ref()) {
            (EffectStatus::Succeeded, Some(result), None) => {
                validate_effect_result(outcome.checkout().action(), result)?;
            }
            (EffectStatus::Succeeded, None, Some(proposal)) => {
                validate_source_effect_proposal(outcome.checkout().action(), proposal)?;
            }
            (EffectStatus::Succeeded, None, None) => {
                return Err(invalid(
                    Phase::Normalize,
                    "a successful external effect requires typed evidence or a source proposal",
                ));
            }
            (EffectStatus::Succeeded, Some(_), Some(_)) => {
                return Err(invalid(
                    Phase::Normalize,
                    "an external effect cannot contain both derived evidence and a proposal",
                ));
            }
            (
                EffectStatus::Failed | EffectStatus::Blocked | EffectStatus::Interrupted,
                Some(_) | None,
                Some(_),
            )
            | (
                EffectStatus::Failed | EffectStatus::Blocked | EffectStatus::Interrupted,
                Some(_),
                None,
            ) => {
                return Err(invalid(
                    Phase::Normalize,
                    "an unsuccessful external effect cannot claim evidence or a proposal",
                ));
            }
            (
                EffectStatus::Failed | EffectStatus::Blocked | EffectStatus::Interrupted,
                None,
                None,
            ) => {}
        }
        if repository_spans
            .windows(2)
            .any(|pair| pair[0].repository() >= pair[1].repository())
        {
            return Err(invalid(
                Phase::Normalize,
                "effect repository span evidence must be strictly repository-sorted and unique",
            ));
        }
        if outcome.status() != EffectStatus::Succeeded && !repository_spans.is_empty() {
            return Err(invalid(
                Phase::Normalize,
                "an unsuccessful effect cannot claim repository span evidence",
            ));
        }
        Ok(Self {
            outcome,
            result,
            proposal,
            repository_spans: repository_spans.into_boxed_slice(),
        })
    }

    #[must_use]
    pub const fn outcome(&self) -> EffectOutcome {
        self.outcome
    }

    #[must_use]
    pub const fn result(&self) -> Option<&EffectResult> {
        self.result.as_ref()
    }

    #[must_use]
    pub const fn proposal(&self) -> Option<&SourceEffectProposal> {
        self.proposal.as_ref()
    }

    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanEvidence] {
        &self.repository_spans
    }

    pub(crate) fn restore_repository_spans(
        self,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        Self::from_parts(self.outcome, self.result, self.proposal, repository_spans)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectSubmissionWire {
    outcome: EffectOutcome,
    result: Option<EffectResult>,
    proposal: Option<SourceEffectProposal>,
}

impl<'de> Deserialize<'de> for EffectSubmission {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectSubmissionWire::deserialize(deserializer)?;
        Self::from_parts(wire.outcome, wire.result, wire.proposal, Vec::new())
            .map_err(de::Error::custom)
    }
}

/// Frozen external-effect checkout contract.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EffectAssignment {
    checkout: EffectCheckout,
    action: ActionKind,
    evidence: EvidencePackage,
    outcome: EffectOutcomeKind,
}

impl EffectAssignment {
    pub fn new(checkout: EffectCheckout, evidence: EvidencePackage) -> Result<Self> {
        let action = checkout.action();
        Self::from_frozen(checkout, action, evidence, true)
    }

    fn from_frozen(
        checkout: EffectCheckout,
        action: ActionKind,
        evidence: EvidencePackage,
        require_active: bool,
    ) -> Result<Self> {
        if checkout.action() != action {
            return Err(invalid(
                Phase::Normalize,
                "effect checkout and frozen action disagree",
            ));
        }
        let Some(spec) = known_action_spec(action) else {
            return Err(invalid_transition(
                Phase::Effect,
                "the requested effect is not known to the compiled workflow",
            ));
        };
        if require_active && !spec.active() {
            return Err(invalid_transition(
                Phase::Effect,
                "the requested effect is not active in the compiled workflow",
            ));
        }
        if spec.executor() != crate::ExecutorKind::ExternalEffect {
            return Err(invalid(
                Phase::Normalize,
                "the effect does not match an external-effect action",
            ));
        }
        if !evidence.basis().revisions().contains(&checkout.target()) {
            return Err(invalid(
                Phase::Normalize,
                "effect evidence must contain its exact target revision",
            ));
        }
        if !evidence.provenance().is_empty() {
            return Err(invalid(
                Phase::Normalize,
                "external effects cannot claim role-review provenance",
            ));
        }
        validate_repository_span_contract(&evidence, spec.executor(), spec.basis_transition())?;
        Ok(Self {
            checkout,
            action,
            evidence,
            outcome: EffectOutcomeKind::from_policy(spec.outcome()).ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "the declared action does not accept an external-effect outcome",
                )
            })?,
        })
    }

    #[must_use]
    pub const fn checkout(&self) -> EffectCheckout {
        self.checkout
    }

    #[must_use]
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn evidence(&self) -> &EvidencePackage {
        &self.evidence
    }

    #[must_use]
    pub const fn outcome(&self) -> EffectOutcomeKind {
        self.outcome
    }

    /// Operational Git bases are stored in a private persistence sidecar and
    /// deliberately omitted from the public assignment wire.
    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanBasis] {
        self.evidence.repository_spans()
    }

    pub(crate) fn with_repository_spans(
        self,
        repository_spans: Vec<RepositorySpanBasis>,
    ) -> Result<Self> {
        Self::from_frozen(
            self.checkout,
            self.action,
            self.evidence.with_repository_spans(repository_spans)?,
            false,
        )
    }
}

/// Frozen effect result contract derived from the workflow declaration.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectOutcomeKind {
    Verification,
    Publication,
    Cleanup,
    Finalization,
    Generation,
}

impl EffectOutcomeKind {
    fn from_policy(policy: OutcomePolicy) -> Option<Self> {
        match policy {
            OutcomePolicy::Verification => Some(Self::Verification),
            OutcomePolicy::Publication => Some(Self::Publication),
            OutcomePolicy::Cleanup => Some(Self::Cleanup),
            OutcomePolicy::Finalization => Some(Self::Finalization),
            OutcomePolicy::Generation => Some(Self::Generation),
            OutcomePolicy::Implementation
            | OutcomePolicy::Review
            | OutcomePolicy::ArchitecturalReview
            | OutcomePolicy::Adjudication => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectAssignmentWire {
    checkout: EffectCheckout,
    action: ActionKind,
    evidence: EvidencePackage,
    outcome: EffectOutcomeKind,
}

impl<'de> Deserialize<'de> for EffectAssignment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectAssignmentWire::deserialize(deserializer)?;
        let value = Self::from_frozen(wire.checkout, wire.action, wire.evidence, false)
            .map_err(de::Error::custom)?;
        if value.action != wire.action || value.outcome != wire.outcome {
            return Err(de::Error::custom("noncanonical external-effect contract"));
        }
        Ok(value)
    }
}

fn validate_effect_result(action: ActionKind, result: &EffectResult) -> Result<()> {
    let expected = crate::workflow::known_action_spec(action)
        .and_then(|spec| EffectOutcomeKind::from_policy(spec.outcome()))
        .ok_or_else(|| invalid(Phase::Normalize, "effect action is not declared"))?;
    let actual = match result {
        EffectResult::Verification(_) => EffectOutcomeKind::Verification,
        EffectResult::Publication(_) => EffectOutcomeKind::Publication,
        EffectResult::Cleanup(_) => EffectOutcomeKind::Cleanup,
        EffectResult::Finalization(_) => EffectOutcomeKind::Finalization,
        EffectResult::Generation(_) => EffectOutcomeKind::Generation,
    };
    if expected != actual {
        return Err(invalid(
            Phase::Normalize,
            "effect evidence does not match the declared outcome contract",
        ));
    }
    let verification = match result {
        EffectResult::Verification(value) => Some(value),
        EffectResult::Finalization(value) => Some(value.verification()),
        EffectResult::Publication(_) | EffectResult::Cleanup(_) | EffectResult::Generation(_) => {
            None
        }
    };
    if let Some(verification) = verification {
        let declared = crate::workflow::known_action_spec(action)
            .expect("the action was resolved above")
            .verification();
        if verification.profile() != declared {
            return Err(invalid(
                Phase::Normalize,
                "verification evidence uses the wrong declared gate profile",
            ));
        }
    }
    Ok(())
}

fn validate_source_effect_proposal(
    action: ActionKind,
    proposal: &SourceEffectProposal,
) -> Result<()> {
    let spec = crate::workflow::known_action_spec(action)
        .ok_or_else(|| invalid(Phase::Normalize, "effect action is not declared"))?;
    if spec.basis_transition() != BasisTransitionPolicy::FinalizationSource {
        return Err(invalid(
            Phase::Normalize,
            "read-only external effect cannot carry a source proposal",
        ));
    }
    let expected = EffectOutcomeKind::from_policy(spec.outcome()).ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "source-mutating action lacks an effect outcome contract",
        )
    })?;
    let actual = match proposal {
        SourceEffectProposal::Finalization(value) => {
            if value.verification().profile() != spec.verification() {
                return Err(invalid(
                    Phase::Normalize,
                    "finalization proposal uses the wrong declared gate profile",
                ));
            }
            EffectOutcomeKind::Finalization
        }
        SourceEffectProposal::Generation(_) => EffectOutcomeKind::Generation,
    };
    if actual != expected {
        return Err(invalid(
            Phase::Normalize,
            "source proposal does not match the declared outcome contract",
        ));
    }
    Ok(())
}

/// Exact immutable planning candidate and its frozen selected revisions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateLifecycleContext {
    candidate: CandidateReference,
    revisions: Box<[RevisionPath]>,
    package: crate::PlanningReviewPackage,
}

impl CandidateLifecycleContext {
    pub fn new(
        candidate: CandidateReference,
        revisions: impl Into<Box<[RevisionPath]>>,
        package: crate::PlanningReviewPackage,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let revisions = revisions.into();
        if revisions.is_empty() || revisions.len() > limits.max_selected_entities_per_project() {
            return Err(invalid(
                Phase::Derive,
                "candidate lifecycle context requires a bounded selection",
            ));
        }
        if revisions
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
            || revisions
                .iter()
                .any(|revision| revision.path().project() != candidate.project())
        {
            return Err(invalid(
                Phase::Derive,
                "candidate revisions must be project-local, path-sorted, and unique",
            ));
        }
        let exact_project = RevisionPath::new(
            PlanningPath::Project(candidate.project()),
            PathVersion::new(candidate.revision().get())
                .expect("candidate revisions are positive path versions"),
        );
        if !revisions.contains(&exact_project) {
            return Err(invalid(
                Phase::Derive,
                "candidate selection omits its exact project revision",
            ));
        }
        if package.candidate() != candidate {
            return Err(invalid(
                Phase::Derive,
                "candidate lifecycle context has the wrong immutable review package",
            ));
        }
        Ok(Self {
            candidate,
            revisions,
            package,
        })
    }

    #[must_use]
    pub const fn candidate(&self) -> CandidateReference {
        self.candidate
    }

    #[must_use]
    pub fn revisions(&self) -> &[RevisionPath] {
        &self.revisions
    }

    #[must_use]
    pub const fn package(&self) -> &crate::PlanningReviewPackage {
        &self.package
    }
}

/// Complete, non-persisted planning and evidence context used for derivation.
///
/// Construction is fail-closed: a caller cannot omit the project revision,
/// accepted planning review, selected parent, dependency endpoint, or an exact
/// currentness component and still obtain lifecycle authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecyclePlanningContext {
    project: ProjectPath,
    selected: Box<[RevisionPath]>,
    impact_generations: Box<[(PlanningPath, ProjectRevision)]>,
    git_scopes: Box<[(PlanningPath, Box<[GitScope]>)]>,
    current_source_basis: SourceBasis,
    dependencies: Box<[crate::Dependency]>,
    lineage: Box<[crate::Lineage]>,
    planning_reviews: Box<[(ProjectRevision, RoleAttemptPath)]>,
    candidate: Option<CandidateLifecycleContext>,
}

impl LifecyclePlanningContext {
    #[must_use]
    pub fn new(
        project: ProjectPath,
        selected: impl Into<Box<[RevisionPath]>>,
        impact_generations: impl Into<Box<[(PlanningPath, ProjectRevision)]>>,
        dependencies: impl Into<Box<[crate::Dependency]>>,
        lineage: impl Into<Box<[crate::Lineage]>>,
        planning_reviews: impl Into<Box<[(ProjectRevision, RoleAttemptPath)]>>,
        candidate: Option<CandidateLifecycleContext>,
    ) -> Self {
        let selected = selected.into();
        let git_scopes = selected
            .iter()
            .map(|revision| (revision.path(), Box::new([]) as Box<[GitScope]>))
            .collect::<Vec<_>>();
        Self {
            project,
            selected,
            impact_generations: impact_generations.into(),
            git_scopes: git_scopes.into_boxed_slice(),
            current_source_basis: SourceBasis::empty(),
            dependencies: dependencies.into(),
            lineage: lineage.into(),
            planning_reviews: planning_reviews.into(),
            candidate,
        }
    }

    /// Replaces the compatibility empty source context with the exact current
    /// authored-scope allocation derived from repository ledgers.
    #[must_use]
    pub fn with_source(
        mut self,
        git_scopes: impl Into<Box<[(PlanningPath, Box<[GitScope]>)]>>,
        current_source_basis: SourceBasis,
    ) -> Self {
        self.git_scopes = git_scopes.into();
        self.current_source_basis = current_source_basis;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleContext {
    project: ProjectPath,
    selected: Box<[RevisionPath]>,
    impact_generations: Box<[(PlanningPath, ProjectRevision)]>,
    git_scopes: Box<[(PlanningPath, Box<[GitScope]>)]>,
    current_source_basis: SourceBasis,
    dependencies: Box<[crate::Dependency]>,
    lineage: Box<[crate::Lineage]>,
    planning_reviews: Box<[(ProjectRevision, RoleAttemptPath)]>,
    candidate: Option<CandidateLifecycleContext>,
    occupied_attempts: Box<[RoleAttemptPath]>,
}

impl LifecycleContext {
    pub fn new(
        planning: LifecyclePlanningContext,
        occupied_attempts: impl Into<Box<[RoleAttemptPath]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let LifecyclePlanningContext {
            project,
            selected,
            impact_generations,
            git_scopes,
            current_source_basis,
            dependencies,
            lineage,
            planning_reviews,
            candidate,
        } = planning;
        if selected.len() > limits.max_selected_entities_per_project() {
            return Err(invalid(
                Phase::Derive,
                "selected lifecycle context exceeds its entity limit",
            ));
        }
        if selected
            .windows(2)
            .any(|pair| pair[0].path() >= pair[1].path())
            || selected
                .iter()
                .any(|revision| revision.path().project() != project)
        {
            return Err(invalid(
                Phase::Derive,
                "selected lifecycle revisions must be project-local and strictly path-sorted",
            ));
        }
        let project_revision = selected
            .iter()
            .find(|revision| revision.path() == PlanningPath::Project(project))
            .copied();
        if selected.is_empty() != project_revision.is_none() {
            return Err(invalid(
                Phase::Derive,
                "nonempty selected planning must include its project revision",
            ));
        }
        if impact_generations.len() != selected.len()
            || impact_generations
                .windows(2)
                .any(|pair| pair[0].0 >= pair[1].0)
            || selected.iter().zip(impact_generations.iter()).any(
                |(revision, (path, generation))| {
                    revision.path() != *path
                        || project_revision.is_some_and(|project_revision| {
                            generation.get() > project_revision.version().get()
                        })
                },
            )
        {
            return Err(invalid(
                Phase::Derive,
                "planning-impact generations must exactly cover selected paths in canonical order",
            ));
        }
        if git_scopes.len() != selected.len()
            || git_scopes.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            || selected
                .iter()
                .zip(git_scopes.iter())
                .any(|(revision, (path, _))| revision.path() != *path)
        {
            return Err(invalid(
                Phase::Derive,
                "lifecycle Git-scope allocations must exactly cover selected paths in canonical order",
            ));
        }
        let mut all_scopes = Vec::new();
        for (_, scopes) in &*git_scopes {
            let normalized = normalize_scopes(scopes.to_vec())?;
            if normalized.as_ref() != scopes.as_ref() {
                return Err(invalid(
                    Phase::Derive,
                    "lifecycle Git scopes must be canonically sorted",
                ));
            }
            all_scopes.extend(scopes.iter().cloned());
        }
        for (index, scope) in all_scopes.iter().enumerate() {
            if all_scopes
                .iter()
                .skip(index + 1)
                .any(|other| scope.intersects(other))
            {
                return Err(invalid(
                    Phase::Derive,
                    "accepted lifecycle Git scopes must form a project-wide non-overlapping partition",
                ));
            }
        }
        all_scopes.sort();
        if !current_source_basis.scopes().eq(all_scopes.iter()) {
            return Err(invalid(
                Phase::Derive,
                "current source basis must exactly cover accepted lifecycle Git scopes",
            ));
        }
        for revision in &*selected {
            if let Some(parent) = revision.path().parent()
                && !selected.iter().any(|candidate| candidate.path() == parent)
            {
                return Err(invalid(
                    Phase::Derive,
                    "selected planning omits a required parent",
                ));
            }
        }
        let impact_review_generations = impact_generations
            .iter()
            .map(|(_, generation)| *generation)
            .collect::<BTreeSet<_>>();
        if planning_reviews
            .windows(2)
            .any(|pair| pair[0].0 >= pair[1].0)
            || planning_reviews.iter().any(|(generation, review)| {
                review.role() != RoleKind::Reviewer
                    || review.revision().path() != PlanningPath::Project(project)
                    || review.revision().version().get() != generation.get()
            })
            || planning_reviews
                .iter()
                .map(|(generation, _)| *generation)
                .collect::<BTreeSet<_>>()
                != impact_review_generations
        {
            return Err(invalid(
                Phase::Derive,
                "planning-impact generations require exact accepted planning-review provenance",
            ));
        }
        if candidate
            .as_ref()
            .is_some_and(|candidate| candidate.candidate().project() != project)
            || (selected.is_empty() && candidate.is_none())
        {
            return Err(invalid(
                Phase::Derive,
                "lifecycle context requires accepted planning or a project-local candidate",
            ));
        }

        let dependencies: Box<[crate::Dependency]> = dependencies;
        if dependencies.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Derive,
                "lifecycle dependencies must be strictly sorted and unique",
            ));
        }
        if dependencies.iter().any(|dependency| {
            !selected.contains(&dependency.predecessor())
                || !selected.contains(&dependency.dependent())
        }) || !revision_graph_is_acyclic(
            dependencies
                .iter()
                .map(|edge| (edge.predecessor(), edge.dependent())),
        ) {
            return Err(invalid(
                Phase::Derive,
                "lifecycle dependencies must reference exact selected revisions and form a DAG",
            ));
        }

        let lineage: Box<[crate::Lineage]> = lineage;
        if !lineage_is_contextually_valid(
            &lineage,
            project,
            project_revision.map(|revision| revision.version().get()),
        ) {
            return Err(invalid(
                Phase::Derive,
                "accepted lineage must be canonical, current, project-local, and acyclic",
            ));
        }

        let occupied_attempts = occupied_attempts.into();
        if occupied_attempts.windows(2).any(|pair| pair[0] >= pair[1])
            || occupied_attempts
                .iter()
                .any(|attempt| attempt.revision().path().project() != project)
        {
            return Err(invalid(
                Phase::Derive,
                "occupied role attempts must be sorted, unique, and project-local",
            ));
        }

        Ok(Self {
            project,
            selected,
            impact_generations,
            git_scopes,
            current_source_basis,
            dependencies,
            lineage,
            planning_reviews,
            candidate,
            occupied_attempts,
        })
    }

    /// Builds a read-only projection context for retained lifecycle history
    /// after an initial candidate was abandoned before any planning revision
    /// was accepted. It grants no current candidate, planning, or action basis.
    pub fn history_only(
        project: ProjectPath,
        occupied_attempts: impl Into<Box<[RoleAttemptPath]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let occupied_attempts = occupied_attempts.into();
        if occupied_attempts.len() > max_lifecycle_records(limits)
            || occupied_attempts.windows(2).any(|pair| pair[0] >= pair[1])
            || occupied_attempts
                .iter()
                .any(|attempt| attempt.revision().path().project() != project)
        {
            return Err(invalid(
                Phase::Derive,
                "history-only role attempts must be bounded, sorted, unique, and project-local",
            ));
        }
        Ok(Self {
            project,
            selected: Box::new([]),
            impact_generations: Box::new([]),
            git_scopes: Box::new([]),
            current_source_basis: SourceBasis::empty(),
            dependencies: Box::new([]),
            lineage: Box::new([]),
            planning_reviews: Box::new([]),
            candidate: None,
            occupied_attempts,
        })
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub fn selected(&self) -> &[RevisionPath] {
        &self.selected
    }

    #[must_use]
    pub fn impact_generations(&self) -> &[(PlanningPath, ProjectRevision)] {
        &self.impact_generations
    }

    #[must_use]
    pub fn git_scopes(&self) -> &[(PlanningPath, Box<[GitScope]>)] {
        &self.git_scopes
    }

    #[must_use]
    pub const fn current_source_basis(&self) -> &SourceBasis {
        &self.current_source_basis
    }

    pub(crate) fn git_scopes_for(&self, path: PlanningPath) -> Option<&[GitScope]> {
        self.git_scopes
            .binary_search_by_key(&path, |(candidate, _)| *candidate)
            .ok()
            .map(|index| self.git_scopes[index].1.as_ref())
    }

    #[must_use]
    pub fn dependencies(&self) -> &[crate::Dependency] {
        &self.dependencies
    }

    #[must_use]
    pub fn lineage(&self) -> &[crate::Lineage] {
        &self.lineage
    }

    #[must_use]
    pub fn planning_reviews(&self) -> &[(ProjectRevision, RoleAttemptPath)] {
        &self.planning_reviews
    }

    #[must_use]
    pub const fn candidate(&self) -> Option<&CandidateLifecycleContext> {
        self.candidate.as_ref()
    }

    #[must_use]
    pub fn occupied_attempts(&self) -> &[RoleAttemptPath] {
        &self.occupied_attempts
    }

    fn selected_revision(&self, path: PlanningPath) -> Option<RevisionPath> {
        self.selected
            .binary_search_by_key(&path, |revision| revision.path())
            .ok()
            .map(|index| self.selected[index])
    }

    fn impact_generation(&self, path: PlanningPath) -> Option<ProjectRevision> {
        self.impact_generations
            .binary_search_by_key(&path, |(candidate, _)| *candidate)
            .ok()
            .map(|index| self.impact_generations[index].1)
    }

    fn planning_review_for(&self, path: PlanningPath) -> Option<RoleAttemptPath> {
        let generation = self.impact_generation(path)?;
        self.planning_reviews
            .binary_search_by_key(&generation, |(candidate, _)| *candidate)
            .ok()
            .map(|index| self.planning_reviews[index].1)
    }
}

/// Persisted exact basis against which lifecycle evidence is judged current.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleBasisAuthority {
    check_policy: CheckPolicyBasis,
    toolchain: ToolchainBasis,
    configuration: ConfigurationBasis,
    implementation_source: SourceBasis,
    finalization_source: Option<SourceBasis>,
}

/// Persisted lifecycle-basis state. `Unknown` is a fail-closed reconciliation
/// blocker after a mutating owner cannot prove its observed post-state.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleBasisState {
    Unestablished,
    Current(LifecycleBasisAuthority),
    Unknown,
}

/// Observation attached to every terminal lifecycle owner after basis exists.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BasisObservation {
    Known(LifecycleBasisAuthority),
    Unknown,
}

impl LifecycleBasisAuthority {
    #[must_use]
    pub const fn new(
        check_policy: CheckPolicyBasis,
        toolchain: ToolchainBasis,
        configuration: ConfigurationBasis,
        implementation_source: SourceBasis,
        finalization_source: Option<SourceBasis>,
    ) -> Self {
        Self {
            check_policy,
            toolchain,
            configuration,
            implementation_source,
            finalization_source,
        }
    }

    #[must_use]
    pub const fn check_policy(&self) -> &CheckPolicyBasis {
        &self.check_policy
    }

    #[must_use]
    pub const fn toolchain(&self) -> &ToolchainBasis {
        &self.toolchain
    }

    #[must_use]
    pub const fn configuration(&self) -> &ConfigurationBasis {
        &self.configuration
    }

    #[must_use]
    pub const fn implementation_source(&self) -> &SourceBasis {
        &self.implementation_source
    }

    #[must_use]
    pub const fn finalization_source(&self) -> Option<&SourceBasis> {
        self.finalization_source.as_ref()
    }
}

fn authority_matches_evidence(
    authority: &LifecycleBasisAuthority,
    evidence: &EvidenceBasis,
) -> bool {
    authority.check_policy() == evidence.check_policy()
        && authority.toolchain() == evidence.toolchain()
        && authority.configuration() == evidence.configuration()
        && authority
            .implementation_source()
            .covers(evidence.implementation_source())
        && evidence.finalization_source().is_none_or(|required| {
            authority
                .finalization_source()
                .is_some_and(|current| current.covers(required))
        })
}

fn effective_source_planes<'a>(
    authority: &'a LifecycleBasisAuthority,
    current: &'a SourceBasis,
) -> (&'a SourceBasis, Option<&'a SourceBasis>) {
    match authority.finalization_source() {
        Some(finalization) if finalization == current => {
            (authority.implementation_source(), Some(current))
        }
        Some(_) | None => (current, None),
    }
}

fn assignment_source_planes<'a>(
    authority: &'a LifecycleBasisAuthority,
    current: &'a SourceBasis,
) -> (&'a SourceBasis, Option<&'a SourceBasis>) {
    match authority.finalization_source() {
        None => (authority.implementation_source(), None),
        Some(_) => effective_source_planes(authority, current),
    }
}

fn planning_scope_matches(left: &EvidenceBasis, right: &EvidenceBasis) -> bool {
    left.revisions() == right.revisions()
        && left.target_impact_generation() == right.target_impact_generation()
}

fn assignment_scope_matches_context(
    evidence: &AssignmentEvidence,
    target: ActionTarget,
    required_revisions: &[RevisionPath],
    context: &LifecycleContext,
) -> bool {
    match evidence {
        AssignmentEvidence::Lifecycle(package) => {
            revision_scope_matches(package.basis().revisions(), required_revisions)
                && context.selected_revision(target.revision().path()) == Some(target.revision())
                && context.impact_generation(target.revision().path())
                    == Some(package.basis().target_impact_generation())
        }
        AssignmentEvidence::Candidate(_) | AssignmentEvidence::SourceReview(_) => true,
    }
}

fn revision_scope_matches(frozen: &[RevisionPath], current: &[RevisionPath]) -> bool {
    frozen.len() == current.len()
        && frozen.iter().zip(current).all(|(frozen, current)| {
            frozen == current
                || (frozen.path() == current.path()
                    && matches!(frozen.path(), PlanningPath::Project(_))
                    && frozen.version() <= current.version())
        })
}

fn validate_authorized_basis_transition(
    action: ActionKind,
    before: &EvidenceBasis,
    after: &LifecycleBasisAuthority,
) -> Result<()> {
    let spec = known_action_spec(action)
        .ok_or_else(|| invalid(Phase::Normalize, "basis transition action is not declared"))?;
    if after.check_policy() != before.check_policy()
        || after.toolchain() != before.toolchain()
        || after.configuration() != before.configuration()
    {
        return Err(invalid(
            Phase::Normalize,
            "an action cannot rewrite check-policy, toolchain, or configuration authority",
        ));
    }
    let valid = match spec.basis_transition() {
        BasisTransitionPolicy::ReadOnly => authority_matches_evidence(after, before),
        BasisTransitionPolicy::ImplementationSource => {
            after
                .implementation_source()
                .contains_scopes(before.implementation_source())
                && before.finalization_source().is_none_or(|required| {
                    after
                        .finalization_source()
                        .is_some_and(|current| current.covers(required))
                })
        }
        BasisTransitionPolicy::FinalizationSource => {
            authority_matches_evidence(after, before)
                || (after
                    .implementation_source()
                    .covers(before.implementation_source())
                    && after.finalization_source().is_some_and(|current| {
                        current.contains_scopes(before.implementation_source())
                    }))
        }
    };
    if !valid {
        return Err(invalid(
            Phase::Normalize,
            "observed post-basis contradicts the declared transition policy",
        ));
    }
    Ok(())
}

fn validate_terminal_observation(
    assignment: &RoleAssignment,
    submission: Option<&RoleSubmission>,
    observation: Option<&BasisObservation>,
) -> Result<()> {
    match (submission, assignment.evidence(), observation) {
        (None, _, None) => Ok(()),
        (None, _, Some(_)) => Err(invalid(
            Phase::Normalize,
            "a live role assignment cannot have a post-basis observation",
        )),
        (Some(_), AssignmentEvidence::Candidate(package), None)
            if known_action_spec(assignment.action()).is_some_and(|spec| {
                spec.assignment_basis() == AssignmentBasisMode::CandidatePackage
                    && assignment.target() == ActionTarget::Candidate(package.candidate())
            }) =>
        {
            Ok(())
        }
        (Some(_), AssignmentEvidence::Candidate(_), Some(_)) => Err(invalid(
            Phase::Normalize,
            "bootstrap planning review cannot establish lifecycle source authority",
        )),
        (Some(_), AssignmentEvidence::SourceReview(_), None) => Ok(()),
        (Some(_), AssignmentEvidence::SourceReview(_), Some(_)) => Err(invalid(
            Phase::Normalize,
            "source-review adjudication cannot establish lifecycle source authority",
        )),
        (
            Some(RoleSubmission::Returned(_)),
            AssignmentEvidence::Lifecycle(_),
            Some(BasisObservation::Unknown),
        ) => Ok(()),
        (
            Some(RoleSubmission::Returned(_)),
            AssignmentEvidence::Lifecycle(_),
            Some(BasisObservation::Known(_)),
        ) => Err(invalid(
            Phase::Normalize,
            "a returned role must record unknown post-basis observation",
        )),
        (Some(submission), AssignmentEvidence::Lifecycle(package), Some(observation)) => {
            match observation {
                BasisObservation::Known(after) => {
                    if !role_submission_semantically_accepted(Some(submission)) {
                        return Err(invalid(
                            Phase::Normalize,
                            "an unaccepted role outcome must record unknown post-basis observation",
                        ));
                    }
                    validate_authorized_basis_transition(
                        assignment.action(),
                        package.basis(),
                        after,
                    )?;
                    if let RoleSubmission::Implementation(outcome) = submission
                        && validate_implementation_spans(assignment, outcome)?
                            != after.implementation_source().subset(
                                &package
                                    .basis()
                                    .implementation_source()
                                    .scopes()
                                    .cloned()
                                    .collect::<Vec<_>>(),
                            )?
                    {
                        return Err(invalid(
                            Phase::Normalize,
                            "observed implementation source differs from exact repository span evidence",
                        ));
                    }
                    if let RoleSubmission::Implementation(outcome) = submission
                        && outcome.status() == ImplementationStatus::Completed
                        && !outcome.verification().is_some_and(|verification| {
                            planning_scope_matches(package.basis(), verification.basis())
                                && authority_matches_evidence(after, verification.basis())
                        })
                    {
                        return Err(invalid(
                            Phase::Normalize,
                            "completed implementation verification does not prove its observed post-basis",
                        ));
                    }
                }
                BasisObservation::Unknown => {
                    if role_submission_semantically_accepted(Some(submission)) {
                        return Err(invalid(
                            Phase::Normalize,
                            "an accepted role outcome requires a known observed post-basis",
                        ));
                    }
                }
            }
            Ok(())
        }
        (Some(_), AssignmentEvidence::Lifecycle(_), None) => Err(invalid(
            Phase::Normalize,
            "a terminal lifecycle role requires a known or unknown post-basis observation",
        )),
        (Some(_), AssignmentEvidence::Candidate(_), None) => Err(invalid(
            Phase::Normalize,
            "candidate evidence is not valid for this terminal action",
        )),
    }
}

fn validate_effect_observation(
    assignment: &EffectAssignment,
    submission: Option<&EffectSubmission>,
    observation: Option<&BasisObservation>,
) -> Result<()> {
    if let Some(submission) = submission {
        validate_effect_repository_spans(assignment, submission)?;
    }
    match (submission, observation) {
        (None, None) => Ok(()),
        (None, Some(_)) => Err(invalid(
            Phase::Normalize,
            "a live effect cannot have a post-basis observation",
        )),
        (Some(submission), Some(BasisObservation::Unknown))
            if submission.outcome().status() != EffectStatus::Succeeded =>
        {
            Ok(())
        }
        (Some(submission), Some(BasisObservation::Known(_)))
            if submission.outcome().status() != EffectStatus::Succeeded =>
        {
            Err(invalid(
                Phase::Normalize,
                "an unsuccessful effect must record unknown post-basis observation",
            ))
        }
        (Some(submission), Some(BasisObservation::Known(after))) => {
            validate_authorized_basis_transition(
                assignment.action(),
                assignment.evidence().basis(),
                after,
            )?;
            if submission.outcome().status() == EffectStatus::Succeeded
                && !submission.result().is_some_and(|result| {
                    planning_scope_matches(assignment.evidence().basis(), result.basis())
                        && authority_matches_evidence(after, result.basis())
                })
            {
                return Err(invalid(
                    Phase::Normalize,
                    "successful effect evidence does not prove its observed post-basis",
                ));
            }
            Ok(())
        }
        (Some(submission), Some(BasisObservation::Unknown)) => {
            if submission.outcome().status() == EffectStatus::Succeeded {
                return Err(invalid(
                    Phase::Normalize,
                    "a successful effect requires a known observed post-basis",
                ));
            }
            Ok(())
        }
        (Some(_), None) => Err(invalid(
            Phase::Normalize,
            "a terminal effect requires a known or unknown post-basis observation",
        )),
    }
}

fn validate_effect_repository_spans(
    assignment: &EffectAssignment,
    submission: &EffectSubmission,
) -> Result<()> {
    let transition = known_action_spec(assignment.action())
        .map(|spec| spec.basis_transition())
        .ok_or_else(|| invalid(Phase::Normalize, "effect action is not declared"))?;
    if transition != BasisTransitionPolicy::FinalizationSource {
        return if submission.repository_spans().is_empty() {
            Ok(())
        } else {
            Err(invalid(
                Phase::Normalize,
                "read-only effect cannot claim repository spans",
            ))
        };
    }
    if submission.outcome().status() != EffectStatus::Succeeded {
        return Ok(());
    }
    let mut after = SourceBasis::new(
        assignment
            .evidence()
            .repository_spans()
            .iter()
            .flat_map(|span| span.source_basis().revisions().iter().cloned())
            .collect(),
    )?;
    for evidence in submission.repository_spans() {
        let basis = assignment
            .evidence()
            .repository_spans()
            .iter()
            .find(|basis| basis.repository() == evidence.repository())
            .ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "effect span evidence references an unassigned repository",
                )
            })?;
        if basis.source_basis() != evidence.before_basis() {
            return Err(invalid(
                Phase::Normalize,
                "effect span evidence does not start at its frozen assignment basis",
            ));
        }
        after = after.replacing(evidence.after_basis())?;
    }
    let result = submission.result().ok_or_else(|| {
        invalid(
            Phase::Normalize,
            "successful source-mutating effect lacks result evidence",
        )
    })?;
    let actual = result
        .basis()
        .finalization_source()
        .unwrap_or_else(|| result.basis().implementation_source())
        .subset(&after.scopes().cloned().collect::<Vec<_>>())?;
    if actual != after {
        return Err(invalid(
            Phase::Normalize,
            "effect result source differs from exact derived repository spans",
        ));
    }
    Ok(())
}

/// One persisted role assignment and its optional immutable terminal return.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleAttemptRecord {
    assignment: RoleAssignment,
    submission: Option<RoleSubmission>,
    basis_after: Option<BasisObservation>,
}

impl RoleAttemptRecord {
    pub fn new(
        assignment: RoleAssignment,
        submission: Option<RoleSubmission>,
        basis_after: Option<BasisObservation>,
    ) -> Result<Self> {
        if submission
            .as_ref()
            .is_some_and(|submission| submission.attempt() != assignment.attempt())
        {
            return Err(invalid(
                Phase::Normalize,
                "a role submission belongs to a different assignment",
            ));
        }
        if let Some(submission) = submission.as_ref() {
            validate_role_submission(&assignment, submission)?;
        }
        validate_terminal_observation(&assignment, submission.as_ref(), basis_after.as_ref())?;
        Ok(Self {
            assignment,
            submission,
            basis_after,
        })
    }

    #[must_use]
    pub const fn assignment(&self) -> &RoleAssignment {
        &self.assignment
    }

    #[must_use]
    pub const fn submission(&self) -> Option<&RoleSubmission> {
        self.submission.as_ref()
    }

    #[must_use]
    pub const fn is_live(&self) -> bool {
        self.submission.is_none()
    }

    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleAttemptRecordWire {
    assignment: RoleAssignment,
    submission: Option<RoleSubmission>,
    basis_after: Option<BasisObservation>,
}

impl<'de> Deserialize<'de> for RoleAttemptRecord {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = RoleAttemptRecordWire::deserialize(deserializer)?;
        Self::new(wire.assignment, wire.submission, wire.basis_after).map_err(de::Error::custom)
    }
}

/// One persisted effect checkout and its optional immutable terminal return.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EffectRecord {
    assignment: EffectAssignment,
    submission: Option<EffectSubmission>,
    basis_after: Option<BasisObservation>,
}

impl EffectRecord {
    pub fn new(
        assignment: EffectAssignment,
        submission: Option<EffectSubmission>,
        basis_after: Option<BasisObservation>,
    ) -> Result<Self> {
        if submission
            .as_ref()
            .is_some_and(|submission| submission.outcome().checkout() != assignment.checkout())
        {
            return Err(invalid(
                Phase::Normalize,
                "an effect submission belongs to a different checkout",
            ));
        }
        validate_effect_observation(&assignment, submission.as_ref(), basis_after.as_ref())?;
        Ok(Self {
            assignment,
            submission,
            basis_after,
        })
    }

    #[must_use]
    pub const fn assignment(&self) -> &EffectAssignment {
        &self.assignment
    }

    #[must_use]
    pub const fn submission(&self) -> Option<&EffectSubmission> {
        self.submission.as_ref()
    }

    #[must_use]
    pub const fn is_live(&self) -> bool {
        self.submission.is_none()
    }

    #[must_use]
    pub const fn basis_after(&self) -> Option<&BasisObservation> {
        self.basis_after.as_ref()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectRecordWire {
    assignment: EffectAssignment,
    submission: Option<EffectSubmission>,
    basis_after: Option<BasisObservation>,
}

impl<'de> Deserialize<'de> for EffectRecord {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectRecordWire::deserialize(deserializer)?;
        Self::new(wire.assignment, wire.submission, wire.basis_after).map_err(de::Error::custom)
    }
}

/// Exact role/effect owner still checked out by the lifecycle.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveLifecycleOwner {
    Role(RoleAttemptPath),
    Effect(EffectCheckout),
}

/// Why a currently declared action is not available.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleBlocker {
    MissingPrerequisite,
    StaleEvidence,
    LiveAttempt,
    AcceptedTerminal,
    UnresolvedFinding,
    UnresolvedArchitecturalEscalation,
    SparseDescendants,
    ActionRemoved,
}

/// Derived authority for one concrete action instance.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ActionAuthority {
    action: ActionKind,
    target: ActionTarget,
    executor: crate::ExecutorKind,
    verification: VerificationProfile,
    blockers: Box<[LifecycleBlocker]>,
}

impl ActionAuthority {
    fn new(
        action: ActionKind,
        target: ActionTarget,
        executor: crate::ExecutorKind,
        verification: VerificationProfile,
        blockers: impl Into<Box<[LifecycleBlocker]>>,
    ) -> Result<Self> {
        let spec = known_action_spec(action).ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "derived authority references an unknown action",
            )
        })?;
        validate_target(spec.target(), target)?;
        if executor != spec.executor() || verification != spec.verification() {
            return Err(invalid(
                Phase::Derive,
                "derived authority contradicts the compiled action contract",
            ));
        }
        let blockers = blockers.into();
        if blockers.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(invalid(
                Phase::Derive,
                "derived authority blockers must be strictly sorted and unique",
            ));
        }
        let reports_removed = blockers.contains(&LifecycleBlocker::ActionRemoved);
        if reports_removed == spec.active() {
            return Err(invalid(
                Phase::Derive,
                "derived authority has a noncanonical removed-action disposition",
            ));
        }
        Ok(Self {
            action,
            target,
            executor,
            verification,
            blockers,
        })
    }

    #[must_use]
    pub const fn action(&self) -> ActionKind {
        self.action
    }

    #[must_use]
    pub const fn target(&self) -> ActionTarget {
        self.target
    }

    #[must_use]
    pub const fn executor(&self) -> crate::ExecutorKind {
        self.executor
    }

    #[must_use]
    pub const fn verification(&self) -> VerificationProfile {
        self.verification
    }

    #[must_use]
    pub fn blockers(&self) -> &[LifecycleBlocker] {
        &self.blockers
    }

    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.blockers.is_empty()
    }

    pub(crate) fn canonical_sort_key(&self) -> (u16, ActionTarget) {
        (
            action_precedence_in(declaration_specs(), self.action),
            self.target,
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionAuthorityWire {
    action: ActionKind,
    target: ActionTarget,
    executor: crate::ExecutorKind,
    verification: VerificationProfile,
    blockers: Box<[LifecycleBlocker]>,
}

impl<'de> Deserialize<'de> for ActionAuthority {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ActionAuthorityWire::deserialize(deserializer)?;
        Self::new(
            wire.action,
            wire.target,
            wire.executor,
            wire.verification,
            wire.blockers,
        )
        .map_err(de::Error::custom)
    }
}

/// Canonical normalized authoritative lifecycle rows for one project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LifecycleProjection {
    project: ProjectPath,
    basis: LifecycleBasisState,
    role_attempts: Box<[RoleAttemptRecord]>,
    effects: Box<[EffectRecord]>,
    resolutions: Box<[FindingResolution]>,
}

impl LifecycleProjection {
    pub fn new(
        project: ProjectPath,
        basis: LifecycleBasisState,
        role_attempts: impl Into<Box<[RoleAttemptRecord]>>,
        effects: impl Into<Box<[EffectRecord]>>,
        resolutions: impl Into<Box<[FindingResolution]>>,
        limits: &CoreLimits,
    ) -> Result<Self> {
        let role_attempts = role_attempts.into();
        let effects = effects.into();
        let resolutions = resolutions.into();
        if role_attempts
            .windows(2)
            .any(|pair| pair[0].assignment().attempt() >= pair[1].assignment().attempt())
            || role_attempts
                .iter()
                .any(|record| record.assignment().attempt().revision().path().project() != project)
        {
            return Err(corrupt(
                "lifecycle role records must be project-local, sorted, and unique",
            ));
        }
        if effects
            .windows(2)
            .any(|pair| pair[0].assignment().checkout() >= pair[1].assignment().checkout())
            || effects
                .iter()
                .any(|record| record.assignment().checkout().target().path().project() != project)
        {
            return Err(corrupt(
                "lifecycle effect records must be project-local, sorted, and unique",
            ));
        }
        if resolutions
            .windows(2)
            .any(|pair| pair[0].finding() >= pair[1].finding())
            || resolutions.iter().any(|resolution| {
                resolution.finding().review().revision().path().project() != project
            })
        {
            return Err(corrupt(
                "lifecycle resolutions must be project-local, sorted, and unique",
            ));
        }
        if role_attempts.len() + effects.len() + resolutions.len() > max_lifecycle_records(limits) {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Decode,
                "lifecycle history exceeds the persisted storage contract",
            ));
        }
        let value = Self {
            project,
            basis,
            role_attempts,
            effects,
            resolutions,
        };
        LifecycleState::from_projection_unchecked(&value)?.validate_history(limits)?;
        Ok(value)
    }

    #[must_use]
    pub const fn project(&self) -> ProjectPath {
        self.project
    }

    #[must_use]
    pub const fn basis(&self) -> &LifecycleBasisState {
        &self.basis
    }

    #[must_use]
    pub fn role_attempts(&self) -> &[RoleAttemptRecord] {
        &self.role_attempts
    }

    #[must_use]
    pub fn effects(&self) -> &[EffectRecord] {
        &self.effects
    }

    #[must_use]
    pub fn resolutions(&self) -> &[FindingResolution] {
        &self.resolutions
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LifecycleProjectionWire {
    project: ProjectPath,
    basis: LifecycleBasisState,
    role_attempts: Box<[RoleAttemptRecord]>,
    effects: Box<[EffectRecord]>,
    resolutions: Box<[FindingResolution]>,
}

impl<'de> Deserialize<'de> for LifecycleProjection {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = LifecycleProjectionWire::deserialize(deserializer)?;
        Self::new(
            wire.project,
            wire.basis,
            wire.role_attempts,
            wire.effects,
            wire.resolutions,
            &CoreLimits::intrinsic_decode(),
        )
        .map_err(de::Error::custom)
    }
}

/// Authoritative lifecycle history for one accepted project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LifecycleState {
    project: ProjectPath,
    basis: LifecycleBasisState,
    role_attempts: BTreeMap<RoleAttemptPath, RoleAttemptRecord>,
    effects: BTreeMap<EffectCheckout, EffectRecord>,
    resolutions: BTreeMap<FindingReference, FindingResolution>,
}

impl LifecycleState {
    #[must_use]
    pub(crate) const fn new(project: ProjectPath) -> Self {
        Self {
            project,
            basis: LifecycleBasisState::Unestablished,
            role_attempts: BTreeMap::new(),
            effects: BTreeMap::new(),
            resolutions: BTreeMap::new(),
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

    fn from_projection_unchecked(projection: &LifecycleProjection) -> Result<Self> {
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
            .map(|resolution| (resolution.finding(), resolution))
            .collect();
        Ok(Self {
            project: projection.project(),
            basis: projection.basis().clone(),
            role_attempts,
            effects,
            resolutions,
        })
    }

    pub(crate) fn to_projection(&self, limits: &CoreLimits) -> Result<LifecycleProjection> {
        LifecycleProjection::new(
            self.project,
            self.basis.clone(),
            self.role_attempts.values().cloned().collect::<Vec<_>>(),
            self.effects.values().cloned().collect::<Vec<_>>(),
            self.resolutions.values().cloned().collect::<Vec<_>>(),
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

    fn apply_terminal_observation(&mut self, observation: Option<BasisObservation>) {
        match observation {
            Some(BasisObservation::Known(basis)) => {
                self.basis = LifecycleBasisState::Current(basis);
            }
            Some(BasisObservation::Unknown) | None => {}
        }
    }

    fn validate_recovery_observation(&self, observation: Option<&BasisObservation>) -> Result<()> {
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

    fn validate_history(&self, limits: &CoreLimits) -> Result<()> {
        if self.role_attempts.len() + self.effects.len() + self.resolutions.len()
            > max_lifecycle_records(limits)
        {
            return Err(CoreError::message(
                ErrorKind::ResourceLimit,
                Phase::Decode,
                "lifecycle history exceeds its persisted bound",
            ));
        }
        for record in self.role_attempts.values() {
            RoleAttemptRecord::new(
                record.assignment().clone(),
                record.submission().cloned(),
                record.basis_after().cloned(),
            )?;
        }
        for record in self.effects.values() {
            EffectRecord::new(
                record.assignment().clone(),
                record.submission().cloned(),
                record.basis_after().cloned(),
            )?;
        }
        let mut version_anchors =
            BTreeMap::<RevisionPath, (Option<SemanticVersion>, &SourceBasis)>::new();
        for (target, decision) in self.effects.values().filter_map(|record| {
            record
                .submission()
                .and_then(EffectSubmission::result)
                .and_then(|result| match result {
                    EffectResult::Finalization(evidence) => {
                        Some((record.assignment().checkout().target(), evidence.version()))
                    }
                    EffectResult::Verification(_)
                    | EffectResult::Publication(_)
                    | EffectResult::Cleanup(_)
                    | EffectResult::Generation(_) => None,
                })
        }) {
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
        let findings = self.findings();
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
                        || evidence.frozen() != source.assignment().evidence()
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
        for (action, target, evidence) in self
            .role_attempts
            .values()
            .map(|record| {
                (
                    record.assignment().action(),
                    record.assignment().target(),
                    record.assignment().evidence().rework_findings(),
                )
            })
            .chain(self.effects.values().map(|record| {
                (
                    record.assignment().action(),
                    ActionTarget::Revision(record.assignment().checkout().target()),
                    record.assignment().evidence().rework_findings(),
                )
            }))
        {
            for reference in evidence {
                let resolution = self
                    .resolutions
                    .get(reference)
                    .ok_or_else(|| corrupt("assignment consumes a missing rework resolution"))?;
                let finding = findings
                    .get(reference)
                    .ok_or_else(|| corrupt("assignment consumes missing finding evidence"))?;
                let exact_activation = match target {
                    ActionTarget::Candidate(candidate) => self
                        .role_attempts
                        .get(&reference.review())
                        .is_some_and(|origin| {
                            known_action_spec(action).is_some_and(|spec| {
                                spec.assignment_basis() == AssignmentBasisMode::CandidatePackage
                            }) && origin.assignment().target() == ActionTarget::Candidate(candidate)
                                && matches!(origin.submission(), Some(RoleSubmission::Review(
                                    decision
                                )) if decision.verdict() == ReviewVerdict::ChangesRequested)
                        }),
                    ActionTarget::Revision(revision) => {
                        known_action_spec(action).is_some_and(|spec| {
                            spec.assignment_basis() == AssignmentBasisMode::Lifecycle
                                && spec.target().matches(revision.path().kind())
                                && revision == finding.subject()
                        })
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
        for resolution in self.resolutions.values() {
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
                let role_chain = self
                    .role_attempts
                    .values()
                    .filter(|record| {
                        record
                            .assignment()
                            .evidence()
                            .rework_findings()
                            .contains(&resolution.finding())
                    })
                    .map(|record| {
                        (
                            record.assignment().target(),
                            role_submission_semantically_accepted(record.submission()),
                        )
                    })
                    .collect::<Vec<_>>();
                let effect_chain = self
                    .effects
                    .values()
                    .filter(|record| {
                        record
                            .assignment()
                            .evidence()
                            .rework_findings()
                            .contains(&resolution.finding())
                    })
                    .map(|record| {
                        (
                            ActionTarget::Revision(record.assignment().checkout().target()),
                            effect_submission_semantically_accepted(record.submission()),
                        )
                    })
                    .collect::<Vec<_>>();
                if !role_chain.is_empty() && !effect_chain.is_empty() {
                    return Err(corrupt(
                        "same-version retry cannot change executor family in one binding",
                    ));
                }
                for chain in [&role_chain, &effect_chain] {
                    let mut accepted = false;
                    for (target, terminal_accepted) in chain {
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
                    validate_exact_assignment_spans(
                        context,
                        record.assignment().target().revision(),
                        record.assignment().action(),
                        Some(package),
                        package.repository_spans(),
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
            validate_exact_assignment_spans(
                context,
                record.assignment().checkout().target(),
                record.assignment().action(),
                Some(record.assignment().evidence()),
                record.assignment().evidence().repository_spans(),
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
        for finding in self.findings().values() {
            require_revision(finding.subject())?;
        }
        for resolution in self.resolutions.values() {
            for target in resolution.targets() {
                require_revision(*target)?;
            }
        }
        self.machine_facts(project, context)?.machine()?;
        Ok(())
    }

    fn validate_reviewed_spans(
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

    fn implementation_attempt_closure(
        &self,
        roots: &[PrerequisiteEvidence],
        limits: &CoreLimits,
    ) -> Result<Vec<ImplementationSpanEvidence>> {
        let mut pending = roots.iter().copied().collect::<BTreeSet<_>>();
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
            if !visited.insert(owner) {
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
                if !role_submission_semantically_accepted(record.submission()) {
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
                        && pending.insert(*prerequisite)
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
                if !effect_submission_semantically_accepted(record.submission()) {
                    return Err(corrupt(
                        "implementation closure crosses a nonaccepted external effect",
                    ));
                }
                for prerequisite in record.assignment().evidence().prerequisites() {
                    if !visited.contains(prerequisite)
                        && pending.insert(*prerequisite)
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

    fn findings(&self) -> BTreeMap<FindingReference, Finding> {
        let mut findings = BTreeMap::new();
        for record in self.role_attempts.values() {
            let Some(submission) = record.submission() else {
                continue;
            };
            match submission {
                RoleSubmission::Review(decision) => {
                    for finding in decision.findings() {
                        let reference = FindingReference::new(decision.attempt(), finding.number())
                            .expect("review decisions always use reviewer attempts");
                        findings.insert(reference, finding.clone());
                    }
                }
                RoleSubmission::ArchitecturalReview(decision) => {
                    for finding in decision.findings() {
                        let reference = FindingReference::new(decision.attempt(), finding.number())
                            .expect("review decisions always use reviewer attempts");
                        findings.insert(reference, finding.finding().clone());
                    }
                }
                RoleSubmission::Implementation(_)
                | RoleSubmission::Adjudication(_)
                | RoleSubmission::Returned(_) => {}
            }
        }
        findings
    }
}

fn collect_authority_source_bases<'a>(
    authority: &'a LifecycleBasisAuthority,
    bases: &mut Vec<&'a SourceBasis>,
) {
    bases.push(authority.implementation_source());
    if let Some(source) = authority.finalization_source() {
        bases.push(source);
    }
}

fn collect_evidence_basis_source_bases<'a>(
    basis: &'a EvidenceBasis,
    bases: &mut Vec<&'a SourceBasis>,
) {
    bases.push(basis.implementation_source());
    if let Some(source) = basis.finalization_source() {
        bases.push(source);
    }
}

fn collect_assignment_source_bases<'a>(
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

fn collect_role_submission_source_bases<'a>(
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

fn collect_effect_result_source_bases<'a>(
    result: &'a EffectResult,
    bases: &mut Vec<&'a SourceBasis>,
) {
    collect_evidence_basis_source_bases(result.basis(), bases);
    if let EffectResult::Finalization(finalization) = result {
        bases.push(finalization.version().source_basis());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CyclePath, DocumentSection, DraftEntity, DraftPlan, FindingKind, FindingNumber,
        FindingSeverity, FindingText, Heading, InitiativePath, MarkdownBody, PathCode,
        PlanningDocument, ProjectPlanning, RepositoryName, RepositoryRevision, SequencePath,
        SourceRevision, TaskPath, WorkspaceName,
    };
    use pisct_git::RepoPath;

    fn source_basis(label: &str) -> SourceBasis {
        let suffix = label
            .bytes()
            .rev()
            .find(|byte| byte.is_ascii_alphabetic())
            .expect("source label suffix")
            .to_ascii_lowercase();
        let revision = u64::from(suffix - b'a' + 1);
        SourceBasis::new(vec![SourceRevision::new(
            GitScope::new(
                RepositoryName::new("core").expect("repository"),
                GitSelector::Subtree(RepoPath::parse("src").expect("scope")),
            ),
            RepositoryRevision::new(revision).expect("repository revision"),
        )])
        .expect("source basis")
    }

    fn paths() -> (ProjectPath, RevisionPath, RevisionPath) {
        let project = ProjectPath::new(PathCode::new(1).expect("project"));
        let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
        let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
        let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
        let first = TaskPath::new(cycle, PathCode::new(1).expect("task"));
        let second = TaskPath::new(cycle, PathCode::new(2).expect("task"));
        (
            project,
            RevisionPath::new(first.into(), PathVersion::INITIAL),
            RevisionPath::new(second.into(), PathVersion::INITIAL),
        )
    }

    fn authority(source: &str) -> LifecycleBasisAuthority {
        LifecycleBasisAuthority::new(
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis(source),
            None,
        )
    }

    fn authority_for_evidence(
        basis: &EvidenceBasis,
        establish_finalization: bool,
    ) -> LifecycleBasisAuthority {
        LifecycleBasisAuthority::new(
            basis.check_policy().clone(),
            basis.toolchain().clone(),
            basis.configuration().clone(),
            basis.implementation_source().clone(),
            basis
                .finalization_source()
                .cloned()
                .or_else(|| establish_finalization.then(|| basis.implementation_source().clone())),
        )
    }

    fn basis(revision: RevisionPath, source: &str) -> EvidenceBasis {
        EvidenceBasis::new(
            vec![revision],
            ProjectRevision::INITIAL,
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source_basis(source),
            None,
        )
        .expect("basis")
    }

    fn scope_free_basis(revision: RevisionPath) -> EvidenceBasis {
        EvidenceBasis::new(
            vec![revision],
            ProjectRevision::INITIAL,
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            SourceBasis::empty(),
            None,
        )
        .expect("scope-free basis")
    }

    fn assignment(
        action: ActionKind,
        attempt: RoleAttemptPath,
        rework: &[FindingReference],
    ) -> RoleAssignment {
        let evidence = if action == ActionKind::TaskImplementation {
            scope_free_basis(attempt.revision())
        } else {
            basis(attempt.revision(), "source-a")
        };
        let package = EvidencePackage::with_metadata(
            evidence,
            Vec::new(),
            Vec::new(),
            rework.to_vec(),
            Vec::new(),
            Vec::new(),
        )
        .expect("package");
        RoleAssignment::for_action(
            attempt,
            action,
            ActionTarget::Revision(attempt.revision()),
            AssignmentEvidence::Lifecycle(package),
        )
        .expect("assignment")
    }

    fn accepted_context(project: ProjectPath) -> LifecycleContext {
        let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
        let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
        let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
        let task = TaskPath::new(cycle, PathCode::new(1).expect("task"));
        let selected = [
            PlanningPath::Project(project),
            initiative.into(),
            sequence.into(),
            cycle.into(),
            task.into(),
        ]
        .into_iter()
        .map(|path| RevisionPath::new(path, PathVersion::INITIAL))
        .collect::<Vec<_>>();
        let impacts = selected
            .iter()
            .map(|revision| (revision.path(), ProjectRevision::INITIAL))
            .collect::<Vec<_>>();
        let planning_review = RoleAttemptPath::new(
            RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
            RoleKind::Reviewer,
            AttemptNumber::INITIAL,
        );
        LifecycleContext::new(
            LifecyclePlanningContext::new(
                project,
                selected,
                impacts,
                Vec::new(),
                Vec::new(),
                vec![(ProjectRevision::INITIAL, planning_review)],
                None,
            ),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("accepted context")
    }

    fn candidate_context() -> (
        crate::ProjectKey,
        LifecycleContext,
        CandidateReference,
        RevisionPath,
    ) {
        let (project, _, _) = paths();
        let document = PlanningDocument::new(
            Heading::new("Project").expect("title"),
            vec![DocumentSection::new(
                Heading::new("Purpose").expect("heading"),
                MarkdownBody::new("Candidate planning").expect("body"),
                Vec::new(),
            )],
            &CoreLimits::default(),
        )
        .expect("document");
        let draft = DraftPlan::new(
            project,
            vec![DraftEntity::new(PlanningPath::Project(project), document)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("draft");
        let mut planning =
            ProjectPlanning::new(project, draft, CoreLimits::default()).expect("planning");
        let candidate = planning
            .publish(crate::DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        let frozen = planning.candidate().expect("candidate");
        let subject = frozen
            .selection()
            .find_map(|(path, revision)| {
                (path == PlanningPath::Project(project)).then_some(revision)
            })
            .expect("project revision");
        let candidate_context = CandidateLifecycleContext::new(
            candidate,
            frozen
                .selection()
                .map(|(_, revision)| revision)
                .collect::<Vec<_>>(),
            frozen.review_package().clone(),
            &CoreLimits::default(),
        )
        .expect("candidate context");
        let context = LifecycleContext::new(
            LifecyclePlanningContext::new(
                project,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Some(candidate_context),
            ),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("lifecycle context");
        (
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project),
            context,
            candidate,
            subject,
        )
    }

    fn retry_history() -> (
        LifecycleState,
        FindingReference,
        RoleAttemptPath,
        RoleAttemptPath,
    ) {
        let (project, task, _) = paths();
        let authority = authority("source-a");
        let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
        let finding = Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Correctness,
            FindingSeverity::Blocking,
            task,
            FindingText::new("Retry the exact task").expect("finding text"),
        );
        let decision = ReviewDecision::new(
            review,
            ReviewVerdict::ChangesRequested,
            vec![finding],
            &CoreLimits::default(),
        )
        .expect("decision");
        let reference = FindingReference::new(review, FindingNumber::INITIAL).expect("reference");
        let blocked = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
        let completed = RoleAttemptPath::new(
            task,
            RoleKind::Worker,
            AttemptNumber::new(2).expect("attempt"),
        );
        let blocked_record = RoleAttemptRecord::new(
            assignment(ActionKind::TaskImplementation, blocked, &[reference]),
            Some(RoleSubmission::Implementation(
                ImplementationOutcome::new(blocked, ImplementationStatus::Blocked, None)
                    .expect("blocked"),
            )),
            Some(BasisObservation::Unknown),
        )
        .expect("blocked record");
        let completed_basis = scope_free_basis(task);
        let completed_record = RoleAttemptRecord::new(
            assignment(ActionKind::TaskImplementation, completed, &[reference]),
            Some(RoleSubmission::Implementation(
                ImplementationOutcome::new(
                    completed,
                    ImplementationStatus::Completed,
                    Some(
                        VerificationEvidence::new(
                            VerificationProfile::Task,
                            completed_basis,
                            EvidenceIdentity::new("task-green").expect("evidence"),
                        )
                        .expect("verification"),
                    ),
                )
                .expect("completed"),
            )),
            Some(BasisObservation::Known(authority.clone())),
        )
        .expect("completed record");
        let review_record = RoleAttemptRecord::new(
            assignment(ActionKind::TaskReview, review, &[]),
            Some(RoleSubmission::Review(decision)),
            Some(BasisObservation::Unknown),
        )
        .expect("review record");
        let resolution = FindingResolution::new(
            reference,
            ResolutionKind::SameVersionRetry,
            vec![task],
            &CoreLimits::default(),
        )
        .expect("resolution");
        let mut state = LifecycleState::new(project);
        state.basis = LifecycleBasisState::Current(authority);
        state.role_attempts.insert(review, review_record);
        state.role_attempts.insert(blocked, blocked_record);
        state.role_attempts.insert(completed, completed_record);
        state.resolutions.insert(reference, resolution);
        (state, reference, blocked, completed)
    }

    #[test]
    fn same_version_retry_carries_until_one_attempt_is_accepted() {
        let (mut state, finding, blocked, completed) = retry_history();
        state
            .validate_history(&CoreLimits::default())
            .expect("contiguous retry chain");

        let (project, _, _) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let context = LifecycleContext::history_only(project, Vec::new(), &CoreLimits::default())
            .expect("context");
        let mut facts = LifecycleMachineFacts::empty();
        facts.role_instances.insert(
            blocked,
            machine_instance_key(
                &key,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(blocked.revision()),
                1,
            ),
        );
        facts.role_instances.insert(
            completed,
            machine_instance_key(
                &key,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(completed.revision()),
                2,
            ),
        );
        let findings = state.findings();
        project_resolutions(&state, &key, &context, &findings, &mut facts)
            .expect("resolution projection");
        assert_eq!(facts.resolution_retry_instance.len(), 2);

        let reused = RoleAttemptPath::new(
            completed.revision(),
            RoleKind::Worker,
            AttemptNumber::new(3).expect("attempt"),
        );
        let reused_record = RoleAttemptRecord::new(
            assignment(ActionKind::TaskImplementation, reused, &[finding]),
            Some(RoleSubmission::returned(reused, ReturnReason::Returned)),
            Some(BasisObservation::Unknown),
        )
        .expect("returned record");
        state.role_attempts.insert(reused, reused_record);
        assert_eq!(
            state
                .validate_history(&CoreLimits::default())
                .expect_err("reuse after acceptance")
                .kind(),
            ErrorKind::CorruptState
        );
    }

    #[test]
    fn historical_retry_carrier_does_not_rebind_to_the_current_route() {
        let (mut state, finding, blocked, completed) = retry_history();
        state.role_attempts.remove(&blocked);
        state.role_attempts.remove(&completed);
        let (_, task, _) = paths();
        assert_eq!(
            declaration_rework_entry(ActionKind::TaskReview, task).expect("current route"),
            ActionKind::TaskImplementation
        );

        // The immutable R02 carrier represents history produced by an older
        // declaration. Reload validates its exact target and frozen evidence;
        // only a future unresolved retry consults today's route.
        let historical = RoleAttemptPath::new(
            task,
            RoleKind::Reviewer,
            AttemptNumber::new(2).expect("attempt"),
        );
        state.role_attempts.insert(
            historical,
            RoleAttemptRecord::new(
                assignment(ActionKind::TaskReview, historical, &[finding]),
                Some(RoleSubmission::Review(
                    ReviewDecision::new(
                        historical,
                        ReviewVerdict::Accepted,
                        Vec::new(),
                        &CoreLimits::default(),
                    )
                    .expect("review"),
                )),
                Some(BasisObservation::Known(authority("source-a"))),
            )
            .expect("historical carrier"),
        );

        state
            .validate_history(&CoreLimits::default())
            .expect("frozen retry carrier remains readable under the newer route");
    }

    #[test]
    fn terminal_success_rejects_another_targets_planning_scope() {
        let (_, first, second) = paths();
        let attempt = RoleAttemptPath::new(first, RoleKind::Worker, AttemptNumber::INITIAL);
        let assignment = assignment(ActionKind::TaskImplementation, attempt, &[]);
        let wrong = VerificationEvidence::new(
            VerificationProfile::Task,
            basis(second, "source-a"),
            EvidenceIdentity::new("wrong-target").expect("evidence"),
        )
        .expect("verification");
        let submission = RoleSubmission::Implementation(
            ImplementationOutcome::new(attempt, ImplementationStatus::Completed, Some(wrong))
                .expect("outcome"),
        );
        assert_eq!(
            RoleAttemptRecord::new(assignment, Some(submission), None,)
                .expect_err("cross-target verification")
                .kind(),
            ErrorKind::InvalidInput
        );
    }

    #[test]
    fn implementation_attempt_closure_is_transitive_compact_and_targeted() {
        let (project, task, sibling) = paths();
        let worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
        let worker_assignment = assignment(ActionKind::TaskImplementation, worker, &[]);
        let worker_submission = RoleSubmission::Implementation(
            ImplementationOutcome::new(
                worker,
                ImplementationStatus::Completed,
                Some(
                    VerificationEvidence::new(
                        VerificationProfile::Task,
                        scope_free_basis(task),
                        EvidenceIdentity::new("worker-green").expect("identity"),
                    )
                    .expect("verification"),
                ),
            )
            .expect("outcome"),
        );
        let worker_record = RoleAttemptRecord::new(
            worker_assignment,
            Some(worker_submission),
            Some(BasisObservation::Known(authority("source-a"))),
        )
        .expect("worker record");

        let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
        let worker_owner = PrerequisiteEvidence::role(
            ActionKind::TaskImplementation,
            ActionTarget::Revision(task),
            worker,
        )
        .expect("worker owner");
        let review_package = EvidencePackage::with_metadata(
            basis(task, "source-a"),
            vec![worker_owner],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![ImplementationSpanEvidence::new(worker).expect("compact reference")],
        )
        .expect("review package");
        let review_assignment = RoleAssignment::for_action(
            review,
            ActionKind::TaskReview,
            ActionTarget::Revision(task),
            AssignmentEvidence::Lifecycle(review_package.clone()),
        )
        .expect("review assignment");
        let review_record = RoleAttemptRecord::new(
            review_assignment,
            Some(RoleSubmission::Review(
                ReviewDecision::new(
                    review,
                    ReviewVerdict::Accepted,
                    Vec::new(),
                    &CoreLimits::default(),
                )
                .expect("review decision"),
            )),
            Some(BasisObservation::Known(authority("source-a"))),
        )
        .expect("review record");

        let unrelated = RoleAttemptPath::new(sibling, RoleKind::Worker, AttemptNumber::INITIAL);
        let unrelated_record = RoleAttemptRecord::new(
            assignment(ActionKind::TaskImplementation, unrelated, &[]),
            Some(RoleSubmission::Implementation(
                ImplementationOutcome::new(
                    unrelated,
                    ImplementationStatus::Completed,
                    Some(
                        VerificationEvidence::new(
                            VerificationProfile::Task,
                            scope_free_basis(sibling),
                            EvidenceIdentity::new("unrelated-green").expect("identity"),
                        )
                        .expect("verification"),
                    ),
                )
                .expect("outcome"),
            )),
            Some(BasisObservation::Known(authority("source-a"))),
        )
        .expect("unrelated record");

        let mut state = LifecycleState::new(project);
        state.role_attempts.insert(worker, worker_record);
        state.role_attempts.insert(review, review_record);
        state.role_attempts.insert(unrelated, unrelated_record);
        let review_owner = PrerequisiteEvidence::role(
            ActionKind::TaskReview,
            ActionTarget::Revision(task),
            review,
        )
        .expect("review owner");
        let closure = state
            .implementation_attempt_closure(&[review_owner], &CoreLimits::default())
            .expect("transitive closure");
        assert_eq!(
            closure,
            vec![ImplementationSpanEvidence::new(worker).expect("worker reference")]
        );
        state
            .validate_reviewed_spans(&review_package, &CoreLimits::default())
            .expect("compact direct package remains representable");
        assert!(
            !serde_json::to_string(&review_package)
                .expect("public package")
                .contains("repository_spans")
        );
    }

    #[test]
    fn public_lifecycle_wires_reject_operational_repository_fields() {
        let (_, task, _) = paths();
        let package =
            EvidencePackage::new(scope_free_basis(task), Vec::new()).expect("public package");
        let mut package_wire = serde_json::to_value(package).expect("package wire");
        package_wire
            .as_object_mut()
            .expect("package object")
            .insert("repository_spans".to_owned(), serde_json::json!([]));
        assert!(serde_json::from_value::<EvidencePackage>(package_wire).is_err());

        let attempt = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
        let outcome = ImplementationOutcome::new(attempt, ImplementationStatus::Blocked, None)
            .expect("public outcome");
        let mut outcome_wire = serde_json::to_value(outcome).expect("outcome wire");
        outcome_wire
            .as_object_mut()
            .expect("outcome object")
            .insert("repository_spans".to_owned(), serde_json::json!([]));
        assert!(serde_json::from_value::<ImplementationOutcome>(outcome_wire).is_err());
    }

    #[test]
    fn lifecycle_wires_reject_retired_review_spellings() {
        let retired_term = ["sp", "rawl"].concat();
        let retired_contract = serde_json::to_string(&retired_term).expect("retired contract");
        assert!(serde_json::from_str::<ReturnContract>(&retired_contract).is_err());
        let retired_outcome = format!(r#"{{"{retired_term}":"clean"}}"#);
        assert!(serde_json::from_str::<SourceReviewOutcome>(&retired_outcome).is_err());
        let retired_submission = format!(r#"{{"{retired_term}":{{}}}}"#);
        assert!(serde_json::from_str::<RoleSubmission>(&retired_submission).is_err());
    }

    #[test]
    fn architectural_change_direction_does_not_change_lifecycle_acceptance() {
        let attempt: RoleAttemptPath = "P01/I01/V01/R01".parse().expect("reviewer attempt");
        for change_kind in [
            ArchitecturalChangeKind::Consolidation,
            ArchitecturalChangeKind::Decomposition,
        ] {
            let decision = ArchitecturalReviewDecision::new(
                attempt,
                ArchitecturalReviewVerdict::Report,
                vec![ArchitecturalFinding::new(
                    change_kind,
                    Finding::new(
                        FindingNumber::INITIAL,
                        FindingKind::Architecture,
                        FindingSeverity::Advisory,
                        attempt.revision(),
                        FindingText::new("The review found an advisory architecture change.")
                            .expect("finding text"),
                    ),
                )],
                &CoreLimits::default(),
            )
            .expect("architectural-review decision");
            assert!(role_submission_semantically_accepted(Some(
                &RoleSubmission::ArchitecturalReview(decision)
            )));
        }
    }

    #[test]
    fn lifecycle_state_rejects_initial_finalization_authority() {
        let (project, _, _) = paths();
        let source = source_basis("source-a");
        let initial = LifecycleBasisAuthority::new(
            CheckPolicyBasis::new("checks-v1").expect("check policy"),
            ToolchainBasis::new("toolchain-v1").expect("toolchain"),
            ConfigurationBasis::new("configuration-v1").expect("configuration"),
            source.clone(),
            Some(source),
        );
        assert_eq!(
            LifecycleState::new(project)
                .establish_basis(initial)
                .expect_err("initial finalization authority is impossible")
                .kind(),
            ErrorKind::InvalidInput
        );
    }

    #[test]
    fn missing_finalization_plane_keeps_assignment_authority_before_external_drift() {
        let authority = authority("source-a");
        let drifted = source_basis("source-b");
        let (selected, selected_finalization) = effective_source_planes(&authority, &drifted);
        let (assigned, assignment_finalization) = assignment_source_planes(&authority, &drifted);

        assert_eq!(selected, &drifted);
        assert!(selected_finalization.is_none());
        assert_eq!(assigned, authority.implementation_source());
        assert!(assignment_finalization.is_none());
    }

    #[test]
    fn scoped_source_currentness_stales_only_intersecting_action_basis() {
        use crate::program::coordination as c;

        let (project, task, _) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let repository = RepositoryName::new("core").expect("repository");
        let tracked = GitScope::new(
            repository.clone(),
            GitSelector::Exact(RepoPath::parse("src/tracked.rs").expect("path")),
        );
        let disjoint = GitScope::new(
            repository,
            GitSelector::Exact(RepoPath::parse("src/disjoint.rs").expect("path")),
        );
        let evidence = |scopes: Vec<GitScope>| {
            EvidenceBasis::new(
                vec![task],
                ProjectRevision::INITIAL,
                CheckPolicyBasis::new("checks-v1").expect("check policy"),
                ToolchainBasis::new("toolchain-v1").expect("toolchain"),
                ConfigurationBasis::new("configuration-v1").expect("configuration"),
                SourceBasis::new(
                    scopes
                        .into_iter()
                        .map(|scope| SourceRevision::new(scope, RepositoryRevision::INITIAL))
                        .collect(),
                )
                .expect("source basis"),
                None,
            )
            .expect("evidence basis")
        };
        let stale = c::InstanceKey("stale".to_owned());
        let preserved = c::InstanceKey("preserved".to_owned());
        let mut facts = LifecycleMachineFacts::empty();
        insert_action_basis(
            &mut facts,
            &key,
            &stale,
            ActionTarget::Revision(task),
            &evidence(vec![tracked.clone(), disjoint.clone()]),
            true,
        );
        insert_action_basis(
            &mut facts,
            &key,
            &preserved,
            ActionTarget::Revision(task),
            &evidence(vec![disjoint.clone()]),
            true,
        );
        let tracked_key = machine_source_scope_key(&key, "implementation", &tracked);
        for row in facts.action_basis.clone() {
            facts.selected_revision.insert(c::selected_revision::Row {
                revision: if row.path == tracked_key {
                    2
                } else {
                    row.revision
                },
                path: row.path,
            });
        }
        let machine = facts.machine().expect("machine");
        let stale_rows = machine
            .query::<c::action_stale::Relation>(&c::action_stale::Pattern::default())
            .expect("stale query");
        assert!(stale_rows.iter().any(|row| row.instance == stale));
        assert!(!stale_rows.iter().any(|row| row.instance == preserved));
    }

    #[test]
    fn authorized_consumers_preserve_history_but_external_drift_reopens_it() {
        use crate::program::coordination as c;

        let accepted = authority("source-a");
        let current = source_basis("source-a");
        let drifted = source_basis("source-b");
        let consumed = c::InstanceKey("consumed".to_owned());
        let frontier = c::InstanceKey("frontier".to_owned());
        let consumed_instances = BTreeSet::from([consumed.clone()]);
        let (_, task, _) = paths();
        let pair = (ActionKind::TaskReview, ActionTarget::Revision(task));
        let replacement = c::InstanceKey("replacement".to_owned());
        let current_instances = BTreeMap::from([(pair, replacement.clone())]);

        assert!(lifecycle_source_matches_current(&accepted, &current));
        assert!(!source_currentness_required(
            true,
            &consumed_instances,
            &consumed,
        ));
        assert!(source_currentness_required(
            true,
            &consumed_instances,
            &frontier,
        ));
        assert!(source_currentness_required(
            false,
            &consumed_instances,
            &consumed,
        ));
        assert!(!lifecycle_source_matches_current(&accepted, &drifted));
        assert!(!action_instance_is_current(
            &current_instances,
            &pair,
            &consumed,
        ));
        assert!(action_instance_is_current(
            &current_instances,
            &pair,
            &replacement,
        ));
        assert!(
            source_currentness_required(true, &BTreeSet::new(), &consumed),
            "a replaced accepted consumer cannot suppress its old prerequisite's source check",
        );
        assert!(evidence_source_matches_current(
            &accepted,
            &current,
            &basis(task, "source-a"),
        ));
        assert!(!evidence_source_matches_current(
            &accepted,
            &drifted,
            &basis(task, "source-a"),
        ));
    }

    #[test]
    fn frozen_revision_scope_allows_only_the_administrative_project_version_to_advance() {
        let (project, task, unrelated) = paths();
        let context = accepted_context(project);
        let attempt = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
        let mut required = selected_ancestor_revisions(&context, task);
        required.sort_by_key(|revision| revision.path());

        let frozen = |mut revisions: Vec<RevisionPath>| {
            revisions.sort_by_key(|revision| revision.path());
            let evidence = EvidenceBasis::new(
                revisions,
                context
                    .impact_generation(task.path())
                    .expect("impact generation"),
                CheckPolicyBasis::new("checks-v1").expect("check policy"),
                ToolchainBasis::new("toolchain-v1").expect("toolchain"),
                ConfigurationBasis::new("configuration-v1").expect("configuration"),
                SourceBasis::empty(),
                None,
            )
            .expect("evidence basis");
            RoleAssignment::for_action(
                attempt,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
                AssignmentEvidence::Lifecycle(
                    EvidencePackage::new(evidence, Vec::new()).expect("package"),
                ),
            )
            .expect("locally valid frozen assignment")
        };

        let exact = frozen(required.clone());
        assert!(assignment_scope_matches_context(
            exact.evidence(),
            exact.target(),
            &required,
            &context,
        ));

        let mut administratively_advanced = required.clone();
        let project_revision = administratively_advanced
            .iter_mut()
            .find(|revision| revision.path() == PlanningPath::Project(project))
            .expect("project revision");
        *project_revision = RevisionPath::new(
            PlanningPath::Project(project),
            PathVersion::new(2).expect("version"),
        );
        assert!(assignment_scope_matches_context(
            exact.evidence(),
            exact.target(),
            &administratively_advanced,
            &context,
        ));

        let future = frozen(administratively_advanced);
        assert!(!assignment_scope_matches_context(
            future.evidence(),
            future.target(),
            &required,
            &context,
        ));

        let mut swapped_historical_ancestor = required.clone();
        let ancestor = swapped_historical_ancestor
            .iter_mut()
            .find(|revision| {
                revision.path() != PlanningPath::Project(project) && **revision != task
            })
            .expect("non-project ancestor revision");
        *ancestor = RevisionPath::new(
            ancestor.path(),
            PathVersion::new(2).expect("historical version"),
        );
        assert!(!assignment_scope_matches_context(
            exact.evidence(),
            exact.target(),
            &swapped_historical_ancestor,
            &context,
        ));
        let tampered = frozen(swapped_historical_ancestor);
        assert!(!assignment_scope_matches_context(
            tampered.evidence(),
            tampered.target(),
            &required,
            &context,
        ));

        let mut omitted = required.clone();
        omitted.remove(0);
        let omitted = frozen(omitted);
        assert!(!assignment_scope_matches_context(
            omitted.evidence(),
            omitted.target(),
            &required,
            &context,
        ));

        let mut expanded = required.clone();
        expanded.push(unrelated);
        let expanded = frozen(expanded);
        assert!(!assignment_scope_matches_context(
            expanded.evidence(),
            expanded.target(),
            &required,
            &context,
        ));
    }

    #[test]
    fn lifecycle_context_rejects_cyclic_dependencies_and_future_or_cyclic_lineage() {
        let (project, first, second) = paths();
        let mut selected = vec![
            RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
            RevisionPath::new(
                first
                    .path()
                    .parent()
                    .expect("task cycle")
                    .parent()
                    .expect("sequence"),
                PathVersion::INITIAL,
            ),
            RevisionPath::new(
                first.path().parent().expect("task cycle"),
                PathVersion::INITIAL,
            ),
            first,
            second,
        ];
        let initiative = first
            .path()
            .parent()
            .expect("cycle")
            .parent()
            .expect("sequence")
            .parent()
            .expect("initiative");
        selected.push(RevisionPath::new(initiative, PathVersion::INITIAL));
        selected.sort_by_key(|revision| revision.path());
        let impacts = selected
            .iter()
            .map(|revision| (revision.path(), ProjectRevision::INITIAL))
            .collect::<Vec<_>>();
        let review = RoleAttemptPath::new(
            RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
            RoleKind::Reviewer,
            AttemptNumber::INITIAL,
        );
        let context = |mut dependencies: Vec<crate::Dependency>,
                       mut lineage: Vec<crate::Lineage>| {
            dependencies.sort();
            lineage.sort();
            LifecycleContext::new(
                LifecyclePlanningContext::new(
                    project,
                    selected.clone(),
                    impacts.clone(),
                    dependencies,
                    lineage,
                    vec![(ProjectRevision::INITIAL, review)],
                    None,
                ),
                Vec::new(),
                &CoreLimits::default(),
            )
        };

        let cyclic_dependencies = vec![
            crate::Dependency::new(first, second).expect("forward dependency"),
            crate::Dependency::new(second, first).expect("reverse dependency"),
        ];
        assert!(context(cyclic_dependencies, Vec::new()).is_err());

        let cyclic_lineage = vec![
            crate::Lineage::new(
                crate::LineageKind::Remediates,
                first,
                second,
                ProjectRevision::INITIAL,
            )
            .expect("forward lineage"),
            crate::Lineage::new(
                crate::LineageKind::Remediates,
                second,
                first,
                ProjectRevision::INITIAL,
            )
            .expect("reverse lineage"),
        ];
        assert!(context(Vec::new(), cyclic_lineage).is_err());

        let future_lineage = vec![
            crate::Lineage::new(
                crate::LineageKind::Remediates,
                first,
                second,
                ProjectRevision::new(2).expect("future generation"),
            )
            .expect("future lineage"),
        ];
        assert!(context(Vec::new(), future_lineage).is_err());
    }

    #[test]
    fn lifecycle_reload_rejects_missing_planning_documents() {
        let (state, _, _, _) = retry_history();
        let (project, _, _) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let context = LifecycleContext::history_only(project, Vec::new(), &CoreLimits::default())
            .expect("context");
        assert_eq!(
            state
                .validate_against_context(
                    &key,
                    &context,
                    &BTreeMap::new(),
                    &BTreeSet::new(),
                    &CoreLimits::default(),
                )
                .expect_err("missing immutable documents")
                .kind(),
            ErrorKind::CorruptState
        );
    }

    #[test]
    fn return_only_recovery_records_unknown_without_erasing_current_authority() {
        let (project, _, _) = paths();
        let mut state = LifecycleState::new(project);
        state.basis = LifecycleBasisState::Current(authority("source-b"));
        state
            .validate_recovery_observation(Some(&BasisObservation::Known(authority("source-b"))))
            .expect("exact current basis");
        state
            .validate_recovery_observation(Some(&BasisObservation::Unknown))
            .expect("unaccepted return can release ownership after source drift");
        state.apply_terminal_observation(Some(BasisObservation::Unknown));
        assert_eq!(
            state.basis_state(),
            &LifecycleBasisState::Current(authority("source-b"))
        );
        assert_eq!(
            state
                .validate_recovery_observation(Some(&BasisObservation::Known(authority(
                    "source-a",
                ))))
                .expect_err("stale basis")
                .kind(),
            ErrorKind::Stale
        );
        state.basis = LifecycleBasisState::Unknown;
        state
            .validate_recovery_observation(Some(&BasisObservation::Unknown))
            .expect("unknown remains unknown");
    }

    #[test]
    fn semantically_unaccepted_returns_release_role_and_effect_ownership_as_unknown() {
        let (_, task, _) = paths();
        let worker = RoleAttemptPath::new(task, RoleKind::Worker, AttemptNumber::INITIAL);
        let role = RoleAttemptRecord::new(
            assignment(ActionKind::TaskImplementation, worker, &[]),
            Some(RoleSubmission::Implementation(
                ImplementationOutcome::new(worker, ImplementationStatus::Blocked, None)
                    .expect("blocked outcome"),
            )),
            Some(BasisObservation::Unknown),
        )
        .expect("blocked role may return after repository drift");
        assert!(!role.is_live());
        assert_eq!(role.basis_after(), Some(&BasisObservation::Unknown));

        let cycle = RevisionPath::new(
            task.path().parent().expect("task has cycle"),
            PathVersion::INITIAL,
        );
        let checkout = EffectCheckout::new(
            cycle,
            ActionKind::CycleVerification,
            crate::EffectAttemptNumber::INITIAL,
        )
        .expect("effect checkout");
        let effect = EffectRecord::new(
            EffectAssignment::new(
                checkout,
                EvidencePackage::new(scope_free_basis(cycle), Vec::new()).expect("effect evidence"),
            )
            .expect("effect assignment"),
            Some(
                EffectSubmission::new(
                    EffectOutcome::new(checkout, EffectStatus::Interrupted),
                    None,
                )
                .expect("interrupted effect"),
            ),
            Some(BasisObservation::Unknown),
        )
        .expect("interrupted effect may return after repository drift");
        assert!(!effect.is_live());
        assert_eq!(effect.basis_after(), Some(&BasisObservation::Unknown));
    }

    #[test]
    fn candidate_retry_carries_prior_findings_until_an_accepted_review() {
        let (key, context, candidate, subject) = candidate_context();
        let mut state = LifecycleState::new(key.project());
        let target = ActionTarget::Candidate(candidate);

        let first = state
            .checkout_role(
                &key,
                &context,
                candidate_package_action(),
                target,
                AttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("first review");
        let first_finding = Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Planning,
            FindingSeverity::Blocking,
            subject,
            FindingText::new("First correction").expect("finding"),
        );
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Review(
                    ReviewDecision::new(
                        first.attempt(),
                        ReviewVerdict::ChangesRequested,
                        vec![first_finding],
                        &CoreLimits::default(),
                    )
                    .expect("decision"),
                ),
                None,
                &CoreLimits::default(),
            )
            .expect("first return");
        let first_reference =
            FindingReference::new(first.attempt(), FindingNumber::INITIAL).expect("reference");
        state
            .resolve_finding(
                &key,
                &context,
                FindingResolution::new(
                    first_reference,
                    ResolutionKind::SameVersionRetry,
                    vec![subject],
                    &CoreLimits::default(),
                )
                .expect("resolution"),
                &CoreLimits::default(),
            )
            .expect("resolve");

        let second = state
            .checkout_role(
                &key,
                &context,
                candidate_package_action(),
                target,
                AttemptNumber::new(2).expect("attempt"),
                &CoreLimits::default(),
            )
            .expect("second review");
        assert_eq!(second.evidence().rework_findings(), &[first_reference]);
        let second_finding = Finding::new(
            FindingNumber::INITIAL,
            FindingKind::Planning,
            FindingSeverity::Blocking,
            subject,
            FindingText::new("Second correction").expect("finding"),
        );
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Review(
                    ReviewDecision::new(
                        second.attempt(),
                        ReviewVerdict::ChangesRequested,
                        vec![second_finding],
                        &CoreLimits::default(),
                    )
                    .expect("decision"),
                ),
                None,
                &CoreLimits::default(),
            )
            .expect("second return");
        let second_reference =
            FindingReference::new(second.attempt(), FindingNumber::INITIAL).expect("reference");
        state
            .resolve_finding(
                &key,
                &context,
                FindingResolution::new(
                    second_reference,
                    ResolutionKind::SameVersionRetry,
                    vec![subject],
                    &CoreLimits::default(),
                )
                .expect("resolution"),
                &CoreLimits::default(),
            )
            .expect("resolve");

        let third = state
            .checkout_role(
                &key,
                &context,
                candidate_package_action(),
                target,
                AttemptNumber::new(3).expect("attempt"),
                &CoreLimits::default(),
            )
            .expect("third review");
        assert_eq!(
            third.evidence().rework_findings(),
            &[first_reference, second_reference]
        );
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Review(
                    ReviewDecision::new(
                        third.attempt(),
                        ReviewVerdict::Accepted,
                        Vec::new(),
                        &CoreLimits::default(),
                    )
                    .expect("decision"),
                ),
                None,
                &CoreLimits::default(),
            )
            .expect("accepted return");

        let machine = state
            .machine_facts(&key, &context)
            .expect("facts")
            .machine()
            .expect("machine");
        let resolved = machine
            .query::<crate::program::coordination::finding_resolved::Relation>(
                &crate::program::coordination::finding_resolved::Pattern::default(),
            )
            .expect("query");
        assert!(
            resolved
                .iter()
                .any(|row| { row.finding == machine_finding_key(&key, first_reference) })
        );
        assert!(
            resolved
                .iter()
                .any(|row| { row.finding == machine_finding_key(&key, second_reference) })
        );
    }

    #[test]
    fn candidate_review_finding_can_be_adjudicated_before_lifecycle_basis() {
        let (key, context, candidate, subject) = candidate_context();
        let mut state = LifecycleState::new(key.project());
        let review = state
            .checkout_role(
                &key,
                &context,
                candidate_package_action(),
                ActionTarget::Candidate(candidate),
                AttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("planning review");
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Review(
                    ReviewDecision::new(
                        review.attempt(),
                        ReviewVerdict::ChangesRequested,
                        vec![Finding::new(
                            FindingNumber::INITIAL,
                            FindingKind::Planning,
                            FindingSeverity::Blocking,
                            subject,
                            FindingText::new("Disputed planning finding").expect("finding"),
                        )],
                        &CoreLimits::default(),
                    )
                    .expect("decision"),
                ),
                None,
                &CoreLimits::default(),
            )
            .expect("review return");
        let finding = FindingReference::new(review.attempt(), FindingNumber::INITIAL)
            .expect("finding reference");
        assert!(
            state
                .authority(
                    &key,
                    &context,
                    ActionKind::Adjudication,
                    ActionTarget::Finding(finding),
                )
                .expect("adjudication authority")
                .is_ready()
        );
        let adjudication = state
            .checkout_role(
                &key,
                &context,
                ActionKind::Adjudication,
                ActionTarget::Finding(finding),
                AttemptNumber::new(2).expect("attempt"),
                &CoreLimits::default(),
            )
            .expect("adjudication checkout");
        let AssignmentEvidence::SourceReview(evidence) = adjudication.evidence() else {
            panic!("adjudication did not freeze its source review");
        };
        assert_eq!(evidence.source().role_attempt(), Some(review.attempt()));
        assert!(matches!(
            evidence.frozen(),
            AssignmentEvidence::Candidate(candidate_evidence)
                if candidate_evidence.candidate() == candidate
        ));
        assert!(state.has_live_candidate_owner(candidate));
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Adjudication(
                    AdjudicationDecision::new(
                        adjudication.attempt(),
                        finding,
                        AdjudicationVerdict::Dismiss,
                    )
                    .expect("decision"),
                ),
                None,
                &CoreLimits::default(),
            )
            .expect("adjudication return");
        assert!(!state.has_live_candidate_owner(candidate));
    }

    #[test]
    fn empty_sequence_blocks_its_initiative_despite_a_populated_sibling() {
        let project = ProjectPath::new(PathCode::new(1).expect("project"));
        let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
        let empty_sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
        let populated_sequence = SequencePath::new(initiative, PathCode::new(2).expect("sequence"));
        let cycle = CyclePath::new(populated_sequence, PathCode::new(1).expect("cycle"));
        let task = TaskPath::new(cycle, PathCode::new(1).expect("task"));
        let selected = [
            PlanningPath::Project(project),
            initiative.into(),
            empty_sequence.into(),
            populated_sequence.into(),
            cycle.into(),
            task.into(),
        ]
        .into_iter()
        .map(|path| RevisionPath::new(path, PathVersion::INITIAL))
        .collect::<Vec<_>>();
        let impacts = selected
            .iter()
            .map(|revision| (revision.path(), ProjectRevision::INITIAL))
            .collect::<Vec<_>>();
        let planning_review = RoleAttemptPath::new(
            RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL),
            RoleKind::Reviewer,
            AttemptNumber::INITIAL,
        );
        let context = LifecycleContext::new(
            LifecyclePlanningContext::new(
                project,
                selected,
                impacts,
                Vec::new(),
                Vec::new(),
                vec![(ProjectRevision::INITIAL, planning_review)],
                None,
            ),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("context");
        let initiative_revision = RevisionPath::new(initiative.into(), PathVersion::INITIAL);

        assert!(!target_is_nonvacuous(&context, initiative_revision));
        assert!(!target_is_nonvacuous(
            &context,
            RevisionPath::new(empty_sequence.into(), PathVersion::INITIAL),
        ));
        assert!(target_is_nonvacuous(
            &context,
            RevisionPath::new(populated_sequence.into(), PathVersion::INITIAL),
        ));

        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let authority = LifecycleState::new(project)
            .authority(
                &key,
                &context,
                ActionKind::InitiativeVerification,
                ActionTarget::Revision(initiative_revision),
            )
            .expect("initiative authority");
        assert!(
            authority
                .blockers()
                .contains(&LifecycleBlocker::SparseDescendants)
        );
        assert!(!authority.is_ready());
    }

    #[test]
    fn adjudication_uses_changes_requested_as_provenance_not_acceptance() {
        let (project, task, _) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let context = accepted_context(project);
        let mut state = LifecycleState::new(project);
        state.basis = LifecycleBasisState::Current(authority("source-a"));
        let review = RoleAttemptPath::new(task, RoleKind::Reviewer, AttemptNumber::INITIAL);
        let decision = ReviewDecision::new(
            review,
            ReviewVerdict::ChangesRequested,
            vec![Finding::new(
                FindingNumber::INITIAL,
                FindingKind::Correctness,
                FindingSeverity::Blocking,
                task,
                FindingText::new("Disputed").expect("finding"),
            )],
            &CoreLimits::default(),
        )
        .expect("decision");
        state.role_attempts.insert(
            review,
            RoleAttemptRecord::new(
                assignment(ActionKind::TaskReview, review, &[]),
                Some(RoleSubmission::Review(decision)),
                Some(BasisObservation::Unknown),
            )
            .expect("record"),
        );
        let finding =
            FindingReference::new(review, FindingNumber::INITIAL).expect("finding reference");
        assert!(
            state
                .authority(
                    &key,
                    &context,
                    ActionKind::Adjudication,
                    ActionTarget::Finding(finding),
                )
                .expect("authority")
                .is_ready()
        );

        let adjudication = state
            .checkout_role(
                &key,
                &context,
                ActionKind::Adjudication,
                ActionTarget::Finding(finding),
                AttemptNumber::new(2).expect("attempt"),
                &CoreLimits::default(),
            )
            .expect("checkout");
        assert_eq!(
            state
                .resolve_finding(
                    &key,
                    &context,
                    FindingResolution::new(
                        finding,
                        ResolutionKind::SameVersionRetry,
                        vec![task],
                        &CoreLimits::default(),
                    )
                    .expect("resolution"),
                    &CoreLimits::default(),
                )
                .expect_err("live adjudication owns finding")
                .kind(),
            ErrorKind::Conflict
        );
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Adjudication(
                    AdjudicationDecision::new(
                        adjudication.attempt(),
                        finding,
                        AdjudicationVerdict::Uphold,
                    )
                    .expect("decision"),
                ),
                None,
                &CoreLimits::default(),
            )
            .expect("uphold");
        state
            .resolve_finding(
                &key,
                &context,
                FindingResolution::new(
                    finding,
                    ResolutionKind::SameVersionRetry,
                    vec![task],
                    &CoreLimits::default(),
                )
                .expect("resolution"),
                &CoreLimits::default(),
            )
            .expect("resolution after uphold");
    }

    #[test]
    fn aggregate_review_context_includes_descendant_revision_evidence() {
        let (project, task, _) = paths();
        let context = accepted_context(project);
        let cycle = context
            .selected()
            .iter()
            .copied()
            .find(|revision| revision.path().kind() == EntityKind::Cycle)
            .expect("cycle");
        let mut current = BTreeMap::new();
        for spec in declaration() {
            for revision in context.selected() {
                let target = ActionTarget::Revision(*revision);
                if target_matches_spec(spec.target(), target) {
                    current.insert(
                        (spec.action(), target),
                        crate::program::coordination::InstanceKey(format!(
                            "{}/{:?}",
                            revision,
                            spec.action()
                        )),
                    );
                }
            }
        }
        let planning_review = context.planning_reviews()[0].1;
        let mut role_instances = BTreeMap::new();
        role_instances.insert(
            planning_review,
            crate::program::coordination::InstanceKey("planning-review".to_owned()),
        );
        let state = LifecycleState::new(project);
        // The missing historical planning-review record makes the complete
        // transition unavailable, but the generic recursion still proves the
        // aggregate descendant scope before that boundary. Seed the exact
        // accepted planning owner used by task implementation.
        let mut state = state;
        let candidate = CandidateReference::new(project, ProjectRevision::INITIAL);
        let candidate_package = candidate_context()
            .1
            .candidate()
            .expect("candidate")
            .package()
            .clone();
        let evidence = CandidateAssignmentEvidence::new(candidate_package, Vec::new())
            .expect("candidate evidence");
        let planning_assignment = RoleAssignment::for_action(
            planning_review,
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            AssignmentEvidence::Candidate(evidence),
        )
        .expect("planning assignment");
        state.role_attempts.insert(
            planning_review,
            RoleAttemptRecord::new(
                planning_assignment,
                Some(RoleSubmission::Review(
                    ReviewDecision::new(
                        planning_review,
                        ReviewVerdict::Accepted,
                        Vec::new(),
                        &CoreLimits::default(),
                    )
                    .expect("review"),
                )),
                None,
            )
            .expect("planning record"),
        );
        let (_, revisions) = current_prerequisites_and_revisions(
            &state,
            &context,
            &current,
            &role_instances,
            ActionKind::CycleReview,
            ActionTarget::Revision(cycle),
        )
        .expect("cycle review context");
        assert!(revisions.contains(&task));
    }

    #[test]
    fn aggregate_descendant_finding_routes_rework_by_subject_kind() {
        let (project, task, _) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let context = accepted_context(project);
        let planning_review = context.planning_reviews()[0].1;
        let candidate = CandidateReference::new(project, ProjectRevision::INITIAL);
        let candidate_package = candidate_context()
            .1
            .candidate()
            .expect("candidate")
            .package()
            .clone();
        let planning_assignment = RoleAssignment::for_action(
            planning_review,
            candidate_package_action(),
            ActionTarget::Candidate(candidate),
            AssignmentEvidence::Candidate(
                CandidateAssignmentEvidence::new(candidate_package, Vec::new())
                    .expect("candidate evidence"),
            ),
        )
        .expect("planning assignment");
        let mut state = LifecycleState::new(project);
        state.role_attempts.insert(
            planning_review,
            RoleAttemptRecord::new(
                planning_assignment,
                Some(RoleSubmission::Review(
                    ReviewDecision::new(
                        planning_review,
                        ReviewVerdict::Accepted,
                        Vec::new(),
                        &CoreLimits::default(),
                    )
                    .expect("planning review"),
                )),
                None,
            )
            .expect("planning record"),
        );
        state.establish_basis(authority("source-a")).expect("basis");

        let implementation = state
            .checkout_role(
                &key,
                &context,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
                AttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("implementation");
        let implementation_basis = implementation.evidence().basis().expect("basis").clone();
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Implementation(
                    ImplementationOutcome::new(
                        implementation.attempt(),
                        ImplementationStatus::Completed,
                        Some(
                            VerificationEvidence::new(
                                VerificationProfile::Task,
                                implementation_basis,
                                EvidenceIdentity::new("task-green").expect("evidence"),
                            )
                            .expect("verification"),
                        ),
                    )
                    .expect("outcome"),
                ),
                Some(BasisObservation::Known(authority("source-a"))),
                &CoreLimits::default(),
            )
            .expect("implementation return");
        accept_review_action(
            &mut state,
            &key,
            &context,
            ActionKind::TaskReview,
            task,
            AttemptNumber::INITIAL,
        );
        let cycle = context
            .selected()
            .iter()
            .copied()
            .find(|revision| revision.path().kind() == EntityKind::Cycle)
            .expect("cycle");
        verification_effect(
            &mut state,
            &key,
            &context,
            ActionKind::CycleVerification,
            cycle,
            VerificationProfile::Cycle,
            "cycle-green",
        );
        let review = state
            .checkout_role(
                &key,
                &context,
                ActionKind::CycleReview,
                ActionTarget::Revision(cycle),
                AttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("cycle review");
        assert!(
            review
                .evidence()
                .basis()
                .expect("review basis")
                .revisions()
                .contains(&task)
        );
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Review(
                    ReviewDecision::new(
                        review.attempt(),
                        ReviewVerdict::ChangesRequested,
                        vec![Finding::new(
                            FindingNumber::INITIAL,
                            FindingKind::Correctness,
                            FindingSeverity::Blocking,
                            task,
                            FindingText::new("Task evidence needs rework").expect("finding"),
                        )],
                        &CoreLimits::default(),
                    )
                    .expect("decision"),
                ),
                Some(BasisObservation::Unknown),
                &CoreLimits::default(),
            )
            .expect("review return");
        let finding = FindingReference::new(review.attempt(), FindingNumber::INITIAL)
            .expect("finding reference");
        state
            .resolve_finding(
                &key,
                &context,
                FindingResolution::new(
                    finding,
                    ResolutionKind::SameVersionRetry,
                    vec![task],
                    &CoreLimits::default(),
                )
                .expect("resolution"),
                &CoreLimits::default(),
            )
            .expect("resolution binding");
        assert!(
            state
                .authority(
                    &key,
                    &context,
                    ActionKind::TaskImplementation,
                    ActionTarget::Revision(task),
                )
                .expect("task rework authority")
                .is_ready()
        );
        let retry = state
            .checkout_role(
                &key,
                &context,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
                AttemptNumber::new(2).expect("attempt"),
                &CoreLimits::default(),
            )
            .expect("task retry");
        assert_eq!(retry.evidence().rework_findings(), &[finding]);
    }

    fn full_draft(project: ProjectPath) -> DraftPlan {
        let initiative = InitiativePath::new(project, PathCode::new(1).expect("initiative"));
        let sequence = SequencePath::new(initiative, PathCode::new(1).expect("sequence"));
        let cycle = CyclePath::new(sequence, PathCode::new(1).expect("cycle"));
        let task = TaskPath::new(cycle, PathCode::new(1).expect("task"));
        let entities = [
            (PlanningPath::Project(project), "Project"),
            (initiative.into(), "Initiative"),
            (sequence.into(), "Sequence"),
            (cycle.into(), "Cycle"),
            (task.into(), "Task"),
        ]
        .into_iter()
        .map(|(path, title)| {
            DraftEntity::new(
                path,
                PlanningDocument::new(
                    Heading::new(title).expect("title"),
                    vec![DocumentSection::new(
                        Heading::new("Purpose").expect("heading"),
                        MarkdownBody::new("Complete lifecycle evidence").expect("body"),
                        Vec::new(),
                    )],
                    &CoreLimits::default(),
                )
                .expect("document"),
            )
        })
        .collect::<Vec<_>>();
        DraftPlan::new(
            project,
            entities,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("full draft")
    }

    fn accepted_lifecycle_context(planning: &ProjectPlanning) -> LifecycleContext {
        LifecycleContext::new(
            LifecyclePlanningContext::new(
                planning.project(),
                planning
                    .accepted_selection()
                    .map(|(_, revision)| revision)
                    .collect::<Vec<_>>(),
                planning
                    .accepted_impact_generations()
                    .expect("impact generations")
                    .into_iter()
                    .collect::<Vec<_>>(),
                planning.accepted_dependencies().collect::<Vec<_>>(),
                planning.lineage().collect::<Vec<_>>(),
                planning
                    .accepted_planning_reviews()
                    .expect("planning reviews")
                    .into_iter()
                    .collect::<Vec<_>>(),
                None,
            ),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("accepted lifecycle context")
    }

    fn accept_review_action(
        state: &mut LifecycleState,
        key: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: RevisionPath,
        attempt: AttemptNumber,
    ) {
        let assignment = state
            .checkout_role(
                key,
                context,
                action,
                ActionTarget::Revision(target),
                attempt,
                &CoreLimits::default(),
            )
            .expect("review checkout");
        let observation = authority_for_evidence(
            assignment
                .evidence()
                .basis()
                .expect("review lifecycle basis"),
            false,
        );
        state
            .submit_role(
                key,
                context,
                RoleSubmission::Review(
                    ReviewDecision::new(
                        assignment.attempt(),
                        ReviewVerdict::Accepted,
                        Vec::new(),
                        &CoreLimits::default(),
                    )
                    .expect("review"),
                ),
                Some(BasisObservation::Known(observation)),
                &CoreLimits::default(),
            )
            .expect("review return");
    }

    fn verification_effect(
        state: &mut LifecycleState,
        key: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: RevisionPath,
        profile: VerificationProfile,
        identity: &str,
    ) {
        let assignment = state
            .checkout_effect(
                key,
                context,
                action,
                target,
                crate::EffectAttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("effect checkout");
        let result = EffectResult::Verification(
            VerificationEvidence::new(
                profile,
                assignment.evidence().basis().clone(),
                EvidenceIdentity::new(identity).expect("evidence"),
            )
            .expect("verification"),
        );
        let submission = EffectSubmission::new(
            EffectOutcome::new(assignment.checkout(), EffectStatus::Succeeded),
            Some(result),
        )
        .expect("effect submission");
        state
            .submit_effect(
                key,
                context,
                submission,
                BasisObservation::Known(authority("source-a")),
                &CoreLimits::default(),
            )
            .expect("effect return");
    }

    fn pending_authority(action: ActionKind, target: RevisionPath) -> ActionAuthority {
        let spec = known_action_spec(action).expect("known action");
        ActionAuthority::new(
            action,
            ActionTarget::Revision(target),
            spec.executor(),
            spec.verification(),
            vec![LifecycleBlocker::MissingPrerequisite],
        )
        .expect("derived authority")
    }

    #[test]
    fn lifecycle_query_round_trip_uses_declaration_order_across_targets() {
        let (project, first, second) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let projection = LifecycleProjection::new(
            project,
            LifecycleBasisState::Unestablished,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("empty projection");
        let authorities = vec![
            pending_authority(ActionKind::TaskImplementation, first),
            pending_authority(ActionKind::TaskImplementation, second),
            pending_authority(ActionKind::TaskReview, first),
            pending_authority(ActionKind::TaskReview, second),
        ];
        let snapshot = crate::LifecycleSnapshot::new(
            key.clone(),
            crate::ProjectEpoch::INITIAL,
            projection.clone(),
            authorities,
            Vec::new(),
        )
        .expect("canonical lifecycle query");
        let result = crate::QueryResult::Lifecycle(snapshot);
        let wire = serde_json::to_value(&result).expect("serialize lifecycle query");
        assert_eq!(
            serde_json::from_value::<crate::QueryResult>(wire).expect("strict round trip"),
            result
        );

        let target_first = vec![
            pending_authority(ActionKind::TaskImplementation, first),
            pending_authority(ActionKind::TaskReview, first),
            pending_authority(ActionKind::TaskImplementation, second),
            pending_authority(ActionKind::TaskReview, second),
        ];
        assert!(
            crate::LifecycleSnapshot::new(
                key,
                crate::ProjectEpoch::INITIAL,
                projection,
                target_first,
                Vec::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn semver_anchor_is_stable_within_one_project_revision_only() {
        fn finalization_record(
            target: RevisionPath,
            attempt: crate::EffectAttemptNumber,
            from: SemanticVersion,
            to: SemanticVersion,
            implementation_source: &str,
            finalization_source: &str,
        ) -> EffectRecord {
            let basis = EvidenceBasis::new(
                vec![target],
                ProjectRevision::INITIAL,
                CheckPolicyBasis::new("checks-v1").expect("check policy"),
                ToolchainBasis::new("toolchain-v1").expect("toolchain"),
                ConfigurationBasis::new("configuration-v1").expect("configuration"),
                source_basis(implementation_source),
                Some(source_basis(finalization_source)),
            )
            .expect("basis");
            let checkout = EffectCheckout::new(target, ActionKind::ProjectFinalization, attempt)
                .expect("checkout");
            let assignment = EffectAssignment::new(
                checkout,
                EvidencePackage::new(basis.clone(), Vec::new()).expect("package"),
            )
            .expect("assignment");
            let result = FinalizationEvidence::new(
                VerificationEvidence::new(
                    VerificationProfile::Project,
                    basis,
                    EvidenceIdentity::new("project-finalization").expect("evidence"),
                )
                .expect("verification"),
                VersionDecision::transition(Some(from), to, source_basis(implementation_source))
                    .expect("version transition"),
                ManifestBasis::new("manifests-v1").expect("manifests"),
            )
            .expect("finalization evidence");
            let submission = EffectSubmission::new(
                EffectOutcome::new(checkout, EffectStatus::Succeeded),
                Some(EffectResult::Finalization(result)),
            )
            .expect("submission");
            let observed = LifecycleBasisAuthority::new(
                CheckPolicyBasis::new("checks-v1").expect("check policy"),
                ToolchainBasis::new("toolchain-v1").expect("toolchain"),
                ConfigurationBasis::new("configuration-v1").expect("configuration"),
                source_basis(implementation_source),
                Some(source_basis(finalization_source)),
            );
            EffectRecord::new(
                assignment,
                Some(submission),
                Some(BasisObservation::Known(observed)),
            )
            .expect("record")
        }

        let project = ProjectPath::new(PathCode::new(1).expect("project"));
        let first = RevisionPath::new(PlanningPath::Project(project), PathVersion::INITIAL);
        let second = RevisionPath::new(
            PlanningPath::Project(project),
            PathVersion::new(2).expect("version"),
        );
        let mut valid = LifecycleState::new(project);
        for record in [
            finalization_record(
                first,
                crate::EffectAttemptNumber::INITIAL,
                SemanticVersion::new(1, 0, 0),
                SemanticVersion::new(2, 0, 0),
                "source-a",
                "source-b",
            ),
            finalization_record(
                first,
                crate::EffectAttemptNumber::new(2).expect("attempt"),
                SemanticVersion::new(1, 0, 0),
                SemanticVersion::new(2, 1, 0),
                "source-a",
                "source-c",
            ),
            finalization_record(
                second,
                crate::EffectAttemptNumber::INITIAL,
                SemanticVersion::new(2, 1, 0),
                SemanticVersion::new(3, 0, 0),
                "source-d",
                "source-e",
            ),
        ] {
            valid.effects.insert(record.assignment().checkout(), record);
        }
        valid
            .validate_history(&CoreLimits::default())
            .expect("corrected same-revision decision and later project generation are valid");

        let chained = finalization_record(
            first,
            crate::EffectAttemptNumber::new(3).expect("attempt"),
            SemanticVersion::new(2, 1, 0),
            SemanticVersion::new(3, 0, 0),
            "source-a",
            "source-f",
        );
        valid
            .effects
            .insert(chained.assignment().checkout(), chained);
        assert!(valid.validate_history(&CoreLimits::default()).is_err());
    }

    #[test]
    fn complete_declaration_reaches_project_publication_without_stage_shortcuts() {
        let (project, task, _) = paths();
        let key =
            crate::ProjectKey::new(WorkspaceName::new("workspace").expect("workspace"), project);
        let mut planning =
            ProjectPlanning::new(project, full_draft(project), CoreLimits::default())
                .expect("planning");
        let candidate = planning
            .publish(crate::DraftRevision::INITIAL, None, &[])
            .expect("candidate");
        let frozen = planning.candidate().expect("candidate");
        let candidate_context = CandidateLifecycleContext::new(
            candidate,
            frozen
                .selection()
                .map(|(_, revision)| revision)
                .collect::<Vec<_>>(),
            frozen.review_package().clone(),
            &CoreLimits::default(),
        )
        .expect("candidate context");
        let bootstrap = LifecycleContext::new(
            LifecyclePlanningContext::new(
                project,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Some(candidate_context),
            ),
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("bootstrap context");
        let mut state = LifecycleState::new(project);
        let planning_assignment = state
            .checkout_role(
                &key,
                &bootstrap,
                candidate_package_action(),
                ActionTarget::Candidate(candidate),
                AttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("planning review checkout");
        let planning_decision = ReviewDecision::new(
            planning_assignment.attempt(),
            ReviewVerdict::Accepted,
            Vec::new(),
            &CoreLimits::default(),
        )
        .expect("planning review");
        state
            .submit_role(
                &key,
                &bootstrap,
                RoleSubmission::Review(planning_decision.clone()),
                None,
                &CoreLimits::default(),
            )
            .expect("planning review return");
        planning
            .record_planning_review(
                crate::PlanningReviewEvidence::new(candidate, planning_decision)
                    .expect("planning evidence"),
            )
            .expect("record planning review");
        let preview = planning
            .preview_confirmation(candidate, &[])
            .expect("confirmation preview");
        planning.confirm(&preview, &[]).expect("confirm");
        let context = accepted_lifecycle_context(&planning);
        state.establish_basis(authority("source-a")).expect("basis");

        let implementation = state
            .checkout_role(
                &key,
                &context,
                ActionKind::TaskImplementation,
                ActionTarget::Revision(task),
                AttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("implementation checkout");
        let implementation_basis = implementation
            .evidence()
            .basis()
            .expect("lifecycle basis")
            .clone();
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::Implementation(
                    ImplementationOutcome::new(
                        implementation.attempt(),
                        ImplementationStatus::Completed,
                        Some(
                            VerificationEvidence::new(
                                VerificationProfile::Task,
                                implementation_basis,
                                EvidenceIdentity::new("task-green").expect("evidence"),
                            )
                            .expect("verification"),
                        ),
                    )
                    .expect("implementation"),
                ),
                Some(BasisObservation::Known(authority("source-a"))),
                &CoreLimits::default(),
            )
            .expect("implementation return");
        accept_review_action(
            &mut state,
            &key,
            &context,
            ActionKind::TaskReview,
            task,
            AttemptNumber::INITIAL,
        );

        let cycle = context
            .selected()
            .iter()
            .copied()
            .find(|revision| revision.path().kind() == EntityKind::Cycle)
            .expect("cycle");
        verification_effect(
            &mut state,
            &key,
            &context,
            ActionKind::CycleVerification,
            cycle,
            VerificationProfile::Cycle,
            "cycle-green",
        );
        accept_review_action(
            &mut state,
            &key,
            &context,
            ActionKind::CycleReview,
            cycle,
            AttemptNumber::INITIAL,
        );
        let publication = state
            .checkout_effect(
                &key,
                &context,
                ActionKind::CyclePublication,
                cycle,
                crate::EffectAttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("cycle publication");
        let cycle_artifact = ArtifactIdentity::new("cycle-artifact").expect("artifact");
        state
            .submit_effect(
                &key,
                &context,
                EffectSubmission::new(
                    EffectOutcome::new(publication.checkout(), EffectStatus::Succeeded),
                    Some(EffectResult::Publication(PublicationEvidence::new(
                        publication.evidence().basis().clone(),
                        cycle_artifact.clone(),
                        ReadbackIdentity::new("cycle-readback").expect("readback"),
                    ))),
                )
                .expect("publication submission"),
                BasisObservation::Known(authority("source-a")),
                &CoreLimits::default(),
            )
            .expect("publication return");
        let cleanup = state
            .checkout_effect(
                &key,
                &context,
                ActionKind::CycleCleanup,
                cycle,
                crate::EffectAttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("cleanup checkout");
        state
            .submit_effect(
                &key,
                &context,
                EffectSubmission::new(
                    EffectOutcome::new(cleanup.checkout(), EffectStatus::Succeeded),
                    Some(EffectResult::Cleanup(CleanupEvidence::new(
                        cleanup.evidence().basis().clone(),
                        cycle_artifact,
                        ProcessCleanupIdentity::new("processes-closed").expect("process cleanup"),
                        WorkspaceCleanupIdentity::new("cargo-clean").expect("workspace cleanup"),
                    ))),
                )
                .expect("cleanup submission"),
                BasisObservation::Known(authority("source-a")),
                &CoreLimits::default(),
            )
            .expect("cleanup return");

        let initiative = context
            .selected()
            .iter()
            .copied()
            .find(|revision| revision.path().kind() == EntityKind::Initiative)
            .expect("initiative");
        verification_effect(
            &mut state,
            &key,
            &context,
            ActionKind::InitiativeVerification,
            initiative,
            VerificationProfile::Initiative,
            "initiative-green",
        );
        accept_review_action(
            &mut state,
            &key,
            &context,
            ActionKind::InitiativeReview,
            initiative,
            AttemptNumber::INITIAL,
        );
        let architectural_review = state
            .checkout_role(
                &key,
                &context,
                ActionKind::ArchitecturalReview,
                ActionTarget::Revision(initiative),
                AttemptNumber::new(2).expect("attempt"),
                &CoreLimits::default(),
            )
            .expect("architectural review checkout");
        state
            .submit_role(
                &key,
                &context,
                RoleSubmission::ArchitecturalReview(
                    ArchitecturalReviewDecision::new(
                        architectural_review.attempt(),
                        ArchitecturalReviewVerdict::Report,
                        vec![ArchitecturalFinding::new(
                            ArchitecturalChangeKind::Consolidation,
                            Finding::new(
                                crate::FindingNumber::INITIAL,
                                crate::FindingKind::Architecture,
                                crate::FindingSeverity::Advisory,
                                initiative,
                                crate::FindingText::new(
                                    "The shared validation path can be consolidated.",
                                )
                                .expect("finding text"),
                            ),
                        )],
                        &CoreLimits::default(),
                    )
                    .expect("architectural review"),
                ),
                Some(BasisObservation::Known(authority("source-a"))),
                &CoreLimits::default(),
            )
            .expect("architectural review return");

        let project_revision = context
            .selected()
            .iter()
            .copied()
            .find(|revision| revision.path().kind() == EntityKind::Project)
            .expect("project");
        let finalization = state
            .checkout_effect(
                &key,
                &context,
                ActionKind::ProjectFinalization,
                project_revision,
                crate::EffectAttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("finalization checkout");
        let finalization_basis = finalization.evidence().basis().clone();
        let finalization_observation = authority_for_evidence(&finalization_basis, false);
        let version =
            VersionDecision::none(None, finalization_basis.implementation_source().clone());
        let finalization_result = FinalizationEvidence::new(
            VerificationEvidence::new(
                VerificationProfile::Project,
                finalization_basis,
                EvidenceIdentity::new("project-green").expect("evidence"),
            )
            .expect("verification"),
            version,
            ManifestBasis::new("manifests-v1").expect("manifests"),
        )
        .expect("finalization evidence");
        state
            .submit_effect(
                &key,
                &context,
                EffectSubmission::new(
                    EffectOutcome::new(finalization.checkout(), EffectStatus::Succeeded),
                    Some(EffectResult::Finalization(finalization_result)),
                )
                .expect("finalization submission"),
                BasisObservation::Known(finalization_observation),
                &CoreLimits::default(),
            )
            .expect("finalization return");
        accept_review_action(
            &mut state,
            &key,
            &context,
            ActionKind::ProjectReview,
            project_revision,
            AttemptNumber::new(2).expect("attempt"),
        );
        let generation = state
            .checkout_effect(
                &key,
                &context,
                ActionKind::PlanGeneration,
                project_revision,
                crate::EffectAttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("generation checkout");
        let snapshot = ArtifactIdentity::new("plan-snapshot").expect("snapshot");
        let generation_observation = authority_for_evidence(generation.evidence().basis(), true);
        state
            .submit_effect(
                &key,
                &context,
                EffectSubmission::new(
                    EffectOutcome::new(generation.checkout(), EffectStatus::Succeeded),
                    Some(EffectResult::Generation(GenerationEvidence::new(
                        generation.evidence().basis().clone(),
                        snapshot.clone(),
                    ))),
                )
                .expect("generation submission"),
                BasisObservation::Known(generation_observation),
                &CoreLimits::default(),
            )
            .expect("generation return");
        let publication = state
            .checkout_effect(
                &key,
                &context,
                ActionKind::ProjectPublication,
                project_revision,
                crate::EffectAttemptNumber::INITIAL,
                &CoreLimits::default(),
            )
            .expect("project publication checkout");
        let publication_observation = authority_for_evidence(publication.evidence().basis(), false);
        state
            .submit_effect(
                &key,
                &context,
                EffectSubmission::new(
                    EffectOutcome::new(publication.checkout(), EffectStatus::Succeeded),
                    Some(EffectResult::Publication(PublicationEvidence::new(
                        publication.evidence().basis().clone(),
                        snapshot,
                        ReadbackIdentity::new("project-readback").expect("readback"),
                    ))),
                )
                .expect("project publication submission"),
                BasisObservation::Known(publication_observation),
                &CoreLimits::default(),
            )
            .expect("project publication return");

        let machine = state
            .machine_facts(&key, &context)
            .expect("facts")
            .machine()
            .expect("machine");
        assert!(
            machine
                .query::<crate::program::coordination::project_complete::Relation>(
                    &crate::program::coordination::project_complete::Pattern::default(),
                )
                .expect("completion query")
                .iter()
                .any(|row| {
                    row.project
                        == crate::program::coordination::ProjectKey(format!(
                            "{}/{}",
                            key.workspace(),
                            key.project()
                        ))
                })
        );
    }
}

fn machine_action_name(action: ActionKind) -> String {
    action.canonical_name().to_owned()
}

fn machine_revision_key(
    project: &crate::ProjectKey,
    revision: RevisionPath,
    candidate: bool,
) -> crate::program::coordination::PathKey {
    if !candidate {
        return machine_selected_path_key(project, revision.path());
    }
    let namespace = if candidate { "candidate" } else { "selected" };
    crate::program::coordination::PathKey(format!(
        "{}/{namespace}/{}",
        project.workspace(),
        revision.path()
    ))
}

/// Returns the canonical machine key for an accepted-planning path.
///
/// Every producer of selected revisions, candidate impact, and live-owner
/// conflicts must share this spelling so negative-rule joins cannot silently
/// miss an affected owner.
pub(crate) fn machine_selected_path_key(
    project: &crate::ProjectKey,
    path: crate::PlanningPath,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!("{}/selected/{path}", project.workspace()))
}

/// Returns the canonical machine key for the accepted project-planning
/// revision used as a candidate publication basis.
pub(crate) fn machine_planning_revision_key(
    project: &crate::ProjectKey,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!(
        "{}/{}@planning",
        project.workspace(),
        project.project()
    ))
}

fn machine_planning_review_basis_key(
    project: &crate::ProjectKey,
    candidate: CandidateReference,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!(
        "{}/planning-review/{}/V{:02}",
        project.workspace(),
        candidate.project(),
        candidate.revision().get()
    ))
}

fn machine_source_review_basis_key(
    project: &crate::ProjectKey,
    attempt: RoleAttemptPath,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!(
        "{}/source-review/{attempt}",
        project.workspace()
    ))
}

fn machine_target_key(
    project: &crate::ProjectKey,
    target: ActionTarget,
) -> crate::program::coordination::TargetKey {
    crate::program::coordination::TargetKey(format!(
        "{}/{}",
        project.workspace(),
        machine_target_address(target)
    ))
}

fn machine_candidate_key(
    project: &crate::ProjectKey,
    candidate: CandidateReference,
) -> crate::program::coordination::CandidateKey {
    crate::program::coordination::CandidateKey(format!(
        "{}/{}/V{:02}",
        project.workspace(),
        candidate.project(),
        candidate.revision().get()
    ))
}

fn machine_target_address(target: ActionTarget) -> String {
    match target {
        ActionTarget::Candidate(candidate) => format!(
            "candidate/{}/V{:02}",
            candidate.project(),
            candidate.revision().get()
        ),
        ActionTarget::Revision(revision) => format!("revision/{revision}"),
        ActionTarget::Finding(finding) => format!(
            "finding/{}/F{:02}",
            finding.review(),
            finding.number().get()
        ),
    }
}

fn machine_instance_key(
    project: &crate::ProjectKey,
    action: ActionKind,
    target: ActionTarget,
    generation: u32,
) -> crate::program::coordination::InstanceKey {
    crate::program::coordination::InstanceKey(format!(
        "{}/instance/{}/{}/G{generation:08}",
        project.workspace(),
        machine_action_name(action),
        machine_target_address(target),
    ))
}

fn machine_attempt_key(project: &crate::ProjectKey, attempt: RoleAttemptPath) -> String {
    format!("{}/attempt/{attempt}", project.workspace())
}

fn machine_basis_key(
    project: &crate::ProjectKey,
    kind: &str,
    value: &str,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!("{}/basis/{kind}/{value}", project.workspace()))
}

pub(crate) fn machine_source_scope_key(
    project: &crate::ProjectKey,
    plane: &str,
    scope: &GitScope,
) -> crate::program::coordination::PathKey {
    let selector = match scope.selector() {
        GitSelector::EntireRepository => "entire".to_owned(),
        GitSelector::Exact(path) => format!("exact/{path}"),
        GitSelector::Subtree(path) => format!("subtree/{path}"),
    };
    crate::program::coordination::PathKey(format!(
        "{}/source/{plane}/{}/{selector}",
        project.workspace(),
        scope.repository()
    ))
}

fn machine_impact_key(
    project: &crate::ProjectKey,
    path: PlanningPath,
) -> crate::program::coordination::PathKey {
    crate::program::coordination::PathKey(format!("{}/planning-impact/{path}", project.workspace()))
}

fn insert_selected_authority_basis(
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

fn evidence_basis_rows(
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

fn insert_action_basis(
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

fn insert_attempt_basis(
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

fn target_matches_spec(kind: TargetKind, target: ActionTarget) -> bool {
    match target {
        ActionTarget::Candidate(_) => kind == TargetKind::Candidate,
        ActionTarget::Finding(_) => kind == TargetKind::Finding,
        ActionTarget::Revision(revision) => kind.matches(revision.path().kind()),
    }
}

fn target_is_nonvacuous(context: &LifecycleContext, revision: RevisionPath) -> bool {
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

fn effect_record_basis(record: &EffectRecord) -> &EvidenceBasis {
    record
        .submission()
        .and_then(EffectSubmission::result)
        .map_or(record.assignment().evidence().basis(), EffectResult::basis)
}

fn role_record_basis(record: &RoleAttemptRecord) -> Option<&EvidenceBasis> {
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

fn lifecycle_source_matches_current(
    authority: &LifecycleBasisAuthority,
    current: &SourceBasis,
) -> bool {
    authority.finalization_source().map_or_else(
        || authority.implementation_source() == current,
        |finalization| finalization == current,
    )
}

fn evidence_source_matches_current(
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

fn source_currentness_required(
    lifecycle_source_is_current: bool,
    consumed_instances: &BTreeSet<crate::program::coordination::InstanceKey>,
    instance: &crate::program::coordination::InstanceKey,
) -> bool {
    !lifecycle_source_is_current || !consumed_instances.contains(instance)
}

fn action_instance_is_current(
    current_instances: &BTreeMap<
        (ActionKind, ActionTarget),
        crate::program::coordination::InstanceKey,
    >,
    pair: &(ActionKind, ActionTarget),
    instance: &crate::program::coordination::InstanceKey,
) -> bool {
    current_instances.get(pair) == Some(instance)
}

pub(crate) fn role_submission_semantically_accepted(submission: Option<&RoleSubmission>) -> bool {
    match submission {
        Some(RoleSubmission::Implementation(outcome)) => {
            outcome.status() == ImplementationStatus::Completed
        }
        Some(RoleSubmission::Review(decision)) => decision.verdict() == ReviewVerdict::Accepted,
        Some(RoleSubmission::ArchitecturalReview(decision)) => matches!(
            decision.verdict(),
            ArchitecturalReviewVerdict::Clean
                | ArchitecturalReviewVerdict::Report
                | ArchitecturalReviewVerdict::ReportWithEscalations
        ),
        Some(RoleSubmission::Adjudication(_)) => true,
        Some(RoleSubmission::Returned(_)) | None => false,
    }
}

pub(crate) fn effect_submission_semantically_accepted(
    submission: Option<&EffectSubmission>,
) -> bool {
    submission.is_some_and(|submission| submission.outcome().status() == EffectStatus::Succeeded)
}

fn declaration_rework_entry(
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

fn machine_finding_key(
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

fn project_resolutions(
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
        let finding = machine_finding_key(project, resolution.finding());
        facts
            .resolution_declared
            .insert(c::resolution_declared::Row {
                finding: finding.clone(),
            });
        let origin = state
            .role_attempts
            .get(&resolution.finding().review())
            .ok_or_else(|| corrupt("resolution origin role attempt is missing"))?;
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
        let architectural_review = origin
            .submission()
            .is_some_and(|submission| matches!(submission, RoleSubmission::ArchitecturalReview(_)));
        for target in resolution.targets() {
            let closure_target = if (architectural_review
                && resolution.kind() != ResolutionKind::SameVersionRetry)
                || target.path().kind() == EntityKind::Sequence
            {
                target_revision_of_kind(context, *target, TargetKind::Initiative).ok_or_else(
                    || corrupt("architectural-review remediation target has no initiative"),
                )?
            } else {
                *target
            };
            facts.resolution_target.insert(c::resolution_target::Row {
                finding: finding.clone(),
                target: machine_target_key(project, ActionTarget::Revision(closure_target)),
            });
        }
    }
    Ok(())
}

fn machine_query_error(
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

fn machine_action_is_ready(
    machine: &crate::program::coordination::Machine,
    instance: &crate::program::coordination::InstanceKey,
    project: &crate::ProjectKey,
    action: ActionKind,
    target: ActionTarget,
) -> Result<bool> {
    Ok(machine
        .query::<crate::program::coordination::action_ready::Relation>(
            &crate::program::coordination::action_ready::Pattern::default(),
        )
        .map_err(|error| machine_query_error("action-readiness", error))?
        .iter()
        .any(|row| {
            row.instance == *instance
                && row.target == machine_target_key(project, target)
                && row.action
                    == crate::program::coordination::ActionKey(action.canonical_name().to_owned())
        }))
}

fn machine_attempt_is_current(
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

impl LifecycleState {
    fn validate_context(&self, context: &LifecycleContext) -> Result<()> {
        if context.project() != self.project {
            return Err(invalid(
                Phase::Derive,
                "lifecycle context belongs to a different project",
            ));
        }
        Ok(())
    }

    fn validate_next_role_attempt(
        &self,
        context: &LifecycleContext,
        attempt: RoleAttemptPath,
    ) -> Result<()> {
        let last = self
            .role_attempts
            .keys()
            .copied()
            .chain(context.occupied_attempts().iter().copied())
            .filter(|candidate| {
                candidate.revision() == attempt.revision() && candidate.role() == attempt.role()
            })
            .map(RoleAttemptPath::attempt)
            .max();
        let expected = match last {
            Some(last) => last.checked_next().ok_or_else(|| {
                CoreError::message(
                    ErrorKind::ResourceLimit,
                    Phase::Attempt,
                    "role-attempt number space is exhausted",
                )
            })?,
            None => AttemptNumber::INITIAL,
        };
        if attempt.attempt() != expected {
            return Err(stale(
                Phase::Attempt,
                "role attempt is not the exact next role-local identity",
            ));
        }
        Ok(())
    }

    fn validate_next_effect_attempt(&self, checkout: EffectCheckout) -> Result<()> {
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

    fn authority_from_machine(
        &self,
        project: &crate::ProjectKey,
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
        let ready = machine_action_is_ready(machine, instance, project, action, target)?;
        let mut blockers = BTreeSet::new();
        if !ready {
            if machine
                .query::<crate::program::coordination::action_current_accepted::Relation>(
                    &crate::program::coordination::action_current_accepted::Pattern::default(),
                )
                .map_err(|error| machine_query_error("accepted-currentness", error))?
                .iter()
                .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::AcceptedTerminal);
            }
            if facts
                .action_checked_out
                .iter()
                .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::LiveAttempt);
            }
            if machine
                .query::<crate::program::coordination::action_invalidated::Relation>(
                    &crate::program::coordination::action_invalidated::Pattern::default(),
                )
                .map_err(|error| machine_query_error("action-currentness", error))?
                .iter()
                .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::StaleEvidence);
            }
            if machine
                .query::<crate::program::coordination::action_has_pending_predecessor::Relation>(
                    &crate::program::coordination::action_has_pending_predecessor::Pattern::default(
                    ),
                )
                .map_err(|error| machine_query_error("prerequisite-currentness", error))?
                .iter()
                .any(|row| row.instance == *instance)
                || facts
                    .action_blocked
                    .iter()
                    .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::MissingPrerequisite);
            }
            if machine
                .query::<crate::program::coordination::action_has_open_finding::Relation>(
                    &crate::program::coordination::action_has_open_finding::Pattern::default(),
                )
                .map_err(|error| machine_query_error("finding-currentness", error))?
                .iter()
                .any(|row| row.instance == *instance)
                || machine
                    .query::<crate::program::coordination::action_has_open_resolution::Relation>(
                        &crate::program::coordination::action_has_open_resolution::Pattern::default(
                        ),
                    )
                    .map_err(|error| machine_query_error("resolution-currentness", error))?
                    .iter()
                    .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::UnresolvedFinding);
            }
            if matches!(target, ActionTarget::Revision(revision)
            if revision.path().kind() != EntityKind::Task
                && !facts.target_nonvacuous.iter().any(|row| {
                    row.target == machine_target_key(project, target)
                }))
            {
                blockers.insert(LifecycleBlocker::SparseDescendants);
            }
            if facts
                .action_requires_resolved_findings
                .iter()
                .any(|row| row.instance == *instance)
                && machine
                    .query::<crate::program::coordination::action_has_unresolved_architectural_review::Relation>(
                        &crate::program::coordination::action_has_unresolved_architectural_review::Pattern::default(),
                    )
                    .map_err(|error| machine_query_error("architectural-review-currentness", error))?
                    .iter()
                    .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::UnresolvedArchitecturalEscalation);
            }
            if facts
                .action_requires_resolved_findings
                .iter()
                .any(|row| row.instance == *instance)
                && machine
                    .query::<crate::program::coordination::action_has_unresolved_project_finding::Relation>(
                        &crate::program::coordination::action_has_unresolved_project_finding::Pattern::default(),
                    )
                    .map_err(|error| machine_query_error("project-finding-currentness", error))?
                    .iter()
                    .any(|row| row.instance == *instance)
            {
                blockers.insert(LifecycleBlocker::UnresolvedFinding);
            }
            if blockers.is_empty() {
                blockers.insert(LifecycleBlocker::StaleEvidence);
            }
        }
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
        self.authority_from_machine(project, &facts, &machine, action, target)
    }

    pub(crate) fn authorities(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
    ) -> Result<Vec<ActionAuthority>> {
        let facts = self.machine_facts(project, context)?;
        let machine = facts.machine()?;
        let findings = self.findings();
        let mut authorities = Vec::new();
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
                authorities.push(self.authority_from_machine(
                    project,
                    &facts,
                    &machine,
                    spec.action(),
                    target,
                )?);
            }
        }
        for record in self.role_attempts.values().filter(|record| {
            record.is_live() && action_spec(record.assignment().action()).is_none()
        }) {
            let spec = known_action_spec(record.assignment().action())
                .ok_or_else(|| corrupt("live role assignment references an unknown action"))?;
            authorities.push(ActionAuthority::new(
                spec.action(),
                record.assignment().target(),
                spec.executor(),
                spec.verification(),
                vec![LifecycleBlocker::ActionRemoved],
            )?);
        }
        for record in self.effects.values().filter(|record| {
            record.is_live() && action_spec(record.assignment().action()).is_none()
        }) {
            let spec = known_action_spec(record.assignment().action())
                .ok_or_else(|| corrupt("live effect assignment references an unknown action"))?;
            authorities.push(ActionAuthority::new(
                spec.action(),
                ActionTarget::Revision(record.assignment().checkout().target()),
                spec.executor(),
                spec.verification(),
                vec![LifecycleBlocker::ActionRemoved],
            )?);
        }
        authorities.sort_by_key(ActionAuthority::canonical_sort_key);
        Ok(authorities)
    }

    fn derive_assignment_evidence(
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
                if !self.findings().contains_key(&finding) {
                    return Err(invalid_transition(
                        Phase::Attempt,
                        "adjudication finding evidence is unavailable",
                    ));
                }
                let owner = PrerequisiteEvidence::role(
                    source.assignment().action(),
                    source.assignment().target(),
                    source.assignment().attempt(),
                )?;
                let source_submission = source.submission().cloned().ok_or_else(|| {
                    invalid_transition(
                        Phase::Attempt,
                        "adjudication source review has not returned",
                    )
                })?;
                Ok(AssignmentEvidence::SourceReview(
                    SourceReviewAssignmentEvidence::new(
                        owner,
                        source.assignment().evidence().clone(),
                        source_submission,
                        finding,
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

    #[cfg(test)]
    pub(crate) fn checkout_role(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: ActionTarget,
        expected_attempt: AttemptNumber,
        limits: &CoreLimits,
    ) -> Result<RoleAssignment> {
        let prepared = self.prepare_role_assignment(
            project,
            context,
            action,
            target,
            expected_attempt,
            limits,
        )?;
        self.checkout_role_with_spans(project, context, prepared, Vec::new(), limits)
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

    #[cfg(test)]
    pub(crate) fn checkout_effect(
        &mut self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
        action: ActionKind,
        target: RevisionPath,
        expected_attempt: crate::EffectAttemptNumber,
        limits: &CoreLimits,
    ) -> Result<EffectAssignment> {
        let prepared = self.prepare_effect_assignment(
            project,
            context,
            action,
            target,
            expected_attempt,
            limits,
        )?;
        self.checkout_effect_with_spans(project, context, prepared, Vec::new(), limits)
    }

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

    fn validate_role_owner_current(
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
        if action_spec(record.assignment().action()).is_none()
            && role_submission_semantically_accepted(Some(&submission))
        {
            return Err(invalid_transition(
                Phase::Attempt,
                "an action removed from the declaration is return-only",
            ));
        }
        let return_only = !role_submission_semantically_accepted(Some(&submission));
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
        validate_role_submission(record.assignment(), &submission)?;
        validate_submission_findings(&submission, record.assignment(), context, limits)?;
        validate_terminal_observation(
            record.assignment(),
            Some(&submission),
            basis_after.as_ref(),
        )?;

        let mut proposed = self.clone();
        proposed.role_attempts.insert(
            attempt,
            RoleAttemptRecord::new(
                record.assignment().clone(),
                Some(submission.clone()),
                basis_after.clone(),
            )?,
        );
        proposed.apply_terminal_observation(basis_after);
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(submission)
    }

    fn prerequisite_effect_result(&self, evidence: PrerequisiteEvidence) -> Option<&EffectResult> {
        let checkout = evidence.effect_checkout()?;
        self.effects
            .get(&checkout)
            .and_then(EffectRecord::submission)
            .and_then(EffectSubmission::result)
    }

    fn validate_effect_artifact_chain(
        &self,
        assignment: &EffectAssignment,
        submission: &EffectSubmission,
    ) -> Result<()> {
        let Some(result) = submission.result() else {
            return Ok(());
        };
        match result {
            EffectResult::Cleanup(cleanup) => {
                let publications = assignment
                    .evidence()
                    .prerequisites()
                    .iter()
                    .filter_map(|evidence| self.prerequisite_effect_result(*evidence))
                    .filter_map(|result| match result {
                        EffectResult::Publication(value) => Some(value),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if publications.len() != 1 || publications[0].artifact() != cleanup.publication() {
                    return Err(invalid(
                        Phase::Effect,
                        "cleanup evidence does not bind the exact publication artifact",
                    ));
                }
            }
            EffectResult::Publication(publication)
                if assignment.checkout().target().path().kind() == EntityKind::Project =>
            {
                let generations = assignment
                    .evidence()
                    .prerequisites()
                    .iter()
                    .filter_map(|evidence| self.prerequisite_effect_result(*evidence))
                    .filter_map(|result| match result {
                        EffectResult::Generation(value) => Some(value),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if generations.len() != 1 || generations[0].snapshot() != publication.artifact() {
                    return Err(invalid(
                        Phase::Effect,
                        "project publication does not bind the exact generated snapshot",
                    ));
                }
            }
            EffectResult::Verification(_)
            | EffectResult::Publication(_)
            | EffectResult::Finalization(_)
            | EffectResult::Generation(_) => {}
        }
        Ok(())
    }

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
        if action_spec(record.assignment().action()).is_none()
            && effect_submission_semantically_accepted(Some(&submission))
        {
            return Err(invalid_transition(
                Phase::Effect,
                "an action removed from the declaration is return-only",
            ));
        }
        let return_only = !effect_submission_semantically_accepted(Some(&submission));
        if return_only {
            self.validate_recovery_observation(Some(&basis_after))?;
        } else if action_spec(record.assignment().action()).is_some() {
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
        if submission.outcome().checkout() != record.assignment().checkout() {
            return Err(invalid(
                Phase::Effect,
                "effect submission belongs to a different checkout",
            ));
        }
        if submission.outcome().status() == EffectStatus::Succeeded {
            validate_effect_result(
                record.assignment().action(),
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
            EffectRecord::new(
                record.assignment().clone(),
                Some(submission.clone()),
                Some(basis_after.clone()),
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
        let findings = self.findings();
        let finding = findings.get(&resolution.finding()).ok_or_else(|| {
            invalid(
                Phase::Review,
                "finding resolution references missing evidence",
            )
        })?;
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
        if self.role_attempts.values().any(|record| {
            record.assignment().target() == ActionTarget::Finding(resolution.finding())
                && (record.is_live()
                    || matches!(
                        record.submission(),
                        Some(RoleSubmission::Adjudication(decision))
                            if decision.verdict() == AdjudicationVerdict::Dismiss
                    ))
        }) {
            return Err(conflict(
                Phase::Review,
                "a live or dismissing adjudication owns this finding",
            ));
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
        let is_architectural_escalation = matches!(
            origin.submission(),
            Some(RoleSubmission::ArchitecturalReview(decision))
                if decision.verdict() == ArchitecturalReviewVerdict::ReportWithEscalations
        );
        let is_changes_requested = matches!(
            origin.submission(),
            Some(RoleSubmission::Review(decision))
                if decision.verdict() == ReviewVerdict::ChangesRequested
        );
        if !is_architectural_escalation && !is_changes_requested {
            return Err(invalid(
                Phase::Review,
                "only changes-requested or architectural-review escalation findings authorize resolution",
            ));
        }
        if is_architectural_escalation && resolution.kind() == ResolutionKind::SameVersionRetry {
            return Err(invalid(
                Phase::Review,
                "architectural-review escalation requires confirmed replacement or remediation paths",
            ));
        }
        if is_architectural_escalation
            && resolution.targets().iter().any(|target| {
                target_revision_of_kind(context, *target, TargetKind::Initiative).is_none()
            })
        {
            return Err(invalid(
                Phase::Review,
                "architectural-review resolution targets must close through an exact selected initiative",
            ));
        }
        if resolution.targets().iter().any(|target| {
            target.path().kind() == EntityKind::Sequence
                && target_revision_of_kind(context, *target, TargetKind::Initiative).is_none()
        }) {
            return Err(invalid(
                Phase::Review,
                "sequence resolution targets require an exact selected initiative closure",
            ));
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
        proposed
            .resolutions
            .insert(resolution.finding(), resolution.clone());
        proposed.machine_facts(project, context)?.machine()?;
        *self = proposed;
        Ok(resolution)
    }
}

fn target_revision_of_kind(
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

fn validate_target(expected: TargetKind, target: ActionTarget) -> Result<()> {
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

fn validate_role_submission(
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
    if let RoleSubmission::Implementation(outcome) = submission {
        let _ = validate_implementation_spans(assignment, outcome)?;
    }
    Ok(())
}

fn validate_implementation_spans(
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

fn validate_submission_findings(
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

fn assignment_evidence_contains_subject(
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

/// Complete lifecycle-owned input projection for the compiled rule program.
///
/// The fields stay private so no consumer can construct an incomplete
/// negative-rule world. Actor integration may frame and insert only the whole
/// validated projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LifecycleMachineFacts {
    target_declared: BTreeSet<crate::program::coordination::target_declared::Row>,
    target_closable: BTreeSet<crate::program::coordination::target_closable::Row>,
    target_nonvacuous: BTreeSet<crate::program::coordination::target_nonvacuous::Row>,
    target_required_action: BTreeSet<crate::program::coordination::target_required_action::Row>,
    action_instance: BTreeSet<crate::program::coordination::action_instance::Row>,
    action_prerequisite: BTreeSet<crate::program::coordination::action_prerequisite::Row>,
    action_prerequisite_mismatch:
        BTreeSet<crate::program::coordination::action_prerequisite_mismatch::Row>,
    action_basis: BTreeSet<crate::program::coordination::action_basis::Row>,
    action_basis_complete: BTreeSet<crate::program::coordination::action_basis_complete::Row>,
    action_accepted: BTreeSet<crate::program::coordination::action_accepted::Row>,
    action_rework_required: BTreeSet<crate::program::coordination::action_rework_required::Row>,
    action_blocked: BTreeSet<crate::program::coordination::action_blocked::Row>,
    action_checked_out: BTreeSet<crate::program::coordination::action_checked_out::Row>,
    action_return_only: BTreeSet<crate::program::coordination::action_return_only::Row>,
    action_requires_resolved_findings:
        BTreeSet<crate::program::coordination::action_requires_resolved_findings::Row>,
    candidate_review: BTreeSet<crate::program::coordination::candidate_review::Row>,
    selected_revision: BTreeSet<crate::program::coordination::selected_revision::Row>,
    live_attempt: BTreeSet<crate::program::coordination::live_attempt::Row>,
    attempt_basis: BTreeSet<crate::program::coordination::attempt_basis::Row>,
    attempt_basis_complete: BTreeSet<crate::program::coordination::attempt_basis_complete::Row>,
    live_effect: BTreeSet<crate::program::coordination::live_effect::Row>,
    blocking_finding: BTreeSet<crate::program::coordination::blocking_finding::Row>,
    project_blocking_finding: BTreeSet<crate::program::coordination::project_blocking_finding::Row>,
    resolution_declared: BTreeSet<crate::program::coordination::resolution_declared::Row>,
    resolution_target: BTreeSet<crate::program::coordination::resolution_target::Row>,
    resolution_retry_instance:
        BTreeSet<crate::program::coordination::resolution_retry_instance::Row>,
    resolution_waits_for_target:
        BTreeSet<crate::program::coordination::resolution_waits_for_target::Row>,
    finding_dismissed: BTreeSet<crate::program::coordination::finding_dismissed::Row>,
    architectural_escalation: BTreeSet<crate::program::coordination::architectural_escalation::Row>,
    project_target: BTreeSet<crate::program::coordination::project_target::Row>,
    owners: BTreeMap<crate::program::coordination::InstanceKey, PrerequisiteEvidence>,
    current_instances:
        BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    required_revisions: BTreeMap<crate::program::coordination::InstanceKey, Box<[RevisionPath]>>,
    rework_findings: BTreeMap<crate::program::coordination::InstanceKey, Box<[FindingReference]>>,
    role_instances: BTreeMap<RoleAttemptPath, crate::program::coordination::InstanceKey>,
    effect_instances: BTreeMap<EffectCheckout, crate::program::coordination::InstanceKey>,
}

impl LifecycleMachineFacts {
    pub(crate) fn empty() -> Self {
        Self {
            target_declared: BTreeSet::new(),
            target_closable: BTreeSet::new(),
            target_nonvacuous: BTreeSet::new(),
            target_required_action: BTreeSet::new(),
            action_instance: BTreeSet::new(),
            action_prerequisite: BTreeSet::new(),
            action_prerequisite_mismatch: BTreeSet::new(),
            action_basis: BTreeSet::new(),
            action_basis_complete: BTreeSet::new(),
            action_accepted: BTreeSet::new(),
            action_rework_required: BTreeSet::new(),
            action_blocked: BTreeSet::new(),
            action_checked_out: BTreeSet::new(),
            action_return_only: BTreeSet::new(),
            action_requires_resolved_findings: BTreeSet::new(),
            candidate_review: BTreeSet::new(),
            selected_revision: BTreeSet::new(),
            live_attempt: BTreeSet::new(),
            attempt_basis: BTreeSet::new(),
            attempt_basis_complete: BTreeSet::new(),
            live_effect: BTreeSet::new(),
            blocking_finding: BTreeSet::new(),
            project_blocking_finding: BTreeSet::new(),
            resolution_declared: BTreeSet::new(),
            resolution_target: BTreeSet::new(),
            resolution_retry_instance: BTreeSet::new(),
            resolution_waits_for_target: BTreeSet::new(),
            finding_dismissed: BTreeSet::new(),
            architectural_escalation: BTreeSet::new(),
            project_target: BTreeSet::new(),
            owners: BTreeMap::new(),
            current_instances: BTreeMap::new(),
            required_revisions: BTreeMap::new(),
            rework_findings: BTreeMap::new(),
            role_instances: BTreeMap::new(),
            effect_instances: BTreeMap::new(),
        }
    }

    pub(crate) fn append_canonical_frame(&self, output: &mut Vec<u8>) {
        macro_rules! frame {
            ($relation:path, $rows:expr) => {{
                use pisct_state_machine::{Relation, StateRow, Value};
                output.extend_from_slice(&<$relation>::ID.value().to_be_bytes());
                output.extend_from_slice(&($rows.len() as u64).to_be_bytes());
                for row in $rows {
                    let encoded = Value::Tuple(row.clone().into_values()).encode();
                    output.extend_from_slice(&(encoded.len() as u64).to_be_bytes());
                    output.extend_from_slice(&encoded);
                }
            }};
        }
        frame!(
            crate::program::coordination::target_declared::Relation,
            &self.target_declared
        );
        frame!(
            crate::program::coordination::target_closable::Relation,
            &self.target_closable
        );
        frame!(
            crate::program::coordination::target_nonvacuous::Relation,
            &self.target_nonvacuous
        );
        frame!(
            crate::program::coordination::target_required_action::Relation,
            &self.target_required_action
        );
        frame!(
            crate::program::coordination::action_instance::Relation,
            &self.action_instance
        );
        frame!(
            crate::program::coordination::action_prerequisite::Relation,
            &self.action_prerequisite
        );
        frame!(
            crate::program::coordination::action_prerequisite_mismatch::Relation,
            &self.action_prerequisite_mismatch
        );
        frame!(
            crate::program::coordination::action_basis::Relation,
            &self.action_basis
        );
        frame!(
            crate::program::coordination::action_basis_complete::Relation,
            &self.action_basis_complete
        );
        frame!(
            crate::program::coordination::action_accepted::Relation,
            &self.action_accepted
        );
        frame!(
            crate::program::coordination::action_rework_required::Relation,
            &self.action_rework_required
        );
        frame!(
            crate::program::coordination::action_blocked::Relation,
            &self.action_blocked
        );
        frame!(
            crate::program::coordination::action_checked_out::Relation,
            &self.action_checked_out
        );
        frame!(
            crate::program::coordination::action_return_only::Relation,
            &self.action_return_only
        );
        frame!(
            crate::program::coordination::action_requires_resolved_findings::Relation,
            &self.action_requires_resolved_findings
        );
        frame!(
            crate::program::coordination::candidate_review::Relation,
            &self.candidate_review
        );
        frame!(
            crate::program::coordination::selected_revision::Relation,
            &self.selected_revision
        );
        frame!(
            crate::program::coordination::live_attempt::Relation,
            &self.live_attempt
        );
        frame!(
            crate::program::coordination::attempt_basis::Relation,
            &self.attempt_basis
        );
        frame!(
            crate::program::coordination::attempt_basis_complete::Relation,
            &self.attempt_basis_complete
        );
        frame!(
            crate::program::coordination::live_effect::Relation,
            &self.live_effect
        );
        frame!(
            crate::program::coordination::blocking_finding::Relation,
            &self.blocking_finding
        );
        frame!(
            crate::program::coordination::project_blocking_finding::Relation,
            &self.project_blocking_finding
        );
        frame!(
            crate::program::coordination::resolution_declared::Relation,
            &self.resolution_declared
        );
        frame!(
            crate::program::coordination::resolution_target::Relation,
            &self.resolution_target
        );
        frame!(
            crate::program::coordination::resolution_retry_instance::Relation,
            &self.resolution_retry_instance
        );
        frame!(
            crate::program::coordination::resolution_waits_for_target::Relation,
            &self.resolution_waits_for_target
        );
        frame!(
            crate::program::coordination::finding_dismissed::Relation,
            &self.finding_dismissed
        );
        frame!(
            crate::program::coordination::architectural_escalation::Relation,
            &self.architectural_escalation
        );
        frame!(
            crate::program::coordination::project_target::Relation,
            &self.project_target
        );
    }

    pub(crate) fn insert_into(&self, snapshot: &mut crate::program::coordination::Snapshot) {
        macro_rules! insert {
            ($relation:path, $rows:expr) => {
                for row in $rows {
                    snapshot.insert::<$relation>(row.clone());
                }
            };
        }
        insert!(
            crate::program::coordination::target_declared::Relation,
            &self.target_declared
        );
        insert!(
            crate::program::coordination::target_closable::Relation,
            &self.target_closable
        );
        insert!(
            crate::program::coordination::target_nonvacuous::Relation,
            &self.target_nonvacuous
        );
        insert!(
            crate::program::coordination::target_required_action::Relation,
            &self.target_required_action
        );
        insert!(
            crate::program::coordination::action_instance::Relation,
            &self.action_instance
        );
        insert!(
            crate::program::coordination::action_prerequisite::Relation,
            &self.action_prerequisite
        );
        insert!(
            crate::program::coordination::action_prerequisite_mismatch::Relation,
            &self.action_prerequisite_mismatch
        );
        insert!(
            crate::program::coordination::action_basis::Relation,
            &self.action_basis
        );
        insert!(
            crate::program::coordination::action_basis_complete::Relation,
            &self.action_basis_complete
        );
        insert!(
            crate::program::coordination::action_accepted::Relation,
            &self.action_accepted
        );
        insert!(
            crate::program::coordination::action_rework_required::Relation,
            &self.action_rework_required
        );
        insert!(
            crate::program::coordination::action_blocked::Relation,
            &self.action_blocked
        );
        insert!(
            crate::program::coordination::action_checked_out::Relation,
            &self.action_checked_out
        );
        insert!(
            crate::program::coordination::action_return_only::Relation,
            &self.action_return_only
        );
        insert!(
            crate::program::coordination::action_requires_resolved_findings::Relation,
            &self.action_requires_resolved_findings
        );
        insert!(
            crate::program::coordination::candidate_review::Relation,
            &self.candidate_review
        );
        insert!(
            crate::program::coordination::selected_revision::Relation,
            &self.selected_revision
        );
        insert!(
            crate::program::coordination::live_attempt::Relation,
            &self.live_attempt
        );
        insert!(
            crate::program::coordination::attempt_basis::Relation,
            &self.attempt_basis
        );
        insert!(
            crate::program::coordination::attempt_basis_complete::Relation,
            &self.attempt_basis_complete
        );
        insert!(
            crate::program::coordination::live_effect::Relation,
            &self.live_effect
        );
        insert!(
            crate::program::coordination::blocking_finding::Relation,
            &self.blocking_finding
        );
        insert!(
            crate::program::coordination::project_blocking_finding::Relation,
            &self.project_blocking_finding
        );
        insert!(
            crate::program::coordination::resolution_declared::Relation,
            &self.resolution_declared
        );
        insert!(
            crate::program::coordination::resolution_target::Relation,
            &self.resolution_target
        );
        insert!(
            crate::program::coordination::resolution_retry_instance::Relation,
            &self.resolution_retry_instance
        );
        insert!(
            crate::program::coordination::resolution_waits_for_target::Relation,
            &self.resolution_waits_for_target
        );
        insert!(
            crate::program::coordination::finding_dismissed::Relation,
            &self.finding_dismissed
        );
        insert!(
            crate::program::coordination::architectural_escalation::Relation,
            &self.architectural_escalation
        );
        insert!(
            crate::program::coordination::project_target::Relation,
            &self.project_target
        );
    }

    pub(crate) fn machine(&self) -> Result<crate::program::coordination::Machine> {
        use pisct_state_machine::SourceBasis as MachineSourceBasis;

        let mut frame = Vec::new();
        self.append_canonical_frame(&mut frame);
        let mut snapshot =
            crate::program::coordination::Snapshot::new(MachineSourceBasis::from_bytes(&frame));
        self.insert_into(&mut snapshot);
        let machine =
            crate::program::coordination::Machine::from_snapshot(snapshot).map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Derive,
                    "compiled lifecycle rules rejected the complete normalized projection",
                    error,
                )
            })?;
        if !machine
            .query::<crate::program::coordination::invalid_action_cycle::Relation>(
                &crate::program::coordination::invalid_action_cycle::Pattern::default(),
            )
            .map_err(|error| {
                CoreError::with_source(
                    ErrorKind::CorruptState,
                    Phase::Derive,
                    "compiled lifecycle workflow-cycle query failed",
                    error,
                )
            })?
            .is_empty()
        {
            return Err(invalid_transition(
                Phase::Derive,
                "compiled lifecycle projection contains an action cycle",
            ));
        }
        Ok(machine)
    }

    /// Applies the exact normalized lifecycle row-set difference to an
    /// already-framed coordination delta. The actor owns the aggregate source
    /// basis; this method contributes only lifecycle relations.
    pub(crate) fn apply_delta(
        &self,
        previous: &Self,
        delta: &mut crate::program::coordination::Delta,
    ) {
        macro_rules! relation_delta {
            ($relation:path, $before:expr, $after:expr) => {{
                for row in $before.difference($after) {
                    delta.retract::<$relation>(row.clone());
                }
                for row in $after.difference($before) {
                    delta.insert::<$relation>(row.clone());
                }
            }};
        }
        relation_delta!(
            crate::program::coordination::target_declared::Relation,
            &previous.target_declared,
            &self.target_declared
        );
        relation_delta!(
            crate::program::coordination::target_closable::Relation,
            &previous.target_closable,
            &self.target_closable
        );
        relation_delta!(
            crate::program::coordination::target_nonvacuous::Relation,
            &previous.target_nonvacuous,
            &self.target_nonvacuous
        );
        relation_delta!(
            crate::program::coordination::target_required_action::Relation,
            &previous.target_required_action,
            &self.target_required_action
        );
        relation_delta!(
            crate::program::coordination::action_instance::Relation,
            &previous.action_instance,
            &self.action_instance
        );
        relation_delta!(
            crate::program::coordination::action_prerequisite::Relation,
            &previous.action_prerequisite,
            &self.action_prerequisite
        );
        relation_delta!(
            crate::program::coordination::action_prerequisite_mismatch::Relation,
            &previous.action_prerequisite_mismatch,
            &self.action_prerequisite_mismatch
        );
        relation_delta!(
            crate::program::coordination::action_basis::Relation,
            &previous.action_basis,
            &self.action_basis
        );
        relation_delta!(
            crate::program::coordination::action_basis_complete::Relation,
            &previous.action_basis_complete,
            &self.action_basis_complete
        );
        relation_delta!(
            crate::program::coordination::action_accepted::Relation,
            &previous.action_accepted,
            &self.action_accepted
        );
        relation_delta!(
            crate::program::coordination::action_rework_required::Relation,
            &previous.action_rework_required,
            &self.action_rework_required
        );
        relation_delta!(
            crate::program::coordination::action_blocked::Relation,
            &previous.action_blocked,
            &self.action_blocked
        );
        relation_delta!(
            crate::program::coordination::action_checked_out::Relation,
            &previous.action_checked_out,
            &self.action_checked_out
        );
        relation_delta!(
            crate::program::coordination::action_return_only::Relation,
            &previous.action_return_only,
            &self.action_return_only
        );
        relation_delta!(
            crate::program::coordination::action_requires_resolved_findings::Relation,
            &previous.action_requires_resolved_findings,
            &self.action_requires_resolved_findings
        );
        relation_delta!(
            crate::program::coordination::candidate_review::Relation,
            &previous.candidate_review,
            &self.candidate_review
        );
        relation_delta!(
            crate::program::coordination::selected_revision::Relation,
            &previous.selected_revision,
            &self.selected_revision
        );
        relation_delta!(
            crate::program::coordination::live_attempt::Relation,
            &previous.live_attempt,
            &self.live_attempt
        );
        relation_delta!(
            crate::program::coordination::attempt_basis::Relation,
            &previous.attempt_basis,
            &self.attempt_basis
        );
        relation_delta!(
            crate::program::coordination::attempt_basis_complete::Relation,
            &previous.attempt_basis_complete,
            &self.attempt_basis_complete
        );
        relation_delta!(
            crate::program::coordination::live_effect::Relation,
            &previous.live_effect,
            &self.live_effect
        );
        relation_delta!(
            crate::program::coordination::blocking_finding::Relation,
            &previous.blocking_finding,
            &self.blocking_finding
        );
        relation_delta!(
            crate::program::coordination::project_blocking_finding::Relation,
            &previous.project_blocking_finding,
            &self.project_blocking_finding
        );
        relation_delta!(
            crate::program::coordination::resolution_declared::Relation,
            &previous.resolution_declared,
            &self.resolution_declared
        );
        relation_delta!(
            crate::program::coordination::resolution_target::Relation,
            &previous.resolution_target,
            &self.resolution_target
        );
        relation_delta!(
            crate::program::coordination::resolution_retry_instance::Relation,
            &previous.resolution_retry_instance,
            &self.resolution_retry_instance
        );
        relation_delta!(
            crate::program::coordination::resolution_waits_for_target::Relation,
            &previous.resolution_waits_for_target,
            &self.resolution_waits_for_target
        );
        relation_delta!(
            crate::program::coordination::finding_dismissed::Relation,
            &previous.finding_dismissed,
            &self.finding_dismissed
        );
        relation_delta!(
            crate::program::coordination::architectural_escalation::Relation,
            &previous.architectural_escalation,
            &self.architectural_escalation
        );
        relation_delta!(
            crate::program::coordination::project_target::Relation,
            &previous.project_target,
            &self.project_target
        );
    }

    pub(crate) fn apply_optional_delta(
        previous: Option<&Self>,
        next: Option<&Self>,
        delta: &mut crate::program::coordination::Delta,
    ) {
        let empty_previous;
        let empty_next;
        let previous = match previous {
            Some(value) => value,
            None => {
                empty_previous = Self::empty();
                &empty_previous
            }
        };
        let next = match next {
            Some(value) => value,
            None => {
                empty_next = Self::empty();
                &empty_next
            }
        };
        next.apply_delta(previous, delta);
    }

    pub(crate) fn owner(
        &self,
        instance: &crate::program::coordination::InstanceKey,
    ) -> Option<PrerequisiteEvidence> {
        self.owners.get(instance).copied()
    }

    pub(crate) fn current_instance(
        &self,
        action: ActionKind,
        target: ActionTarget,
    ) -> Option<&crate::program::coordination::InstanceKey> {
        self.current_instances.get(&(action, target))
    }

    pub(crate) fn required_revisions(
        &self,
        instance: &crate::program::coordination::InstanceKey,
    ) -> Option<&[RevisionPath]> {
        self.required_revisions.get(instance).map(Box::as_ref)
    }
}

fn insert_action_instance(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    action: ActionKind,
    target: ActionTarget,
    instance: &crate::program::coordination::InstanceKey,
) {
    use crate::program::coordination as c;
    facts.action_instance.insert(c::action_instance::Row {
        instance: instance.clone(),
        target: machine_target_key(project, target),
        action: c::ActionKey(machine_action_name(action)),
    });
}

fn candidate_basis_is_current(context: &LifecycleContext, candidate: CandidateReference) -> bool {
    context
        .candidate()
        .is_some_and(|current| current.candidate() == candidate)
        || context
            .planning_reviews()
            .iter()
            .any(|(generation, attempt)| {
                *generation == candidate.revision()
                    && attempt.revision().path() == PlanningPath::Project(candidate.project())
            })
}

fn insert_candidate_action_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    instance: &crate::program::coordination::InstanceKey,
    target: ActionTarget,
) -> Result<()> {
    use crate::program::coordination as c;
    let ActionTarget::Candidate(candidate) = target else {
        return Err(corrupt(
            "basis-free role assignment is not a candidate review",
        ));
    };
    if !candidate_basis_is_current(context, candidate) {
        return Ok(());
    }
    let revision = target.revision();
    let current_candidate = context
        .candidate()
        .is_some_and(|current| current.candidate() == candidate);
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path: if current_candidate {
            machine_revision_key(project, revision, true)
        } else {
            machine_planning_review_basis_key(project, candidate)
        },
        revision: u64::from(revision.version().get()),
    });
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
    Ok(())
}

fn insert_candidate_attempt_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    attempt: &crate::program::coordination::AttemptKey,
    target: ActionTarget,
) -> Result<()> {
    use crate::program::coordination as c;
    let ActionTarget::Candidate(candidate) = target else {
        return Err(corrupt("basis-free attempt is not a candidate review"));
    };
    if !candidate_basis_is_current(context, candidate) {
        return Ok(());
    }
    let revision = target.revision();
    let current_candidate = context
        .candidate()
        .is_some_and(|current| current.candidate() == candidate);
    facts.attempt_basis.insert(c::attempt_basis::Row {
        attempt: attempt.clone(),
        path: if current_candidate {
            machine_revision_key(project, revision, true)
        } else {
            machine_planning_review_basis_key(project, candidate)
        },
        revision: u64::from(revision.version().get()),
    });
    facts
        .attempt_basis_complete
        .insert(c::attempt_basis_complete::Row {
            attempt: attempt.clone(),
        });
    Ok(())
}

fn insert_source_review_action_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    instance: &crate::program::coordination::InstanceKey,
    finding: FindingReference,
) {
    use crate::program::coordination as c;
    let path = machine_source_review_basis_key(project, finding.review());
    facts.selected_revision.insert(c::selected_revision::Row {
        path: path.clone(),
        revision: 1,
    });
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path,
        revision: 1,
    });
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
}

fn insert_source_review_attempt_basis(
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    attempt: &crate::program::coordination::AttemptKey,
    finding: FindingReference,
) {
    use crate::program::coordination as c;
    let path = machine_source_review_basis_key(project, finding.review());
    facts.selected_revision.insert(c::selected_revision::Row {
        path: path.clone(),
        revision: 1,
    });
    facts.attempt_basis.insert(c::attempt_basis::Row {
        attempt: attempt.clone(),
        path,
        revision: 1,
    });
    facts
        .attempt_basis_complete
        .insert(c::attempt_basis_complete::Row {
            attempt: attempt.clone(),
        });
}

fn selected_ancestor_revisions(
    context: &LifecycleContext,
    target: RevisionPath,
) -> Vec<RevisionPath> {
    let mut revisions = vec![target];
    let mut parent = target.path().parent();
    while let Some(path) = parent {
        if let Some(revision) = context.selected_revision(path) {
            revisions.push(revision);
        }
        parent = path.parent();
    }
    revisions
}

fn current_prerequisites_and_revisions(
    state: &LifecycleState,
    context: &LifecycleContext,
    current: &BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    role_instances: &BTreeMap<RoleAttemptPath, crate::program::coordination::InstanceKey>,
    action: ActionKind,
    target: ActionTarget,
) -> Result<(
    Vec<crate::program::coordination::InstanceKey>,
    Vec<RevisionPath>,
)> {
    let spec = action_spec(action)
        .ok_or_else(|| invalid_transition(Phase::Derive, "action is not active"))?;
    let mut predecessors = Vec::new();
    let mut revisions = selected_ancestor_revisions(context, target.revision());
    if spec.target() == TargetKind::Finding {
        let ActionTarget::Finding(finding) = target else {
            return Err(corrupt("finding action has a non-finding target"));
        };
        let _instance = role_instances.get(&finding.review()).ok_or_else(|| {
            invalid(
                Phase::Derive,
                "adjudication source review attempt is missing",
            )
        })?;
        let evidence = state
            .findings()
            .get(&finding)
            .cloned()
            .ok_or_else(|| invalid(Phase::Derive, "adjudication finding is missing"))?;
        // The source review is immutable provenance, not an accepted
        // prerequisite: changes-requested is precisely what creates the
        // adjudicable finding.
        revisions.extend(selected_ancestor_revisions(
            context,
            finding.review().revision(),
        ));
        revisions.extend(selected_ancestor_revisions(context, evidence.subject()));
    } else {
        for requirement in spec.prerequisites() {
            if requirement.scope() == PrerequisiteScope::SelectedPlanning {
                let review = context
                    .planning_review_for(target.revision().path())
                    .ok_or_else(|| {
                        invalid(Phase::Derive, "selected planning review is unavailable")
                    })?;
                let instance = role_instances.get(&review).ok_or_else(|| {
                    invalid(
                        Phase::Derive,
                        "selected planning review action instance is missing",
                    )
                })?;
                let record = state.role_attempts.get(&review).ok_or_else(|| {
                    invalid(Phase::Derive, "selected planning review record is missing")
                })?;
                if !role_submission_semantically_accepted(record.submission()) {
                    return Err(invalid_transition(
                        Phase::Derive,
                        "selected planning review is not accepted",
                    ));
                }
                predecessors.push(instance.clone());
                continue;
            }
            let targets = match requirement.scope() {
                PrerequisiteScope::SelectedPlanning => unreachable!(
                    "selected planning is handled through its exact historical attempt"
                ),
                PrerequisiteScope::SameTarget => vec![target],
                PrerequisiteScope::Descendants(kind) => {
                    let values = context
                        .selected()
                        .iter()
                        .copied()
                        .filter(|revision| {
                            kind.matches(revision.path().kind())
                                && revision.path().is_descendant_of(target.revision().path())
                        })
                        .map(ActionTarget::Revision)
                        .collect::<Vec<_>>();
                    if values.is_empty() {
                        return Err(invalid_transition(
                            Phase::Derive,
                            "required descendant set is sparse",
                        ));
                    }
                    values
                }
                PrerequisiteScope::Dependencies(kind) => {
                    let Some(anchor) = target_revision_of_kind(context, target.revision(), kind)
                    else {
                        return Err(invalid(Phase::Derive, "dependency anchor is missing"));
                    };
                    context
                        .dependencies()
                        .iter()
                        .filter(|dependency| dependency.dependent() == anchor)
                        .map(|dependency| ActionTarget::Revision(dependency.predecessor()))
                        .collect()
                }
            };
            for predecessor_target in targets {
                let predecessor = current
                    .get(&(requirement.action(), predecessor_target))
                    .ok_or_else(|| {
                        invalid(Phase::Derive, "required current prerequisite is missing")
                    })?;
                predecessors.push(predecessor.clone());
                let (_, predecessor_revisions) = current_prerequisites_and_revisions(
                    state,
                    context,
                    current,
                    role_instances,
                    requirement.action(),
                    predecessor_target,
                )?;
                revisions.extend(predecessor_revisions);
            }
        }
    }
    predecessors.sort();
    predecessors.dedup();
    revisions.sort_by_key(|revision| revision.path());
    revisions.dedup_by_key(|revision| revision.path());
    Ok((predecessors, revisions))
}

fn insert_pending_action_basis(
    state: &LifecycleState,
    facts: &mut LifecycleMachineFacts,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    instance: &crate::program::coordination::InstanceKey,
    action: ActionKind,
    target: ActionTarget,
) -> Result<()> {
    use crate::program::coordination as c;
    if matches!(
        action_spec(action).map(|spec| spec.assignment_basis()),
        Some(AssignmentBasisMode::SourceReview)
    ) {
        let ActionTarget::Finding(finding) = target else {
            return Err(corrupt("source-review action has a non-finding target"));
        };
        insert_source_review_action_basis(facts, project, instance, finding);
        return Ok(());
    }
    if matches!(target, ActionTarget::Candidate(_)) {
        return insert_candidate_action_basis(facts, project, context, instance, target);
    }
    let Some(authority) = state.basis() else {
        return Ok(());
    };
    let target_revision = target.revision();
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path: machine_revision_key(project, target_revision, false),
        revision: u64::from(target_revision.version().get()),
    });
    let generation = context
        .impact_generation(target.revision().path())
        .ok_or_else(|| {
            invalid_transition(
                Phase::Derive,
                "pending action lacks its target planning-impact generation",
            )
        })?;
    facts.action_basis.insert(c::action_basis::Row {
        instance: instance.clone(),
        path: machine_impact_key(project, target.revision().path()),
        revision: u64::from(generation.get()),
    });
    for (kind, value) in [
        ("check", authority.check_policy().as_str()),
        ("toolchain", authority.toolchain().as_str()),
        ("configuration", authority.configuration().as_str()),
    ] {
        facts.action_basis.insert(c::action_basis::Row {
            instance: instance.clone(),
            path: machine_basis_key(project, kind, value),
            revision: 1,
        });
    }
    let required_revisions = facts
        .required_revisions
        .get(instance)
        .ok_or_else(|| corrupt("pending action lacks required revision evidence"))?
        .clone();
    let mut target_scopes = Vec::new();
    for revision in &required_revisions {
        target_scopes.extend(
            context
                .git_scopes_for(revision.path())
                .ok_or_else(|| {
                    invalid_transition(
                        Phase::Derive,
                        "pending action lacks required authored Git scopes",
                    )
                })?
                .iter()
                .cloned(),
        );
    }
    target_scopes.sort();
    target_scopes.dedup();
    let (implementation, finalization) =
        assignment_source_planes(authority, context.current_source_basis());
    for source in implementation.subset(&target_scopes)?.revisions() {
        facts.action_basis.insert(c::action_basis::Row {
            instance: instance.clone(),
            path: machine_source_scope_key(project, "implementation", source.scope()),
            revision: source.repository_revision().get(),
        });
    }
    if let Some(finalization) = finalization {
        for source in finalization.subset(&target_scopes)?.revisions() {
            facts.action_basis.insert(c::action_basis::Row {
                instance: instance.clone(),
                path: machine_source_scope_key(project, "finalization", source.scope()),
                revision: source.repository_revision().get(),
            });
        }
    }
    facts
        .action_basis_complete
        .insert(c::action_basis_complete::Row {
            instance: instance.clone(),
        });
    Ok(())
}

fn frozen_predecessor_instances(
    evidence: &AssignmentEvidence,
    owner_instances: &BTreeMap<PrerequisiteEvidence, crate::program::coordination::InstanceKey>,
) -> Result<Vec<crate::program::coordination::InstanceKey>> {
    let mut instances = evidence
        .prerequisites()
        .iter()
        .map(|receipt| {
            owner_instances
                .get(receipt)
                .cloned()
                .ok_or_else(|| corrupt("frozen assignment prerequisite owner is missing"))
        })
        .collect::<Result<Vec<_>>>()?;
    instances.sort();
    instances.dedup();
    Ok(instances)
}

fn project_historical_prerequisites(
    state: &LifecycleState,
    context: &LifecycleContext,
    current: &BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    role_instances: &BTreeMap<RoleAttemptPath, crate::program::coordination::InstanceKey>,
    effect_instances: &BTreeMap<EffectCheckout, crate::program::coordination::InstanceKey>,
    owner_instances: &BTreeMap<PrerequisiteEvidence, crate::program::coordination::InstanceKey>,
    facts: &mut LifecycleMachineFacts,
) -> Result<()> {
    use crate::program::coordination as c;
    for record in state.role_attempts.values() {
        let instance = role_instances
            .get(&record.assignment().attempt())
            .ok_or_else(|| corrupt("role record instance mapping is missing"))?;
        let frozen = frozen_predecessor_instances(record.assignment().evidence(), owner_instances)?;
        for predecessor in &frozen {
            facts
                .action_prerequisite
                .insert(c::action_prerequisite::Row {
                    instance: instance.clone(),
                    predecessor: predecessor.clone(),
                });
        }
        if role_submission_semantically_accepted(record.submission()) || record.is_live() {
            let expected = current_prerequisites_and_revisions(
                state,
                context,
                current,
                role_instances,
                record.assignment().action(),
                record.assignment().target(),
            );
            let exact = expected
                .as_ref()
                .is_ok_and(|(expected_instances, expected_revisions)| {
                    &frozen == expected_instances
                        && assignment_scope_matches_context(
                            record.assignment().evidence(),
                            record.assignment().target(),
                            expected_revisions,
                            context,
                        )
                });
            if !exact {
                facts
                    .action_prerequisite_mismatch
                    .insert(c::action_prerequisite_mismatch::Row {
                        instance: instance.clone(),
                    });
            }
        }
    }
    for record in state.effects.values() {
        let instance = effect_instances
            .get(&record.assignment().checkout())
            .ok_or_else(|| corrupt("effect record instance mapping is missing"))?;
        let evidence = AssignmentEvidence::Lifecycle(record.assignment().evidence().clone());
        let frozen = frozen_predecessor_instances(&evidence, owner_instances)?;
        for predecessor in &frozen {
            facts
                .action_prerequisite
                .insert(c::action_prerequisite::Row {
                    instance: instance.clone(),
                    predecessor: predecessor.clone(),
                });
        }
        if effect_submission_semantically_accepted(record.submission()) || record.is_live() {
            let target = ActionTarget::Revision(record.assignment().checkout().target());
            let expected = current_prerequisites_and_revisions(
                state,
                context,
                current,
                role_instances,
                record.assignment().action(),
                target,
            );
            let exact = expected
                .as_ref()
                .is_ok_and(|(expected_instances, expected_revisions)| {
                    &frozen == expected_instances
                        && revision_scope_matches(
                            record.assignment().evidence().basis().revisions(),
                            expected_revisions,
                        )
                        && context.selected_revision(target.revision().path())
                            == Some(target.revision())
                        && context.impact_generation(target.revision().path())
                            == Some(
                                record
                                    .assignment()
                                    .evidence()
                                    .basis()
                                    .target_impact_generation(),
                            )
                });
            if !exact {
                facts
                    .action_prerequisite_mismatch
                    .insert(c::action_prerequisite_mismatch::Row {
                        instance: instance.clone(),
                    });
            }
        }
    }
    Ok(())
}

fn project_current_targets(
    _state: &LifecycleState,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    targets: &BTreeSet<ActionTarget>,
    project_key: &crate::program::coordination::ProjectKey,
    facts: &mut LifecycleMachineFacts,
) {
    use crate::program::coordination as c;
    for target in targets {
        let key = machine_target_key(project, *target);
        facts.target_declared.insert(c::target_declared::Row {
            target: key.clone(),
            project: project_key.clone(),
        });
        if let ActionTarget::Revision(revision) = target {
            facts.target_closable.insert(c::target_closable::Row {
                target: key.clone(),
            });
            if target_is_nonvacuous(context, *revision) {
                facts.target_nonvacuous.insert(c::target_nonvacuous::Row {
                    target: key.clone(),
                });
            }
            if revision.path().kind() == EntityKind::Project {
                facts.project_target.insert(c::project_target::Row {
                    project: project_key.clone(),
                    target: key,
                });
            }
        }
    }
}

struct CurrentReworkProjection<'a> {
    forced: &'a BTreeMap<(ActionKind, ActionTarget), Vec<FindingReference>>,
    review_blockers: &'a BTreeMap<(ActionKind, ActionTarget), Vec<FindingReference>>,
    current: &'a BTreeMap<(ActionKind, ActionTarget), crate::program::coordination::InstanceKey>,
    prior_counts: &'a BTreeMap<(ActionKind, ActionTarget), usize>,
}

fn project_current_rework_findings(
    state: &LifecycleState,
    project: &crate::ProjectKey,
    context: &LifecycleContext,
    projection: CurrentReworkProjection<'_>,
    facts: &mut LifecycleMachineFacts,
) -> Result<()> {
    use crate::program::coordination as c;
    for (pair, findings) in projection.forced {
        let current_instance = projection
            .current
            .get(pair)
            .ok_or_else(|| corrupt("rework target has no current action instance"))?;
        facts.rework_findings.insert(
            current_instance.clone(),
            findings.clone().into_boxed_slice(),
        );
        let prior_count = projection.prior_counts.get(pair).copied().unwrap_or(0);
        if prior_count > 0 {
            let prior = machine_instance_key(
                project,
                pair.0,
                pair.1,
                u32::try_from(prior_count).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "rework generation overflow",
                    )
                })?,
            );
            facts
                .action_rework_required
                .insert(c::action_rework_required::Row { instance: prior });
        }
    }
    for (pair, findings) in projection.review_blockers {
        let current_instance = projection
            .current
            .get(pair)
            .ok_or_else(|| corrupt("review retry has no current action instance"))?;
        for finding in findings {
            facts.blocking_finding.insert(c::blocking_finding::Row {
                finding: machine_finding_key(project, *finding),
                instance: current_instance.clone(),
            });
        }
    }
    for record in state.role_attempts.values() {
        let candidate_is_retired = match record.assignment().target() {
            ActionTarget::Candidate(candidate) => !candidate_basis_is_current(context, candidate),
            ActionTarget::Revision(_) | ActionTarget::Finding(_) => false,
        };
        if !candidate_is_retired {
            match record.submission() {
                Some(RoleSubmission::Review(decision)) => {
                    for finding in decision
                        .findings()
                        .iter()
                        .filter(|finding| finding.severity() == crate::FindingSeverity::Blocking)
                    {
                        let reference =
                            FindingReference::new(record.assignment().attempt(), finding.number())?;
                        facts
                            .project_blocking_finding
                            .insert(c::project_blocking_finding::Row {
                                finding: machine_finding_key(project, reference),
                                project: c::ProjectKey(format!(
                                    "{}/{}",
                                    project.workspace(),
                                    project.project()
                                )),
                            });
                    }
                }
                Some(RoleSubmission::ArchitecturalReview(decision)) => {
                    for finding in decision
                        .findings()
                        .iter()
                        .filter(|finding| finding.severity() == crate::FindingSeverity::Blocking)
                    {
                        let reference =
                            FindingReference::new(record.assignment().attempt(), finding.number())?;
                        facts
                            .project_blocking_finding
                            .insert(c::project_blocking_finding::Row {
                                finding: machine_finding_key(project, reference),
                                project: c::ProjectKey(format!(
                                    "{}/{}",
                                    project.workspace(),
                                    project.project()
                                )),
                            });
                    }
                }
                Some(RoleSubmission::Implementation(_))
                | Some(RoleSubmission::Adjudication(_))
                | Some(RoleSubmission::Returned(_))
                | None => {}
            }
        }
        match record.submission() {
            Some(RoleSubmission::ArchitecturalReview(decision))
                if decision.verdict() == ArchitecturalReviewVerdict::ReportWithEscalations =>
            {
                for finding in decision
                    .findings()
                    .iter()
                    .filter(|finding| finding.severity() == crate::FindingSeverity::Blocking)
                {
                    let reference = FindingReference::new(decision.attempt(), finding.number())?;
                    facts
                        .architectural_escalation
                        .insert(c::architectural_escalation::Row {
                            finding: machine_finding_key(project, reference),
                            project: c::ProjectKey(format!(
                                "{}/{}",
                                project.workspace(),
                                project.project()
                            )),
                        });
                }
            }
            Some(RoleSubmission::Adjudication(decision))
                if decision.verdict() == AdjudicationVerdict::Dismiss =>
            {
                facts.finding_dismissed.insert(c::finding_dismissed::Row {
                    finding: machine_finding_key(project, decision.finding()),
                });
            }
            _ => {}
        }
    }
    Ok(())
}

impl LifecycleState {
    pub(crate) fn machine_facts(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
    ) -> Result<LifecycleMachineFacts> {
        self.build_machine_facts(project, context)
    }

    fn build_machine_facts(
        &self,
        project: &crate::ProjectKey,
        context: &LifecycleContext,
    ) -> Result<LifecycleMachineFacts> {
        use crate::program::coordination as c;

        self.validate_context(context)?;
        if project.project() != self.project {
            return Err(invalid(
                Phase::Derive,
                "machine namespace belongs to a different lifecycle project",
            ));
        }
        let mut facts = LifecycleMachineFacts::empty();
        let project_key = c::ProjectKey(format!("{}/{}", project.workspace(), project.project()));

        for revision in context.selected() {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_revision_key(project, *revision, false),
                revision: u64::from(revision.version().get()),
            });
        }
        for (path, generation) in context.impact_generations() {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_impact_key(project, *path),
                revision: u64::from(generation.get()),
            });
        }
        if let Some(project_revision) = context
            .selected()
            .iter()
            .find(|revision| revision.path().kind() == EntityKind::Project)
        {
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_planning_revision_key(project),
                revision: u64::from(project_revision.version().get()),
            });
        }
        for (generation, _) in context.planning_reviews() {
            let candidate = CandidateReference::new(context.project(), *generation);
            facts.selected_revision.insert(c::selected_revision::Row {
                path: machine_planning_review_basis_key(project, candidate),
                revision: u64::from(generation.get()),
            });
        }
        if let Some(candidate) = context.candidate() {
            for revision in candidate.revisions() {
                facts.selected_revision.insert(c::selected_revision::Row {
                    path: machine_revision_key(project, *revision, true),
                    revision: u64::from(revision.version().get()),
                });
            }
        }
        if let Some(basis) = self.basis() {
            insert_selected_authority_basis(
                &mut facts,
                project,
                basis,
                context.current_source_basis(),
            );
        }

        let findings = self.findings();
        let mut current_targets = context
            .selected()
            .iter()
            .copied()
            .filter(|revision| revision.path().kind() != EntityKind::Sequence)
            .map(ActionTarget::Revision)
            .chain(findings.keys().copied().map(ActionTarget::Finding))
            .collect::<BTreeSet<_>>();
        if let Some(candidate) = context.candidate() {
            current_targets.insert(ActionTarget::Candidate(candidate.candidate()));
        }

        let mut role_groups =
            BTreeMap::<(ActionKind, ActionTarget), Vec<&RoleAttemptRecord>>::new();
        for record in self.role_attempts.values() {
            role_groups
                .entry((record.assignment().action(), record.assignment().target()))
                .or_default()
                .push(record);
        }
        let mut effect_groups = BTreeMap::<(ActionKind, ActionTarget), Vec<&EffectRecord>>::new();
        for record in self.effects.values() {
            effect_groups
                .entry((
                    record.assignment().action(),
                    ActionTarget::Revision(record.assignment().checkout().target()),
                ))
                .or_default()
                .push(record);
        }

        let accepted_rework = self
            .role_attempts
            .values()
            .filter(|record| role_submission_semantically_accepted(record.submission()))
            .flat_map(|record| record.assignment().evidence().rework_findings())
            .chain(
                self.effects
                    .values()
                    .filter(|record| effect_submission_semantically_accepted(record.submission()))
                    .flat_map(|record| record.assignment().evidence().rework_findings()),
            )
            .copied()
            .collect::<BTreeSet<_>>();
        let mut forced_rework =
            BTreeMap::<(ActionKind, ActionTarget), Vec<FindingReference>>::new();
        let mut candidate_rework =
            BTreeMap::<(ActionKind, ActionTarget), Vec<FindingReference>>::new();
        for resolution in self
            .resolutions
            .values()
            .filter(|resolution| resolution.kind() == ResolutionKind::SameVersionRetry)
        {
            if accepted_rework.contains(&resolution.finding()) {
                continue;
            }
            let finding = findings.get(&resolution.finding()).ok_or_else(|| {
                corrupt("same-version resolution references missing finding evidence")
            })?;
            let origin = self
                .role_attempts
                .get(&resolution.finding().review())
                .ok_or_else(|| corrupt("same-version resolution origin is missing"))?;
            if let ActionTarget::Candidate(candidate) = origin.assignment().target() {
                if context
                    .candidate()
                    .is_some_and(|current| current.candidate() == candidate)
                {
                    candidate_rework
                        .entry((
                            candidate_package_action(),
                            ActionTarget::Candidate(candidate),
                        ))
                        .or_default()
                        .push(resolution.finding());
                }
                continue;
            }
            let Ok(action) =
                declaration_rework_entry(origin.assignment().action(), finding.subject())
            else {
                // A retained finding may outlive the action route which issued
                // it. Its history and project blocker remain authoritative,
                // but a removed route cannot grant a new checkout.
                continue;
            };
            forced_rework
                .entry((action, ActionTarget::Revision(finding.subject())))
                .or_default()
                .push(resolution.finding());
        }
        for references in forced_rework.values_mut() {
            references.sort_unstable();
            references.dedup();
        }
        for references in candidate_rework.values_mut() {
            references.sort_unstable();
            references.dedup();
        }

        let mut review_blockers =
            BTreeMap::<(ActionKind, ActionTarget), Vec<FindingReference>>::new();
        for ((review_action, target), records) in &role_groups {
            if !current_targets.contains(target) {
                continue;
            }
            let Some(record) = records.last() else {
                continue;
            };
            let Some(RoleSubmission::Review(decision)) = record.submission() else {
                continue;
            };
            if decision.verdict() != ReviewVerdict::ChangesRequested {
                continue;
            }
            let references = decision
                .findings()
                .iter()
                .filter(|finding| finding.severity() == crate::FindingSeverity::Blocking)
                .map(|finding| FindingReference::new(decision.attempt(), finding.number()))
                .collect::<Result<Vec<_>>>()?;
            review_blockers
                .entry((*review_action, *target))
                .or_default()
                .extend(references);
        }

        let active_pairs = current_targets
            .iter()
            .flat_map(|target| {
                declaration()
                    .filter(move |spec| target_matches_spec(spec.target(), *target))
                    .map(move |spec| (spec.action(), *target))
            })
            .collect::<BTreeSet<_>>();

        let mut current_instances = BTreeMap::<(ActionKind, ActionTarget), c::InstanceKey>::new();
        let mut pending_pairs = BTreeSet::<(ActionKind, ActionTarget)>::new();
        for (action, target) in &active_pairs {
            let role_records = role_groups.get(&(*action, *target));
            let effect_records = effect_groups.get(&(*action, *target));
            if role_records.is_some() && effect_records.is_some() {
                return Err(corrupt("one action target mixes role and effect records"));
            }
            let count = role_records.map_or(0, Vec::len) + effect_records.map_or(0, Vec::len);
            let latest_live = role_records
                .and_then(|records| records.last())
                .is_some_and(|record| record.is_live())
                || effect_records
                    .and_then(|records| records.last())
                    .is_some_and(|record| record.is_live());
            let latest_accepted = role_records
                .and_then(|records| records.last())
                .is_some_and(|record| role_submission_semantically_accepted(record.submission()))
                || effect_records
                    .and_then(|records| records.last())
                    .is_some_and(|record| {
                        effect_submission_semantically_accepted(record.submission())
                    });
            let needs_new = count == 0
                || (!latest_live
                    && (!latest_accepted || forced_rework.contains_key(&(*action, *target))));
            if needs_new {
                pending_pairs.insert((*action, *target));
            }
            let generation = if count == 0 {
                1
            } else if needs_new {
                u32::try_from(count)
                    .ok()
                    .and_then(|count| count.checked_add(1))
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Derive,
                            "action-instance generation is exhausted",
                        )
                    })?
            } else {
                u32::try_from(count).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "action-instance generation is exhausted",
                    )
                })?
            };
            current_instances.insert(
                (*action, *target),
                machine_instance_key(project, *action, *target, generation),
            );
        }

        // Accepted actions are immutable history, but their current instance is
        // replaced whenever their exact frozen prerequisite chain no longer
        // matches the newest declaration-derived chain. Iterate to a fixed
        // point so a lower-path rework propagates through every downstream
        // action without a stage-specific branch.
        let mut provisional_role_instances = BTreeMap::new();
        let mut provisional_effect_instances = BTreeMap::new();
        let mut provisional_owner_instances = BTreeMap::new();
        for ((action, target), records) in &role_groups {
            for (offset, record) in records.iter().enumerate() {
                let generation = u32::try_from(offset + 1).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "role action-instance generation is exhausted",
                    )
                })?;
                let instance = machine_instance_key(project, *action, *target, generation);
                provisional_role_instances.insert(record.assignment().attempt(), instance.clone());
                if role_submission_semantically_accepted(record.submission()) {
                    let owner = match target {
                        ActionTarget::Candidate(candidate) => {
                            PrerequisiteEvidence::planning_review(
                                *candidate,
                                record.assignment().attempt(),
                            )?
                        }
                        ActionTarget::Revision(_) | ActionTarget::Finding(_) => {
                            PrerequisiteEvidence::role(
                                *action,
                                *target,
                                record.assignment().attempt(),
                            )?
                        }
                    };
                    provisional_owner_instances.insert(owner, instance);
                }
            }
        }
        for ((action, target), records) in &effect_groups {
            for (offset, record) in records.iter().enumerate() {
                let generation = u32::try_from(offset + 1).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "effect action-instance generation is exhausted",
                    )
                })?;
                let instance = machine_instance_key(project, *action, *target, generation);
                provisional_effect_instances
                    .insert(record.assignment().checkout(), instance.clone());
                if effect_submission_semantically_accepted(record.submission()) {
                    let ActionTarget::Revision(revision) = target else {
                        return Err(corrupt("effect record has a non-revision target"));
                    };
                    let owner = PrerequisiteEvidence::effect(
                        *action,
                        *revision,
                        record.assignment().checkout(),
                    )?;
                    provisional_owner_instances.insert(owner, instance);
                }
            }
        }
        let mut consumed_instances = BTreeSet::new();
        let lifecycle_source_is_current = self.basis().is_none_or(|authority| {
            lifecycle_source_matches_current(authority, context.current_source_basis())
        });
        loop {
            consumed_instances.clear();
            for (pair, records) in &role_groups {
                for record in records.iter().copied().filter(|record| {
                    action_spec(record.assignment().action()).is_some()
                        && (record.is_live()
                            || role_submission_semantically_accepted(record.submission()))
                        && provisional_role_instances
                            .get(&record.assignment().attempt())
                            .is_some_and(|instance| {
                                action_instance_is_current(&current_instances, pair, instance)
                            })
                }) {
                    for prerequisite in record.assignment().evidence().prerequisites() {
                        consumed_instances.insert(
                            provisional_owner_instances
                                .get(prerequisite)
                                .cloned()
                                .ok_or_else(|| {
                                    corrupt("current role has an unknown frozen prerequisite owner")
                                })?,
                        );
                    }
                }
            }
            for (pair, records) in &effect_groups {
                for record in records.iter().copied().filter(|record| {
                    action_spec(record.assignment().action()).is_some()
                        && (record.is_live()
                            || effect_submission_semantically_accepted(record.submission()))
                        && provisional_effect_instances
                            .get(&record.assignment().checkout())
                            .is_some_and(|instance| {
                                action_instance_is_current(&current_instances, pair, instance)
                            })
                }) {
                    for prerequisite in record.assignment().evidence().prerequisites() {
                        consumed_instances.insert(
                            provisional_owner_instances
                                .get(prerequisite)
                                .cloned()
                                .ok_or_else(|| {
                                    corrupt(
                                        "current effect has an unknown frozen prerequisite owner",
                                    )
                                })?,
                        );
                    }
                }
            }
            let mut newly_pending = Vec::new();
            for pair in &active_pairs {
                if pending_pairs.contains(pair) {
                    continue;
                }
                let role_latest = role_groups.get(pair).and_then(|records| records.last());
                let effect_latest = effect_groups.get(pair).and_then(|records| records.last());
                if role_latest.is_some_and(|record| record.is_live())
                    || effect_latest.is_some_and(|record| record.is_live())
                {
                    continue;
                }
                let exact = if let Some(record) = role_latest {
                    if !role_submission_semantically_accepted(record.submission()) {
                        true
                    } else {
                        current_prerequisites_and_revisions(
                            self,
                            context,
                            &current_instances,
                            &provisional_role_instances,
                            pair.0,
                            pair.1,
                        )
                        .and_then(|(expected, required_revisions)| {
                            let frozen = frozen_predecessor_instances(
                                record.assignment().evidence(),
                                &provisional_owner_instances,
                            )?;
                            let instance = current_instances.get(pair).ok_or_else(|| {
                                corrupt("accepted role has no current action instance")
                            })?;
                            let source_is_current =
                                !source_currentness_required(
                                    lifecycle_source_is_current,
                                    &consumed_instances,
                                    instance,
                                ) || role_record_basis(record).is_none_or(|basis| {
                                    self.basis().is_some_and(|authority| {
                                        evidence_source_matches_current(
                                            authority,
                                            context.current_source_basis(),
                                            basis,
                                        )
                                    })
                                });
                            Ok(frozen == expected
                                && assignment_scope_matches_context(
                                    record.assignment().evidence(),
                                    pair.1,
                                    &required_revisions,
                                    context,
                                )
                                && source_is_current)
                        })
                        .unwrap_or(false)
                    }
                } else if let Some(record) = effect_latest {
                    if !effect_submission_semantically_accepted(record.submission()) {
                        true
                    } else {
                        current_prerequisites_and_revisions(
                            self,
                            context,
                            &current_instances,
                            &provisional_role_instances,
                            pair.0,
                            pair.1,
                        )
                        .and_then(|(expected, required_revisions)| {
                            let frozen = frozen_predecessor_instances(
                                &AssignmentEvidence::Lifecycle(
                                    record.assignment().evidence().clone(),
                                ),
                                &provisional_owner_instances,
                            )?;
                            let instance = current_instances.get(pair).ok_or_else(|| {
                                corrupt("accepted effect has no current action instance")
                            })?;
                            let source_is_current = !source_currentness_required(
                                lifecycle_source_is_current,
                                &consumed_instances,
                                instance,
                            ) || self.basis().is_some_and(|authority| {
                                evidence_source_matches_current(
                                    authority,
                                    context.current_source_basis(),
                                    effect_record_basis(record),
                                )
                            });
                            Ok(frozen == expected
                                && revision_scope_matches(
                                    record.assignment().evidence().basis().revisions(),
                                    &required_revisions,
                                )
                                && context.selected_revision(pair.1.revision().path())
                                    == Some(pair.1.revision())
                                && context.impact_generation(pair.1.revision().path())
                                    == Some(
                                        record
                                            .assignment()
                                            .evidence()
                                            .basis()
                                            .target_impact_generation(),
                                    )
                                && source_is_current)
                        })
                        .unwrap_or(false)
                    }
                } else {
                    true
                };
                if !exact {
                    newly_pending.push(*pair);
                }
            }
            if newly_pending.is_empty() {
                break;
            }
            for pair in newly_pending {
                pending_pairs.insert(pair);
                let count = role_groups.get(&pair).map_or(0, Vec::len)
                    + effect_groups.get(&pair).map_or(0, Vec::len);
                let generation = u32::try_from(count)
                    .ok()
                    .and_then(|count| count.checked_add(1))
                    .ok_or_else(|| {
                        CoreError::message(
                            ErrorKind::ResourceLimit,
                            Phase::Derive,
                            "action-instance generation is exhausted",
                        )
                    })?;
                current_instances.insert(
                    pair,
                    machine_instance_key(project, pair.0, pair.1, generation),
                );
            }
        }
        facts.current_instances = current_instances.clone();
        for (pair, findings) in &candidate_rework {
            let instance = current_instances.get(pair).ok_or_else(|| {
                corrupt("candidate retry has no current planning-review instance")
            })?;
            facts
                .rework_findings
                .insert(instance.clone(), findings.clone().into_boxed_slice());
        }

        let mut record_instances = BTreeSet::<c::InstanceKey>::new();
        let mut owner_instances = BTreeMap::<PrerequisiteEvidence, c::InstanceKey>::new();
        for ((action, target), records) in &role_groups {
            for (offset, record) in records.iter().enumerate() {
                let generation = u32::try_from(offset + 1).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "role action-instance generation is exhausted",
                    )
                })?;
                let instance = machine_instance_key(project, *action, *target, generation);
                record_instances.insert(instance.clone());
                facts
                    .role_instances
                    .insert(record.assignment().attempt(), instance.clone());
                insert_action_instance(&mut facts, project, *action, *target, &instance);
                match record.assignment().evidence() {
                    AssignmentEvidence::SourceReview(_) => {
                        let ActionTarget::Finding(finding) = target else {
                            return Err(corrupt(
                                "source-review assignment has a non-finding target",
                            ));
                        };
                        insert_source_review_action_basis(&mut facts, project, &instance, *finding);
                    }
                    AssignmentEvidence::Candidate(_) => {
                        insert_candidate_action_basis(
                            &mut facts, project, context, &instance, *target,
                        )?;
                    }
                    AssignmentEvidence::Lifecycle(package) => {
                        let include_source = source_currentness_required(
                            lifecycle_source_is_current,
                            &consumed_instances,
                            &instance,
                        );
                        insert_action_basis(
                            &mut facts,
                            project,
                            &instance,
                            *target,
                            role_record_basis(record).unwrap_or_else(|| package.basis()),
                            include_source,
                        );
                    }
                }
                if record.is_live() {
                    facts.action_checked_out.insert(c::action_checked_out::Row {
                        instance: instance.clone(),
                    });
                    let attempt =
                        c::AttemptKey(machine_attempt_key(project, record.assignment().attempt()));
                    facts.live_attempt.insert(c::live_attempt::Row {
                        attempt: attempt.clone(),
                        path: machine_revision_key(
                            project,
                            record.assignment().attempt().revision(),
                            matches!(target, ActionTarget::Candidate(_)),
                        ),
                    });
                    match record.assignment().evidence() {
                        AssignmentEvidence::SourceReview(_) => {
                            let ActionTarget::Finding(finding) = target else {
                                return Err(corrupt(
                                    "source-review assignment has a non-finding target",
                                ));
                            };
                            insert_source_review_attempt_basis(
                                &mut facts, project, &attempt, *finding,
                            );
                        }
                        AssignmentEvidence::Candidate(_) => {
                            insert_candidate_attempt_basis(
                                &mut facts, project, context, &attempt, *target,
                            )?;
                        }
                        AssignmentEvidence::Lifecycle(package) => {
                            insert_attempt_basis(
                                &mut facts,
                                project,
                                &attempt,
                                *target,
                                package.basis(),
                            );
                        }
                    }
                    if action_spec(*action).is_none() {
                        facts.action_return_only.insert(c::action_return_only::Row {
                            instance: instance.clone(),
                        });
                    }
                }
                if role_submission_semantically_accepted(record.submission()) {
                    facts.action_accepted.insert(c::action_accepted::Row {
                        instance: instance.clone(),
                    });
                    let owner = match target {
                        ActionTarget::Candidate(candidate) => {
                            PrerequisiteEvidence::planning_review(
                                *candidate,
                                record.assignment().attempt(),
                            )?
                        }
                        ActionTarget::Revision(_) | ActionTarget::Finding(_) => {
                            PrerequisiteEvidence::role(
                                *action,
                                *target,
                                record.assignment().attempt(),
                            )?
                        }
                    };
                    facts.owners.insert(instance.clone(), owner);
                    owner_instances.insert(owner, instance);
                }
            }
        }
        for ((action, target), records) in &effect_groups {
            for (offset, record) in records.iter().enumerate() {
                let generation = u32::try_from(offset + 1).map_err(|_| {
                    CoreError::message(
                        ErrorKind::ResourceLimit,
                        Phase::Derive,
                        "effect action-instance generation is exhausted",
                    )
                })?;
                let instance = machine_instance_key(project, *action, *target, generation);
                record_instances.insert(instance.clone());
                facts
                    .effect_instances
                    .insert(record.assignment().checkout(), instance.clone());
                insert_action_instance(&mut facts, project, *action, *target, &instance);
                insert_action_basis(
                    &mut facts,
                    project,
                    &instance,
                    *target,
                    effect_record_basis(record),
                    source_currentness_required(
                        lifecycle_source_is_current,
                        &consumed_instances,
                        &instance,
                    ),
                );
                if record.is_live() {
                    facts.action_checked_out.insert(c::action_checked_out::Row {
                        instance: instance.clone(),
                    });
                    facts.live_effect.insert(c::live_effect::Row {
                        instance: instance.clone(),
                        path: machine_revision_key(
                            project,
                            record.assignment().checkout().target(),
                            false,
                        ),
                    });
                    if action_spec(*action).is_none() {
                        facts.action_return_only.insert(c::action_return_only::Row {
                            instance: instance.clone(),
                        });
                    }
                }
                if effect_submission_semantically_accepted(record.submission()) {
                    facts.action_accepted.insert(c::action_accepted::Row {
                        instance: instance.clone(),
                    });
                    let ActionTarget::Revision(revision) = target else {
                        return Err(corrupt("effect record has a non-revision target"));
                    };
                    let owner = PrerequisiteEvidence::effect(
                        *action,
                        *revision,
                        record.assignment().checkout(),
                    )?;
                    facts.owners.insert(instance.clone(), owner);
                    owner_instances.insert(owner, instance);
                }
            }
        }

        for ((action, target), instance) in &current_instances {
            insert_action_instance(&mut facts, project, *action, *target, instance);
            let spec = action_spec(*action).ok_or_else(|| {
                corrupt("current action instance is absent from the active declaration")
            })?;
            if !spec.optional() {
                facts
                    .target_required_action
                    .insert(c::target_required_action::Row {
                        target: machine_target_key(project, *target),
                        instance: instance.clone(),
                    });
            }
            if spec.requires_resolved_findings() {
                facts.action_requires_resolved_findings.insert(
                    c::action_requires_resolved_findings::Row {
                        instance: instance.clone(),
                        project: project_key.clone(),
                    },
                );
            }
            if let ActionTarget::Revision(revision) = target
                && !target_is_nonvacuous(context, *revision)
            {
                facts.action_blocked.insert(c::action_blocked::Row {
                    instance: instance.clone(),
                    blocker: c::BlockerKey("sparse-descendants".to_owned()),
                });
            }
            if let ActionTarget::Finding(finding) = target
                && self.resolutions.contains_key(finding)
            {
                facts.action_blocked.insert(c::action_blocked::Row {
                    instance: instance.clone(),
                    blocker: c::BlockerKey("finding-already-resolved".to_owned()),
                });
            }
            if let ActionTarget::Candidate(candidate) = target {
                facts.candidate_review.insert(c::candidate_review::Row {
                    candidate: machine_candidate_key(project, *candidate),
                    instance: instance.clone(),
                });
            }
            let resolved = current_prerequisites_and_revisions(
                self,
                context,
                &current_instances,
                &facts.role_instances,
                *action,
                *target,
            );
            match resolved {
                Ok((predecessors, required_revisions)) => {
                    facts.required_revisions.insert(
                        instance.clone(),
                        required_revisions.clone().into_boxed_slice(),
                    );
                    if !record_instances.contains(instance) {
                        for predecessor in predecessors {
                            facts
                                .action_prerequisite
                                .insert(c::action_prerequisite::Row {
                                    instance: instance.clone(),
                                    predecessor,
                                });
                        }
                        insert_pending_action_basis(
                            self, &mut facts, project, context, instance, *action, *target,
                        )?;
                    }
                }
                Err(_) => {
                    facts.action_blocked.insert(c::action_blocked::Row {
                        instance: instance.clone(),
                        blocker: c::BlockerKey("incomplete-declaration-context".to_owned()),
                    });
                    if record_instances.contains(instance) {
                        facts.action_prerequisite_mismatch.insert(
                            c::action_prerequisite_mismatch::Row {
                                instance: instance.clone(),
                            },
                        );
                    }
                }
            }
        }

        let role_instance_map = facts.role_instances.clone();
        let effect_instance_map = facts.effect_instances.clone();
        project_historical_prerequisites(
            self,
            context,
            &current_instances,
            &role_instance_map,
            &effect_instance_map,
            &owner_instances,
            &mut facts,
        )?;
        project_current_targets(
            self,
            project,
            context,
            &current_targets,
            &project_key,
            &mut facts,
        );
        let mut prior_counts = BTreeMap::new();
        for (pair, records) in &role_groups {
            prior_counts.insert(*pair, records.len());
        }
        for (pair, records) in &effect_groups {
            *prior_counts.entry(*pair).or_insert(0) += records.len();
        }
        project_current_rework_findings(
            self,
            project,
            context,
            CurrentReworkProjection {
                forced: &forced_rework,
                review_blockers: &review_blockers,
                current: &current_instances,
                prior_counts: &prior_counts,
            },
            &mut facts,
        )?;
        project_resolutions(self, project, context, &findings, &mut facts)?;
        Ok(facts)
    }
}
