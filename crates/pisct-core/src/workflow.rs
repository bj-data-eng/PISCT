//! Closed workflow declaration and its compile-time structural checks.

use serde::{Deserialize, Serialize};

use crate::model::{ExecutorKind, VerificationProfile};

mod completion;

pub use completion::CompletionContractRevision;
pub(crate) use completion::SourcePayloadCapability;
use completion::completion_contract;
pub(crate) use completion::{
    ArtifactClassification, ArtifactRequirement, CompletionClaims, CompletionContract,
    CompletionContractId, CompletionContractReference, CompletionFindingDisposition,
    CompletionSubmission, FindingCapability,
};
pub(crate) use completion::{AssignmentBasisMode, BasisTransitionPolicy, OutcomePolicy, ProfileId};

const MAX_DECLARED_ACTIONS: usize = u64::BITS as usize;

/// The kind of domain object on which an action operates.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub(crate) enum TargetKind {
    Candidate,
    Task,
    Sequence,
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
                | (Self::Sequence, crate::EntityKind::Sequence)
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

/// How findings emitted by one completion are resolved.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ResolutionPolicy {
    None,
    Findings {
        disposition: FindingDisposition,
        allow_same_version: bool,
        closure: ResolutionClosurePolicy,
    },
    Adjudication,
}

/// One target-kind override for finding-resolution closure.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct ResolutionClosureRoute {
    target: TargetKind,
    closure: ResolutionClosure,
}

impl ResolutionClosureRoute {
    pub(crate) const fn new(target: TargetKind, closure: ResolutionClosure) -> Self {
        Self { target, closure }
    }
}

/// How one selected resolution path proves completion.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ResolutionClosure {
    Target,
    Ancestor(TargetKind),
    Descendants(TargetKind),
}

/// Declaration-owned translation from selected remediation paths to lifecycle
/// targets whose closure resolves the finding.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct ResolutionClosurePolicy {
    default: ResolutionClosure,
    routes: &'static [ResolutionClosureRoute],
}

impl ResolutionClosurePolicy {
    pub(crate) const fn exact(routes: &'static [ResolutionClosureRoute]) -> Self {
        Self {
            default: ResolutionClosure::Target,
            routes,
        }
    }

    pub(crate) const fn through(close_through: TargetKind) -> Self {
        Self {
            default: ResolutionClosure::Ancestor(close_through),
            routes: &[],
        }
    }

    pub(crate) fn closure_for(self, target: crate::EntityKind) -> Option<ResolutionClosure> {
        let target = match target {
            crate::EntityKind::Project => TargetKind::Project,
            crate::EntityKind::Initiative => TargetKind::Initiative,
            crate::EntityKind::Sequence => TargetKind::Sequence,
            crate::EntityKind::Cycle => TargetKind::Cycle,
            crate::EntityKind::Task => TargetKind::Task,
        };
        resolution_closure_for_target_kind(self, target)
    }
}

/// Declaration-owned class used by generic resolution rules.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum FindingDisposition {
    Standard,
    Escalation,
}

impl FindingDisposition {
    pub(crate) const fn canonical_name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Escalation => "escalation",
        }
    }
}

/// When unresolved findings prevent authority for an action.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ResolutionGuardMode {
    Admission,
    Closure,
}

impl ResolutionGuardMode {
    pub(crate) const fn canonical_name(self) -> &'static str {
        match self {
            Self::Admission => "admission",
            Self::Closure => "closure",
        }
    }
}

/// Public blocker semantics selected by a declaration-owned guard.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum ResolutionBlocker {
    Finding,
    Escalation,
}

