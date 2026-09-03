use super::assignment::validate_repository_span_contract;
use super::*;

/// Why a role attempt returned without an action result.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ReturnReason {
    Returned,
    Interrupted,
    Blocked,
    ActionRemoved,
}

/// Terminal worker disposition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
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

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerificationEvidenceWire {
    profile: VerificationProfile,
    basis: EvidenceBasis,
    identity: EvidenceIdentity,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    VerificationEvidence,
    VerificationEvidenceWire,
    "VerificationEvidence"
);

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
    repository_spans: Box<[RepositorySpanEvidence]>,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImplementationOutcomeWire {
    attempt: RoleAttemptPath,
    status: ImplementationStatus,
    verification: Option<VerificationEvidence>,
    #[serde(default)]
    repository_spans: Box<[RepositorySpanEvidence]>,
}

#[cfg(feature = "json-schema")]
crate::schema::impl_json_schema_via_wire!(
    ImplementationOutcome,
    ImplementationOutcomeWire,
    "ImplementationOutcome"
);

impl<'de> Deserialize<'de> for ImplementationOutcome {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ImplementationOutcomeWire::deserialize(deserializer)?;
        Self::with_task_repository_spans(
            wire.attempt,
            wire.status,
            wire.verification,
            wire.repository_spans.into_vec(),
        )
        .map_err(de::Error::custom)
    }
}

impl ImplementationOutcome {
    pub fn new(
        attempt: RoleAttemptPath,
        status: ImplementationStatus,
        verification: Option<VerificationEvidence>,
    ) -> Result<Self> {
        Self::with_task_repository_spans(attempt, status, verification, Vec::new())
    }

