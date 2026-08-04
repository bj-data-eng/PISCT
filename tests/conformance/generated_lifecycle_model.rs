use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Axis {
    LifecycleAction,
    Role,
    Stage,
    PathKind,
    AuthorityMode,
    ResultClass,
}

impl Axis {
    pub(super) const ALL: [Self; 6] = [
        Self::LifecycleAction,
        Self::Role,
        Self::Stage,
        Self::PathKind,
        Self::AuthorityMode,
        Self::ResultClass,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum LifecycleAction {
    FreshStart,
    ImportedCandidateStart,
    Reserve,
    Reseed,
    RecordCompletion,
    Complete,
    AcceptReview,
    RequestCorrection,
    ReturnAssignment,
    Invalidate,
    AttestPublication,
    Publish,
}

impl LifecycleAction {
    pub(super) const ALL: [Self; 12] = [
        Self::FreshStart,
        Self::ImportedCandidateStart,
        Self::Reserve,
        Self::Reseed,
        Self::RecordCompletion,
        Self::Complete,
        Self::AcceptReview,
        Self::RequestCorrection,
        Self::ReturnAssignment,
        Self::Invalidate,
        Self::AttestPublication,
        Self::Publish,
    ];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::FreshStart => "fresh start",
            Self::ImportedCandidateStart => "imported-candidate start",
            Self::Reserve => "reserve",
            Self::Reseed => "reseed",
            Self::RecordCompletion => "record completion",
            Self::Complete => "complete",
            Self::AcceptReview => "accept review",
            Self::RequestCorrection => "request correction",
            Self::ReturnAssignment => "return assignment",
            Self::Invalidate => "invalidate",
            Self::AttestPublication => "attest publication",
            Self::Publish => "publish",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Role {
    Coordinator,
    Worker,
    Reviewer,
}

impl Role {
    pub(super) const ALL: [Self; 3] = [Self::Coordinator, Self::Worker, Self::Reviewer];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Coordinator => "coordinator",
            Self::Worker => "worker",
            Self::Reviewer => "reviewer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Stage {
    NotStarted,
    AuthoredPlanning,
    PlanningReview,
    Implementation,
    TaskReview,
    HolisticReview,
    PublicationEligible,
    Published,
}

impl Stage {
    pub(super) const ALL: [Self; 8] = [
        Self::NotStarted,
        Self::AuthoredPlanning,
        Self::PlanningReview,
        Self::Implementation,
        Self::TaskReview,
        Self::HolisticReview,
        Self::PublicationEligible,
        Self::Published,
    ];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::NotStarted => "not started",
            Self::AuthoredPlanning => "authored planning",
            Self::PlanningReview => "planning review",
            Self::Implementation => "implementation",
            Self::TaskReview => "task review",
            Self::HolisticReview => "holistic review",
            Self::PublicationEligible => "publication eligible",
            Self::Published => "published",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PathKind {
    Project,
    Initiative,
    Sequence,
    Cycle,
    FirstTask,
    SecondTask,
}

impl PathKind {
    pub(super) const ALL: [Self; 6] = [
        Self::Project,
        Self::Initiative,
        Self::Sequence,
        Self::Cycle,
        Self::FirstTask,
        Self::SecondTask,
    ];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Initiative => "initiative",
            Self::Sequence => "sequence",
            Self::Cycle => "cycle",
            Self::FirstTask => "first task",
            Self::SecondTask => "second task",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AuthorityMode {
    Authorized,
    StaleGeneration,
    WrongWorkspace,
    WrongAssignmentKey,
}

impl AuthorityMode {
    pub(super) const ALL: [Self; 4] = [
        Self::Authorized,
        Self::StaleGeneration,
        Self::WrongWorkspace,
        Self::WrongAssignmentKey,
    ];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Authorized => "authorized",
            Self::StaleGeneration => "stale generation",
            Self::WrongWorkspace => "wrong workspace",
            Self::WrongAssignmentKey => "wrong assignment key",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ResultClass {
    Success,
    CoordinationRejected,
    StaleGeneration,
    AuthorizationDenied,
}

impl ResultClass {
    pub(super) const ALL: [Self; 4] = [
        Self::Success,
        Self::CoordinationRejected,
        Self::StaleGeneration,
        Self::AuthorizationDenied,
    ];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::CoordinationRejected => "coordination rejected",
            Self::StaleGeneration => "stale generation",
            Self::AuthorizationDenied => "authorization denied",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AxisValue {
    LifecycleAction(LifecycleAction),
    Role(Role),
    Stage(Stage),
    PathKind(PathKind),
    AuthorityMode(AuthorityMode),
    ResultClass(ResultClass),
}

const LIFECYCLE_ACTION_VALUES: [AxisValue; 12] = [
    AxisValue::LifecycleAction(LifecycleAction::FreshStart),
    AxisValue::LifecycleAction(LifecycleAction::ImportedCandidateStart),
    AxisValue::LifecycleAction(LifecycleAction::Reserve),
    AxisValue::LifecycleAction(LifecycleAction::Reseed),
    AxisValue::LifecycleAction(LifecycleAction::RecordCompletion),
    AxisValue::LifecycleAction(LifecycleAction::Complete),
    AxisValue::LifecycleAction(LifecycleAction::AcceptReview),
    AxisValue::LifecycleAction(LifecycleAction::RequestCorrection),
    AxisValue::LifecycleAction(LifecycleAction::ReturnAssignment),
    AxisValue::LifecycleAction(LifecycleAction::Invalidate),
    AxisValue::LifecycleAction(LifecycleAction::AttestPublication),
    AxisValue::LifecycleAction(LifecycleAction::Publish),
];
const ROLE_VALUES: [AxisValue; 3] = [
    AxisValue::Role(Role::Coordinator),
    AxisValue::Role(Role::Worker),
    AxisValue::Role(Role::Reviewer),
];
const STAGE_VALUES: [AxisValue; 8] = [
    AxisValue::Stage(Stage::NotStarted),
    AxisValue::Stage(Stage::AuthoredPlanning),
    AxisValue::Stage(Stage::PlanningReview),
    AxisValue::Stage(Stage::Implementation),
    AxisValue::Stage(Stage::TaskReview),
    AxisValue::Stage(Stage::HolisticReview),
    AxisValue::Stage(Stage::PublicationEligible),
    AxisValue::Stage(Stage::Published),
];
const PATH_KIND_VALUES: [AxisValue; 6] = [
    AxisValue::PathKind(PathKind::Project),
    AxisValue::PathKind(PathKind::Initiative),
    AxisValue::PathKind(PathKind::Sequence),
    AxisValue::PathKind(PathKind::Cycle),
    AxisValue::PathKind(PathKind::FirstTask),
    AxisValue::PathKind(PathKind::SecondTask),
];
const AUTHORITY_MODE_VALUES: [AxisValue; 4] = [
    AxisValue::AuthorityMode(AuthorityMode::Authorized),
    AxisValue::AuthorityMode(AuthorityMode::StaleGeneration),
    AxisValue::AuthorityMode(AuthorityMode::WrongWorkspace),
    AxisValue::AuthorityMode(AuthorityMode::WrongAssignmentKey),
];
const RESULT_CLASS_VALUES: [AxisValue; 4] = [
    AxisValue::ResultClass(ResultClass::Success),
    AxisValue::ResultClass(ResultClass::CoordinationRejected),
    AxisValue::ResultClass(ResultClass::StaleGeneration),
    AxisValue::ResultClass(ResultClass::AuthorizationDenied),
];

impl AxisValue {
    pub(super) const fn axis(self) -> Axis {
        match self {
            Self::LifecycleAction(_) => Axis::LifecycleAction,
            Self::Role(_) => Axis::Role,
            Self::Stage(_) => Axis::Stage,
            Self::PathKind(_) => Axis::PathKind,
            Self::AuthorityMode(_) => Axis::AuthorityMode,
            Self::ResultClass(_) => Axis::ResultClass,
        }
    }

    pub(super) const fn all_for(axis: Axis) -> &'static [Self] {
        match axis {
            Axis::LifecycleAction => &LIFECYCLE_ACTION_VALUES,
            Axis::Role => &ROLE_VALUES,
            Axis::Stage => &STAGE_VALUES,
            Axis::PathKind => &PATH_KIND_VALUES,
            Axis::AuthorityMode => &AUTHORITY_MODE_VALUES,
            Axis::ResultClass => &RESULT_CLASS_VALUES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FrozenSeed;

impl FrozenSeed {
    const VALUE: &'static str = "5040342d47454e31";

    pub(super) const fn from_compatibility() -> Self {
        Self
    }

    pub(super) const fn as_str(self) -> &'static str {
        Self::VALUE
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrozenSeedError;

impl FromStr for FrozenSeed {
    type Err = FrozenSeedError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == Self::VALUE {
            Ok(Self)
        } else {
            Err(FrozenSeedError)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GeneratedLifecycleAxes {
    seed: FrozenSeed,
}

impl GeneratedLifecycleAxes {
    pub(super) const fn new(seed: FrozenSeed) -> Self {
        Self { seed }
    }

    pub(super) const fn seed(self) -> FrozenSeed {
        self.seed
    }

    pub(super) fn author(
        self,
        values: [AxisValue; 6],
    ) -> Result<AuthoredLifecycleTuple, AuthoredTupleError> {
        for (position, value) in values.iter().copied().enumerate() {
            let expected = Axis::ALL[position];
            let actual = value.axis();
            if actual != expected {
                return Err(AuthoredTupleError {
                    position,
                    expected,
                    actual,
                });
            }
        }
        Ok(AuthoredLifecycleTuple {
            seed: self.seed,
            values,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AuthoredTupleError {
    position: usize,
    expected: Axis,
    actual: Axis,
}

impl AuthoredTupleError {
    pub(super) const fn position(self) -> usize {
        self.position
    }

    pub(super) const fn expected(self) -> Axis {
        self.expected
    }

    pub(super) const fn actual(self) -> Axis {
        self.actual
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct AuthoredLifecycleTuple {
    seed: FrozenSeed,
    values: [AxisValue; 6],
}

impl AuthoredLifecycleTuple {
    pub(super) const fn seed(&self) -> FrozenSeed {
        self.seed
    }

    pub(super) const fn values(&self) -> &[AxisValue; 6] {
        &self.values
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CrossAxisPair {
    left: AxisValue,
    right: AxisValue,
}

impl CrossAxisPair {
    pub(super) fn new(first: AxisValue, second: AxisValue) -> Option<Self> {
        let first_axis = first.axis();
        let second_axis = second.axis();
        if first_axis == second_axis {
            None
        } else if first_axis < second_axis {
            Some(Self {
                left: first,
                right: second,
            })
        } else {
            Some(Self {
                left: second,
                right: first,
            })
        }
    }

    pub(super) const fn left(self) -> AxisValue {
        self.left
    }

    pub(super) const fn right(self) -> AxisValue {
        self.right
    }
}

pub(super) fn all_cross_axis_pairs() -> Vec<CrossAxisPair> {
    let mut pairs = Vec::new();
    for (left_index, left_axis) in Axis::ALL.iter().copied().enumerate() {
        for right_axis in Axis::ALL[left_index + 1..].iter().copied() {
            for left in AxisValue::all_for(left_axis) {
                for right in AxisValue::all_for(right_axis) {
                    pairs.push(
                        CrossAxisPair::new(*left, *right)
                            .expect("distinct axes always form a cross-axis pair"),
                    );
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TemplateFamily {
    FreshLifecycle,
    ImportedCandidate,
    ReservationAndReturn,
    CorrectionAndInvalidation,
    PostHolisticPublication,
    CrossWorkspaceAuthority,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PublicSetupAvailability {
    Available,
    DeferredPlanningFinding,
}

impl PublicSetupAvailability {
    pub(super) const fn deferral_reason(self) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::DeferredPlanningFinding => {
                Some("public planning-finding setup is unavailable until C10")
            }
        }
    }
}

impl TemplateFamily {
    pub(super) const ALL: [Self; 6] = [
        Self::FreshLifecycle,
        Self::ImportedCandidate,
        Self::ReservationAndReturn,
        Self::CorrectionAndInvalidation,
        Self::PostHolisticPublication,
        Self::CrossWorkspaceAuthority,
    ];

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::FreshLifecycle => "fresh lifecycle",
            Self::ImportedCandidate => "imported candidate",
            Self::ReservationAndReturn => "reservation and return",
            Self::CorrectionAndInvalidation => "correction and invalidation",
            Self::PostHolisticPublication => "post-holistic publication",
            Self::CrossWorkspaceAuthority => "cross-workspace authority",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Incompatibility {
    UnreachablePreState,
    ActionMismatch,
    RoleMismatch,
    TargetUnavailable,
    AuthorityUnconstructible,
    ResultMismatch,
    MissingReadbackClosure,
}

impl Incompatibility {
    pub(super) const ALL: [Self; 7] = [
        Self::UnreachablePreState,
        Self::ActionMismatch,
        Self::RoleMismatch,
        Self::TargetUnavailable,
        Self::AuthorityUnconstructible,
        Self::ResultMismatch,
        Self::MissingReadbackClosure,
    ];

    pub(super) const fn predicate(self) -> u8 {
        match self {
            Self::UnreachablePreState => 1,
            Self::ActionMismatch => 2,
            Self::RoleMismatch => 3,
            Self::TargetUnavailable => 4,
            Self::AuthorityUnconstructible => 5,
            Self::ResultMismatch => 6,
            Self::MissingReadbackClosure => 7,
        }
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::UnreachablePreState => "unreachable_pre_state",
            Self::ActionMismatch => "action_mismatch",
            Self::RoleMismatch => "role_mismatch",
            Self::TargetUnavailable => "target_unavailable",
            Self::AuthorityUnconstructible => "authority_unconstructible",
            Self::ResultMismatch => "result_mismatch",
            Self::MissingReadbackClosure => "missing_readback_closure",
        }
    }
}

mod private {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    pub(super) struct ObservedTupleSeal;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TemplatePrefix {
    family: TemplateFamily,
    ordinal: usize,
    id: String,
}

impl TemplatePrefix {
    pub(super) fn from_compatibility(
        family: TemplateFamily,
        ordinal: usize,
        id: impl Into<String>,
    ) -> Self {
        Self {
            family,
            ordinal,
            id: id.into(),
        }
    }

    pub(super) const fn family(&self) -> TemplateFamily {
        self.family
    }

    pub(super) const fn ordinal(&self) -> usize {
        self.ordinal
    }

    pub(super) fn id(&self) -> &str {
        &self.id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AuthoredLifecycleCapability {
    authored: AuthoredLifecycleTuple,
    prefix: TemplatePrefix,
    call_id: String,
    public_setup: PublicSetupAvailability,
}

impl AuthoredLifecycleCapability {
    pub(super) fn from_authored_definition(
        authored: AuthoredLifecycleTuple,
        prefix: TemplatePrefix,
        call_id: impl Into<String>,
        public_setup: PublicSetupAvailability,
    ) -> Self {
        Self {
            authored,
            prefix,
            call_id: call_id.into(),
            public_setup,
        }
    }

    pub(super) const fn authored(&self) -> &AuthoredLifecycleTuple {
        &self.authored
    }

    pub(super) const fn prefix(&self) -> &TemplatePrefix {
        &self.prefix
    }

    pub(super) fn call_id(&self) -> &str {
        &self.call_id
    }

    pub(super) const fn public_setup(&self) -> PublicSetupAvailability {
        self.public_setup
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CompatibleLifecycleCase {
    authored: AuthoredLifecycleTuple,
    prefix: TemplatePrefix,
}

impl CompatibleLifecycleCase {
    pub(super) fn from_compatibility(
        authored: AuthoredLifecycleTuple,
        prefix: TemplatePrefix,
    ) -> Self {
        Self { authored, prefix }
    }

    pub(super) const fn authored(&self) -> &AuthoredLifecycleTuple {
        &self.authored
    }

    pub(super) const fn prefix(&self) -> &TemplatePrefix {
        &self.prefix
    }
}

pub(super) type CompatibilityResult = Result<CompatibleLifecycleCase, Incompatibility>;

pub(super) use super::generated_lifecycle_receipt::ExecutedLifecycleReceipt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ObservedLifecycleTuple {
    seal: private::ObservedTupleSeal,
    values: [AxisValue; 6],
}

impl ObservedLifecycleTuple {
    pub(super) const fn from_derived(values: [AxisValue; 6]) -> Self {
        Self {
            seal: private::ObservedTupleSeal,
            values,
        }
    }

    pub(super) const fn values(&self) -> &[AxisValue; 6] {
        &self.values
    }

    pub(super) const fn authority_mode(&self) -> AuthorityMode {
        let AxisValue::AuthorityMode(value) = self.values[4] else {
            unreachable!()
        };
        value
    }
}
