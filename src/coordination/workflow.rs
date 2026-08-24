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
    path::EntityKind,
    sha256,
};

const DOMAIN_SEPARATOR: &str = "pisct:coordination:workflow-definition:v2";
const PRODUCTION_DEFINITION_ID: &str = "pisct_default_workflow_v2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EnginePrimitive {
    Symbolic,
    PlanningAuthoring,
    PlanningReview,
    TaskImplementation,
    BoundaryReview,
    SprawlReview,
    Cleanup,
    Finalization,
    PlanningGeneration,
    Publication,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Activation {
    AcceptedPlanningSnapshot,
    TaskImplementationCompleted,
    NormalStageAcceptance,
    Replanning,
    DirectReopen,
    CycleReviewAccepted,
    CyclePublicationVerified,
    InitiativeReviewAccepted,
    ProjectClosureSatisfied,
    FinalizationAccepted,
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
    SameCycleCorrectness,
    SameCyclePublication,
    DescendantCycleCleanup,
    SameInitiativeCorrectness,
    AllInitiativeSprawl,
    ProjectFinalization,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReviewKind {
    None,
    Planning,
    Boundary,
    Sprawl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubmissionPolicy {
    NormalRelease,
    PlanningReviewReturn,
    WorkerGitCompletion,
    GeneratedPlanningCompletion,
    PublicationCompletion,
    CleanupResult,
    SprawlDecision,
    FinalizationGitCompletion,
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
    Cleanup,
    Sprawl,
    Finalization,
}

macro_rules! definition_id {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub(super) struct $name(&'static str);

        impl $name {
            const fn new(value: &'static str) -> Self {
                Self(value)
            }

            #[must_use]
            pub(super) const fn as_str(self) -> &'static str {
                self.0
            }
        }
    };
}

definition_id!(VerificationProfileId);
definition_id!(CapabilityId);
definition_id!(PrerequisiteId);
definition_id!(ReviewProtocolId);
definition_id!(SubmissionPolicyId);
definition_id!(InvalidationPolicyId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicationKind {
    Cycle,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VerificationProfileDefinition {
    id: VerificationProfileId,
    required_evidence: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CapabilityDefinition {
    id: CapabilityId,
    role: CoordinationRole,
    target_selector: TargetSelector,
    draft_concurrency: bool,
    publication_quiescence: bool,
    frozen_repository_basis: bool,
    git_span_forbidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PrerequisiteDefinition {
    id: PrerequisiteId,
    selector: DependencySelector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReviewProtocolDefinition {
    id: ReviewProtocolId,
    kind: ReviewKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SubmissionPolicyDefinition {
    id: SubmissionPolicyId,
    policy: SubmissionPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InvalidationPolicyDefinition {
    id: InvalidationPolicyId,
    class: InvalidationClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PublicationProfileDefinition {
    kind: PublicationKind,
    profile: VerificationProfileId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ActionDefinition {
    pub(super) activation: Activation,
    pub(super) target_selector: TargetSelector,
    pub(super) role: CoordinationRole,
    pub(super) action_kind: ActionKind,
    pub(super) precedence: u16,
    prerequisite: PrerequisiteId,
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
    verification_profile: VerificationProfileId,
    capabilities: &'static [CapabilityId],
    review_protocol: ReviewProtocolId,
    review_kind: ReviewKind,
    submission_policy_id: SubmissionPolicyId,
    submission_policy: SubmissionPolicy,
    invalidation_policy: InvalidationPolicyId,
    invalidation_class: InvalidationClass,
    terminal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StageDefinition {
    stage: DefinitionStageId,
    active_project_stage: DefinitionStageId,
    pub(super) engine_primitive: EnginePrimitive,
    pub(super) action: Option<ActionDefinition>,
    verification_profile: VerificationProfileId,
    capabilities: &'static [CapabilityId],
    review_protocol: ReviewProtocolId,
    pub(super) review_kind: ReviewKind,
    submission_policy_id: SubmissionPolicyId,
    pub(super) submission_policy: SubmissionPolicy,
    invalidation_policy: InvalidationPolicyId,
    pub(super) invalidation_class: InvalidationClass,
    pub(super) terminal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct LifecycleStage(&'static str);

#[expect(
    non_upper_case_globals,
    reason = "compatibility names preserve existing internal stage references"
)]
impl LifecycleStage {
    pub(super) const Directive: Self = Self("directive");
    pub(super) const AuthoredPlanning: Self = Self("planning_draft");
    pub(super) const PlanningReview: Self = Self("planning_review");
    pub(super) const Implementation: Self = Self("implementation");
    pub(super) const TaskReview: Self = Self("task_review");
    pub(super) const HolisticCycleReview: Self = Self("holistic_cycle_review");
    pub(super) const CyclePublication: Self = Self("cycle_publication");
    pub(super) const CycleCleanup: Self = Self("cycle_cleanup");
    pub(super) const InitiativeReview: Self = Self("initiative_review");
    pub(super) const SprawlReview: Self = Self("sprawl_review");
    pub(super) const ProjectFinalization: Self = Self("project_finalization");
    pub(super) const ProjectReview: Self = Self("project_review");
    pub(super) const GeneratedPlanningSnapshot: Self = Self("generated_planning_snapshot");
    pub(super) const AuthorizedPublication: Self = Self("authorized_publication");
    pub(super) const Complete: Self = Self("complete");

    #[must_use]
    pub(super) const fn as_str(self) -> &'static str {
        self.0
    }

    fn from_authored(value: AuthoredStageId) -> Option<Self> {
        valid_identifier(value.as_str()).then_some(Self(value.as_str()))
    }

    pub(super) fn parse(value: &str) -> Result<Self, LifecycleStageParseError> {
        active_workflow()
            .map_err(|error| LifecycleStageParseError::Definition(error.to_string()))?
            .lifecycle_stage_named(value)
            .ok_or_else(|| LifecycleStageParseError::Unknown(value.to_owned()))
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

const PROFILE_TASK_FOCUSED: VerificationProfileId = VerificationProfileId::new("task_focused");
const PROFILE_CYCLE_UNIT: VerificationProfileId = VerificationProfileId::new("cycle_unit");
const PROFILE_INITIATIVE_FULL: VerificationProfileId =
    VerificationProfileId::new("initiative_full");
const PROFILE_PROJECT_FINALIZATION: VerificationProfileId =
    VerificationProfileId::new("project_finalization");
const PROFILE_NONE: VerificationProfileId = VerificationProfileId::new("none");
const CAPABILITY_PLANNING_UPDATE: CapabilityId = CapabilityId::new("planning_update");

const VERIFICATION_PROFILES: &[VerificationProfileDefinition] = &[
    VerificationProfileDefinition {
        id: PROFILE_TASK_FOCUSED,
        required_evidence: "exact task red green and deterministic checks",
    },
    VerificationProfileDefinition {
        id: PROFILE_CYCLE_UNIT,
        required_evidence: "affected unit checks and focused integration",
    },
    VerificationProfileDefinition {
        id: PROFILE_INITIATIVE_FULL,
        required_evidence: "complete configured repository gate",
    },
    VerificationProfileDefinition {
        id: PROFILE_PROJECT_FINALIZATION,
        required_evidence: "version manifest artifact git and publication checks",
    },
    VerificationProfileDefinition {
        id: PROFILE_NONE,
        required_evidence: "no executable gate",
    },
];

const CAPABILITIES: &[CapabilityDefinition] = &[CapabilityDefinition {
    id: CAPABILITY_PLANNING_UPDATE,
    role: CoordinationRole::Coordinator,
    target_selector: TargetSelector::Project,
    draft_concurrency: true,
    publication_quiescence: true,
    frozen_repository_basis: true,
    git_span_forbidden: true,
}];

const PREREQUISITES: &[PrerequisiteDefinition] = &[
    PrerequisiteDefinition {
        id: PrerequisiteId::new("none"),
        selector: DependencySelector::None,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("declared_task_predecessors"),
        selector: DependencySelector::DeclaredTaskPredecessors,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("descendant_tasks"),
        selector: DependencySelector::DescendantTasks,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("descendant_cycles"),
        selector: DependencySelector::DescendantCycles,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("descendant_initiatives"),
        selector: DependencySelector::DescendantInitiatives,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("same_task_implementation"),
        selector: DependencySelector::SameTaskImplementation,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("project_boundary"),
        selector: DependencySelector::ProjectBoundary,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("same_cycle_correctness"),
        selector: DependencySelector::SameCycleCorrectness,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("same_cycle_publication"),
        selector: DependencySelector::SameCyclePublication,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("descendant_cycle_cleanup"),
        selector: DependencySelector::DescendantCycleCleanup,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("same_initiative_correctness"),
        selector: DependencySelector::SameInitiativeCorrectness,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("all_initiative_sprawl"),
        selector: DependencySelector::AllInitiativeSprawl,
    },
    PrerequisiteDefinition {
        id: PrerequisiteId::new("project_finalization"),
        selector: DependencySelector::ProjectFinalization,
    },
];

const REVIEW_PROTOCOLS: &[ReviewProtocolDefinition] = &[
    ReviewProtocolDefinition {
        id: ReviewProtocolId::new("none"),
        kind: ReviewKind::None,
    },
    ReviewProtocolDefinition {
        id: ReviewProtocolId::new("planning"),
        kind: ReviewKind::Planning,
    },
    ReviewProtocolDefinition {
        id: ReviewProtocolId::new("boundary"),
        kind: ReviewKind::Boundary,
    },
    ReviewProtocolDefinition {
        id: ReviewProtocolId::new("sprawl"),
        kind: ReviewKind::Sprawl,
    },
];

const SUBMISSION_POLICIES: &[SubmissionPolicyDefinition] = &[
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("normal_release"),
        policy: SubmissionPolicy::NormalRelease,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("planning_review_return"),
        policy: SubmissionPolicy::PlanningReviewReturn,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("worker_git_completion"),
        policy: SubmissionPolicy::WorkerGitCompletion,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("generated_planning_completion"),
        policy: SubmissionPolicy::GeneratedPlanningCompletion,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("publication_completion"),
        policy: SubmissionPolicy::PublicationCompletion,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("cleanup_result"),
        policy: SubmissionPolicy::CleanupResult,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("sprawl_decision"),
        policy: SubmissionPolicy::SprawlDecision,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("finalization_git_completion"),
        policy: SubmissionPolicy::FinalizationGitCompletion,
    },
    SubmissionPolicyDefinition {
        id: SubmissionPolicyId::new("terminal"),
        policy: SubmissionPolicy::Terminal,
    },
];

const INVALIDATION_POLICIES: &[InvalidationPolicyDefinition] = &[
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("none"),
        class: InvalidationClass::None,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("planning"),
        class: InvalidationClass::Planning,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("execution"),
        class: InvalidationClass::Execution,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("boundary"),
        class: InvalidationClass::Boundary,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("generation"),
        class: InvalidationClass::Generation,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("publication"),
        class: InvalidationClass::Publication,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("cleanup"),
        class: InvalidationClass::Cleanup,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("sprawl"),
        class: InvalidationClass::Sprawl,
    },
    InvalidationPolicyDefinition {
        id: InvalidationPolicyId::new("finalization"),
        class: InvalidationClass::Finalization,
    },
];

const PUBLICATION_PROFILES: &[PublicationProfileDefinition] = &[
    PublicationProfileDefinition {
        kind: PublicationKind::Cycle,
        profile: PROFILE_CYCLE_UNIT,
    },
    PublicationProfileDefinition {
        kind: PublicationKind::Project,
        profile: PROFILE_PROJECT_FINALIZATION,
    },
];

const PLANNING_UPDATE: &[CapabilityId] = &[CAPABILITY_PLANNING_UPDATE];
const NO_CAPABILITIES: &[CapabilityId] = &[];

const fn prerequisite_id(selector: DependencySelector) -> PrerequisiteId {
    PrerequisiteId::new(dependency_text(selector))
}

const fn review_protocol_id(kind: ReviewKind) -> ReviewProtocolId {
    ReviewProtocolId::new(review_text(kind))
}

const fn submission_policy_id(policy: SubmissionPolicy) -> SubmissionPolicyId {
    SubmissionPolicyId::new(submission_text(policy))
}

const fn invalidation_policy_id(class: InvalidationClass) -> InvalidationPolicyId {
    InvalidationPolicyId::new(invalidation_text(class))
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
        prerequisite: prerequisite_id(dependency_selector),
        dependency_selector,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "one const constructor mirrors the complete validated stage declaration row"
)]
const fn stage(
    stage: LifecycleStage,
    active_project_stage: LifecycleStage,
    engine_primitive: EnginePrimitive,
    action: Option<ActionDefinition>,
    verification_profile: VerificationProfileId,
    capabilities: &'static [CapabilityId],
    review_kind: ReviewKind,
    submission_policy: SubmissionPolicy,
    invalidation_class: InvalidationClass,
    terminal: bool,
) -> AuthoredStageDefinition {
    AuthoredStageDefinition {
        stage: AuthoredStageId::new(stage.as_str()),
        active_project_stage: AuthoredStageId::new(active_project_stage.as_str()),
        engine_primitive,
        action,
        verification_profile,
        capabilities,
        review_protocol: review_protocol_id(review_kind),
        review_kind,
        submission_policy_id: submission_policy_id(submission_policy),
        submission_policy,
        invalidation_policy: invalidation_policy_id(invalidation_class),
        invalidation_class,
        terminal,
    }
}

const PRODUCTION_STAGES: &[AuthoredStageDefinition] = &[
    stage(
        LifecycleStage::Directive,
        LifecycleStage::Directive,
        EnginePrimitive::Symbolic,
        None,
        PROFILE_NONE,
        NO_CAPABILITIES,
        ReviewKind::None,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::None,
        false,
    ),
    stage(
        LifecycleStage::AuthoredPlanning,
        LifecycleStage::AuthoredPlanning,
        EnginePrimitive::PlanningAuthoring,
        None,
        PROFILE_NONE,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Planning,
        false,
    ),
    stage(
        LifecycleStage::PlanningReview,
        LifecycleStage::PlanningReview,
        EnginePrimitive::PlanningReview,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::Project,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            3,
            DependencySelector::None,
        ),
        PROFILE_NONE,
        PLANNING_UPDATE,
        ReviewKind::Planning,
        SubmissionPolicy::PlanningReviewReturn,
        InvalidationClass::Planning,
        false,
    ),
    stage(
        LifecycleStage::Implementation,
        LifecycleStage::Implementation,
        EnginePrimitive::TaskImplementation,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::EveryTask,
            CoordinationRole::Worker,
            ActionKind::Implement,
            5,
            DependencySelector::DeclaredTaskPredecessors,
        ),
        PROFILE_TASK_FOCUSED,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::WorkerGitCompletion,
        InvalidationClass::Execution,
        false,
    ),
    stage(
        LifecycleStage::TaskReview,
        LifecycleStage::Implementation,
        EnginePrimitive::BoundaryReview,
        action(
            Activation::TaskImplementationCompleted,
            TargetSelector::CompletedTask,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            4,
            DependencySelector::SameTaskImplementation,
        ),
        PROFILE_TASK_FOCUSED,
        PLANNING_UPDATE,
        ReviewKind::Boundary,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Boundary,
        false,
    ),
    stage(
        LifecycleStage::HolisticCycleReview,
        LifecycleStage::Implementation,
        EnginePrimitive::BoundaryReview,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::EveryCycle,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            6,
            DependencySelector::DescendantTasks,
        ),
        PROFILE_CYCLE_UNIT,
        PLANNING_UPDATE,
        ReviewKind::Boundary,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Boundary,
        false,
    ),
    stage(
        LifecycleStage::InitiativeReview,
        LifecycleStage::Implementation,
        EnginePrimitive::BoundaryReview,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::EveryInitiative,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            7,
            DependencySelector::DescendantCycles,
        ),
        PROFILE_INITIATIVE_FULL,
        PLANNING_UPDATE,
        ReviewKind::Boundary,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Boundary,
        false,
    ),
    stage(
        LifecycleStage::ProjectReview,
        LifecycleStage::Implementation,
        EnginePrimitive::BoundaryReview,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::Project,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            8,
            DependencySelector::DescendantInitiatives,
        ),
        PROFILE_PROJECT_FINALIZATION,
        PLANNING_UPDATE,
        ReviewKind::Boundary,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Boundary,
        false,
    ),
    stage(
        LifecycleStage::GeneratedPlanningSnapshot,
        LifecycleStage::GeneratedPlanningSnapshot,
        EnginePrimitive::PlanningGeneration,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::Project,
            CoordinationRole::Coordinator,
            ActionKind::Generate,
            9,
            DependencySelector::ProjectBoundary,
        ),
        PROFILE_PROJECT_FINALIZATION,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::GeneratedPlanningCompletion,
        InvalidationClass::Generation,
        false,
    ),
    stage(
        LifecycleStage::AuthorizedPublication,
        LifecycleStage::AuthorizedPublication,
        EnginePrimitive::Publication,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::Project,
            CoordinationRole::Coordinator,
            ActionKind::Publish,
            10,
            DependencySelector::ProjectBoundary,
        ),
        PROFILE_PROJECT_FINALIZATION,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::PublicationCompletion,
        InvalidationClass::Publication,
        false,
    ),
    stage(
        LifecycleStage::Complete,
        LifecycleStage::Complete,
        EnginePrimitive::Terminal,
        None,
        PROFILE_NONE,
        NO_CAPABILITIES,
        ReviewKind::None,
        SubmissionPolicy::Terminal,
        InvalidationClass::None,
        true,
    ),
];

// These rows are the reusable closure protocols consumed by the closure reducer. They are
// validated with every compiled workflow, while role-action projection activation remains a
// separate integration boundary.
const CLOSURE_PROTOCOL_STAGES: &[AuthoredStageDefinition] = &[
    stage(
        LifecycleStage::CyclePublication,
        LifecycleStage::Implementation,
        EnginePrimitive::Publication,
        action(
            Activation::CycleReviewAccepted,
            TargetSelector::EveryCycle,
            CoordinationRole::Coordinator,
            ActionKind::Publish,
            50,
            DependencySelector::SameCycleCorrectness,
        ),
        PROFILE_CYCLE_UNIT,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::PublicationCompletion,
        InvalidationClass::Publication,
        false,
    ),
    stage(
        LifecycleStage::CycleCleanup,
        LifecycleStage::Implementation,
        EnginePrimitive::Cleanup,
        action(
            Activation::CyclePublicationVerified,
            TargetSelector::EveryCycle,
            CoordinationRole::Coordinator,
            ActionKind::Verify,
            60,
            DependencySelector::SameCyclePublication,
        ),
        PROFILE_NONE,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::CleanupResult,
        InvalidationClass::Cleanup,
        false,
    ),
    stage(
        LifecycleStage::InitiativeReview,
        LifecycleStage::Implementation,
        EnginePrimitive::BoundaryReview,
        action(
            Activation::AcceptedPlanningSnapshot,
            TargetSelector::EveryInitiative,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            70,
            DependencySelector::DescendantCycleCleanup,
        ),
        PROFILE_INITIATIVE_FULL,
        PLANNING_UPDATE,
        ReviewKind::Boundary,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Boundary,
        false,
    ),
    stage(
        LifecycleStage::SprawlReview,
        LifecycleStage::Implementation,
        EnginePrimitive::SprawlReview,
        action(
            Activation::InitiativeReviewAccepted,
            TargetSelector::EveryInitiative,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            80,
            DependencySelector::SameInitiativeCorrectness,
        ),
        PROFILE_NONE,
        PLANNING_UPDATE,
        ReviewKind::Sprawl,
        SubmissionPolicy::SprawlDecision,
        InvalidationClass::Sprawl,
        false,
    ),
    stage(
        LifecycleStage::ProjectFinalization,
        LifecycleStage::ProjectFinalization,
        EnginePrimitive::Finalization,
        action(
            Activation::ProjectClosureSatisfied,
            TargetSelector::Project,
            CoordinationRole::Coordinator,
            ActionKind::Publish,
            90,
            DependencySelector::AllInitiativeSprawl,
        ),
        PROFILE_PROJECT_FINALIZATION,
        PLANNING_UPDATE,
        ReviewKind::None,
        SubmissionPolicy::FinalizationGitCompletion,
        InvalidationClass::Finalization,
        false,
    ),
    stage(
        LifecycleStage::ProjectReview,
        LifecycleStage::ProjectReview,
        EnginePrimitive::BoundaryReview,
        action(
            Activation::FinalizationAccepted,
            TargetSelector::Project,
            CoordinationRole::Reviewer,
            ActionKind::Review,
            100,
            DependencySelector::ProjectFinalization,
        ),
        PROFILE_PROJECT_FINALIZATION,
        PLANNING_UPDATE,
        ReviewKind::Boundary,
        SubmissionPolicy::NormalRelease,
        InvalidationClass::Boundary,
        false,
    ),
];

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
            Self::Reference { kind, stage } => {
                write!(formatter, "dangling {kind} reference '{stage}'")
            }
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
    verification_profiles: Vec<VerificationProfileDefinition>,
    capabilities: Vec<CapabilityDefinition>,
    prerequisites: Vec<PrerequisiteDefinition>,
    review_protocols: Vec<ReviewProtocolDefinition>,
    submission_policies: Vec<SubmissionPolicyDefinition>,
    invalidation_policies: Vec<InvalidationPolicyDefinition>,
    publication_profiles: Vec<PublicationProfileDefinition>,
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
        validate_declaration_ids(
            "verification-profile",
            VERIFICATION_PROFILES.iter().map(|row| row.id.as_str()),
        )?;
        validate_declaration_ids("capability", CAPABILITIES.iter().map(|row| row.id.as_str()))?;
        validate_declaration_ids(
            "prerequisite",
            PREREQUISITES.iter().map(|row| row.id.as_str()),
        )?;
        validate_declaration_ids(
            "review-protocol",
            REVIEW_PROTOCOLS.iter().map(|row| row.id.as_str()),
        )?;
        validate_declaration_ids(
            "submission-policy",
            SUBMISSION_POLICIES.iter().map(|row| row.id.as_str()),
        )?;
        validate_declaration_ids(
            "invalidation-policy",
            INVALIDATION_POLICIES.iter().map(|row| row.id.as_str()),
        )?;
        validate_closure_protocol_rows()?;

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
            resolve_profile(authored.verification_profile)?;
            for capability in authored.capabilities {
                resolve_capability(*capability)?;
            }
            let review_kind = resolve_review_protocol(authored.review_protocol)?;
            let submission_policy = resolve_submission_policy(authored.submission_policy_id)?;
            let invalidation_class = resolve_invalidation_policy(authored.invalidation_policy)?;
            if review_kind != authored.review_kind
                || submission_policy != authored.submission_policy
                || invalidation_class != authored.invalidation_class
            {
                return Err(WorkflowDefinitionError::Authority(authored_id.to_owned()));
            }
            if let Some(action) = authored.action {
                let dependency_selector = resolve_prerequisite(action.prerequisite)?;
                if dependency_selector != action.dependency_selector {
                    return Err(WorkflowDefinitionError::Action {
                        stage: authored_id.to_owned(),
                        reason: "prerequisite selector conflicts with its declaration",
                    });
                }
            }
            stages.push(StageDefinition {
                stage,
                active_project_stage,
                engine_primitive: authored.engine_primitive,
                action: authored.action,
                verification_profile: authored.verification_profile,
                capabilities: authored.capabilities,
                review_protocol: authored.review_protocol,
                review_kind,
                submission_policy_id: authored.submission_policy_id,
                submission_policy,
                invalidation_policy: authored.invalidation_policy,
                invalidation_class,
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

        let mut publication_kinds = BTreeSet::new();
        for publication in PUBLICATION_PROFILES {
            if !publication_kinds.insert(publication.kind) {
                return Err(WorkflowDefinitionError::Identity {
                    kind: "publication-kind",
                    value: publication_kind_text(publication.kind).to_owned(),
                });
            }
            resolve_profile(publication.profile)?;
        }
        if publication_kinds != BTreeSet::from([PublicationKind::Cycle, PublicationKind::Project]) {
            return Err(WorkflowDefinitionError::Empty("publication profiles"));
        }

        let definition = Self {
            definition_id,
            verification_profiles: VERIFICATION_PROFILES.to_vec(),
            capabilities: CAPABILITIES.to_vec(),
            prerequisites: PREREQUISITES.to_vec(),
            review_protocols: REVIEW_PROTOCOLS.to_vec(),
            submission_policies: SUBMISSION_POLICIES.to_vec(),
            invalidation_policies: INVALIDATION_POLICIES.to_vec(),
            publication_profiles: PUBLICATION_PROFILES.to_vec(),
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
    pub(super) fn lifecycle_stage_named(&self, stage: &str) -> Option<LifecycleStage> {
        self.stage_named(stage)
            .and_then(|row| row.stage.lifecycle_stage())
    }
    #[must_use]
    pub(super) fn transitions(&self) -> &[TransitionDefinition] {
        &self.transitions
    }
    #[must_use]
    pub(super) fn verification_profile_named(
        &self,
        profile: &str,
    ) -> Option<VerificationProfileId> {
        self.verification_profiles
            .iter()
            .find(|row| row.id.as_str() == profile)
            .map(|row| row.id)
    }
    #[must_use]
    pub(super) fn executable_verification_profile_named(
        &self,
        profile: &str,
    ) -> Option<VerificationProfileId> {
        self.verification_profile_named(profile)
            .filter(|profile| *profile != PROFILE_NONE)
    }
    pub(super) fn action_verification_profile(
        &self,
        stage: LifecycleStage,
        target_kind: EntityKind,
    ) -> Result<VerificationProfileId, WorkflowDefinitionError> {
        let stage_definition =
            self.stage(stage)
                .ok_or_else(|| WorkflowDefinitionError::Reference {
                    kind: "stage",
                    stage: stage.to_string(),
                })?;
        if stage_definition.engine_primitive != EnginePrimitive::Publication {
            return Ok(stage_definition.verification_profile);
        }
        let publication_kind = match target_kind {
            EntityKind::Cycle => PublicationKind::Cycle,
            EntityKind::Project => PublicationKind::Project,
            EntityKind::Initiative | EntityKind::Sequence | EntityKind::Task => {
                return Err(WorkflowDefinitionError::Action {
                    stage: stage.to_string(),
                    reason: "publication target kind is unsupported",
                });
            }
        };
        self.publication_profile(publication_kind).ok_or_else(|| {
            WorkflowDefinitionError::Reference {
                kind: "publication-profile",
                stage: publication_kind_text(publication_kind).to_owned(),
            }
        })
    }
    #[must_use]
    pub(super) fn publication_profile(
        &self,
        kind: PublicationKind,
    ) -> Option<VerificationProfileId> {
        self.publication_profiles
            .iter()
            .find(|row| row.kind == kind)
            .map(|row| row.profile)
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
        let profiles = self
            .verification_profiles
            .iter()
            .map(|row| json!([row.id.as_str(), row.required_evidence]))
            .collect::<Vec<_>>();
        let capabilities = self
            .capabilities
            .iter()
            .map(|row| {
                json!([
                    row.id.as_str(),
                    role_text(row.role),
                    target_text(row.target_selector),
                    row.draft_concurrency,
                    row.publication_quiescence,
                    row.frozen_repository_basis,
                    row.git_span_forbidden,
                ])
            })
            .collect::<Vec<_>>();
        let prerequisites = self
            .prerequisites
            .iter()
            .map(|row| json!([row.id.as_str(), dependency_text(row.selector)]))
            .collect::<Vec<_>>();
        let review_protocols = self
            .review_protocols
            .iter()
            .map(|row| json!([row.id.as_str(), review_text(row.kind)]))
            .collect::<Vec<_>>();
        let submission_policies = self
            .submission_policies
            .iter()
            .map(|row| json!([row.id.as_str(), submission_text(row.policy)]))
            .collect::<Vec<_>>();
        let invalidation_policies = self
            .invalidation_policies
            .iter()
            .map(|row| json!([row.id.as_str(), invalidation_text(row.class)]))
            .collect::<Vec<_>>();
        let publication_profiles = self
            .publication_profiles
            .iter()
            .map(|row| json!([publication_kind_text(row.kind), row.profile.as_str()]))
            .collect::<Vec<_>>();
        let stages = self.stages.iter().map(stage_frame).collect::<Vec<_>>();
        let transitions = self
            .transitions
            .iter()
            .map(transition_frame)
            .collect::<Vec<_>>();
        canonical_bytes(
            self.definition_id,
            profiles,
            capabilities,
            prerequisites,
            review_protocols,
            submission_policies,
            invalidation_policies,
            publication_profiles,
            stages,
            transitions,
        )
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

fn validate_declaration_ids(
    kind: &'static str,
    values: impl Iterator<Item = &'static str>,
) -> Result<(), WorkflowDefinitionError> {
    let mut observed = BTreeSet::new();
    for value in values {
        if !valid_identifier(value) || !observed.insert(value) {
            return Err(WorkflowDefinitionError::Identity {
                kind,
                value: value.to_owned(),
            });
        }
    }
    if observed.is_empty() {
        return Err(WorkflowDefinitionError::Empty(kind));
    }
    Ok(())
}

fn resolve_profile(
    profile: VerificationProfileId,
) -> Result<VerificationProfileDefinition, WorkflowDefinitionError> {
    VERIFICATION_PROFILES
        .iter()
        .copied()
        .find(|row| row.id == profile)
        .ok_or_else(|| WorkflowDefinitionError::Reference {
            kind: "verification-profile",
            stage: profile.as_str().to_owned(),
        })
}

fn resolve_capability(
    capability: CapabilityId,
) -> Result<CapabilityDefinition, WorkflowDefinitionError> {
    CAPABILITIES
        .iter()
        .copied()
        .find(|row| row.id == capability)
        .ok_or_else(|| WorkflowDefinitionError::Reference {
            kind: "capability",
            stage: capability.as_str().to_owned(),
        })
}

fn resolve_prerequisite(
    prerequisite: PrerequisiteId,
) -> Result<DependencySelector, WorkflowDefinitionError> {
    PREREQUISITES
        .iter()
        .find(|row| row.id == prerequisite)
        .map(|row| row.selector)
        .ok_or_else(|| WorkflowDefinitionError::Reference {
            kind: "prerequisite",
            stage: prerequisite.as_str().to_owned(),
        })
}

fn resolve_review_protocol(
    protocol: ReviewProtocolId,
) -> Result<ReviewKind, WorkflowDefinitionError> {
    REVIEW_PROTOCOLS
        .iter()
        .find(|row| row.id == protocol)
        .map(|row| row.kind)
        .ok_or_else(|| WorkflowDefinitionError::Reference {
            kind: "review-protocol",
            stage: protocol.as_str().to_owned(),
        })
}

fn resolve_submission_policy(
    policy: SubmissionPolicyId,
) -> Result<SubmissionPolicy, WorkflowDefinitionError> {
    SUBMISSION_POLICIES
        .iter()
        .find(|row| row.id == policy)
        .map(|row| row.policy)
        .ok_or_else(|| WorkflowDefinitionError::Reference {
            kind: "submission-policy",
            stage: policy.as_str().to_owned(),
        })
}

fn resolve_invalidation_policy(
    policy: InvalidationPolicyId,
) -> Result<InvalidationClass, WorkflowDefinitionError> {
    INVALIDATION_POLICIES
        .iter()
        .find(|row| row.id == policy)
        .map(|row| row.class)
        .ok_or_else(|| WorkflowDefinitionError::Reference {
            kind: "invalidation-policy",
            stage: policy.as_str().to_owned(),
        })
}

fn validate_closure_protocol_rows() -> Result<(), WorkflowDefinitionError> {
    for authored in CLOSURE_PROTOCOL_STAGES {
        let stage = DefinitionStageId::from_authored(authored.stage).ok_or_else(|| {
            WorkflowDefinitionError::Identity {
                kind: "closure-stage",
                value: authored.stage.as_str().to_owned(),
            }
        })?;
        let active_project_stage =
            normalize_stage_reference(authored.active_project_stage, "closure-active-project")?;
        resolve_profile(authored.verification_profile)?;
        for capability in authored.capabilities {
            resolve_capability(*capability)?;
        }
        let review_kind = resolve_review_protocol(authored.review_protocol)?;
        let submission_policy = resolve_submission_policy(authored.submission_policy_id)?;
        let invalidation_class = resolve_invalidation_policy(authored.invalidation_policy)?;
        if review_kind != authored.review_kind
            || submission_policy != authored.submission_policy
            || invalidation_class != authored.invalidation_class
        {
            return Err(WorkflowDefinitionError::Authority(
                authored.stage.as_str().to_owned(),
            ));
        }
        let action = authored
            .action
            .ok_or_else(|| WorkflowDefinitionError::Authority(stage.as_str().to_owned()))?;
        if resolve_prerequisite(action.prerequisite)? != action.dependency_selector {
            return Err(WorkflowDefinitionError::Action {
                stage: authored.stage.as_str().to_owned(),
                reason: "prerequisite selector conflicts with its declaration",
            });
        }
        let definition = StageDefinition {
            stage,
            active_project_stage,
            engine_primitive: authored.engine_primitive,
            action: authored.action,
            verification_profile: authored.verification_profile,
            capabilities: authored.capabilities,
            review_protocol: authored.review_protocol,
            review_kind,
            submission_policy_id: authored.submission_policy_id,
            submission_policy,
            invalidation_policy: authored.invalidation_policy,
            invalidation_class,
            terminal: authored.terminal,
        };
        validate_authority(&definition)?;
        validate_action(&definition, action)?;
    }
    Ok(())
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
                && stage.action.is_none()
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
        EnginePrimitive::SprawlReview => {
            !stage.terminal
                && stage.review_kind == ReviewKind::Sprawl
                && stage.submission_policy == SubmissionPolicy::SprawlDecision
                && stage.invalidation_class == InvalidationClass::Sprawl
        }
        EnginePrimitive::Cleanup => {
            !stage.terminal
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::CleanupResult
                && stage.invalidation_class == InvalidationClass::Cleanup
        }
        EnginePrimitive::Finalization => {
            !stage.terminal
                && stage.review_kind == ReviewKind::None
                && stage.submission_policy == SubmissionPolicy::FinalizationGitCompletion
                && stage.invalidation_class == InvalidationClass::Finalization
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
        EnginePrimitive::PlanningAuthoring => false,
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
                        TargetSelector::EveryInitiative,
                        DependencySelector::DescendantCycleCleanup
                    ) | (
                        Activation::AcceptedPlanningSnapshot,
                        TargetSelector::Project,
                        DependencySelector::DescendantInitiatives
                    ) | (
                        Activation::FinalizationAccepted,
                        TargetSelector::Project,
                        DependencySelector::ProjectFinalization
                    )
                )
        }
        EnginePrimitive::SprawlReview => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::InitiativeReviewAccepted,
                TargetSelector::EveryInitiative,
                CoordinationRole::Reviewer,
                ActionKind::Review,
                DependencySelector::SameInitiativeCorrectness
            )
        ),
        EnginePrimitive::Cleanup => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::CyclePublicationVerified,
                TargetSelector::EveryCycle,
                CoordinationRole::Coordinator,
                ActionKind::Verify,
                DependencySelector::SameCyclePublication
            )
        ),
        EnginePrimitive::Finalization => matches!(
            (
                value.activation,
                value.target_selector,
                value.role,
                value.action_kind,
                value.dependency_selector
            ),
            (
                Activation::ProjectClosureSatisfied,
                TargetSelector::Project,
                CoordinationRole::Coordinator,
                ActionKind::Publish,
                DependencySelector::AllInitiativeSprawl
            )
        ),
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
            ) | (
                Activation::CycleReviewAccepted,
                TargetSelector::EveryCycle,
                CoordinationRole::Coordinator,
                ActionKind::Publish,
                DependencySelector::SameCycleCorrectness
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
        stage.verification_profile.as_str(),
        stage
            .capabilities
            .iter()
            .map(|capability| capability.as_str())
            .collect::<Vec<_>>(),
        stage.review_protocol.as_str(),
        stage.submission_policy_id.as_str(),
        stage.invalidation_policy.as_str(),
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
        value.prerequisite.as_str(),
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

#[expect(
    clippy::too_many_arguments,
    reason = "canonical framing keeps every ordered definition section explicit"
)]
fn canonical_bytes(
    definition_id: &str,
    profiles: Vec<Value>,
    capabilities: Vec<Value>,
    prerequisites: Vec<Value>,
    review_protocols: Vec<Value>,
    submission_policies: Vec<Value>,
    invalidation_policies: Vec<Value>,
    publication_profiles: Vec<Value>,
    stages: Vec<Value>,
    transitions: Vec<Value>,
) -> Result<Vec<u8>, WorkflowDefinitionError> {
    serde_json::to_vec(&json!([
        DOMAIN_SEPARATOR,
        definition_id,
        profiles,
        capabilities,
        prerequisites,
        review_protocols,
        submission_policies,
        invalidation_policies,
        publication_profiles,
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
        EnginePrimitive::SprawlReview => "sprawl_review",
        EnginePrimitive::Cleanup => "cleanup",
        EnginePrimitive::Finalization => "finalization",
        EnginePrimitive::PlanningGeneration => "planning_generation",
        EnginePrimitive::Publication => "publication",
        EnginePrimitive::Terminal => "terminal",
    }
}
const fn activation_text(value: Activation) -> &'static str {
    match value {
        Activation::AcceptedPlanningSnapshot => "accepted_planning_snapshot",
        Activation::TaskImplementationCompleted => "task_implementation_completed",
        Activation::NormalStageAcceptance => "normal_stage_acceptance",
        Activation::Replanning => "replanning",
        Activation::DirectReopen => "direct_reopen",
        Activation::CycleReviewAccepted => "cycle_review_accepted",
        Activation::CyclePublicationVerified => "cycle_publication_verified",
        Activation::InitiativeReviewAccepted => "initiative_review_accepted",
        Activation::ProjectClosureSatisfied => "project_closure_satisfied",
        Activation::FinalizationAccepted => "finalization_accepted",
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
        DependencySelector::SameCycleCorrectness => "same_cycle_correctness",
        DependencySelector::SameCyclePublication => "same_cycle_publication",
        DependencySelector::DescendantCycleCleanup => "descendant_cycle_cleanup",
        DependencySelector::SameInitiativeCorrectness => "same_initiative_correctness",
        DependencySelector::AllInitiativeSprawl => "all_initiative_sprawl",
        DependencySelector::ProjectFinalization => "project_finalization",
    }
}
const fn review_text(value: ReviewKind) -> &'static str {
    match value {
        ReviewKind::None => "none",
        ReviewKind::Planning => "planning",
        ReviewKind::Boundary => "boundary",
        ReviewKind::Sprawl => "sprawl",
    }
}
const fn submission_text(value: SubmissionPolicy) -> &'static str {
    match value {
        SubmissionPolicy::NormalRelease => "normal_release",
        SubmissionPolicy::PlanningReviewReturn => "planning_review_return",
        SubmissionPolicy::WorkerGitCompletion => "worker_git_completion",
        SubmissionPolicy::GeneratedPlanningCompletion => "generated_planning_completion",
        SubmissionPolicy::PublicationCompletion => "publication_completion",
        SubmissionPolicy::CleanupResult => "cleanup_result",
        SubmissionPolicy::SprawlDecision => "sprawl_decision",
        SubmissionPolicy::FinalizationGitCompletion => "finalization_git_completion",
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
        InvalidationClass::Cleanup => "cleanup",
        InvalidationClass::Sprawl => "sprawl",
        InvalidationClass::Finalization => "finalization",
    }
}
const fn publication_kind_text(value: PublicationKind) -> &'static str {
    match value {
        PublicationKind::Cycle => "cycle",
        PublicationKind::Project => "project",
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
        TransitionTrigger::AuthoringCompleted => "planning_candidate_published",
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
            stage(
                LifecycleStage(fixture_stage.as_str()),
                LifecycleStage(fixture_stage.as_str()),
                EnginePrimitive::BoundaryReview,
                action(
                    Activation::AcceptedPlanningSnapshot,
                    TargetSelector::EveryCycle,
                    CoordinationRole::Reviewer,
                    ActionKind::Review,
                    6,
                    DependencySelector::DescendantTasks,
                ),
                PROFILE_CYCLE_UNIT,
                PLANNING_UPDATE,
                ReviewKind::Boundary,
                SubmissionPolicy::NormalRelease,
                InvalidationClass::Boundary,
                false,
            ),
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

    #[test]
    fn planning_session_definition_has_no_author_action() {
        let workflow = active_workflow().expect("active workflow");
        let planning = workflow
            .stage_named("planning_draft")
            .expect("planning draft stage");
        assert!(planning.action.is_none());
    }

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
                    TransitionTrigger::AuthoringCompleted,
                    TransitionPredicate::CandidatePublished,
                    LifecycleStage::Complete,
                ),
            ],
        }
    }

    fn action_authored_fixture() -> AuthoredFixture {
        AuthoredFixture {
            definition_id: "action_fixture_v1",
            stages: vec![PRODUCTION_STAGES[3], PRODUCTION_STAGES[10]],
            transitions: vec![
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
                normal(
                    LifecycleStage::Implementation,
                    TransitionTrigger::StageAccepted,
                    TransitionPredicate::ProjectBoundaryAccepted,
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
        terminal_action.stages[1].action = PRODUCTION_STAGES[3].action;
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
        symbolic.stages[0].action = PRODUCTION_STAGES[3].action;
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
                    TransitionTrigger::AuthoringCompleted,
                    TransitionPredicate::CandidatePublished,
                    LifecycleStage::PlanningReview,
                ),
                normal(
                    LifecycleStage::PlanningReview,
                    TransitionTrigger::PlanningReviewAccepted,
                    TransitionPredicate::CandidateAccepted,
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

        let mut invalid_action = action_authored_fixture();
        invalid_action.stages[0]
            .action
            .as_mut()
            .expect("action")
            .role = CoordinationRole::Coordinator;
        assert_rejected(invalid_action, |error| {
            matches!(error, WorkflowDefinitionError::Action { .. })
        });

        let mut invalid_active_stage = action_authored_fixture();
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
                stage(
                    LifecycleStage(fixture_id.as_str()),
                    LifecycleStage(fixture_id.as_str()),
                    EnginePrimitive::BoundaryReview,
                    action(
                        Activation::AcceptedPlanningSnapshot,
                        TargetSelector::EveryCycle,
                        CoordinationRole::Reviewer,
                        ActionKind::Review,
                        6,
                        DependencySelector::DescendantTasks,
                    ),
                    PROFILE_CYCLE_UNIT,
                    PLANNING_UPDATE,
                    ReviewKind::Boundary,
                    SubmissionPolicy::NormalRelease,
                    InvalidationClass::Boundary,
                    false,
                ),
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
            assert_eq!(
                fixture_stage.lifecycle_stage().map(LifecycleStage::as_str),
                Some(fixture_id.as_str())
            );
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
    fn definition_fixture_stage_reuses_primitives_without_consumer_catalog_edits() {
        let workflow = declarative_consumer_fixture(true);
        let fixture = workflow
            .stage_named("fixture_boundary_review")
            .expect("definition fixture stage");

        assert_eq!(
            workflow
                .lifecycle_stage_named(fixture.stage().as_str())
                .map(LifecycleStage::as_str),
            Some("fixture_boundary_review")
        );
        assert_eq!(
            serde_json::to_value(workflow_lifecycle_stage_schema(&workflow))
                .expect("fixture stage schema")["enum"],
            json!(["implementation", "fixture_boundary_review", "complete"])
        );
    }

    #[test]
    fn workflow_rejects_unknown_profile_capability_and_prerequisite_references() {
        const UNKNOWN_CAPABILITY: &[CapabilityId] = &[CapabilityId::new("missing_capability")];

        let mut unknown_profile = two_stage_authored_fixture();
        unknown_profile.stages[0].verification_profile =
            VerificationProfileId::new("missing_profile");
        assert_rejected(unknown_profile, |error| {
            matches!(
                error,
                WorkflowDefinitionError::Reference {
                    kind: "verification-profile",
                    ..
                }
            )
        });

        let mut unknown_capability = two_stage_authored_fixture();
        unknown_capability.stages[0].capabilities = UNKNOWN_CAPABILITY;
        assert_rejected(unknown_capability, |error| {
            matches!(
                error,
                WorkflowDefinitionError::Reference {
                    kind: "capability",
                    ..
                }
            )
        });

        let mut unknown_prerequisite = action_authored_fixture();
        unknown_prerequisite.stages[0]
            .action
            .as_mut()
            .expect("fixture action")
            .prerequisite = PrerequisiteId::new("missing_prerequisite");
        assert_rejected(unknown_prerequisite, |error| {
            matches!(
                error,
                WorkflowDefinitionError::Reference {
                    kind: "prerequisite",
                    ..
                }
            )
        });
    }

    #[test]
    fn workflow_definition_matches_canonical_digest_vector() {
        let workflow = active_workflow().expect("production workflow");
        let bytes = workflow.canonical_bytes().expect("canonical bytes");
        let value: Value = serde_json::from_slice(&bytes).expect("canonical workflow JSON");

        assert_eq!(value[0], DOMAIN_SEPARATOR);
        assert_eq!(value[1], PRODUCTION_DEFINITION_ID);
        assert_eq!(value[2][0][0], "task_focused");
        assert_eq!(value[3][0][0], "planning_update");
        assert_eq!(
            value[8],
            json!([["cycle", "cycle_unit"], ["project", "project_finalization"]])
        );
        assert_eq!(value[9].as_array().map(Vec::len), Some(11));
        assert_eq!(value[10].as_array().map(Vec::len), Some(29));
        assert_eq!(
            sha256::digest_hex(&bytes),
            workflow.contract_digest().expect("digest")
        );
    }

    #[test]
    fn definition_digest_covers_profiles_capabilities_stages_and_transitions() {
        let workflow = active_workflow().expect("production workflow");
        let original = workflow.contract_digest().expect("original digest");

        let mut changed_profile = workflow.clone();
        changed_profile.verification_profiles[0].required_evidence = "changed evidence";
        assert_ne!(
            changed_profile.contract_digest().expect("profile digest"),
            original
        );

        let mut changed_capability = workflow.clone();
        changed_capability.capabilities[0].git_span_forbidden = false;
        assert_ne!(
            changed_capability
                .contract_digest()
                .expect("capability digest"),
            original
        );

        let mut changed_stage = workflow.clone();
        changed_stage.stages[3].active_project_stage = changed_stage.stages[2].stage;
        assert_ne!(
            changed_stage.contract_digest().expect("stage digest"),
            original
        );

        let mut changed_transition = workflow.clone();
        changed_transition.transitions[0].recovery = true;
        assert_ne!(
            changed_transition
                .contract_digest()
                .expect("transition digest"),
            original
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
                "planning_draft",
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

    #[test]
    fn closure_protocol_rows_order_cleanup_sprawl_and_finalization_without_new_action_grammar() {
        assert_eq!(
            CLOSURE_PROTOCOL_STAGES
                .iter()
                .map(|row| {
                    let action = row.action.expect("closure action");
                    (
                        row.stage.as_str(),
                        row.engine_primitive,
                        action.action_kind,
                        action.dependency_selector,
                        action.precedence,
                    )
                })
                .collect::<Vec<_>>(),
            vec![
                (
                    "cycle_publication",
                    EnginePrimitive::Publication,
                    ActionKind::Publish,
                    DependencySelector::SameCycleCorrectness,
                    50,
                ),
                (
                    "cycle_cleanup",
                    EnginePrimitive::Cleanup,
                    ActionKind::Verify,
                    DependencySelector::SameCyclePublication,
                    60,
                ),
                (
                    "initiative_review",
                    EnginePrimitive::BoundaryReview,
                    ActionKind::Review,
                    DependencySelector::DescendantCycleCleanup,
                    70,
                ),
                (
                    "sprawl_review",
                    EnginePrimitive::SprawlReview,
                    ActionKind::Review,
                    DependencySelector::SameInitiativeCorrectness,
                    80,
                ),
                (
                    "project_finalization",
                    EnginePrimitive::Finalization,
                    ActionKind::Publish,
                    DependencySelector::AllInitiativeSprawl,
                    90,
                ),
                (
                    "project_review",
                    EnginePrimitive::BoundaryReview,
                    ActionKind::Review,
                    DependencySelector::ProjectFinalization,
                    100,
                ),
            ]
        );
    }
}
