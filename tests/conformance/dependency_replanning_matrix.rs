use std::collections::{BTreeMap, BTreeSet};

const MATRIX_HEADER: &str = "case_id\towner_task\tfamily\tgraph_or_transition\trequest\tprecondition\texpected_result\trequired_readback";
pub(super) const P04_C05_T01_REVIEWED_MATRIX_SHA256: &str =
    "d7f75dcebfd97984051006bb40ec86b6a9ec1278eb3480acd6bbc5eb436518fa";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum OwnerTask {
    T03,
    T04,
    T05,
    T06,
    T07,
}

impl OwnerTask {
    const ALL: [Self; 5] = [Self::T03, Self::T04, Self::T05, Self::T06, Self::T07];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "T03" => Some(Self::T03),
            "T04" => Some(Self::T04),
            "T05" => Some(Self::T05),
            "T06" => Some(Self::T06),
            "T07" => Some(Self::T07),
            _ => None,
        }
    }

    const fn expected_count(self) -> usize {
        match self {
            Self::T03 => 10,
            Self::T04 => 14,
            Self::T05 => 3,
            Self::T06 => 1,
            Self::T07 => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CaseFamily {
    Topology,
    InvalidTopology,
    Replanning,
    Resumption,
    Coverage,
}

impl CaseFamily {
    pub(super) const ALL: [Self; 5] = [
        Self::Topology,
        Self::InvalidTopology,
        Self::Replanning,
        Self::Resumption,
        Self::Coverage,
    ];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "topology" => Some(Self::Topology),
            "invalid topology" => Some(Self::InvalidTopology),
            "replanning" => Some(Self::Replanning),
            "resumption" => Some(Self::Resumption),
            "coverage" => Some(Self::Coverage),
            _ => None,
        }
    }

    const fn prefix(self) -> &'static str {
        match self {
            Self::Topology => "TOP",
            Self::InvalidTopology => "NEG",
            Self::Replanning => "RPL",
            Self::Resumption => "RES",
            Self::Coverage => "COV",
        }
    }

    const fn owner(self) -> OwnerTask {
        match self {
            Self::Topology => OwnerTask::T03,
            Self::InvalidTopology => OwnerTask::T04,
            Self::Replanning => OwnerTask::T05,
            Self::Resumption => OwnerTask::T06,
            Self::Coverage => OwnerTask::T07,
        }
    }

    const fn count(self) -> u8 {
        self.owner().expected_count() as u8
    }

    const fn first_ordinal(self) -> u8 {
        match self {
            Self::Resumption => 3,
            Self::Topology | Self::InvalidTopology | Self::Replanning | Self::Coverage => 1,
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

impl ExpectedResult {
    pub(super) const ALL: [Self; 4] = [
        Self::Success,
        Self::CoordinationRejected,
        Self::StaleGeneration,
        Self::RetryableBackendFailure,
    ];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "coordination_rejected" => Some(Self::CoordinationRejected),
            "stale_generation" => Some(Self::StaleGeneration),
            "retryable backend failure" => Some(Self::RetryableBackendFailure),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseId {
    family: CaseFamily,
    ordinal: u8,
}

#[expect(
    non_upper_case_globals,
    reason = "the temporary legacy runner uses established case labels while routing is migrated"
)]
impl CaseId {
    pub(super) const Top01: Self = Self::new(CaseFamily::Topology, 1);
    pub(super) const Top02: Self = Self::new(CaseFamily::Topology, 2);
    pub(super) const Top03: Self = Self::new(CaseFamily::Topology, 3);
    pub(super) const Top04: Self = Self::new(CaseFamily::Topology, 4);
    pub(super) const Top05: Self = Self::new(CaseFamily::Topology, 5);
    pub(super) const Top06: Self = Self::new(CaseFamily::Topology, 6);
    pub(super) const Top07: Self = Self::new(CaseFamily::Topology, 7);
    pub(super) const Top08: Self = Self::new(CaseFamily::Topology, 8);
    pub(super) const Top09: Self = Self::new(CaseFamily::Topology, 9);
    pub(super) const Top10: Self = Self::new(CaseFamily::Topology, 10);
    pub(super) const Neg01: Self = Self::new(CaseFamily::InvalidTopology, 1);
    pub(super) const Neg02: Self = Self::new(CaseFamily::InvalidTopology, 2);
    pub(super) const Neg03: Self = Self::new(CaseFamily::InvalidTopology, 3);
    pub(super) const Neg04: Self = Self::new(CaseFamily::InvalidTopology, 4);
    pub(super) const Neg05: Self = Self::new(CaseFamily::InvalidTopology, 5);
    pub(super) const Neg06: Self = Self::new(CaseFamily::InvalidTopology, 6);
    pub(super) const Neg07: Self = Self::new(CaseFamily::InvalidTopology, 7);
    pub(super) const Neg08: Self = Self::new(CaseFamily::InvalidTopology, 8);
    pub(super) const Neg09: Self = Self::new(CaseFamily::InvalidTopology, 9);
    pub(super) const Neg10: Self = Self::new(CaseFamily::InvalidTopology, 10);
    pub(super) const Neg11: Self = Self::new(CaseFamily::InvalidTopology, 11);
    pub(super) const Neg12: Self = Self::new(CaseFamily::InvalidTopology, 12);
    pub(super) const Neg13: Self = Self::new(CaseFamily::InvalidTopology, 13);
    pub(super) const Neg14: Self = Self::new(CaseFamily::InvalidTopology, 14);
    pub(super) const Rpl01: Self = Self::new(CaseFamily::Replanning, 1);
    pub(super) const Rpl02: Self = Self::new(CaseFamily::Replanning, 2);
    pub(super) const Rpl03: Self = Self::new(CaseFamily::Replanning, 3);
    pub(super) const Res03: Self = Self::new(CaseFamily::Resumption, 3);
    pub(super) const Cov01: Self = Self::new(CaseFamily::Coverage, 1);
    pub(super) const Cov02: Self = Self::new(CaseFamily::Coverage, 2);
    pub(super) const Cov03: Self = Self::new(CaseFamily::Coverage, 3);
    pub(super) const Cov04: Self = Self::new(CaseFamily::Coverage, 4);

    const fn new(family: CaseFamily, ordinal: u8) -> Self {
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

    pub(super) const fn from_case_id(case_id: Self) -> Self {
        case_id
    }

    pub(super) fn as_str(self) -> String {
        format!("{}-{:02}", self.family.prefix(), self.ordinal)
    }

    pub(super) fn authored_row_index(self) -> usize {
        let family_offset = match self.family {
            CaseFamily::Topology => 0,
            CaseFamily::InvalidTopology => 10,
            CaseFamily::Replanning => 24,
            CaseFamily::Resumption => 27,
            CaseFamily::Coverage => 28,
        };
        family_offset + usize::from(self.ordinal - self.family.first_ordinal())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MatrixCase {
    id: CaseId,
    owner: OwnerTask,
    family: CaseFamily,
    graph_or_transition: String,
    request: String,
    precondition: String,
    expected_result: ExpectedResult,
    required_readback: String,
}

impl MatrixCase {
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

    pub(super) const fn expected_result(&self) -> ExpectedResult {
        self.expected_result
    }

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    #[cfg(test)]
    pub(super) fn replace_authored_fields_for_test(&mut self, replacement: &Self) {
        self.graph_or_transition = replacement.graph_or_transition.clone();
        self.request = replacement.request.clone();
        self.precondition = replacement.precondition.clone();
        self.required_readback = replacement.required_readback.clone();
    }

    #[cfg(test)]
    pub(super) fn replace_authored_field_for_test(&mut self, axis: usize, value: &str) {
        match axis {
            0 => self.graph_or_transition = value.to_owned(),
            1 => self.request = value.to_owned(),
            2 => self.precondition = value.to_owned(),
            3 => self.required_readback = value.to_owned(),
            _ => panic!("unknown authored matrix field axis {axis}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MatrixParseError {
    Utf8,
    LineEndings,
    Header,
    CaseCount {
        actual: usize,
    },
    ColumnCount {
        row: usize,
        actual: usize,
    },
    EmptyColumn {
        row: usize,
        column: usize,
    },
    CaseId {
        row: usize,
        value: String,
    },
    DuplicateCaseId(CaseId),
    OwnerToken {
        row: usize,
        value: String,
    },
    FamilyToken {
        row: usize,
        value: String,
    },
    FamilyMismatch {
        id: CaseId,
        family: CaseFamily,
    },
    OwnerMismatch {
        id: CaseId,
        owner: OwnerTask,
    },
    ResultToken {
        row: usize,
        value: String,
    },
    CanonicalOrder {
        row: usize,
        expected: CaseId,
        actual: CaseId,
    },
    OwnerCount {
        owner: OwnerTask,
        actual: usize,
    },
    MissingResult(ExpectedResult),
    DigestMismatch {
        expected: &'static str,
        actual: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DependencyReplanningMatrix {
    cases: Vec<MatrixCase>,
}

impl DependencyReplanningMatrix {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, MatrixParseError> {
        let source = std::str::from_utf8(bytes).map_err(|_| MatrixParseError::Utf8)?;
        if source.contains('\r')
            || !source.ends_with('\n')
            || source
                .strip_suffix('\n')
                .is_some_and(|without_final| without_final.ends_with('\n'))
        {
            return Err(MatrixParseError::LineEndings);
        }

        let mut lines = source.split_terminator('\n');
        if lines.next() != Some(MATRIX_HEADER) {
            return Err(MatrixParseError::Header);
        }
        let authored_rows = lines.collect::<Vec<_>>();
        if authored_rows.len() != 32 {
            return Err(MatrixParseError::CaseCount {
                actual: authored_rows.len(),
            });
        }

        let canonical_ids = CaseFamily::ALL.into_iter().flat_map(|family| {
            (family.first_ordinal()..=family.last_ordinal())
                .map(move |ordinal| CaseId { family, ordinal })
        });
        let mut cases = Vec::with_capacity(authored_rows.len());
        let mut seen = BTreeSet::new();

        for ((row_offset, row), expected_id) in
            authored_rows.into_iter().enumerate().zip(canonical_ids)
        {
            let row_number = row_offset + 2;
            let columns = row.split('\t').collect::<Vec<_>>();
            if columns.len() != 8 {
                return Err(MatrixParseError::ColumnCount {
                    row: row_number,
                    actual: columns.len(),
                });
            }
            if let Some((column, _)) = columns
                .iter()
                .enumerate()
                .find(|(_, value)| value.is_empty())
            {
                return Err(MatrixParseError::EmptyColumn {
                    row: row_number,
                    column: column + 1,
                });
            }

            let id = CaseId::parse(columns[0]).ok_or_else(|| MatrixParseError::CaseId {
                row: row_number,
                value: columns[0].to_owned(),
            })?;
            if !seen.insert(id) {
                return Err(MatrixParseError::DuplicateCaseId(id));
            }
            let owner =
                OwnerTask::parse(columns[1]).ok_or_else(|| MatrixParseError::OwnerToken {
                    row: row_number,
                    value: columns[1].to_owned(),
                })?;
            let family =
                CaseFamily::parse(columns[2]).ok_or_else(|| MatrixParseError::FamilyToken {
                    row: row_number,
                    value: columns[2].to_owned(),
                })?;
            if family != id.family {
                return Err(MatrixParseError::FamilyMismatch { id, family });
            }
            if owner != id.family.owner() {
                return Err(MatrixParseError::OwnerMismatch { id, owner });
            }
            let expected_result =
                ExpectedResult::parse(columns[6]).ok_or_else(|| MatrixParseError::ResultToken {
                    row: row_number,
                    value: columns[6].to_owned(),
                })?;
            if id != expected_id {
                return Err(MatrixParseError::CanonicalOrder {
                    row: row_number,
                    expected: expected_id,
                    actual: id,
                });
            }

            cases.push(MatrixCase {
                id,
                owner,
                family,
                graph_or_transition: columns[3].to_owned(),
                request: columns[4].to_owned(),
                precondition: columns[5].to_owned(),
                expected_result,
                required_readback: columns[7].to_owned(),
            });
        }

        let matrix = Self { cases };
        for owner in OwnerTask::ALL {
            let actual = matrix.owner_counts().get(&owner).copied().unwrap_or(0);
            if actual != owner.expected_count() {
                return Err(MatrixParseError::OwnerCount { owner, actual });
            }
        }
        for result in ExpectedResult::ALL {
            if !matrix.result_counts().contains_key(&result) {
                return Err(MatrixParseError::MissingResult(result));
            }
        }
        let digest = super::test_digest::digest_hex(bytes);
        let actual = digest
            .strip_prefix("sha256:")
            .expect("shared digest utility returns a tagged SHA-256");
        if actual != P04_C05_T01_REVIEWED_MATRIX_SHA256 {
            return Err(MatrixParseError::DigestMismatch {
                expected: P04_C05_T01_REVIEWED_MATRIX_SHA256,
                actual: actual.to_owned(),
            });
        }
        Ok(matrix)
    }

    pub(super) fn cases(&self) -> &[MatrixCase] {
        &self.cases
    }

    pub(super) fn case(&self, id: &str) -> Option<&MatrixCase> {
        let id = CaseId::parse(id)?;
        self.cases.iter().find(|case| case.id == id)
    }

    pub(super) fn owner_counts(&self) -> BTreeMap<OwnerTask, usize> {
        counts(self.cases.iter().map(|case| case.owner))
    }

    pub(super) fn family_counts(&self) -> BTreeMap<CaseFamily, usize> {
        counts(self.cases.iter().map(|case| case.family))
    }

    pub(super) fn result_counts(&self) -> BTreeMap<ExpectedResult, usize> {
        counts(self.cases.iter().map(|case| case.expected_result))
    }
}

fn counts<T: Ord>(values: impl IntoIterator<Item = T>) -> BTreeMap<T, usize> {
    let mut counts = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_insert(0) += 1;
    }
    counts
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
    pub(super) fn before_edges(&self) -> &BTreeSet<DependencyEdge> {
        &self.before
    }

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
        case: &MatrixCase,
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

    pub(super) fn required_readback(&self) -> &str {
        &self.required_readback
    }

    pub(super) fn expected_edges(&self) -> &BTreeSet<DependencyEdge> {
        &self.expected_edges
    }

    pub(super) fn expected_eligible(&self) -> &[TaskIdentity] {
        &self.expected_eligible
    }

    pub(super) fn expected_successors(
        &self,
        task: TaskIdentity,
    ) -> Option<&BTreeSet<TaskIdentity>> {
        self.expected_successors.get(&task)
    }

    pub(super) fn graph_rejection(&self) -> Option<&DependencyGraphError> {
        self.graph_rejection.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    const MATRIX: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/plans/cycles/p04-server-owned-hierarchy-c05-topology-replanning-matrix.tsv"
    ));

    fn parsed_matrix() -> DependencyReplanningMatrix {
        DependencyReplanningMatrix::parse(MATRIX).expect("reviewed C05 matrix must parse")
    }

    fn mutate_once(source: &[u8], from: &str, to: &str) -> Vec<u8> {
        let source = std::str::from_utf8(source).expect("checked-in UTF-8");
        let (before, after) = source
            .split_once(from)
            .unwrap_or_else(|| panic!("missing mutation source {from:?}"));
        format!("{before}{to}{after}").into_bytes()
    }

    fn project(number: u16) -> ProjectIdentity {
        ProjectIdentity::new(number).expect("positive project number")
    }

    fn task_in(project_number: u16, task_number: u16) -> TaskIdentity {
        TaskIdentity::new(project(project_number), 1, 2, 5, task_number)
            .expect("positive canonical path segments")
    }

    fn task(task_number: u16) -> TaskIdentity {
        task_in(1, task_number)
    }

    fn task_node(task_number: u16) -> CoordinationIdentity {
        CoordinationIdentity::Task(task(task_number))
    }

    fn graph(task_numbers: &[u16]) -> OracleDependencyGraph {
        OracleDependencyGraph::try_new(project(1), task_numbers.iter().copied().map(task))
            .expect("same-project unique task graph")
    }

    fn add(target: u16, prerequisite: u16) -> DependencyEdit {
        DependencyEdit::add(task_node(target), task_node(prerequisite))
    }

    fn remove(target: u16, prerequisite: u16) -> DependencyEdit {
        DependencyEdit::remove(task_node(target), task_node(prerequisite))
    }

    #[test]
    fn p04_c05_t01_fixed_matrix_parses_once_with_exact_closed_counts() {
        let matrix = parsed_matrix();
        assert_eq!(matrix.cases().len(), 32);
        assert_eq!(
            matrix
                .cases()
                .iter()
                .map(MatrixCase::id)
                .collect::<BTreeSet<_>>()
                .len(),
            32
        );
        assert_eq!(
            matrix.owner_counts(),
            BTreeMap::from([
                (OwnerTask::T03, 10),
                (OwnerTask::T04, 14),
                (OwnerTask::T05, 3),
                (OwnerTask::T06, 1),
                (OwnerTask::T07, 4),
            ])
        );
        assert_eq!(
            matrix.result_counts(),
            BTreeMap::from([
                (ExpectedResult::Success, 18),
                (ExpectedResult::CoordinationRejected, 12),
                (ExpectedResult::StaleGeneration, 1),
                (ExpectedResult::RetryableBackendFailure, 1),
            ])
        );
        assert_eq!(
            matrix.family_counts(),
            BTreeMap::from([
                (CaseFamily::Topology, 10),
                (CaseFamily::InvalidTopology, 14),
                (CaseFamily::Replanning, 3),
                (CaseFamily::Resumption, 1),
                (CaseFamily::Coverage, 4),
            ])
        );
        assert_eq!(
            matrix
                .cases()
                .iter()
                .map(MatrixCase::expected_result)
                .collect::<BTreeSet<_>>(),
            ExpectedResult::ALL.into_iter().collect()
        );
        assert_eq!(
            matrix
                .cases()
                .iter()
                .map(MatrixCase::family)
                .collect::<BTreeSet<_>>(),
            CaseFamily::ALL.into_iter().collect()
        );
        assert!(matrix.cases().iter().all(|case| {
            !case.graph_or_transition().is_empty()
                && !case.request().is_empty()
                && !case.precondition().is_empty()
                && !case.required_readback().is_empty()
        }));
    }

    #[test]
    fn p04_c05_t01_matrix_uses_authored_block_order_not_global_lexical_order() {
        let matrix = parsed_matrix();
        let ids = matrix
            .cases()
            .iter()
            .map(|case| case.id().as_str())
            .collect::<Vec<_>>();
        assert_eq!(&ids[..3], ["TOP-01", "TOP-02", "TOP-03"]);
        assert_eq!(ids[9], "TOP-10");
        assert_eq!(ids[10], "NEG-01");
        assert_eq!(ids[24], "RPL-01");
        assert_eq!(ids[27], "RES-03");
        assert_eq!(ids[28], "COV-01");
        assert!(!ids.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn p04_c05_t01_matrix_parser_fails_closed_for_byte_and_schema_mutations() {
        let bad_header = mutate_once(MATRIX, "case_id\towner_task", "case\towner_task");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&bad_header),
            Err(MatrixParseError::Header)
        ));

        let duplicate_header = [MATRIX_HEADER, "\n", std::str::from_utf8(MATRIX).unwrap()].concat();
        assert!(DependencyReplanningMatrix::parse(duplicate_header.as_bytes()).is_err());

        let missing_final_newline = MATRIX[..MATRIX.len() - 1].to_vec();
        assert!(matches!(
            DependencyReplanningMatrix::parse(&missing_final_newline),
            Err(MatrixParseError::LineEndings)
        ));

        let crlf = mutate_once(MATRIX, "\n", "\r\n");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&crlf),
            Err(MatrixParseError::LineEndings)
        ));

        let invalid_utf8 = [MATRIX, &[0xff]].concat();
        assert!(matches!(
            DependencyReplanningMatrix::parse(&invalid_utf8),
            Err(MatrixParseError::Utf8)
        ));

        let extra_column = mutate_once(
            MATRIX,
            "TOP-01\tT03\ttopology\tno dependencies",
            "TOP-01\tT03\ttopology\textra\tno dependencies",
        );
        assert!(matches!(
            DependencyReplanningMatrix::parse(&extra_column),
            Err(MatrixParseError::ColumnCount { .. })
        ));

        let empty_column = mutate_once(MATRIX, "TOP-01\tT03\ttopology", "TOP-01\tT03\t");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&empty_column),
            Err(MatrixParseError::EmptyColumn { .. })
        ));
    }

    #[test]
    fn p04_c05_t01_matrix_parser_rejects_identity_order_owner_and_count_mutations() {
        let undeclared_id = mutate_once(MATRIX, "TOP-01\tT03", "TOP-00\tT03");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&undeclared_id),
            Err(MatrixParseError::CaseId { .. })
        ));

        let duplicate = mutate_once(MATRIX, "TOP-02\tT03", "TOP-01\tT03");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&duplicate),
            Err(MatrixParseError::DuplicateCaseId(_))
        ));

        let wrong_owner = mutate_once(MATRIX, "TOP-01\tT03", "TOP-01\tT04");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&wrong_owner),
            Err(MatrixParseError::OwnerMismatch { .. })
        ));

        let deferred_owner = mutate_once(MATRIX, "COV-01\tT07", "COV-01\tT08");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&deferred_owner),
            Err(MatrixParseError::OwnerToken { .. })
        ));

        let deferred_family = mutate_once(
            MATRIX,
            "COV-01\tT07\tcoverage",
            "COV-01\tT07\treconciliation",
        );
        assert!(matches!(
            DependencyReplanningMatrix::parse(&deferred_family),
            Err(MatrixParseError::FamilyToken { .. })
        ));

        let deferred_result = mutate_once(MATRIX, "\tsuccess\t", "\tauthorization_denied\t");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&deferred_result),
            Err(MatrixParseError::ResultToken { .. })
        ));

        let missing_row = mutate_once(
            MATRIX,
            "COV-04\tT07\tcoverage\tC06 handoff\tfreeze dependency and pre-submission candidate vocabulary\tC05 gates clean\tsuccess\tno planning-review submission or detailed C06 plan is created before publication\n",
            "",
        );
        assert!(matches!(
            DependencyReplanningMatrix::parse(&missing_row),
            Err(MatrixParseError::CaseCount { actual: 31 })
        ));

        let wrong_result = mutate_once(MATRIX, "\tsuccess\t", "\tunknown result\t");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&wrong_result),
            Err(MatrixParseError::ResultToken { .. })
        ));

        let missing_family = mutate_once(MATRIX, "TOP-01\tT03\ttopology\t", "TOP-01\tT03\t\t");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&missing_family),
            Err(MatrixParseError::EmptyColumn { column: 3, .. })
        ));

        let wrong_family = mutate_once(MATRIX, "TOP-01\tT03\ttopology", "TOP-01\tT03\tcoverage");
        assert!(matches!(
            DependencyReplanningMatrix::parse(&wrong_family),
            Err(MatrixParseError::FamilyMismatch { .. })
        ));

        let source = std::str::from_utf8(MATRIX).expect("matrix UTF-8");
        let mut lines = source.lines().map(str::to_owned).collect::<Vec<_>>();
        lines.swap(1, 2);
        let reordered = format!("{}\n", lines.join("\n"));
        assert!(matches!(
            DependencyReplanningMatrix::parse(reordered.as_bytes()),
            Err(MatrixParseError::CanonicalOrder { .. })
        ));
    }

    #[test]
    fn p04_c05_t01_matrix_parser_rejects_semantic_and_sentinel_mutations() {
        let mutations = [
            mutate_once(MATRIX, "no dependencies", "changed topology semantics"),
            mutate_once(MATRIX, "read next action", "*"),
            mutate_once(MATRIX, "four pending tasks", "fallback"),
            mutate_once(
                MATRIX,
                "first task is eligible and dependency lists are empty",
                "skipped case",
            ),
        ];

        for mutation in mutations {
            assert!(matches!(
                DependencyReplanningMatrix::parse(&mutation),
                Err(MatrixParseError::DigestMismatch {
                    expected: P04_C05_T01_REVIEWED_MATRIX_SHA256,
                    ..
                })
            ));
        }
    }

    #[test]
    fn p04_c05_t01_graph_equality_and_duplicate_set_semantics_ignore_source_order() {
        let edits_a = [add(4, 3), add(4, 1), add(4, 2), add(4, 1)];
        let edits_b = [add(4, 2), add(4, 1), add(4, 3)];
        let mut left = graph(&[1, 2, 3, 4]);
        let mut right = graph(&[4, 3, 2, 1]);
        left.apply_proposed_batch(&edits_a).expect("valid fan-in");
        right
            .apply_proposed_batch(&edits_b)
            .expect("same valid fan-in");
        assert_eq!(left, right);
        assert_eq!(left.edges().len(), 3);
        assert_eq!(
            left.dependencies(task(4)).expect("known task"),
            BTreeSet::from([task(1), task(2), task(3)])
        );

        let before = left.clone();
        left.apply_proposed_batch(&[add(4, 1), add(4, 1)])
            .expect("repeated existing add is a successful set operation");
        left.apply_proposed_batch(&[remove(2, 1)])
            .expect("absent remove is a successful set operation");
        assert_eq!(left, before);
    }

    #[test]
    fn p04_c05_t01_identity_and_graph_construction_reject_invalid_nodes() {
        assert_eq!(ProjectIdentity::new(0), Err(IdentityError::ZeroSegment));
        assert_eq!(
            TaskIdentity::new(project(1), 1, 2, 5, 0),
            Err(IdentityError::ZeroSegment)
        );
        assert_eq!(
            OracleDependencyGraph::try_new(project(1), [task(1), task(1)]),
            Err(GraphConstructionError::DuplicateTask(task(1)))
        );
        assert_eq!(
            OracleDependencyGraph::try_new(project(1), [task_in(2, 1)]),
            Err(GraphConstructionError::CrossProject(task_in(2, 1)))
        );
    }

    #[test]
    fn p04_c05_t01_complete_batch_validation_is_order_independent_and_atomic() {
        let mut first = graph(&[1, 2, 3]);
        first
            .apply_proposed_batch(&[add(1, 2)])
            .expect("initial edge");
        let mut second = first.clone();

        let validated = first
            .validate_proposed_batch(&[add(2, 1), remove(1, 2)])
            .expect("complete proposal validates without mutation");
        assert_eq!(validated.before_edges(), first.edges());
        assert_eq!(
            validated.proposed_edges(),
            &BTreeSet::from([DependencyEdge::new(task(2), task(1))])
        );
        assert_eq!(
            first.edges(),
            &BTreeSet::from([DependencyEdge::new(task(1), task(2))]),
            "validation alone cannot mutate the oracle"
        );

        first
            .apply_proposed_batch(&[add(2, 1), remove(1, 2)])
            .expect("complete proposal is acyclic after removal");
        second
            .apply_proposed_batch(&[remove(1, 2), add(2, 1)])
            .expect("source order cannot change complete proposal");
        assert_eq!(first, second);
        assert_eq!(
            first.edges(),
            &BTreeSet::from([DependencyEdge::new(task(2), task(1))])
        );

        let before = first.clone();
        let error = first
            .apply_proposed_batch(&[add(1, 2)])
            .expect_err("reverse edge creates a cycle");
        assert_eq!(error, DependencyGraphError::Cycle);
        assert_eq!(first, before, "rejected batch must have no partial effect");
    }

    #[test]
    fn p04_c05_t01_graph_rejects_self_cycle_unknown_non_task_and_cross_project_edges() {
        let mut oracle = graph(&[1, 2, 3]);
        let before = oracle.clone();
        assert_eq!(
            oracle.apply_proposed_batch(&[add(1, 1)]),
            Err(DependencyGraphError::SelfDependency(task(1)))
        );

        oracle
            .apply_proposed_batch(&[add(1, 2), add(2, 3)])
            .expect("acyclic chain");
        let chain = oracle.clone();
        assert_eq!(
            oracle.apply_proposed_batch(&[add(3, 1)]),
            Err(DependencyGraphError::Cycle)
        );
        assert_eq!(oracle, chain);

        let unknown = CoordinationIdentity::Task(task(99));
        assert_eq!(
            oracle.apply_proposed_batch(&[DependencyEdit::add(task_node(2), unknown)]),
            Err(DependencyGraphError::UnknownTask(task(99)))
        );

        let cycle = CoordinationIdentity::Cycle(CycleIdentity::new(project(1), 1, 2, 5).unwrap());
        assert_eq!(
            oracle.apply_proposed_batch(&[DependencyEdit::add(task_node(2), cycle.clone())]),
            Err(DependencyGraphError::NonTask(cycle))
        );

        let foreign = CoordinationIdentity::Task(task_in(2, 1));
        assert_eq!(
            oracle.apply_proposed_batch(&[DependencyEdit::add(task_node(2), foreign.clone())]),
            Err(DependencyGraphError::CrossProject(foreign))
        );

        let pristine = graph(&[1, 2, 3]);
        assert_eq!(before, pristine);
    }

    #[test]
    fn p04_c05_t01_dependents_require_implementation_and_accepted_immediate_review() {
        let mut oracle = graph(&[1, 2, 3, 10]);
        oracle
            .apply_proposed_batch(&[add(2, 1), add(3, 2)])
            .expect("chain");
        assert_eq!(oracle.eligible_tasks(), vec![task(1), task(10)]);
        assert_eq!(oracle.readiness(task(2)).unwrap(), TaskReadiness::Blocked);

        oracle
            .accept_implementation(task(1))
            .expect("implementation transition");
        assert_eq!(oracle.eligible_tasks(), vec![task(10)]);
        assert_eq!(
            oracle.readiness(task(1)).unwrap(),
            TaskReadiness::AwaitingImmediateReview
        );
        assert_eq!(oracle.readiness(task(2)).unwrap(), TaskReadiness::Blocked);

        oracle
            .accept_immediate_review(task(1))
            .expect("review transition");
        assert_eq!(oracle.eligible_tasks(), vec![task(2), task(10)]);
        assert_eq!(oracle.readiness(task(2)).unwrap(), TaskReadiness::Eligible);
        assert_eq!(oracle.progress(task(1)).unwrap(), TaskProgress::accepted());

        assert_eq!(
            oracle.accept_immediate_review(task(3)),
            Err(TaskStateError::ImplementationNotAccepted(task(3)))
        );
    }

    #[test]
    fn p04_c05_t01_eligible_order_is_numeric_and_successors_are_canonical() {
        let mut oracle = graph(&[10, 3, 2, 1]);
        oracle
            .apply_proposed_batch(&[add(10, 1), add(3, 1), add(2, 1)])
            .expect("fan-out");
        assert_eq!(oracle.eligible_tasks(), vec![task(1)]);
        assert_eq!(
            oracle.successors(task(1)).unwrap(),
            BTreeSet::from([task(2), task(3), task(10)])
        );
        oracle.accept_implementation(task(1)).unwrap();
        oracle.accept_immediate_review(task(1)).unwrap();
        assert_eq!(oracle.eligible_tasks(), vec![task(2), task(3), task(10)]);
    }

    #[test]
    fn p04_c05_t01_expectations_are_prepared_from_authored_rows_and_oracle_pre_state() {
        let matrix = parsed_matrix();
        let top_02 = matrix.case("TOP-02").expect("authored topology row");
        let neg_04 = matrix.case("NEG-04").expect("authored self-edge row");
        let oracle = graph(&[1, 2]);

        let success = oracle
            .prepare_batch_expectation(top_02, &[add(2, 1)])
            .expect("success expectation derives before transport");
        assert_eq!(success.case_id(), top_02.id());
        assert_eq!(success.expected_result(), ExpectedResult::Success);
        assert_eq!(
            success.expected_edges(),
            &BTreeSet::from([DependencyEdge::new(task(2), task(1))])
        );
        assert_eq!(success.expected_eligible(), &[task(1)]);
        assert_eq!(
            success.expected_successors(task(1)).unwrap(),
            &BTreeSet::from([task(2)])
        );
        assert_eq!(success.required_readback(), top_02.required_readback());

        let rejected = oracle
            .prepare_batch_expectation(neg_04, &[add(1, 1)])
            .expect("authored rejection and oracle failure agree");
        assert_eq!(
            rejected.expected_result(),
            ExpectedResult::CoordinationRejected
        );
        assert_eq!(rejected.expected_edges(), oracle.edges());
        assert_eq!(
            rejected.graph_rejection(),
            Some(&DependencyGraphError::SelfDependency(task(1)))
        );
        assert_eq!(
            oracle.edges().len(),
            0,
            "preparation cannot mutate pre-state"
        );

        let source = include_str!("dependency_replanning_matrix.rs");
        let forbidden_process_imports = [
            ["Mcp", "Process"].concat(),
            ["std::", "process"].concat(),
            ["Command", "::new"].concat(),
            ["process", "::"].concat(),
        ];
        for forbidden in forbidden_process_imports {
            assert!(
                !source.contains(&forbidden),
                "T01 must not start or import a process: {forbidden}"
            );
        }
        let lifecycle_import = ["super::", "lifecycle"].concat();
        assert!(
            !source.contains(&lifecycle_import),
            "oracle must not import production lifecycle semantics"
        );
    }
}
