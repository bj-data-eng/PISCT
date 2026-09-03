//! Closed completion-provider contracts selected by workflow actions.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{
    ArchitecturalChangeKind, AttestationContractRevision, AttestationObservationPolicy,
    AttestationPrompt, AttestationReceipt, CoreError, EffectResult, EffectSubmission, ErrorKind,
    Finding, FindingReference, GuidanceId, HostCapabilityId, ImplementationStatus, Phase,
    ReviewDecision, RoleSubmission,
    model::{ExecutorKind, VerificationProfile},
};

use super::TargetKind;

/// The positive revision of one immutable completion contract.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct CompletionContractRevision(NonZeroU32);

impl CompletionContractRevision {
    pub const INITIAL: Self = Self(NonZeroU32::MIN);

    pub fn new(value: u32) -> Result<Self, CoreError> {
        NonZeroU32::new(value).map_or_else(
            || {
                Err(CoreError::message(
                    ErrorKind::InvalidInput,
                    Phase::Normalize,
                    "completion contract revision must be positive",
                ))
            },
            |value| Ok(Self(value)),
        )
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    const fn declared(value: u32) -> Self {
        match NonZeroU32::new(value) {
            Some(value) => Self(value),
            None => panic!("declared completion contract revisions must be positive"),
        }
    }
}

/// The closed role profile selected by a completion provider.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ProfileId {
    None,
    Worker,
    PlanningReviewer,
    TaskReviewer,
    HolisticReviewer,
    ArchitecturalReviewer,
    Adjudicator,
}

impl ProfileId {
    pub(crate) const fn canonical_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Worker => "pisct-worker",
            Self::PlanningReviewer => "pisct-planning-reviewer",
            Self::TaskReviewer => "pisct-task-reviewer",
            Self::HolisticReviewer => "pisct-holistic-reviewer",
            Self::ArchitecturalReviewer => "pisct-architectural-reviewer",
            Self::Adjudicator => "pisct-adjudicator",
        }
    }
}

/// The shape of the result accepted by a completion provider.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum OutcomePolicy {
    Implementation,
    Review,
    Verification,
    Publication,
    Cleanup,
    Finalization,
    Generation,
    ArchitecturalReview,
    Adjudication,
    Attestation,
}

/// Immutable yes/no interaction owned by an attestation completion provider.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AttestationDefinition {
    guidance: GuidanceId,
    question: &'static str,
    revision: AttestationContractRevision,
    observation: AttestationObservationPolicy,
}

impl AttestationDefinition {
    pub(crate) const fn new(
        guidance: GuidanceId,
        question: &'static str,
        revision: AttestationContractRevision,
        observation: AttestationObservationPolicy,
    ) -> Self {
        Self {
            guidance,
            question,
            revision,
            observation,
        }
    }

    pub(crate) fn prompt(
        self,
        action: crate::ActionKind,
        target: crate::ActionTarget,
    ) -> Result<AttestationPrompt, CoreError> {
        AttestationPrompt::new(
            action,
            target,
            self.guidance,
            self.question,
            self.revision,
            self.observation,
        )
    }

    pub(crate) const fn revision(self) -> AttestationContractRevision {
        self.revision
    }

    pub(crate) const fn guidance(self) -> GuidanceId {
        self.guidance
    }
}

/// Which authoritative source component a successful completion may advance.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum BasisTransitionPolicy {
    ReadOnly,
    ImplementationSource,
    ExternalSource,
}

/// Which frozen evidence family a completion provider assigns.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum AssignmentBasisMode {
    CandidatePackage,
    Lifecycle,
    SourceReview,
}

/// Typed caller proposal a source-changing provider can accept.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[allow(dead_code)]
pub(crate) enum SourcePayloadCapability {
    None,
    Verification,
    Publication,
    Cleanup,
    Finalization,
    Generation,
}

/// The finding shape a provider can project from one typed completion.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum FindingCapability {
    None,
    Review,
    ArchitecturalReview,
    Adjudication,
}

/// Provider-neutral classification of a completion-owned artifact.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ArtifactClassification {
    None,
    Verification,
    Publication,
    Cleanup,
    Finalization,
    Generation,
}

/// Exact completion artifact which must be supplied by one declared prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ArtifactRequirement {
    None,
    Exact(ArtifactClassification),
}

/// One provider-normalized immutable finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompletionFindingClaim {
    reference: FindingReference,
    finding: Finding,
    architectural_change_kind: Option<ArchitecturalChangeKind>,
}

impl CompletionFindingClaim {
    pub(crate) const fn reference(&self) -> FindingReference {
        self.reference
    }

    pub(crate) const fn finding(&self) -> &Finding {
        &self.finding
    }

    pub(crate) const fn architectural_change_kind(&self) -> Option<ArchitecturalChangeKind> {
        self.architectural_change_kind
    }
}

/// Provider-neutral disposition of one exact prior finding.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum CompletionFindingDisposition {
    Uphold(FindingReference),
    Dismiss(FindingReference),
}

/// Canonical claims projected by the frozen completion provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompletionClaims {
    accepted: bool,
    candidate_review: Option<ReviewDecision>,
    findings: Box<[CompletionFindingClaim]>,
    finding_disposition: Option<CompletionFindingDisposition>,
    source_transition: BasisTransitionPolicy,
    artifact: ArtifactClassification,
    classifies_version: bool,
}

impl CompletionClaims {
    pub(crate) const fn accepted(&self) -> bool {
        self.accepted
    }