impl ResolutionBlocker {
    pub(crate) const fn canonical_name(self) -> &'static str {
        match self {
            Self::Finding => "unresolved_finding",
            Self::Escalation => "unresolved_escalation",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct ResolutionGuard {
    disposition: FindingDisposition,
    mode: ResolutionGuardMode,
    blocker: ResolutionBlocker,
}

impl ResolutionGuard {
    pub(crate) const fn new(
        disposition: FindingDisposition,
        mode: ResolutionGuardMode,
        blocker: ResolutionBlocker,
    ) -> Self {
        Self {
            disposition,
            mode,
            blocker,
        }
    }

    pub(crate) const fn disposition(self) -> FindingDisposition {
        self.disposition
    }
    pub(crate) const fn mode(self) -> ResolutionGuardMode {
        self.mode
    }
    pub(crate) const fn blocker(self) -> ResolutionBlocker {
        self.blocker
    }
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
    resolution: ResolutionPolicy,
    resolution_guards: &'static [ResolutionGuard],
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

    pub(crate) const fn finding_capability(self) -> FindingCapability {
        completion_contract(self.completion).finding_capability()
    }

    pub(crate) const fn candidate_review(self) -> bool {
        completion_contract(self.completion).candidate_review()
    }

    pub(crate) const fn resolution(self) -> ResolutionPolicy {
        self.resolution
    }

    pub(crate) const fn resolution_guards(self) -> &'static [ResolutionGuard] {
        self.resolution_guards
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
                resolution: $resolution:expr,
                resolution_guards: [$($resolution_guard:expr),* $(,)?],
                prerequisites: [$(($required:ident, $scope:expr)),* $(,)?],
            }
        ),* $(,)?
    ) => {
        $(reject_author_action!($action);)*

        /// Closed action identities known to this binary, including inactive history.
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
        #[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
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
                    resolution: $resolution,
                    resolution_guards: &[$($resolution_guard,)*],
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
const SEQUENCE_RESOLUTION_CLOSURE: &[ResolutionClosureRoute] = &[ResolutionClosureRoute::new(
    TargetKind::Sequence,
    ResolutionClosure::Descendants(TargetKind::Cycle),
)];
const STANDARD_RESOLUTION_CLOSURE: ResolutionClosurePolicy =
    ResolutionClosurePolicy::exact(SEQUENCE_RESOLUTION_CLOSURE);
const INITIATIVE_RESOLUTION_CLOSURE: ResolutionClosurePolicy =
    ResolutionClosurePolicy::through(TargetKind::Initiative);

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
        resolution: ResolutionPolicy::Findings {
            disposition: FindingDisposition::Standard,
            allow_same_version: true,
            closure: STANDARD_RESOLUTION_CLOSURE,
        },
        resolution_guards: [],
        prerequisites: [],
    },
    TaskImplementation => "task_implementation" {
        target: Task,
        completion: TaskImplementation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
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
        resolution: ResolutionPolicy::Findings {
            disposition: FindingDisposition::Standard,
            allow_same_version: true,
            closure: STANDARD_RESOLUTION_CLOSURE,
        },
        resolution_guards: [],
        prerequisites: [(TaskImplementation, PrerequisiteScope::SameTarget)],
    },
    CycleVerification => "cycle_verification" {
        target: Cycle,
        completion: CycleVerificationAttestation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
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
        resolution: ResolutionPolicy::Findings {
            disposition: FindingDisposition::Standard,
            allow_same_version: true,
            closure: STANDARD_RESOLUTION_CLOSURE,
        },
        resolution_guards: [],
        prerequisites: [(CycleVerification, PrerequisiteScope::SameTarget)],
    },
    CyclePublication => "cycle_publication" {
        target: Cycle,
        completion: CyclePublicationAttestation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
        prerequisites: [(CycleReview, PrerequisiteScope::SameTarget)],
    },
    CycleCleanup => "cycle_cleanup" {
        target: Cycle,
        completion: CycleCleanupAttestation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
        prerequisites: [(CyclePublication, PrerequisiteScope::SameTarget)],
    },
    InitiativeVerification => "initiative_verification" {
        target: Initiative,
        completion: InitiativeVerificationAttestation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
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
        resolution: ResolutionPolicy::Findings {
            disposition: FindingDisposition::Standard,
            allow_same_version: true,
            closure: STANDARD_RESOLUTION_CLOSURE,
        },
        resolution_guards: [],
        prerequisites: [(InitiativeVerification, PrerequisiteScope::SameTarget)],
    },
    ArchitecturalReview => "architectural_review" {
        target: Initiative,
        completion: ArchitecturalReview,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::Findings {
            disposition: FindingDisposition::Escalation,
            allow_same_version: false,
            closure: INITIATIVE_RESOLUTION_CLOSURE,
        },
        resolution_guards: [],
        prerequisites: [(InitiativeReview, PrerequisiteScope::SameTarget)],
    },
    ProjectFinalization => "project_finalization" {
        target: Project,
        completion: ProjectFinalizationAttestation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [
            ResolutionGuard::new(
                FindingDisposition::Standard,
                ResolutionGuardMode::Admission,
                ResolutionBlocker::Finding,
            ),
            ResolutionGuard::new(
                FindingDisposition::Escalation,
                ResolutionGuardMode::Closure,
                ResolutionBlocker::Escalation,
            ),
        ],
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
        resolution: ResolutionPolicy::Findings {
            disposition: FindingDisposition::Standard,
            allow_same_version: true,
            closure: STANDARD_RESOLUTION_CLOSURE,
        },
        resolution_guards: [],
        prerequisites: [(ProjectFinalization, PrerequisiteScope::SameTarget)],
    },
    PlanGeneration => "plan_generation" {
        target: Project,
        completion: PlanGenerationAttestation,
        active: true,
        optional: false,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
        prerequisites: [(ProjectReview, PrerequisiteScope::SameTarget)],
    },
    ProjectPublication => "project_publication" {
        target: Project,
        completion: ProjectPublicationAttestation,
        active: true,
        optional: false,
        terminal: true,
        rework: [],
        resolution: ResolutionPolicy::None,
        resolution_guards: [],
        prerequisites: [(PlanGeneration, PrerequisiteScope::SameTarget)],
    },
    Adjudication => "adjudication" {
        target: Finding,
        completion: Adjudication,
        active: true,
        optional: true,
        terminal: false,
        rework: [],
        resolution: ResolutionPolicy::Adjudication,
        resolution_guards: [],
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
    InvalidPrerequisitePolicy,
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
        .find(|spec| spec.candidate_review())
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
    if !target_kinds_equal(
        action.target,
        completion_contract(action.completion).target(),
    ) {
        return false;
    }
    match action.assignment_basis() {
        AssignmentBasisMode::CandidatePackage => matches!(action.target, TargetKind::Candidate),
        AssignmentBasisMode::Lifecycle => target_kind_rank(action.target).is_some(),
        AssignmentBasisMode::SourceReview => matches!(action.target, TargetKind::Finding),
    }
}

