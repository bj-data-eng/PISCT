//! Closed workflow declaration and its compile-time structural checks.

use serde::{Deserialize, Serialize};

use crate::model::{ExecutorKind, VerificationProfile};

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

impl TargetKind {
    pub(crate) const fn matches(self, entity: crate::EntityKind) -> bool {
        matches!(
            (self, entity),
            (Self::Task, crate::EntityKind::Task)
                | (Self::Cycle, crate::EntityKind::Cycle)
                | (Self::Initiative, crate::EntityKind::Initiative)
                | (Self::Project, crate::EntityKind::Project)
        )
    }
}

/// The closed role profile selected by an action declaration.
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
    ArchitecturalReview,
    Adjudication,
}

/// Which authoritative source component a successful action may advance.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum BasisTransitionPolicy {
    ReadOnly,
    ImplementationSource,
    FinalizationSource,
}

/// Which frozen evidence family is assigned to an action.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum AssignmentBasisMode {
    CandidatePackage,
    Lifecycle,
    SourceReview,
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

/// Declaration-owned mapping from a finding subject kind to its rework entry.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct ReworkRoute {
    subject: crate::EntityKind,
    action: ActionKind,
}

impl ReworkRoute {
    pub(crate) const fn subject(self) -> crate::EntityKind {
        self.subject
    }

    pub(crate) const fn action(self) -> ActionKind {
        self.action
    }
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
    active: bool,
    optional: bool,
    terminal: bool,
    rework_routes: &'static [ReworkRoute],
    basis_transition: BasisTransitionPolicy,
    assignment_basis: AssignmentBasisMode,
    requires_resolved_findings: bool,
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

    pub(crate) const fn active(self) -> bool {
        self.active
    }

    pub(crate) const fn optional(self) -> bool {
        self.optional
    }

    pub(crate) const fn rework_routes(self) -> &'static [ReworkRoute] {
        self.rework_routes
    }

    pub(crate) const fn rework_action_for(self, subject: crate::EntityKind) -> Option<ActionKind> {
        let mut index = 0;
        while index < self.rework_routes.len() {
            if entity_kinds_equal(self.rework_routes[index].subject(), subject) {
                return Some(self.rework_routes[index].action());
            }
            index += 1;
        }
        None
    }

    pub(crate) const fn basis_transition(self) -> BasisTransitionPolicy {
        self.basis_transition
    }

    pub(crate) const fn assignment_basis(self) -> AssignmentBasisMode {
        self.assignment_basis
    }

    pub(crate) const fn requires_resolved_findings(self) -> bool {
        self.requires_resolved_findings
    }

    pub(crate) const fn prerequisites(self) -> &'static [PrerequisiteSpec] {
        self.prerequisites
    }
}

const fn prerequisite(action: ActionKind, scope: PrerequisiteScope) -> PrerequisiteSpec {
    PrerequisiteSpec { action, scope }
}

const fn rework(subject: crate::EntityKind, action: ActionKind) -> ReworkRoute {
    ReworkRoute { subject, action }
}

macro_rules! declare_workflow {
    (
        $(
            $action:ident => $wire_name:literal {
                target: $target:ident,
                executor: $executor:ident,
                outcome: $outcome:ident,
                verification: $verification:ident,
                profile: $profile:ident,
                active: $active:literal,
                optional: $optional:literal,
                terminal: $terminal:literal,
                rework: [$(($rework_subject:ident, $rework_action:ident)),* $(,)?],
                basis_transition: $basis_transition:ident,
                assignment_basis: $assignment_basis:ident,
                requires_resolved_findings: $requires_resolved_findings:literal,
                prerequisites: [$(($required:ident, $scope:expr)),* $(,)?],
            }
        ),* $(,)?
    ) => {
        $(reject_author_action!($action);)*

        /// Closed action identities known to this binary, including inactive history.
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
        #[repr(u16)]
        pub enum ActionKind {
            $(
                #[serde(rename = $wire_name)]
                $action,
            )*
        }

        impl ActionKind {
            /// Returns the stable persisted and protocol spelling.
            #[must_use]
            pub const fn canonical_name(self) -> &'static str {
                match self {
                    $(Self::$action => $wire_name,)*
                }
            }

            const fn identity(self) -> u16 {
                self as u16
            }

        }

        impl Ord for ActionKind {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.canonical_name().cmp(other.canonical_name())
            }
        }

        impl PartialOrd for ActionKind {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        const ACTIONS: &[ActionSpec] = &[
            $(
                ActionSpec {
                    action: ActionKind::$action,
                    target: TargetKind::$target,
                    executor: ExecutorKind::$executor,
                    outcome: OutcomePolicy::$outcome,
                    verification: VerificationProfile::$verification,
                    profile: ProfileId::$profile,
                    precedence: (ActionKind::$action as u16 + 1) * 10,
                    active: $active,
                    optional: $optional,
                    terminal: $terminal,
                    rework_routes: &[
                        $(rework(crate::EntityKind::$rework_subject, ActionKind::$rework_action),)*
                    ],
                    basis_transition: BasisTransitionPolicy::$basis_transition,
                    assignment_basis: AssignmentBasisMode::$assignment_basis,
                    requires_resolved_findings: $requires_resolved_findings,
                    prerequisites: &[
                        $(prerequisite(ActionKind::$required, $scope),)*
                    ],
                },
            )*
        ];
    };
}

