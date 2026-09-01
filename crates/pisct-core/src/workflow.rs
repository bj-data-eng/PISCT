//! Closed workflow declaration and its compile-time structural checks.

#![allow(dead_code)]

use crate::model::{ActionKind, ExecutorKind, VerificationProfile};

const ACTION_COUNT: usize = 15;
const MAX_DECLARED_ACTIONS: usize = u64::BITS as usize;

/// The kind of domain object on which an action operates.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum TargetKind {
    Candidate,
    Task,
    Cycle,
    Initiative,
    Project,
    Finding,
}

/// The closed role profile selected by an action declaration.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ProfileId {
    None,
    Worker,
    PlanningReviewer,
    TaskReviewer,
    HolisticReviewer,
    SprawlReviewer,
    Adjudicator,
}

/// The shape of the result accepted for an action.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum OutcomePolicy {
    Implementation,
    Review,
    Verification,
    Publication,
    Cleanup,
    Finalization,
    Generation,
    Sprawl,
    Adjudication,
}

/// How a prerequisite instance is resolved from the current action instance.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum PrerequisiteScope {
    /// The earlier action is on the same target.
    SameTarget,
    /// The earlier review belongs to the planning revision selected by the target.
    SelectedPlanning,
    /// Every matching descendant action must be accepted.
    Descendants(TargetKind),
    /// Matching actions on declared predecessor targets must be accepted.
    Dependencies(TargetKind),
}

/// One generic action prerequisite.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct PrerequisiteSpec {
    action: ActionKind,
    scope: PrerequisiteScope,
}

impl PrerequisiteSpec {
    pub(crate) const fn action(self) -> ActionKind {
        self.action
    }

    pub(crate) const fn scope(self) -> PrerequisiteScope {
        self.scope
    }
}

/// One entry in the binary-embedded lifecycle declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ActionSpec {
    action: ActionKind,
    target: TargetKind,
    executor: ExecutorKind,
    outcome: OutcomePolicy,
    verification: VerificationProfile,
    profile: ProfileId,
    precedence: u16,
    optional: bool,
    prerequisites: &'static [PrerequisiteSpec],
}

impl ActionSpec {
    pub(crate) const fn action(self) -> ActionKind {
        self.action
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

    pub(crate) const fn precedence(self) -> u16 {
        self.precedence
    }

    pub(crate) const fn optional(self) -> bool {
        self.optional
    }

    pub(crate) const fn prerequisites(self) -> &'static [PrerequisiteSpec] {
        self.prerequisites
    }
}

const fn prerequisite(action: ActionKind, scope: PrerequisiteScope) -> PrerequisiteSpec {
    PrerequisiteSpec { action, scope }
}

const NONE: &[PrerequisiteSpec] = &[];
const TASK_IMPLEMENTATION_REQUIRES: &[PrerequisiteSpec] = &[
    prerequisite(
        ActionKind::PlanningReview,
        PrerequisiteScope::SelectedPlanning,
    ),
    prerequisite(
        ActionKind::TaskReview,
        PrerequisiteScope::Dependencies(TargetKind::Task),
    ),
    prerequisite(
        ActionKind::CycleCleanup,
        PrerequisiteScope::Dependencies(TargetKind::Cycle),
    ),
];
const TASK_REVIEW_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::TaskImplementation,
    PrerequisiteScope::SameTarget,
)];
const CYCLE_VERIFICATION_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::TaskReview,
    PrerequisiteScope::Descendants(TargetKind::Task),
)];
const CYCLE_REVIEW_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::CycleVerification,
    PrerequisiteScope::SameTarget,
)];
const CYCLE_PUBLICATION_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::CycleReview,
    PrerequisiteScope::SameTarget,
)];
const CYCLE_CLEANUP_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::CyclePublication,
    PrerequisiteScope::SameTarget,
)];
const INITIATIVE_VERIFICATION_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::CycleCleanup,
    PrerequisiteScope::Descendants(TargetKind::Cycle),
)];
const INITIATIVE_REVIEW_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::InitiativeVerification,
    PrerequisiteScope::SameTarget,
)];
const SPRAWL_REVIEW_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::InitiativeReview,
    PrerequisiteScope::SameTarget,
)];
const PROJECT_FINALIZATION_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::SprawlReview,
    PrerequisiteScope::Descendants(TargetKind::Initiative),
)];
const PROJECT_REVIEW_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::ProjectFinalization,
    PrerequisiteScope::SameTarget,
)];
const PLAN_GENERATION_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::ProjectReview,
    PrerequisiteScope::SameTarget,
)];
const PROJECT_PUBLICATION_REQUIRES: &[PrerequisiteSpec] = &[prerequisite(
    ActionKind::PlanGeneration,
    PrerequisiteScope::SameTarget,
)];