const fn is_artifact_prerequisite_valid(actions: &[ActionSpec], action: ActionSpec) -> bool {
    let ArtifactRequirement::Exact(required) =
        completion_contract(action.completion).artifact_requirement()
    else {
        return true;
    };
    let mut matches = 0;
    let mut index = 0;
    while index < action.prerequisites.len() {
        let prerequisite = action.prerequisites[index];
        let Some(position) = action_position(actions, prerequisite.action) else {
            return false;
        };
        if matches!(prerequisite.scope, PrerequisiteScope::SameTarget)
            && artifact_classifications_equal(
                completion_contract(actions[position].completion).artifact(),
                required,
            )
        {
            matches += 1;
        }
        index += 1;
    }
    matches == 1
}

const fn artifact_classifications_equal(
    left: ArtifactClassification,
    right: ArtifactClassification,
) -> bool {
    matches!(
        (left, right),
        (ArtifactClassification::None, ArtifactClassification::None)
            | (
                ArtifactClassification::Verification,
                ArtifactClassification::Verification
            )
            | (
                ArtifactClassification::Publication,
                ArtifactClassification::Publication
            )
            | (
                ArtifactClassification::Cleanup,
                ArtifactClassification::Cleanup
            )
            | (
                ArtifactClassification::Finalization,
                ArtifactClassification::Finalization
            )
            | (
                ArtifactClassification::Generation,
                ArtifactClassification::Generation
            )
    )
}

const fn is_terminal_valid(action: ActionSpec) -> bool {
    !action.terminal || (!action.optional && matches!(action.target, TargetKind::Project))
}