macro_rules! reject_author_action {
    (Author) => {
        compile_error!("the declarative workflow cannot contain an `author` action");
    };
    ($action:ident) => {};
}

// This invocation is the sole owner of action identity, order, activity, and policy.
declare_workflow! {
    PlanningReview => "planning_review" {
        target: Candidate,
        executor: Reviewer,
        outcome: Review,
        verification: None,
        profile: PlanningReviewer,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Project, PlanningReview),
            (Initiative, PlanningReview),
            (Sequence, PlanningReview),
            (Cycle, PlanningReview),
            (Task, PlanningReview),
        ],
        basis_transition: ReadOnly,
        assignment_basis: CandidatePackage,
        requires_resolved_findings: false,
        prerequisites: [],
    },
    TaskImplementation => "task_implementation" {
        target: Task,
        executor: Worker,
        outcome: Implementation,
        verification: Task,
        profile: Worker,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: ImplementationSource,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [
            (PlanningReview, PrerequisiteScope::SelectedPlanning),
            (TaskReview, PrerequisiteScope::Dependencies(TargetKind::Task)),
            (CycleCleanup, PrerequisiteScope::Dependencies(TargetKind::Cycle)),
        ],
    },
    TaskReview => "task_review" {
        target: Task,
        executor: Reviewer,
        outcome: Review,
        verification: Task,
        profile: TaskReviewer,
        active: true,
        optional: false,
        terminal: false,
        rework: [(Task, TaskImplementation)],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(TaskImplementation, PrerequisiteScope::SameTarget)],
    },
    CycleVerification => "cycle_verification" {
        target: Cycle,
        executor: ExternalEffect,
        outcome: Verification,
        verification: Cycle,
        profile: None,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(TaskReview, PrerequisiteScope::Descendants(TargetKind::Task))],
    },
    CycleReview => "cycle_review" {
        target: Cycle,
        executor: Reviewer,
        outcome: Review,
        verification: Cycle,
        profile: HolisticReviewer,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
        ],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(CycleVerification, PrerequisiteScope::SameTarget)],
    },
    CyclePublication => "cycle_publication" {
        target: Cycle,
        executor: ExternalEffect,
        outcome: Publication,
        verification: Cycle,
        profile: None,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(CycleReview, PrerequisiteScope::SameTarget)],
    },
    CycleCleanup => "cycle_cleanup" {
        target: Cycle,
        executor: ExternalEffect,
        outcome: Cleanup,
        verification: Cycle,
        profile: None,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(CyclePublication, PrerequisiteScope::SameTarget)],
    },
    InitiativeVerification => "initiative_verification" {
        target: Initiative,
        executor: ExternalEffect,
        outcome: Verification,
        verification: Initiative,
        profile: None,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(CycleCleanup, PrerequisiteScope::Descendants(TargetKind::Cycle))],
    },
    InitiativeReview => "initiative_review" {
        target: Initiative,
        executor: Reviewer,
        outcome: Review,
        verification: Initiative,
        profile: HolisticReviewer,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
            (Initiative, InitiativeVerification),
        ],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(InitiativeVerification, PrerequisiteScope::SameTarget)],
    },
    ArchitecturalReview => "architectural_review" {
        target: Initiative,
        executor: Reviewer,
        outcome: ArchitecturalReview,
        verification: None,
        profile: ArchitecturalReviewer,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
            (Initiative, InitiativeVerification),
        ],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(InitiativeReview, PrerequisiteScope::SameTarget)],
    },
    ProjectFinalization => "project_finalization" {
        target: Project,
        executor: ExternalEffect,
        outcome: Finalization,
        verification: Project,
        profile: None,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: FinalizationSource,
        assignment_basis: Lifecycle,
        requires_resolved_findings: true,
        prerequisites: [(ArchitecturalReview, PrerequisiteScope::Descendants(TargetKind::Initiative))],
    },
    ProjectReview => "project_review" {
        target: Project,
        executor: Reviewer,
        outcome: Review,
        verification: Project,
        profile: HolisticReviewer,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
            (Initiative, InitiativeVerification),
            (Project, ProjectFinalization),
        ],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(ProjectFinalization, PrerequisiteScope::SameTarget)],
    },
    PlanGeneration => "plan_generation" {
        target: Project,
        executor: ExternalEffect,
        outcome: Generation,
        verification: Project,
        profile: None,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        basis_transition: FinalizationSource,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(ProjectReview, PrerequisiteScope::SameTarget)],
    },
    ProjectPublication => "project_publication" {
        target: Project,
        executor: ExternalEffect,
        outcome: Publication,
        verification: Project,
        profile: None,
        active: true,
        optional: false,
        terminal: true,
        rework: [],
        basis_transition: ReadOnly,
        assignment_basis: Lifecycle,
        requires_resolved_findings: false,
        prerequisites: [(PlanGeneration, PrerequisiteScope::SameTarget)],
    },
    Adjudication => "adjudication" {
        target: Finding,
        executor: Reviewer,
        outcome: Adjudication,
        verification: None,
        profile: Adjudicator,
        active: true,
        optional: true,
        terminal: false,
        rework: [],
        basis_transition: ReadOnly,
        assignment_basis: SourceReview,
        requires_resolved_findings: false,
        prerequisites: [],
    },
}