    pub(crate) const fn candidate_review(&self) -> Option<&ReviewDecision> {
        self.candidate_review.as_ref()
    }

    pub(crate) fn findings(&self) -> &[CompletionFindingClaim] {
        &self.findings
    }

    pub(crate) const fn finding_disposition(&self) -> Option<CompletionFindingDisposition> {
        self.finding_disposition
    }

    pub(crate) const fn source_transition(&self) -> BasisTransitionPolicy {
        self.source_transition
    }

    pub(crate) const fn artifact(&self) -> ArtifactClassification {
        self.artifact
    }

    pub(crate) const fn classifies_version(&self) -> bool {
        self.classifies_version
    }
}

/// Borrowed closed completion payload accepted by the sealed registry.
#[derive(Clone, Copy)]
pub(crate) enum CompletionSubmission<'a> {
    Role(&'a RoleSubmission),
    ManagedEffect(&'a EffectSubmission),
    Attestation(&'a AttestationReceipt),
}

/// One complete interaction and result contract selected by a workflow action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CompletionContract {
    target: TargetKind,
    executor: ExecutorKind,
    outcome: OutcomePolicy,
    verification: VerificationProfile,
    profile: ProfileId,
    basis_transition: BasisTransitionPolicy,
    source_payload: SourcePayloadCapability,
    assignment_basis: AssignmentBasisMode,
    finding_capability: FindingCapability,
    candidate_review: bool,
    artifact: ArtifactClassification,
    artifact_requirement: ArtifactRequirement,
    classifies_version: bool,
    attestation: Option<AttestationDefinition>,
}

impl CompletionContract {
    // This is the single compile-time declaration boundary for every
    // independent completion-contract axis; grouping the arguments would add
    // nested policy records without reducing the declaration's semantics.
    #[allow(clippy::too_many_arguments)]
    const fn new(
        target: TargetKind,
        executor: ExecutorKind,
        outcome: OutcomePolicy,
        verification: VerificationProfile,
        profile: ProfileId,
        basis_transition: BasisTransitionPolicy,
        source_payload: SourcePayloadCapability,
        assignment_basis: AssignmentBasisMode,
        finding_capability: FindingCapability,
        candidate_review: bool,
        artifact: ArtifactClassification,
        artifact_requirement: ArtifactRequirement,
        classifies_version: bool,
        attestation: Option<AttestationDefinition>,
    ) -> Self {
        Self {
            target,
            executor,
            outcome,
            verification,
            profile,
            basis_transition,
            source_payload,
            assignment_basis,
            finding_capability,
            candidate_review,
            artifact,
            artifact_requirement,
            classifies_version,
            attestation,
        }
    }

    pub(crate) const fn target(self) -> TargetKind {
        self.target
    }

    pub(crate) const fn executor(self) -> ExecutorKind {
        self.executor
    }

    pub(crate) const fn outcome(self) -> OutcomePolicy {
        self.outcome
    }

    pub(crate) const fn verification(self) -> VerificationProfile {
        self.verification
    }

    pub(crate) const fn profile(self) -> ProfileId {
        self.profile
    }

    pub(crate) const fn basis_transition(self) -> BasisTransitionPolicy {
        self.basis_transition
    }

    pub(crate) const fn source_payload(self) -> SourcePayloadCapability {
        self.source_payload
    }

    pub(crate) const fn assignment_basis(self) -> AssignmentBasisMode {
        self.assignment_basis
    }

    pub(crate) const fn finding_capability(self) -> FindingCapability {
        self.finding_capability
    }

    pub(crate) const fn candidate_review(self) -> bool {
        self.candidate_review
    }

    pub(crate) const fn artifact(self) -> ArtifactClassification {
        self.artifact
    }

    pub(crate) const fn artifact_requirement(self) -> ArtifactRequirement {
        self.artifact_requirement
    }

    pub(crate) const fn classifies_version(self) -> bool {
        self.classifies_version
    }

    pub(crate) const fn attestation(self) -> Option<AttestationDefinition> {
        self.attestation
    }

    pub(crate) const fn host_capability(self) -> Option<HostCapabilityId> {
        if self.attestation.is_some() {
            Some(HostCapabilityId::Attestation)
        } else if self.executor.role().is_some() {
            Some(HostCapabilityId::Role)
        } else {
            None
        }
    }

    pub(crate) fn validate_artifact_chain<'a>(
        self,
        submission: &EffectSubmission,
        prerequisites: impl Iterator<Item = &'a EffectResult>,
    ) -> Result<(), CoreError> {
        let Some(result) = submission.result() else {
            return Ok(());
        };
        match self.artifact_requirement {
            ArtifactRequirement::None => Ok(()),
            ArtifactRequirement::Exact(ArtifactClassification::Publication) => {
                let publications = prerequisites
                    .filter_map(|result| match result {
                        EffectResult::Publication(value) => Some(value),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let EffectResult::Cleanup(cleanup) = result else {
                    return Err(artifact_chain_error(
                        "publication artifact requirement belongs to a non-cleanup result",
                    ));
                };
                if publications.len() == 1 && publications[0].artifact() == cleanup.publication() {
                    Ok(())
                } else {
                    Err(artifact_chain_error(
                        "cleanup evidence does not bind the exact publication artifact",
                    ))
                }
            }
            ArtifactRequirement::Exact(ArtifactClassification::Generation) => {
                let generations = prerequisites
                    .filter_map(|result| match result {
                        EffectResult::Generation(value) => Some(value),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let EffectResult::Publication(publication) = result else {
                    return Err(artifact_chain_error(
                        "generation artifact requirement belongs to a non-publication result",
                    ));
                };
                if generations.len() == 1 && generations[0].snapshot() == publication.artifact() {
                    Ok(())
                } else {
                    Err(artifact_chain_error(
                        "project publication does not bind the exact generated snapshot",
                    ))
                }
            }
            ArtifactRequirement::Exact(
                ArtifactClassification::None
                | ArtifactClassification::Verification
                | ArtifactClassification::Cleanup
                | ArtifactClassification::Finalization,
            ) => Err(artifact_chain_error(
                "completion provider declares an unsupported artifact requirement",
            )),
        }
    }
}

fn artifact_chain_error(message: &'static str) -> CoreError {
    CoreError::message(ErrorKind::InvalidInput, Phase::Effect, message)
}

/// Why a completion-provider contract is internally contradictory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CompletionContractError {
    Executor,
    Profile,
    Verification,
    BasisTransition,
    SourcePayload,
    AssignmentBasis,
    FindingCapability,
    CandidateReview,
    Artifact,
    ArtifactRequirement,
    Attestation,
}

mod sealed {
    pub(super) trait Sealed {}
}

/// Compile-time boundary implemented only by providers in this registry.
trait CompletionProvider: sealed::Sealed {
    const CONTRACT: CompletionContract;

    fn project(submission: CompletionSubmission<'_>) -> Result<CompletionClaims, CoreError> {
        project_completion_claims(Self::CONTRACT, submission)
    }
}

const fn provider_contract<Provider: CompletionProvider>() -> CompletionContract {
    Provider::CONTRACT
}

macro_rules! completion_registry {
    (
        $(
            $id:ident {
                current: $current:literal,
                versions: [$(
                    $revision:literal => $provider:ident {
                        target: $target:ident,
                        executor: $executor:ident,
                        outcome: $outcome:ident,
                        verification: $verification:ident,
                        profile: $profile:ident,
                        basis_transition: $basis_transition:ident,
                        source_payload: $source_payload:ident,
                        assignment_basis: $assignment_basis:ident,
                        finding_capability: $finding_capability:ident,
                        candidate_review: $candidate_review:literal,
                        artifact: $artifact:ident,
                        artifact_requirement: $artifact_requirement:expr,
                        classifies_version: $classifies_version:literal,
                        attestation: $attestation:expr,
                    }
                ),+ $(,)?],
            }
        ),* $(,)?
    ) => {
        /// Stable compile-time identities for registered completion providers.
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum CompletionContractId {
            $($id,)*
        }

        /// Frozen identity and revision of one registered completion contract.
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
        #[serde(deny_unknown_fields)]
        pub(crate) struct CompletionContractReference {
            id: CompletionContractId,
            revision: CompletionContractRevision,
        }

        impl CompletionContractReference {
            pub(crate) const fn current(id: CompletionContractId) -> Self {
                Self {
                    id,
                    revision: current_completion_contract_revision(id),
                }
            }

            pub(crate) const fn id(self) -> CompletionContractId {
                self.id
            }

            pub(crate) const fn revision(self) -> CompletionContractRevision {
                self.revision
            }

            pub(crate) const fn resolve(self) -> Option<CompletionContract> {
                match (self.id(), self.revision().get()) {
                    $($(
                        (CompletionContractId::$id, $revision) => {
                            Some(provider_contract::<$provider>())
                        }
                    )+)*
                    _ => None,
                }
            }

            pub(crate) fn project(
                self,
                submission: CompletionSubmission<'_>,
            ) -> Result<CompletionClaims, CoreError> {
                match (self.id(), self.revision().get()) {
                    $($(
                        (CompletionContractId::$id, $revision) => {
                            <$provider as CompletionProvider>::project(submission)
                        }
                    )+)*
                    _ => Err(CoreError::message(
                        ErrorKind::CorruptState,
                        Phase::Decode,
                        "completion names an unsupported provider revision",
                    )),
                }
            }
        }

        $($(
            struct $provider;

            impl sealed::Sealed for $provider {}

            impl CompletionProvider for $provider {
                const CONTRACT: CompletionContract = CompletionContract::new(
                    TargetKind::$target,
                    ExecutorKind::$executor,
                    OutcomePolicy::$outcome,
                    VerificationProfile::$verification,
                    ProfileId::$profile,
                    BasisTransitionPolicy::$basis_transition,
                    SourcePayloadCapability::$source_payload,
                    AssignmentBasisMode::$assignment_basis,
                    FindingCapability::$finding_capability,
                    $candidate_review,
                    ArtifactClassification::$artifact,
                    $artifact_requirement,
                    $classifies_version,
                    $attestation,
                );
            }
        )+)*

        const fn current_completion_contract_revision(
            id: CompletionContractId,
        ) -> CompletionContractRevision {
            match id {
                $(
                    CompletionContractId::$id => CompletionContractRevision::declared($current),
                )*
            }
        }

        /// Resolves one provider through exhaustive monomorphized dispatch.
        pub(super) const fn completion_contract(
            id: CompletionContractId,
        ) -> CompletionContract {
            match CompletionContractReference::current(id).resolve() {
                Some(contract) => contract,
                None => panic!("current completion contract revision is not registered"),
            }
        }

        const _: () = {
            $($(
                match validate_completion_contract(provider_contract::<$provider>()) {
                    Ok(()) => (),
                    Err(CompletionContractError::Executor) => {
                        panic!(concat!(stringify!($id), " has an invalid executor policy"))
                    }
                    Err(CompletionContractError::Profile) => {
                        panic!(concat!(stringify!($id), " has an invalid profile policy"))
                    }
                    Err(CompletionContractError::Verification) => {
                        panic!(concat!(stringify!($id), " has an invalid verification policy"))
                    }
                    Err(CompletionContractError::BasisTransition) => {
                        panic!(concat!(stringify!($id), " has an invalid source policy"))
                    }
                    Err(CompletionContractError::SourcePayload) => {
                        panic!(concat!(stringify!($id), " has an invalid source payload"))
                    }
                    Err(CompletionContractError::AssignmentBasis) => {
                        panic!(concat!(stringify!($id), " has an invalid assignment policy"))
                    }
                    Err(CompletionContractError::FindingCapability) => {
                        panic!(concat!(stringify!($id), " has an invalid finding capability"))
                    }
                    Err(CompletionContractError::CandidateReview) => {
                        panic!(concat!(stringify!($id), " has an invalid candidate-review capability"))
                    }
                    Err(CompletionContractError::Artifact) => {
                        panic!(concat!(stringify!($id), " has an invalid artifact capability"))
                    }
                    Err(CompletionContractError::ArtifactRequirement) => {
                        panic!(concat!(stringify!($id), " has an invalid artifact requirement"))
                    }
                    Err(CompletionContractError::Attestation) => {
                        panic!(concat!(stringify!($id), " has an invalid attestation contract"))
                    }
                }
            )+)*
            $(
                let revisions = &[$($revision),+];
                let mut index = 0;
                while index < revisions.len() {
                    if revisions[index] == 0 {
                        panic!(concat!(stringify!($id), " has a zero contract revision"));
                    }
                    if index > 0 && revisions[index - 1] >= revisions[index] {
                        panic!(concat!(stringify!($id), " contract revisions are not ordered"));
                    }
                    index += 1;
                }
                if revisions[revisions.len() - 1] != $current {
                    panic!(concat!(
                        stringify!($id),
                        " current contract revision is not the greatest registered revision"
                    ));
                }
            )*
        };
    };
}

completion_registry! {
    RetiredPlanningReview {
        current: 1,
        versions: [1 => RetiredPlanningReviewProviderV1 {
            target: Candidate,
            executor: Reviewer,
            outcome: Review,
            verification: None,
            profile: PlanningReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: CandidatePackage,
            finding_capability: Review,
            candidate_review: true,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    PlanningReview {
        current: 1,
        versions: [1 => PlanningReviewProviderV1 {
            target: Candidate,
            executor: Reviewer,
            outcome: Review,
            verification: None,
            profile: PlanningReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: CandidatePackage,
            finding_capability: Review,
            candidate_review: true,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    TaskImplementation {
        current: 1,
        versions: [1 => TaskImplementationProviderV1 {
            target: Task,
            executor: Worker,
            outcome: Implementation,
            verification: Task,
            profile: Worker,
            basis_transition: ImplementationSource,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    TaskReview {
        current: 1,
        versions: [1 => TaskReviewProviderV1 {
            target: Task,
            executor: Reviewer,
            outcome: Review,
            verification: Task,
            profile: TaskReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: Review,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    ManagedCycleVerification {
        current: 1,
        versions: [1 => ManagedCycleVerificationProviderV1 {
            target: Cycle,
            executor: ExternalEffect,
            outcome: Verification,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Verification,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    CycleVerificationAttestation {
        current: 1,
        versions: [1 => CycleVerificationAttestationProviderV1 {
            target: Cycle,
            executor: Coordinator,
            outcome: Attestation,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Workflow,
                "Have the affected unit tests and necessary focused integration tests completed successfully?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::RequireUnchanged,
            )),
        }],
    },
    CycleReview {
        current: 1,
        versions: [1 => CycleReviewProviderV1 {
            target: Cycle,
            executor: Reviewer,
            outcome: Review,
            verification: Cycle,
            profile: HolisticReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: Review,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    ManagedCyclePublication {
        current: 1,
        versions: [1 => ManagedCyclePublicationProviderV1 {
            target: Cycle,
            executor: ExternalEffect,
            outcome: Publication,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Publication,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    CyclePublicationAttestation {
        current: 1,
        versions: [1 => CyclePublicationAttestationProviderV1 {
            target: Cycle,
            executor: Coordinator,
            outcome: Attestation,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Workflow,
                "Has the cycle been published and its remote state read back successfully?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::RequireUnchanged,
            )),
        }],
    },
    ManagedCycleCleanup {
        current: 1,
        versions: [1 => ManagedCycleCleanupProviderV1 {
            target: Cycle,
            executor: ExternalEffect,
            outcome: Cleanup,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Cleanup,
            artifact_requirement: ArtifactRequirement::Exact(ArtifactClassification::Publication),
            classifies_version: false,
            attestation: None,
        }],
    },
    CycleCleanupAttestation {
        current: 1,
        versions: [1 => CycleCleanupAttestationProviderV1 {
            target: Cycle,
            executor: Coordinator,
            outcome: Attestation,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Workflow,
                "Have role-owned processes been closed and applicable cargo clean completed successfully?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::RequireUnchanged,
            )),
        }],
    },
    ManagedInitiativeVerification {
        current: 1,
        versions: [1 => ManagedInitiativeVerificationProviderV1 {
            target: Initiative,
            executor: ExternalEffect,
            outcome: Verification,
            verification: Initiative,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Verification,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    InitiativeVerificationAttestation {
        current: 1,
        versions: [1 => InitiativeVerificationAttestationProviderV1 {
            target: Initiative,
            executor: Coordinator,
            outcome: Attestation,
            verification: Initiative,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Workflow,
                "Has the complete repository gate completed successfully for this initiative?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::RequireUnchanged,
            )),
        }],
    },
    InitiativeReview {
        current: 1,
        versions: [1 => InitiativeReviewProviderV1 {
            target: Initiative,
            executor: Reviewer,
            outcome: Review,
            verification: Initiative,
            profile: HolisticReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: Review,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    ArchitecturalReview {
        current: 1,
        versions: [1 => ArchitecturalReviewProviderV1 {
            target: Initiative,
            executor: Reviewer,
            outcome: ArchitecturalReview,
            verification: None,
            profile: ArchitecturalReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: ArchitecturalReview,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    ManagedProjectFinalization {
        current: 1,
        versions: [1 => ManagedProjectFinalizationProviderV1 {
            target: Project,
            executor: ExternalEffect,
            outcome: Finalization,
            verification: Project,
            profile: None,
            basis_transition: ExternalSource,
            source_payload: Finalization,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Finalization,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: true,
            attestation: None,
        }],
    },
    ProjectFinalizationAttestation {
        current: 1,
        versions: [1 => ProjectFinalizationAttestationProviderV1 {
            target: Project,
            executor: Coordinator,
            outcome: Attestation,
            verification: Project,
            profile: None,
            basis_transition: ExternalSource,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Versioning,
                "Have project finalization and the source-backed SemVer decision been completed?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::ReconcileDeclaredScopes,
            )),
        }],
    },
    ProjectReview {
        current: 1,
        versions: [1 => ProjectReviewProviderV1 {
            target: Project,
            executor: Reviewer,
            outcome: Review,
            verification: Project,
            profile: HolisticReviewer,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: Review,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    ManagedPlanGeneration {
        current: 1,
        versions: [1 => ManagedPlanGenerationProviderV1 {
            target: Project,
            executor: ExternalEffect,
            outcome: Generation,
            verification: Project,
            profile: None,
            basis_transition: ExternalSource,
            source_payload: Generation,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Generation,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
    PlanGenerationAttestation {
        current: 1,
        versions: [1 => PlanGenerationAttestationProviderV1 {
            target: Project,
            executor: Coordinator,
            outcome: Attestation,
            verification: Project,
            profile: None,
            basis_transition: ExternalSource,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Workflow,
                "Has the accepted project plan been generated and checked successfully?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::ReconcileDeclaredScopes,
            )),
        }],
    },
    ManagedProjectPublication {
        current: 1,
        versions: [1 => ManagedProjectPublicationProviderV1 {
            target: Project,
            executor: ExternalEffect,
            outcome: Publication,
            verification: Project,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: Publication,
            artifact_requirement: ArtifactRequirement::Exact(ArtifactClassification::Generation),
            classifies_version: false,
            attestation: None,
        }],
    },
    ProjectPublicationAttestation {
        current: 1,
        versions: [1 => ProjectPublicationAttestationProviderV1 {
            target: Project,
            executor: Coordinator,
            outcome: Attestation,
            verification: Project,
            profile: None,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: Lifecycle,
            finding_capability: None,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: Some(AttestationDefinition::new(
                GuidanceId::Workflow,
                "Has the project been published and its remote state read back successfully?",
                AttestationContractRevision::INITIAL,
                AttestationObservationPolicy::RequireUnchanged,
            )),
        }],
    },
    Adjudication {
        current: 1,
        versions: [1 => AdjudicationProviderV1 {
            target: Finding,
            executor: Reviewer,
            outcome: Adjudication,
            verification: None,
            profile: Adjudicator,
            basis_transition: ReadOnly,
            source_payload: None,
            assignment_basis: SourceReview,
            finding_capability: Adjudication,
            candidate_review: false,
            artifact: None,
            artifact_requirement: ArtifactRequirement::None,
            classifies_version: false,
            attestation: None,
        }],
    },
}

pub(super) const fn validate_completion_contract(
    contract: CompletionContract,
) -> Result<(), CompletionContractError> {
    if !is_executor_valid(contract) {
        return Err(CompletionContractError::Executor);
    }
    if !is_profile_valid(contract) {
        return Err(CompletionContractError::Profile);
    }
    if !is_verification_valid(contract) {
        return Err(CompletionContractError::Verification);
    }
    if !is_basis_transition_valid(contract) {
        return Err(CompletionContractError::BasisTransition);
    }
    if !is_source_payload_valid(contract) {
        return Err(CompletionContractError::SourcePayload);
    }
    if !is_assignment_basis_valid(contract) {
        return Err(CompletionContractError::AssignmentBasis);
    }
    if !is_finding_capability_valid(contract) {
        return Err(CompletionContractError::FindingCapability);
    }
    if !is_candidate_review_valid(contract) {
        return Err(CompletionContractError::CandidateReview);
    }
    if !is_artifact_valid(contract) {
        return Err(CompletionContractError::Artifact);
    }
    if !is_artifact_requirement_valid(contract) {
        return Err(CompletionContractError::ArtifactRequirement);
    }
    if !is_attestation_valid(contract) {
        return Err(CompletionContractError::Attestation);
    }
    Ok(())
}

fn project_completion_claims(
    contract: CompletionContract,
    submission: CompletionSubmission<'_>,
) -> Result<CompletionClaims, CoreError> {
    fn mismatch() -> CoreError {
        CoreError::message(
            ErrorKind::CorruptState,
            Phase::Decode,
            "completion payload contradicts its frozen provider",
        )
    }

    let mut accepted = false;
    let mut candidate_review = None;
    let mut findings = Vec::new();
    let mut finding_disposition = None;
    match submission {
        CompletionSubmission::Role(RoleSubmission::Returned(_))
            if contract.executor.role().is_some() => {}
        CompletionSubmission::Role(RoleSubmission::Implementation(outcome))
            if matches!(contract.outcome, OutcomePolicy::Implementation) =>
        {
            if outcome.status() == ImplementationStatus::Completed
                && outcome
                    .verification()
                    .is_none_or(|evidence| evidence.profile() != contract.verification())
            {
                return Err(mismatch());
            }
            accepted = outcome.status() == ImplementationStatus::Completed;
        }
        CompletionSubmission::Role(RoleSubmission::Review(decision))
            if matches!(contract.outcome, OutcomePolicy::Review) =>
        {
            accepted = decision.verdict() == crate::ReviewVerdict::Accepted;
            if contract.candidate_review {
                candidate_review = Some(decision.clone());
            }
            findings.extend(decision.findings().iter().map(|finding| {
                CompletionFindingClaim {
                    reference: FindingReference::new(decision.attempt(), finding.number())
                        .expect("review decisions have canonical reviewer attempts"),
                    finding: finding.clone(),
                    architectural_change_kind: None,
                }
            }));
        }
        CompletionSubmission::Role(RoleSubmission::ArchitecturalReview(decision))
            if matches!(contract.outcome, OutcomePolicy::ArchitecturalReview) =>
        {
            accepted = matches!(
                decision.verdict(),
                crate::ArchitecturalReviewVerdict::Clean
                    | crate::ArchitecturalReviewVerdict::Report
                    | crate::ArchitecturalReviewVerdict::ReportWithEscalations
            );
            findings.extend(decision.findings().iter().map(|finding| {
                CompletionFindingClaim {
                    reference: FindingReference::new(
                        decision.attempt(),
                        finding.finding().number(),
                    )
                    .expect("architectural-review decisions have canonical reviewer attempts"),
                    finding: finding.finding().clone(),
                    architectural_change_kind: Some(finding.change_kind()),
                }
            }));
        }
        CompletionSubmission::Role(RoleSubmission::Adjudication(decision))
            if matches!(contract.outcome, OutcomePolicy::Adjudication) =>
        {
            accepted = true;
            finding_disposition = Some(match decision.verdict() {
                crate::AdjudicationVerdict::Uphold => {
                    CompletionFindingDisposition::Uphold(decision.finding())
                }
                crate::AdjudicationVerdict::Dismiss => {
                    CompletionFindingDisposition::Dismiss(decision.finding())
                }
            });
        }
        CompletionSubmission::ManagedEffect(submission)
            if matches!(contract.executor, ExecutorKind::ExternalEffect) =>
        {
            accepted = submission.outcome().status() == crate::EffectStatus::Succeeded;
        }
        CompletionSubmission::Attestation(receipt)
            if matches!(contract.outcome, OutcomePolicy::Attestation)
                && contract.attestation.is_some_and(|definition| {
                    definition.revision() == receipt.contract_revision()
                }) =>
        {
            accepted = true;
        }
        CompletionSubmission::Role(
            RoleSubmission::Implementation(_)
            | RoleSubmission::Review(_)
            | RoleSubmission::ArchitecturalReview(_)
            | RoleSubmission::Adjudication(_),
        )
        | CompletionSubmission::Role(RoleSubmission::Returned(_))
        | CompletionSubmission::ManagedEffect(_)
        | CompletionSubmission::Attestation(_) => return Err(mismatch()),
    }

    Ok(CompletionClaims {
        accepted,
        candidate_review,
        findings: findings.into_boxed_slice(),
        finding_disposition,
        source_transition: if accepted {
            contract.basis_transition
        } else {
            BasisTransitionPolicy::ReadOnly
        },
        artifact: if accepted {
            contract.artifact()
        } else {
            ArtifactClassification::None
        },
        classifies_version: accepted && contract.classifies_version(),
    })
}

const fn is_profile_valid(contract: CompletionContract) -> bool {
    match contract.profile {
        ProfileId::None => matches!(
            contract.executor,
            ExecutorKind::ExternalEffect | ExecutorKind::Coordinator
        ),
        ProfileId::Worker => matches!(contract.executor, ExecutorKind::Worker),
        ProfileId::PlanningReviewer
        | ProfileId::TaskReviewer
        | ProfileId::HolisticReviewer
        | ProfileId::ArchitecturalReviewer
        | ProfileId::Adjudicator => matches!(contract.executor, ExecutorKind::Reviewer),
    }
}

const fn is_executor_valid(contract: CompletionContract) -> bool {
    match contract.executor {
        ExecutorKind::Worker => matches!(contract.outcome, OutcomePolicy::Implementation),
        ExecutorKind::Reviewer => matches!(
            contract.outcome,
            OutcomePolicy::Review
                | OutcomePolicy::ArchitecturalReview
                | OutcomePolicy::Adjudication
        ),
        ExecutorKind::ExternalEffect => matches!(
            contract.outcome,
            OutcomePolicy::Verification
                | OutcomePolicy::Publication
                | OutcomePolicy::Cleanup
                | OutcomePolicy::Finalization
                | OutcomePolicy::Generation
        ),
        ExecutorKind::Coordinator => matches!(contract.outcome, OutcomePolicy::Attestation),
    }
}

const fn is_verification_valid(contract: CompletionContract) -> bool {
    match contract.executor {
        ExecutorKind::Worker => !matches!(contract.verification, VerificationProfile::None),
        ExecutorKind::Reviewer => match contract.outcome {
            OutcomePolicy::ArchitecturalReview | OutcomePolicy::Adjudication => {
                matches!(contract.verification, VerificationProfile::None)
            }
            OutcomePolicy::Review => true,
            OutcomePolicy::Implementation
            | OutcomePolicy::Verification
            | OutcomePolicy::Publication
            | OutcomePolicy::Cleanup
            | OutcomePolicy::Finalization
            | OutcomePolicy::Generation
            | OutcomePolicy::Attestation => false,
        },
        ExecutorKind::ExternalEffect => {
            !matches!(
                contract.artifact,
                ArtifactClassification::Verification | ArtifactClassification::Finalization
            ) || !matches!(contract.verification, VerificationProfile::None)
        }
        ExecutorKind::Coordinator => !matches!(contract.verification, VerificationProfile::None),
    }
}

const fn is_basis_transition_valid(contract: CompletionContract) -> bool {
    match contract.basis_transition {
        BasisTransitionPolicy::ReadOnly => true,
        BasisTransitionPolicy::ImplementationSource => {
            matches!(contract.executor, ExecutorKind::Worker)
        }
        BasisTransitionPolicy::ExternalSource => {
            matches!(
                contract.executor,
                ExecutorKind::ExternalEffect | ExecutorKind::Coordinator
            )
        }
    }
}

const fn is_source_payload_valid(contract: CompletionContract) -> bool {
    match (contract.basis_transition, contract.source_payload) {
        (
            BasisTransitionPolicy::ReadOnly | BasisTransitionPolicy::ImplementationSource,
            SourcePayloadCapability::None,
        ) => true,
        (BasisTransitionPolicy::ExternalSource, SourcePayloadCapability::Verification) => {
            matches!(contract.artifact, ArtifactClassification::Verification)
        }
        (BasisTransitionPolicy::ExternalSource, SourcePayloadCapability::Publication) => {
            matches!(contract.artifact, ArtifactClassification::Publication)
        }
        (BasisTransitionPolicy::ExternalSource, SourcePayloadCapability::Cleanup) => {
            matches!(contract.artifact, ArtifactClassification::Cleanup)
        }
        (BasisTransitionPolicy::ExternalSource, SourcePayloadCapability::Finalization) => {
            matches!(contract.artifact, ArtifactClassification::Finalization)
        }
        (BasisTransitionPolicy::ExternalSource, SourcePayloadCapability::Generation) => {
            matches!(contract.artifact, ArtifactClassification::Generation)
        }
        (BasisTransitionPolicy::ExternalSource, SourcePayloadCapability::None) => {
            match contract.attestation {
                Some(value) => matches!(
                    value.observation,
                    AttestationObservationPolicy::ReconcileDeclaredScopes
                ),
                None => false,
            }
        }
        (
            BasisTransitionPolicy::ReadOnly | BasisTransitionPolicy::ImplementationSource,
            SourcePayloadCapability::Verification
            | SourcePayloadCapability::Publication
            | SourcePayloadCapability::Cleanup
            | SourcePayloadCapability::Finalization
            | SourcePayloadCapability::Generation,
        ) => false,
    }
}

const fn is_assignment_basis_valid(contract: CompletionContract) -> bool {
    match contract.assignment_basis {
        AssignmentBasisMode::CandidatePackage => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::Review)
        }
        AssignmentBasisMode::Lifecycle => true,
        AssignmentBasisMode::SourceReview => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::Adjudication)
        }
    }
}

const fn is_finding_capability_valid(contract: CompletionContract) -> bool {
    matches!(
        (contract.finding_capability, contract.outcome),
        (FindingCapability::None, OutcomePolicy::Implementation)
            | (FindingCapability::None, OutcomePolicy::Verification)
            | (FindingCapability::None, OutcomePolicy::Publication)
            | (FindingCapability::None, OutcomePolicy::Cleanup)
            | (FindingCapability::None, OutcomePolicy::Finalization)
            | (FindingCapability::None, OutcomePolicy::Generation)
            | (FindingCapability::None, OutcomePolicy::Attestation)
            | (FindingCapability::Review, OutcomePolicy::Review)
            | (
                FindingCapability::ArchitecturalReview,
                OutcomePolicy::ArchitecturalReview
            )
            | (FindingCapability::Adjudication, OutcomePolicy::Adjudication)
    )
}

const fn is_candidate_review_valid(contract: CompletionContract) -> bool {
    contract.candidate_review
        == matches!(
            contract.assignment_basis,
            AssignmentBasisMode::CandidatePackage
        )
}

const fn is_artifact_valid(contract: CompletionContract) -> bool {
    let artifact_matches_executor = match contract.executor {
        ExecutorKind::ExternalEffect => matches!(
            (contract.outcome, contract.artifact),
            (
                OutcomePolicy::Verification,
                ArtifactClassification::Verification
            ) | (
                OutcomePolicy::Publication,
                ArtifactClassification::Publication
            ) | (OutcomePolicy::Cleanup, ArtifactClassification::Cleanup)
                | (
                    OutcomePolicy::Finalization,
                    ArtifactClassification::Finalization
                )
                | (
                    OutcomePolicy::Generation,
                    ArtifactClassification::Generation
                )
        ),
        ExecutorKind::Worker | ExecutorKind::Reviewer | ExecutorKind::Coordinator => {
            matches!(contract.artifact, ArtifactClassification::None)
        }
    };
    artifact_matches_executor
        && contract.classifies_version
            == matches!(contract.artifact, ArtifactClassification::Finalization)
}

const fn is_artifact_requirement_valid(contract: CompletionContract) -> bool {
    matches!(
        (contract.artifact, contract.artifact_requirement),
        (
            ArtifactClassification::Cleanup,
            ArtifactRequirement::Exact(ArtifactClassification::Publication)
        ) | (
            ArtifactClassification::Publication,
            ArtifactRequirement::Exact(ArtifactClassification::Generation)
        ) | (_, ArtifactRequirement::None)
    )
}

const fn is_attestation_valid(contract: CompletionContract) -> bool {
    match (contract.executor, contract.outcome, contract.attestation) {
        (ExecutorKind::Coordinator, OutcomePolicy::Attestation, Some(definition)) => matches!(
            (definition.observation, contract.basis_transition),
            (
                AttestationObservationPolicy::None | AttestationObservationPolicy::RequireUnchanged,
                BasisTransitionPolicy::ReadOnly,
            ) | (
                AttestationObservationPolicy::ReconcileDeclaredScopes,
                BasisTransitionPolicy::ExternalSource,
            )
        ),
        (ExecutorKind::Coordinator, _, _)
        | (_, OutcomePolicy::Attestation, _)
        | (_, _, Some(_)) => false,
        _ => true,
    }
}

#[cfg(test)]
pub(super) const fn contract_for_test(
    executor: ExecutorKind,
    outcome: OutcomePolicy,
    verification: VerificationProfile,
    profile: ProfileId,
    basis_transition: BasisTransitionPolicy,
    assignment_basis: AssignmentBasisMode,
) -> CompletionContract {
    CompletionContract::new(
        TargetKind::Task,
        executor,
        outcome,
        verification,
        profile,
        basis_transition,
        match (basis_transition, outcome) {
            (BasisTransitionPolicy::ExternalSource, OutcomePolicy::Verification) => {
                SourcePayloadCapability::Verification
            }
            (BasisTransitionPolicy::ExternalSource, OutcomePolicy::Publication) => {
                SourcePayloadCapability::Publication
            }
            (BasisTransitionPolicy::ExternalSource, OutcomePolicy::Cleanup) => {
                SourcePayloadCapability::Cleanup
            }
            (BasisTransitionPolicy::ExternalSource, OutcomePolicy::Finalization) => {
                SourcePayloadCapability::Finalization
            }
            (BasisTransitionPolicy::ExternalSource, OutcomePolicy::Generation) => {
                SourcePayloadCapability::Generation
            }
            _ => SourcePayloadCapability::None,
        },
        assignment_basis,
        match outcome {
            OutcomePolicy::Review => FindingCapability::Review,
            OutcomePolicy::ArchitecturalReview => FindingCapability::ArchitecturalReview,
            OutcomePolicy::Adjudication => FindingCapability::Adjudication,
            OutcomePolicy::Implementation
            | OutcomePolicy::Verification
            | OutcomePolicy::Publication
            | OutcomePolicy::Cleanup
            | OutcomePolicy::Finalization
            | OutcomePolicy::Generation
            | OutcomePolicy::Attestation => FindingCapability::None,
        },
        matches!(assignment_basis, AssignmentBasisMode::CandidatePackage),
        match outcome {
            OutcomePolicy::Verification => ArtifactClassification::Verification,
            OutcomePolicy::Publication => ArtifactClassification::Publication,
            OutcomePolicy::Cleanup => ArtifactClassification::Cleanup,
            OutcomePolicy::Finalization => ArtifactClassification::Finalization,
            OutcomePolicy::Generation => ArtifactClassification::Generation,
            OutcomePolicy::Implementation
            | OutcomePolicy::Review
            | OutcomePolicy::ArchitecturalReview
            | OutcomePolicy::Adjudication
            | OutcomePolicy::Attestation => ArtifactClassification::None,
        },
        ArtifactRequirement::None,
        matches!(outcome, OutcomePolicy::Finalization),
        None,
    )
}

#[cfg(test)]
pub(super) const fn contract_with_claim_metadata_for_test(
    contract: CompletionContract,
    finding_capability: FindingCapability,
    candidate_review: bool,
    artifact: ArtifactClassification,
    classifies_version: bool,
) -> CompletionContract {
    CompletionContract::new(
        contract.target,
        contract.executor,
        contract.outcome,
        contract.verification,
        contract.profile,
        contract.basis_transition,
        contract.source_payload,
        contract.assignment_basis,
        finding_capability,
        candidate_review,
        artifact,
        contract.artifact_requirement,
        classifies_version,
        contract.attestation,
    )
}

#[cfg(test)]
pub(super) const fn contract_with_effect_metadata_for_test(
    contract: CompletionContract,
    basis_transition: BasisTransitionPolicy,
    source_payload: SourcePayloadCapability,
    artifact: ArtifactClassification,
    artifact_requirement: ArtifactRequirement,
    classifies_version: bool,
) -> CompletionContract {
    CompletionContract::new(
        contract.target,
        contract.executor,
        contract.outcome,
        contract.verification,
        contract.profile,
        basis_transition,
        source_payload,
        contract.assignment_basis,
        contract.finding_capability,
        contract.candidate_review,
        artifact,
        artifact_requirement,
        classifies_version,
        contract.attestation,
    )
}