const fn is_resolution_valid(action: ActionSpec) -> bool {
    match (action.resolution, action.finding_capability()) {
        (ResolutionPolicy::None, FindingCapability::None) => action.rework_routes.is_empty(),
        (
            ResolutionPolicy::Findings {
                allow_same_version,
                closure,
                ..
            },
            FindingCapability::Review | FindingCapability::ArchitecturalReview,
        ) => {
            allow_same_version == !action.rework_routes.is_empty()
                && is_resolution_closure_valid(closure)
        }
        (ResolutionPolicy::Adjudication, FindingCapability::Adjudication) => {
            action.rework_routes.is_empty()
        }
        _ => false,
    }
}

const fn target_kind_rank(kind: TargetKind) -> Option<u8> {
    match kind {
        TargetKind::Project => Some(1),
        TargetKind::Initiative => Some(2),
        TargetKind::Sequence => Some(3),
        TargetKind::Cycle => Some(4),
        TargetKind::Task => Some(5),
        TargetKind::Candidate | TargetKind::Finding => None,
    }
}

const fn target_kinds_equal(left: TargetKind, right: TargetKind) -> bool {
    matches!(
        (left, right),
        (TargetKind::Candidate, TargetKind::Candidate)
            | (TargetKind::Task, TargetKind::Task)
            | (TargetKind::Sequence, TargetKind::Sequence)
            | (TargetKind::Cycle, TargetKind::Cycle)
            | (TargetKind::Initiative, TargetKind::Initiative)
            | (TargetKind::Project, TargetKind::Project)
            | (TargetKind::Finding, TargetKind::Finding)
    )
}

const fn resolution_closure_is_valid_for_target(
    target: Option<TargetKind>,
    closure: ResolutionClosure,
) -> bool {
    match closure {
        ResolutionClosure::Target => true,
        ResolutionClosure::Ancestor(ancestor) => {
            let Some(ancestor_rank) = target_kind_rank(ancestor) else {
                return false;
            };
            match target {
                Some(target) => {
                    let Some(target_rank) = target_kind_rank(target) else {
                        return false;
                    };
                    ancestor_rank <= target_rank
                }
                None => true,
            }
        }
        ResolutionClosure::Descendants(descendant) => {
            let Some(descendant_rank) = target_kind_rank(descendant) else {
                return false;
            };
            match target {
                Some(target) => {
                    let Some(target_rank) = target_kind_rank(target) else {
                        return false;
                    };
                    descendant_rank > target_rank
                }
                None => true,
            }
        }
    }
}

const fn is_resolution_closure_valid(policy: ResolutionClosurePolicy) -> bool {
    if !resolution_closure_is_valid_for_target(None, policy.default) {
        return false;
    }
    let mut index = 0;
    while index < policy.routes.len() {
        let route = policy.routes[index];
        if target_kind_rank(route.target).is_none()
            || !resolution_closure_is_valid_for_target(Some(route.target), route.closure)
        {
            return false;
        }
        let mut prior = 0;
        while prior < index {
            if target_kinds_equal(policy.routes[prior].target, route.target) {
                return false;
            }
            prior += 1;
        }
        index += 1;
    }
    true
}

const fn resolution_output_kind(input: TargetKind, closure: ResolutionClosure) -> TargetKind {
    match closure {
        ResolutionClosure::Target => input,
        ResolutionClosure::Ancestor(kind) | ResolutionClosure::Descendants(kind) => kind,
    }
}

const fn resolution_closure_for_target_kind(
    policy: ResolutionClosurePolicy,
    target: TargetKind,
) -> Option<ResolutionClosure> {
    let mut index = 0;
    while index < policy.routes.len() {
        if target_kinds_equal(policy.routes[index].target, target) {
            let closure = policy.routes[index].closure;
            return if resolution_closure_is_valid_for_target(Some(target), closure) {
                Some(closure)
            } else {
                None
            };
        }
        index += 1;
    }
    if resolution_closure_is_valid_for_target(Some(target), policy.default) {
        Some(policy.default)
    } else {
        None
    }
}

