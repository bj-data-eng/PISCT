//! Closed completion-provider contracts selected by workflow actions.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{
    CoreError, ErrorKind, Phase,
    model::{ExecutorKind, VerificationProfile},
};

/// The positive revision of one immutable completion contract.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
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
}

/// Which authoritative source component a successful completion may advance.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum BasisTransitionPolicy {
    ReadOnly,
    ImplementationSource,
    FinalizationSource,
}

/// Which frozen evidence family a completion provider assigns.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum AssignmentBasisMode {
    CandidatePackage,
    Lifecycle,
    SourceReview,
}

/// One complete interaction and result contract selected by a workflow action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CompletionContract {
    executor: ExecutorKind,
    outcome: OutcomePolicy,
    verification: VerificationProfile,
    profile: ProfileId,
    basis_transition: BasisTransitionPolicy,
    assignment_basis: AssignmentBasisMode,
}

impl CompletionContract {
    const fn new(
        executor: ExecutorKind,
        outcome: OutcomePolicy,
        verification: VerificationProfile,
        profile: ProfileId,
        basis_transition: BasisTransitionPolicy,
        assignment_basis: AssignmentBasisMode,
    ) -> Self {
        Self {
            executor,
            outcome,
            verification,
            profile,
            basis_transition,
            assignment_basis,
        }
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

    pub(crate) const fn assignment_basis(self) -> AssignmentBasisMode {
        self.assignment_basis
    }
}

/// Why a completion-provider contract is internally contradictory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CompletionContractError {
    Executor,
    Profile,
    Verification,
    BasisTransition,
    AssignmentBasis,
}

mod sealed {
    pub(super) trait Sealed {}
}

