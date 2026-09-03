//! Closed completion-provider contracts selected by workflow actions.

use crate::model::{ExecutorKind, VerificationProfile};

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
pub(super) struct CompletionContract {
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

    pub(super) const fn executor(self) -> ExecutorKind {
        self.executor
    }

    pub(super) const fn outcome(self) -> OutcomePolicy {
        self.outcome
    }

    pub(super) const fn verification(self) -> VerificationProfile {
        self.verification
    }

    pub(super) const fn profile(self) -> ProfileId {
        self.profile
    }

    pub(super) const fn basis_transition(self) -> BasisTransitionPolicy {
        self.basis_transition
    }

    pub(super) const fn assignment_basis(self) -> AssignmentBasisMode {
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
            $id:ident => $provider:ident {
                executor: $executor:ident,
                outcome: $outcome:ident,
                verification: $verification:ident,
                profile: $profile:ident,
                basis_transition: $basis_transition:ident,
                assignment_basis: $assignment_basis:ident,
            }
        ),* $(,)?
    ) => {
        /// Stable compile-time identities for registered completion providers.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub(crate) enum CompletionContractId {
            $($id,)*
        }

        $(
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
        )*

        /// Resolves one provider through exhaustive monomorphized dispatch.
        pub(super) const fn completion_contract(
            id: CompletionContractId,
        ) -> CompletionContract {
            match id {
                $(CompletionContractId::$id => provider_contract::<$provider>(),)*
            }
        }

        const _: () = {
            $(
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
            )*
        };
    };
}

completion_registry! {
    PlanningReview => PlanningReviewProvider {
        executor: Reviewer,
        outcome: Review,
        verification: None,
        profile: PlanningReviewer,
        basis_transition: ReadOnly,
        assignment_basis: CandidatePackage,
    },
    TaskImplementation => TaskImplementationProvider {
        executor: Worker,
        outcome: Implementation,
        verification: Task,
        profile: Worker,
        basis_transition: ImplementationSource,
        assignment_basis: Lifecycle,
    },
    TaskReview => TaskReviewProvider {
        executor: Reviewer,
        outcome: Review,
        verification: Task,
        profile: TaskReviewer,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    CycleVerification => CycleVerificationProvider {
        executor: ExternalEffect,
        outcome: Verification,
        verification: Cycle,
        profile: None,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    CycleReview => CycleReviewProvider {
        executor: Reviewer,
        outcome: Review,
        verification: Cycle,
        profile: HolisticReviewer,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    CyclePublication => CyclePublicationProvider {
        executor: ExternalEffect,
        outcome: Publication,
        verification: Cycle,
        profile: None,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    CycleCleanup => CycleCleanupProvider {
        executor: ExternalEffect,
        outcome: Cleanup,
        verification: Cycle,
        profile: None,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    InitiativeVerification => InitiativeVerificationProvider {
        executor: ExternalEffect,
        outcome: Verification,
        verification: Initiative,
        profile: None,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    InitiativeReview => InitiativeReviewProvider {
        executor: Reviewer,
        outcome: Review,
        verification: Initiative,
        profile: HolisticReviewer,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    ArchitecturalReview => ArchitecturalReviewProvider {
        executor: Reviewer,
        outcome: ArchitecturalReview,
        verification: None,
        profile: ArchitecturalReviewer,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    ProjectFinalization => ProjectFinalizationProvider {
        executor: ExternalEffect,
        outcome: Finalization,
        verification: Project,
        profile: None,
        basis_transition: FinalizationSource,
        assignment_basis: Lifecycle,
    },
    ProjectReview => ProjectReviewProvider {
        executor: Reviewer,
        outcome: Review,
        verification: Project,
        profile: HolisticReviewer,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    PlanGeneration => PlanGenerationProvider {
        executor: ExternalEffect,
        outcome: Generation,
        verification: Project,
        profile: None,
        basis_transition: FinalizationSource,
        assignment_basis: Lifecycle,
    },
    ProjectPublication => ProjectPublicationProvider {
        executor: ExternalEffect,
        outcome: Publication,
        verification: Project,
        profile: None,
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
    },
    Adjudication => AdjudicationProvider {
        executor: Reviewer,
        outcome: Adjudication,
        verification: None,
        profile: Adjudicator,
        basis_transition: ReadOnly,
        assignment_basis: SourceReview,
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