/// Why a declaration is structurally invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DeclarationError {
    TooManyActions,
    DuplicateAction,
    DuplicateWireName,
    MissingTerminal,
    DuplicateTerminal,
    DuplicatePrecedence,
    NonMonotonicPrecedence,
    DanglingPrerequisite,
    InvalidExecutorPolicy,
    InvalidProfilePolicy,
    InvalidVerificationPolicy,
    InvalidBasisTransition,
    InvalidAssignmentBasis,
    InvalidResolutionPolicy,
    InvalidTerminalPolicy,
    PrecedenceCycle,
    UnreachableCompletion,
}

/// Returns active actions in their declared precedence order.
pub(crate) fn declaration() -> impl Clone + Iterator<Item = &'static ActionSpec> {
    ACTIONS.iter().filter(|spec| spec.active)
}

/// Returns the complete compiled declaration, including inactive history.
pub(crate) const fn declaration_specs() -> &'static [ActionSpec] {
    ACTIONS
}

/// Resolves the declaration-owned order for a known action.
pub(crate) fn action_precedence_in(actions: &[ActionSpec], action: ActionKind) -> u16 {
    known_action_spec_in(actions, action).map_or(u16::MAX, |spec| spec.precedence())
}

/// The uniquely declared candidate-package review action.
pub(crate) fn candidate_package_action() -> ActionKind {
    declaration()
        .find(|spec| spec.assignment_basis == AssignmentBasisMode::CandidatePackage)
        .map(|spec| spec.action)
        .expect("compile-time validation requires one candidate-package action")
}

/// Resolves one action only when it may grant new authority in this binary.
pub(crate) fn action_spec(action: ActionKind) -> Option<&'static ActionSpec> {
    action_spec_in(ACTIONS, action)
}

/// Resolves a known definition, including an action disabled in this binary.
pub(crate) fn known_action_spec(action: ActionKind) -> Option<&'static ActionSpec> {
    known_action_spec_in(ACTIONS, action)
}