const ACTIONS: [ActionSpec; ACTION_COUNT] = [
    ActionSpec {
        action: ActionKind::PlanningReview,
        target: TargetKind::Candidate,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Review,
        verification: VerificationProfile::None,
        profile: ProfileId::PlanningReviewer,
        precedence: 10,
        optional: false,
        prerequisites: NONE,
    },
    ActionSpec {
        action: ActionKind::TaskImplementation,
        target: TargetKind::Task,
        executor: ExecutorKind::Worker,
        outcome: OutcomePolicy::Implementation,
        verification: VerificationProfile::Task,
        profile: ProfileId::Worker,
        precedence: 20,
        optional: false,
        prerequisites: TASK_IMPLEMENTATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::TaskReview,
        target: TargetKind::Task,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Review,
        verification: VerificationProfile::Task,
        profile: ProfileId::TaskReviewer,
        precedence: 30,
        optional: false,
        prerequisites: TASK_REVIEW_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::CycleVerification,
        target: TargetKind::Cycle,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Verification,
        verification: VerificationProfile::Cycle,
        profile: ProfileId::None,
        precedence: 40,
        optional: false,
        prerequisites: CYCLE_VERIFICATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::CycleReview,
        target: TargetKind::Cycle,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Review,
        verification: VerificationProfile::Cycle,
        profile: ProfileId::HolisticReviewer,
        precedence: 50,
        optional: false,
        prerequisites: CYCLE_REVIEW_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::CyclePublication,
        target: TargetKind::Cycle,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Publication,
        verification: VerificationProfile::Cycle,
        profile: ProfileId::None,
        precedence: 60,
        optional: false,
        prerequisites: CYCLE_PUBLICATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::CycleCleanup,
        target: TargetKind::Cycle,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Cleanup,
        verification: VerificationProfile::Cycle,
        profile: ProfileId::None,
        precedence: 70,
        optional: false,
        prerequisites: CYCLE_CLEANUP_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::InitiativeVerification,
        target: TargetKind::Initiative,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Verification,
        verification: VerificationProfile::Initiative,
        profile: ProfileId::None,
        precedence: 80,
        optional: false,
        prerequisites: INITIATIVE_VERIFICATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::InitiativeReview,
        target: TargetKind::Initiative,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Review,
        verification: VerificationProfile::Initiative,
        profile: ProfileId::HolisticReviewer,
        precedence: 90,
        optional: false,
        prerequisites: INITIATIVE_REVIEW_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::SprawlReview,
        target: TargetKind::Initiative,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Sprawl,
        verification: VerificationProfile::None,
        profile: ProfileId::SprawlReviewer,
        precedence: 100,
        optional: false,
        prerequisites: SPRAWL_REVIEW_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::ProjectFinalization,
        target: TargetKind::Project,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Finalization,
        verification: VerificationProfile::Project,
        profile: ProfileId::None,
        precedence: 110,
        optional: false,
        prerequisites: PROJECT_FINALIZATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::ProjectReview,
        target: TargetKind::Project,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Review,
        verification: VerificationProfile::Project,
        profile: ProfileId::HolisticReviewer,
        precedence: 120,
        optional: false,
        prerequisites: PROJECT_REVIEW_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::PlanGeneration,
        target: TargetKind::Project,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Generation,
        verification: VerificationProfile::Project,
        profile: ProfileId::None,
        precedence: 130,
        optional: false,
        prerequisites: PLAN_GENERATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::ProjectPublication,
        target: TargetKind::Project,
        executor: ExecutorKind::ExternalEffect,
        outcome: OutcomePolicy::Publication,
        verification: VerificationProfile::Project,
        profile: ProfileId::None,
        precedence: 140,
        optional: false,
        prerequisites: PROJECT_PUBLICATION_REQUIRES,
    },
    ActionSpec {
        action: ActionKind::Adjudication,
        target: TargetKind::Finding,
        executor: ExecutorKind::Reviewer,
        outcome: OutcomePolicy::Adjudication,
        verification: VerificationProfile::None,
        profile: ProfileId::Adjudicator,
        precedence: 150,
        optional: true,
        prerequisites: NONE,
    },
];

