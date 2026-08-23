use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt,
    sync::OnceLock,
};

use rmcp::schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::{Map, Value, json};

use super::{
    domain::{ActionKind, CoordinationRole},
    sha256,
};

const DOMAIN_SEPARATOR: &str = "pisct:coordination:workflow-definition:v1";
const PRODUCTION_DEFINITION_ID: &str = "pisct_default_workflow_v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EnginePrimitive {
    Symbolic,
    PlanningAuthoring,
    PlanningReview,
    TaskImplementation,
    BoundaryReview,
    PlanningGeneration,
    Publication,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Activation {
    ProjectCreated,
    AcceptedPlanningSnapshot,
    TaskImplementationCompleted,
    NormalStageAcceptance,
    Replanning,
    DirectReopen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetSelector {
    Project,
    EveryTask,
    EveryCycle,
    EveryInitiative,
    CompletedTask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DependencySelector {
    None,
    DeclaredTaskPredecessors,
    DescendantTasks,
    DescendantCycles,
    DescendantInitiatives,
    SameTaskImplementation,
    ProjectBoundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewKind {
    None,
    Planning,
    Boundary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubmissionPolicy {
    NormalRelease,
    PlanningReviewReturn,
    WorkerGitCompletion,
    GeneratedPlanningCompletion,
    PublicationCompletion,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InvalidationClass {
    None,
    Planning,
    Execution,
    Boundary,
    Generation,
    Publication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ActionDefinition {
    pub(super) activation: Activation,
    pub(super) target_selector: TargetSelector,
    pub(super) role: CoordinationRole,
    pub(super) action_kind: ActionKind,
    pub(super) precedence: u16,
    pub(super) dependency_selector: DependencySelector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct AuthoredStageId(&'static str);

impl AuthoredStageId {
    const fn new(value: &'static str) -> Self {
        Self(value)
    }

    const fn as_str(self) -> &'static str {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuthoredStageDefinition {
    stage: AuthoredStageId,
    active_project_stage: AuthoredStageId,
    engine_primitive: EnginePrimitive,
    action: Option<ActionDefinition>,
    review_kind: ReviewKind,
    submission_policy: SubmissionPolicy,
    invalidation_class: InvalidationClass,
    terminal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StageDefinition {
    stage: DefinitionStageId,
    active_project_stage: DefinitionStageId,
    pub(super) engine_primitive: EnginePrimitive,
    pub(super) action: Option<ActionDefinition>,
    pub(super) review_kind: ReviewKind,
    pub(super) submission_policy: SubmissionPolicy,
    pub(super) invalidation_class: InvalidationClass,
    pub(super) terminal: bool,
}

macro_rules! declare_stages {
    ($( $variant:ident => $text:literal, $active:ident, $primitive:ident,
        $action:expr, $review:ident, $submission:ident, $invalidation:ident, $terminal:literal; )+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        enum StaticStageId { $($variant),+ }

        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub(super) struct LifecycleStage(StaticStageId);

        #[expect(
            non_upper_case_globals,
            reason = "generated compatibility names preserve existing internal stage references"
        )]
        impl LifecycleStage {
            $(pub(super) const $variant: Self = Self(StaticStageId::$variant);)+

            #[must_use]
            pub(super) const fn as_str(self) -> &'static str {
                match self.0 { $(StaticStageId::$variant => $text),+ }
            }

            fn from_authored(value: AuthoredStageId) -> Option<Self> {
                match value.as_str() {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }

            pub(super) fn parse(value: &str) -> Result<Self, LifecycleStageParseError> {
                active_workflow()
                    .map_err(|error| LifecycleStageParseError::Definition(error.to_string()))?
                    .stages()
                    .iter()
                    .find(|row| row.stage.as_str() == value)
                    .and_then(|row| row.stage.lifecycle_stage())
                    .ok_or_else(|| LifecycleStageParseError::Unknown(value.to_owned()))
            }
        }

        const PRODUCTION_STAGES: &[AuthoredStageDefinition] = &[
            $(AuthoredStageDefinition {
                stage: AuthoredStageId::new($text),
                active_project_stage: AuthoredStageId::new(LifecycleStage::$active.as_str()),
                engine_primitive: EnginePrimitive::$primitive,
                action: $action,
                review_kind: ReviewKind::$review,
                submission_policy: SubmissionPolicy::$submission,
                invalidation_class: InvalidationClass::$invalidation,
                terminal: $terminal,
            }),+
        ];
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct DefinitionStageId(&'static str);

impl DefinitionStageId {
    fn from_authored(value: AuthoredStageId) -> Option<Self> {
        valid_identifier(value.as_str()).then_some(Self(value.as_str()))
    }

    const fn from_lifecycle(value: LifecycleStage) -> Self {
        Self(value.as_str())
    }

    const fn as_str(self) -> &'static str {
        self.0
    }

    fn lifecycle_stage(self) -> Option<LifecycleStage> {
        LifecycleStage::from_authored(AuthoredStageId::new(self.as_str()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct WorkflowStage(DefinitionStageId);

impl WorkflowStage {
    #[must_use]
    pub(super) const fn as_str(self) -> &'static str {
        self.0.as_str()
    }

    #[must_use]
    pub(super) fn lifecycle_stage(self) -> Option<LifecycleStage> {
        self.0.lifecycle_stage()
    }
}

impl From<LifecycleStage> for WorkflowStage {
    fn from(value: LifecycleStage) -> Self {
        Self(DefinitionStageId::from_lifecycle(value))
    }
}

const fn action(
    activation: Activation,
    target_selector: TargetSelector,
    role: CoordinationRole,
    action_kind: ActionKind,
    precedence: u16,
    dependency_selector: DependencySelector,
) -> Option<ActionDefinition> {
    Some(ActionDefinition {
        activation,
        target_selector,
        role,
        action_kind,
        precedence,
        dependency_selector,
    })
}

declare_stages! {
    Directive => "directive", Directive, Symbolic, None, None, NormalRelease, None, false;
    AuthoredPlanning => "authored_planning", AuthoredPlanning, PlanningAuthoring,
        action(Activation::ProjectCreated, TargetSelector::Project, CoordinationRole::Coordinator,
            ActionKind::Author, 2, DependencySelector::None), None, NormalRelease, Planning, false;
    PlanningReview => "planning_review", PlanningReview, PlanningReview,
        action(Activation::AcceptedPlanningSnapshot, TargetSelector::Project,
            CoordinationRole::Reviewer, ActionKind::Review, 3, DependencySelector::None),
        Planning, PlanningReviewReturn, Planning, false;
    Implementation => "implementation", Implementation, TaskImplementation,
        action(Activation::AcceptedPlanningSnapshot, TargetSelector::EveryTask,
            CoordinationRole::Worker, ActionKind::Implement, 5,
            DependencySelector::DeclaredTaskPredecessors), None, WorkerGitCompletion, Execution, false;
    TaskReview => "task_review", Implementation, BoundaryReview,
        action(Activation::TaskImplementationCompleted, TargetSelector::CompletedTask,
            CoordinationRole::Reviewer, ActionKind::Review, 4,
            DependencySelector::SameTaskImplementation), Boundary, NormalRelease, Boundary, false;
    HolisticCycleReview => "holistic_cycle_review", Implementation, BoundaryReview,
        action(Activation::AcceptedPlanningSnapshot, TargetSelector::EveryCycle,
            CoordinationRole::Reviewer, ActionKind::Review, 6, DependencySelector::DescendantTasks),
        Boundary, NormalRelease, Boundary, false;
    InitiativeReview => "initiative_review", Implementation, BoundaryReview,
        action(Activation::AcceptedPlanningSnapshot, TargetSelector::EveryInitiative,
            CoordinationRole::Reviewer, ActionKind::Review, 7, DependencySelector::DescendantCycles),
        Boundary, NormalRelease, Boundary, false;
    ProjectReview => "project_review", Implementation, BoundaryReview,
        action(Activation::AcceptedPlanningSnapshot, TargetSelector::Project,
            CoordinationRole::Reviewer, ActionKind::Review, 8,
            DependencySelector::DescendantInitiatives), Boundary, NormalRelease, Boundary, false;
    GeneratedPlanningSnapshot => "generated_planning_snapshot", GeneratedPlanningSnapshot,
        PlanningGeneration, action(Activation::AcceptedPlanningSnapshot, TargetSelector::Project,
            CoordinationRole::Coordinator, ActionKind::Generate, 9,
            DependencySelector::ProjectBoundary), None, GeneratedPlanningCompletion, Generation, false;
    AuthorizedPublication => "authorized_publication", AuthorizedPublication, Publication,
        action(Activation::AcceptedPlanningSnapshot, TargetSelector::Project,
            CoordinationRole::Coordinator, ActionKind::Publish, 10,
            DependencySelector::ProjectBoundary), None, PublicationCompletion, Publication, false;
    Complete => "complete", Complete, Terminal, None, None, Terminal, None, true;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TransitionSource {
    Unstarted,
    Stage(LifecycleStage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TransitionDestination {
    Stay,
    Stage(LifecycleStage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TransitionTrigger {
    ProjectStarted,
    AuthoringCompleted,
    PlanningReviewAccepted,
    StageAccepted,
    ReplanningRequested,
    PlanningReviewReturned,
    PlanningFindingCorrected,
    BoundaryChangesRequested,
    AcceptedTaskReviewReopened,
    DirectReopen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TransitionPredicate {
    Always,
    NoPublishedSnapshot,
    PublishedSnapshot,
    CandidatePublished,
    CandidateAccepted,
    AllActiveActionsAccepted,
    PreservedExecutionAccepted,
    PreservedExecutionNotAccepted,
    ProjectBoundaryAccepted,
    AcceptedSnapshotAndReplacementPublished,
    InterruptedStage(LifecycleStage),
    ObservedStage(LifecycleStage),
    DirectReopenValidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TransitionDefinition {
    source: DefinitionTransitionSource,
    pub(super) trigger: TransitionTrigger,
    predicate: DefinitionTransitionPredicate,
    destination: DefinitionTransitionDestination,
    pub(super) recovery: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkflowTransitionSource {
    Unstarted,
    Stage(WorkflowStage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkflowTransitionDestination {
    Stay,
    Stage(WorkflowStage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkflowTransitionPredicate {
    Always,
    NoPublishedSnapshot,
    PublishedSnapshot,
    CandidatePublished,
    CandidateAccepted,
    AllActiveActionsAccepted,
    PreservedExecutionAccepted,
    PreservedExecutionNotAccepted,
    ProjectBoundaryAccepted,
    AcceptedSnapshotAndReplacementPublished,
    InterruptedStage(WorkflowStage),
    ObservedStage(WorkflowStage),
    DirectReopenValidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DefinitionTransitionSource {
    Unstarted,
    Stage(DefinitionStageId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DefinitionTransitionDestination {
    Stay,
    Stage(DefinitionStageId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DefinitionTransitionPredicate {
    Always,
    NoPublishedSnapshot,
    PublishedSnapshot,
    CandidatePublished,
    CandidateAccepted,
    AllActiveActionsAccepted,
    PreservedExecutionAccepted,
    PreservedExecutionNotAccepted,
    ProjectBoundaryAccepted,
    AcceptedSnapshotAndReplacementPublished,
    InterruptedStage(DefinitionStageId),
    ObservedStage(DefinitionStageId),
    DirectReopenValidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AuthoredTransitionSource {
    Unstarted,
    Stage(AuthoredStageId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthoredTransitionDestination {
    Stay,
    Stage(AuthoredStageId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthoredTransitionPredicate {
    Always,
    NoPublishedSnapshot,
    PublishedSnapshot,
    CandidatePublished,
    CandidateAccepted,
    AllActiveActionsAccepted,
    PreservedExecutionAccepted,
    PreservedExecutionNotAccepted,
    ProjectBoundaryAccepted,
    AcceptedSnapshotAndReplacementPublished,
    InterruptedStage(AuthoredStageId),
    ObservedStage(AuthoredStageId),
    DirectReopenValidated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuthoredTransitionDefinition {
    source: AuthoredTransitionSource,
    trigger: TransitionTrigger,
    predicate: AuthoredTransitionPredicate,
    destination: AuthoredTransitionDestination,
    recovery: bool,
}

const fn authored_stage(stage: LifecycleStage) -> AuthoredStageId {
    AuthoredStageId::new(stage.as_str())
}

const fn authored_source(source: TransitionSource) -> AuthoredTransitionSource {
    match source {
        TransitionSource::Unstarted => AuthoredTransitionSource::Unstarted,
        TransitionSource::Stage(stage) => AuthoredTransitionSource::Stage(authored_stage(stage)),
    }
}

const fn authored_destination(destination: TransitionDestination) -> AuthoredTransitionDestination {
    match destination {
        TransitionDestination::Stay => AuthoredTransitionDestination::Stay,
        TransitionDestination::Stage(stage) => {
            AuthoredTransitionDestination::Stage(authored_stage(stage))
        }
    }
}

const fn authored_predicate(predicate: TransitionPredicate) -> AuthoredTransitionPredicate {
    match predicate {
        TransitionPredicate::Always => AuthoredTransitionPredicate::Always,
        TransitionPredicate::NoPublishedSnapshot => {
            AuthoredTransitionPredicate::NoPublishedSnapshot
        }
        TransitionPredicate::PublishedSnapshot => AuthoredTransitionPredicate::PublishedSnapshot,
        TransitionPredicate::CandidatePublished => AuthoredTransitionPredicate::CandidatePublished,
        TransitionPredicate::CandidateAccepted => AuthoredTransitionPredicate::CandidateAccepted,
        TransitionPredicate::AllActiveActionsAccepted => {
            AuthoredTransitionPredicate::AllActiveActionsAccepted
        }
        TransitionPredicate::PreservedExecutionAccepted => {
            AuthoredTransitionPredicate::PreservedExecutionAccepted
        }
        TransitionPredicate::PreservedExecutionNotAccepted => {
            AuthoredTransitionPredicate::PreservedExecutionNotAccepted
        }
        TransitionPredicate::ProjectBoundaryAccepted => {
            AuthoredTransitionPredicate::ProjectBoundaryAccepted
        }
        TransitionPredicate::AcceptedSnapshotAndReplacementPublished => {
            AuthoredTransitionPredicate::AcceptedSnapshotAndReplacementPublished
        }
        TransitionPredicate::InterruptedStage(stage) => {
            AuthoredTransitionPredicate::InterruptedStage(authored_stage(stage))
        }
        TransitionPredicate::ObservedStage(stage) => {
            AuthoredTransitionPredicate::ObservedStage(authored_stage(stage))
        }
        TransitionPredicate::DirectReopenValidated => {
            AuthoredTransitionPredicate::DirectReopenValidated
        }
    }
}

const fn route(
    source: TransitionSource,
    trigger: TransitionTrigger,
    predicate: TransitionPredicate,
    destination: TransitionDestination,
    recovery: bool,
) -> AuthoredTransitionDefinition {
    AuthoredTransitionDefinition {
        source: authored_source(source),
        trigger,
        predicate: authored_predicate(predicate),
        destination: authored_destination(destination),
        recovery,
    }
}

const fn normal(
    source: LifecycleStage,
    trigger: TransitionTrigger,
    predicate: TransitionPredicate,
    destination: LifecycleStage,
) -> AuthoredTransitionDefinition {
    route(
        TransitionSource::Stage(source),
        trigger,
        predicate,
        TransitionDestination::Stage(destination),
        false,
    )
}

const fn recovery(
    source: LifecycleStage,
    trigger: TransitionTrigger,
    destination: TransitionDestination,
) -> AuthoredTransitionDefinition {
    route(
        TransitionSource::Stage(source),
        trigger,
        TransitionPredicate::ObservedStage(source),
        destination,
        true,
    )
}

const PRODUCTION_TRANSITIONS: &[AuthoredTransitionDefinition] = &[
    route(
        TransitionSource::Unstarted,
        TransitionTrigger::ProjectStarted,
        TransitionPredicate::NoPublishedSnapshot,
        TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
        false,
    ),
    route(
        TransitionSource::Unstarted,
        TransitionTrigger::ProjectStarted,
        TransitionPredicate::PublishedSnapshot,
        TransitionDestination::Stage(LifecycleStage::PlanningReview),
        false,
    ),
    normal(
        LifecycleStage::AuthoredPlanning,
        TransitionTrigger::AuthoringCompleted,
        TransitionPredicate::CandidatePublished,
        LifecycleStage::PlanningReview,
    ),
    normal(
        LifecycleStage::PlanningReview,
        TransitionTrigger::PlanningReviewAccepted,
        TransitionPredicate::CandidateAccepted,
        LifecycleStage::Implementation,
    ),
    normal(
        LifecycleStage::PlanningReview,
        TransitionTrigger::StageAccepted,
        TransitionPredicate::PreservedExecutionAccepted,
        LifecycleStage::HolisticCycleReview,
    ),
    normal(
        LifecycleStage::PlanningReview,
        TransitionTrigger::StageAccepted,
        TransitionPredicate::PreservedExecutionNotAccepted,
        LifecycleStage::Implementation,
    ),
    normal(
        LifecycleStage::Implementation,
        TransitionTrigger::StageAccepted,
        TransitionPredicate::ProjectBoundaryAccepted,
        LifecycleStage::GeneratedPlanningSnapshot,
    ),
    normal(
        LifecycleStage::GeneratedPlanningSnapshot,
        TransitionTrigger::StageAccepted,
        TransitionPredicate::AllActiveActionsAccepted,
        LifecycleStage::AuthorizedPublication,
    ),
    normal(
        LifecycleStage::AuthorizedPublication,
        TransitionTrigger::StageAccepted,
        TransitionPredicate::AllActiveActionsAccepted,
        LifecycleStage::Complete,
    ),
    route(
        TransitionSource::Stage(LifecycleStage::Implementation),
        TransitionTrigger::ReplanningRequested,
        TransitionPredicate::AcceptedSnapshotAndReplacementPublished,
        TransitionDestination::Stage(LifecycleStage::PlanningReview),
        true,
    ),
    route(
        TransitionSource::Stage(LifecycleStage::PlanningReview),
        TransitionTrigger::PlanningReviewReturned,
        TransitionPredicate::InterruptedStage(LifecycleStage::AuthoredPlanning),
        TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
        true,
    ),
    route(
        TransitionSource::Stage(LifecycleStage::PlanningReview),
        TransitionTrigger::PlanningReviewReturned,
        TransitionPredicate::InterruptedStage(LifecycleStage::Implementation),
        TransitionDestination::Stage(LifecycleStage::Implementation),
        true,
    ),
    route(
        TransitionSource::Stage(LifecycleStage::PlanningReview),
        TransitionTrigger::PlanningFindingCorrected,
        TransitionPredicate::InterruptedStage(LifecycleStage::AuthoredPlanning),
        TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
        true,
    ),
    route(
        TransitionSource::Stage(LifecycleStage::PlanningReview),
        TransitionTrigger::PlanningFindingCorrected,
        TransitionPredicate::InterruptedStage(LifecycleStage::Implementation),
        TransitionDestination::Stage(LifecycleStage::Implementation),
        true,
    ),
    recovery(
        LifecycleStage::Implementation,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stay,
    ),
    recovery(
        LifecycleStage::Implementation,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stay,
    ),
    recovery(
        LifecycleStage::HolisticCycleReview,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::InitiativeReview,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::ProjectReview,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::GeneratedPlanningSnapshot,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::AuthorizedPublication,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::Complete,
        TransitionTrigger::BoundaryChangesRequested,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::HolisticCycleReview,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::InitiativeReview,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::ProjectReview,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::GeneratedPlanningSnapshot,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::AuthorizedPublication,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    recovery(
        LifecycleStage::Complete,
        TransitionTrigger::AcceptedTaskReviewReopened,
        TransitionDestination::Stage(LifecycleStage::Implementation),
    ),
    route(
        TransitionSource::Stage(LifecycleStage::Complete),
        TransitionTrigger::DirectReopen,
        TransitionPredicate::DirectReopenValidated,
        TransitionDestination::Stage(LifecycleStage::Implementation),
        true,
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WorkflowDefinitionError {
    Identity { kind: &'static str, value: String },
    Empty(&'static str),
    Reference { kind: &'static str, stage: String },
    Reachability(String),
    Transition { stage: String, reason: &'static str },
    Cycle(String),
    Action { stage: String, reason: &'static str },
    Authority(String),
    Precedence(String),
    Serialization,
}

impl fmt::Display for WorkflowDefinitionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Identity { kind, value } => {
                write!(formatter, "invalid or duplicate {kind} identity '{value}'")
            }
            Self::Empty(name) => write!(formatter, "workflow {name} is empty"),
            Self::Reference { kind, stage } => write!(formatter, "dangling {kind} stage '{stage}'"),
            Self::Reachability(stage) => write!(
                formatter,
                "stage '{stage}' is unreachable or cannot terminate"
            ),
            Self::Transition { stage, reason } => {
                write!(formatter, "invalid transition at '{stage}': {reason}")
            }
            Self::Cycle(stage) => write!(formatter, "normal transition cycle reaches '{stage}'"),
            Self::Action { stage, reason } => {
                write!(formatter, "invalid action at '{stage}': {reason}")
            }
            Self::Authority(stage) => {
                write!(formatter, "stage '{stage}' has invalid typed authority")
            }
            Self::Precedence(stage) => {
                write!(formatter, "stage '{stage}' has ambiguous precedence")
            }
            Self::Serialization => formatter.write_str("workflow canonicalization failed"),
        }
    }
}

impl std::error::Error for WorkflowDefinitionError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LifecycleStageParseError {
    Unknown(String),
    Definition(String),
}

impl fmt::Display for LifecycleStageParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(value) => write!(formatter, "unknown lifecycle stage '{value}'"),
            Self::Definition(error) => write!(formatter, "invalid active workflow: {error}"),
        }
    }
}

impl std::error::Error for LifecycleStageParseError {}

impl Serialize for LifecycleStage {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl fmt::Display for LifecycleStage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LifecycleStage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(de::Error::custom)
    }
}

impl JsonSchema for LifecycleStage {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("LifecycleStage")
    }
    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        active_workflow().map_or_else(
            |_| empty_lifecycle_stage_schema(),
            workflow_lifecycle_stage_schema,
        )
    }
}

#[derive(Debug, Clone)]
pub(super) struct WorkflowDefinition {
    definition_id: &'static str,
    stages: Vec<StageDefinition>,
    transitions: Vec<TransitionDefinition>,
}

impl WorkflowDefinition {
    fn validate(
        definition_id: &'static str,
        authored_stages: Vec<AuthoredStageDefinition>,
        authored_transitions: Vec<AuthoredTransitionDefinition>,
    ) -> Result<Self, WorkflowDefinitionError> {
        if !valid_identifier(definition_id) {
            return Err(WorkflowDefinitionError::Identity {
                kind: "definition",
                value: definition_id.to_owned(),
            });
        }
        if authored_stages.is_empty() {
            return Err(WorkflowDefinitionError::Empty("stages"));
        }
        if authored_transitions.is_empty() {
            return Err(WorkflowDefinitionError::Empty("transitions"));
        }

        let mut authored_ids = BTreeSet::new();
        let mut stages = Vec::with_capacity(authored_stages.len());
        for authored in authored_stages {
            let authored_id = authored.stage.as_str();
            let Some(stage) = DefinitionStageId::from_authored(authored.stage) else {
                return Err(WorkflowDefinitionError::Identity {
                    kind: "stage",
                    value: authored_id.to_owned(),
                });
            };
            if !valid_identifier(authored_id) || !authored_ids.insert(authored.stage) {
                return Err(WorkflowDefinitionError::Identity {
                    kind: "stage",
                    value: authored_id.to_owned(),
                });
            }
            let active_project_stage =
                normalize_stage_reference(authored.active_project_stage, "active-project")?;
            stages.push(StageDefinition {
                stage,
                active_project_stage,
                engine_primitive: authored.engine_primitive,
                action: authored.action,
                review_kind: authored.review_kind,
                submission_policy: authored.submission_policy,
                invalidation_class: authored.invalidation_class,
                terminal: authored.terminal,
            });
        }
        let transitions = authored_transitions
            .into_iter()
            .map(normalize_transition)
            .collect::<Result<Vec<_>, _>>()?;

        let mut by_stage = BTreeMap::new();
        for stage in &stages {
            let previous = by_stage.insert(stage.stage, stage);
            debug_assert!(previous.is_none());
        }
        for stage in &stages {
            if !by_stage.contains_key(&stage.active_project_stage) {
                return Err(WorkflowDefinitionError::Reference {
                    kind: "active-project",
                    stage: stage.active_project_stage.as_str().to_owned(),
                });
            }
        }
        for row in &transitions {
            if let DefinitionTransitionSource::Stage(stage) = row.source
                && !by_stage.contains_key(&stage)
            {
                return Err(WorkflowDefinitionError::Reference {
                    kind: "transition-source",
                    stage: stage.as_str().to_owned(),
                });
            }
            if let DefinitionTransitionDestination::Stage(stage) = row.destination
                && !by_stage.contains_key(&stage)
            {
                return Err(WorkflowDefinitionError::Reference {
                    kind: "transition-destination",
                    stage: stage.as_str().to_owned(),
                });
            }
            validate_transition(row)?;
            validate_transition_authority(row, &by_stage)?;
        }
        validate_ambiguity(&transitions)?;
        validate_startup_coverage(&transitions)?;
        if !stages.iter().any(|stage| stage.terminal) {
            return Err(WorkflowDefinitionError::Authority("<terminal>".to_owned()));
        }

        let mut precedence = BTreeMap::new();
        for stage in &stages {
            let incoming = transitions.iter().any(|row| {
                matches!(row.destination,
                DefinitionTransitionDestination::Stage(value) if value == stage.stage)
            });
            let outgoing = transitions.iter().any(|row| {
                matches!(row.source,
                DefinitionTransitionSource::Stage(value) if value == stage.stage)
            });
            if stage.engine_primitive == EnginePrimitive::Symbolic {
                if stage.action.is_some() || incoming || outgoing || stage.terminal {
                    return Err(WorkflowDefinitionError::Authority(
                        stage.stage.as_str().to_owned(),
                    ));
                }
                continue;
            }
            if stage.terminal
                && (stage.action.is_some()
                    || transitions.iter().any(|row| {
                        !row.recovery
                            && matches!(row.source,
                    DefinitionTransitionSource::Stage(value) if value == stage.stage)
                    }))
            {
                return Err(WorkflowDefinitionError::Authority(
                    stage.stage.as_str().to_owned(),
                ));
            }
            validate_authority(stage)?;
            if let Some(action) = stage.action {
                let active = by_stage[&stage.active_project_stage];
                if active.stage != active.active_project_stage
                    || active.engine_primitive == EnginePrimitive::Symbolic
                    || active.terminal
                {
                    return Err(WorkflowDefinitionError::Action {
                        stage: stage.stage.as_str().to_owned(),
                        reason: "action is not active under a project stage",
                    });
                }
                validate_action(stage, action)?;
                if action.precedence == 0
                    || precedence
                        .insert((stage.active_project_stage, action.precedence), stage.stage)
                        .is_some()
                {
                    return Err(WorkflowDefinitionError::Precedence(
                        stage.stage.as_str().to_owned(),
                    ));
                }
            }
        }
        validate_graph(&stages, &transitions, &by_stage)?;

        let definition = Self {
            definition_id,
            stages,
            transitions,
        };
        definition.canonical_bytes()?;
        Ok(definition)
    }

    #[must_use]
    pub(super) fn definition_id(&self) -> &'static str {
        self.definition_id
    }
    #[must_use]
    pub(super) fn stages(&self) -> &[StageDefinition] {
        &self.stages
    }

    #[must_use]
    pub(super) fn stage_named(&self, stage: &str) -> Option<&StageDefinition> {
        self.stages.iter().find(|row| row.stage.as_str() == stage)
    }
    #[must_use]
    pub(super) fn transitions(&self) -> &[TransitionDefinition] {
        &self.transitions
    }
    #[must_use]
    pub(super) fn stage(&self, stage: LifecycleStage) -> Option<&StageDefinition> {
        self.stage_by_id(DefinitionStageId::from_lifecycle(stage))
    }
    fn stage_by_id(&self, stage: DefinitionStageId) -> Option<&StageDefinition> {
        self.stages.iter().find(|row| row.stage == stage)
    }
    #[must_use]
    pub(super) fn active_project_stage(&self, stage: LifecycleStage) -> Option<LifecycleStage> {
        self.stage(stage)
            .and_then(|row| row.active_project_stage.lifecycle_stage())
    }
    #[must_use]
    pub(super) fn action(&self, stage: LifecycleStage) -> Option<ActionDefinition> {
        self.stage(stage).and_then(|row| row.action)
    }

    #[must_use]
    pub(super) fn action_stage_for_activation(
        &self,
        activation: Activation,
    ) -> Option<&StageDefinition> {
        let mut matching = self.stages.iter().filter(|stage| {
            stage
                .action
                .is_some_and(|action| action.activation == activation)
        });
        let stage = matching.next()?;
        matching.next().is_none().then_some(stage)
    }

    #[must_use]
    pub(super) fn engine_stage(&self, primitive: EnginePrimitive) -> Option<&StageDefinition> {
        let mut matching = self
            .stages
            .iter()
            .filter(|stage| stage.engine_primitive == primitive);
        let stage = matching.next()?;
        matching.next().is_none().then_some(stage)
    }

    #[must_use]
    pub(super) fn planning_acceptance_stage(&self) -> Option<WorkflowStage> {
        let planning = self.engine_stage(EnginePrimitive::PlanningReview)?;
        match self.transition_destination(
            WorkflowTransitionSource::Stage(planning.stage()),
            TransitionTrigger::PlanningReviewAccepted,
            WorkflowTransitionPredicate::CandidateAccepted,
        )? {
            WorkflowTransitionDestination::Stay => None,
            WorkflowTransitionDestination::Stage(destination) => Some(destination),
        }
    }

    #[must_use]
    pub(super) fn is_engine_stage(&self, stage: WorkflowStage, primitive: EnginePrimitive) -> bool {
        self.stage_named(stage.as_str())
            .is_some_and(|definition| definition.engine_primitive == primitive)
    }

    #[must_use]
    pub(super) fn is_task_completion_action_stage(&self, stage: WorkflowStage) -> bool {
        self.stage_named(stage.as_str()).is_some_and(|definition| {
            definition
                .action
                .is_some_and(|action| action.activation == Activation::TaskImplementationCompleted)
        })
    }

    #[must_use]
    pub(super) fn is_task_execution_stage(&self, stage: WorkflowStage) -> bool {
        self.is_engine_stage(stage, EnginePrimitive::TaskImplementation)
            || self.is_task_completion_action_stage(stage)
    }

    #[must_use]
    pub(super) fn action_is_current(
        &self,
        project_stage: WorkflowStage,
        action_stage: WorkflowStage,
    ) -> bool {
        self.stage_named(action_stage.as_str())
            .is_some_and(|stage| stage.active_project_stage() == project_stage)
    }

    #[must_use]
    pub(super) fn action_participates_in_direct_reopen(&self, stage: WorkflowStage) -> bool {
        self.stage_named(stage.as_str()).is_some_and(|definition| {
            definition.action.is_some()
                && !matches!(
                    definition.invalidation_class,
                    InvalidationClass::None | InvalidationClass::Planning
                )
        })
    }

    #[must_use]
    pub(super) fn transition_destination(
        &self,
        source: WorkflowTransitionSource,
        trigger: TransitionTrigger,
        predicate: WorkflowTransitionPredicate,
    ) -> Option<WorkflowTransitionDestination> {
        self.transitions.iter().find_map(|row| {
            (row.source() == source && row.trigger == trigger && row.predicate() == predicate)
                .then(|| row.destination())
        })
    }
    pub(super) fn transition_rows(
        &self,
        source: TransitionSource,
        trigger: TransitionTrigger,
    ) -> impl Iterator<Item = &TransitionDefinition> {
        self.transitions.iter().filter(move |row| {
            definition_source_matches(row.source, source) && row.trigger == trigger
        })
    }

    pub(super) fn canonical_bytes(&self) -> Result<Vec<u8>, WorkflowDefinitionError> {
        let stages = self.stages.iter().map(stage_frame).collect::<Vec<_>>();
        let transitions = self
            .transitions
            .iter()
            .map(transition_frame)
            .collect::<Vec<_>>();
        canonical_bytes(self.definition_id, stages, transitions)
    }

    pub(super) fn contract_digest(&self) -> Result<String, WorkflowDefinitionError> {
        Ok(sha256::digest_hex(&self.canonical_bytes()?))
    }
}

impl StageDefinition {
    #[must_use]
    pub(super) const fn stage(&self) -> WorkflowStage {
        WorkflowStage(self.stage)
    }

    #[must_use]
    pub(super) const fn active_project_stage(&self) -> WorkflowStage {
        WorkflowStage(self.active_project_stage)
    }
}

impl TransitionDefinition {
    #[must_use]
    pub(super) const fn source(&self) -> WorkflowTransitionSource {
        match self.source {
            DefinitionTransitionSource::Unstarted => WorkflowTransitionSource::Unstarted,
            DefinitionTransitionSource::Stage(stage) => {
                WorkflowTransitionSource::Stage(WorkflowStage(stage))
            }
        }
    }

    #[must_use]
    pub(super) const fn predicate(&self) -> WorkflowTransitionPredicate {
        match self.predicate {
            DefinitionTransitionPredicate::Always => WorkflowTransitionPredicate::Always,
            DefinitionTransitionPredicate::NoPublishedSnapshot => {
                WorkflowTransitionPredicate::NoPublishedSnapshot
            }
            DefinitionTransitionPredicate::PublishedSnapshot => {
                WorkflowTransitionPredicate::PublishedSnapshot
            }
            DefinitionTransitionPredicate::CandidatePublished => {
                WorkflowTransitionPredicate::CandidatePublished
            }
            DefinitionTransitionPredicate::CandidateAccepted => {
                WorkflowTransitionPredicate::CandidateAccepted
            }
            DefinitionTransitionPredicate::AllActiveActionsAccepted => {
                WorkflowTransitionPredicate::AllActiveActionsAccepted
            }
            DefinitionTransitionPredicate::PreservedExecutionAccepted => {
                WorkflowTransitionPredicate::PreservedExecutionAccepted
            }
            DefinitionTransitionPredicate::PreservedExecutionNotAccepted => {
                WorkflowTransitionPredicate::PreservedExecutionNotAccepted
            }
            DefinitionTransitionPredicate::ProjectBoundaryAccepted => {
                WorkflowTransitionPredicate::ProjectBoundaryAccepted
            }
            DefinitionTransitionPredicate::AcceptedSnapshotAndReplacementPublished => {
                WorkflowTransitionPredicate::AcceptedSnapshotAndReplacementPublished
            }
            DefinitionTransitionPredicate::InterruptedStage(stage) => {
                WorkflowTransitionPredicate::InterruptedStage(WorkflowStage(stage))
            }
            DefinitionTransitionPredicate::ObservedStage(stage) => {
                WorkflowTransitionPredicate::ObservedStage(WorkflowStage(stage))
            }
            DefinitionTransitionPredicate::DirectReopenValidated => {
                WorkflowTransitionPredicate::DirectReopenValidated
            }
        }
    }

    #[must_use]
    pub(super) const fn destination(&self) -> WorkflowTransitionDestination {
        match self.destination {
            DefinitionTransitionDestination::Stay => WorkflowTransitionDestination::Stay,
            DefinitionTransitionDestination::Stage(stage) => {
                WorkflowTransitionDestination::Stage(WorkflowStage(stage))
            }
        }
    }
}

fn normalize_stage_reference(
    authored: AuthoredStageId,
    kind: &'static str,
) -> Result<DefinitionStageId, WorkflowDefinitionError> {
    DefinitionStageId::from_authored(authored).ok_or_else(|| WorkflowDefinitionError::Reference {
        kind,
        stage: authored.as_str().to_owned(),
    })
}

fn definition_source_matches(
    normalized: DefinitionTransitionSource,
    requested: TransitionSource,
) -> bool {
    match (normalized, requested) {
        (DefinitionTransitionSource::Unstarted, TransitionSource::Unstarted) => true,
        (DefinitionTransitionSource::Stage(normalized), TransitionSource::Stage(requested)) => {
            normalized == DefinitionStageId::from_lifecycle(requested)
        }
        _ => false,
    }
}

fn normalize_transition(
    authored: AuthoredTransitionDefinition,
) -> Result<TransitionDefinition, WorkflowDefinitionError> {
    let source = match authored.source {
        AuthoredTransitionSource::Unstarted => DefinitionTransitionSource::Unstarted,
        AuthoredTransitionSource::Stage(stage) => DefinitionTransitionSource::Stage(
            normalize_stage_reference(stage, "transition-source")?,
        ),
    };
    let predicate = match authored.predicate {
        AuthoredTransitionPredicate::Always => DefinitionTransitionPredicate::Always,
        AuthoredTransitionPredicate::NoPublishedSnapshot => {
            DefinitionTransitionPredicate::NoPublishedSnapshot
        }
        AuthoredTransitionPredicate::PublishedSnapshot => {
            DefinitionTransitionPredicate::PublishedSnapshot
        }
        AuthoredTransitionPredicate::CandidatePublished => {
            DefinitionTransitionPredicate::CandidatePublished
        }
        AuthoredTransitionPredicate::CandidateAccepted => {
            DefinitionTransitionPredicate::CandidateAccepted
        }
        AuthoredTransitionPredicate::AllActiveActionsAccepted => {
            DefinitionTransitionPredicate::AllActiveActionsAccepted
        }
        AuthoredTransitionPredicate::PreservedExecutionAccepted => {
            DefinitionTransitionPredicate::PreservedExecutionAccepted
        }
        AuthoredTransitionPredicate::PreservedExecutionNotAccepted => {
            DefinitionTransitionPredicate::PreservedExecutionNotAccepted
        }
        AuthoredTransitionPredicate::ProjectBoundaryAccepted => {
            DefinitionTransitionPredicate::ProjectBoundaryAccepted
        }
        AuthoredTransitionPredicate::AcceptedSnapshotAndReplacementPublished => {
            DefinitionTransitionPredicate::AcceptedSnapshotAndReplacementPublished
        }
        AuthoredTransitionPredicate::InterruptedStage(stage) => {
            DefinitionTransitionPredicate::InterruptedStage(normalize_stage_reference(
                stage,
                "transition-predicate",
            )?)
        }
        AuthoredTransitionPredicate::ObservedStage(stage) => {
            DefinitionTransitionPredicate::ObservedStage(normalize_stage_reference(
                stage,
                "transition-predicate",
            )?)
        }
        AuthoredTransitionPredicate::DirectReopenValidated => {
            DefinitionTransitionPredicate::DirectReopenValidated
        }
    };
    let destination = match authored.destination {
        AuthoredTransitionDestination::Stay => DefinitionTransitionDestination::Stay,
        AuthoredTransitionDestination::Stage(stage) => DefinitionTransitionDestination::Stage(
            normalize_stage_reference(stage, "transition-destination")?,
        ),
    };
    Ok(TransitionDefinition {
        source,
        trigger: authored.trigger,
        predicate,
        destination,
        recovery: authored.recovery,
    })
}

fn validate_startup_coverage(
    transitions: &[TransitionDefinition],
) -> Result<(), WorkflowDefinitionError> {
    let predicates = transitions
        .iter()
        .filter(|row| row.source == DefinitionTransitionSource::Unstarted)
        .map(|row| row.predicate)
        .collect::<Vec<_>>();
    let complete = predicates.as_slice() == [DefinitionTransitionPredicate::Always]
        || predicates.len() == 2
            && predicates.contains(&DefinitionTransitionPredicate::NoPublishedSnapshot)
            && predicates.contains(&DefinitionTransitionPredicate::PublishedSnapshot);
    if complete {
        Ok(())
    } else {
        Err(WorkflowDefinitionError::Transition {
            stage: "unstarted".to_owned(),
            reason: "startup predicates do not cover every supported context",
        })
    }
}

fn valid_identifier(value: &str) -> bool {
    if value.is_empty() || value.len() > 64 || value == "stay" || !value.is_ascii() {
        return false;
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_lowercase() || bytes.last() == Some(&b'_') {
        return false;
    }
    let mut underscore = false;
    for byte in bytes {
        if *byte == b'_' {
            if underscore {
                return false;
            }
            underscore = true;
        } else if byte.is_ascii_lowercase() || byte.is_ascii_digit() {
            underscore = false;
        } else {
            return false;
        }
    }
    true
}

fn validate_authority(stage: &StageDefinition) -> Result<(), WorkflowDefinitionError> {
    let valid = match stage.engine_primitive {
        EnginePrimitive::Symbolic => false,
        EnginePrimitive::PlanningAuthoring => {
            !stage.terminal
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::NormalRelease
                && stage.invalidation_class == InvalidationClass::Planning
        }
        EnginePrimitive::PlanningReview => {
            !stage.terminal
                && stage.review_kind == ReviewKind::Planning
                && stage.submission_policy == SubmissionPolicy::PlanningReviewReturn
                && stage.invalidation_class == InvalidationClass::Planning
        }
        EnginePrimitive::TaskImplementation => {
            !stage.terminal
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::WorkerGitCompletion
                && stage.invalidation_class == InvalidationClass::Execution
        }
        EnginePrimitive::BoundaryReview => {
            !stage.terminal
                && stage.review_kind == ReviewKind::Boundary
                && stage.submission_policy == SubmissionPolicy::NormalRelease
                && stage.invalidation_class == InvalidationClass::Boundary
        }
        EnginePrimitive::PlanningGeneration => {
            !stage.terminal
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::GeneratedPlanningCompletion
                && stage.invalidation_class == InvalidationClass::Generation
        }
        EnginePrimitive::Publication => {
            !stage.terminal
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::PublicationCompletion
                && stage.invalidation_class == InvalidationClass::Publication
        }
        EnginePrimitive::Terminal => {
            stage.terminal
                && stage.action.is_none()
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::Terminal
                && stage.invalidation_class == InvalidationClass::None
        }
    };
    if valid {
        Ok(())
    } else {
        Err(WorkflowDefinitionError::Authority(
            stage.stage.as_str().to_owned(),
        ))
    }
}

fn validate_action(
    stage: &StageDefinition,
    value: ActionDefinition,
) -> Result<(), WorkflowDefinitionError> {
    let valid = match stage.engine_primitive {
        EnginePrimitive::PlanningAuthoring => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::ProjectCreated,
                TargetSelector::Project,
                CoordinationRole::Coordinator,
                ActionKind::Author,
                DependencySelector::None
            )
        ),
        EnginePrimitive::PlanningReview => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::AcceptedPlanningSnapshot,
                TargetSelector::Project,
                CoordinationRole::Reviewer,
                ActionKind::Review,
                DependencySelector::None
            )
        ),
        EnginePrimitive::TaskImplementation => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::AcceptedPlanningSnapshot,
                TargetSelector::EveryTask,
                CoordinationRole::Worker,
                ActionKind::Implement,
                DependencySelector::DeclaredTaskPredecessors
            )
        ),
        EnginePrimitive::BoundaryReview => {
            value.role == CoordinationRole::Reviewer
                && value.action_kind == ActionKind::Review
                && matches!(
                    (
                        value.activation,
                        value.target_selector,
                        value.dependency_selector
                    ),
                    (
                        Activation::TaskImplementationCompleted,
                        TargetSelector::CompletedTask,
                        DependencySelector::SameTaskImplementation
                    ) | (
                        Activation::AcceptedPlanningSnapshot,
                        TargetSelector::EveryCycle,
                        DependencySelector::DescendantTasks
                    ) | (
                        Activation::AcceptedPlanningSnapshot,
                        TargetSelector::EveryInitiative,
                        DependencySelector::DescendantCycles
                    ) | (
                        Activation::AcceptedPlanningSnapshot,
                        TargetSelector::Project,
                        DependencySelector::DescendantInitiatives
                    )
                )
        }
        EnginePrimitive::PlanningGeneration => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::AcceptedPlanningSnapshot,
                TargetSelector::Project,
                CoordinationRole::Coordinator,
                ActionKind::Generate,
                DependencySelector::ProjectBoundary
            )
        ),
        EnginePrimitive::Publication => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::AcceptedPlanningSnapshot,
                TargetSelector::Project,
                CoordinationRole::Coordinator,
                ActionKind::Publish,
                DependencySelector::ProjectBoundary
            )
        ),
        EnginePrimitive::Symbolic | EnginePrimitive::Terminal => false,
    };
    if valid {
        Ok(())
    } else {
        Err(WorkflowDefinitionError::Action {
            stage: stage.stage.as_str().to_owned(),
            reason: "engine primitive cannot execute this action",
        })
    }
}

fn validate_transition(row: &TransitionDefinition) -> Result<(), WorkflowDefinitionError> {
    let stage = match row.source {
        DefinitionTransitionSource::Unstarted => "unstarted",
        DefinitionTransitionSource::Stage(value) => value.as_str(),
    };
    let valid = match row.trigger {
        TransitionTrigger::ProjectStarted => {
            row.source == DefinitionTransitionSource::Unstarted
                && !row.recovery
                && matches!(
                    row.predicate,
                    DefinitionTransitionPredicate::Always
                        | DefinitionTransitionPredicate::NoPublishedSnapshot
                        | DefinitionTransitionPredicate::PublishedSnapshot
                )
        }
        TransitionTrigger::AuthoringCompleted => {
            !row.recovery && row.predicate == DefinitionTransitionPredicate::CandidatePublished
        }
        TransitionTrigger::PlanningReviewAccepted => {
            !row.recovery && row.predicate == DefinitionTransitionPredicate::CandidateAccepted
        }
        TransitionTrigger::StageAccepted => {
            !row.recovery
                && matches!(
                    row.predicate,
                    DefinitionTransitionPredicate::AllActiveActionsAccepted
                        | DefinitionTransitionPredicate::PreservedExecutionAccepted
                        | DefinitionTransitionPredicate::PreservedExecutionNotAccepted
                        | DefinitionTransitionPredicate::ProjectBoundaryAccepted
                )
        }
        TransitionTrigger::ReplanningRequested => {
            row.recovery
                && row.predicate
                    == DefinitionTransitionPredicate::AcceptedSnapshotAndReplacementPublished
        }
        TransitionTrigger::PlanningReviewReturned | TransitionTrigger::PlanningFindingCorrected => {
            row.recovery
                && matches!(
                    row.predicate,
                    DefinitionTransitionPredicate::InterruptedStage(_)
                )
        }
        TransitionTrigger::BoundaryChangesRequested
        | TransitionTrigger::AcceptedTaskReviewReopened => {
            row.recovery
                && matches!(
                    row.predicate,
                    DefinitionTransitionPredicate::ObservedStage(_)
                )
        }
        TransitionTrigger::DirectReopen => {
            row.recovery && row.predicate == DefinitionTransitionPredicate::DirectReopenValidated
        }
    };
    if row.source == DefinitionTransitionSource::Unstarted
        && row.trigger != TransitionTrigger::ProjectStarted
        || matches!(row.destination, DefinitionTransitionDestination::Stay) && !row.recovery
        || !valid
    {
        Err(WorkflowDefinitionError::Transition {
            stage: stage.to_owned(),
            reason: "unsupported trigger, predicate, destination, or recovery classification",
        })
    } else {
        Ok(())
    }
}

fn validate_transition_authority(
    row: &TransitionDefinition,
    stages: &BTreeMap<DefinitionStageId, &StageDefinition>,
) -> Result<(), WorkflowDefinitionError> {
    let source = match row.source {
        DefinitionTransitionSource::Unstarted => None,
        DefinitionTransitionSource::Stage(stage) => Some(stages[&stage]),
    };
    let destination = match row.destination {
        DefinitionTransitionDestination::Stay => None,
        DefinitionTransitionDestination::Stage(stage) => Some(stages[&stage]),
    };
    let valid = match row.trigger {
        TransitionTrigger::ProjectStarted => {
            source.is_none()
                && destination
                    .is_some_and(|stage| stage.engine_primitive != EnginePrimitive::Symbolic)
        }
        TransitionTrigger::AuthoringCompleted => {
            source.is_some_and(|stage| stage.engine_primitive == EnginePrimitive::PlanningAuthoring)
        }
        TransitionTrigger::PlanningReviewAccepted => {
            source.is_some_and(|stage| stage.engine_primitive == EnginePrimitive::PlanningReview)
        }
        TransitionTrigger::StageAccepted => {
            source.is_some_and(|stage| stage.action.is_some()) && destination.is_some()
        }
        TransitionTrigger::ReplanningRequested => {
            source
                .is_some_and(|stage| stage.engine_primitive == EnginePrimitive::TaskImplementation)
                && destination
                    .is_some_and(|stage| stage.engine_primitive == EnginePrimitive::PlanningReview)
        }
        TransitionTrigger::PlanningReviewReturned | TransitionTrigger::PlanningFindingCorrected => {
            source.is_some_and(|stage| stage.engine_primitive == EnginePrimitive::PlanningReview)
                && matches!(
                    (row.predicate, row.destination),
                    (
                        DefinitionTransitionPredicate::InterruptedStage(interrupted),
                        DefinitionTransitionDestination::Stage(destination)
                    ) if interrupted == destination
                )
        }
        TransitionTrigger::BoundaryChangesRequested
        | TransitionTrigger::AcceptedTaskReviewReopened => {
            matches!(
                (row.source, row.predicate),
                (
                    DefinitionTransitionSource::Stage(source),
                    DefinitionTransitionPredicate::ObservedStage(observed)
                ) if source == observed
            ) && matches!(
                destination.map(|stage| stage.engine_primitive),
                None | Some(EnginePrimitive::TaskImplementation)
            )
        }
        TransitionTrigger::DirectReopen => {
            source.is_some_and(|stage| stage.terminal)
                && destination.is_some_and(|stage| {
                    stage.engine_primitive == EnginePrimitive::TaskImplementation
                })
        }
    };
    if valid {
        Ok(())
    } else {
        Err(WorkflowDefinitionError::Transition {
            stage: source
                .map_or("unstarted", |stage| stage.stage.as_str())
                .to_owned(),
            reason: "trigger is not executable by the selected engine primitive",
        })
    }
}

fn predicates_overlap(
    left: DefinitionTransitionPredicate,
    right: DefinitionTransitionPredicate,
) -> bool {
    match (left, right) {
        (DefinitionTransitionPredicate::Always, _) | (_, DefinitionTransitionPredicate::Always) => {
            true
        }
        (
            DefinitionTransitionPredicate::NoPublishedSnapshot,
            DefinitionTransitionPredicate::PublishedSnapshot,
        )
        | (
            DefinitionTransitionPredicate::PublishedSnapshot,
            DefinitionTransitionPredicate::NoPublishedSnapshot,
        )
        | (
            DefinitionTransitionPredicate::PreservedExecutionAccepted,
            DefinitionTransitionPredicate::PreservedExecutionNotAccepted,
        )
        | (
            DefinitionTransitionPredicate::PreservedExecutionNotAccepted,
            DefinitionTransitionPredicate::PreservedExecutionAccepted,
        ) => false,
        (
            DefinitionTransitionPredicate::InterruptedStage(left),
            DefinitionTransitionPredicate::InterruptedStage(right),
        )
        | (
            DefinitionTransitionPredicate::ObservedStage(left),
            DefinitionTransitionPredicate::ObservedStage(right),
        ) => left == right,
        _ => left == right,
    }
}

fn validate_ambiguity(rows: &[TransitionDefinition]) -> Result<(), WorkflowDefinitionError> {
    for (index, left) in rows.iter().enumerate() {
        for right in &rows[index + 1..] {
            if left.source == right.source
                && left.trigger == right.trigger
                && predicates_overlap(left.predicate, right.predicate)
            {
                let stage = match left.source {
                    DefinitionTransitionSource::Unstarted => "unstarted",
                    DefinitionTransitionSource::Stage(value) => value.as_str(),
                };
                return Err(WorkflowDefinitionError::Transition {
                    stage: stage.to_owned(),
                    reason: "duplicate or overlapping predicates",
                });
            }
        }
    }
    Ok(())
}

fn validate_graph(
    stages: &[StageDefinition],
    transitions: &[TransitionDefinition],
    by_stage: &BTreeMap<DefinitionStageId, &StageDefinition>,
) -> Result<(), WorkflowDefinitionError> {
    let active = |stage: DefinitionStageId| by_stage[&stage].active_project_stage;
    let mut graph = BTreeMap::<DefinitionStageId, BTreeSet<DefinitionStageId>>::new();
    let mut starts = BTreeSet::new();
    for row in transitions.iter().filter(|row| !row.recovery) {
        let DefinitionTransitionDestination::Stage(destination) = row.destination else {
            continue;
        };
        match row.source {
            DefinitionTransitionSource::Unstarted => {
                starts.insert(active(destination));
            }
            DefinitionTransitionSource::Stage(source) => {
                graph
                    .entry(active(source))
                    .or_default()
                    .insert(active(destination));
            }
        }
    }
    detect_cycles(&graph)?;
    let mut reachable = starts.clone();
    let mut queue = starts.into_iter().collect::<VecDeque<_>>();
    while let Some(stage) = queue.pop_front() {
        for destination in graph.get(&stage).into_iter().flatten() {
            if reachable.insert(*destination) {
                queue.push_back(*destination);
            }
        }
    }
    let terminals = stages
        .iter()
        .filter(|stage| stage.terminal)
        .map(|stage| active(stage.stage))
        .collect::<BTreeSet<_>>();
    for stage in stages {
        if stage.engine_primitive == EnginePrimitive::Symbolic {
            continue;
        }
        let routed = stage.action.is_some() || transitions.iter().any(|row| {
            matches!(row.source, DefinitionTransitionSource::Stage(value) if value == stage.stage)
                || matches!(row.destination, DefinitionTransitionDestination::Stage(value) if value == stage.stage)
        });
        if !routed {
            continue;
        }
        let project_stage = active(stage.stage);
        if !reachable.contains(&project_stage)
            || !stage.terminal && !reaches_terminal(project_stage, &graph, &terminals)
        {
            return Err(WorkflowDefinitionError::Reachability(
                stage.stage.as_str().to_owned(),
            ));
        }
    }
    Ok(())
}

fn detect_cycles(
    graph: &BTreeMap<DefinitionStageId, BTreeSet<DefinitionStageId>>,
) -> Result<(), WorkflowDefinitionError> {
    fn visit(
        stage: DefinitionStageId,
        graph: &BTreeMap<DefinitionStageId, BTreeSet<DefinitionStageId>>,
        state: &mut BTreeMap<DefinitionStageId, u8>,
    ) -> Result<(), WorkflowDefinitionError> {
        match state.get(&stage) {
            Some(1) => return Err(WorkflowDefinitionError::Cycle(stage.as_str().to_owned())),
            Some(2) => return Ok(()),
            _ => {}
        }
        state.insert(stage, 1);
        for next in graph.get(&stage).into_iter().flatten() {
            visit(*next, graph, state)?;
        }
        state.insert(stage, 2);
        Ok(())
    }
    let mut state = BTreeMap::new();
    for stage in graph.keys() {
        visit(*stage, graph, &mut state)?;
    }
    Ok(())
}

fn reaches_terminal(
    start: DefinitionStageId,
    graph: &BTreeMap<DefinitionStageId, BTreeSet<DefinitionStageId>>,
    terminals: &BTreeSet<DefinitionStageId>,
) -> bool {
    let mut seen = BTreeSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(stage) = queue.pop_front() {
        if terminals.contains(&stage) {
            return true;
        }
        for next in graph.get(&stage).into_iter().flatten() {
            if seen.insert(*next) {
                queue.push_back(*next);
            }
        }
    }
    false
}

fn stage_frame(stage: &StageDefinition) -> Value {
    json!([
        stage.stage.as_str(),
        stage.active_project_stage.as_str(),
        primitive_text(stage.engine_primitive),
        stage.action.map(action_frame),
        review_text(stage.review_kind),
        submission_text(stage.submission_policy),
        invalidation_text(stage.invalidation_class),
        stage.terminal,
    ])
}

fn action_frame(value: ActionDefinition) -> Value {
    json!([
        activation_text(value.activation),
        target_text(value.target_selector),
        role_text(value.role),
        action_kind_text(value.action_kind),
        value.precedence,
        dependency_text(value.dependency_selector),
    ])
}

fn transition_frame(row: &TransitionDefinition) -> Value {
    json!([
        match row.source {
            DefinitionTransitionSource::Unstarted => None,
            DefinitionTransitionSource::Stage(stage) => Some(stage.as_str()),
        },
        trigger_text(row.trigger),
        predicate_text(row.predicate),
        match row.destination {
            DefinitionTransitionDestination::Stay => "stay",
            DefinitionTransitionDestination::Stage(stage) => stage.as_str(),
        },
        row.recovery,
    ])
}

fn canonical_bytes(
    definition_id: &str,
    stages: Vec<Value>,
    transitions: Vec<Value>,
) -> Result<Vec<u8>, WorkflowDefinitionError> {
    serde_json::to_vec(&json!([
        DOMAIN_SEPARATOR,
        definition_id,
        stages,
        transitions
    ]))
    .map_err(|_| WorkflowDefinitionError::Serialization)
}

const fn primitive_text(value: EnginePrimitive) -> &'static str {
    match value {
        EnginePrimitive::Symbolic => "symbolic",
        EnginePrimitive::PlanningAuthoring => "planning_authoring",
        EnginePrimitive::PlanningReview => "planning_review",
        EnginePrimitive::TaskImplementation => "task_implementation",
        EnginePrimitive::BoundaryReview => "boundary_review",
        EnginePrimitive::PlanningGeneration => "planning_generation",
        EnginePrimitive::Publication => "publication",
        EnginePrimitive::Terminal => "terminal",
    }
}
const fn activation_text(value: Activation) -> &'static str {
    match value {
        Activation::ProjectCreated => "project_created",
        Activation::AcceptedPlanningSnapshot => "accepted_planning_snapshot",
        Activation::TaskImplementationCompleted => "task_implementation_completed",
        Activation::NormalStageAcceptance => "normal_stage_acceptance",
        Activation::Replanning => "replanning",
        Activation::DirectReopen => "direct_reopen",
    }
}
const fn target_text(value: TargetSelector) -> &'static str {
    match value {
        TargetSelector::Project => "project",
        TargetSelector::EveryTask => "every_task",
        TargetSelector::EveryCycle => "every_cycle",
        TargetSelector::EveryInitiative => "every_initiative",
        TargetSelector::CompletedTask => "completed_task",
    }
}
const fn dependency_text(value: DependencySelector) -> &'static str {
    match value {
        DependencySelector::None => "none",
        DependencySelector::DeclaredTaskPredecessors => "declared_task_predecessors",
        DependencySelector::DescendantTasks => "descendant_tasks",
        DependencySelector::DescendantCycles => "descendant_cycles",
        DependencySelector::DescendantInitiatives => "descendant_initiatives",
        DependencySelector::SameTaskImplementation => "same_task_implementation",
        DependencySelector::ProjectBoundary => "project_boundary",
    }
}
const fn review_text(value: ReviewKind) -> &'static str {
    match value {
        ReviewKind::None => "none",
        ReviewKind::Planning => "planning",
        ReviewKind::Boundary => "boundary",
    }
}
const fn submission_text(value: SubmissionPolicy) -> &'static str {
    match value {
        SubmissionPolicy::NormalRelease => "normal_release",
        SubmissionPolicy::PlanningReviewReturn => "planning_review_return",
        SubmissionPolicy::WorkerGitCompletion => "worker_git_completion",
        SubmissionPolicy::GeneratedPlanningCompletion => "generated_planning_completion",
        SubmissionPolicy::PublicationCompletion => "publication_completion",
        SubmissionPolicy::Terminal => "terminal",
    }
}
const fn invalidation_text(value: InvalidationClass) -> &'static str {
    match value {
        InvalidationClass::None => "none",
        InvalidationClass::Planning => "planning",
        InvalidationClass::Execution => "execution",
        InvalidationClass::Boundary => "boundary",
        InvalidationClass::Generation => "generation",
        InvalidationClass::Publication => "publication",
    }
}
const fn role_text(value: CoordinationRole) -> &'static str {
    match value {
        CoordinationRole::Coordinator => "coordinator",
        CoordinationRole::Worker => "worker",
        CoordinationRole::Reviewer => "reviewer",
    }
}
const fn action_kind_text(value: ActionKind) -> &'static str {
    match value {
        ActionKind::Author => "author",
        ActionKind::Implement => "implement",
        ActionKind::Review => "review",
        ActionKind::Verify => "verify",
        ActionKind::Generate => "generate",
        ActionKind::Publish => "publish",
    }
}
const fn trigger_text(value: TransitionTrigger) -> &'static str {
    match value {
        TransitionTrigger::ProjectStarted => "project_started",
        TransitionTrigger::AuthoringCompleted => "authoring_completed",
        TransitionTrigger::PlanningReviewAccepted => "planning_review_accepted",
        TransitionTrigger::StageAccepted => "stage_accepted",
        TransitionTrigger::ReplanningRequested => "replanning_requested",
        TransitionTrigger::PlanningReviewReturned => "planning_review_returned",
        TransitionTrigger::PlanningFindingCorrected => "planning_finding_corrected",
        TransitionTrigger::BoundaryChangesRequested => "boundary_changes_requested",
        TransitionTrigger::AcceptedTaskReviewReopened => "accepted_task_review_reopened",
        TransitionTrigger::DirectReopen => "direct_reopen",
    }
}
fn predicate_text(value: DefinitionTransitionPredicate) -> Cow<'static, str> {
    match value {
        DefinitionTransitionPredicate::Always => Cow::Borrowed("always"),
        DefinitionTransitionPredicate::NoPublishedSnapshot => {
            Cow::Borrowed("no_published_snapshot")
        }
        DefinitionTransitionPredicate::PublishedSnapshot => Cow::Borrowed("published_snapshot"),
        DefinitionTransitionPredicate::CandidatePublished => Cow::Borrowed("candidate_published"),
        DefinitionTransitionPredicate::CandidateAccepted => Cow::Borrowed("candidate_accepted"),
        DefinitionTransitionPredicate::AllActiveActionsAccepted => {
            Cow::Borrowed("all_active_actions_accepted")
        }
        DefinitionTransitionPredicate::PreservedExecutionAccepted => {
            Cow::Borrowed("preserved_execution_actions_accepted")
        }
        DefinitionTransitionPredicate::PreservedExecutionNotAccepted => {
            Cow::Borrowed("preserved_execution_shortcut_false")
        }
        DefinitionTransitionPredicate::ProjectBoundaryAccepted => {
            Cow::Borrowed("project_boundary_accepted")
        }
        DefinitionTransitionPredicate::AcceptedSnapshotAndReplacementPublished => {
            Cow::Borrowed("accepted_snapshot_and_replacement_published")
        }
        DefinitionTransitionPredicate::InterruptedStage(stage) => {
            Cow::Owned(format!("interrupted_stage_{}", stage.as_str()))
        }
        DefinitionTransitionPredicate::ObservedStage(stage) => {
            Cow::Owned(format!("observed_stage_{}", stage.as_str()))
        }
        DefinitionTransitionPredicate::DirectReopenValidated => {
            Cow::Borrowed("direct_reopen_validated")
        }
    }
}

fn empty_lifecycle_stage_schema() -> Schema {
    let mut schema = Map::new();
    schema.insert("type".to_owned(), Value::String("string".to_owned()));
    schema.insert("enum".to_owned(), Value::Array(Vec::new()));
    schema.into()
}

pub(super) fn workflow_lifecycle_stage_schema(workflow: &WorkflowDefinition) -> Schema {
    let mut schema = Map::new();
    schema.insert("type".to_owned(), Value::String("string".to_owned()));
    schema.insert("enum".to_owned(), workflow_stage_schema_values(workflow));
    schema.into()
}

fn workflow_stage_schema_values(workflow: &WorkflowDefinition) -> Value {
    Value::Array(
        workflow
            .stages()
            .iter()
            .map(|stage| Value::String(stage.stage().as_str().to_owned()))
            .collect(),
    )
}

static ACTIVE_WORKFLOW: OnceLock<Result<WorkflowDefinition, WorkflowDefinitionError>> =
    OnceLock::new();

#[cfg(test)]
pub(super) fn declarative_consumer_fixture(include_boundary_stage: bool) -> WorkflowDefinition {
    let fixture_stage = AuthoredStageId::new("fixture_boundary_review");
    let mut stages = vec![PRODUCTION_STAGES[3], PRODUCTION_STAGES[10]];
    let implementation_destination = if include_boundary_stage {
        stages.insert(
            1,
            AuthoredStageDefinition {
                stage: fixture_stage,
                active_project_stage: fixture_stage,
                engine_primitive: EnginePrimitive::BoundaryReview,
                action: action(
                    Activation::AcceptedPlanningSnapshot,
                    TargetSelector::EveryCycle,
                    CoordinationRole::Reviewer,
                    ActionKind::Review,
                    6,
                    DependencySelector::DescendantTasks,
                ),
                review_kind: ReviewKind::Boundary,
                submission_policy: SubmissionPolicy::NormalRelease,
                invalidation_class: InvalidationClass::Boundary,
                terminal: false,
            },
        );
        fixture_stage
    } else {
        authored_stage(LifecycleStage::Complete)
    };
    let mut transitions = vec![
        route(
            TransitionSource::Unstarted,
            TransitionTrigger::ProjectStarted,
            TransitionPredicate::NoPublishedSnapshot,
            TransitionDestination::Stage(LifecycleStage::Implementation),
            false,
        ),
        route(
            TransitionSource::Unstarted,
            TransitionTrigger::ProjectStarted,
            TransitionPredicate::PublishedSnapshot,
            TransitionDestination::Stage(LifecycleStage::Implementation),
            false,
        ),
        AuthoredTransitionDefinition {
            source: AuthoredTransitionSource::Stage(authored_stage(LifecycleStage::Implementation)),
            trigger: TransitionTrigger::StageAccepted,
            predicate: AuthoredTransitionPredicate::ProjectBoundaryAccepted,
            destination: AuthoredTransitionDestination::Stage(implementation_destination),
            recovery: false,
        },
    ];
    if include_boundary_stage {
        transitions.push(AuthoredTransitionDefinition {
            source: AuthoredTransitionSource::Stage(fixture_stage),
            trigger: TransitionTrigger::StageAccepted,
            predicate: AuthoredTransitionPredicate::AllActiveActionsAccepted,
            destination: AuthoredTransitionDestination::Stage(authored_stage(
                LifecycleStage::Complete,
            )),
            recovery: false,
        });
    }
    WorkflowDefinition::validate("fixture_consumer_v1", stages, transitions)
        .expect("declarative consumer fixture is valid")
}

pub(super) fn active_workflow()
-> Result<&'static WorkflowDefinition, &'static WorkflowDefinitionError> {
    match ACTIVE_WORKFLOW.get_or_init(|| {
        WorkflowDefinition::validate(
            PRODUCTION_DEFINITION_ID,
            PRODUCTION_STAGES.to_vec(),
            PRODUCTION_TRANSITIONS.to_vec(),
        )
    }) {
        Ok(definition) => Ok(definition),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct AuthoredFixture {
        definition_id: &'static str,
        stages: Vec<AuthoredStageDefinition>,
        transitions: Vec<AuthoredTransitionDefinition>,
    }

    fn two_stage_authored_fixture() -> AuthoredFixture {
        AuthoredFixture {
            definition_id: "fixture_v1",
            stages: vec![PRODUCTION_STAGES[1], PRODUCTION_STAGES[10]],
            transitions: vec![
                route(
                    TransitionSource::Unstarted,
                    TransitionTrigger::ProjectStarted,
                    TransitionPredicate::NoPublishedSnapshot,
                    TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
                    false,
                ),
                route(
                    TransitionSource::Unstarted,
                    TransitionTrigger::ProjectStarted,
                    TransitionPredicate::PublishedSnapshot,
                    TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
                    false,
                ),
                normal(
                    LifecycleStage::AuthoredPlanning,
                    TransitionTrigger::StageAccepted,
                    TransitionPredicate::AllActiveActionsAccepted,
                    LifecycleStage::Complete,
                ),
            ],
        }
    }

    fn assert_rejected(
        definition: AuthoredFixture,
        expected: fn(&WorkflowDefinitionError) -> bool,
    ) {
        let error = WorkflowDefinition::validate(
            definition.definition_id,
            definition.stages,
            definition.transitions,
        )
        .expect_err("invalid model must be rejected");
        assert!(expected(&error), "unexpected error: {error:?}");
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn optimized_build_validates_active_workflow() {
        active_workflow().expect("compiled production workflow must validate in optimized builds");
    }

    #[test]
    fn workflow_definition_rejects_invalid_models() {
        let fixture = two_stage_authored_fixture();
        assert!(matches!(
            WorkflowDefinition::validate(
                "Invalid",
                fixture.stages.clone(),
                fixture.transitions.clone()
            ),
            Err(WorkflowDefinitionError::Identity {
                kind: "definition",
                ..
            })
        ));
        assert!(matches!(
            WorkflowDefinition::validate(
                "stay",
                fixture.stages.clone(),
                fixture.transitions.clone()
            ),
            Err(WorkflowDefinitionError::Identity { .. })
        ));
        assert!(matches!(
            WorkflowDefinition::validate("fixture_v1", Vec::new(), fixture.transitions.clone()),
            Err(WorkflowDefinitionError::Empty("stages"))
        ));
        assert!(matches!(
            WorkflowDefinition::validate("fixture_v1", fixture.stages.clone(), Vec::new()),
            Err(WorkflowDefinitionError::Empty("transitions"))
        ));

        let mut duplicate = fixture.clone();
        duplicate.stages.push(duplicate.stages[0]);
        assert_rejected(duplicate, |error| {
            matches!(
                error,
                WorkflowDefinitionError::Identity { kind: "stage", .. }
            )
        });

        let mut no_start = fixture.clone();
        no_start.transitions.remove(0);
        assert_rejected(no_start, |error| {
            matches!(error, WorkflowDefinitionError::Transition { .. })
        });

        let mut ambiguous = fixture.clone();
        ambiguous.transitions.push(route(
            TransitionSource::Unstarted,
            TransitionTrigger::ProjectStarted,
            TransitionPredicate::Always,
            TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
            false,
        ));
        assert_rejected(ambiguous, |error| {
            matches!(error, WorkflowDefinitionError::Transition { .. })
        });

        let mut invalid_transition_authority = fixture.clone();
        invalid_transition_authority.transitions[2] = route(
            TransitionSource::Stage(LifecycleStage::AuthoredPlanning),
            TransitionTrigger::PlanningReviewReturned,
            TransitionPredicate::InterruptedStage(LifecycleStage::AuthoredPlanning),
            TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
            true,
        );
        assert_rejected(invalid_transition_authority, |error| {
            matches!(error, WorkflowDefinitionError::Transition { .. })
        });

        let mut no_terminal = fixture.clone();
        no_terminal.stages.pop();
        no_terminal.transitions.pop();
        assert_rejected(no_terminal, |error| {
            matches!(error, WorkflowDefinitionError::Authority(_))
        });

        let mut terminal_action = fixture.clone();
        terminal_action.stages[1].action = terminal_action.stages[0].action;
        assert_rejected(terminal_action, |error| {
            matches!(error, WorkflowDefinitionError::Authority(_))
        });

        let mut terminal_outgoing = fixture.clone();
        terminal_outgoing.transitions.push(normal(
            LifecycleStage::Complete,
            TransitionTrigger::StageAccepted,
            TransitionPredicate::AllActiveActionsAccepted,
            LifecycleStage::AuthoredPlanning,
        ));
        assert_rejected(terminal_outgoing, |error| {
            matches!(
                error,
                WorkflowDefinitionError::Authority(_) | WorkflowDefinitionError::Transition { .. }
            )
        });

        let mut dangling = fixture.clone();
        dangling.stages.pop();
        assert_rejected(dangling, |error| {
            matches!(error, WorkflowDefinitionError::Reference { .. })
        });

        let mut symbolic = AuthoredFixture {
            definition_id: PRODUCTION_DEFINITION_ID,
            stages: PRODUCTION_STAGES.to_vec(),
            transitions: PRODUCTION_TRANSITIONS.to_vec(),
        };
        symbolic.stages[0].action = symbolic.stages[1].action;
        assert_rejected(symbolic, |error| {
            matches!(error, WorkflowDefinitionError::Authority(_))
        });

        let mut unreachable = fixture.clone();
        unreachable.transitions[0].destination =
            AuthoredTransitionDestination::Stage(authored_stage(LifecycleStage::Complete));
        unreachable.transitions[1].destination =
            AuthoredTransitionDestination::Stage(authored_stage(LifecycleStage::Complete));
        assert_rejected(unreachable, |error| {
            matches!(error, WorkflowDefinitionError::Reachability(_))
        });

        let mut cycle = AuthoredFixture {
            definition_id: "cycle_fixture",
            stages: vec![
                PRODUCTION_STAGES[1],
                PRODUCTION_STAGES[2],
                PRODUCTION_STAGES[10],
            ],
            transitions: vec![
                route(
                    TransitionSource::Unstarted,
                    TransitionTrigger::ProjectStarted,
                    TransitionPredicate::NoPublishedSnapshot,
                    TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
                    false,
                ),
                route(
                    TransitionSource::Unstarted,
                    TransitionTrigger::ProjectStarted,
                    TransitionPredicate::PublishedSnapshot,
                    TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
                    false,
                ),
                normal(
                    LifecycleStage::AuthoredPlanning,
                    TransitionTrigger::StageAccepted,
                    TransitionPredicate::AllActiveActionsAccepted,
                    LifecycleStage::PlanningReview,
                ),
                normal(
                    LifecycleStage::PlanningReview,
                    TransitionTrigger::StageAccepted,
                    TransitionPredicate::AllActiveActionsAccepted,
                    LifecycleStage::AuthoredPlanning,
                ),
            ],
        };
        assert_rejected(cycle.clone(), |error| {
            matches!(error, WorkflowDefinitionError::Cycle(_))
        });
        cycle.transitions[3] = route(
            TransitionSource::Stage(LifecycleStage::PlanningReview),
            TransitionTrigger::PlanningReviewReturned,
            TransitionPredicate::InterruptedStage(LifecycleStage::AuthoredPlanning),
            TransitionDestination::Stage(LifecycleStage::AuthoredPlanning),
            true,
        );
        assert_rejected(cycle, |error| {
            matches!(error, WorkflowDefinitionError::Reachability(_))
        });

        let mut invalid_action = fixture.clone();
        invalid_action.stages[0]
            .action
            .as_mut()
            .expect("action")
            .role = CoordinationRole::Worker;
        assert_rejected(invalid_action, |error| {
            matches!(error, WorkflowDefinitionError::Action { .. })
        });

        let mut invalid_active_stage = fixture.clone();
        invalid_active_stage.stages[0].active_project_stage =
            authored_stage(LifecycleStage::Complete);
        assert_rejected(invalid_active_stage, |error| {
            matches!(error, WorkflowDefinitionError::Action { .. })
        });

        let mut precedence = AuthoredFixture {
            definition_id: PRODUCTION_DEFINITION_ID,
            stages: PRODUCTION_STAGES.to_vec(),
            transitions: PRODUCTION_TRANSITIONS.to_vec(),
        };
        precedence.stages[3]
            .action
            .as_mut()
            .expect("action")
            .precedence = 4;
        assert_rejected(precedence, |error| {
            matches!(error, WorkflowDefinitionError::Precedence(_))
        });

        let mut authority = fixture;
        authority.stages[0].submission_policy = SubmissionPolicy::PublicationCompletion;
        assert_rejected(authority, |error| {
            matches!(error, WorkflowDefinitionError::Authority(_))
        });
    }

    #[test]
    fn workflow_definition_rejects_incomplete_startup_coverage() {
        for omitted in [
            AuthoredTransitionPredicate::NoPublishedSnapshot,
            AuthoredTransitionPredicate::PublishedSnapshot,
        ] {
            let mut fixture = two_stage_authored_fixture();
            fixture.transitions.retain(|row| row.predicate != omitted);
            assert!(matches!(
                WorkflowDefinition::validate(
                    fixture.definition_id,
                    fixture.stages,
                    fixture.transitions,
                ),
                Err(WorkflowDefinitionError::Transition {
                    stage,
                    reason: "startup predicates do not cover every supported context",
                }) if stage == "unstarted"
            ));
        }

        let mut unconditional = two_stage_authored_fixture();
        unconditional.transitions.remove(1);
        unconditional.transitions[0].predicate = AuthoredTransitionPredicate::Always;
        WorkflowDefinition::validate(
            unconditional.definition_id,
            unconditional.stages,
            unconditional.transitions,
        )
        .expect("one unconditional startup route covers both contexts");
    }

    #[test]
    fn workflow_definition_normalizes_private_fixture_ids_and_rejects_invalid_authored_ids() {
        for fixture_id in [
            AuthoredStageId::new("fixture_boundary_review"),
            AuthoredStageId::new("fixture_release_review"),
        ] {
            let mut inserted = two_stage_authored_fixture();
            inserted.stages.insert(
                1,
                AuthoredStageDefinition {
                    stage: fixture_id,
                    active_project_stage: fixture_id,
                    engine_primitive: EnginePrimitive::BoundaryReview,
                    action: action(
                        Activation::AcceptedPlanningSnapshot,
                        TargetSelector::EveryCycle,
                        CoordinationRole::Reviewer,
                        ActionKind::Review,
                        6,
                        DependencySelector::DescendantTasks,
                    ),
                    review_kind: ReviewKind::Boundary,
                    submission_policy: SubmissionPolicy::NormalRelease,
                    invalidation_class: InvalidationClass::Boundary,
                    terminal: false,
                },
            );
            inserted.transitions[2].destination = AuthoredTransitionDestination::Stage(fixture_id);
            inserted.transitions.push(AuthoredTransitionDefinition {
                source: AuthoredTransitionSource::Stage(fixture_id),
                trigger: TransitionTrigger::StageAccepted,
                predicate: AuthoredTransitionPredicate::AllActiveActionsAccepted,
                destination: AuthoredTransitionDestination::Stage(authored_stage(
                    LifecycleStage::Complete,
                )),
                recovery: false,
            });

            let normalized = WorkflowDefinition::validate(
                inserted.definition_id,
                inserted.stages,
                inserted.transitions,
            )
            .expect("private fixture stage is a valid static definition ID");
            let fixture_stage =
                DefinitionStageId::from_authored(fixture_id).expect("static fixture ID");
            assert_eq!(fixture_stage.lifecycle_stage(), None);
            assert!(normalized.stage_by_id(fixture_stage).is_some_and(|row| {
                row.active_project_stage == row.stage
                    && row.engine_primitive == EnginePrimitive::BoundaryReview
            }));
        }

        let fixture_id = AuthoredStageId::new("fixture_boundary_review");

        let removed = two_stage_authored_fixture();
        let normalized = WorkflowDefinition::validate(
            removed.definition_id,
            removed.stages,
            removed.transitions,
        )
        .expect("reconnected definition without fixture stage");
        assert!(
            normalized
                .stages()
                .iter()
                .all(|row| row.stage.as_str() != fixture_id.as_str())
        );

        for invalid in ["Invalid", "fixture__missing"] {
            let mut definition = two_stage_authored_fixture();
            definition.stages[0].stage = AuthoredStageId::new(invalid);
            assert!(matches!(
                WorkflowDefinition::validate(
                    definition.definition_id,
                    definition.stages,
                    definition.transitions,
                ),
                Err(WorkflowDefinitionError::Identity {
                    kind: "stage",
                    value,
                }) if value == invalid
            ));
        }

        let mut dangling = two_stage_authored_fixture();
        dangling.transitions[2].destination =
            AuthoredTransitionDestination::Stage(AuthoredStageId::new("fixture_missing"));
        assert!(matches!(
            WorkflowDefinition::validate(
                dangling.definition_id,
                dangling.stages,
                dangling.transitions,
            ),
            Err(WorkflowDefinitionError::Reference {
                kind: "transition-destination",
                stage,
            }) if stage == "fixture_missing"
        ));
    }

    #[test]
    fn workflow_definition_matches_canonical_digest_vector() {
        let stages = vec![
            json!([
                "start",
                "start",
                "planning_authoring",
                [
                    "project_created",
                    "project",
                    "coordinator",
                    "author",
                    1,
                    "none"
                ],
                "none",
                "normal_release",
                "planning",
                false
            ]),
            json!([
                "done", "done", "terminal", null, "none", "terminal", "none", true
            ]),
        ];
        let transitions = vec![
            json!([
                null,
                "project_started",
                "no_published_snapshot",
                "start",
                false
            ]),
            json!([
                "start",
                "stage_accepted",
                "all_active_actions_accepted",
                "done",
                false
            ]),
        ];
        let bytes = canonical_bytes("fixture_v1", stages, transitions).expect("canonical bytes");
        assert_eq!(bytes.len(), 399);
        assert_eq!(
            String::from_utf8(bytes.clone()).expect("UTF-8"),
            r#"["pisct:coordination:workflow-definition:v1","fixture_v1",[["start","start","planning_authoring",["project_created","project","coordinator","author",1,"none"],"none","normal_release","planning",false],["done","done","terminal",null,"none","terminal","none",true]],[[null,"project_started","no_published_snapshot","start",false],["start","stage_accepted","all_active_actions_accepted","done",false]]]"#,
        );
        assert_eq!(
            sha256::digest_hex(&bytes),
            "sha256:c34912da8a8bec8dccad19eb4780435119f5610f7a6a917afe44da9b7f4bc38d"
        );
    }

    #[test]
    fn lifecycle_stage_schema_comes_from_definition() {
        let schema = serde_json::to_value(schemars::schema_for!(
            super::super::role::LifecycleStageInput
        ))
        .expect("stage schema");
        assert_eq!(
            schema["enum"],
            serde_json::to_value(workflow_lifecycle_stage_schema(
                active_workflow().expect("production workflow")
            ))
            .expect("workflow schema")["enum"]
        );
        assert_eq!(
            schema["enum"],
            json!([
                "directive",
                "authored_planning",
                "planning_review",
                "implementation",
                "task_review",
                "holistic_cycle_review",
                "initiative_review",
                "project_review",
                "generated_planning_snapshot",
                "authorized_publication",
                "complete",
            ])
        );
    }

    #[test]
    fn workflow_definition_provides_typed_queries_and_stage_json() {
        let workflow = active_workflow().expect("production definition");
        assert_eq!(workflow.definition_id(), PRODUCTION_DEFINITION_ID);
        assert_eq!(workflow.stages().len(), 11);
        assert_eq!(workflow.transitions().len(), 29);
        assert_eq!(
            workflow.active_project_stage(LifecycleStage::TaskReview),
            Some(LifecycleStage::Implementation)
        );
        assert_eq!(
            workflow
                .action(LifecycleStage::Implementation)
                .map(|value| value.precedence),
            Some(5)
        );
        assert_eq!(
            workflow
                .transition_rows(
                    TransitionSource::Stage(LifecycleStage::Complete),
                    TransitionTrigger::DirectReopen
                )
                .count(),
            1
        );
        assert_eq!(
            serde_json::to_string(&LifecycleStage::TaskReview).expect("serialize"),
            "\"task_review\""
        );
        assert_eq!(
            serde_json::from_str::<LifecycleStage>("\"task_review\"").expect("parse"),
            LifecycleStage::TaskReview
        );
        assert!(serde_json::from_str::<LifecycleStage>("\"unknown\"").is_err());
        assert!(
            workflow
                .contract_digest()
                .expect("digest")
                .starts_with("sha256:")
        );
        assert_eq!(LifecycleStage::TaskReview.to_string(), "task_review");
        assert_eq!(
            activation_text(Activation::NormalStageAcceptance),
            "normal_stage_acceptance"
        );
        assert_eq!(activation_text(Activation::Replanning), "replanning");
        assert_eq!(activation_text(Activation::DirectReopen), "direct_reopen");
    }
}
