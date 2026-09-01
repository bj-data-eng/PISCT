//! Canonical planning, revision, attempt, and document-locator paths.

use std::{cmp::Ordering, fmt, num::NonZeroU32, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::model::{AttemptNumber, RoleKind};

macro_rules! impl_string_serde {
    ($type:ty) => {
        impl Serialize for $type {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(&self.to_string())
            }
        }

        impl<'de> Deserialize<'de> for $type {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let authored = String::deserialize(deserializer)?;
                authored.parse().map_err(de::Error::custom)
            }
        }
    };
}

/// Maximum number of ISO 2145 components in a document clause.
pub const MAX_CLAUSE_DEPTH: usize = 8;

/// A failure to construct or parse a canonical PISCT path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PathError {
    /// The supplied path was empty.
    Empty,
    /// A component used an unknown prefix.
    UnknownComponent,
    /// A component did not contain only ASCII digits after its prefix.
    NonNumericCode,
    /// A numeric component was not in its unique canonical spelling.
    NonCanonicalCode,
    /// A numeric component was zero.
    ZeroCode,
    /// A numeric component exceeded `u32`.
    CodeOutOfRange,
    /// P/I/S/C/T components were missing, repeated, or out of order.
    InvalidHierarchy,
    /// A typed path parser received a different hierarchy depth.
    WrongEntityKind,
    /// A revision component did not follow an entity path.
    MissingRevisionOwner,
    /// A role-attempt component did not follow a revision path.
    MissingAttemptOwner,
    /// A role-attempt component was neither W nor R.
    InvalidAttemptRole,
    /// A clause did not follow an immutable revision path.
    MissingClauseOwner,
    /// An ISO 2145 clause was empty or otherwise malformed.
    InvalidClause,
    /// An ISO 2145 clause exceeded the supported depth.
    ClauseDepthExceeded,
}

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "path must not be empty",
            Self::UnknownComponent => "path contains an unknown component prefix",
            Self::NonNumericCode => "path components must contain only ASCII digits",
            Self::NonCanonicalCode => {
                "path components must use their canonical two-digit-minimum spelling"
            }
            Self::ZeroCode => "path components are one-indexed",
            Self::CodeOutOfRange => "path component exceeds the unsigned 32-bit range",
            Self::InvalidHierarchy => "path components are not in strict P/I/S/C/T order",
            Self::WrongEntityKind => "path has the wrong P/I/S/C/T depth",
            Self::MissingRevisionOwner => "a V revision must follow a P/I/S/C/T path",
            Self::MissingAttemptOwner => "a W or R attempt must follow a V revision path",
            Self::InvalidAttemptRole => "an attempt component must use W or R",
            Self::MissingClauseOwner => "an ISO 2145 clause must follow a V revision path",
            Self::InvalidClause => "ISO 2145 clauses use positive dot-separated integers",
            Self::ClauseDepthExceeded => "ISO 2145 clause exceeds the supported depth",
        })
    }
}

impl std::error::Error for PathError {}

/// A positive P/I/S/C/T component number.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PathCode(NonZeroU32);

impl PathCode {
    /// Constructs a positive path code.
    pub fn new(value: u32) -> Result<Self, PathError> {
        NonZeroU32::new(value).map(Self).ok_or(PathError::ZeroCode)
    }

    /// Returns the underlying positive number.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    fn parse_component(component: &str, prefix: u8) -> Result<Self, PathError> {
        let bytes = component.as_bytes();
        if bytes.first().copied() != Some(prefix) {
            return Err(PathError::InvalidHierarchy);
        }
        let digits = bytes.get(1..).ok_or(PathError::NonNumericCode)?;
        if digits.len() < 2 || !digits.iter().all(u8::is_ascii_digit) {
            return Err(PathError::NonNumericCode);
        }
        let digits = std::str::from_utf8(digits).map_err(|_| PathError::NonNumericCode)?;
        let parsed = digits
            .parse::<u64>()
            .map_err(|_| PathError::CodeOutOfRange)?;
        let parsed = u32::try_from(parsed).map_err(|_| PathError::CodeOutOfRange)?;
        let code = Self::new(parsed)?;
        if canonical_number(code.get()) != digits {
            return Err(PathError::NonCanonicalCode);
        }
        Ok(code)
    }
}

