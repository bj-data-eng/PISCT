use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CaseFamily {
    Topology,
    InvalidTopology,
    Replanning,
    Resumption,
}

impl CaseFamily {
    pub(super) const ALL: [Self; 4] = [
        Self::Topology,
        Self::InvalidTopology,
        Self::Replanning,
        Self::Resumption,
    ];

    const fn prefix(self) -> &'static str {
        match self {
            Self::Topology => "TOP",
            Self::InvalidTopology => "NEG",
            Self::Replanning => "RPL",
            Self::Resumption => "RES",
        }
    }

    const fn count(self) -> u8 {
        match self {
            Self::Topology => 10,
            Self::InvalidTopology => 14,
            Self::Replanning => 3,
            Self::Resumption => 1,
        }
    }

    const fn first_ordinal(self) -> u8 {
        match self {
            Self::Resumption => 3,
            Self::Topology | Self::InvalidTopology | Self::Replanning => 1,
        }
    }

    const fn last_ordinal(self) -> u8 {
        self.first_ordinal() + self.count() - 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ExpectedResult {
    Success,
    CoordinationRejected,
    StaleGeneration,
    #[expect(
        dead_code,
        reason = "the closed result domain includes the deferred authorization branch"
    )]
    AuthorizationDenied,
    RetryableBackendFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseId {
    family: CaseFamily,
    ordinal: u8,
}

impl CaseId {
    pub(super) const fn product(family: CaseFamily, ordinal: u8) -> Self {
        assert!(ordinal >= family.first_ordinal() && ordinal <= family.last_ordinal());
        Self { family, ordinal }
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        let (prefix, ordinal) = value.split_once('-')?;
        if ordinal.len() != 2 || !ordinal.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let family = CaseFamily::ALL
            .into_iter()
            .find(|family| family.prefix() == prefix)?;
        let ordinal = ordinal.parse::<u8>().ok()?;
        (family.first_ordinal()..=family.last_ordinal())
            .contains(&ordinal)
            .then_some(Self { family, ordinal })
    }