const fn target_has_required_action(actions: &[ActionSpec], target: TargetKind) -> bool {
    let mut index = 0;
    while index < actions.len() {
        if actions[index].active
            && !actions[index].optional
            && target_kinds_equal(actions[index].target, target)
        {
            return true;
        }
        index += 1;
    }
    false
}

const fn resolution_outputs_are_closable(
    actions: &[ActionSpec],
    policy: ResolutionClosurePolicy,
) -> bool {
    const TARGETS: &[TargetKind] = &[
        TargetKind::Project,
        TargetKind::Initiative,
        TargetKind::Sequence,
        TargetKind::Cycle,
        TargetKind::Task,
    ];
    let mut index = 0;
    while index < TARGETS.len() {
        if let Some(closure) = resolution_closure_for_target_kind(policy, TARGETS[index])
            && !target_has_required_action(actions, resolution_output_kind(TARGETS[index], closure))
        {
            return false;
        }
        index += 1;
    }
    true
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

const fn is_prerequisite_scope_valid(
    action: ActionSpec,
    predecessor: ActionSpec,
    scope: PrerequisiteScope,
) -> bool {
    match scope {
        PrerequisiteScope::SameTarget => target_kinds_equal(action.target, predecessor.target),
        PrerequisiteScope::SelectedPlanning => {
            target_kind_rank(action.target).is_some()
                && matches!(predecessor.target, TargetKind::Candidate)
                && predecessor.candidate_review()
        }
        PrerequisiteScope::Descendants(kind) => {
            if !target_kinds_equal(predecessor.target, kind) {
                return false;
            }
            match (target_kind_rank(action.target), target_kind_rank(kind)) {
                (Some(action_rank), Some(required_rank)) => required_rank > action_rank,
                _ => false,
            }
        }
        PrerequisiteScope::Dependencies(kind) => {
            if !matches!(kind, TargetKind::Task | TargetKind::Cycle)
                || !target_kinds_equal(predecessor.target, kind)
            {
                return false;
            }
            match (target_kind_rank(action.target), target_kind_rank(kind)) {
                (Some(action_rank), Some(required_rank)) => required_rank <= action_rank,
                _ => false,
            }
        }
    }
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
    let mut candidate_promotion_actions = 0_usize;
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
        if action.active && action.candidate_review() {
            candidate_promotion_actions += 1;
        }
        if !is_resolution_valid(action) {
            return Err(DeclarationError::InvalidResolutionPolicy);
        }
        if action.active
            && let ResolutionPolicy::Findings { closure, .. } = action.resolution
            && !resolution_outputs_are_closable(actions, closure)
        {
            return Err(DeclarationError::InvalidResolutionPolicy);
        }
        let mut guard_index = 0;
        while guard_index < action.resolution_guards.len() {
            let mut prior = 0;
            while prior < guard_index {
                let left = action.resolution_guards[prior];
                let right = action.resolution_guards[guard_index];
                if strings_equal(
                    left.disposition().canonical_name(),
                    right.disposition().canonical_name(),
                ) && strings_equal(left.mode().canonical_name(), right.mode().canonical_name())
                {
                    return Err(DeclarationError::InvalidResolutionPolicy);
                }
                prior += 1;
            }
            guard_index += 1;
        }
        if !is_terminal_valid(action) {
            return Err(DeclarationError::InvalidTerminalPolicy);
        }
        if action.active && !is_artifact_prerequisite_valid(actions, action) {
            return Err(DeclarationError::InvalidPrerequisitePolicy);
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
            if !is_prerequisite_scope_valid(actions[index], actions[predecessor], requirement.scope)
            {
                return Err(DeclarationError::InvalidPrerequisitePolicy);
            }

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

    if candidate_promotion_actions != 1 {
        return Err(DeclarationError::InvalidAssignmentBasis);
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
    Err(DeclarationError::InvalidPrerequisitePolicy) => {
        panic!("workflow prerequisite scope contradicts its declared target kinds")
    }
    Err(DeclarationError::InvalidAssignmentBasis) => {
        panic!("workflow assignment basis contradicts its target or executor")
    }
    Err(DeclarationError::InvalidResolutionPolicy) => {
        panic!("workflow contains an invalid finding-resolution policy")
    }
    Err(DeclarationError::InvalidTerminalPolicy) => {
        panic!("workflow terminal policy contradicts its target or outcome")
    }
    Err(DeclarationError::PrecedenceCycle) => panic!("workflow precedence contains a cycle"),
    Err(DeclarationError::UnreachableCompletion) => {
        panic!("workflow contains an action that cannot reach completion")
    }
};

const _: () = {
    const fn has_capability(value: crate::HostCapabilityId) -> bool {
        let mut index = 0;
        while index < crate::ACTIVE_HOST_CAPABILITY_IDS.len() {
            if crate::ACTIVE_HOST_CAPABILITY_IDS[index] as u8 == value as u8 {
                return true;
            }
            index += 1;
        }
        false
    }

    const fn has_guidance(value: crate::GuidanceId) -> bool {
        let mut index = 0;
        while index < crate::ACTIVE_GUIDANCE_IDS.len() {
            if crate::ACTIVE_GUIDANCE_IDS[index] as u8 == value as u8 {
                return true;
            }
            index += 1;
        }
        false
    }

    const fn active_uses_capability(value: crate::HostCapabilityId) -> bool {
        let mut index = 0;
        while index < ACTIONS.len() {
            let spec = ACTIONS[index];
            if spec.active() {
                let contract = match spec.completion_contract().resolve() {
                    Some(contract) => contract,
                    None => panic!("active action has no registered completion contract"),
                };
                if let Some(capability) = contract.host_capability()
                    && capability as u8 == value as u8
                {
                    return true;
                }
            }
            index += 1;
        }
        false
    }

    const fn active_uses_guidance(value: crate::GuidanceId) -> bool {
        let mut index = 0;
        while index < ACTIONS.len() {
            let spec = ACTIONS[index];
            if spec.active() {
                let contract = match spec.completion_contract().resolve() {
                    Some(contract) => contract,
                    None => panic!("active action has no registered completion contract"),
                };
                if let Some(attestation) = contract.attestation()
                    && attestation.guidance() as u8 == value as u8
                {
                    return true;
                }
            }
            index += 1;
        }
        false
    }

    let mut index = 0;
    while index < ACTIONS.len() {
        let spec = ACTIONS[index];
        if spec.active() {
            let contract = match spec.completion_contract().resolve() {
                Some(contract) => contract,
                None => panic!("active action has no registered completion contract"),
            };
            if let Some(capability) = contract.host_capability()
                && !has_capability(capability)
            {
                panic!("active completion capability is absent from the host contract");
            }
            if let Some(attestation) = contract.attestation()
                && !has_guidance(attestation.guidance())
            {
                panic!("active attestation guidance is absent from the host contract");
            }
        }
        index += 1;
    }

    index = 0;
    while index < crate::ACTIVE_HOST_CAPABILITY_IDS.len() {
        let capability = crate::ACTIVE_HOST_CAPABILITY_IDS[index];
        if !active_uses_capability(capability) {
            panic!("host contract contains an unused completion capability");
        }
        let mut prior = 0;
        while prior < index {
            if crate::ACTIVE_HOST_CAPABILITY_IDS[prior] as u8 == capability as u8 {
                panic!("host completion capabilities must be unique");
            }
            prior += 1;
        }
        index += 1;
    }

    index = 0;
    while index < crate::ACTIVE_GUIDANCE_IDS.len() {
        let guidance = crate::ACTIVE_GUIDANCE_IDS[index];
        if !active_uses_guidance(guidance) {
            panic!("host contract contains unused attestation guidance");
        }
        let mut prior = 0;
        while prior < index {
            if crate::ACTIVE_GUIDANCE_IDS[prior] as u8 == guidance as u8 {
                panic!("attestation guidance identities must be unique");
            }
            prior += 1;
        }
        index += 1;
    }
};

#[cfg(test)]
#[path = "workflow_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workflow_declaration_rederivation_tests.rs"]
mod declaration_rederivation_tests;