impl fmt::Display for PathCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:02}", self.get())
    }
}

/// The kind and depth of a planning entity.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    /// A project.
    Project,
    /// An initiative within a project.
    Initiative,
    /// A sequence within an initiative.
    Sequence,
    /// A cycle within a sequence.
    Cycle,
    /// A task within a cycle.
    Task,
}

/// A canonical project path such as `P01`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ProjectPath {
    project: PathCode,
}

impl ProjectPath {
    /// Constructs a project path.
    #[must_use]
    pub const fn new(project: PathCode) -> Self {
        Self { project }
    }

    /// Returns the project's path code.
    #[must_use]
    pub const fn code(self) -> PathCode {
        self.project
    }
}

/// A canonical initiative path such as `P01/I01`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct InitiativePath {
    project: ProjectPath,
    initiative: PathCode,
}

impl InitiativePath {
    /// Constructs an initiative beneath `project`.
    #[must_use]
    pub const fn new(project: ProjectPath, initiative: PathCode) -> Self {
        Self {
            project,
            initiative,
        }
    }

    /// Returns the parent project.
    #[must_use]
    pub const fn project(self) -> ProjectPath {
        self.project
    }

    /// Returns the initiative's path code.
    #[must_use]
    pub const fn code(self) -> PathCode {
        self.initiative
    }
}

/// A canonical sequence path such as `P01/I01/S01`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SequencePath {
    initiative: InitiativePath,
    sequence: PathCode,
}

impl SequencePath {
    /// Constructs a sequence beneath `initiative`.
    #[must_use]
    pub const fn new(initiative: InitiativePath, sequence: PathCode) -> Self {
        Self {
            initiative,
            sequence,
        }
    }

    /// Returns the parent initiative.
    #[must_use]
    pub const fn initiative(self) -> InitiativePath {
        self.initiative
    }

    /// Returns the sequence's path code.
    #[must_use]
    pub const fn code(self) -> PathCode {
        self.sequence
    }
}

/// A canonical cycle path such as `P01/I01/S01/C01`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CyclePath {
    sequence: SequencePath,
    cycle: PathCode,
}

impl CyclePath {
    /// Constructs a cycle beneath `sequence`.
    #[must_use]
    pub const fn new(sequence: SequencePath, cycle: PathCode) -> Self {
        Self { sequence, cycle }
    }

    /// Returns the parent sequence.
    #[must_use]
    pub const fn sequence(self) -> SequencePath {
        self.sequence
    }

    /// Returns the cycle's path code.
    #[must_use]
    pub const fn code(self) -> PathCode {
        self.cycle
    }
}

/// A canonical task path such as `P01/I01/S01/C01/T01`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TaskPath {
    cycle: CyclePath,
    task: PathCode,
}

impl TaskPath {
    /// Constructs a task beneath `cycle`.
    #[must_use]
    pub const fn new(cycle: CyclePath, task: PathCode) -> Self {
        Self { cycle, task }
    }

    /// Returns the parent cycle.
    #[must_use]
    pub const fn cycle(self) -> CyclePath {
        self.cycle
    }

    /// Returns the task's path code.
    #[must_use]
    pub const fn code(self) -> PathCode {
        self.task
    }
}

/// One intrinsically valid P/I/S/C/T planning path.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PlanningPath {
    /// A project path.
    Project(ProjectPath),
    /// An initiative path.
    Initiative(InitiativePath),
    /// A sequence path.
    Sequence(SequencePath),
    /// A cycle path.
    Cycle(CyclePath),
    /// A task path.
    Task(TaskPath),
}