/// Why a declaration is structurally invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DeclarationError {
    TooManyActions,
    DuplicateAction,
    MissingAction,
    DuplicatePrecedence,
    DanglingPrerequisite,
    InvalidExecutorPolicy,
    InvalidProfilePolicy,
    InvalidVerificationPolicy,
    PrecedenceCycle,
    UnreachableCompletion,
}

/// Return the binary-embedded workflow in deterministic precedence order.
pub(crate) const fn declaration() -> &'static [ActionSpec] {
    &ACTIONS
}

/// Resolve one action without requiring consumers to branch on stage names.
pub(crate) fn action_spec(action: ActionKind) -> &'static ActionSpec {
    ACTIONS
        .iter()
        .find(|candidate| candidate.action == action)
        .expect("the compile-time declaration contains every closed action kind")
}

const fn action_index(action: ActionKind) -> usize {
    match action {
        ActionKind::PlanningReview => 0,
        ActionKind::TaskImplementation => 1,
        ActionKind::TaskReview => 2,
        ActionKind::CycleVerification => 3,
        ActionKind::CycleReview => 4,
        ActionKind::CyclePublication => 5,
        ActionKind::CycleCleanup => 6,
        ActionKind::InitiativeVerification => 7,
        ActionKind::InitiativeReview => 8,
        ActionKind::SprawlReview => 9,
        ActionKind::ProjectFinalization => 10,
        ActionKind::ProjectReview => 11,
        ActionKind::PlanGeneration => 12,
        ActionKind::ProjectPublication => 13,
        ActionKind::Adjudication => 14,
    }
}

const fn is_profile_valid(action: ActionSpec) -> bool {
    match action.profile {
        ProfileId::None => matches!(action.executor, ExecutorKind::ExternalEffect),
        ProfileId::Worker => {
            matches!(action.executor, ExecutorKind::Worker)
                && matches!(action.outcome, OutcomePolicy::Implementation)
                && matches!(action.verification, VerificationProfile::Task)
        }
        ProfileId::PlanningReviewer => {
            matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Review)
                && matches!(action.verification, VerificationProfile::None)
        }
        ProfileId::TaskReviewer => {
            matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Review)
                && matches!(action.verification, VerificationProfile::Task)
        }
        ProfileId::HolisticReviewer => {
            matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Review)
                && !matches!(
                    action.verification,
                    VerificationProfile::None | VerificationProfile::Task
                )
        }
        ProfileId::SprawlReviewer => {
            matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Sprawl)
                && matches!(action.verification, VerificationProfile::None)
        }
        ProfileId::Adjudicator => {
            matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Adjudication)
                && matches!(action.verification, VerificationProfile::None)
        }
    }
}