    pub(super) fn as_str(self) -> String {
        format!("{}-{:02}", self.family.prefix(), self.ordinal)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProductProgramDefinition {
    id: CaseId,
    family: CaseFamily,
    graph_or_transition: String,
    request: String,
    precondition: String,
}

impl ProductProgramDefinition {
    pub(super) fn new(
        id: CaseId,
        family: CaseFamily,
        graph_or_transition: &'static str,
        request: &'static str,
        precondition: &'static str,
    ) -> Self {
        assert_eq!(id.family, family);
        Self {
            id,
            family,
            graph_or_transition: graph_or_transition.to_owned(),
            request: request.to_owned(),
            precondition: precondition.to_owned(),
        }
    }

    pub(super) const fn id(&self) -> CaseId {
        self.id
    }

    pub(super) const fn family(&self) -> CaseFamily {
        self.family
    }

    pub(super) fn graph_or_transition(&self) -> &str {
        &self.graph_or_transition
    }

    pub(super) fn request(&self) -> &str {
        &self.request
    }

    pub(super) fn precondition(&self) -> &str {
        &self.precondition
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProductExpectationDefinition {
    id: CaseId,
    family: CaseFamily,
    expected_result: ExpectedResult,
    required_readback: String,
}

impl ProductExpectationDefinition {
    pub(super) fn new(
        id: CaseId,
        family: CaseFamily,
        expected_result: ExpectedResult,
        required_readback: &'static str,
    ) -> Self {
        assert_eq!(id.family, family);
        Self {
            id,
            family,
            expected_result,
            required_readback: required_readback.to_owned(),
        }
    }

    pub(super) const fn id(&self) -> CaseId {
        self.id
    }

    pub(super) const fn family(&self) -> CaseFamily {
        self.family
    }

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ProjectIdentity(u16);

impl ProjectIdentity {
    pub(super) fn new(number: u16) -> Result<Self, IdentityError> {
        (number != 0)
            .then_some(Self(number))
            .ok_or(IdentityError::ZeroSegment)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CycleIdentity {
    project: ProjectIdentity,
    initiative: u16,
    sequence: u16,
    cycle: u16,
}

impl CycleIdentity {
    pub(super) fn new(
        project: ProjectIdentity,
        initiative: u16,
        sequence: u16,
        cycle: u16,
    ) -> Result<Self, IdentityError> {
        require_positive([initiative, sequence, cycle])?;
        Ok(Self {
            project,
            initiative,
            sequence,
            cycle,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct TaskIdentity {
    cycle: CycleIdentity,
    task: u16,
}

impl TaskIdentity {
    pub(super) fn new(
        project: ProjectIdentity,
        initiative: u16,
        sequence: u16,
        cycle: u16,
        task: u16,
    ) -> Result<Self, IdentityError> {
        require_positive([task])?;
        Ok(Self {
            cycle: CycleIdentity::new(project, initiative, sequence, cycle)?,
            task,
        })
    }

    const fn project(self) -> ProjectIdentity {
        self.cycle.project
    }

    #[cfg(test)]
    pub(super) const fn task_number(self) -> u16 {
        self.task
    }
}

fn require_positive<const N: usize>(segments: [u16; N]) -> Result<(), IdentityError> {
    if segments.contains(&0) {
        Err(IdentityError::ZeroSegment)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IdentityError {
    ZeroSegment,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CoordinationIdentity {
    Task(TaskIdentity),
    Cycle(CycleIdentity),
}

impl CoordinationIdentity {
    const fn project(&self) -> ProjectIdentity {
        match self {
            Self::Task(task) => task.cycle.project,
            Self::Cycle(cycle) => cycle.project,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DependencyEdge {
    target: TaskIdentity,
    prerequisite: TaskIdentity,
}

impl DependencyEdge {
    pub(super) const fn new(target: TaskIdentity, prerequisite: TaskIdentity) -> Self {
        Self {
            target,
            prerequisite,
        }
    }

    #[cfg(test)]
    pub(super) const fn target(self) -> TaskIdentity {
        self.target
    }

    #[cfg(test)]
    pub(super) const fn prerequisite(self) -> TaskIdentity {
        self.prerequisite
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DependencyEditKind {
    Add,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DependencyEdit {
    kind: DependencyEditKind,
    target: CoordinationIdentity,
    prerequisite: CoordinationIdentity,
}

impl DependencyEdit {
    pub(super) const fn add(
        target: CoordinationIdentity,
        prerequisite: CoordinationIdentity,
    ) -> Self {
        Self {
            kind: DependencyEditKind::Add,
            target,
            prerequisite,
        }
    }

    pub(super) const fn remove(
        target: CoordinationIdentity,
        prerequisite: CoordinationIdentity,
    ) -> Self {
        Self {
            kind: DependencyEditKind::Remove,
            target,
            prerequisite,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImplementationState {
    Pending,
    Accepted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImmediateReviewState {
    NotStarted,
    Pending,
    Accepted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TaskProgress {
    implementation: ImplementationState,
    immediate_review: ImmediateReviewState,
}

impl TaskProgress {
    const fn pending() -> Self {
        Self {
            implementation: ImplementationState::Pending,
            immediate_review: ImmediateReviewState::NotStarted,
        }
    }

    #[expect(
        dead_code,
        reason = "T07 owns retirement of the legacy oracle-only helper"
    )]
    pub(super) const fn accepted() -> Self {
        Self {
            implementation: ImplementationState::Accepted,
            immediate_review: ImmediateReviewState::Accepted,
        }
    }

    const fn prerequisite_is_accepted(self) -> bool {
        matches!(self.implementation, ImplementationState::Accepted)
            && matches!(self.immediate_review, ImmediateReviewState::Accepted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskReadiness {
    Eligible,
    Blocked,
    AwaitingImmediateReview,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GraphConstructionError {
    CrossProject(TaskIdentity),
    DuplicateTask(TaskIdentity),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DependencyGraphError {
    CrossProject(CoordinationIdentity),
    NonTask(CoordinationIdentity),
    UnknownTask(TaskIdentity),
    SelfDependency(TaskIdentity),
    Cycle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TaskStateError {
    UnknownTask(TaskIdentity),
    ImplementationAlreadyAccepted(TaskIdentity),
    ImplementationNotAccepted(TaskIdentity),
    ImmediateReviewAlreadyAccepted(TaskIdentity),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ValidatedDependencyBatch {
    before: BTreeSet<DependencyEdge>,
    proposed: BTreeSet<DependencyEdge>,
}

impl ValidatedDependencyBatch {
    #[expect(
        dead_code,
        reason = "T07 owns retirement of the legacy oracle-only view"
    )]
    pub(super) fn before_edges(&self) -> &BTreeSet<DependencyEdge> {
        &self.before
    }

    #[expect(
        dead_code,
        reason = "T07 owns retirement of the legacy oracle-only view"
    )]
    pub(super) fn proposed_edges(&self) -> &BTreeSet<DependencyEdge> {
        &self.proposed
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OracleDependencyGraph {
    project: ProjectIdentity,
    progress: BTreeMap<TaskIdentity, TaskProgress>,
    edges: BTreeSet<DependencyEdge>,
}

impl OracleDependencyGraph {
    pub(super) fn try_new(
        project: ProjectIdentity,
        tasks: impl IntoIterator<Item = TaskIdentity>,
    ) -> Result<Self, GraphConstructionError> {
        let mut progress = BTreeMap::new();
        for task in tasks {
            if task.project() != project {
                return Err(GraphConstructionError::CrossProject(task));
            }
            if progress.insert(task, TaskProgress::pending()).is_some() {
                return Err(GraphConstructionError::DuplicateTask(task));
            }
        }
        Ok(Self {
            project,
            progress,
            edges: BTreeSet::new(),
        })
    }

    pub(super) fn edges(&self) -> &BTreeSet<DependencyEdge> {
        &self.edges
    }

    pub(super) fn dependencies(&self, task: TaskIdentity) -> Option<BTreeSet<TaskIdentity>> {
        self.progress.contains_key(&task).then(|| {
            self.edges
                .iter()
                .filter_map(|edge| (edge.target == task).then_some(edge.prerequisite))
                .collect()
        })
    }

    pub(super) fn successors(&self, task: TaskIdentity) -> Option<BTreeSet<TaskIdentity>> {
        self.progress.contains_key(&task).then(|| {
            self.edges
                .iter()
                .filter_map(|edge| (edge.prerequisite == task).then_some(edge.target))
                .collect()
        })
    }

    pub(super) fn progress(&self, task: TaskIdentity) -> Option<TaskProgress> {
        self.progress.get(&task).copied()
    }

    pub(super) fn readiness(&self, task: TaskIdentity) -> Option<TaskReadiness> {
        let progress = self.progress(task)?;
        Some(match (progress.implementation, progress.immediate_review) {
            (ImplementationState::Accepted, ImmediateReviewState::Accepted) => {
                TaskReadiness::Complete
            }
            (ImplementationState::Accepted, _) => TaskReadiness::AwaitingImmediateReview,
            (ImplementationState::Pending, _) => {
                if self.prerequisites_are_accepted(task) {
                    TaskReadiness::Eligible
                } else {
                    TaskReadiness::Blocked
                }
            }
        })
    }

    pub(super) fn eligible_tasks(&self) -> Vec<TaskIdentity> {
        self.progress
            .keys()
            .copied()
            .filter(|task| self.readiness(*task) == Some(TaskReadiness::Eligible))
            .collect()
    }

    pub(super) fn accept_implementation(
        &mut self,
        task: TaskIdentity,
    ) -> Result<(), TaskStateError> {
        let progress = self
            .progress
            .get_mut(&task)
            .ok_or(TaskStateError::UnknownTask(task))?;
        if progress.implementation == ImplementationState::Accepted {
            return Err(TaskStateError::ImplementationAlreadyAccepted(task));
        }
        progress.implementation = ImplementationState::Accepted;
        progress.immediate_review = ImmediateReviewState::Pending;
        Ok(())
    }

    pub(super) fn accept_immediate_review(
        &mut self,
        task: TaskIdentity,
    ) -> Result<(), TaskStateError> {
        let progress = self
            .progress
            .get_mut(&task)
            .ok_or(TaskStateError::UnknownTask(task))?;
        if progress.implementation != ImplementationState::Accepted {
            return Err(TaskStateError::ImplementationNotAccepted(task));
        }
        if progress.immediate_review == ImmediateReviewState::Accepted {
            return Err(TaskStateError::ImmediateReviewAlreadyAccepted(task));
        }
        progress.immediate_review = ImmediateReviewState::Accepted;
        Ok(())
    }

    pub(super) fn validate_proposed_batch(
        &self,
        edits: &[DependencyEdit],
    ) -> Result<ValidatedDependencyBatch, DependencyGraphError> {
        let mut additions = BTreeSet::new();
        let mut removals = BTreeSet::new();
        for edit in edits {
            let target = self.resolve_task(&edit.target)?;
            let prerequisite = self.resolve_task(&edit.prerequisite)?;
            if target == prerequisite {
                return Err(DependencyGraphError::SelfDependency(target));
            }
            let edge = DependencyEdge::new(target, prerequisite);
            match edit.kind {
                DependencyEditKind::Add => {
                    additions.insert(edge);
                }
                DependencyEditKind::Remove => {
                    removals.insert(edge);
                }
            }
        }

        let mut proposed = self.edges.clone();
        proposed.retain(|edge| !removals.contains(edge));
        proposed.extend(additions);
        if graph_contains_cycle(self.progress.keys().copied(), &proposed) {
            return Err(DependencyGraphError::Cycle);
        }
        Ok(ValidatedDependencyBatch {
            before: self.edges.clone(),
            proposed,
        })
    }

    pub(super) fn apply_proposed_batch(
        &mut self,
        edits: &[DependencyEdit],
    ) -> Result<(), DependencyGraphError> {
        let validated = self.validate_proposed_batch(edits)?;
        debug_assert_eq!(self.edges, validated.before);
        self.edges = validated.proposed;
        Ok(())
    }

    pub(super) fn prepare_batch_expectation(
        &self,
        case: &ProductExpectationDefinition,
        edits: &[DependencyEdit],
    ) -> Result<PreparedOracleExpectation, ExpectationPreparationError> {
        let validation = self.validate_proposed_batch(edits);
        let (expected, graph_rejection) = match (case.expected_result, validation) {
            (ExpectedResult::Success, Ok(validated)) => {
                let mut expected = self.clone();
                expected.edges = validated.proposed;
                (expected, None)
            }
            (ExpectedResult::Success, Err(error)) => {
                return Err(ExpectationPreparationError::AuthoredSuccessRejected(error));
            }
            (ExpectedResult::CoordinationRejected, Err(error)) => (self.clone(), Some(error)),
            (ExpectedResult::CoordinationRejected, Ok(_)) => {
                return Err(ExpectationPreparationError::AuthoredRejectionValidated);
            }
            (
                ExpectedResult::StaleGeneration
                | ExpectedResult::AuthorizationDenied
                | ExpectedResult::RetryableBackendFailure,
                _,
            ) => (self.clone(), None),
        };

        let expected_successors = expected
            .progress
            .keys()
            .copied()
            .map(|task| {
                let successors = expected
                    .successors(task)
                    .expect("task comes from expected graph");
                (task, successors)
            })
            .collect();
        Ok(PreparedOracleExpectation {
            case_id: case.id,
            expected_result: case.expected_result,
            required_readback: case.required_readback.clone(),
            expected_edges: expected.edges.clone(),
            expected_eligible: expected.eligible_tasks(),
            expected_successors,
            graph_rejection,
        })
    }

    fn resolve_task(
        &self,
        identity: &CoordinationIdentity,
    ) -> Result<TaskIdentity, DependencyGraphError> {
        if identity.project() != self.project {
            return Err(DependencyGraphError::CrossProject(identity.clone()));
        }
        match identity {
            CoordinationIdentity::Task(task) if self.progress.contains_key(task) => Ok(*task),
            CoordinationIdentity::Task(task) => Err(DependencyGraphError::UnknownTask(*task)),
            CoordinationIdentity::Cycle(_) => Err(DependencyGraphError::NonTask(identity.clone())),
        }
    }

    fn prerequisites_are_accepted(&self, task: TaskIdentity) -> bool {
        self.edges
            .iter()
            .filter(|edge| edge.target == task)
            .all(|edge| {
                self.progress
                    .get(&edge.prerequisite)
                    .is_some_and(|progress| progress.prerequisite_is_accepted())
            })
    }
}

fn graph_contains_cycle(
    tasks: impl IntoIterator<Item = TaskIdentity>,
    edges: &BTreeSet<DependencyEdge>,
) -> bool {
    let tasks = tasks.into_iter().collect::<BTreeSet<_>>();
    let mut remaining_dependencies = tasks
        .iter()
        .copied()
        .map(|task| (task, 0_usize))
        .collect::<BTreeMap<_, _>>();
    let mut successors = BTreeMap::<TaskIdentity, BTreeSet<TaskIdentity>>::new();
    for edge in edges {
        *remaining_dependencies
            .get_mut(&edge.target)
            .expect("validated target belongs to graph") += 1;
        successors
            .entry(edge.prerequisite)
            .or_default()
            .insert(edge.target);
    }
    let mut ready = remaining_dependencies
        .iter()
        .filter_map(|(task, count)| (*count == 0).then_some(*task))
        .collect::<BTreeSet<_>>();
    let mut visited = 0;
    while let Some(task) = ready.pop_first() {
        visited += 1;
        for successor in successors.get(&task).into_iter().flatten() {
            let count = remaining_dependencies
                .get_mut(successor)
                .expect("validated successor belongs to graph");
            *count -= 1;
            if *count == 0 {
                ready.insert(*successor);
            }
        }
    }
    visited != tasks.len()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExpectationPreparationError {
    AuthoredSuccessRejected(DependencyGraphError),
    AuthoredRejectionValidated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreparedOracleExpectation {
    case_id: CaseId,
    expected_result: ExpectedResult,
    required_readback: String,
    expected_edges: BTreeSet<DependencyEdge>,
    expected_eligible: Vec<TaskIdentity>,
    expected_successors: BTreeMap<TaskIdentity, BTreeSet<TaskIdentity>>,
    graph_rejection: Option<DependencyGraphError>,
}

impl PreparedOracleExpectation {
    pub(super) const fn case_id(&self) -> CaseId {
        self.case_id
    }

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    #[expect(
        dead_code,
        reason = "T07 owns retirement of the legacy oracle-only view"
    )]
    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    pub(super) fn expected_edges(&self) -> &BTreeSet<DependencyEdge> {
        &self.expected_edges
    }

    pub(super) fn expected_eligible(&self) -> &[TaskIdentity] {
        &self.expected_eligible
    }

    #[expect(
        dead_code,
        reason = "T07 owns retirement of the legacy oracle-only view"
    )]
    pub(super) fn expected_successors(
        &self,
        task: TaskIdentity,
    ) -> Option<&BTreeSet<TaskIdentity>> {
        self.expected_successors.get(&task)
    }

    #[expect(
        dead_code,
        reason = "T07 owns retirement of the legacy oracle-only view"
    )]
    pub(super) fn graph_rejection(&self) -> Option<&DependencyGraphError> {
        self.graph_rejection.as_ref()
    }
}