impl PlanningPath {
    /// Parses the unique canonical P/I/S/C/T representation.
    pub fn parse(authored: &str) -> Result<Self, PathError> {
        if authored.is_empty() {
            return Err(PathError::Empty);
        }
        let components = authored.split('/').collect::<Vec<_>>();
        if components.iter().any(|component| {
            !matches!(
                component.as_bytes().first(),
                Some(b'P' | b'I' | b'S' | b'C' | b'T')
            )
        }) {
            return Err(PathError::UnknownComponent);
        }
        let project = ProjectPath::new(PathCode::parse_component(components[0], b'P')?);
        match components.as_slice() {
            [_] => Ok(project.into()),
            [_, initiative] => Ok(InitiativePath::new(
                project,
                PathCode::parse_component(initiative, b'I')?,
            )
            .into()),
            [_, initiative, sequence] => {
                let initiative =
                    InitiativePath::new(project, PathCode::parse_component(initiative, b'I')?);
                Ok(
                    SequencePath::new(initiative, PathCode::parse_component(sequence, b'S')?)
                        .into(),
                )
            }
            [_, initiative, sequence, cycle] => {
                let initiative =
                    InitiativePath::new(project, PathCode::parse_component(initiative, b'I')?);
                let sequence =
                    SequencePath::new(initiative, PathCode::parse_component(sequence, b'S')?);
                Ok(CyclePath::new(sequence, PathCode::parse_component(cycle, b'C')?).into())
            }
            [_, initiative, sequence, cycle, task] => {
                let initiative =
                    InitiativePath::new(project, PathCode::parse_component(initiative, b'I')?);
                let sequence =
                    SequencePath::new(initiative, PathCode::parse_component(sequence, b'S')?);
                let cycle = CyclePath::new(sequence, PathCode::parse_component(cycle, b'C')?);
                Ok(TaskPath::new(cycle, PathCode::parse_component(task, b'T')?).into())
            }
            _ => Err(PathError::InvalidHierarchy),
        }
    }

    /// Returns this path's entity kind.
    #[must_use]
    pub const fn kind(self) -> EntityKind {
        match self {
            Self::Project(_) => EntityKind::Project,
            Self::Initiative(_) => EntityKind::Initiative,
            Self::Sequence(_) => EntityKind::Sequence,
            Self::Cycle(_) => EntityKind::Cycle,
            Self::Task(_) => EntityKind::Task,
        }
    }

    /// Returns this path's hierarchy depth.
    #[must_use]
    pub const fn depth(self) -> usize {
        match self {
            Self::Project(_) => 1,
            Self::Initiative(_) => 2,
            Self::Sequence(_) => 3,
            Self::Cycle(_) => 4,
            Self::Task(_) => 5,
        }
    }

    /// Returns the terminal component code.
    #[must_use]
    pub const fn code(self) -> PathCode {
        match self {
            Self::Project(path) => path.code(),
            Self::Initiative(path) => path.code(),
            Self::Sequence(path) => path.code(),
            Self::Cycle(path) => path.code(),
            Self::Task(path) => path.code(),
        }
    }

    /// Returns the containing project.
    #[must_use]
    pub const fn project(self) -> ProjectPath {
        match self {
            Self::Project(path) => path,
            Self::Initiative(path) => path.project(),
            Self::Sequence(path) => path.initiative().project(),
            Self::Cycle(path) => path.sequence().initiative().project(),
            Self::Task(path) => path.cycle().sequence().initiative().project(),
        }
    }