    fn with_task_repository_spans(
        attempt: RoleAttemptPath,
        status: ImplementationStatus,
        verification: Option<VerificationEvidence>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        if status == ImplementationStatus::Completed
            && verification
                .as_ref()
                .is_none_or(|evidence| evidence.profile() != VerificationProfile::Task)
        {
            return Err(invalid(
                Phase::Normalize,
                "completed implementation requires task verification evidence",
            ));
        }
        Self::with_repository_spans(attempt, status, verification, repository_spans)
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
            (ImplementationStatus::Completed, Some(_)) => {}
            (ImplementationStatus::Completed, _) => {
                return Err(invalid(
                    Phase::Normalize,
                    "completed implementation requires verification evidence",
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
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
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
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
    #[cfg(test)]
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
    #[cfg(test)]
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
    #[cfg(test)]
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
    #[cfg(test)]
    pub const fn process_cleanup(&self) -> &ProcessCleanupIdentity {
        &self.process_cleanup
    }

    #[must_use]
    #[cfg(test)]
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

#[cfg(test)]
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
        Self::from_provider(verification, version, manifests)
    }

    pub(crate) fn from_provider(
        verification: VerificationEvidence,
        version: VersionDecision,
        manifests: ManifestBasis,
    ) -> Result<Self> {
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
    #[cfg(test)]
    pub const fn version(&self) -> &VersionDecision {
        &self.version
    }

    #[must_use]
    #[cfg(test)]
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
        Self::from_provider(verification, version, manifests)
    }

    pub(crate) fn from_provider(
        verification: VerificationEvidence,
        version: VersionDecision,
        manifests: ManifestBasis,
    ) -> Result<Self> {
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
    #[cfg(test)]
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

#[cfg(test)]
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
    #[cfg(test)]
    pub(crate) const fn basis(&self) -> &EvidenceBasis {
        match self {
            Self::Finalization(value) => value.verification().basis(),
            Self::Generation(value) => value.basis(),
        }
    }
}

impl GenerationEvidence {
    #[must_use]
    #[cfg(test)]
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
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectSubmission {
    outcome: EffectOutcome,
    result: Option<EffectResult>,
    proposal: Option<SourceEffectProposal>,
    repository_spans: Box<[RepositorySpanEvidence]>,
}

impl EffectSubmission {
    #[cfg(test)]
    pub fn new(outcome: EffectOutcome, result: Option<EffectResult>) -> Result<Self> {
        Self::from_parts(outcome, result, None, Vec::new())
    }

    #[cfg(test)]
    pub fn propose(outcome: EffectOutcome, proposal: SourceEffectProposal) -> Result<Self> {
        Self::from_parts(outcome, None, Some(proposal), Vec::new())
    }

    #[cfg(test)]
    pub(crate) fn with_repository_spans(
        outcome: EffectOutcome,
        result: Option<EffectResult>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        Self::from_parts(outcome, result, None, repository_spans)
    }

    pub(in crate::lifecycle) fn from_parts(
        outcome: EffectOutcome,
        result: Option<EffectResult>,
        proposal: Option<SourceEffectProposal>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        let checkout = outcome.checkout();
        let completion_contract = match (checkout.completion_contract(), checkout.target_kind()) {
            (Some(completion_contract), Some(_)) => Some(completion_contract),
            (None, None) => {
                known_action_spec(checkout.action()).map(|spec| spec.completion_contract())
            }
            _ => {
                return Err(invalid(
                    Phase::Normalize,
                    "effect checkout contract metadata must be complete",
                ));
            }
        };
        let contract = completion_contract
            .and_then(CompletionContractReference::resolve)
            .ok_or_else(|| invalid(Phase::Normalize, "effect action is not declared"))?;
        Self::from_parts_for_contract(outcome, result, proposal, repository_spans, contract)
    }

    fn from_wire(
        outcome: EffectOutcome,
        result: Option<EffectResult>,
        proposal: Option<SourceEffectProposal>,
        repository_spans: Vec<RepositorySpanEvidence>,
    ) -> Result<Self> {
        if outcome.status() != EffectStatus::Succeeded {
            if result.is_some() || proposal.is_some() || !repository_spans.is_empty() {
                return Err(invalid(
                    Phase::Normalize,
                    "an unsuccessful external effect cannot claim evidence, a proposal, or repository spans",
                ));
            }
            return Ok(Self {
                outcome,
                result: None,
                proposal: None,
                repository_spans: Box::new([]),
            });
        }
        Self::from_parts(outcome, result, proposal, repository_spans)
    }

    pub(super) fn from_frozen_wire(
        wire: EffectSubmissionWire,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        if wire
            .outcome
            .checkout
            .contract_metadata()?
            .is_some_and(|metadata| metadata != (completion_contract, target_kind))
        {
            return Err(invalid(
                Phase::Normalize,
                "effect submission and assignment contract metadata disagree",
            ));
        }
        let contract = completion_contract.resolve().ok_or_else(|| {
            invalid_transition(
                Phase::Effect,
                "effect submission completion contract is not registered",
            )
        })?;
        let checkout = EffectCheckout::from_frozen_contract(
            wire.outcome.checkout.target,
            wire.outcome.checkout.action,
            wire.outcome.checkout.attempt,
            completion_contract,
            target_kind,
        )?;
        Self::from_parts_for_contract(
            EffectOutcome::new(checkout, wire.outcome.status),
            wire.result,
            wire.proposal,
            wire.repository_spans.into_vec(),
            contract,
        )
    }

    pub(crate) fn canonicalize_for_assignment(
        &self,
        assignment: &EffectAssignment,
    ) -> Result<Self> {
        let submitted_checkout = self.outcome.checkout();
        let assigned_checkout = assignment.checkout();
        if submitted_checkout != assigned_checkout {
            return Err(invalid(
                Phase::Effect,
                "effect submission belongs to a different checkout",
            ));
        }
        match (
            submitted_checkout.completion_contract(),
            submitted_checkout.target_kind(),
        ) {
            (Some(contract), Some(target_kind))
                if contract == assignment.completion_contract()
                    && target_kind == assignment.target_kind() => {}
            (None, None) if self.outcome.status() != EffectStatus::Succeeded => {}
            (Some(_), Some(_)) => {
                return Err(invalid(
                    Phase::Effect,
                    "effect submission and assignment contract metadata disagree",
                ));
            }
            (None, None) => {
                return Err(invalid(
                    Phase::Effect,
                    "successful effect submission lacks frozen contract metadata",
                ));
            }
            _ => {
                return Err(invalid(
                    Phase::Effect,
                    "effect submission contract metadata must be complete",
                ));
            }
        }
        let contract = assignment
            .completion_contract()
            .resolve()
            .ok_or_else(|| corrupt("effect completion contract is unsupported"))?;
        Self::from_parts_for_contract(
            EffectOutcome::new(assigned_checkout, self.outcome.status()),
            self.result.clone(),
            self.proposal.clone(),
            self.repository_spans.to_vec(),
            contract,
        )
    }

    pub(in crate::lifecycle) fn from_parts_for_contract(
        outcome: EffectOutcome,
        result: Option<EffectResult>,
        proposal: Option<SourceEffectProposal>,
        repository_spans: Vec<RepositorySpanEvidence>,
        contract: CompletionContract,
    ) -> Result<Self> {
        if outcome
            .checkout()
            .target_kind()
            .is_some_and(|target_kind| target_kind != contract.target())
        {
            return Err(invalid(
                Phase::Normalize,
                "effect submission target kind contradicts its completion contract",
            ));
        }
        match (outcome.status(), result.as_ref(), proposal.as_ref()) {
            (EffectStatus::Succeeded, Some(result), None) => {
                validate_effect_result_for_contract(contract, result)?;
            }
            (EffectStatus::Succeeded, None, Some(proposal)) => {
                validate_source_effect_proposal_for_contract(contract, proposal)?;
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
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EffectSubmissionCheckoutWire {
    target: RevisionPath,
    action: ActionKind,
    attempt: EffectAttemptNumber,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completion_contract: Option<CompletionContractReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target_kind: Option<TargetKind>,
}

impl EffectSubmissionCheckoutWire {
    fn contract_metadata(&self) -> Result<Option<(CompletionContractReference, TargetKind)>> {
        match (self.completion_contract, self.target_kind) {
            (Some(contract), Some(target_kind)) => Ok(Some((contract, target_kind))),
            (None, None) => Ok(None),
            _ => Err(invalid(
                Phase::Normalize,
                "effect checkout contract metadata must be complete",
            )),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EffectSubmissionOutcomeWire {
    checkout: EffectSubmissionCheckoutWire,
    status: EffectStatus,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EffectSubmissionWire {
    outcome: EffectSubmissionOutcomeWire,
    result: Option<EffectResult>,
    proposal: Option<SourceEffectProposal>,
    #[serde(default)]
    repository_spans: Box<[RepositorySpanEvidence]>,
}

impl Serialize for EffectSubmission {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let checkout = self.outcome.checkout();
        EffectSubmissionWire {
            outcome: EffectSubmissionOutcomeWire {
                checkout: EffectSubmissionCheckoutWire {
                    target: checkout.target(),
                    action: checkout.action(),
                    attempt: checkout.attempt(),
                    completion_contract: checkout.completion_contract(),
                    target_kind: checkout.target_kind(),
                },
                status: self.outcome.status(),
            },
            result: self.result.clone(),
            proposal: self.proposal.clone(),
            repository_spans: self.repository_spans.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for EffectSubmission {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectSubmissionWire::deserialize(deserializer)?;
        let metadata = wire
            .outcome
            .checkout
            .contract_metadata()
            .map_err(de::Error::custom)?;
        let checkout = match metadata {
            Some((contract, target_kind)) => EffectCheckout::from_frozen_contract(
                wire.outcome.checkout.target,
                wire.outcome.checkout.action,
                wire.outcome.checkout.attempt,
                contract,
                target_kind,
            ),
            None if wire.outcome.status == EffectStatus::Succeeded => EffectCheckout::new(
                wire.outcome.checkout.target,
                wire.outcome.checkout.action,
                wire.outcome.checkout.attempt,
            ),
            None => Ok(EffectCheckout::from_structural_wire(
                wire.outcome.checkout.target,
                wire.outcome.checkout.action,
                wire.outcome.checkout.attempt,
            )),
        }
        .map_err(de::Error::custom)?;
        let outcome = EffectOutcome::new(checkout, wire.outcome.status);
        match metadata {
            Some((contract, _)) if wire.outcome.status == EffectStatus::Succeeded => {
                let contract = contract.resolve().ok_or_else(|| {
                    de::Error::custom("effect submission completion contract is unsupported")
                })?;
                Self::from_parts_for_contract(
                    outcome,
                    wire.result,
                    wire.proposal,
                    wire.repository_spans.into_vec(),
                    contract,
                )
            }
            Some(_) | None => Self::from_wire(
                outcome,
                wire.result,
                wire.proposal,
                wire.repository_spans.into_vec(),
            ),
        }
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
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

impl EffectAssignment {
    #[cfg(test)]
    pub fn new(checkout: EffectCheckout, evidence: EvidencePackage) -> Result<Self> {
        let action = checkout.action();
        Self::from_frozen(checkout, action, evidence, true)
    }

    #[cfg(test)]
    pub(in crate::lifecycle) fn from_frozen(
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
        Self::from_completion_contract(
            checkout,
            action,
            evidence,
            spec.completion_contract(),
            spec.target(),
        )
    }

    pub(in crate::lifecycle) fn from_completion_contract(
        checkout: EffectCheckout,
        action: ActionKind,
        evidence: EvidencePackage,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        let contract = completion_contract.resolve().ok_or_else(|| {
            invalid_transition(
                Phase::Effect,
                "effect assignment completion contract is not registered",
            )
        })?;
        if contract.target() != target_kind {
            return Err(invalid(
                Phase::Normalize,
                "effect assignment target kind contradicts its completion contract",
            ));
        }
        if checkout.action() != action {
            return Err(invalid(
                Phase::Normalize,
                "effect checkout and frozen action disagree",
            ));
        }
        if checkout.completion_contract() != Some(completion_contract)
            || checkout.target_kind() != Some(target_kind)
        {
            return Err(invalid(
                Phase::Normalize,
                "effect checkout and assignment contract metadata disagree",
            ));
        }
        if contract.executor() != crate::ExecutorKind::ExternalEffect {
            return Err(invalid(
                Phase::Normalize,
                "the effect does not match an external-effect action",
            ));
        }
        validate_target(target_kind, ActionTarget::Revision(checkout.target()))?;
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
        validate_repository_span_contract(
            &evidence,
            contract.executor(),
            contract.basis_transition(),
        )?;
        Ok(Self {
            checkout,
            action,
            evidence,
            outcome: EffectOutcomeKind::from_artifact(contract.artifact()).ok_or_else(|| {
                invalid(
                    Phase::Normalize,
                    "the declared action does not accept an external-effect outcome",
                )
            })?,
            completion_contract,
            target_kind,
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

    pub(crate) const fn completion_contract(&self) -> CompletionContractReference {
        self.completion_contract
    }

    pub(in crate::lifecycle) const fn target_kind(&self) -> TargetKind {
        self.target_kind
    }

    pub(crate) fn contract_is_current(&self) -> bool {
        known_action_spec(self.action).is_some_and(|spec| {
            spec.active()
                && spec.completion_contract() == self.completion_contract
                && spec.target() == self.target_kind
        })
    }

    /// Operational Git bases are stored in a private persistence sidecar and
    /// deliberately omitted from the public assignment wire.
    #[must_use]
    pub(crate) fn repository_spans(&self) -> &[RepositorySpanBasis] {
        self.evidence.repository_spans()
    }

    pub(in crate::lifecycle) fn with_repository_spans_for_contract(
        self,
        repository_spans: Vec<RepositorySpanBasis>,
        completion_contract: CompletionContractReference,
        target_kind: TargetKind,
    ) -> Result<Self> {
        Self::from_completion_contract(
            self.checkout,
            self.action,
            self.evidence.with_repository_spans(repository_spans)?,
            completion_contract,
            target_kind,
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
    pub(in crate::lifecycle) fn from_artifact(artifact: ArtifactClassification) -> Option<Self> {
        match artifact {
            ArtifactClassification::Verification => Some(Self::Verification),
            ArtifactClassification::Publication => Some(Self::Publication),
            ArtifactClassification::Cleanup => Some(Self::Cleanup),
            ArtifactClassification::Finalization => Some(Self::Finalization),
            ArtifactClassification::Generation => Some(Self::Generation),
            ArtifactClassification::None => None,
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
    completion_contract: CompletionContractReference,
    target_kind: TargetKind,
}

impl<'de> Deserialize<'de> for EffectAssignment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = EffectAssignmentWire::deserialize(deserializer)?;
        if wire.checkout.completion_contract() != Some(wire.completion_contract)
            || wire.checkout.target_kind() != Some(wire.target_kind)
        {
            return Err(de::Error::custom(
                "effect checkout and assignment contract metadata disagree",
            ));
        }
        let checkout = EffectCheckout::from_frozen_contract(
            wire.checkout.target(),
            wire.checkout.action(),
            wire.checkout.attempt(),
            wire.completion_contract,
            wire.target_kind,
        )
        .map_err(de::Error::custom)?;
        let value = Self::from_completion_contract(
            checkout,
            wire.action,
            wire.evidence,
            wire.completion_contract,
            wire.target_kind,
        )
        .map_err(de::Error::custom)?;
        if value.action != wire.action || value.outcome != wire.outcome {
            return Err(de::Error::custom("noncanonical external-effect contract"));
        }
        Ok(value)
    }
}

pub(in crate::lifecycle) fn validate_effect_result_for_contract(
    contract: CompletionContract,
    result: &EffectResult,
) -> Result<()> {
    let actual = match result {
        EffectResult::Verification(_) => ArtifactClassification::Verification,
        EffectResult::Publication(_) => ArtifactClassification::Publication,
        EffectResult::Cleanup(_) => ArtifactClassification::Cleanup,
        EffectResult::Finalization(_) => ArtifactClassification::Finalization,
        EffectResult::Generation(_) => ArtifactClassification::Generation,
    };
    if contract.artifact() != actual {
        return Err(invalid(
            Phase::Normalize,
            "effect evidence does not match the declared artifact contract",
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
        let declared = contract.verification();
        if verification.profile() != declared {
            return Err(invalid(
                Phase::Normalize,
                "verification evidence uses the wrong declared gate profile",
            ));
        }
    }
    Ok(())
}

pub(in crate::lifecycle) fn validate_source_effect_proposal_for_contract(
    contract: CompletionContract,
    proposal: &SourceEffectProposal,
) -> Result<()> {
    if contract.basis_transition() != BasisTransitionPolicy::ExternalSource {
        return Err(invalid(
            Phase::Normalize,
            "read-only external effect cannot carry a source proposal",
        ));
    }
    let actual = match proposal {
        SourceEffectProposal::Finalization(value) => {
            if value.verification().profile() != contract.verification() {
                return Err(invalid(
                    Phase::Normalize,
                    "finalization proposal uses the wrong declared gate profile",
                ));
            }
            SourcePayloadCapability::Finalization
        }
        SourceEffectProposal::Generation(_) => SourcePayloadCapability::Generation,
    };
    if actual != contract.source_payload() {
        return Err(invalid(
            Phase::Normalize,
            "source proposal does not match the declared outcome contract",
        ));
    }
    Ok(())
}