const fn is_executor_valid(action: ActionSpec) -> bool {
    match action.executor {
        ExecutorKind::Worker => matches!(action.outcome, OutcomePolicy::Implementation),
        ExecutorKind::Reviewer => matches!(
            action.outcome,
            OutcomePolicy::Review | OutcomePolicy::Sprawl | OutcomePolicy::Adjudication
        ),
        ExecutorKind::ExternalEffect => matches!(
            action.outcome,
            OutcomePolicy::Verification
                | OutcomePolicy::Publication
                | OutcomePolicy::Cleanup
                | OutcomePolicy::Finalization
                | OutcomePolicy::Generation
        ),
        ExecutorKind::Coordinator => false,
    }
}

const fn is_verification_valid(action: ActionSpec) -> bool {
    match action.outcome {
        OutcomePolicy::Implementation => matches!(action.verification, VerificationProfile::Task),
        OutcomePolicy::Review => true,
        OutcomePolicy::Sprawl | OutcomePolicy::Adjudication => {
            matches!(action.verification, VerificationProfile::None)
        }
        OutcomePolicy::Verification
        | OutcomePolicy::Publication
        | OutcomePolicy::Cleanup
        | OutcomePolicy::Finalization
        | OutcomePolicy::Generation => !matches!(action.verification, VerificationProfile::None),
    }
}

const fn is_dependency_scope(scope: PrerequisiteScope) -> bool {
    matches!(scope, PrerequisiteScope::Dependencies(_))
}

/// Validate a declaration using only const-evaluable operations.
pub(crate) const fn validate_declaration(actions: &[ActionSpec]) -> Result<(), DeclarationError> {
    if actions.len() > MAX_DECLARED_ACTIONS {
        return Err(DeclarationError::TooManyActions);
    }

    let mut present = 0_u64;
    let mut index = 0;
    while index < actions.len() {
        let action = actions[index];
        let bit = 1_u64 << action_index(action.action);
        if present & bit != 0 {
            return Err(DeclarationError::DuplicateAction);
        }
        present |= bit;

        let mut other = 0;
        while other < index {
            if actions[other].precedence == action.precedence {
                return Err(DeclarationError::DuplicatePrecedence);
            }
            other += 1;
        }

        if !is_executor_valid(action) {
            return Err(DeclarationError::InvalidExecutorPolicy);
        }
        if !is_profile_valid(action) {
            return Err(DeclarationError::InvalidProfilePolicy);
        }
        if !is_verification_valid(action) {
            return Err(DeclarationError::InvalidVerificationPolicy);
        }
        index += 1;
    }

    let expected = (1_u64 << ACTION_COUNT) - 1;
    if present != expected {
        return Err(DeclarationError::MissingAction);
    }

    let mut reachability = [0_u64; MAX_DECLARED_ACTIONS];
    index = 0;
    while index < actions.len() {
        let mut requirement_index = 0;
        while requirement_index < actions[index].prerequisites.len() {
            let requirement = actions[index].prerequisites[requirement_index];
            let predecessor_bit = 1_u64 << action_index(requirement.action);
            if present & predecessor_bit == 0 {
                return Err(DeclarationError::DanglingPrerequisite);
            }

            // Dependency-target edges are validated on concrete instances. At
            // the kind level they intentionally loop back to prior cycles or
            // tasks and therefore do not define lifecycle precedence.
            if !is_dependency_scope(requirement.scope) {
                let predecessor = action_index(requirement.action);
                reachability[predecessor] |= 1_u64 << action_index(actions[index].action);
            }
            requirement_index += 1;
        }
        index += 1;
    }

    let mut pivot = 0;
    while pivot < ACTION_COUNT {
        let mut source = 0;
        while source < ACTION_COUNT {
            if reachability[source] & (1_u64 << pivot) != 0 {
                reachability[source] |= reachability[pivot];
            }
            source += 1;
        }
        pivot += 1;
    }

    index = 0;
    while index < ACTION_COUNT {
        if reachability[index] & (1_u64 << index) != 0 {
            return Err(DeclarationError::PrecedenceCycle);
        }
        index += 1;
    }

    let terminal = action_index(ActionKind::ProjectPublication);
    index = 0;
    while index < actions.len() {
        let action = actions[index];
        let action_position = action_index(action.action);
        if !action.optional
            && action_position != terminal
            && reachability[action_position] & (1_u64 << terminal) == 0
        {
            return Err(DeclarationError::UnreachableCompletion);
        }
        index += 1;
    }

    Ok(())
}