    /// Returns the immediate parent, or `None` for a project.
    #[must_use]
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Project(_) => None,
            Self::Initiative(path) => Some(Self::Project(path.project())),
            Self::Sequence(path) => Some(Self::Initiative(path.initiative())),
            Self::Cycle(path) => Some(Self::Sequence(path.sequence())),
            Self::Task(path) => Some(Self::Cycle(path.cycle())),
        }
    }

    /// Reports whether this path is strictly beneath `ancestor`.
    #[must_use]
    pub fn is_descendant_of(self, ancestor: Self) -> bool {
        let (own, own_len) = self.code_array();
        let (parent, parent_len) = ancestor.code_array();
        own_len > parent_len && own[..parent_len] == parent[..parent_len]
    }

    fn code_array(self) -> ([u32; 5], usize) {
        match self {
            Self::Project(path) => ([path.code().get(), 0, 0, 0, 0], 1),
            Self::Initiative(path) => {
                ([path.project().code().get(), path.code().get(), 0, 0, 0], 2)
            }
            Self::Sequence(path) => (
                [
                    path.initiative().project().code().get(),
                    path.initiative().code().get(),
                    path.code().get(),
                    0,
                    0,
                ],
                3,
            ),
            Self::Cycle(path) => (
                [
                    path.sequence().initiative().project().code().get(),
                    path.sequence().initiative().code().get(),
                    path.sequence().code().get(),
                    path.code().get(),
                    0,
                ],
                4,
            ),
            Self::Task(path) => (
                [
                    path.cycle().sequence().initiative().project().code().get(),
                    path.cycle().sequence().initiative().code().get(),
                    path.cycle().sequence().code().get(),
                    path.cycle().code().get(),
                    path.code().get(),
                ],
                5,
            ),
        }
    }
}

impl Ord for PlanningPath {
    fn cmp(&self, other: &Self) -> Ordering {
        let (left, left_len) = self.code_array();
        let (right, right_len) = other.code_array();
        left[..left_len].cmp(&right[..right_len])
    }
}

impl PartialOrd for PlanningPath {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for PlanningPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project(path) => path.fmt(formatter),
            Self::Initiative(path) => path.fmt(formatter),
            Self::Sequence(path) => path.fmt(formatter),
            Self::Cycle(path) => path.fmt(formatter),
            Self::Task(path) => path.fmt(formatter),
        }
    }
}

impl FromStr for PlanningPath {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl_string_serde!(PlanningPath);

macro_rules! typed_path {
    ($type:ty, $variant:ident, $display:expr) => {
        impl fmt::Display for $type {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                $display(self, formatter)
            }
        }

        impl FromStr for $type {
            type Err = PathError;

            fn from_str(authored: &str) -> Result<Self, Self::Err> {
                match PlanningPath::parse(authored)? {
                    PlanningPath::$variant(path) => Ok(path),
                    _ => Err(PathError::WrongEntityKind),
                }
            }
        }

        impl_string_serde!($type);
    };
}

typed_path!(ProjectPath, Project, |path: &ProjectPath,
                                   formatter: &mut fmt::Formatter<
    '_,
>| {
    write!(formatter, "P{}", path.code())
});
typed_path!(
    InitiativePath,
    Initiative,
    |path: &InitiativePath, formatter: &mut fmt::Formatter<'_>| {
        write!(formatter, "{}/I{}", path.project(), path.code())
    }
);
typed_path!(SequencePath, Sequence, |path: &SequencePath,
                                     formatter: &mut fmt::Formatter<
    '_,
>| {
    write!(formatter, "{}/S{}", path.initiative(), path.code())
});
typed_path!(
    CyclePath,
    Cycle,
    |path: &CyclePath, formatter: &mut fmt::Formatter<'_>| {
        write!(formatter, "{}/C{}", path.sequence(), path.code())
    }
);
typed_path!(
    TaskPath,
    Task,
    |path: &TaskPath, formatter: &mut fmt::Formatter<'_>| {
        write!(formatter, "{}/T{}", path.cycle(), path.code())
    }
);

impl From<ProjectPath> for PlanningPath {
    fn from(path: ProjectPath) -> Self {
        Self::Project(path)
    }
}

impl From<InitiativePath> for PlanningPath {
    fn from(path: InitiativePath) -> Self {
        Self::Initiative(path)
    }
}