fn action_spec_in(actions: &[ActionSpec], action: ActionKind) -> Option<&ActionSpec> {
    known_action_spec_in(actions, action).filter(|spec| spec.active)
}

fn known_action_spec_in(actions: &[ActionSpec], action: ActionKind) -> Option<&ActionSpec> {
    actions
        .iter()
        .find(|candidate| candidate.action.identity() == action.identity())
}

const fn known_action_position(actions: &[ActionSpec], action: ActionKind) -> Option<usize> {
    let mut index = 0;
    while index < actions.len() {
        if actions[index].action.identity() == action.identity() {
            return Some(index);
        }
        index += 1;
    }
    None
}

const fn action_position(actions: &[ActionSpec], action: ActionKind) -> Option<usize> {
    let mut index = 0;
    while index < actions.len() {
        if actions[index].active && actions[index].action.identity() == action.identity() {
            return Some(index);
        }
        index += 1;
    }
    None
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
        ProfileId::ArchitecturalReviewer => {
            matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::ArchitecturalReview)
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
            OutcomePolicy::Review
                | OutcomePolicy::ArchitecturalReview
                | OutcomePolicy::Adjudication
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
        OutcomePolicy::ArchitecturalReview | OutcomePolicy::Adjudication => {
            matches!(action.verification, VerificationProfile::None)
        }
        OutcomePolicy::Verification
        | OutcomePolicy::Publication
        | OutcomePolicy::Cleanup
        | OutcomePolicy::Finalization
        | OutcomePolicy::Generation => !matches!(action.verification, VerificationProfile::None),
    }
}

const fn is_assignment_basis_valid(action: ActionSpec) -> bool {
    match action.assignment_basis {
        AssignmentBasisMode::CandidatePackage => {
            matches!(action.target, TargetKind::Candidate)
                && matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Review)
        }
        AssignmentBasisMode::Lifecycle => !matches!(action.target, TargetKind::Candidate),
        AssignmentBasisMode::SourceReview => {
            matches!(action.target, TargetKind::Finding)
                && matches!(action.executor, ExecutorKind::Reviewer)
                && matches!(action.outcome, OutcomePolicy::Adjudication)
        }
    }
}

const fn is_basis_transition_valid(action: ActionSpec) -> bool {
    match action.basis_transition {
        BasisTransitionPolicy::ReadOnly => !matches!(
            action.outcome,
            OutcomePolicy::Implementation | OutcomePolicy::Finalization | OutcomePolicy::Generation
        ),
        BasisTransitionPolicy::ImplementationSource => {
            matches!(action.outcome, OutcomePolicy::Implementation)
                && matches!(action.executor, ExecutorKind::Worker)
        }
        BasisTransitionPolicy::FinalizationSource => {
            matches!(
                action.outcome,
                OutcomePolicy::Finalization | OutcomePolicy::Generation
            ) && matches!(action.executor, ExecutorKind::ExternalEffect)
        }
    }
}

const fn is_terminal_valid(action: ActionSpec) -> bool {
    !action.terminal
        || (!action.optional
            && matches!(action.target, TargetKind::Project)
            && matches!(action.executor, ExecutorKind::ExternalEffect)
            && matches!(action.outcome, OutcomePolicy::Publication))
}

