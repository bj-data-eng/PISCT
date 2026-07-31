#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Coordinator,
    Worker,
    Reviewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActionKind {
    Author,
    PlanningReview,
    Implement,
    TaskReview,
    Correct,
    HolisticReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Path {
    Project,
    TaskOne,
    TaskTwo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OracleStage {
    NotStarted,
    AuthoredPlanning,
    PlanningReview,
    Implementation,
    TaskReview,
    HolisticReview,
    PublicationEligible,
    Published,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkState {
    Eligible,
    Reserved,
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReservationState {
    None,
    Available,
    Reserved,
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskReadiness {
    Blocked,
    Ready,
    Accepted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorEffect {
    Unchanged,
    AdvancedOnce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StableErrorCode {
    CoordinationRejected,
    StaleGeneration,
    AuthorizationDenied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublicResult {
    LifecycleStarted,
    ImportedReviewSeeded,
    AssignmentReserved,
    AssignmentReturned,
    SubmissionAccepted,
    ReviewAccepted,
    CorrectionRequested,
    AssignmentsInvalidated,
    Published,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FixtureMutation {
    Stage,
    Action,
    DependencyReadiness,
    Invalidation,
    StableError,
    CursorEffect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EligibleAction {
    role: Role,
    kind: ActionKind,
    path: Path,
    generation: u64,
    state: WorkState,
}

impl EligibleAction {
    pub(crate) fn role(&self) -> Role {
        self.role
    }

    pub(crate) fn kind(&self) -> ActionKind {
        self.kind
    }

    pub(crate) fn path(&self) -> Path {
        self.path
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn state(&self) -> WorkState {
        self.state
    }

    pub(crate) fn stale(mut self) -> Self {
        self.generation = self.generation.saturating_sub(1);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TaskObservation {
    implementation_accepted: bool,
    review_accepted: bool,
}

impl TaskObservation {
    pub(crate) fn implementation_accepted(self) -> bool {
        self.implementation_accepted
    }

    pub(crate) fn review_accepted(self) -> bool {
        self.review_accepted
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PublicObservation {
    stage: OracleStage,
    generation: u64,
    eligible_action: Option<EligibleAction>,
    task_one: TaskObservation,
    task_two: TaskObservation,
    task_two_readiness: TaskReadiness,
    reservation: ReservationState,
    invalidation: Invalidation,
    cursor_effect: CursorEffect,
    last_error: Option<StableErrorCode>,
}

impl PublicObservation {
    pub(crate) fn stage(&self) -> OracleStage {
        self.stage
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn eligible_action(&self) -> Option<&EligibleAction> {
        self.eligible_action.as_ref()
    }

    pub(crate) fn task_one(&self) -> TaskObservation {
        self.task_one
    }

    pub(crate) fn task_two(&self) -> TaskObservation {
        self.task_two
    }

    pub(crate) fn task_two_readiness(&self) -> TaskReadiness {
        self.task_two_readiness
    }

    pub(crate) fn reservation(&self) -> ReservationState {
        self.reservation
    }

    pub(crate) fn invalidated_paths(&self) -> &[Path] {
        self.invalidation.paths()
    }

    pub(crate) fn cursor_effect(&self) -> CursorEffect {
        self.cursor_effect
    }

    pub(crate) fn last_error(&self) -> Option<StableErrorCode> {
        self.last_error
    }

    pub(crate) fn is_terminal(&self) -> bool {
        self.stage == OracleStage::Published
    }

    pub(crate) fn mutated(mut self, mutation: FixtureMutation) -> Self {
        match mutation {
            FixtureMutation::Stage => self.stage = OracleStage::NotStarted,
            FixtureMutation::Action => {
                self.eligible_action = Some(EligibleAction {
                    role: Role::Coordinator,
                    kind: ActionKind::Author,
                    path: Path::Project,
                    generation: self.generation,
                    state: WorkState::Eligible,
                });
            }
            FixtureMutation::DependencyReadiness => {
                self.task_two_readiness = match self.task_two_readiness {
                    TaskReadiness::Blocked => TaskReadiness::Ready,
                    TaskReadiness::Ready | TaskReadiness::Accepted => TaskReadiness::Blocked,
                };
            }
            FixtureMutation::Invalidation => {
                self.invalidation = match self.invalidation {
                    Invalidation::None => Invalidation::TaskTwo,
                    Invalidation::TaskTwo | Invalidation::TaskOneAndDependent => Invalidation::None,
                };
            }
            FixtureMutation::StableError => {
                self.last_error = match self.last_error {
                    None => Some(StableErrorCode::CoordinationRejected),
                    Some(_) => None,
                };
            }
            FixtureMutation::CursorEffect => self.cursor_effect = CursorEffect::AdvancedOnce,
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StableRejection {
    code: StableErrorCode,
    retryable: bool,
}

impl StableRejection {
    pub(crate) fn code(self) -> StableErrorCode {
        self.code
    }

    pub(crate) fn retryable(self) -> bool {
        self.retryable
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LifecycleAction {
    StartFresh,
    StartImportedCandidate,
    Reserve(EligibleAction),
    Complete(EligibleAction),
    AcceptReview(EligibleAction),
    RequestCorrection(EligibleAction),
    ReturnAssignment(EligibleAction),
    InvalidateFrom(Path),
    Publish,
}

impl LifecycleAction {
    pub(crate) fn start_fresh() -> Self {
        Self::StartFresh
    }

    pub(crate) fn start_imported_candidate() -> Self {
        Self::StartImportedCandidate
    }

    pub(crate) fn reserve(action: EligibleAction) -> Self {
        Self::Reserve(action)
    }

    pub(crate) fn complete(action: EligibleAction) -> Self {
        Self::Complete(action)
    }

    pub(crate) fn accept_review(action: EligibleAction) -> Self {
        Self::AcceptReview(action)
    }

    pub(crate) fn request_correction(action: EligibleAction) -> Self {
        Self::RequestCorrection(action)
    }

    pub(crate) fn return_assignment(action: EligibleAction) -> Self {
        Self::ReturnAssignment(action)
    }

    pub(crate) fn invalidate_from(path: Path) -> Self {
        Self::InvalidateFrom(path)
    }

    pub(crate) fn publish() -> Self {
        Self::Publish
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LifecycleOracle {
    state: LifecycleState,
    generation: u64,
    reservation: ReservationState,
    task_one: TaskProgress,
    task_two: TaskProgress,
    invalidation: Invalidation,
}

impl LifecycleOracle {
    pub(crate) fn initial() -> Self {
        Self {
            state: LifecycleState::NotStarted,
            generation: 0,
            reservation: ReservationState::None,
            task_one: TaskProgress::Pending,
            task_two: TaskProgress::Pending,
            invalidation: Invalidation::None,
        }
    }

    pub(crate) fn observation(&self) -> PublicObservation {
        self.observation_with_error(None)
    }

    pub(crate) fn transition(self, action: LifecycleAction) -> Transition {
        if self.state == LifecycleState::Published {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        match action {
            LifecycleAction::StartFresh if self.state == LifecycleState::NotStarted => self
                .advance_to(
                    LifecycleState::Work(Work::Author),
                    PublicResult::LifecycleStarted,
                ),
            LifecycleAction::StartImportedCandidate if self.state == LifecycleState::NotStarted => {
                self.advance_to(
                    LifecycleState::Work(Work::PlanningReview),
                    PublicResult::ImportedReviewSeeded,
                )
            }
            LifecycleAction::Reserve(action) => self.reserve_current(action),
            LifecycleAction::Complete(action) => self.complete_current(action),
            LifecycleAction::AcceptReview(action) => self.accept_current_review(action),
            LifecycleAction::RequestCorrection(action) => self.request_current_correction(action),
            LifecycleAction::ReturnAssignment(action) => self.return_current(action),
            LifecycleAction::InvalidateFrom(path) => self.invalidate_from(path),
            LifecycleAction::Publish if self.state == LifecycleState::PublicationEligible => {
                self.advance_to(LifecycleState::Published, PublicResult::Published)
            }
            LifecycleAction::StartFresh
            | LifecycleAction::StartImportedCandidate
            | LifecycleAction::Publish => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    pub(crate) fn admitted_actions(&self) -> Vec<LifecycleAction> {
        match self.state {
            LifecycleState::NotStarted => vec![
                LifecycleAction::start_fresh(),
                LifecycleAction::start_imported_candidate(),
            ],
            LifecycleState::Work(_) => {
                let action = self
                    .current_action()
                    .expect("work state has one fixture action");
                let mut actions = match self.reservation {
                    ReservationState::Available | ReservationState::Returned => {
                        vec![LifecycleAction::reserve(action)]
                    }
                    ReservationState::Reserved => {
                        let mut actions = vec![LifecycleAction::return_assignment(action.clone())];
                        if matches!(
                            action.kind,
                            ActionKind::PlanningReview
                                | ActionKind::TaskReview
                                | ActionKind::HolisticReview
                        ) {
                            actions.push(LifecycleAction::accept_review(action.clone()));
                            actions.push(LifecycleAction::request_correction(action));
                        } else {
                            actions.push(LifecycleAction::complete(action));
                        }
                        actions
                    }
                    ReservationState::None => Vec::new(),
                };
                if self.planning_is_accepted() {
                    actions.push(LifecycleAction::invalidate_from(Path::TaskOne));
                    if self.task_one == TaskProgress::ReviewAccepted {
                        actions.push(LifecycleAction::invalidate_from(Path::TaskTwo));
                    }
                }
                actions
            }
            LifecycleState::PublicationEligible => vec![
                LifecycleAction::publish(),
                LifecycleAction::invalidate_from(Path::TaskOne),
                LifecycleAction::invalidate_from(Path::TaskTwo),
            ],
            LifecycleState::Published => Vec::new(),
        }
    }

    pub(crate) fn illegal_adjacent_actions(&self) -> Vec<LifecycleAction> {
        match self.state {
            LifecycleState::NotStarted => vec![LifecycleAction::publish()],
            LifecycleState::Work(_) => {
                let action = self
                    .current_action()
                    .expect("work state has one fixture action");
                let mut actions = vec![LifecycleAction::publish()];
                match self.reservation {
                    ReservationState::Reserved => actions.push(LifecycleAction::start_fresh()),
                    ReservationState::Available | ReservationState::Returned => {
                        actions.push(LifecycleAction::complete(action))
                    }
                    ReservationState::None => {}
                }
                actions
            }
            LifecycleState::PublicationEligible => vec![LifecycleAction::start_fresh()],
            LifecycleState::Published => vec![LifecycleAction::publish()],
        }
    }

    pub(crate) fn fixtures_for_each_stage() -> Vec<Self> {
        let mut fixtures = vec![Self::initial()];
        for (state, task_one, task_two) in [
            (
                LifecycleState::Work(Work::Author),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::PlanningReview),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskOneImplementation),
                TaskProgress::Pending,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskOneCorrection),
                TaskProgress::ImplementationAccepted,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskOneReview),
                TaskProgress::ImplementationAccepted,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskTwoImplementation),
                TaskProgress::ReviewAccepted,
                TaskProgress::Pending,
            ),
            (
                LifecycleState::Work(Work::TaskTwoCorrection),
                TaskProgress::ReviewAccepted,
                TaskProgress::ImplementationAccepted,
            ),
            (
                LifecycleState::Work(Work::TaskTwoReview),
                TaskProgress::ReviewAccepted,
                TaskProgress::ImplementationAccepted,
            ),
            (
                LifecycleState::Work(Work::HolisticReview),
                TaskProgress::ReviewAccepted,
                TaskProgress::ReviewAccepted,
            ),
        ] {
            for reservation in [
                ReservationState::Available,
                ReservationState::Reserved,
                ReservationState::Returned,
            ] {
                fixtures.push(Self::fixture(state, reservation, task_one, task_two));
            }
        }
        fixtures.push(Self::fixture(
            LifecycleState::PublicationEligible,
            ReservationState::None,
            TaskProgress::ReviewAccepted,
            TaskProgress::ReviewAccepted,
        ));
        fixtures.push(Self::fixture(
            LifecycleState::Published,
            ReservationState::None,
            TaskProgress::ReviewAccepted,
            TaskProgress::ReviewAccepted,
        ));
        fixtures
    }

    fn fixture(
        state: LifecycleState,
        reservation: ReservationState,
        task_one: TaskProgress,
        task_two: TaskProgress,
    ) -> Self {
        Self {
            state,
            generation: 7,
            reservation,
            task_one,
            task_two,
            invalidation: Invalidation::None,
        }
    }

    fn reserve_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_current(&action) {
            return self.reject(error);
        }
        if self.reservation == ReservationState::Reserved {
            return self.accept(PublicResult::AssignmentReserved);
        }
        if matches!(
            self.reservation,
            ReservationState::Available | ReservationState::Returned
        ) {
            self.reservation = ReservationState::Reserved;
            return self.accept(PublicResult::AssignmentReserved);
        }
        self.reject(StableErrorCode::CoordinationRejected)
    }

    fn complete_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        match self.state {
            LifecycleState::Work(Work::Author) => self.advance_to(
                LifecycleState::Work(Work::PlanningReview),
                PublicResult::SubmissionAccepted,
            ),
            LifecycleState::Work(Work::TaskOneImplementation | Work::TaskOneCorrection) => {
                self.task_one = TaskProgress::ImplementationAccepted;
                self.invalidation = match self.invalidation {
                    Invalidation::TaskOneAndDependent => Invalidation::TaskTwo,
                    other => other,
                };
                self.advance_to(
                    LifecycleState::Work(Work::TaskOneReview),
                    PublicResult::SubmissionAccepted,
                )
            }
            LifecycleState::Work(Work::TaskTwoImplementation | Work::TaskTwoCorrection) => {
                self.task_two = TaskProgress::ImplementationAccepted;
                self.invalidation = Invalidation::None;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoReview),
                    PublicResult::SubmissionAccepted,
                )
            }
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn accept_current_review(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        match self.state {
            LifecycleState::Work(Work::PlanningReview) => self.advance_to(
                LifecycleState::Work(Work::TaskOneImplementation),
                PublicResult::ReviewAccepted,
            ),
            LifecycleState::Work(Work::TaskOneReview) => {
                self.task_one = TaskProgress::ReviewAccepted;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoImplementation),
                    PublicResult::ReviewAccepted,
                )
            }
            LifecycleState::Work(Work::TaskTwoReview) => {
                self.task_two = TaskProgress::ReviewAccepted;
                self.advance_to(
                    LifecycleState::Work(Work::HolisticReview),
                    PublicResult::ReviewAccepted,
                )
            }
            LifecycleState::Work(Work::HolisticReview) => self.advance_to(
                LifecycleState::PublicationEligible,
                PublicResult::ReviewAccepted,
            ),
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn request_current_correction(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        match self.state {
            LifecycleState::Work(Work::PlanningReview) => self.advance_to(
                LifecycleState::Work(Work::Author),
                PublicResult::CorrectionRequested,
            ),
            LifecycleState::Work(Work::TaskOneReview) => {
                self.task_one = TaskProgress::Pending;
                self.advance_to(
                    LifecycleState::Work(Work::TaskOneCorrection),
                    PublicResult::CorrectionRequested,
                )
            }
            LifecycleState::Work(Work::TaskTwoReview | Work::HolisticReview) => {
                self.task_two = TaskProgress::Pending;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoCorrection),
                    PublicResult::CorrectionRequested,
                )
            }
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn return_current(mut self, action: EligibleAction) -> Transition {
        if let Err(error) = self.validate_reserved(&action) {
            return self.reject(error);
        }
        self.reservation = ReservationState::Returned;
        self.accept(PublicResult::AssignmentReturned)
    }

    fn invalidate_from(mut self, path: Path) -> Transition {
        if !self.planning_is_accepted() {
            return self.reject(StableErrorCode::CoordinationRejected);
        }
        match path {
            Path::TaskOne => {
                self.task_one = TaskProgress::Pending;
                self.task_two = TaskProgress::Pending;
                self.invalidation = Invalidation::TaskOneAndDependent;
                self.advance_to(
                    LifecycleState::Work(Work::TaskOneCorrection),
                    PublicResult::AssignmentsInvalidated,
                )
            }
            Path::TaskTwo if self.task_one == TaskProgress::ReviewAccepted => {
                self.task_two = TaskProgress::Pending;
                self.invalidation = Invalidation::TaskTwo;
                self.advance_to(
                    LifecycleState::Work(Work::TaskTwoCorrection),
                    PublicResult::AssignmentsInvalidated,
                )
            }
            _ => self.reject(StableErrorCode::CoordinationRejected),
        }
    }

    fn validate_current(&self, supplied: &EligibleAction) -> Result<(), StableErrorCode> {
        let Some(current) = self.current_action() else {
            return Err(StableErrorCode::CoordinationRejected);
        };
        if supplied.generation != self.generation {
            return Err(StableErrorCode::StaleGeneration);
        }
        if supplied.role != current.role
            || supplied.kind != current.kind
            || supplied.path != current.path
        {
            return Err(StableErrorCode::CoordinationRejected);
        }
        Ok(())
    }

    fn validate_reserved(&self, supplied: &EligibleAction) -> Result<(), StableErrorCode> {
        self.validate_current(supplied)?;
        if self.reservation != ReservationState::Reserved {
            return Err(StableErrorCode::AuthorizationDenied);
        }
        Ok(())
    }

    fn advance_to(mut self, state: LifecycleState, result: PublicResult) -> Transition {
        self.state = state;
        self.generation += 1;
        self.reservation = if matches!(state, LifecycleState::Work(_)) {
            ReservationState::Available
        } else {
            ReservationState::None
        };
        self.accept(result)
    }

    fn accept(self, result: PublicResult) -> Transition {
        Transition::Accepted(AcceptedTransition { next: self, result })
    }

    fn reject(self, code: StableErrorCode) -> Transition {
        Transition::Rejected(RejectedTransition {
            next: self,
            error: StableRejection {
                code,
                retryable: code == StableErrorCode::StaleGeneration,
            },
        })
    }

    fn observation_with_error(&self, last_error: Option<StableErrorCode>) -> PublicObservation {
        PublicObservation {
            stage: self.stage(),
            generation: self.generation,
            eligible_action: self.current_action(),
            task_one: self.task_one.observation(),
            task_two: self.task_two.observation(),
            task_two_readiness: self.task_two_readiness(),
            reservation: self.reservation,
            invalidation: self.invalidation,
            cursor_effect: CursorEffect::Unchanged,
            last_error,
        }
    }

    fn stage(&self) -> OracleStage {
        match self.state {
            LifecycleState::NotStarted => OracleStage::NotStarted,
            LifecycleState::Work(Work::Author) => OracleStage::AuthoredPlanning,
            LifecycleState::Work(Work::PlanningReview) => OracleStage::PlanningReview,
            LifecycleState::Work(
                Work::TaskOneImplementation
                | Work::TaskOneCorrection
                | Work::TaskTwoImplementation
                | Work::TaskTwoCorrection,
            ) => OracleStage::Implementation,
            LifecycleState::Work(Work::TaskOneReview | Work::TaskTwoReview) => {
                OracleStage::TaskReview
            }
            LifecycleState::Work(Work::HolisticReview) => OracleStage::HolisticReview,
            LifecycleState::PublicationEligible => OracleStage::PublicationEligible,
            LifecycleState::Published => OracleStage::Published,
        }
    }

    fn current_action(&self) -> Option<EligibleAction> {
        let LifecycleState::Work(work) = self.state else {
            return None;
        };
        let (role, kind, path) = match work {
            Work::Author => (Role::Coordinator, ActionKind::Author, Path::Project),
            Work::PlanningReview => (Role::Reviewer, ActionKind::PlanningReview, Path::Project),
            Work::TaskOneImplementation => (Role::Worker, ActionKind::Implement, Path::TaskOne),
            Work::TaskOneCorrection => (Role::Worker, ActionKind::Correct, Path::TaskOne),
            Work::TaskOneReview => (Role::Reviewer, ActionKind::TaskReview, Path::TaskOne),
            Work::TaskTwoImplementation => (Role::Worker, ActionKind::Implement, Path::TaskTwo),
            Work::TaskTwoCorrection => (Role::Worker, ActionKind::Correct, Path::TaskTwo),
            Work::TaskTwoReview => (Role::Reviewer, ActionKind::TaskReview, Path::TaskTwo),
            Work::HolisticReview => (Role::Reviewer, ActionKind::HolisticReview, Path::Project),
        };
        let state = match self.reservation {
            ReservationState::Reserved => WorkState::Reserved,
            ReservationState::Returned => WorkState::Returned,
            ReservationState::Available | ReservationState::None => WorkState::Eligible,
        };
        Some(EligibleAction {
            role,
            kind,
            path,
            generation: self.generation,
            state,
        })
    }

    fn planning_is_accepted(&self) -> bool {
        matches!(
            self.state,
            LifecycleState::Work(
                Work::TaskOneImplementation
                    | Work::TaskOneCorrection
                    | Work::TaskOneReview
                    | Work::TaskTwoImplementation
                    | Work::TaskTwoCorrection
                    | Work::TaskTwoReview
                    | Work::HolisticReview
            ) | LifecycleState::PublicationEligible
        )
    }

    fn task_two_readiness(&self) -> TaskReadiness {
        if self.task_two == TaskProgress::ReviewAccepted {
            TaskReadiness::Accepted
        } else if self.task_one == TaskProgress::ReviewAccepted {
            TaskReadiness::Ready
        } else {
            TaskReadiness::Blocked
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Transition {
    Accepted(AcceptedTransition),
    Rejected(RejectedTransition),
}

impl Transition {
    pub(crate) fn result(&self) -> Option<PublicResult> {
        match self {
            Self::Accepted(accepted) => Some(accepted.result),
            Self::Rejected(_) => None,
        }
    }

    pub(crate) fn expect_accepted(self, message: &str) -> LifecycleOracle {
        match self {
            Self::Accepted(accepted) => accepted.next,
            Self::Rejected(rejected) => panic!("{message}: {:?}", rejected.error),
        }
    }

    pub(crate) fn expect_rejected(self, message: &str) -> RejectedTransition {
        match self {
            Self::Rejected(rejected) => rejected,
            Self::Accepted(accepted) => panic!("{message}: accepted as {:?}", accepted.result),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AcceptedTransition {
    next: LifecycleOracle,
    result: PublicResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RejectedTransition {
    next: LifecycleOracle,
    error: StableRejection,
}

impl RejectedTransition {
    pub(crate) fn next_state(&self) -> &LifecycleOracle {
        &self.next
    }

    pub(crate) fn error(&self) -> StableRejection {
        self.error
    }

    pub(crate) fn observation(&self) -> PublicObservation {
        self.next.observation_with_error(Some(self.error.code))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleState {
    NotStarted,
    Work(Work),
    PublicationEligible,
    Published,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Author,
    PlanningReview,
    TaskOneImplementation,
    TaskOneCorrection,
    TaskOneReview,
    TaskTwoImplementation,
    TaskTwoCorrection,
    TaskTwoReview,
    HolisticReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskProgress {
    Pending,
    ImplementationAccepted,
    ReviewAccepted,
}

impl TaskProgress {
    fn observation(self) -> TaskObservation {
        TaskObservation {
            implementation_accepted: matches!(
                self,
                Self::ImplementationAccepted | Self::ReviewAccepted
            ),
            review_accepted: self == Self::ReviewAccepted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invalidation {
    None,
    TaskTwo,
    TaskOneAndDependent,
}

impl Invalidation {
    fn paths(self) -> &'static [Path] {
        match self {
            Self::None => &[],
            Self::TaskTwo => &[Path::TaskTwo],
            Self::TaskOneAndDependent => &[Path::TaskOne, Path::TaskTwo],
        }
    }
}