impl From<SequencePath> for PlanningPath {
    fn from(path: SequencePath) -> Self {
        Self::Sequence(path)
    }
}

impl From<CyclePath> for PlanningPath {
    fn from(path: CyclePath) -> Self {
        Self::Cycle(path)
    }
}

impl From<TaskPath> for PlanningPath {
    fn from(path: TaskPath) -> Self {
        Self::Task(path)
    }
}

/// A positive immutable version belonging to one exact planning path.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PathVersion(NonZeroU32);

impl PathVersion {
    /// The first version of a planning path.
    pub const INITIAL: Self = Self(NonZeroU32::MIN);

    /// Constructs a positive path version.
    pub fn new(value: u32) -> Result<Self, PathError> {
        NonZeroU32::new(value).map(Self).ok_or(PathError::ZeroCode)
    }

    /// Returns the underlying positive number.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    /// Returns the next version unless the `u32` range is exhausted.
    #[must_use]
    pub fn checked_next(self) -> Option<Self> {
        self.get()
            .checked_add(1)
            .and_then(NonZeroU32::new)
            .map(Self)
    }
}

/// An immutable version of one P/I/S/C/T entity.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RevisionPath {
    path: PlanningPath,
    version: PathVersion,
}

impl RevisionPath {
    /// Combines a planning path with its independently allocated version.
    #[must_use]
    pub const fn new(path: PlanningPath, version: PathVersion) -> Self {
        Self { path, version }
    }

    /// Parses a canonical `P.../Vnn` path.
    pub fn parse(authored: &str) -> Result<Self, PathError> {
        let (path, version) = authored
            .rsplit_once('/')
            .ok_or(PathError::MissingRevisionOwner)?;
        if path.is_empty() {
            return Err(PathError::MissingRevisionOwner);
        }
        Ok(Self::new(
            PlanningPath::parse(path)?,
            PathVersion(PathCode::parse_component(version, b'V')?.0),
        ))
    }

    /// Returns the unversioned planning path.
    #[must_use]
    pub const fn path(self) -> PlanningPath {
        self.path
    }

    /// Returns this path's immutable version.
    #[must_use]
    pub const fn version(self) -> PathVersion {
        self.version
    }
}

impl fmt::Display for RevisionPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/V{:02}", self.path, self.version.get())
    }
}

impl FromStr for RevisionPath {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl_string_serde!(RevisionPath);

/// One immutable worker or reviewer attempt at an exact path version.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RoleAttemptPath {
    revision: RevisionPath,
    role: RoleKind,
    attempt: AttemptNumber,
}

impl RoleAttemptPath {
    /// Constructs an attempt path from already validated components.
    #[must_use]
    pub const fn new(revision: RevisionPath, role: RoleKind, attempt: AttemptNumber) -> Self {
        Self {
            revision,
            role,
            attempt,
        }
    }

    /// Parses a canonical `P.../Vnn/Wnn` or `P.../Vnn/Rnn` path.
    pub fn parse(authored: &str) -> Result<Self, PathError> {
        let (revision, attempt) = authored
            .rsplit_once('/')
            .ok_or(PathError::MissingAttemptOwner)?;
        let prefix = attempt
            .as_bytes()
            .first()
            .copied()
            .ok_or(PathError::InvalidAttemptRole)?;
        let role = match prefix {
            b'W' => RoleKind::Worker,
            b'R' => RoleKind::Reviewer,
            _ => return Err(PathError::InvalidAttemptRole),
        };
        let number = PathCode::parse_component(attempt, prefix)?;
        let attempt = AttemptNumber::new(number.get()).map_err(|_| PathError::ZeroCode)?;
        Ok(Self::new(RevisionPath::parse(revision)?, role, attempt))
    }

    /// Returns the exact planning revision being attempted.
    #[must_use]
    pub const fn revision(self) -> RevisionPath {
        self.revision
    }