/// Compile-time boundary implemented only by providers in this registry.
trait CompletionProvider: sealed::Sealed {
    const CONTRACT: CompletionContract;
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
                        executor: $executor:ident,
                        outcome: $outcome:ident,
                        verification: $verification:ident,
                        profile: $profile:ident,
                        basis_transition: $basis_transition:ident,
                        assignment_basis: $assignment_basis:ident,
                    }
                ),+ $(,)?],
            }
        ),* $(,)?
    ) => {
        /// Stable compile-time identities for registered completion providers.
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum CompletionContractId {
            $($id,)*
        }

        /// Frozen identity and revision of one registered completion contract.
        #[derive(
            Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
        )]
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
        }

        $($(
            struct $provider;

            impl sealed::Sealed for $provider {}

            impl CompletionProvider for $provider {
                const CONTRACT: CompletionContract = CompletionContract::new(
                    ExecutorKind::$executor,
                    OutcomePolicy::$outcome,
                    VerificationProfile::$verification,
                    ProfileId::$profile,
                    BasisTransitionPolicy::$basis_transition,
                    AssignmentBasisMode::$assignment_basis,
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
                    Err(CompletionContractError::AssignmentBasis) => {
                        panic!(concat!(stringify!($id), " has an invalid assignment policy"))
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
    PlanningReview {
        current: 1,
        versions: [1 => PlanningReviewProviderV1 {
            executor: Reviewer,
            outcome: Review,
            verification: None,
            profile: PlanningReviewer,
            basis_transition: ReadOnly,
            assignment_basis: CandidatePackage,
        }],
    },
    TaskImplementation {
        current: 1,
        versions: [1 => TaskImplementationProviderV1 {
            executor: Worker,
            outcome: Implementation,
            verification: Task,
            profile: Worker,
            basis_transition: ImplementationSource,
            assignment_basis: Lifecycle,
        }],
    },
    TaskReview {
        current: 1,
        versions: [1 => TaskReviewProviderV1 {
            executor: Reviewer,
            outcome: Review,
            verification: Task,
            profile: TaskReviewer,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedCycleVerification {
        current: 1,
        versions: [1 => ManagedCycleVerificationProviderV1 {
            executor: ExternalEffect,
            outcome: Verification,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    CycleReview {
        current: 1,
        versions: [1 => CycleReviewProviderV1 {
            executor: Reviewer,
            outcome: Review,
            verification: Cycle,
            profile: HolisticReviewer,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedCyclePublication {
        current: 1,
        versions: [1 => ManagedCyclePublicationProviderV1 {
            executor: ExternalEffect,
            outcome: Publication,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedCycleCleanup {
        current: 1,
        versions: [1 => ManagedCycleCleanupProviderV1 {
            executor: ExternalEffect,
            outcome: Cleanup,
            verification: Cycle,
            profile: None,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedInitiativeVerification {
        current: 1,
        versions: [1 => ManagedInitiativeVerificationProviderV1 {
            executor: ExternalEffect,
            outcome: Verification,
            verification: Initiative,
            profile: None,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    InitiativeReview {
        current: 1,
        versions: [1 => InitiativeReviewProviderV1 {
            executor: Reviewer,
            outcome: Review,
            verification: Initiative,
            profile: HolisticReviewer,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ArchitecturalReview {
        current: 1,
        versions: [1 => ArchitecturalReviewProviderV1 {
            executor: Reviewer,
            outcome: ArchitecturalReview,
            verification: None,
            profile: ArchitecturalReviewer,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedProjectFinalization {
        current: 1,
        versions: [1 => ManagedProjectFinalizationProviderV1 {
            executor: ExternalEffect,
            outcome: Finalization,
            verification: Project,
            profile: None,
            basis_transition: FinalizationSource,
            assignment_basis: Lifecycle,
        }],
    },
    ProjectReview {
        current: 1,
        versions: [1 => ProjectReviewProviderV1 {
            executor: Reviewer,
            outcome: Review,
            verification: Project,
            profile: HolisticReviewer,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedPlanGeneration {
        current: 1,
        versions: [1 => ManagedPlanGenerationProviderV1 {
            executor: ExternalEffect,
            outcome: Generation,
            verification: Project,
            profile: None,
            basis_transition: FinalizationSource,
            assignment_basis: Lifecycle,
        }],
    },
    ManagedProjectPublication {
        current: 1,
        versions: [1 => ManagedProjectPublicationProviderV1 {
            executor: ExternalEffect,
            outcome: Publication,
            verification: Project,
            profile: None,
            basis_transition: ReadOnly,
            assignment_basis: Lifecycle,
        }],
    },
    Adjudication {
        current: 1,
        versions: [1 => AdjudicationProviderV1 {
            executor: Reviewer,
            outcome: Adjudication,
            verification: None,
            profile: Adjudicator,
            basis_transition: ReadOnly,
            assignment_basis: SourceReview,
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
    if !is_assignment_basis_valid(contract) {
        return Err(CompletionContractError::AssignmentBasis);
    }
    Ok(())
}

const fn is_profile_valid(contract: CompletionContract) -> bool {
    match contract.profile {
        ProfileId::None => matches!(contract.executor, ExecutorKind::ExternalEffect),
        ProfileId::Worker => {
            matches!(contract.executor, ExecutorKind::Worker)
                && matches!(contract.outcome, OutcomePolicy::Implementation)
                && matches!(contract.verification, VerificationProfile::Task)
        }
        ProfileId::PlanningReviewer => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::Review)
                && matches!(contract.verification, VerificationProfile::None)
        }
        ProfileId::TaskReviewer => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::Review)
                && matches!(contract.verification, VerificationProfile::Task)
        }
        ProfileId::HolisticReviewer => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::Review)
                && !matches!(
                    contract.verification,
                    VerificationProfile::None | VerificationProfile::Task
                )
        }
        ProfileId::ArchitecturalReviewer => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::ArchitecturalReview)
                && matches!(contract.verification, VerificationProfile::None)
        }
        ProfileId::Adjudicator => {
            matches!(contract.executor, ExecutorKind::Reviewer)
                && matches!(contract.outcome, OutcomePolicy::Adjudication)
                && matches!(contract.verification, VerificationProfile::None)
        }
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
        ExecutorKind::Coordinator => false,
    }
}

const fn is_verification_valid(contract: CompletionContract) -> bool {
    match contract.outcome {
        OutcomePolicy::Implementation => {
            matches!(contract.verification, VerificationProfile::Task)
        }
        OutcomePolicy::Review => true,
        OutcomePolicy::ArchitecturalReview | OutcomePolicy::Adjudication => {
            matches!(contract.verification, VerificationProfile::None)
        }
        OutcomePolicy::Verification
        | OutcomePolicy::Publication
        | OutcomePolicy::Cleanup
        | OutcomePolicy::Finalization
        | OutcomePolicy::Generation => !matches!(contract.verification, VerificationProfile::None),
    }
}

const fn is_basis_transition_valid(contract: CompletionContract) -> bool {
    match contract.basis_transition {
        BasisTransitionPolicy::ReadOnly => !matches!(
            contract.outcome,
            OutcomePolicy::Implementation | OutcomePolicy::Finalization | OutcomePolicy::Generation
        ),
        BasisTransitionPolicy::ImplementationSource => {
            matches!(contract.outcome, OutcomePolicy::Implementation)
                && matches!(contract.executor, ExecutorKind::Worker)
        }
        BasisTransitionPolicy::FinalizationSource => {
            matches!(
                contract.outcome,
                OutcomePolicy::Finalization | OutcomePolicy::Generation
            ) && matches!(contract.executor, ExecutorKind::ExternalEffect)
        }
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
        executor,
        outcome,
        verification,
        profile,
        basis_transition,
        assignment_basis,
    )
}
