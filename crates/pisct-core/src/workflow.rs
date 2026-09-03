//! Closed workflow declaration and its compile-time structural checks.

use serde::{Deserialize, Serialize};

use crate::model::{ExecutorKind, VerificationProfile};

mod completion;

pub use completion::CompletionContractRevision;
use completion::completion_contract;
pub(crate) use completion::{AssignmentBasisMode, BasisTransitionPolicy, OutcomePolicy, ProfileId};
pub(crate) use completion::{
    CompletionContract, CompletionContractId, CompletionContractReference,
};

const MAX_DECLARED_ACTIONS: usize = u64::BITS as usize;

/// The kind of domain object on which an action operates.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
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
    completion: CompletionContractId,
    precedence: u16,
    active: bool,
    optional: bool,
    terminal: bool,
    rework_routes: &'static [ReworkRoute],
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
        completion_contract(self.completion).executor()
    }

    pub(crate) const fn completion_contract(self) -> CompletionContractReference {
        CompletionContractReference::current(self.completion)
    }

    pub(crate) const fn outcome(self) -> OutcomePolicy {
        completion_contract(self.completion).outcome()
    }

    pub(crate) const fn verification(self) -> VerificationProfile {
        completion_contract(self.completion).verification()
    }

    pub(crate) const fn profile(self) -> ProfileId {
        completion_contract(self.completion).profile()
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
        completion_contract(self.completion).basis_transition()
    }

    pub(crate) const fn assignment_basis(self) -> AssignmentBasisMode {
        completion_contract(self.completion).assignment_basis()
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
                completion: $completion:ident,
                active: $active:literal,
                optional: $optional:literal,
                terminal: $terminal:literal,
                rework: [$(($rework_subject:ident, $rework_action:ident)),* $(,)?],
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
                    completion: CompletionContractId::$completion,
                    precedence: (ActionKind::$action as u16 + 1) * 10,
                    active: $active,
                    optional: $optional,
                    terminal: $terminal,
                    rework_routes: &[
                        $(rework(crate::EntityKind::$rework_subject, ActionKind::$rework_action),)*
                    ],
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
        completion: PlanningReview,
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
        requires_resolved_findings: false,
        prerequisites: [],
    },
    TaskImplementation => "task_implementation" {
        target: Task,
        completion: TaskImplementation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [
            (PlanningReview, PrerequisiteScope::SelectedPlanning),
            (TaskReview, PrerequisiteScope::Dependencies(TargetKind::Task)),
            (CycleCleanup, PrerequisiteScope::Dependencies(TargetKind::Cycle)),
        ],
    },
    TaskReview => "task_review" {
        target: Task,
        completion: TaskReview,
        active: true,
        optional: false,
        terminal: false,
        rework: [(Task, TaskImplementation)],
        requires_resolved_findings: false,
        prerequisites: [(TaskImplementation, PrerequisiteScope::SameTarget)],
    },
    CycleVerification => "cycle_verification" {
        target: Cycle,
        completion: ManagedCycleVerification,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [(TaskReview, PrerequisiteScope::Descendants(TargetKind::Task))],
    },
    CycleReview => "cycle_review" {
        target: Cycle,
        completion: CycleReview,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
        ],
        requires_resolved_findings: false,
        prerequisites: [(CycleVerification, PrerequisiteScope::SameTarget)],
    },
    CyclePublication => "cycle_publication" {
        target: Cycle,
        completion: ManagedCyclePublication,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [(CycleReview, PrerequisiteScope::SameTarget)],
    },
    CycleCleanup => "cycle_cleanup" {
        target: Cycle,
        completion: ManagedCycleCleanup,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [(CyclePublication, PrerequisiteScope::SameTarget)],
    },
    InitiativeVerification => "initiative_verification" {
        target: Initiative,
        completion: ManagedInitiativeVerification,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [(CycleCleanup, PrerequisiteScope::Descendants(TargetKind::Cycle))],
    },
    InitiativeReview => "initiative_review" {
        target: Initiative,
        completion: InitiativeReview,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
            (Initiative, InitiativeVerification),
        ],
        requires_resolved_findings: false,
        prerequisites: [(InitiativeVerification, PrerequisiteScope::SameTarget)],
    },
    ArchitecturalReview => "architectural_review" {
        target: Initiative,
        completion: ArchitecturalReview,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
            (Initiative, InitiativeVerification),
        ],
        requires_resolved_findings: false,
        prerequisites: [(InitiativeReview, PrerequisiteScope::SameTarget)],
    },
    ProjectFinalization => "project_finalization" {
        target: Project,
        completion: ManagedProjectFinalization,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: true,
        prerequisites: [(ArchitecturalReview, PrerequisiteScope::Descendants(TargetKind::Initiative))],
    },
    ProjectReview => "project_review" {
        target: Project,
        completion: ProjectReview,
        active: true,
        optional: false,
        terminal: false,
        rework: [
            (Task, TaskImplementation),
            (Cycle, CycleVerification),
            (Initiative, InitiativeVerification),
            (Project, ProjectFinalization),
        ],
        requires_resolved_findings: false,
        prerequisites: [(ProjectFinalization, PrerequisiteScope::SameTarget)],
    },
    PlanGeneration => "plan_generation" {
        target: Project,
        completion: ManagedPlanGeneration,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [(ProjectReview, PrerequisiteScope::SameTarget)],
    },
    ProjectPublication => "project_publication" {
        target: Project,
        completion: ManagedProjectPublication,
        active: true,
        optional: false,
        terminal: true,
        rework: [],
        requires_resolved_findings: false,
        prerequisites: [(PlanGeneration, PrerequisiteScope::SameTarget)],
    },
    Adjudication => "adjudication" {
        target: Finding,
        completion: Adjudication,
        active: true,
        optional: true,
        terminal: false,
        rework: [],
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
        .find(|spec| spec.assignment_basis() == AssignmentBasisMode::CandidatePackage)
        .map(|spec| spec.action())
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

const fn is_assignment_target_valid(action: ActionSpec) -> bool {
    match action.assignment_basis() {
        AssignmentBasisMode::CandidatePackage => matches!(action.target, TargetKind::Candidate),
        AssignmentBasisMode::Lifecycle => !matches!(action.target, TargetKind::Candidate),
        AssignmentBasisMode::SourceReview => matches!(action.target, TargetKind::Finding),
    }
}

const fn is_terminal_valid(action: ActionSpec) -> bool {
    !action.terminal
        || (!action.optional
            && matches!(action.target, TargetKind::Project)
            && matches!(action.executor(), ExecutorKind::ExternalEffect)
            && matches!(action.outcome(), OutcomePolicy::Publication))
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

        if !is_assignment_target_valid(action) {
            return Err(DeclarationError::InvalidAssignmentBasis);
        }
        if action.active
            && matches!(
                action.assignment_basis(),
                AssignmentBasisMode::CandidatePackage
            )
        {
            candidate_package_actions += 1;
        }
        if action.requires_resolved_findings {
            if !action.active
                || !matches!(action.target, TargetKind::Project)
                || !matches!(action.outcome(), OutcomePolicy::Finalization)
            {
                return Err(DeclarationError::InvalidResolutionPolicy);
            }
            resolution_guard_actions += 1;
        }
        if matches!(
            action.outcome(),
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
                actions[index].assignment_basis(),
                AssignmentBasisMode::CandidatePackage
            ) && matches!(
                rework_spec.assignment_basis(),
                AssignmentBasisMode::CandidatePackage
            ) && actions[index].action.identity()
                == rework_spec.action.identity();
            if (!candidate_retry
                && (!matches!(
                    rework_spec.assignment_basis(),
                    AssignmentBasisMode::Lifecycle
                ) || !rework_spec.target.matches(route.subject())))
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
#[path = "workflow_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workflow_declaration_rederivation_tests.rs"]
mod declaration_rederivation_tests;