    /// Returns whether this is a worker or reviewer attempt.
    #[must_use]
    pub const fn role(self) -> RoleKind {
        self.role
    }

    /// Returns the role-local attempt number.
    #[must_use]
    pub const fn attempt(self) -> AttemptNumber {
        self.attempt
    }
}

impl fmt::Display for RoleAttemptPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}/{}{:02}",
            self.revision,
            self.role.prefix(),
            self.attempt.get()
        )
    }
}

impl FromStr for RoleAttemptPath {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl_string_serde!(RoleAttemptPath);

/// A nonempty ISO 2145 clause such as `1` or `4.2.1`.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ClauseNumber(Box<[NonZeroU32]>);

impl ClauseNumber {
    /// Constructs a bounded clause from positive one-indexed components.
    pub fn new(components: impl IntoIterator<Item = u32>) -> Result<Self, PathError> {
        let components = components
            .into_iter()
            .map(|component| NonZeroU32::new(component).ok_or(PathError::InvalidClause))
            .collect::<Result<Vec<_>, _>>()?;
        if components.is_empty() {
            return Err(PathError::InvalidClause);
        }
        if components.len() > MAX_CLAUSE_DEPTH {
            return Err(PathError::ClauseDepthExceeded);
        }
        Ok(Self(components.into_boxed_slice()))
    }

    /// Parses the unique ISO 2145 spelling.
    pub fn parse(authored: &str) -> Result<Self, PathError> {
        if authored.is_empty() {
            return Err(PathError::InvalidClause);
        }
        let mut components = Vec::new();
        for component in authored.split('.') {
            if component.is_empty() || !component.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(PathError::InvalidClause);
            }
            let parsed = component
                .parse::<u64>()
                .map_err(|_| PathError::CodeOutOfRange)?;
            let parsed = u32::try_from(parsed).map_err(|_| PathError::CodeOutOfRange)?;
            let parsed = NonZeroU32::new(parsed).ok_or(PathError::InvalidClause)?;
            if parsed.get().to_string() != component {
                return Err(PathError::NonCanonicalCode);
            }
            components.push(parsed);
        }
        if components.len() > MAX_CLAUSE_DEPTH {
            return Err(PathError::ClauseDepthExceeded);
        }
        Ok(Self(components.into_boxed_slice()))
    }

    /// Borrows the positive clause components.
    #[must_use]
    pub fn components(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.0.iter().map(|component| component.get())
    }

    /// Returns the clause's nesting depth.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn zero_based_indices(&self) -> Vec<usize> {
        self.0
            .iter()
            .map(|component| usize::try_from(component.get() - 1).unwrap_or(usize::MAX))
            .collect()
    }
}

impl fmt::Display for ClauseNumber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, component) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(".")?;
            }
            component.fmt(formatter)?;
        }
        Ok(())
    }
}

impl FromStr for ClauseNumber {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl_string_serde!(ClauseNumber);

/// An exact immutable section reference such as `P01/I01/V01@2.1`.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RevisionLocator {
    revision: RevisionPath,
    clause: ClauseNumber,
}

impl RevisionLocator {
    /// Combines an immutable planning revision and clause.
    #[must_use]
    pub const fn new(revision: RevisionPath, clause: ClauseNumber) -> Self {
        Self { revision, clause }
    }

    /// Parses a canonical immutable section locator.
    pub fn parse(authored: &str) -> Result<Self, PathError> {
        let (revision, clause) = authored
            .split_once('@')
            .ok_or(PathError::MissingClauseOwner)?;
        if revision.is_empty() || clause.contains('@') {
            return Err(PathError::MissingClauseOwner);
        }
        Ok(Self::new(
            RevisionPath::parse(revision)?,
            ClauseNumber::parse(clause)?,
        ))
    }

    /// Returns the immutable planning revision.
    #[must_use]
    pub const fn revision(&self) -> RevisionPath {
        self.revision
    }