const _: () = match validate_declaration(&ACTIONS) {
    Ok(()) => (),
    Err(DeclarationError::TooManyActions) => panic!("workflow declares too many actions"),
    Err(DeclarationError::DuplicateAction) => panic!("workflow action identity is duplicated"),
    Err(DeclarationError::MissingAction) => panic!("workflow omits a closed action identity"),
    Err(DeclarationError::DuplicatePrecedence) => {
        panic!("workflow action precedence is ambiguous")
    }
    Err(DeclarationError::DanglingPrerequisite) => {
        panic!("workflow prerequisite identity is dangling")
    }
    Err(DeclarationError::InvalidExecutorPolicy) => {
        panic!("workflow executor and outcome policies contradict")
    }
    Err(DeclarationError::InvalidProfilePolicy) => {
        panic!("workflow executor and profile policies contradict")
    }
    Err(DeclarationError::InvalidVerificationPolicy) => {
        panic!("workflow outcome and verification policies contradict")
    }
    Err(DeclarationError::PrecedenceCycle) => panic!("workflow precedence contains a cycle"),
    Err(DeclarationError::UnreachableCompletion) => {
        panic!("workflow contains an action that cannot reach completion")
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declaration_contains_the_closed_matrix_in_precedence_order() {
        assert_eq!(validate_declaration(declaration()), Ok(()));
        assert_eq!(declaration().len(), ACTION_COUNT);
        assert!(
            declaration()
                .windows(2)
                .all(|pair| pair[0].precedence() < pair[1].precedence())
        );
        assert!(action_spec(ActionKind::Adjudication).optional());
        assert!(
            declaration()
                .iter()
                .all(|action| action.action() != ActionKind::PlanningReview
                    || action.profile() == ProfileId::PlanningReviewer)
        );
    }

    #[test]
    fn duplicate_identity_and_precedence_are_rejected() {
        let mut duplicate_identity = ACTIONS;
        duplicate_identity[1].action = duplicate_identity[0].action;
        assert_eq!(
            validate_declaration(&duplicate_identity),
            Err(DeclarationError::DuplicateAction)
        );

        let mut duplicate_precedence = ACTIONS;
        duplicate_precedence[1].precedence = duplicate_precedence[0].precedence;
        assert_eq!(
            validate_declaration(&duplicate_precedence),
            Err(DeclarationError::DuplicatePrecedence)
        );
    }

    #[test]
    fn executor_profile_and_verification_contradictions_are_rejected() {
        let mut executor = ACTIONS;
        executor[1].executor = ExecutorKind::Coordinator;
        assert_eq!(
            validate_declaration(&executor),
            Err(DeclarationError::InvalidExecutorPolicy)
        );

        let mut profile = ACTIONS;
        profile[1].profile = ProfileId::PlanningReviewer;
        assert_eq!(
            validate_declaration(&profile),
            Err(DeclarationError::InvalidProfilePolicy)
        );

        let mut verification = ACTIONS;
        verification[3].verification = VerificationProfile::None;
        assert_eq!(
            validate_declaration(&verification),
            Err(DeclarationError::InvalidVerificationPolicy)
        );
    }

    #[test]
    fn cycles_and_unreachable_actions_are_rejected() {
        const CYCLE: &[PrerequisiteSpec] = &[prerequisite(
            ActionKind::ProjectPublication,
            PrerequisiteScope::SameTarget,
        )];
        let mut cyclic = ACTIONS;
        cyclic[0].prerequisites = CYCLE;
        assert_eq!(
            validate_declaration(&cyclic),
            Err(DeclarationError::PrecedenceCycle)
        );

        let mut unreachable = ACTIONS;
        unreachable[1].prerequisites = NONE;
        assert_eq!(
            validate_declaration(&unreachable),
            Err(DeclarationError::UnreachableCompletion)
        );
    }
}