const fn strings_equal(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

const fn is_dependency_scope(scope: PrerequisiteScope) -> bool {
    matches!(scope, PrerequisiteScope::Dependencies(_))
}

const fn entity_kinds_equal(left: crate::EntityKind, right: crate::EntityKind) -> bool {
    matches!(
        (left, right),
        (crate::EntityKind::Project, crate::EntityKind::Project)
            | (crate::EntityKind::Initiative, crate::EntityKind::Initiative)
            | (crate::EntityKind::Sequence, crate::EntityKind::Sequence)
            | (crate::EntityKind::Cycle, crate::EntityKind::Cycle)
            | (crate::EntityKind::Task, crate::EntityKind::Task)
    )
}

/// Validates a declaration using only const-evaluable operations.
pub(crate) const fn validate_declaration(actions: &[ActionSpec]) -> Result<(), DeclarationError> {
    if actions.len() > MAX_DECLARED_ACTIONS {
        return Err(DeclarationError::TooManyActions);
    }

    let mut terminal = None;
    let mut candidate_package_actions = 0_usize;
    let mut resolution_guard_actions = 0_usize;
    let mut index = 0;
    while index < actions.len() {
        let action = actions[index];
        let mut other = 0;
        while other < index {
            if actions[other].action.identity() == action.action.identity() {
                return Err(DeclarationError::DuplicateAction);
            }
            if strings_equal(
                actions[other].action.canonical_name(),
                action.action.canonical_name(),
            ) {
                return Err(DeclarationError::DuplicateWireName);
            }
            if actions[other].precedence == action.precedence {
                return Err(DeclarationError::DuplicatePrecedence);
            }
            other += 1;
        }
        if index > 0 && actions[index - 1].precedence >= action.precedence {
            return Err(DeclarationError::NonMonotonicPrecedence);
        }

        if action.active && action.terminal {
            if terminal.is_some() {
                return Err(DeclarationError::DuplicateTerminal);
            }
            terminal = Some(index);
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
        if !is_basis_transition_valid(action) {
            return Err(DeclarationError::InvalidBasisTransition);
        }
        if !is_assignment_basis_valid(action) {
            return Err(DeclarationError::InvalidAssignmentBasis);
        }
        if action.active
            && matches!(
                action.assignment_basis,
                AssignmentBasisMode::CandidatePackage
            )
        {
            candidate_package_actions += 1;
        }
        if action.requires_resolved_findings {
            if !action.active
                || !matches!(action.target, TargetKind::Project)
                || !matches!(action.outcome, OutcomePolicy::Finalization)
            {
                return Err(DeclarationError::InvalidResolutionPolicy);
            }
            resolution_guard_actions += 1;
        }
        if matches!(
            action.outcome,
            OutcomePolicy::Review | OutcomePolicy::ArchitecturalReview
        ) != !action.rework_routes.is_empty()
        {
            return Err(DeclarationError::InvalidResolutionPolicy);
        }
        if !is_terminal_valid(action) {
            return Err(DeclarationError::InvalidTerminalPolicy);
        }
        index += 1;
    }

    let Some(terminal) = terminal else {
        return Err(DeclarationError::MissingTerminal);
    };

    let mut reachability = [0_u64; MAX_DECLARED_ACTIONS];
    index = 0;
    while index < actions.len() {
        if !actions[index].active {
            index += 1;
            continue;
        }
        let mut requirement_index = 0;
        while requirement_index < actions[index].prerequisites.len() {
            let requirement = actions[index].prerequisites[requirement_index];
            let Some(predecessor) = action_position(actions, requirement.action) else {
                return Err(DeclarationError::DanglingPrerequisite);
            };

            // Dependency-target edges are validated on concrete instances. At
            // the kind level they intentionally loop to prior cycles or tasks.
            if !is_dependency_scope(requirement.scope) {
                reachability[predecessor] |= 1_u64 << index;
            }
            requirement_index += 1;
        }
        let routes = actions[index].rework_routes();
        let mut route_index = 0;
        while route_index < routes.len() {
            let route = routes[route_index];
            let mut prior = 0;
            while prior < route_index {
                if entity_kinds_equal(routes[prior].subject(), route.subject()) {
                    return Err(DeclarationError::InvalidResolutionPolicy);
                }
                prior += 1;
            }
            let Some(rework_index) = known_action_position(actions, route.action()) else {
                return Err(DeclarationError::DanglingPrerequisite);
            };
            let rework_spec = &actions[rework_index];
            if actions[index].active && !rework_spec.active {
                return Err(DeclarationError::DanglingPrerequisite);
            }
            let candidate_retry = matches!(
                actions[index].assignment_basis,
                AssignmentBasisMode::CandidatePackage
            ) && matches!(
                rework_spec.assignment_basis,
                AssignmentBasisMode::CandidatePackage
            ) && actions[index].action.identity()
                == rework_spec.action.identity();
            if (!candidate_retry
                && (!matches!(rework_spec.assignment_basis, AssignmentBasisMode::Lifecycle)
                    || !rework_spec.target.matches(route.subject())))
                || rework_spec.precedence > actions[index].precedence
            {
                return Err(DeclarationError::InvalidResolutionPolicy);
            }
            route_index += 1;
        }
        index += 1;
    }

    if candidate_package_actions != 1 {
        return Err(DeclarationError::InvalidAssignmentBasis);
    }
    if resolution_guard_actions != 1 {
        return Err(DeclarationError::InvalidResolutionPolicy);
    }

    let mut pivot = 0;
    while pivot < actions.len() {
        let mut source = 0;
        while source < actions.len() {
            if reachability[source] & (1_u64 << pivot) != 0 {
                reachability[source] |= reachability[pivot];
            }
            source += 1;
        }
        pivot += 1;
    }

    index = 0;
    while index < actions.len() {
        if actions[index].active && reachability[index] & (1_u64 << index) != 0 {
            return Err(DeclarationError::PrecedenceCycle);
        }
        index += 1;
    }

    index = 0;
    while index < actions.len() {
        let action = actions[index];
        if action.active
            && !action.optional
            && index != terminal
            && reachability[index] & (1_u64 << terminal) == 0
        {
            return Err(DeclarationError::UnreachableCompletion);
        }
        index += 1;
    }

    Ok(())
}

const _: () = match validate_declaration(ACTIONS) {
    Ok(()) => (),
    Err(DeclarationError::TooManyActions) => panic!("workflow declares too many actions"),
    Err(DeclarationError::DuplicateAction) => panic!("workflow action identity is duplicated"),
    Err(DeclarationError::DuplicateWireName) => {
        panic!("workflow action wire identity is duplicated")
    }
    Err(DeclarationError::MissingTerminal) => panic!("workflow has no terminal action"),
    Err(DeclarationError::DuplicateTerminal) => panic!("workflow has multiple terminal actions"),
    Err(DeclarationError::DuplicatePrecedence) => {
        panic!("workflow action precedence is ambiguous")
    }
    Err(DeclarationError::NonMonotonicPrecedence) => {
        panic!("workflow declaration is not in precedence order")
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
    Err(DeclarationError::InvalidBasisTransition) => {
        panic!("workflow outcome and basis-transition policies contradict")
    }
    Err(DeclarationError::InvalidAssignmentBasis) => {
        panic!("workflow assignment basis contradicts its target or executor")
    }
    Err(DeclarationError::InvalidResolutionPolicy) => {
        panic!("workflow requires exactly one project finalization resolution guard")
    }
    Err(DeclarationError::InvalidTerminalPolicy) => {
        panic!("workflow terminal policy contradicts its target or outcome")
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
    fn invocation_generates_identity_serde_and_complete_active_matrix() {
        assert_eq!(validate_declaration(ACTIONS), Ok(()));
        let declaration = declaration().collect::<Vec<_>>();
        assert_eq!(declaration.len(), ACTIONS.len());
        assert!(
            declaration
                .windows(2)
                .all(|pair| pair[0].precedence() < pair[1].precedence())
        );
        assert_eq!(
            serde_json::to_string(&ActionKind::CycleCleanup).expect("serialize"),
            "\"cycle_cleanup\""
        );
        assert_eq!(
            serde_json::from_str::<ActionKind>("\"cycle_cleanup\"").expect("deserialize"),
            ActionKind::CycleCleanup
        );
        assert_eq!(ActionKind::CycleCleanup.canonical_name(), "cycle_cleanup");
        assert_eq!(
            action_spec(ActionKind::PlanningReview)
                .expect("active")
                .assignment_basis(),
            AssignmentBasisMode::CandidatePackage
        );
    }

    #[test]
    fn duplicate_identity_precedence_and_dangling_links_are_rejected() {
        let mut duplicate_identity = ACTIONS.to_vec();
        duplicate_identity[1].action = duplicate_identity[0].action;
        assert_eq!(
            validate_declaration(&duplicate_identity),
            Err(DeclarationError::DuplicateAction)
        );

        let mut duplicate_precedence = ACTIONS.to_vec();
        duplicate_precedence[1].precedence = duplicate_precedence[0].precedence;
        assert_eq!(
            validate_declaration(&duplicate_precedence),
            Err(DeclarationError::DuplicatePrecedence)
        );

        let mut dangling = ACTIONS.to_vec();
        dangling[0].active = false;
        assert_eq!(
            validate_declaration(&dangling),
            Err(DeclarationError::DanglingPrerequisite)
        );
    }

    #[test]
    fn policy_contradictions_are_rejected() {
        let mut executor = ACTIONS.to_vec();
        executor[1].executor = ExecutorKind::Coordinator;
        assert_eq!(
            validate_declaration(&executor),
            Err(DeclarationError::InvalidExecutorPolicy)
        );

        let mut profile = ACTIONS.to_vec();
        profile[1].profile = ProfileId::PlanningReviewer;
        assert_eq!(
            validate_declaration(&profile),
            Err(DeclarationError::InvalidProfilePolicy)
        );

        let mut verification = ACTIONS.to_vec();
        verification[3].verification = VerificationProfile::None;
        assert_eq!(
            validate_declaration(&verification),
            Err(DeclarationError::InvalidVerificationPolicy)
        );

        let mut basis = ACTIONS.to_vec();
        basis[1].basis_transition = BasisTransitionPolicy::ReadOnly;
        assert_eq!(
            validate_declaration(&basis),
            Err(DeclarationError::InvalidBasisTransition)
        );

        let mut assignment = ACTIONS.to_vec();
        assignment[1].assignment_basis = AssignmentBasisMode::CandidatePackage;
        assert_eq!(
            validate_declaration(&assignment),
            Err(DeclarationError::InvalidAssignmentBasis)
        );

        let mut terminal = ACTIONS.to_vec();
        terminal[13].optional = true;
        assert_eq!(
            validate_declaration(&terminal),
            Err(DeclarationError::InvalidTerminalPolicy)
        );
    }

    #[test]
    fn cycles_and_unreachable_actions_are_rejected() {
        const CYCLE: &[PrerequisiteSpec] = &[prerequisite(
            ActionKind::ProjectPublication,
            PrerequisiteScope::SameTarget,
        )];
        let mut cyclic = ACTIONS.to_vec();
        cyclic[0].prerequisites = CYCLE;
        assert_eq!(
            validate_declaration(&cyclic),
            Err(DeclarationError::PrecedenceCycle)
        );

        let mut unreachable = ACTIONS.to_vec();
        unreachable[1].prerequisites = &[];
        assert_eq!(
            validate_declaration(&unreachable),
            Err(DeclarationError::UnreachableCompletion)
        );
    }

    #[test]
    fn deactivation_preserves_known_identity_but_removes_live_authority() {
        let mut changed = ACTIONS.to_vec();
        let adjudication = changed
            .iter_mut()
            .find(|spec| spec.action == ActionKind::Adjudication)
            .expect("known optional action");
        adjudication.active = false;

        assert_eq!(validate_declaration(&changed), Ok(()));
        assert!(action_spec_in(&changed, ActionKind::Adjudication).is_none());
        assert!(known_action_spec_in(&changed, ActionKind::Adjudication).is_some());
        assert_eq!(
            serde_json::from_str::<ActionKind>("\"adjudication\"").expect("historical identity"),
            ActionKind::Adjudication
        );
    }

    #[test]
    fn an_optional_registry_extension_needs_no_consumer_index() {
        let extension = *ACTIONS.last().expect("optional extension");
        let mut changed = ACTIONS[..ACTIONS.len() - 1].to_vec();
        assert_eq!(validate_declaration(&changed), Ok(()));

        changed.push(extension);
        assert_eq!(validate_declaration(&changed), Ok(()));
        assert_eq!(
            known_action_spec_in(&changed, extension.action()),
            Some(&extension)
        );
    }

    #[test]
    fn declaration_order_drives_precedence_without_consumer_indexes() {
        let mut changed = ACTIONS.to_vec();
        changed.swap(0, 1);
        changed[0].precedence = 10;
        changed[1].precedence = 20;

        assert_eq!(validate_declaration(&changed), Ok(()));
        assert_eq!(changed[0].action(), ActionKind::TaskImplementation);
        assert_eq!(changed[1].action(), ActionKind::PlanningReview);
        assert_eq!(
            known_action_spec_in(&changed, ActionKind::PlanningReview)
                .expect("known")
                .precedence(),
            20
        );
    }

    #[test]
    fn declaration_owns_same_version_rework_routing() {
        assert_eq!(
            known_action_spec(ActionKind::TaskReview)
                .expect("declared task review")
                .rework_action_for(crate::EntityKind::Task),
            Some(ActionKind::TaskImplementation)
        );
        assert_eq!(
            known_action_spec(ActionKind::CycleReview)
                .expect("declared cycle review")
                .rework_action_for(crate::EntityKind::Task),
            Some(ActionKind::TaskImplementation)
        );
        assert_eq!(
            known_action_spec(ActionKind::CycleReview)
                .expect("declared cycle review")
                .rework_action_for(crate::EntityKind::Cycle),
            Some(ActionKind::CycleVerification)
        );

        const SELF_REVIEW: &[ReworkRoute] =
            &[rework(crate::EntityKind::Task, ActionKind::TaskReview)];
        let mut changed = ACTIONS.to_vec();
        let task_review = changed
            .iter_mut()
            .find(|spec| spec.action == ActionKind::TaskReview)
            .expect("declared task review");
        task_review.rework_routes = SELF_REVIEW;
        assert_eq!(validate_declaration(&changed), Ok(()));
        assert_eq!(
            known_action_spec_in(&changed, ActionKind::TaskReview)
                .expect("changed task review")
                .rework_action_for(crate::EntityKind::Task),
            Some(ActionKind::TaskReview)
        );

        const WRONG_TARGET: &[ReworkRoute] = &[rework(
            crate::EntityKind::Task,
            ActionKind::CycleVerification,
        )];
        let mut wrong_target = ACTIONS.to_vec();
        wrong_target
            .iter_mut()
            .find(|spec| spec.action == ActionKind::TaskReview)
            .expect("declared task review")
            .rework_routes = WRONG_TARGET;
        assert_eq!(
            validate_declaration(&wrong_target),
            Err(DeclarationError::InvalidResolutionPolicy)
        );

        const LATER_ACTION: &[ReworkRoute] =
            &[rework(crate::EntityKind::Cycle, ActionKind::CycleCleanup)];
        let mut later_action = ACTIONS.to_vec();
        later_action
            .iter_mut()
            .find(|spec| spec.action == ActionKind::CycleReview)
            .expect("declared cycle review")
            .rework_routes = LATER_ACTION;
        assert_eq!(
            validate_declaration(&later_action),
            Err(DeclarationError::InvalidResolutionPolicy)
        );

        let mut missing = ACTIONS.to_vec();
        missing
            .iter_mut()
            .find(|spec| spec.action == ActionKind::TaskReview)
            .expect("declared task review")
            .rework_routes = &[];
        assert_eq!(
            validate_declaration(&missing),
            Err(DeclarationError::InvalidResolutionPolicy)
        );

        const MEANINGLESS: &[ReworkRoute] = &[rework(
            crate::EntityKind::Task,
            ActionKind::TaskImplementation,
        )];
        let mut meaningless = ACTIONS.to_vec();
        meaningless
            .iter_mut()
            .find(|spec| spec.action == ActionKind::TaskImplementation)
            .expect("declared implementation")
            .rework_routes = MEANINGLESS;
        assert_eq!(
            validate_declaration(&meaningless),
            Err(DeclarationError::InvalidResolutionPolicy)
        );
    }

    #[test]
    fn persisted_action_order_is_independent_of_live_precedence() {
        assert!(
            known_action_spec(ActionKind::TaskReview)
                .expect("task review")
                .precedence()
                < known_action_spec(ActionKind::CycleVerification)
                    .expect("cycle verification")
                    .precedence()
        );
        let mut persisted = vec![ActionKind::TaskReview, ActionKind::CycleVerification];
        persisted.sort_unstable();
        assert_eq!(
            persisted,
            vec![ActionKind::CycleVerification, ActionKind::TaskReview]
        );
        let wire = serde_json::to_string(&persisted).expect("persisted action list");

        let mut reordered = ACTIONS.to_vec();
        reordered.swap(2, 3);
        reordered[2].precedence = 30;
        reordered[3].precedence = 40;
        assert_eq!(validate_declaration(&reordered), Ok(()));
        assert_eq!(
            serde_json::from_str::<Vec<ActionKind>>(&wire).expect("historical action list"),
            persisted
        );
    }
}

#[cfg(test)]
#[path = "workflow_declaration_rederivation_tests.rs"]
mod declaration_rederivation_tests;