    /// Borrows the ISO 2145 clause.
    #[must_use]
    pub const fn clause(&self) -> &ClauseNumber {
        &self.clause
    }
}

impl fmt::Display for RevisionLocator {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}@{}", self.revision, self.clause)
    }
}

impl FromStr for RevisionLocator {
    type Err = PathError;

    fn from_str(authored: &str) -> Result<Self, Self::Err> {
        Self::parse(authored)
    }
}

impl_string_serde!(RevisionLocator);

fn canonical_number(value: u32) -> String {
    format!("{value:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_hierarchy_depth_and_orders_by_ancestry() {
        let values = [
            "P01",
            "P01/I02",
            "P01/I02/S03",
            "P01/I02/S03/C04",
            "P01/I02/S03/C04/T05",
        ];
        for (depth, authored) in values.into_iter().enumerate() {
            let parsed = PlanningPath::parse(authored).expect("canonical path");
            assert_eq!(parsed.depth(), depth + 1);
            assert_eq!(parsed.to_string(), authored);
        }
        assert!(
            PlanningPath::parse("P01").expect("project")
                < PlanningPath::parse("P01/I01").expect("initiative")
        );
        assert!(
            PlanningPath::parse("P01/I99").expect("initiative")
                < PlanningPath::parse("P02").expect("project")
        );
    }

    #[test]
    fn rejects_noncanonical_or_invalid_hierarchy_paths() {
        for authored in [
            "",
            "P1",
            "P001",
            "P00",
            "P01/S01",
            "I01",
            "p01",
            "P01/",
            "P01/I01/T01",
            "P4294967296",
        ] {
            assert!(
                PlanningPath::parse(authored).is_err(),
                "unexpectedly accepted {authored}"
            );
        }
        assert_eq!(
            PlanningPath::parse("P4294967295")
                .expect("u32 maximum")
                .to_string(),
            "P4294967295"
        );
    }

    #[test]
    fn exact_versions_attempts_and_clauses_round_trip() {
        let revision: RevisionPath = "P01/I02/S03/C04/T05/V17".parse().expect("revision");
        assert_eq!(revision.to_string(), "P01/I02/S03/C04/T05/V17");

        let worker: RoleAttemptPath = "P01/I02/S03/C04/T05/V17/W02"
            .parse()
            .expect("worker attempt");
        assert_eq!(worker.to_string(), "P01/I02/S03/C04/T05/V17/W02");
        let reviewer: RoleAttemptPath = "P01/I02/S03/C04/T05/V17/R11"
            .parse()
            .expect("reviewer attempt");
        assert_eq!(reviewer.to_string(), "P01/I02/S03/C04/T05/V17/R11");

        let locator: RevisionLocator = "P01/I02/S03/C04/T05/V17@1.2.11".parse().expect("locator");
        assert_eq!(locator.to_string(), "P01/I02/S03/C04/T05/V17@1.2.11");
    }

    #[test]
    fn serde_accepts_only_canonical_strings() {
        let path = PlanningPath::parse("P02/I10").expect("path");
        let encoded = serde_json::to_string(&path).expect("serialize");
        assert_eq!(encoded, r#""P02/I10""#);
        assert_eq!(
            serde_json::from_str::<PlanningPath>(&encoded).expect("deserialize"),
            path
        );
        assert!(serde_json::from_str::<PlanningPath>(r#""P2/I10""#).is_err());
        assert!(serde_json::from_str::<PlanningPath>(r#"{"path":"P02"}"#).is_err());
    }

    #[test]
    fn clause_rejects_zero_leading_zero_empty_and_excess_depth() {
        for clause in ["", "0", "01", "1.", ".1", "1..2", "1.a"] {
            assert!(ClauseNumber::parse(clause).is_err(), "accepted {clause}");
        }
        assert!(ClauseNumber::parse("1.1.1.1.1.1.1.1").is_ok());
        assert!(ClauseNumber::parse("1.1.1.1.1.1.1.1.1").is_err());
    }
}
